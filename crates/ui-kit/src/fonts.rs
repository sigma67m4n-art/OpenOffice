//! Bundled Inter (400 / 500 / 600) and JetBrains Mono (400) Latin subsets
//! (SIL OFL, ~252 KB total). Guarantees crisp, uniform typography on every
//! Android device without falling back to egui's thin default font.

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily};

pub const FAMILY_MEDIUM: &str = "medium";
pub const FAMILY_SEMIBOLD: &str = "semibold";

const INTER_REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
const INTER_MEDIUM: &[u8] = include_bytes!("../assets/fonts/Inter-Medium.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
const JETBRAINS_MONO: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf");

pub fn medium_family() -> FontFamily {
    FontFamily::Name(Arc::from(FAMILY_MEDIUM))
}

pub fn semibold_family() -> FontFamily {
    FontFamily::Name(Arc::from(FAMILY_SEMIBOLD))
}

pub fn install_system_fonts(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();

    defs.font_data.insert(
        "inter_regular".to_owned(),
        Arc::new(FontData::from_static(INTER_REGULAR)),
    );
    defs.font_data.insert(
        "inter_medium".to_owned(),
        Arc::new(FontData::from_static(INTER_MEDIUM)),
    );
    defs.font_data.insert(
        "inter_semibold".to_owned(),
        Arc::new(FontData::from_static(INTER_SEMIBOLD)),
    );
    defs.font_data.insert(
        "jetbrains_mono".to_owned(),
        Arc::new(FontData::from_static(JETBRAINS_MONO)),
    );

    let fallback = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    if let Some(list) = defs.families.get_mut(&FontFamily::Proportional) {
        list.insert(0, "inter_regular".to_owned());
    }

    let mut med = fallback.clone();
    med.insert(0, "inter_medium".to_owned());
    defs.families.insert(medium_family(), med);

    let mut semi = fallback;
    semi.insert(0, "inter_semibold".to_owned());
    defs.families.insert(semibold_family(), semi);

    if let Some(list) = defs.families.get_mut(&FontFamily::Monospace) {
        list.insert(0, "jetbrains_mono".to_owned());
    }

    ctx.set_fonts(defs);
}
