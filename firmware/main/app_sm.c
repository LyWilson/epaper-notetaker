#include "app_sm.h"
#include "bat_curve.h"
#include <stdlib.h>
#include <string.h>

void app_sm_init(app_sm_t *sm)
{
    memset(sm, 0, sizeof(*sm));
    sm->state = ST_IDLE;
    sm->screen = SCR_IDLE;
}

/* Request a redraw now, or defer it until the panel finishes its current refresh. */
static void want_redraw(app_sm_t *sm, app_actions_t *a, const app_inputs_t *in)
{
    if (in->display_busy) sm->redraw_pending = true;
    else a->redraw = true;
}

static void go(app_sm_t *sm, app_actions_t *a, const app_inputs_t *in, app_state_t st, ui_screen_t scr)
{
    sm->state = st;
    sm->screen = scr;
    want_redraw(sm, a, in);
}

app_actions_t app_sm_step(app_sm_t *sm, app_event_t ev, uint32_t now_ms, const app_inputs_t *in)
{
    app_actions_t a = {0};
    /* Shutting down: ignore everything except finishing a postponed last draw. */
    if (sm->state == ST_OFF && ev != EV_REFRESH_DONE) { a.screen = sm->screen; return a; }
    switch (ev) {
    case EV_PRESS:
        if (sm->toggled_once && now_ms - sm->last_toggle_ms < APP_TOGGLE_GUARD_MS) break;
        if (sm->state == ST_RECORDING) {
            a.stop_rec = true;
            go(sm, &a, in, ST_IDLE, SCR_IDLE);
        } else if (!in->sd_present) {
            go(sm, &a, in, ST_ERROR, SCR_SD_MISSING);
            break;                                  /* refusal is not a toggle */
        } else {
            a.start_rec = true;
            go(sm, &a, in, ST_RECORDING, SCR_REC);
        }
        sm->toggled_once = true;
        sm->last_toggle_ms = now_ms;
        break;
    case EV_SD_FULL:
    case EV_SD_ERROR:
        if (sm->state == ST_RECORDING) a.stop_rec = true;
        go(sm, &a, in, ST_ERROR, ev == EV_SD_FULL ? SCR_SD_FULL : SCR_SD_MISSING);
        break;
    case EV_TICK_MINUTE:
        if (sm->state == ST_RECORDING) want_redraw(sm, &a, in);
        break;
    case EV_REFRESH_DONE:
        if (sm->redraw_pending && !in->display_busy) {
            sm->redraw_pending = false;
            a.redraw = true;
        }
        break;
    case EV_IDLE_TIMEOUT:
        break;                                      /* Task 6 */
    case EV_POWER_OFF:
        if (sm->state == ST_RECORDING) a.stop_rec = true;
        a.power_off = true;
        go(sm, &a, in, ST_OFF, SCR_OFF);
        break;
    case EV_POWER_CHANGED:
    case EV_FILES_SENT:
        want_redraw(sm, &a, in);                    /* icon or count changes, screen stays */
        break;
    case EV_BATTERY:
        /* 0 is a failed reading. On a computer's cable the battery is charging. */
        sm->low_count = in->bat_mv && in->bat_mv < BAT_EMPTY_MV && !in->usb ? sm->low_count + 1 : 0;
        if (sm->low_count >= APP_BAT_LOW_COUNT) {
            if (sm->state == ST_RECORDING) a.stop_rec = true;
            a.power_off = true;
            go(sm, &a, in, ST_OFF, SCR_BAT_LOW);
            break;
        }
        if (abs(in->bat_pct - sm->shown_pct) >= APP_BAT_STEP) want_redraw(sm, &a, in);
        break;
    }
    if (a.redraw) sm->shown_pct = in->bat_pct;
    a.screen = sm->screen;
    return a;
}
