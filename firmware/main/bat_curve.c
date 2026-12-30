#include "bat_curve.h"
#include <stddef.h>

/* Measured on 2026-12-29 with tools/battery.py: one 400 mAh battery, recording from full for 5 h 30. The top is
 * the voltage this board reads when its charger reports done. */
static const struct { uint16_t mv; uint8_t pct; } k_curve[] = {
    {4060, 100}, {3942, 84}, {3840, 69}, {3746, 53}, {3648, 43}, {3606, 38},
    {3523, 24}, {3477, 15}, {3412, 8}, {BAT_EMPTY_MV, 0},
};

uint8_t bat_curve_pct(int32_t mv)
{
    if (mv >= k_curve[0].mv) return 100;
    for (size_t i = 1; i < sizeof(k_curve) / sizeof(k_curve[0]); i++) {
        if (mv >= k_curve[i].mv) {
            int32_t hi = k_curve[i - 1].mv, lo = k_curve[i].mv;
            return (uint8_t)(k_curve[i].pct + (mv - lo) * (k_curve[i - 1].pct - k_curve[i].pct) / (hi - lo));
        }
    }
    return 0;
}
