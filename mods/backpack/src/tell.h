// SPDX-License-Identifier: AGPL-3.0-or-later
/* `backpack serve`: what the run knows and what the radio wants, line by line to the program that started it, which
 * decides and shows. Never a phrase, a key or an address. Without `serve` nothing is written.
 *   status <tone>|<value>|<detail>      as Home's card
 *   listens 0|1    heard <n>  others <n>  calls <n>     frames since it listens
 *   wifi <MHz>                          another Wi-Fi beside this one, 0 none
 *   head off|waits|sends|silent
 *   link on|off|unknown                 whether the radio has an aircraft
 *   channel <MHz> <name or -> <0|1>     1: it may be the radio's memory, not a press now
 *   record <0|1> <delay in s> <0|1> */
#ifndef BACKPACK_TELL_H
#define BACKPACK_TELL_H

typedef enum { FACT_STATUS, FACT_LISTENS, FACT_HEARD, FACT_OTHERS, FACT_CALLS, FACT_WIFI, FACT_HEAD, FACT_LINK, FACTS } fact_t;

void tell_on(void);         /* standard output takes them from here on */
int tells(void);
void fact(fact_t which, const char *fmt, ...) __attribute__((format(printf, 2, 3)));    /* only when it is new */
void tell_wish(const char *fmt, ...) __attribute__((format(printf, 1, 2)));
#endif
