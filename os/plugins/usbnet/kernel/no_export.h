/* SPDX-License-Identifier: GPL-2.0-or-later */
/*
 * tg_ecm: the USB function "ecm" (an Ethernet adapter as macOS, iPadOS and Linux know it) for a kernel that was built without it.
 *
 * Nothing here is ours but this file and the Makefile: f_ecm.c, u_ether.c and their headers are Linux 5.4.123, unchanged. DJI's kernel
 * has a u_ether of its own inside, for RNDIS, whose private header is not public. So this module brings its own copy, and this
 * file, in front of each source, takes the exports out: the kernel refuses a second export of the same name.
 */
#include <linux/export.h>
#undef EXPORT_SYMBOL_GPL
#define EXPORT_SYMBOL_GPL(name)
