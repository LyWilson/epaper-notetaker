#pragma once
/* Line-based maintenance console over USB-Serial-JTAG (COM15).
 * Commands: PING | STATUS | BAT | TIME y m d h m s wday | LS [dir] | INFO | GET <path> [off len] | CRC <path>
 *           SENT <path> <crc32hex> | FORMAT YES | REC <seconds> <gain_db> | RECOPUS | RECSTART | FAILAFTER
 * STATUS: "@@OK status <version> rec <path or ->".
 * SENT: the computer has a good copy; the file moves from /rec to /sent. Nothing is ever deleted.
 * Replies are lines starting with "@@". GET streams: "@@FILE <name> <size>\n" <raw bytes> "@@END <crc32hex>\n". */
void devctl_run(void);   /* never returns */
void devctl_set_sent_cb(void (*cb)(void));   /* after a recording was filed away */
