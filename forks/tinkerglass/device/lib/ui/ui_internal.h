/* tg_ui internals shared by ui.c and draw.c. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef TG_UI_INTERNAL_H
#define TG_UI_INTERNAL_H

#include "canvas.h"
#include "tg_life.h"
#include "tg_popup.h"
#ifndef TG_HOST
#include "motion.h"
#endif
#include <pthread.h>
#include <stddef.h>
#include <stdint.h>
#include <sys/stat.h>

#include "tg_ui.h"

typedef struct {
    uint8_t *blob;
    size_t size;
    int line_h, count;
    const uint8_t *table, *data;
} ui_font;

#define UI_FRAMES 3
#define UI_HITS 128
/* pointer travel after a button before hovering takes the selection again */
#define UI_HOVER_SLACK 40

enum { UI_MOTION_TOUCH, UI_MOTION_BACK, UI_MOTION_WHEEL, UI_MOTION_DEVS };

typedef struct { int x, y, w, h; tg_ui_target t; } ui_hit;

/* popup mode: the card the UI shows over itself (core.display), most of the screen */
#define POP_X 340
#define POP_Y 70
#define POP_W 1240
#define POP_H 940

/* exclusive x1/y1; empty when x1 <= x0 */
typedef struct { int x0, y0, x1, y1; } ui_box;
/* one part of a pane (a tab, a row, the hint): a hash of what it draws and where */
typedef struct { uint64_t hash; ui_box box; } ui_part;
#define UI_PARTS 96
#define UI_DAMAGE 4

/* The coverage of one corner of a filled rounded rect (width 0) or of a ring: the other three are the same, mirrored */
#define UI_ROUND 40
#define UI_ROUNDS 6
typedef struct {
    int radius, width, side;         /* side: of the square that the corner takes, 0: not filled in */
    uint8_t from[UI_ROUND], to[UI_ROUND];   /* in each of its rows: the first pixel with any, and the one after the last */
    uint8_t cov[UI_ROUND][UI_ROUND];
} ui_round;

struct tg_ui {
    char app[32];
    uint32_t *px;                    /* canvas */
    ui_canvas mem;                   /* where it lies */
    int canvas;                      /* tg_ui_open_canvas: drawing only, nothing to present */
    int direct;                      /* the app has the canvas pointer: what it changes is not known */
    ui_box clip;                     /* drawing stays inside */
    ui_box damage[UI_DAMAGE];        /* drawn on since the last published popup frame */
    int ndamage;
    int wake;                        /* tg_ui_wake: its number and one more, 0: none */
    const uint64_t *lines;           /* tg_ui_present_lines, while it runs: what of the damage can differ */
    ui_round round[UI_ROUNDS];       /* the last ones that were drawn */
    unsigned rounds;
    int in_pane, rec;                /* drawing a pane; rec: only noting its parts, no pixels */
    int pane_ok;                     /* the canvas still is the last pane, as `part` describes it */
    ui_part part[UI_PARTS], was[UI_PARTS];
    int nparts, nwas;
    const tg_palette *palette;
    tg_palette pal_buf;
    const tg_style *style;
    tg_style style_buf;
    int pal_loaded, style_loaded, pal_warned;   /* loaded: that part came from the palette file */
    long long pal_stamp;
    ui_font font[TG_FONT_COUNT];
    /* buttons */
    int key_fd[2];
    int64_t opened_ms, back_down_ms[2];  /* the goggles' Back, the controller's */
    uint32_t wish;                   /* tg_ui_open_popup_for */
    int early_back;                  /* tg_ui_early_back */
    int held, held_code, holds;      /* tg_ui_held: the direction, the button it came from, and the app has asked for it */
    int key_sounds, sound_fd, sound_warned;
    /* Motion 3 */
#ifndef TG_HOST
    int motion, motion_fd[UI_MOTION_DEVS], motion_watch, grab_warned;   /* watch: inotify on the input nodes */
    int64_t served_ms;
    tgm_touch touch;
#endif
    int pointer;                     /* the pointer is reported, not the trigger's OK */
    int pointing;                    /* the pointer, not a button, moved the selection last */
    int ptr_x, ptr_y, anchored, anchor_x, anchor_y;
    tg_ui_target hover, hit;
    ui_hit hits[UI_HITS];            /* the targets on screen, later ones on top */
    int nhits, scroll_first;
    ui_hit ctl;                      /* the control of the row just drawn (w 0: none) */
    /* GUI-hide lease */
    int lease_fd;
    /* popup mode: shared frame file and its lock (core.display shows it) */
    int popup, popup_fd, popup_lock;
    int pop_x, pop_y, pop_w, pop_h;  /* the card's place: POP_* or tg_ui_open_popup_at's */
    tg_popup_hdr *popup_map;
    size_t popup_len;                /* of the file */
    void *popup_file;                /* the file, where that is not popup_map */
    ui_canvas popup_mem;             /* mem: the frames lie in video memory (tg_popvideo.h), which popup_mem_fd stands for */
    int popup_mem_fd;
    int64_t looked_ms, unseen_ms;    /* popup_look: when last, and since when core.display does not show it (0: it does) */
    int was_seen;                    /* core.display has shown this popup from video memory */
    tg_life *life;                   /* in popup_map, behind the pixels; NULL: no popup */
    pthread_t aside;                 /* tg_life.h's second thread, while aside_fd[1] >= 0 */
    int aside_fd[2];                 /* closing the second ends it */
    long first_tid;                  /* the thread that draws and takes the buttons */
    int stale;                       /* presses went to DJI's menu: no repeat counts before the next press */
    int64_t waited_ms;               /* it last waited for a button */
    int64_t pressed_us;              /* tg_ui_pressed_us */
    int64_t counted_ms;              /* it last gave a sign of life */
    /* display */
    void *ion, *dev, *disp;
    int8_t plane;
    void *desc[UI_FRAMES];
    uint8_t *va[UI_FRAMES];
    int busy[UI_FRAMES];
    uint8_t *nv12;                   /* staging (cached) before the copy to the frame */
    pthread_mutex_t mu;
    uint32_t pushed;
    int dump_n;                      /* host builds */
    int row_box[4];                  /* the selected row of the last tg_ui_pane */
    int row_box_ok;
    int pane_more;                   /* tg_ui_pane_more */
    /* what is on screen as text, for host tools (contract files.ui_state, docs/dev.md "Driving the UI") */
    char *st_view, *st_modal, *st_last, *st_out;
    size_t st_view_n, st_modal_n, st_last_n;
    unsigned st_seq, st_keys, st_dropped;
    int st_live;
    char st_token[64], st_written[64];  /* the host's request (files.ui_state_req) and the one last written for */
    struct stat st_req;
};

void ui_log(tg_ui *ui, char level, const char *fmt, ...) __attribute__((format(printf, 3, 4)));
void ui_hit_add(tg_ui *ui, int x, int y, int w, int h, int zone, int index);
tg_ui_target ui_hit_at(const tg_ui *ui, int x, int y);
void ui_row_box(tg_ui *ui, int index);
/* a held or still queued trigger pull is no click any more */
void ui_touch_cancel(tg_ui *ui);
void ui_pointer_anchor(tg_ui *ui);
void ui_state_pane(tg_ui *ui, const tg_ui_screen *s);
void ui_state_message(tg_ui *ui, const char *title, const char *text);
void ui_state_dropdown(tg_ui *ui, const char *title, const char *const *options, int n, int current, int sel);
void ui_state_dialog(tg_ui *ui, const char *title, const char *text, const char *ok, const char *alt, int danger, int focus);
void ui_state_detail(tg_ui *ui, const char *title, const char *text, int first, int lines);
void ui_state_modal_end(tg_ui *ui);
void ui_state_flush(tg_ui *ui);
void ui_state_poll(tg_ui *ui);
void ui_damage(tg_ui *ui, ui_box b);
int ui_fonts_load(tg_ui *ui, const char *dir);
void ui_fonts_free(tg_ui *ui);

#endif
