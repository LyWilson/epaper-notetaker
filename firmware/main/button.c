#include "button.h"
#include "app_sm.h"
#include "board.h"
#include "driver/gpio.h"
#include "freertos/task.h"

#define DEBOUNCE_MS 30
#define PWR_HOLD_MS 2000

static QueueHandle_t s_q;
static TaskHandle_t s_task;

static void IRAM_ATTR isr(void *arg)
{
    BaseType_t hp = pdFALSE;
    vTaskNotifyGiveFromISR(s_task, &hp);
    portYIELD_FROM_ISR(hp);
}

static void button_task(void *arg)
{
    while (1) {
        ulTaskNotifyTake(pdTRUE, portMAX_DELAY);
        vTaskDelay(pdMS_TO_TICKS(DEBOUNCE_MS));
        if (gpio_get_level(PIN_BUTTON) == 0) {          /* still pressed: real press */
            app_event_t ev = EV_PRESS;
            xQueueSend(s_q, &ev, 0);
            while (gpio_get_level(PIN_BUTTON) == 0) vTaskDelay(pdMS_TO_TICKS(10));   /* wait release */
        }
        ulTaskNotifyTake(pdTRUE, 0);                    /* drop bounces */
    }
}

/* PWR (GPIO18, low = pressed). The press that switched the board on is still held at
 * boot, so the long-press only arms once the key has been seen released. */
static void pwr_task(void *arg)
{
    bool armed = false;
    int held_ms = 0;
    while (1) {
        vTaskDelay(pdMS_TO_TICKS(20));
        bool pressed = gpio_get_level(PIN_PWR_BUTTON) == 0;
        if (!pressed) { armed = true; held_ms = 0; continue; }
        if (!armed) continue;
        held_ms += 20;
        if (held_ms >= PWR_HOLD_MS) {
            app_event_t ev = EV_POWER_OFF;
            xQueueSend(s_q, &ev, 0);
            armed = false;
        }
    }
}

void button_init(QueueHandle_t q)
{
    s_q = q;
    xTaskCreate(button_task, "button", 2048, NULL, 12, &s_task);
    gpio_config_t io = { .pin_bit_mask = 1ULL << PIN_BUTTON, .mode = GPIO_MODE_INPUT,
                         .pull_up_en = GPIO_PULLUP_ENABLE, .intr_type = GPIO_INTR_NEGEDGE };
    gpio_config(&io);
    gpio_config_t pwr = { .pin_bit_mask = 1ULL << PIN_PWR_BUTTON, .mode = GPIO_MODE_INPUT, .pull_up_en = GPIO_PULLUP_ENABLE };
    gpio_config(&pwr);
    xTaskCreate(pwr_task, "pwr", 2048, NULL, 11, NULL);
    gpio_install_isr_service(0);
    gpio_isr_handler_add(PIN_BUTTON, isr, NULL);
}
