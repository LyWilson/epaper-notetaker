#include "ui.h"
#include <stdio.h>
#include <string.h>
#include "fonts.h"

static uint8_t *g_fb;

static void px(int x, int y)
{
    if (x < 0 || y < 0 || x >= EPD_W || y >= EPD_H) return;
    g_fb[y * (EPD_W / 8) + (x >> 3)] &= (uint8_t)~(0x80 >> (x & 7));   /* black */
}

static void rect(int x, int y, int w, int h) { for (int j = y; j < y + h; j++) for (int i = x; i < x + w; i++) px(i, j); }
static void frame(int x, int y, int w, int h) { rect(x, y, w, 1); rect(x, y + h - 1, w, 1); rect(x, y, 1, h); rect(x + w - 1, y, 1, h); }
static void disc(int cx, int cy, int r) { for (int j = -r; j <= r; j++) for (int i = -r; i <= r; i++) if (i * i + j * j <= r * r) px(cx + i, cy + j); }

static const char *utf8_next(const char *s, uint16_t *cp)
{
    const uint8_t *u = (const uint8_t *)s;
    if (u[0] < 0x80) { *cp = u[0]; return s + 1; }
    if ((u[0] & 0xE0) == 0xC0 && u[1]) { *cp = ((u[0] & 0x1F) << 6) | (u[1] & 0x3F); return s + 2; }
    if ((u[0] & 0xF0) == 0xE0 && u[1] && u[2]) { *cp = ((u[0] & 0x0F) << 12) | ((u[1] & 0x3F) << 6) | (u[2] & 0x3F); return s + 3; }
    *cp = '?'; return s + 1;
}

static const glyph_t *find(const font_t *f, uint16_t cp)
{
    for (int i = 0; i < f->count; i++) if (f->glyphs[i].cp == cp) return &f->glyphs[i];
    for (int i = 0; i < f->count; i++) if (f->glyphs[i].cp == '?') return &f->glyphs[i];
    return NULL;
}

static int text_width(const font_t *f, const char *s)
{
    int w = 0; uint16_t cp;
    while (*s) { s = utf8_next(s, &cp); const glyph_t *g = find(f, cp); if (g) w += g->w; }
    return w;
}

static int text(const font_t *f, int x, int y, const char *s)
{
    uint16_t cp;
    while (*s) {
        s = utf8_next(s, &cp);
        const glyph_t *g = find(f, cp);
        if (!g) continue;
        int stride = (g->w + 7) / 8;
        const uint8_t *b = f->bitmap + g->off;
        for (int j = 0; j < f->h; j++)
            for (int i = 0; i < g->w; i++)
                if (b[j * stride + i / 8] & (0x80 >> (i % 8))) px(x + i, y + j);
        x += g->w;
    }
    return x;
}

static void text_center(const font_t *f, int y, const char *s) { text(f, (EPD_W - text_width(f, s)) / 2, y, s); }

/* Lightning bolt, 9x14, top-left at (x, y). */
static void bolt(int x, int y)
{
    static const uint16_t rows[14] = { 0x0F0, 0x0E0, 0x1E0, 0x1C0, 0x3C0, 0x3FE, 0x7FC, 0x0F8, 0x0F0, 0x0E0, 0x1C0, 0x180, 0x300, 0x200 };
    for (int j = 0; j < 14; j++) for (int i = 0; i < 11; i++) if (rows[j] & (0x400 >> i)) px(x + i, y + j);
}

static bool g_usb;

static void battery(int pct)
{
    char b[8];
    snprintf(b, sizeof(b), "%d%%", pct);
    int tw = text_width(&font_small, b);
    int x = EPD_W - 6 - tw;
    text(&font_small, x, 8, b);
    int bx = x - 30;                                  /* icon: 22x12 body + 3x6 tip */
    frame(bx, 12, 22, 12);
    if (g_usb) bolt(bx - 14, 11);
    rect(bx + 22, 15, 3, 6);
    int fill = (pct * 18 + 50) / 100;
    if (fill > 0) rect(bx + 2, 14, fill, 8);
}

static void header(const char *label, bool rec_dot)
{
    int x = 8;
    if (rec_dot) { disc(x + 9, 20, 9); x += 24; }
    else { frame(x + 2, 13, 14, 14); x += 24; }
    text(&font_big, x, 4, label);
    rect(0, 40, EPD_W, 2);
}

void ui_render(ui_screen_t s, const ui_data_t *d, uint8_t fb[EPD_FB_BYTES])
{
    g_fb = fb;
    g_usb = d->usb;
    memset(fb, 0xFF, EPD_FB_BYTES);
    char line[32];
    switch (s) {
    case SCR_IDLE:
        header("PRÊT", false);
        battery(d->bat_pct);
        text_center(&font_big, 70, "Appuyer pour");
        text_center(&font_big, 104, "enregistrer");
        rect(0, 160, EPD_W, 1);
        snprintf(line, sizeof(line), "%u à envoyer", d->pending);
        text_center(&font_small, 170, line);
        break;
    case SCR_REC:
        header("REC", true);
        battery(d->bat_pct);
        snprintf(line, sizeof(line), "%lu:%02lu", (unsigned long)(d->rec_s / 3600), (unsigned long)(d->rec_s / 60 % 60));
        text_center(&font_timer, 60, line);
        text_center(&font_small, 124, "heures : minutes");
        rect(0, 160, EPD_W, 1);
        text_center(&font_small, 170, "Appuyer = stop");
        break;
    case SCR_SD_MISSING:
    case SCR_SD_FULL:
        header("ERREUR", false);
        battery(d->bat_pct);
        text_center(&font_big, 75, "Carte SD");
        text_center(&font_big, 110, s == SCR_SD_FULL ? "pleine" : "absente");
        text_center(&font_small, 170, "Appuyer pour réessayer");
        break;
    case SCR_BAT_LOW:
        header("BATTERIE", false);
        battery(d->bat_pct);
        text_center(&font_big, 75, "Batterie");
        text_center(&font_big, 110, "faible");
        text_center(&font_small, 170, "Brancher le câble USB");
        break;
    case SCR_OFF:
        text_center(&font_big, 70, "Éteint");
        text_center(&font_small, 120, "Appuyer sur PWR");
        text_center(&font_small, 144, "pour allumer");
        break;
    case SCR_BOOTING:
        text_center(&font_big, 84, "Démarrage…");
        break;
    }
}
