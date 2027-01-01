/* Back pressed at any time since power-on. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef TG_PRESSED_H
#define TG_PRESSED_H
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* How often the key's line has reported since the kernel started, from /proc/interrupts: "<n>: <cpu 0> <cpu 1> ... <chip> <pin> Edge <name>".
 * Both edges of every press count, whenever it came and whoever listened. -1: cannot be read, or there is no such line. */
static long pressed_count(const char *file, const char *name) {
    char line[512];
    long sum = -1;
    FILE *f = fopen(file, "re");
    if (!f) return -1;
    while (sum < 0 && fgets(line, sizeof line, f)) {
        line[strcspn(line, "\n")] = 0;
        const char *last = strrchr(line, ' ');
        char *at = strchr(line, ':'), *end;
        if (!at || !last || strcmp(last + 1, name)) continue;
        sum = 0;
        for (at++;; at = end) {
            const long v = strtol(at, &end, 10);
            if (end == at || (*end && *end != ' ')) break;      /* the chip's name */
            sum += v;
        }
    }
    fclose(f);
    return sum;
}

#endif
