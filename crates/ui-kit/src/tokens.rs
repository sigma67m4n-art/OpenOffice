//! Unslop Graphite neutral ramp, 4 px spacing grid, nested radii, and Inter
//! typography scale. Surfaces stay calm so the document itself carries color.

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
    pub const TAG: f32 = 6.0;
    pub const CONTROL: f32 = 10.0;
    pub const BUTTON: f32 = 12.0;
    pub const CARD: f32 = 16.0;
    pub const PILL: f32 = 22.0;
}

pub struct TypeScale;
impl TypeScale {
    pub const CAPTION: f32 = 12.0;
    pub const META: f32 = 12.5;
    pub const SECONDARY: f32 = 14.0;
    pub const BODY: f32 = 15.0;
    pub const NAV_TITLE: f32 = 16.0;
    pub const TITLE: f32 = 20.0;
    pub const LARGE_TITLE: f32 = 30.0;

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
    pub primary_btn_bg: Color32,
    pub primary_btn_fg: Color32,
    pub accent: Color32,
    pub warning_bg: Color32,
    pub warning_fg: Color32,
    pub page_paper: Color32,
}

impl Palette {
    pub fn light() -> Self {
        Palette {
            dark: false,
            desk: Color32::from_rgb(0xFA, 0xFA, 0xFA),
            surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            surface_floating: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 242),
            raised: Color32::from_rgb(0xF4, 0xF4, 0xF5),
            hairline: Color32::from_rgba_unmultiplied(0x17, 0x17, 0x17, 20),
            text_primary: Color32::from_rgb(0x17, 0x17, 0x17),
            text_secondary: Color32::from_rgb(0x52, 0x52, 0x52),
            text_muted: Color32::from_rgb(0x73, 0x73, 0x73),
            primary_btn_bg: Color32::from_rgb(0x17, 0x17, 0x17),
            primary_btn_fg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            accent: Color32::from_rgb(0x1F, 0x5F, 0xBF),
            warning_bg: Color32::from_rgb(0xFE, 0xF9, 0xE7),
            warning_fg: Color32::from_rgb(0x7C, 0x4D, 0x08),
            page_paper: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        }
    }

    pub fn dark() -> Self {
        Palette {
            dark: true,
            desk: Color32::from_rgb(0x14, 0x14, 0x15),
            surface: Color32::from_rgb(0x19, 0x19, 0x1B),
            surface_floating: Color32::from_rgba_unmultiplied(0x19, 0x19, 0x1B, 242),
            raised: Color32::from_rgb(0x23, 0x23, 0x25),
            hairline: Color32::from_rgba_unmultiplied(0xED, 0xED, 0xED, 20),
            text_primary: Color32::from_rgb(0xED, 0xED, 0xED),
            text_secondary: Color32::from_rgb(0xA1, 0xA1, 0xA6),
            text_muted: Color32::from_rgb(0x85, 0x85, 0x8B),
            primary_btn_bg: Color32::from_rgb(0xED, 0xED, 0xED),
            primary_btn_fg: Color32::from_rgb(0x14, 0x14, 0x15),
            accent: Color32::from_rgb(0x6E, 0xA0, 0xFF),
            warning_bg: Color32::from_rgb(0x26, 0x21, 0x16),
            warning_fg: Color32::from_rgb(0xE8, 0xC5, 0x7A),
            page_paper: Color32::from_rgb(0x1E, 0x1E, 0x20),
        }
    }

    pub fn for_mode(dark: bool) -> Self {
        if dark {
            Self::dark()
        } else {
            Self::light()
        }
    }

    /// Smoothly blends between light (`t = 0.0`) and dark (`t = 1.0`) palettes.
    pub fn lerp(t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        if t <= 0.001 {
            return Self::light();
        }
        if t >= 0.999 {
            return Self::dark();
        }
        let l = Self::light();
        let d = Self::dark();
        Palette {
            dark: t >= 0.5,
            desk: lerp_color(l.desk, d.desk, t),
            surface: lerp_color(l.surface, d.surface, t),
            surface_floating: lerp_color(l.surface_floating, d.surface_floating, t),
            raised: lerp_color(l.raised, d.raised, t),
            hairline: lerp_color(l.hairline, d.hairline, t),
            text_primary: lerp_color(l.text_primary, d.text_primary, t),
            text_secondary: lerp_color(l.text_secondary, d.text_secondary, t),
            text_muted: lerp_color(l.text_muted, d.text_muted, t),
            primary_btn_bg: lerp_color(l.primary_btn_bg, d.primary_btn_bg, t),
            primary_btn_fg: lerp_color(l.primary_btn_fg, d.primary_btn_fg, t),
            accent: lerp_color(l.accent, d.accent, t),
            warning_bg: lerp_color(l.warning_bg, d.warning_bg, t),
            warning_fg: lerp_color(l.warning_fg, d.warning_fg, t),
            page_paper: lerp_color(l.page_paper, d.page_paper, t),
        }
    }

    /// Signature color for the folded-corner document glyph. Never used on chrome.
    pub fn family_color(self, family: Family) -> Color32 {
        if self.dark {
            match family {
                Family::Document => Color32::from_rgb(0x60, 0xA5, 0xFA),
                Family::Spreadsheet => Color32::from_rgb(0x4C, 0xC3, 0x8A),
                Family::Presentation => Color32::from_rgb(0xFB, 0x92, 0x3C),
                Family::Pdf => Color32::from_rgb(0xE5, 0x48, 0x4D),
                Family::Text | Family::Other => self.text_muted,
            }
        } else {
            match family {
                Family::Document => Color32::from_rgb(0x1F, 0x5F, 0xBF),
                Family::Spreadsheet => Color32::from_rgb(0x16, 0xA3, 0x4A),
                Family::Presentation => Color32::from_rgb(0xD9, 0x5D, 0x0B),
                Family::Pdf => Color32::from_rgb(0xDC, 0x26, 0x26),
                Family::Text | Family::Other => self.text_muted,
            }
        }
    }

    pub fn paper_shadow(self) -> Shadow {
        if self.dark {
            Shadow::NONE
        } else {
            Shadow {
                offset: [0, 2],
                blur: 10,
                spread: 0,
                color: Color32::from_rgba_unmultiplied(0, 0, 0, 12),
            }
        }
    }

    pub fn floating_shadow(self) -> Shadow {
        if self.dark {
            Shadow::NONE
        } else {
            Shadow {
                offset: [0, 8],
                blur: 24,
                spread: 0,
                color: Color32::from_rgba_unmultiplied(0, 0, 0, 16),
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
    visuals.selection.bg_fill = palette.accent.gamma_multiply(0.18);
    visuals.selection.stroke = Stroke::new(1.0_f32, palette.accent);

    let r = CornerRadius::same(Radius::CONTROL as u8);
    visuals.widgets.noninteractive.bg_fill = palette.surface;
    visuals.widgets.noninteractive.weak_bg_fill = palette.surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, palette.hairline);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.noninteractive.corner_radius = r;

    visuals.widgets.inactive.bg_fill = palette.raised;
    visuals.widgets.inactive.weak_bg_fill = palette.raised;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, palette.hairline);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.inactive.corner_radius = r;

    visuals.widgets.hovered.bg_fill = palette.raised;
    visuals.widgets.hovered.weak_bg_fill = palette.raised;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, palette.hairline);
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

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |x: u8, y: u8| -> u8 {
        (f32::from(x) + (f32::from(y) - f32::from(x)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}
