/* A receiver as Home's strip meets it: when it draws its own signs, by its own rule (radio_signs.h), each 200 ms as Analog.
 *   hud_receiver <the card's lock>     a letter each round on stdout: 1 it draws, 0 not
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <fcntl.h>
#include <unistd.h>
#include "radio_signs.h"

int main(int argc, char **argv) {
    const int lock = argc > 1 ? open(argv[1], O_RDWR | O_CREAT | O_CLOEXEC, 0644) : -1;
    radio_card card = { 0 };
    if (lock < 0) return 1;
    for (;; usleep(200000)) {
        const radio_strip s = radio_strip_now();
        if (write(STDOUT_FILENO, radio_card_step(&card, lock, &s, 1, 0, radio_ms()) ? "1" : "0", 1) != 1) return 0;
    }
}
