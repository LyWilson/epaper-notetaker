#pragma once
/* Line-based maintenance console over USB-Serial-JTAG (COM15).
 * Commands: PING | LS [dir] | INFO | FORMAT YES | REC <seconds> <gain_db> | GET <path>
 * Replies are lines starting with "@@". GET streams: "@@FILE <name> <size>\n" <raw bytes> "@@END <crc32hex>\n". */
void devctl_run(void);   /* never returns */
