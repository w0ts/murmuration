#include "msp/betaflight_glyphs.hpp"
#include <cstdio>
int main() {
    const int tw = 36, th = 54; /* a 53x20 cell of 1920x1080 */
    for (int code = 1; code < 256; code++) {
        const auto cell = BetaflightGlyphs::measure_cell(code, tw, th);
        cairo_surface_t* s = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, cell.width, th);
        cairo_t* cr = cairo_create(s);
        BetaflightGlyphs::draw_cell(cr, code, tw, th);
        printf("D %d %d %d %f\n", s->id, code, cell.width, cell.advance);
    }
}
