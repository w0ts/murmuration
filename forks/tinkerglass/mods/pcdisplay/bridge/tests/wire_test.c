// SPDX-License-Identifier: AGPL-3.0-or-later
/* Messages whose id or video is no bytes field are refused: their view would lead out of the message. */
#include "bridge.h"
#include <assert.h>
#include <stdio.h>

static int decode(const uint8_t *b, size_t n) {
    eyepiece_rpc_v1_Envelope message;
    ep_bytes_t video, id;
    return ep_wire_decode(b, n, &message, &video, &id);
}

int main(void) {
    const uint8_t good[] = { 0x0a, 1, '7', 0xc2, 3, 2, 8, 9 };                /* id "7", gui_alpha 9 */
    const uint8_t number_id[] = { 0x08, '7', 0xc2, 3, 2, 8, 9 };              /* id as a number */
    const uint8_t ping[] = { 0x9a, 3, 0 }, ping_id[] = { 0x08, 1, 0x9a, 3, 0 };
    assert(decode(good, sizeof good) == 0);
    assert(decode(ping, sizeof ping) == 0);
    assert(decode(number_id, sizeof number_id) == -1);
    assert(decode(ping_id, sizeof ping_id) == -1);
    puts("wire tests passed");
    return 0;
}
