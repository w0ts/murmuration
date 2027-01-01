/* Stands for DJI's UI and its media service, as far as dji_ours.c looks at them. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <string.h>

#define EXPORT __attribute__((visibility("default")))

/* An object is its class first, then one value */
typedef struct { void *class; int value; } object;
#define OBJECT(name, class_) EXPORT int __vmt_##class_; EXPORT object name = { &__vmt_##class_, 0 };
OBJECT(DeviceVTgDebug, DeviceVTDebug)
OBJECT(DeviceVTgSignalQuality, DeviceVTSignalQuality)
OBJECT(DeviceFlycontrolgOsdBatteryPush, DeviceFlycontrolOsdBatteryPush)
OBJECT(DeviceMiscgGlassBattery, DeviceMiscGlassBattery)
OBJECT(DeviceDisplaygBrightness, DeviceDisplayBrightness)
OBJECT(DeviceFanControlgState, DeviceFanControlState)
OBJECT(DeviceDisplaygHDRSwitch, DeviceDisplayHDRSwitch)

EXPORT void *EwGetAutoObject(void *o, void *class) { return *(void **)o == class ? o : 0; }
#define GET(name) EXPORT int name(void *o) { return ((object *)o)->value; }
GET(DeviceVTDebug_OnGetBitRate)
GET(DeviceVTSignalQuality_OnGetDown)
GET(DeviceFlycontrolOsdBatteryPush_OnGetBattery)
GET(DeviceMiscGlassBattery_OnGetPercent)
GET(DeviceDisplayBrightness_OnGetLevel)
GET(DeviceFanControlState_OnGetLockToMaxSpeedStatus)

EXPORT unsigned char DeviceDisplayHDRSwitch_OnGetState(void *o) { return (unsigned char)((object *)o)->value; }

EXPORT int dji_refuses, dji_sent;
#ifndef WITHOUT_ENHANCED      /* a version of DJI's UI that has the switch, but nothing that sets it */
/* DJI may set the brightness after it */
EXPORT void DeviceDisplayHDRSwitch_OnSetState(void *o, int v) {
    dji_sent++;
    if (dji_refuses) return;
    ((object *)o)->value = v;
    DeviceDisplaygBrightness.value = 5;
}
#endif
EXPORT void DeviceDisplayBrightness_OnSetLevel(void *o, int v) { dji_sent++; if (!dji_refuses) ((object *)o)->value = v; }
EXPORT void DeviceFanControlState_OnSetLockToMaxSpeedStatus(void *o, int v) { dji_sent++; if (!dji_refuses) ((object *)o)->value = v; }

/* The root holds the picture's view, and that holds the signs */
typedef struct { void *class; int opacity, n; void *views[6]; } group;
EXPORT int __vmt_DuOSDView, __vmt_DuOSDFPVBitRateVertical, __vmt_DuOSDHDSignalStrengthGroup, __vmt_DuOSDGlassBatteryIndicator, __vmt_DuNotificationViewView;
EXPORT group dji_rate = { &__vmt_DuOSDFPVBitRateVertical, 255, 0, { 0 } }, dji_signal = { &__vmt_DuOSDHDSignalStrengthGroup, 200, 0, { 0 } },
             dji_battery = { &__vmt_DuOSDGlassBatteryIndicator, 255, 0, { 0 } }, dji_warning = { &__vmt_DuNotificationViewView, 255, 0, { 0 } };
EXPORT group dji_osd = { &__vmt_DuOSDView, 255, 4, { &dji_rate, &dji_warning, &dji_signal, &dji_battery } };
EXPORT group dji_root = { 0, 255, 2, { &dji_warning, &dji_osd } };
EXPORT int CoreGroup_CountViews(void *g) { return ((group *)g)->n; }
EXPORT void *CoreGroup_GetViewAtIndex(void *g, int i) { return ((group *)g)->views[i]; }
EXPORT int CoreGroup_OnGetOpacity(void *g) { return ((group *)g)->opacity; }
EXPORT void CoreGroup__OnSetOpacity(void *g, int v) { ((group *)g)->opacity = v; }

EXPORT unsigned dji_heard;
EXPORT void _ZN19MediaServiceManager31onLiveviewDisplayLatencyChangedEPvj(void *self, unsigned us) { (void)self; dji_heard = us; }
