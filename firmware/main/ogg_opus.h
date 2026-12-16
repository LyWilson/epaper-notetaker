#pragma once
/* Minimal Ogg Opus writer (RFC 3533 + RFC 7845). Pure C, no ESP-IDF deps. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef int (*ogg_write_fn)(void *ctx, const uint8_t *data, size_t len); /* 0 ok, -1 err */

#define OGG_OPUS_PACKETS_PER_PAGE 50     /* 1 s of 20 ms frames */
#define OGG_OPUS_BODY_MAX         8192
#define OGG_OPUS_PRESKIP          312

typedef struct {
    ogg_write_fn write;
    void *ctx;
    uint32_t serial;
    uint32_t seq;          /* next page sequence number */
    uint64_t granule;      /* 48 kHz samples through last buffered packet */
    int error;             /* sticky: -1 after any write failure */
    int nseg;
    int npkt;
    size_t body_len;
    uint8_t lacing[255];
    uint8_t body[OGG_OPUS_BODY_MAX];
} ogg_opus_t;

uint32_t ogg_crc32(const uint8_t *d, size_t n);
void ogg_opus_begin(ogg_opus_t *o, ogg_write_fn w, void *ctx, uint32_t serial, uint32_t input_rate_hz);
int  ogg_opus_packet(ogg_opus_t *o, const uint8_t *pkt, size_t len, uint32_t samples_48k);
int  ogg_opus_flush(ogg_opus_t *o);
int  ogg_opus_end(ogg_opus_t *o);
