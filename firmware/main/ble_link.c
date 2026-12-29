#include "ble_link.h"

#include <string.h>
#include "devctl.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/queue.h"
#include "freertos/task.h"
#include "host/ble_hs.h"
#include "host/util/util.h"
#include "nimble/nimble_port.h"
#include "nimble/nimble_port_freertos.h"
#include "nvs_flash.h"
#include "services/gap/ble_svc_gap.h"
#include "services/gatt/ble_svc_gatt.h"

#define PAIRING_S        60
#define UNPAIRED_LIMIT_S 45     /* a stranger must not keep the only connection busy */
#define LINE_MAX_LEN     200
#define PAYLOAD_MAX      244    /* fills one 251-byte radio packet */
#define SPARE_BUFFERS    8      /* left for the stack while a file streams out */
#define SEND_TIMEOUT_MS  5000

/* ble_hs_cfg.sm_sec_lvl: 1 makes the stack refuse every pairing request, 0 allows them. */
#define PAIRING_CLOSED 1
#define PAIRING_OPEN   0

typedef struct { uint32_t session; char text[LINE_MAX_LEN]; } line_t;

void ble_store_config_init(void);   /* no header in ESP-IDF */

#define UUID(n) BLE_UUID128_INIT(0x7e, 0x6d, 0x5c, 0x4b, 0x2a, 0x1f, 0x3d, 0x9c, 0x7e, 0x4b, 0x5b, 0x2a, n, 0x10, 0x0a, 0xe9)
static const ble_uuid128_t k_svc = UUID(0x00), k_rx = UUID(0x01), k_tx = UUID(0x02);

static QueueHandle_t s_lines;
static esp_timer_handle_t s_pair_tmr;
static uint16_t s_tx_handle;
static uint8_t s_addr_type;
static volatile uint16_t s_conn = BLE_HS_CONN_HANDLE_NONE;
static volatile uint32_t s_session;  /* counts connections: handles are reused, this is not */
static volatile TickType_t s_since;
static volatile bool s_ready;
static uint32_t s_reply_to;          /* session being answered; link task only */
static line_t s_rx;                  /* line being received; host task only */
static size_t s_rx_len;

bool ble_link_ready(void) { return s_ready; }

static void close_pairing(void *arg) { ble_hs_cfg.sm_sec_lvl = PAIRING_CLOSED; }

void ble_link_allow_pairing(void)
{
    if (!s_ready) return;
    ble_hs_cfg.sm_sec_lvl = PAIRING_OPEN;
    esp_timer_stop(s_pair_tmr);
    esp_timer_start_once(s_pair_tmr, PAIRING_S * 1000000ULL);
}

static bool trusted(uint16_t conn)
{
    struct ble_gap_conn_desc d;
    return ble_gap_conn_find(conn, &d) == 0 && d.sec_state.encrypted && d.sec_state.bonded;
}

/* ---- answers ---- */

static bool link_write(const void *data, size_t n)
{
    const uint8_t *p = data;
    TickType_t start = xTaskGetTickCount();
    while (n > 0) {
        uint16_t conn = s_conn;
        if (conn == BLE_HS_CONN_HANDLE_NONE || s_session != s_reply_to) return false;
        uint16_t mtu = ble_att_mtu(conn);
        size_t k = mtu > 23 ? mtu - 3 : 20;
        if (k > PAYLOAD_MAX) k = PAYLOAD_MAX;
        if (k > n) k = n;
        int rc = BLE_HS_ENOMEM;
        if (os_msys_num_free() > SPARE_BUFFERS) {
            struct os_mbuf *om = ble_hs_mbuf_from_flat(p, k);
            if (om) rc = ble_gatts_notify_custom(conn, s_tx_handle, om);   /* always takes om */
        }
        if (rc == 0) {
            p += k; n -= k;
            start = xTaskGetTickCount();
        } else if (rc != BLE_HS_ENOMEM || xTaskGetTickCount() - start > pdMS_TO_TICKS(SEND_TIMEOUT_MS)) {
            return false;
        } else {
            vTaskDelay(1);   /* the radio is behind */
        }
    }
    return true;
}

static void link_task(void *arg)
{
    static const devctl_io_t io = { .write = link_write, .wireless = true };
    static line_t l;
    while (1) {
        if (xQueueReceive(s_lines, &l, pdMS_TO_TICKS(5000))) {
            s_reply_to = l.session;
            if (l.session == s_session && trusted(s_conn)) devctl_handle(&io, l.text);
        }
        uint16_t c = s_conn;
        if (c != BLE_HS_CONN_HANDLE_NONE && !trusted(c) && xTaskGetTickCount() - s_since > pdMS_TO_TICKS(UNPAIRED_LIMIT_S * 1000))
            ble_gap_terminate(c, BLE_ERR_REM_USER_CONN_TERM);
    }
}

/* ---- commands ---- */

static int on_write(uint16_t conn, uint16_t attr, struct ble_gatt_access_ctxt *ctxt, void *arg)
{
    if (ctxt->op != BLE_GATT_ACCESS_OP_WRITE_CHR) return BLE_ATT_ERR_UNLIKELY;
    if (!trusted(conn)) return BLE_ATT_ERR_INSUFFICIENT_AUTHEN;
    uint8_t b[256]; uint16_t n = 0;
    if (ble_hs_mbuf_to_flat(ctxt->om, b, sizeof(b), &n) != 0) return BLE_ATT_ERR_INVALID_ATTR_VALUE_LEN;
    for (uint16_t i = 0; i < n; i++) {
        if (b[i] == '\r') continue;
        if (b[i] != '\n') { if (s_rx_len < LINE_MAX_LEN - 1) s_rx.text[s_rx_len++] = (char)b[i]; continue; }
        s_rx.text[s_rx_len] = 0;
        s_rx.session = s_session;
        s_rx_len = 0;
        if (xQueueSend(s_lines, &s_rx, 0) != pdTRUE) return BLE_ATT_ERR_INSUFFICIENT_RES;
    }
    return 0;
}

static int on_tx_access(uint16_t conn, uint16_t attr, struct ble_gatt_access_ctxt *ctxt, void *arg)
{
    return BLE_ATT_ERR_UNLIKELY;   /* notify only */
}

static const struct ble_gatt_svc_def k_services[] = {
    {
        .type = BLE_GATT_SVC_TYPE_PRIMARY,
        .uuid = &k_svc.u,
        .characteristics = (struct ble_gatt_chr_def[]) {
            { .uuid = &k_rx.u, .access_cb = on_write, .flags = BLE_GATT_CHR_F_WRITE | BLE_GATT_CHR_F_WRITE_ENC },
            { .uuid = &k_tx.u, .access_cb = on_tx_access, .flags = BLE_GATT_CHR_F_NOTIFY, .val_handle = &s_tx_handle },
            { 0 },
        },
    },
    { 0 },
};

/* ---- connection ---- */

static int on_gap(struct ble_gap_event *e, void *arg);

static void advertise(void)
{
    /* 31 bytes at most per packet: the service goes first, the name into the scan response. */
    struct ble_hs_adv_fields f = {
        .flags = BLE_HS_ADV_F_DISC_GEN | BLE_HS_ADV_F_BREDR_UNSUP,
        .uuids128 = &k_svc, .num_uuids128 = 1, .uuids128_is_complete = 1,
    };
    struct ble_hs_adv_fields name = {
        .name = (const uint8_t *)BLE_LINK_NAME, .name_len = sizeof(BLE_LINK_NAME) - 1, .name_is_complete = 1,
    };
    struct ble_gap_adv_params p = {
        .conn_mode = BLE_GAP_CONN_MODE_UND, .disc_mode = BLE_GAP_DISC_MODE_GEN,
        .itvl_min = BLE_GAP_ADV_ITVL_MS(200), .itvl_max = BLE_GAP_ADV_ITVL_MS(250),
    };
    if (ble_gap_adv_set_fields(&f) != 0 || ble_gap_adv_rsp_set_fields(&name) != 0) return;
    ble_gap_adv_start(s_addr_type, NULL, BLE_HS_FOREVER, &p, on_gap, NULL);
}

static int on_gap(struct ble_gap_event *e, void *arg)
{
    switch (e->type) {
    case BLE_GAP_EVENT_CONNECT:
        if (e->connect.status != 0) { advertise(); break; }
        s_rx_len = 0;
        s_session++;
        s_since = xTaskGetTickCount();
        s_conn = e->connect.conn_handle;
        /* Best effort, for speed: long packets, 2 Mbit/s, short interval. */
        ble_gap_set_data_len(s_conn, 251, 2120);
        ble_gap_set_prefered_le_phy(s_conn, BLE_GAP_LE_PHY_2M_MASK, BLE_GAP_LE_PHY_2M_MASK, 0);
        struct ble_gap_upd_params up = { .itvl_min = 12, .itvl_max = 24, .latency = 0, .supervision_timeout = 400 };
        ble_gap_update_params(s_conn, &up);
        break;
    case BLE_GAP_EVENT_DISCONNECT:
        s_conn = BLE_HS_CONN_HANDLE_NONE;
        advertise();
        break;
    case BLE_GAP_EVENT_ADV_COMPLETE:
        advertise();
        break;
    case BLE_GAP_EVENT_REPEAT_PAIRING: {
        /* The computer forgot us. Only reached while pairing is open. */
        struct ble_gap_conn_desc d;
        if (ble_gap_conn_find(e->repeat_pairing.conn_handle, &d) == 0) ble_store_util_delete_peer(&d.peer_id_addr);
        return BLE_GAP_REPEAT_PAIRING_RETRY;
    }
    default:
        break;
    }
    return 0;
}

static void on_sync(void)
{
    if (ble_hs_util_ensure_addr(0) != 0 || ble_hs_id_infer_auto(0, &s_addr_type) != 0) return;
    s_ready = true;
    advertise();
}

static void on_reset(int reason) { s_ready = false; s_conn = BLE_HS_CONN_HANDLE_NONE; }

static void host_task(void *arg)
{
    nimble_port_run();
    nimble_port_freertos_deinit();
}

void ble_link_start(void)
{
    esp_err_t e = nvs_flash_init();   /* pairings, radio calibration */
    if (e == ESP_ERR_NVS_NO_FREE_PAGES || e == ESP_ERR_NVS_NEW_VERSION_FOUND) {
        nvs_flash_erase();            /* nothing else is stored there */
        e = nvs_flash_init();
    }
    const esp_timer_create_args_t t = { .callback = close_pairing, .name = "pairing" };
    s_lines = xQueueCreate(4, sizeof(line_t));
    if (e != ESP_OK || !s_lines || esp_timer_create(&t, &s_pair_tmr) != ESP_OK || nimble_port_init() != ESP_OK) return;

    ble_hs_cfg.sync_cb = on_sync;
    ble_hs_cfg.reset_cb = on_reset;
    ble_hs_cfg.store_status_cb = ble_store_util_status_rr;   /* a fourth computer replaces the oldest */
    ble_hs_cfg.sm_io_cap = BLE_HS_IO_NO_INPUT_OUTPUT;
    ble_hs_cfg.sm_bonding = 1;
    ble_hs_cfg.sm_sc = 1;
    ble_hs_cfg.sm_our_key_dist = ble_hs_cfg.sm_their_key_dist = BLE_SM_PAIR_KEY_DIST_ENC | BLE_SM_PAIR_KEY_DIST_ID;
    ble_hs_cfg.sm_sec_lvl = PAIRING_CLOSED;

    ble_svc_gap_init();
    ble_svc_gatt_init();
    if (ble_gatts_count_cfg(k_services) != 0 || ble_gatts_add_svcs(k_services) != 0) return;
    ble_svc_gap_device_name_set(BLE_LINK_NAME);
    ble_store_config_init();
    if (xTaskCreatePinnedToCore(link_task, "ble_link", 8192, NULL, 3, NULL, 0) != pdPASS) return;
    nimble_port_freertos_init(host_task);
}
