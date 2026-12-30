#include "unity.h"
#include "app_sm.h"

static app_inputs_t ok_in(void) { return (app_inputs_t){ .sd_present = true, .display_busy = false, .bat_pct = 80, .pending = 0 }; }

TEST_CASE("press idle starts", "[app_sm]")
{
    app_sm_t sm; app_sm_init(&sm);
    app_inputs_t in = ok_in();
    app_actions_t a = app_sm_step(&sm, EV_PRESS, 5000, &in);
    TEST_ASSERT_TRUE(a.start_rec);
    TEST_ASSERT_TRUE(a.redraw);
    TEST_ASSERT_EQUAL(SCR_REC, a.screen);
    TEST_ASSERT_EQUAL(ST_RECORDING, sm.state);
}

TEST_CASE("press recording stops", "[app_sm]")
{
    app_sm_t sm; app_sm_init(&sm);
    app_inputs_t in = ok_in();
    app_sm_step(&sm, EV_PRESS, 5000, &in);
    app_actions_t a = app_sm_step(&sm, EV_PRESS, 6000, &in);
    TEST_ASSERT_TRUE(a.stop_rec);
    TEST_ASSERT_EQUAL(SCR_IDLE, a.screen);
    TEST_ASSERT_EQUAL(ST_IDLE, sm.state);
}

TEST_CASE("press within 1s ignored", "[app_sm]")
{
    app_sm_t sm; app_sm_init(&sm);
    app_inputs_t in = ok_in();
    app_sm_step(&sm, EV_PRESS, 5000, &in);
    app_actions_t a = app_sm_step(&sm, EV_PRESS, 5600, &in);
    TEST_ASSERT_FALSE(a.start_rec || a.stop_rec || a.redraw || a.sleep);
    TEST_ASSERT_EQUAL(ST_RECORDING, sm.state);
}

TEST_CASE("press during refresh", "[app_sm]")
{
    app_sm_t sm; app_sm_init(&sm);
    app_inputs_t in = ok_in();
    in.display_busy = true;
    app_actions_t a = app_sm_step(&sm, EV_PRESS, 5000, &in);
    TEST_ASSERT_TRUE(a.start_rec);
    TEST_ASSERT_FALSE(a.redraw);
    in.display_busy = false;
    a = app_sm_step(&sm, EV_REFRESH_DONE, 5300, &in);
    TEST_ASSERT_TRUE(a.redraw);
    TEST_ASSERT_EQUAL(SCR_REC, a.screen);
}

TEST_CASE("sd missing refuses", "[app_sm]")
{
    app_sm_t sm; app_sm_init(&sm);
    app_inputs_t in = ok_in();
    in.sd_present = false;
    app_actions_t a = app_sm_step(&sm, EV_PRESS, 5000, &in);
    TEST_ASSERT_FALSE(a.start_rec);
    TEST_ASSERT_EQUAL(SCR_SD_MISSING, a.screen);
    TEST_ASSERT_EQUAL(ST_ERROR, sm.state);
    in.sd_present = true;
    a = app_sm_step(&sm, EV_PRESS, 7000, &in);
    TEST_ASSERT_TRUE(a.start_rec);
}

TEST_CASE("write error stops cleanly", "[app_sm]")
{
    app_sm_t sm; app_sm_init(&sm);
    app_inputs_t in = ok_in();
    app_sm_step(&sm, EV_PRESS, 5000, &in);
    app_actions_t a = app_sm_step(&sm, EV_SD_FULL, 9000, &in);
    TEST_ASSERT_TRUE(a.stop_rec);
    TEST_ASSERT_EQUAL(SCR_SD_FULL, a.screen);
}

TEST_CASE("minute tick redraws only when recording", "[app_sm]")
{
    app_sm_t sm; app_sm_init(&sm);
    app_inputs_t in = ok_in();
    TEST_ASSERT_FALSE(app_sm_step(&sm, EV_TICK_MINUTE, 1000, &in).redraw);
    app_sm_step(&sm, EV_PRESS, 5000, &in);
    TEST_ASSERT_TRUE(app_sm_step(&sm, EV_TICK_MINUTE, 65000, &in).redraw);
}

TEST_CASE("power change redraws current screen", "[app_sm]")
{
    app_sm_t sm; app_sm_init(&sm);
    app_inputs_t in = ok_in();
    app_actions_t a = app_sm_step(&sm, EV_POWER_CHANGED, 1000, &in);
    TEST_ASSERT_TRUE(a.redraw);
    TEST_ASSERT_EQUAL(SCR_IDLE, a.screen);
    app_sm_step(&sm, EV_PRESS, 5000, &in);
    a = app_sm_step(&sm, EV_POWER_CHANGED, 9000, &in);
    TEST_ASSERT_TRUE(a.redraw);
    TEST_ASSERT_FALSE(a.start_rec || a.stop_rec);
    TEST_ASSERT_EQUAL(SCR_REC, a.screen);
}

TEST_CASE("power off stops recording and shows off screen", "[app_sm]")
{
    app_sm_t sm; app_sm_init(&sm);
    app_inputs_t in = ok_in();
    app_sm_step(&sm, EV_PRESS, 5000, &in);
    app_actions_t a = app_sm_step(&sm, EV_POWER_OFF, 9000, &in);
    TEST_ASSERT_TRUE(a.stop_rec);
    TEST_ASSERT_TRUE(a.power_off);
    TEST_ASSERT_TRUE(a.redraw);
    TEST_ASSERT_EQUAL(SCR_OFF, a.screen);
    a = app_sm_step(&sm, EV_PRESS, 12000, &in);          /* nothing after off */
    TEST_ASSERT_FALSE(a.start_rec || a.redraw);
}

TEST_CASE("power off during refresh still draws off screen", "[app_sm]")
{
    app_sm_t sm; app_sm_init(&sm);
    app_inputs_t in = ok_in();
    in.display_busy = true;
    app_actions_t a = app_sm_step(&sm, EV_POWER_OFF, 1000, &in);
    TEST_ASSERT_TRUE(a.power_off);
    TEST_ASSERT_FALSE(a.redraw);
    in.display_busy = false;
    a = app_sm_step(&sm, EV_REFRESH_DONE, 1500, &in);
    TEST_ASSERT_TRUE(a.redraw);
    TEST_ASSERT_EQUAL(SCR_OFF, a.screen);
}

TEST_CASE("battery change reaches the idle screen", "[app_sm]")
{
    app_sm_t sm; app_sm_init(&sm);
    app_inputs_t in = ok_in();
    sm.shown_pct = in.bat_pct;
    in.bat_pct = 79;                                /* wavering reading: leave the panel alone */
    TEST_ASSERT_FALSE(app_sm_step(&sm, EV_BATTERY, 1000, &in).redraw);
    in.bat_pct = 78;
    app_actions_t a = app_sm_step(&sm, EV_BATTERY, 2000, &in);
    TEST_ASSERT_TRUE(a.redraw);
    TEST_ASSERT_EQUAL(SCR_IDLE, a.screen);
    TEST_ASSERT_FALSE(app_sm_step(&sm, EV_BATTERY, 3000, &in).redraw);
    in.bat_pct = 85;                                /* charging, while the panel is busy: drawn afterwards */
    in.display_busy = true;
    TEST_ASSERT_FALSE(app_sm_step(&sm, EV_BATTERY, 4000, &in).redraw);
    in.display_busy = false;
    TEST_ASSERT_TRUE(app_sm_step(&sm, EV_REFRESH_DONE, 5000, &in).redraw);
    TEST_ASSERT_FALSE(app_sm_step(&sm, EV_BATTERY, 6000, &in).redraw);
}

TEST_CASE("empty battery saves the recording and switches off", "[app_sm]")
{
    app_sm_t sm; app_sm_init(&sm);
    app_inputs_t in = ok_in();
    app_sm_step(&sm, EV_PRESS, 5000, &in);
    in.bat_mv = 3290;
    TEST_ASSERT_FALSE(app_sm_step(&sm, EV_BATTERY, 6000, &in).power_off);
    TEST_ASSERT_FALSE(app_sm_step(&sm, EV_BATTERY, 21000, &in).power_off);
    in.display_busy = true;                         /* the screen says why, even when it is busy at first */
    app_actions_t a = app_sm_step(&sm, EV_BATTERY, 36000, &in);
    TEST_ASSERT_TRUE(a.stop_rec && a.power_off);
    TEST_ASSERT_FALSE(a.redraw);
    TEST_ASSERT_FALSE(app_sm_step(&sm, EV_PRESS, 37000, &in).start_rec);
    in.display_busy = false;
    a = app_sm_step(&sm, EV_REFRESH_DONE, 38000, &in);
    TEST_ASSERT_TRUE(a.redraw);
    TEST_ASSERT_EQUAL(SCR_BAT_LOW, a.screen);
}

TEST_CASE("a dip, a failed reading or the cable does not switch off", "[app_sm]")
{
    app_sm_t sm; app_sm_init(&sm);
    app_inputs_t in = ok_in();
    static const uint32_t mv[] = { 3290, 3290, 3310, 3290, 3290, 0, 3290, 3290 };
    for (int i = 0; i < 8; i++) {
        in.bat_mv = mv[i];
        TEST_ASSERT_FALSE(app_sm_step(&sm, EV_BATTERY, 15000 * i, &in).power_off);
    }
    in.usb = true;
    for (int i = 0; i < 5; i++) TEST_ASSERT_FALSE(app_sm_step(&sm, EV_BATTERY, 200000 + i, &in).power_off);
}
