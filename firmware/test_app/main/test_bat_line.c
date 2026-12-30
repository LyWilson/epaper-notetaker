#include "unity.h"
#include "bat_line.h"

TEST_CASE("battery line with and without a clock", "[bat_line]")
{
    char out[64];
    struct tm t = { .tm_year = 2026 - 1900, .tm_mon = 11, .tm_mday = 29, .tm_hour = 14, .tm_min = 2 };
    bat_line_make(out, sizeof(out), &t, 3600, "rec", 3912);
    TEST_ASSERT_EQUAL_STRING("2026-12-29 14:02:00,3600,rec,3912\n", out);
    bat_line_make(out, sizeof(out), NULL, 60, "idle", 4051);
    TEST_ASSERT_EQUAL_STRING(",60,idle,4051\n", out);
}
