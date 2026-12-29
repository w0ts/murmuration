/* Stands for DJI's UI, as far as clean.c looks at it. SPDX-License-Identifier: AGPL-3.0-or-later */
#include "clean_lib.h"

#define CLASS(name, of) __attribute__((visibility("default"))) const class __vmt_##name = { 0, 0, of };
CLASS(CoreGroup, 0)
CLASS(ViewsImage, 0)
CLASS(CoreGesture, 0)
#define GROUP(name) CLASS(name, &__vmt_CoreGroup)
CLASS(MxBindableIndexedImage, &__vmt_ViewsImage)
GROUP(DuOSDView) GROUP(DuOSDOALayer) GROUP(DuOSDAuxiliaryLineView) GROUP(DuSafetyFrameSafetyFrameView) GROUP(DuOSDGlassBatteryIndicator)
GROUP(DuOSDRecordAndCapture) GROUP(DuOSDRecordIndicators) GROUP(DuOSDSDStateGroup) GROUP(DuNotificationViewView) GROUP(DuNotificationViewCapsule)
GROUP(DuNotificationViewToast) GROUP(DuOSDFPVBitRateVertical) GROUP(DuDisplayPortView) GROUP(DuOSDRecStateGroupWithTime)
GROUP(DuOSDScreenRecordIcon) GROUP(DuNoviceGuidanceBubbleHintController)
CLASS(DeviceMiscGlassBattery, 0)

#define VIEW(name, class_, opacity_, ...) view name = { .class = &__vmt_##class_, .opacity = opacity_, .visible = 1, \
    .n = sizeof((view *[]){ 0, __VA_ARGS__ }) / sizeof(view *) - 1, .views = { __VA_ARGS__ } };
VIEW(cross, ViewsImage, 255) VIEW(mode, MxBindableIndexedImage, 255) VIEW(lines, DuOSDAuxiliaryLineView, 180) VIEW(frame, DuSafetyFrameSafetyFrameView, 255)
VIEW(rate, DuOSDFPVBitRateVertical, 255) VIEW(port, DuDisplayPortView, 255) VIEW(icon, CoreGesture, 77)
VIEW(card_time, CoreGroup, 255) VIEW(card_icon, MxBindableIndexedImage, 255) VIEW(no_storage, CoreGroup, 255) VIEW(rec, DuOSDRecStateGroupWithTime, 255)
VIEW(card, DuOSDSDStateGroup, 255, &card_time, &card_icon) VIEW(uav_card, DuOSDSDStateGroup, 255, &no_storage)
VIEW(signs, DuOSDRecordIndicators, 255, &card, &uav_card, &rec) VIEW(record, DuOSDRecordAndCapture, 255, &signs)
VIEW(level_text, CoreGroup, 255) VIEW(level_icon, MxBindableIndexedImage, 200) VIEW(battery, DuOSDGlassBatteryIndicator, 255, &level_text, &level_icon)
VIEW(recorder, DuOSDScreenRecordIcon, 255) VIEW(tip, CoreGroup, 255) VIEW(tips, DuNoviceGuidanceBubbleHintController, 255, &tip)
VIEW(osd, DuOSDView, 255, &recorder, &icon, &cross, &mode, &lines, &frame, &rate, &port, &record, &battery)
VIEW(oa_part, CoreGroup, 255) VIEW(oa, DuOSDOALayer, 255, &oa_part)
VIEW(capsule, DuNotificationViewCapsule, 255) VIEW(toast, DuNotificationViewToast, 255) VIEW(notes, DuNotificationViewView, 255, &capsule, &toast)
VIEW(root, CoreGroup, 255, &osd, &oa, &notes, &tips)
__typeof__(DeviceMiscgGlassBattery) DeviceMiscgGlassBattery = { &__vmt_DeviceMiscGlassBattery, 99 };

int CoreGroup_CountViews(view *g) { return g->n; }
void *CoreGroup_GetViewAtIndex(view *g, int i) { return g->views[i]; }
int CoreGroup_OnGetOpacity(view *g) { return g->opacity; }
void CoreGroup__OnSetOpacity(view *g, int v) { g->opacity = v; }
void ViewsImage_OnSetOpacity(view *g, int v) { g->opacity = v; }
void CoreGroup__OnSetVisible(view *g, unsigned char v) { g->visible = v; }
void *EwGetAutoObject(void *o, void *of) { return *(void **)o == of ? o : 0; }
int DeviceMiscGlassBattery_OnGetPercent(void *o) { return ((__typeof__(DeviceMiscgGlassBattery) *)o)->percent; }

note connecting = { .kind = 6, .code = 16 }, failed = { .kind = 8, .code = 12 }, hot = { .kind = 8, .code = 3 }, *capsule_note, *toast_note, *shown_note;
void DuNotificationViewCapsule_UpdateCaption(view *self, note *n) { self->visible = n != 0; }
void DuNotificationViewToast_PopUpWithNotification(view *self, note *n) { (void)self; shown_note = n; }
