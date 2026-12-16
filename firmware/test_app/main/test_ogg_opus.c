#define _GNU_SOURCE
#include <stdlib.h>
#include <string.h>
#include "unity.h"
#include "ogg_opus.h"
#include "ref_page.h"

/* memory sink */
typedef struct { uint8_t *buf; size_t len, cap; } sink_t;
static int sink_write(void *ctx, const uint8_t *d, size_t n)
{
    sink_t *s = ctx;
    if (s->len + n > s->cap) return -1;
    memcpy(s->buf + s->len, d, n); s->len += n; return 0;
}
static sink_t new_sink(void) { sink_t s = { malloc(200000), 0, 200000 }; return s; }

typedef struct { size_t off, len; uint8_t type; uint64_t granule; uint32_t seq; bool crc_ok; } page_t;
static uint32_t rd32(const uint8_t *p) { return p[0] | p[1] << 8 | p[2] << 16 | (uint32_t)p[3] << 24; }

/* parse complete pages only; returns count */
static int parse(const uint8_t *d, size_t n, page_t *pg, int max)
{
    int c = 0; size_t i = 0;
    while (i + 27 <= n && c < max) {
        if (memcmp(d + i, "OggS", 4) != 0) break;
        int ns = d[i + 26];
        if (i + 27 + ns > n) break;
        size_t body = 0;
        for (int k = 0; k < ns; k++) body += d[i + 27 + k];
        size_t L = 27 + ns + body;
        if (i + L > n) break;
        uint8_t *tmp = malloc(L); memcpy(tmp, d + i, L); memset(tmp + 22, 0, 4);
        pg[c].crc_ok = ogg_crc32(tmp, L) == rd32(d + i + 22);
        free(tmp);
        pg[c].off = i; pg[c].len = L; pg[c].type = d[i + 5];
        pg[c].granule = rd32(d + i + 6) | (uint64_t)rd32(d + i + 10) << 32;
        pg[c].seq = rd32(d + i + 18);
        c++; i += L;
    }
    return c;
}

static ogg_opus_t oo;
static uint8_t pkt[40];

TEST_CASE("crc matches ffmpeg reference page", "[ogg]")
{
    TEST_ASSERT_EQUAL_HEX32(REF_PAGE_CRC, ogg_crc32(REF_PAGE, sizeof(REF_PAGE)));
}

TEST_CASE("head pages", "[ogg]")
{
    sink_t s = new_sink();
    ogg_opus_begin(&oo, sink_write, &s, 1234, 16000);
    page_t pg[4]; int n = parse(s.buf, s.len, pg, 4);
    TEST_ASSERT_EQUAL(2, n);
    TEST_ASSERT_TRUE(pg[0].crc_ok && pg[1].crc_ok);
    TEST_ASSERT_EQUAL_HEX8(0x02, pg[0].type);
    const uint8_t *h = s.buf + pg[0].off + 28;          /* 27 header + 1 lacing byte */
    TEST_ASSERT_EQUAL_MEMORY("OpusHead", h, 8);
    TEST_ASSERT_EQUAL(1, h[8]);                          /* version */
    TEST_ASSERT_EQUAL(1, h[9]);                          /* channels */
    TEST_ASSERT_EQUAL(16000, rd32(h + 12));              /* input rate */
    TEST_ASSERT_NOT_NULL(memmem(s.buf + pg[1].off, pg[1].len, "OpusTags", 8));
    free(s.buf);
}

TEST_CASE("page every 50 packets", "[ogg]")
{
    sink_t s = new_sink();
    ogg_opus_begin(&oo, sink_write, &s, 1, 16000);
    for (int i = 0; i < 120; i++) TEST_ASSERT_EQUAL(0, ogg_opus_packet(&oo, pkt, sizeof(pkt), 960));
    page_t pg[8]; int n = parse(s.buf, s.len, pg, 8);
    TEST_ASSERT_EQUAL(4, n);                             /* 2 head + 2 audio */
    TEST_ASSERT_EQUAL_UINT64(100 * 960, pg[3].granule);
    free(s.buf);
}

TEST_CASE("end sets eos, contiguous seq", "[ogg]")
{
    sink_t s = new_sink();
    ogg_opus_begin(&oo, sink_write, &s, 1, 16000);
    for (int i = 0; i < 75; i++) ogg_opus_packet(&oo, pkt, sizeof(pkt), 960);
    TEST_ASSERT_EQUAL(0, ogg_opus_end(&oo));
    page_t pg[8]; int n = parse(s.buf, s.len, pg, 8);
    TEST_ASSERT_TRUE(n >= 4);
    TEST_ASSERT_TRUE(pg[n - 1].type & 0x04);
    TEST_ASSERT_EQUAL_UINT64(75 * 960, pg[n - 1].granule);
    for (int i = 0; i < n; i++) { TEST_ASSERT_EQUAL(i, pg[i].seq); TEST_ASSERT_TRUE(pg[i].crc_ok); }
    free(s.buf);
}

TEST_CASE("truncated file keeps valid prefix", "[ogg]")
{
    sink_t s = new_sink();
    ogg_opus_begin(&oo, sink_write, &s, 1, 16000);
    for (int i = 0; i < 300; i++) {
        ogg_opus_packet(&oo, pkt, sizeof(pkt), 960);
        if (i % 50 == 49) ogg_opus_flush(&oo);
    }
    page_t full[16]; int nf = parse(s.buf, s.len, full, 16);
    size_t cut = full[nf - 1].off + full[nf - 1].len / 2;   /* inside last page */
    page_t pg[16]; int n = parse(s.buf, cut, pg, 16);
    TEST_ASSERT_EQUAL(nf - 1, n);
    for (int i = 0; i < n; i++) TEST_ASSERT_TRUE(pg[i].crc_ok);
    free(s.buf);
}

TEST_CASE("write error propagates", "[ogg]")
{
    sink_t s = { malloc(100), 0, 100 };                     /* too small for head pages */
    ogg_opus_begin(&oo, sink_write, &s, 1, 16000);
    TEST_ASSERT_EQUAL(-1, ogg_opus_flush(&oo) | oo.error);
    free(s.buf);
}
