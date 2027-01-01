// SPDX-License-Identifier: AGPL-3.0-or-later
/* The goggles' own Wi-Fi as a receiver and sender of ESP-NOW frames: DJI's driver, quietened, holding channel 1. */
#ifndef BACKPACK_RADIO_H
#define BACKPACK_RADIO_H
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

#include "ring.h"

#define RADIO_BUSY (-2)         /* DJI's or the network mod's Wi-Fi holds the radio */

#define RADIO_STUCK (-3)        /* as -1, and what was changed could not be given back: radio_recover tries again */

/* run: the mod's run directory, for the driver copy. 0 listening, RADIO_BUSY, or -1 or RADIO_STUCK with the reason in err */
int radio_open(const uint8_t uid[6], const char *run, char *err, size_t n);

/* fn is called by each radio_open that is about to change something, before it does; not when the radio is busy. Unless
 * it returns 0 nothing is changed and the opening fails */
void radio_before_change(int (*fn)(void));

/* 1: another Wi-Fi that starts is noticed by events; 0: it is looked for every guard_ms, as not all can be watched */
int radio_events(void);

/* 1: the next radio_open leaves wlan* to Network and listens on an interface of its own beside it. The first one has to come up
 * before Network, which may start, stop and start again from then on; later ones also while Network runs, as long as the
 * copy of the driver is still loaded. 0 (the default): one or the other */
void radio_beside(int on);

/* 1: the next radio_open may be beside a Network that runs. 0 (the default): not then, Network has to start again after it.
 * Never done on the goggles so far: the driver resets the chip when one of the questions for it has no answer within 3 s */
void radio_again(int on);
/* Another bind phrase, say: earlier bad tries of that no longer count */
void radio_again_anew(void);

/* 1: the last radio_open said RADIO_BUSY only because Network has just started or looks for its access point: it is
 * joined by itself soon */
int radio_waits(void);

/* 1: the next radio_open beside another Wi-Fi can send, as an access point. The driver has one of those: the other Wi-Fi
 * cannot be a hotspot then, and Network has to start after it. 0 (the default): a group owner, which only listens; nothing gets out, whoever sends */
void radio_sends(int on);

/* How many frames the chip took since the opening; -1 once it did not take one within 0.1 s */
int radio_taken(void);

/* The channel another Wi-Fi has beside the listening, MHz; 0 none, or not beside. On another one than the radio's the
 * chip goes to and fro between the two, and what is said meanwhile on the other is lost */
int radio_wifi_mhz(void);

/* fn takes each ESP-NOW frame of another sender that radio_receive comes across (RING_FRAME bytes); NULL: nobody */
void radio_others(void (*fn)(const uint8_t *frame));

/* fn says whether the driver may be unloaded and loaded now (1); asked right before each. While it says no, what is
 * loaded stays, and radio_recover answers RADIO_BUSY */
void radio_may_change(int (*fn)(void));

/* fn says whether anything may be sent (1). Asked every guard_ms while listening, apart from the loop, which can wait for
 * the chip: at the first no the interface that sends is gone, and radio_receive says RADIO_BUSY */
void radio_may_send(int (*fn)(void));

/* From a signal handler, for good: a radio_open in progress stops waiting and fails */
void radio_cancel(void);

/* frame: RING_FRAME bytes. A frame's length (802.11, no FCS), 0 none (then it sleeps ms after its reads), RADIO_BUSY once another
 * Wi-Fi has started, -1 the radio is lost */
int radio_receive(uint8_t *frame, int ms);

/* An MSP packet to the radio's backpack, from any thread, the way radio_address set: 0 sent, -1 not (no radio,
 * or refused) */
int radio_send(const uint8_t *msp, size_t n);

/* The same to everyone (broadcast) or to the UID, whatever radio_address says: for the asks that find the way */
int radio_send_to(const uint8_t *msp, size_t n, int broadcast);

/* The way radio_send goes from now: to everyone (1) or to the UID (0, the default) */
void radio_address(int broadcast);

/* The radio's frames since radio_open; also after radio_close */
ring_count_t radio_count(void);

/* Gives the radio back: unloads the copy, unless another Wi-Fi is using it by now. -1: the interface could not be
 * made a station again, or the drivers not changed back */
int radio_close(void);
/* From any process while no run holds the radio: gives back what an earlier run left. 0 nothing is left of it,
 * RADIO_BUSY not yet (a run or a recovery holds the radio, or another Wi-Fi runs on the copy of the driver), -1
 * something stayed. patient: for asking again and again: it does not wait for the lock, and another Wi-Fi must have
 * been gone for quiet_ms, so that one switched off and on is not met halfway */
int radio_recover(const char *run, int patient);
/* Which other Wi-Fi runs now, Network's or DJI's; another number once one came or went. After a radio_open */
int radio_other_wifi(void);
/* Who has the radio when it is busy, for the page: the network mod, or else DJI's Wi-Fi */
const char *radio_holder(void);

#endif
