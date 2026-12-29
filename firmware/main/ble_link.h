#pragma once
/* Bluetooth LE link: the devctl console as a byte stream over one GATT service.
 *   e90a1000-2a5b-4b7e-9c3d-1f2a4b5c6d7e  service
 *   e90a1001-...  write:  command lines
 *   e90a1002-...  notify: answers and file bytes, in order
 * Only paired computers get answers, and pairing only works for a minute after PAIR was sent over
 * the USB cable: whoever holds the recorder decides. Pairings survive a power-off (NVS). */
#include <stdbool.h>

#define BLE_LINK_NAME "ePaper Recorder"

void ble_link_start(void);           /* the recorder works without Bluetooth if this fails */
bool ble_link_ready(void);
void ble_link_allow_pairing(void);
