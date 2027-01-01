#include <assert.h>
#include <stdio.h>
#include "fpvos_capgap.h"

int main(void) {
    fpvos_capgap g = { 0 };
    uint64_t t = 1000000u;
    for (int i = 0; i < 60; i++) fpvos_capgap_add(&g, t += 16666u, 0u);
    fpvos_capgap_count c = fpvos_capgap_take(&g);
    assert(c.arrived == 60u && !c.unsent && !c.lost);
    fpvos_capgap_add(&g, t += 2u * 16666u, 0u); /* one never sent */
    fpvos_capgap_add(&g, t += 3u * 16666u, 1u); /* two lost */
    fpvos_capgap_add(&g, t += 16666u, 1u);
    c = fpvos_capgap_take(&g);
    assert(c.arrived == 3u && c.unsent == 1u && c.lost == 2u);
    for (int i = 0; i < 100; i++) fpvos_capgap_add(&g, t += 33333u, 1u); /* a slower mode: learnt */
    (void)fpvos_capgap_take(&g);
    fpvos_capgap_add(&g, t += 33333u, 1u);
    c = fpvos_capgap_take(&g);
    assert(!c.unsent && !c.lost);
    fpvos_capgap_add(&g, 5u, 1u); /* the air unit started anew */
    fpvos_capgap_add(&g, 0u, 1u); /* no capture time */
    c = fpvos_capgap_take(&g);
    assert(c.arrived == 1u && !c.unsent);
    puts("fpvos_capgap_test: OK");
    return 0;
}
