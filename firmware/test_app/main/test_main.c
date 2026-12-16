#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "unity.h"

void app_main(void)
{
    while (1) {                       /* rerun so a late-attached reader still sees a full run */
        vTaskDelay(pdMS_TO_TICKS(3000));
        UNITY_BEGIN();
        unity_run_all_tests();
        UNITY_END();
        vTaskDelay(pdMS_TO_TICKS(12000));
    }
}
