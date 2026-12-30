#pragma once
#include <stdbool.h>
#include <stddef.h>
/* Line-based console over USB-Serial-JTAG (COM15) and, for the harmless part of it, Bluetooth (ble_link.h).
 * Commands: PING | STATUS | BAT | TIME y m d h m s wday | LS [dir] | INFO | GET <path> [off len] | CRC <path>
 *           SENT <path> <crc32hex> | FORMAT YES | REC <seconds> <gain_db> | RECOPUS | RECSTART | FAILAFTER
 *           BATLOG ON|OFF (USB only: battery measurement, batlog.h)
 *           PAIR (USB only: lets a computer pair over Bluetooth for a minute) | HEAP
 * STATUS: "@@OK status <version> rec <path or ->[ ble]"; "ble" when Bluetooth works.
 * SENT: the computer has a good copy; the file moves from /rec to /sent. Nothing is ever deleted.
 * Replies are lines starting with "@@". GET streams: "@@FILE <name> <size>\n" <raw bytes> "@@END <crc32hex>\n". */
void devctl_run(void);   /* never returns */
void devctl_set_sent_cb(void (*cb)(void));   /* after a recording was filed away */

typedef struct {
    bool (*write)(const void *data, size_t n);   /* false: the other side is gone */
    void (*end)(void);                           /* after each answer; may be NULL */
    bool wireless;                               /* fewer commands, and recording comes first */
} devctl_io_t;
void devctl_handle(const devctl_io_t *io, char *line);   /* run one command, answer on io */
