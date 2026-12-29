/* The second of DJI's two libraries, made up: all of it is in fake_hal.c.   SPDX-License-Identifier: AGPL-3.0-or-later */
int fake_decstrm(void *v, void *req);
int duss_hal_vdec_decstrm(void *v, void *req);
int duss_hal_attach_vdec(void);
int duss_hal_detach_vdec(void);
int duss_hal_vdec_decstrm(void *v, void *req) { return fake_decstrm(v, req); }
int duss_hal_attach_vdec(void) { return 0; }
int duss_hal_detach_vdec(void) { return 0; }
