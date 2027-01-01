/* Stand-in for DJI's UI in the host test of djinote.c: what it says of its link, and its question to the radio.
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdint.h>
int fake_ui, fake_motors, fake_radio;           /* fake_ui -1: no object; fake_radio -1: no answer */
int DuOSDgCommonStatus, __vmt_DuOSDCommonStatus;
void *EwGetAutoObject(void *a, void *b) { return fake_ui >= 0 && a == &DuOSDgCommonStatus && b == &__vmt_DuOSDCommonStatus ? &fake_ui : 0; }
int DuOSDCommonStatus_OnGetIsUavConnectedProp(void *s) { return *(int *)s; }
int DuOSDCommonStatus_OnGetIsMotorUpProp(void *s) { (void)s; return fake_motors; }
int _ZN11HdvtManager17modemRequestStateERh(void *self, uint8_t *state) { (void)self; if (fake_radio < 0) return 0; *state = (uint8_t)fake_radio; return 1; }
