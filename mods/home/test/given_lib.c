/* DJI's UI, for given_test.c: what it asks for its background and its letters. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>

const char MxDisplayPortBFHDFont[24], MxDisplayPortBFAutoFont[24], MxDisplayPortINAVHDFont[24], MxDisplayPortINAVAutoFont[24];
const void *last_res;
int reloads, views;

void *EwLoadResource(const void *res, const void *vmt) { (void)vmt; last_res = res; return (void *)res; }
void DuDisplayPortView_onConfigChanged(void *view) { (void)view; views++; }
void DuDisplayPortView__Done(void *view) { (void)view; }
void *ZV902Resources_GetBackgroundExternalBitmap(void *self) { (void)self; return &reloads; }
void DuBitmapExternBitmap_Reload(void *bitmap) { (void)bitmap; reloads++; }

unsigned long EwFntOpen(const void *res) { return (unsigned long)res; }
int EwFntGetGlyphMetrics(void *f, unsigned short code, int *ox, int *oy, int *w, int *h, int *advance) {
    (void)f; (void)code;
    *ox = 1; *oy = 2; *w = 10; *h = 20; *advance = 12;
    return 1;
}
int EwFntIsGlyphAvailable(void *f, unsigned short code) { (void)f; (void)code; return 0; }
int EwFntLoadGlyph(void *f, unsigned short code, void *memory) { (void)f; (void)code; (void)memory; return 7; }
