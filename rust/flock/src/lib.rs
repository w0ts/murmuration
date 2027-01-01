//! The evening behind Home's pages, its blur and its grain. Nothing but arithmetic: it knows no file, no screen and no setting.

mod blue;
pub mod blur;
pub mod grain;
pub mod sky;
/// Home's own colours: the skies are among them
#[path = "../../home/src/theme.rs"]
pub mod theme;
pub mod theme_h;
