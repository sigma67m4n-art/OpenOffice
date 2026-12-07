//! Color, spacing, radius, and type tokens on a 4 px grid, following Apple's
//! grouped surface hierarchy and optical typography scale.

use egui::{Color32, CornerRadius, FontFamily, FontId, Shadow, Stroke, Style, TextStyle, Visuals};
use sniff::Family;

use crate::fonts::{medium_family, semibold_family};

pub struct Spacing;
impl Spacing {
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 8.0;
    pub const MD: f32 = 12.0;
    pub const LG: f32 = 16.0;
    pub const EDGE: f32 = 20.0;
    pub const XL: f32 = 24.0;
    pub const XXL: f32 = 32.0;
    pub const TOUCH_ROW: f32 = 44.0;
    pub const TOP_BAR: f32 = 52.0;
}

pub struct Radius;
impl Radius {
    pub const TAG: f32 = 8.0;
    pub const CONTROL: f32 = 12.0;
    pub const BUTTON: f32 = 14.0;
    pub const CARD: f32 = 16.0;
    pub const PILL: f32 = 24.0;
}

pub struct TypeScale;
impl TypeScale {
    pub const CAPTION: f32 = 12.0;
    pub const META: f32 = 13.0;
    pub const SECONDARY: f32 = 14.0;
    pub const BODY: f32 = 16.0;
    pub const NAV_TITLE: f32 = 17.0;
    pub const TITLE: f32 = 22.0;
    pub const LARGE_TITLE: f32 = 34.0;

    pub fn large_title() -> FontId {
        FontId::new(Self::LARGE_TITLE, semibold_family())
    }

    pub fn title() -> FontId {
        FontId::new(Self::TITLE, semibold_family())
    }

    pub fn nav_title() -> FontId {
        FontId::new(Self::NAV_TITLE, medium_family())
    }

    pub fn body_medium() -> FontId {
        FontId::new(Self::BODY, medium_family())
    }

    pub fn body() -> FontId {
        FontId::new(Self::BODY, FontFamily::Proportional)
    }

    pub fn secondary() -> FontId {
        FontId::new(Self::SECONDARY, FontFamily::Proportional)
    }

    pub fn mono_meta() -> FontId {
        FontId::new(Self::META, FontFamily::Monospace)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub desk: Color32,
    pub surface: Color32,
    pub surface_floating: Color32,
    pub raised: Color32,
    pub hairline: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub warning_bg: Color32,
    pub warning_fg: Color32,
    pub page_paper: Color32,
}

impl Palette {
    pub fn light() -> Self {
        Palette {
            dark: false,
            desk: Color32::from_rgb(0xF2, 0xF2, 0xF7),
            surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            surface_floating: Color32::from_rgba_unmultiplied(0xF9, 0xF9, 0xFB, 242),
            raised: Color32::from_rgb(0xE5, 0xE5, 0xEA),
            hairline: Color32::from_rgba_unmultiplied(0x3C, 0x3C, 0x43, 30),
            text_primary: Color32::from_rgb(0x1C, 0x1C, 0x1E),
            text_secondary: Color32::from_rgb(0x63, 0x63, 0x66),
            text_muted: Color32::from_rgb(0x8E, 0x8E, 0x93),
            accent: Color32::from_rgb(0x00, 0x7A, 0xFF),
            on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            warning_bg: Color32::from_rgb(0xFF, 0xF8, 0xE6),
            warning_fg: Color32::from_rgb(0x8A, 0x56, 0x00),
            page_paper: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        }
    }

    pub fn dark() -> Self {
        Palette {
            dark: true,
            desk: Color32::from_rgb(0x00, 0x00, 0x00),
            surface: Color32::from_rgb(0x1C, 0x1C, 0x1E),
            surface_floating: Color32::from_rgba_unmultiplied(0x1C, 0x1C, 0x1E, 242),
            raised: Color32::from_rgb(0x2C, 0x2C, 0x2E),
            hairline: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 24),
            text_primary: Color32::from_rgb(0xF5, 0xF5, 0xF7),
            text_secondary: Color32::from_rgb(0xAE, 0xAE, 0xB2),
            text_muted: Color32::from_rgb(0x8E, 0x8E, 0x93),
            accent: Color32::from_rgb(0x0A, 0x84, 0xFF),
            on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            warning_bg: Color32::from_rgb(0x2B, 0x24, 0x14),
            warning_fg: Color32::from_rgb(0xF5, 0xC9, 0x6E),
            page_paper: Color32::from_rgb(0x1C, 0x1C, 0x1E),
        }
    }

    pub fn for_mode(dark: bool) -> Self {
        if dark {
            Self::dark()
        } else {
            Self::light()
        }
    }

    /// Signature color for the folded-corner document glyph. Never used on chrome.
    pub fn family_color(self, family: Family) -> Color32 {
        if self.dark {
            match family {
                Family::Document => Color32::from_rgb(0x40, 0x9C, 0xFF),
                Family::Spreadsheet => Color32::from_rgb(0x30, 0xD1, 0x58),
                Family::Presentation => Color32::from_rgb(0xFF, 0x9F, 0x0A),
                Family::Pdf => Color32::from_rgb(0xFF, 0x45, 0x3A),
                Family::Text | Family::Other => self.text_muted,
            }
        } else {
            match family {
                Family::Document => Color32::from_rgb(0x00, 0x7A, 0xFF),
                Family::Spreadsheet => Color32::from_rgb(0x24, 0x8A, 0x3D),
                Family::Presentation => Color32::from_rgb(0xE0, 0x62, 0x00),
                Family::Pdf => Color32::from_rgb(0xD7, 0x00, 0x15),
                Family::Text | Family::Other => self.text_muted,
            }
        }
    }

    pub fn paper_shadow(self) -> Shadow {
        if self.dark {
            Shadow::NONE
        } else {
            Shadow {
                offset: [0, 3],
                blur: 14,
                spread: 0,
                color: Color32::from_rgba_unmultiplied(0, 0, 0, 14),
            }
        }
    }

    pub fn floating_shadow(self) -> Shadow {
        if self.dark {
            Shadow {
                offset: [0, 6],
                blur: 20,
                spread: 0,
                color: Color32::from_rgba_unmultiplied(0, 0, 0, 90),
            }
        } else {
            Shadow {
                offset: [0, 6],
                blur: 20,
                spread: 0,
                color: Color32::from_rgba_unmultiplied(0, 0, 0, 22),
            }
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, dark: bool, font_scale: f32) -> Palette {
    let palette = Palette::for_mode(dark);
    let scale = font_scale.clamp(0.85, 1.5);

    let mut visuals = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.panel_fill = palette.desk;
    visuals.window_fill = palette.surface;
    visuals.extreme_bg_color = palette.desk;
    visuals.faint_bg_color = palette.raised;
    visuals.window_corner_radius = CornerRadius::same(Radius::CARD as u8);
    visuals.window_stroke = Stroke::new(1.0_f32, palette.hairline);
    visuals.window_shadow = palette.paper_shadow();
    visuals.popup_shadow = palette.floating_shadow();
    visuals.selection.bg_fill = palette.accent.gamma_multiply(0.20);
    visuals.selection.stroke = Stroke::new(1.0_f32, palette.accent);

    let r = CornerRadius::same(Radius::CONTROL as u8);
    visuals.widgets.noninteractive.bg_fill = palette.surface;
    visuals.widgets.noninteractive.weak_bg_fill = palette.surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, palette.hairline);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.noninteractive.corner_radius = r;

    visuals.widgets.inactive.bg_fill = palette.raised;
    visuals.widgets.inactive.weak_bg_fill = palette.raised;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.inactive.corner_radius = r;

    visuals.widgets.hovered.bg_fill = palette.raised;
    visuals.widgets.hovered.weak_bg_fill = palette.raised;
    visuals.widgets.hovered.bg_stroke = Stroke::NONE;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.hovered.corner_radius = r;
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = palette.raised;
    visuals.widgets.active.weak_bg_fill = palette.raised;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, palette.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.active.corner_radius = r;
    visuals.widgets.active.expansion = 0.0;

    let mut style = Style {
        visuals,
        ..Style::default()
    };
    style.spacing.item_spacing = egui::vec2(Spacing::SM, Spacing::SM);
    style.spacing.button_padding = egui::vec2(Spacing::LG, Spacing::MD);
    style.spacing.interact_size = egui::vec2(Spacing::TOUCH_ROW, Spacing::TOUCH_ROW);
    style.text_styles = [
        (
            TextStyle::Small,
            FontId::new(TypeScale::CAPTION * scale, FontFamily::Proportional),
        ),
        (
            TextStyle::Body,
            FontId::new(TypeScale::BODY * scale, FontFamily::Proportional),
        ),
        (
            TextStyle::Button,
            FontId::new(TypeScale::BODY * scale, medium_family()),
        ),
        (
            TextStyle::Heading,
            FontId::new(TypeScale::TITLE * scale, semibold_family()),
        ),
        (
            TextStyle::Monospace,
            FontId::new(TypeScale::SECONDARY * scale, FontFamily::Monospace),
        ),
    ]
    .into();

    ctx.set_style(style);
    palette
}
