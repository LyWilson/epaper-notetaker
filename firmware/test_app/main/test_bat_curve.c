#include "unity.h"
#include "bat_curve.h"

TEST_CASE("percentage follows the measured run", "[bat_curve]")
{
    /* Minutes into a recording of 317 minutes until 3.3 V, and the voltage then. */
    static const struct { int min, mv; } run[] = { {60, 3923}, {120, 3808}, {180, 3648}, {240, 3523}, {270, 3477} };
    for (int i = 0; i < 5; i++) TEST_ASSERT_INT_WITHIN(2, 100 - run[i].min * 100 / 317, bat_curve_pct(run[i].mv));
    TEST_ASSERT_EQUAL(100, bat_curve_pct(4200));
    TEST_ASSERT_EQUAL(0, bat_curve_pct(BAT_EMPTY_MV));
    TEST_ASSERT_EQUAL(0, bat_curve_pct(2520));
    for (int mv = 2500; mv < 4200; mv++) TEST_ASSERT_TRUE(bat_curve_pct(mv) <= bat_curve_pct(mv + 1));
}
