#include "ogg_opus.h"
#include <string.h>

static uint32_t crc_table[256];
static bool crc_ready;

static void crc_init(void)
{
    for (uint32_t i = 0; i < 256; i++) {
        uint32_t r = i << 24;
        for (int k = 0; k < 8; k++) r = (r & 0x80000000u) ? (r << 1) ^ 0x04C11DB7u : r << 1;
        crc_table[i] = r;
    }
    crc_ready = true;
}

static uint32_t crc_update(uint32_t crc, const uint8_t *d, size_t n)
{
    if (!crc_ready) crc_init();
    while (n--) crc = (crc << 8) ^ crc_table[((crc >> 24) ^ *d++) & 0xFF];
    return crc;
}

uint32_t ogg_crc32(const uint8_t *d, size_t n) { return crc_update(0, d, n); }

static void put32(uint8_t *p, uint32_t v) { p[0] = v; p[1] = v >> 8; p[2] = v >> 16; p[3] = v >> 24; }

/* Emit buffered segments as one page. */
static int emit_page(ogg_opus_t *o, uint8_t type)
{
    if (o->error) return -1;
    uint8_t hdr[27 + 255];
    memcpy(hdr, "OggS", 4);
    hdr[4] = 0;
    hdr[5] = type;
    put32(hdr + 6, (uint32_t)o->granule);
    put32(hdr + 10, (uint32_t)(o->granule >> 32));
    put32(hdr + 14, o->serial);
    put32(hdr + 18, o->seq);
    put32(hdr + 22, 0);
    hdr[26] = (uint8_t)o->nseg;
    memcpy(hdr + 27, o->lacing, o->nseg);
    size_t hlen = 27 + o->nseg;
    uint32_t crc = crc_update(crc_update(0, hdr, hlen), o->body, o->body_len);
    put32(hdr + 22, crc);
    if (o->write(o->ctx, hdr, hlen) != 0 ||
        (o->body_len && o->write(o->ctx, o->body, o->body_len) != 0)) {
        o->error = -1;
        return -1;
    }
    o->seq++;
    o->nseg = 0;
    o->npkt = 0;
    o->body_len = 0;
    return 0;
}

/* Append one packet's lacing + data to the current page buffer (caller checks room). */
static void append(ogg_opus_t *o, const uint8_t *pkt, size_t len)
{
    size_t left = len;
    while (left >= 255) { o->lacing[o->nseg++] = 255; left -= 255; }
    o->lacing[o->nseg++] = (uint8_t)left;
    memcpy(o->body + o->body_len, pkt, len);
    o->body_len += len;
    o->npkt++;
}

void ogg_opus_begin(ogg_opus_t *o, ogg_write_fn w, void *ctx, uint32_t serial, uint32_t input_rate_hz)
{
    memset(o, 0, sizeof(*o));
    o->write = w;
    o->ctx = ctx;
    o->serial = serial;

    uint8_t head[19];
    memcpy(head, "OpusHead", 8);
    head[8] = 1;                          /* version */
    head[9] = 1;                          /* channels */
    head[10] = OGG_OPUS_PRESKIP & 0xFF;
    head[11] = OGG_OPUS_PRESKIP >> 8;
    put32(head + 12, input_rate_hz);
    head[16] = 0; head[17] = 0;           /* output gain */
    head[18] = 0;                         /* mapping family */
    append(o, head, sizeof(head));
    emit_page(o, 0x02);                   /* BOS */

    static const char vendor[] = "epaper-notetaker";
    uint8_t tags[8 + 4 + sizeof(vendor) - 1 + 4];
    memcpy(tags, "OpusTags", 8);
    put32(tags + 8, sizeof(vendor) - 1);
    memcpy(tags + 12, vendor, sizeof(vendor) - 1);
    put32(tags + 12 + sizeof(vendor) - 1, 0);
    append(o, tags, sizeof(tags));
    emit_page(o, 0x00);
}

int ogg_opus_packet(ogg_opus_t *o, const uint8_t *pkt, size_t len, uint32_t samples_48k)
{
    if (o->error) return -1;
    if (len > OGG_OPUS_BODY_MAX) return -1;
    int segs = (int)(len / 255) + 1;
    if (o->nseg + segs > 255 || o->body_len + len > OGG_OPUS_BODY_MAX) {
        if (emit_page(o, 0x00) != 0) return -1;
    }
    append(o, pkt, len);
    o->granule += samples_48k;
    if (o->npkt >= OGG_OPUS_PACKETS_PER_PAGE) return emit_page(o, 0x00);
    return 0;
}

int ogg_opus_flush(ogg_opus_t *o)
{
    if (o->error) return -1;
    return o->nseg ? emit_page(o, 0x00) : 0;
}

int ogg_opus_end(ogg_opus_t *o)
{
    return emit_page(o, 0x04);            /* EOS; may be an empty page */
}
