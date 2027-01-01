//! theme.rs for the programs in C: forks/tinkerglass/device/sdk/tg_theme.h. theme.sh writes it, nothing on the goggles does.

/// Every colour of `theme` that is written out there, as THEME_<name>
pub fn header(theme: &str) -> String {
    let colour = |line: &str| {
        let (name, value) = line.strip_prefix("pub const ")?.strip_suffix(';')?.split_once(": u32 = 0x")?;
        Some(format!("#define THEME_{name} 0x{}u\n", value.replace('_', "")))
    };
    let all: String = theme.lines().filter_map(colour).collect();
    format!(
        "/* The colours of Home, 0xAARRGGBB. Made from rust/home/src/theme.rs by rust/flock/theme.sh: change them there, not here.\n \
         * SPDX-License-Identifier: AGPL-3.0-or-later */\n#ifndef TG_THEME_H\n#define TG_THEME_H\n\n{all}\n\
         /* `color`, but so much of 255 of it */\n#define THEME_OVER(alpha, color) ((uint32_t)(alpha) << 24 | ((color) & 0xffffffu))\n\n#endif\n"
    )
}

#[cfg(test)]
mod tests {
    use super::header;
    use crate::theme;

    #[test]
    fn the_header_in_c_is_of_these_colours() {
        let of = |file: &str| std::fs::read_to_string(format!("{}/../{file}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let made = header(&of("home/src/theme.rs"));
        assert!(made.contains(&format!("#define THEME_ACCENT 0x{:08x}u\n", theme::ACCENT)));
        assert!(made.contains(&format!("#define THEME_ANALOG_TAG 0x{:08x}u\n", theme::ANALOG_TAG)));
        assert!(made == of("../forks/tinkerglass/device/sdk/tg_theme.h"), "rust/flock/theme.sh makes it anew");
    }
}
