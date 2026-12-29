/* Stands for DJI's list of aircraft (Select Aircraft), as DuStatusMenu has it on 01.00.1600. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stddef.h>
#include <string.h>

#define EXPORT __attribute__((visibility("default")))
EXPORT int dji_source[0x100];
EXPORT int DuStatusMenugUavSwitchDataSource, __vmt_DuStatusMenuUavSwitchDataSource, dji_status_object;
static int g_row[16];

EXPORT void *EwGetAutoObject(void *ref, void *class) { (void)class; return ref == &DuStatusMenugUavSwitchDataSource ? (void *)dji_source : (void *)&dji_status_object; }
EXPORT int DuStatusMenuUavSwitchDataSource_OnGetToSetUavType(void *self) { return ((int *)self)[0x230 / 4]; }
EXPORT void *DuStatusMenuUavSwitchItemMenuDataSource_At(void *self, int row) { (void)self; return row >= 0 && row < dji_source[0x26c / 4] ? &g_row[row] : NULL; }
