/* wait_lib.c: a made-up DJI UI: its link, its list of aircraft, and the thread that asks the radio. As read in fw 01.00.1600: when the
 * radio does not answer, everything stays as it was. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <pthread.h>
#include <stdint.h>
#include <string.h>
#include <unistd.h>

int fake_radio = 1, fake_there, fake_row;       /* it answers; an aircraft is there; the chosen row */
static int g_linked, g_table[13] = { 140, 152, 0 };
static char g_list[0x280], g_status[8];
void *DuOSDgCommonStatus, *__vmt_DuOSDCommonStatus, *DuStatusMenugUavSwitchDataSource, *__vmt_DuStatusMenuUavSwitchDataSource;

void *EwGetAutoObject(void *what, void *class) {
    (void)class;
    if (what == &DuOSDgCommonStatus) return g_status;
    memcpy(g_list + 0x230, &fake_row, sizeof fake_row);
    memcpy(g_list + 0x238, g_table, 0x34);
    memcpy(g_list + 0x26c, &(int){ 13 }, sizeof(int));
    return g_list;
}
int DuOSDCommonStatus_OnGetIsUavConnectedProp(void *s) { (void)s; return g_linked; }
int DuOSDCommonStatus_OnGetIsMotorUpProp(void *s) { (void)s; return 0; }
int CoreRoot__DoesNeedUpdate(void *root) { (void)root; return 0; }
int DeviceVTSignalQualityDown_Push(int v) { return v; }
int DeviceVTSignalQualityDown_PushData(int v) { return v; }

int _ZN11HdvtManager17modemRequestStateERh(void *self, uint8_t *state) {
    (void)self;
    *state = !fake_radio ? 0xff : fake_there ? 4 : 6;
    return fake_radio;
}

static void *monitor(void *arg) {
    uint8_t state;
    for (;; usleep(500000)) if (_ZN11HdvtManager17modemRequestStateERh(arg, &state)) g_linked = state == 4;
    return NULL;
}
void fake_begin(void) { pthread_t t; if (pthread_create(&t, NULL, monitor, NULL) == 0) pthread_detach(t); }
