/*
 * fpvos_country_test.c: where the radio's loader takes the goggles' country from: s2_detect_region_block() of service/s2_loader.c, which is only
 * built for the goggles, so it is cut out of it into s2_country.inc (.github/workflows/ci.yml). DJI's calibration file or nothing: never Android's
 * settings, which only say the language.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#define _GNU_SOURCE
#undef NDEBUG
#include <assert.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "fpvos_tx_pwr.h"

#include "tg_fpvos_contract.h"

#define CALI_DIR "cali/"
#define TG_PATH_CONFIG "config" /* the settings: FPVOS_SETTINGS instead */
uint32_t s2_detect_region_block(char cc_out[4]);
#include "s2_country.inc"

static void put(const char *cc, size_t n) {
    char b[0x60] = "SDRH";
    memcpy(b + 0x52, cc, 2u);
    FILE *f = fopen(CALI_DIR "cp_nvram.bin", "w");
    assert(f && fwrite(b, 1, n, f) == n && fclose(f) == 0);
}

int main(int argc, char **argv) {
    char cc[4], dir[] = "/tmp/fpvos_country_XXXXXX", text[4096];
    /* the source has nothing of Android's country */
    FILE *f = fopen(argc > 1 ? argv[1] : "service/s2_loader.c", "r");
    assert(f);
    while (fgets(text, sizeof text, f)) assert(!strstr(text, "sys.country") && !strstr(text, "boot.country") && !strstr(text, "locale"));
    assert(fclose(f) == 0 && mkdtemp(dir) && chdir(dir) == 0 && mkdir("cali", 0700) == 0);
    assert(!setenv("LANG", "en_US.UTF-8", 1) && !setenv("LC_ALL", "en_US.UTF-8", 1)); /* English is no country */
    assert(s2_detect_region_block(cc) == FPVOS_TX_REGION_CE && !strcmp(cc, "--") && s2_detect_region_block(NULL) == FPVOS_TX_REGION_CE);
    static const struct { const char *cc, *is; uint32_t blk; } T[] = {
        { "US", "US", FPVOS_TX_REGION_FCC }, { "CA", "CA", FPVOS_TX_REGION_FCC }, { "PR", "PR", FPVOS_TX_REGION_FCC }, { "DE", "DE", FPVOS_TX_REGION_CE },
        { "CN", "CN", FPVOS_TX_REGION_CE }, { "U1", "--", FPVOS_TX_REGION_CE }, { "\0S", "--", FPVOS_TX_REGION_CE },
    };
    for (size_t i = 0; i < sizeof T / sizeof *T; i++) {
        put(T[i].cc, 0x60);
        assert(s2_detect_region_block(cc) == T[i].blk && !strcmp(cc, T[i].is));
    }
    /* the FCC limit cannot be chosen by a line in the file: the country's holds */
    assert(!setenv("FPVOS_SETTINGS", "set", 1));
    static const struct { const char *text; uint32_t blk; } S[] = {
        { "fcc_power=1\n", FPVOS_TX_REGION_CE }, { "fcc_power=0\n", FPVOS_TX_REGION_CE }, { "xfcc_power=1\nfcc_powers=1\n", FPVOS_TX_REGION_CE }, { "", FPVOS_TX_REGION_CE },
    };
    put("DE", 0x60);
    for (size_t i = 0; i < sizeof S / sizeof *S; i++) {
        f = fopen("set", "w");
        assert(f && fputs(S[i].text, f) >= 0 && fclose(f) == 0);
        assert(s2_detect_region_block(cc) == S[i].blk && !strcmp(cc, "DE"));
    }
    assert(!unlink("set"));
    put("US", 0x53); /* cut off */
    assert(s2_detect_region_block(cc) == FPVOS_TX_REGION_CE && !strcmp(cc, "--"));
    assert(!unlink(CALI_DIR "cp_nvram.bin") && !rmdir("cali") && !rmdir(dir));
    puts("fpvos_country_test: ok");
    return 0;
}
