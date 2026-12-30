#pragma once
/* Pure state machine for the recorder UI: events in, actions out. No hardware calls. */
#include <stdbool.h>
#include <stdint.h>

typedef enum { EV_PRESS, EV_SD_ERROR, EV_SD_FULL, EV_TICK_MINUTE, EV_REFRESH_DONE, EV_IDLE_TIMEOUT, EV_POWER_CHANGED, EV_POWER_OFF, EV_FILES_SENT, EV_BATTERY } app_event_t;
typedef enum { ST_IDLE, ST_RECORDING, ST_ERROR, ST_OFF } app_state_t;
typedef enum { SCR_IDLE, SCR_REC, SCR_SD_MISSING, SCR_SD_FULL, SCR_BAT_LOW, SCR_BOOTING, SCR_OFF } ui_screen_t;

typedef struct { bool sd_present; bool display_busy; uint8_t bat_pct; uint16_t pending; uint32_t bat_mv; bool usb; } app_inputs_t;
typedef struct { bool start_rec, stop_rec, redraw, sleep, power_off; ui_screen_t screen; } app_actions_t;

typedef struct {
    app_state_t state;
    ui_screen_t screen;
    uint32_t last_toggle_ms;
    bool toggled_once;
    bool redraw_pending;
    uint8_t shown_pct;      /* battery on the screen */
    uint8_t low_count;      /* empty readings in a row */
} app_sm_t;

#define APP_TOGGLE_GUARD_MS 1000
#define APP_BAT_STEP 2         /* readings waver by a point; do not refresh the screen for that */
#define APP_BAT_LOW_COUNT 3    /* 15 s apart: one dip under load does not switch the recorder off */

void app_sm_init(app_sm_t *sm);
app_actions_t app_sm_step(app_sm_t *sm, app_event_t ev, uint32_t now_ms, const app_inputs_t *in);
