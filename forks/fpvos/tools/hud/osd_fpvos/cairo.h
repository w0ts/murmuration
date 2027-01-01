/* records the cairo calls of betaflight_glyphs.cpp; bake.py draws them with a real cairo */
#pragma once
#include <cstdio>
#include <cstdlib>
typedef struct { int id; } cairo_t;
typedef struct { int id; } cairo_surface_t;
typedef struct { double x_bearing, y_bearing, width, height, x_advance, y_advance; } cairo_text_extents_t;
enum { CAIRO_FORMAT_ARGB32, CAIRO_FONT_SLANT_NORMAL = 0, CAIRO_FONT_WEIGHT_NORMAL = 0, CAIRO_FONT_WEIGHT_BOLD = 1, CAIRO_OPERATOR_CLEAR = 0, CAIRO_OPERATOR_OVER = 2 };
static int next_id = 1;
static inline cairo_surface_t* cairo_image_surface_create(int, int w, int h) { auto s = new cairo_surface_t{next_id++}; printf("S %d %d %d\n", s->id, w, h); return s; }
static inline cairo_t* cairo_create(cairo_surface_t* s) { return new cairo_t{s->id}; }
static inline void cairo_destroy(cairo_t*) {}
static inline void cairo_surface_destroy(cairo_surface_t*) {}
#define OP0(n) static inline void cairo_##n(cairo_t* c) { printf("O %d " #n "\n", c->id); }
#define OPD(n, params, fmt, ...) static inline void cairo_##n params { printf("O %d " #n fmt "\n", c->id, __VA_ARGS__); }
OP0(fill) OP0(stroke) OP0(paint) OP0(close_path) OP0(new_sub_path) OP0(save) OP0(restore) OP0(identity_matrix)
OPD(move_to, (cairo_t* c, double x, double y), " %f %f", x, y)
OPD(line_to, (cairo_t* c, double x, double y), " %f %f", x, y)
OPD(scale, (cairo_t* c, double x, double y), " %f %f", x, y)
OPD(translate, (cairo_t* c, double x, double y), " %f %f", x, y)
OPD(rotate, (cairo_t* c, double a), " %f", a)
OPD(rectangle, (cairo_t* c, double x, double y, double w, double h), " %f %f %f %f", x, y, w, h)
OPD(arc, (cairo_t* c, double x, double y, double r, double a, double b), " %f %f %f %f %f", x, y, r, a, b)
OPD(arc_negative, (cairo_t* c, double x, double y, double r, double a, double b), " %f %f %f %f %f", x, y, r, a, b)
OPD(set_line_width, (cairo_t* c, double w), " %f", w)
OPD(set_font_size, (cairo_t* c, double w), " %f", w)
OPD(set_operator, (cairo_t* c, int o), " %d", o)
OPD(set_source_rgb, (cairo_t* c, double r, double g, double b), " %f %f %f", r, g, b)
OPD(set_source_rgba, (cairo_t* c, double r, double g, double b, double a), " %f %f %f %f", r, g, b, a)
static inline void cairo_set_dash(cairo_t* c, const double* d, int n, double off) { printf("O %d set_dash %f", c->id, off); for (int i = 0; i < n; i++) printf(" %f", d[i]); puts(""); }
static inline void cairo_select_font_face(cairo_t* c, const char*, int, int w) { printf("O %d select_font_face %d\n", c->id, w); }
static inline void cairo_show_text(cairo_t* c, const char* t) { printf("O %d show_text ", c->id); for (; *t; t++) printf("%02x", (unsigned char)*t); puts(""); }
static inline void cairo_text_extents(cairo_t* c, const char* t, cairo_text_extents_t* e) {
    printf("E %d ", c->id); for (; *t; t++) printf("%02x", (unsigned char)*t); puts(""); fflush(stdout);
    if (scanf("%lf %lf %lf %lf %lf %lf", &e->x_bearing, &e->y_bearing, &e->width, &e->height, &e->x_advance, &e->y_advance) != 6) exit(1);
}
