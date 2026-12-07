//! Design system for OpenOffice: graphite paper-on-desk tokens, vector icons,
//! interruptible springs, momentum projection, and touch-first controls.

pub mod icons;
pub mod spring;
pub mod tokens;
pub mod widgets;

pub use spring::{project_momentum, rubberband, Spring};
pub use tokens::{apply_theme, Palette, Radius, Spacing, TypeScale};
