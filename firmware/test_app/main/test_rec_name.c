#include <string.h>
#include <time.h>
#include "unity.h"
#include "rec_name.h"

static const char *taken[4];
static bool exists_stub(const char *p)
{
    for (int i = 0; i < 4 && taken[i]; i++) if (strcmp(p, taken[i]) == 0) return true;
    return false;
}

static struct tm sample_tm(void)
{
    struct tm t = {0};
    t.tm_year = 2026 - 1900; t.tm_mon = 11; t.tm_mday = 14;
    t.tm_hour = 14; t.tm_min = 2; t.tm_sec = 3;
    return t;
}

TEST_CASE("filename basic", "[rec_name]")
{
    memset(taken, 0, sizeof(taken));
    char out[48]; struct tm t = sample_tm();
    rec_name_make(out, &t, exists_stub);
    TEST_ASSERT_EQUAL_STRING("/sdcard/rec/20261214_140203.opus", out);
}

TEST_CASE("filename collision", "[rec_name]")
{
    memset(taken, 0, sizeof(taken));
    taken[0] = "/sdcard/rec/20261214_140203.opus";
    taken[1] = "/sdcard/rec/20261214_140203_2.opus";
    char out[48]; struct tm t = sample_tm();
    rec_name_make(out, &t, exists_stub);
    TEST_ASSERT_EQUAL_STRING("/sdcard/rec/20261214_140203_3.opus", out);
}
