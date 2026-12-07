//! Design system for OpenOffice: Apple-inspired typography and layout tokens,
//! platform system fonts, vector icons, interruptible springs, and touch controls.

pub mod fonts;
pub mod icons;
pub mod spring;
pub mod tokens;
pub mod widgets;

pub use fonts::{install_system_fonts, medium_family, semibold_family};
pub use spring::{project_momentum, rubberband, Spring};
pub use tokens::{apply_theme, Palette, Radius, Spacing, TypeScale};
