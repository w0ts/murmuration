/* DJI's UI, for ask_test.c: its aircraft list and its pairing page, as read in libew_gls.so of fw 01.00.1600. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <string.h>

enum { SELECTED = 0x230, PENDING = 0x234, TABLE = 0x238, LENGTH = 0x26c, BUTTON = 0xe38 };
static char list[0x280], dialog[0xe40];
static int pair_object[4];
int question, type_set, type_sets, ops[16], nops, triggers;      /* what the test looks at */
char DuStatusMenugUavSwitchDataSource, __vmt_DuStatusMenuUavSwitchDataSource, DeviceVTgPairFrequency, __vmt_DeviceVTPairFrequency;
static int *at(char *p, int o) { return (int *)(void *)(p + o); }

void *EwGetAutoObject(void *what, void *vmt) { (void)vmt; return what == &DeviceVTgPairFrequency ? (void *)pair_object : what == &DuStatusMenugUavSwitchDataSource ? list : (void *)0; }
int DuStatusMenuUavSwitchDataSource_OnGetToSetUavType(void *self) { return *at(self, SELECTED); }
void DuStatusMenuUavSwitchDataSource_OnSetToSetUavType(void *self, int i) {
    if (*at(self, SELECTED) == i) return;
    *at(self, PENDING) = i;
    question = 1;
}
void DeviceVTPairFrequency_OnSetOp(void *self, int op) { *(int *)self = op; if (nops < 16) ops[nops++] = op; }
void DuStatusMenuUavSwitchDataSource_onCommit(void *self, void *box) {
    if (!*at(box, BUTTON)) return;
    type_set = *at(self, TABLE + 4 * *at(self, PENDING));
    type_sets++;
    *at(self, PENDING) = -1;
}
static int tile;
void MxBindableBaseRadioGroupMenuItem_onActivate(void *self, void *sender) {
    (void)self; (void)sender;
    if (DuStatusMenuUavSwitchDataSource_OnGetToSetUavType(list) != tile) DuStatusMenuUavSwitchDataSource_OnSetToSetUavType(list, tile);
}
int _ZN20RemoteControlManager20triggerPairFrequencyEv(void *self) { (void)self; triggers++; return 0; }

int keys, touches, closed;
int CoreRoot__DriveKeyboardHitting(void *root, int key, unsigned short sign, unsigned char down) { (void)root; (void)sign; keys += down; return key; }
int CoreRoot__DriveMultiTouchHitting(void *root, unsigned char down, int finger, unsigned long at) { (void)root; (void)finger; touches += down; return (int)at; }
void MxBindableAbstractMenu_Dismiss(void *self) { (void)self; closed++; }
void MxBindableMenuController_DismissAllMenus(void *self) { (void)self; closed++; }
void MxBindableMenuController_HideAllMenus(void *self, unsigned char hide) { (void)self; closed += hide; }

/* The user */
int ui_key(int key, int down) { return CoreRoot__DriveKeyboardHitting(list, key, 0, (unsigned char)down); }
int ui_touch(int down) { return CoreRoot__DriveMultiTouchHitting(list, (unsigned char)down, 0, 77); }
void ui_closes(int how) { if (how == 0) MxBindableAbstractMenu_Dismiss(list); else if (how == 1) MxBindableMenuController_DismissAllMenus(list); else MxBindableMenuController_HideAllMenus(list, how == 2); }

void ui_reset(void) {
    memset(list, 0, sizeof list);
    for (int i = 0; i < 4; i++) *at(list, TABLE + 4 * i) = 100 + i;
    *at(list, LENGTH) = 4;
    *at(list, PENDING) = -1;
    question = type_set = type_sets = nops = triggers = 0;
}
void ui_press_tile(int i) { tile = i; MxBindableBaseRadioGroupMenuItem_onActivate(&tile, list); }
void ui_answer(int yes) { question = 0; *at(dialog, BUTTON) = yes; DuStatusMenuUavSwitchDataSource_onCommit(list, dialog); }
void ui_pair(int op) { DeviceVTPairFrequency_OnSetOp(pair_object, op); }
void ui_shorter(void) { *at(list, LENGTH) = 1; }
int ui_button(void) { return _ZN20RemoteControlManager20triggerPairFrequencyEv(list); }
