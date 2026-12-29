/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include "channels.h"

#include <string.h>

#define END { 0, 0 }
#define LEN(a) ((int)(sizeof(a) / sizeof *(a)))

static const channel FPV_58[] = {
    { "A1", 5865 }, { "A2", 5845 }, { "A3", 5825 }, { "A4", 5805 }, { "A5", 5785 }, { "A6", 5765 }, { "A7", 5745 }, { "A8", 5725 }, END,
    { "B1", 5733 }, { "B2", 5752 }, { "B3", 5771 }, { "B4", 5790 }, { "B5", 5809 }, { "B6", 5828 }, { "B7", 5847 }, { "B8", 5866 }, END,
    { "E1", 5705 }, { "E2", 5685 }, { "E3", 5665 }, { "E4", 5645 }, { "E5", 5885 }, { "E6", 5905 }, { "E7", 5925 }, { "E8", 5945 }, END,
    { "F1", 5740 }, { "F2", 5760 }, { "F3", 5780 }, { "F4", 5800 }, { "F5", 5820 }, { "F6", 5840 }, { "F7", 5860 }, { "F8", 5880 }, END,
    { "R1", 5658 }, { "R2", 5695 }, { "R3", 5732 }, { "R4", 5769 }, { "R5", 5806 }, { "R6", 5843 }, { "R7", 5880 }, { "R8", 5917 },
};
static const channel FPVOS[] = { { "CH 23", 5740 }, { "CH 24", 5770 }, { "CH 25", 5805 }, { "CH 15", 5839 } };
static const channel HDZERO[] = {
    { "R1", 5658 }, { "R2", 5695 }, { "R3", 5732 }, { "R4", 5769 }, { "R5", 5806 }, { "R6", 5843 }, { "R7", 5880 }, { "R8", 5917 }, END,
    { "E1", 5705 }, { "F1", 5740 }, { "F2", 5760 }, { "F4", 5800 }, END,
    { "L4", 5473 }, { "L5", 5510 }, { "L6", 5547 }, { "L7", 5584 }, { "L8", 5621 },
};

const source SOURCES[SRC_COUNT] = {
    [SRC_DJI]    = { "none", "DJI", "DJI menus and drones", 0, 0, "", 22 },
    [SRC_ANALOG] = { "analog", "Analog", "5.8 GHz analog video", FPV_58, LEN(FPV_58), "R5", 28 },
    [SRC_FPVOS]  = { "fpvos", "fpvOS", "Digital link, one-time pairing", FPVOS, LEN(FPVOS), "CH 15", 25 },
    [SRC_HDZERO] = { "open_ofdm", "HDZero", "OpenOFDM, receive only", HDZERO, LEN(HDZERO), "R1", 25 },
};

int source_of(const char *id) {
    for (int i = 0; i < SRC_COUNT; i++) if (!strcmp(SOURCES[i].id, id)) return i;
    return !strcmp(id, ENGINE_RAVEN) ? SRC_ANALOG : -1;
}

int channel_mhz(int src, const char *label) {
    for (int i = 0; i < SOURCES[src].nch; i++)
        if (SOURCES[src].ch[i].label && !strcmp(SOURCES[src].ch[i].label, label)) return SOURCES[src].ch[i].mhz;
    return 0;
}
