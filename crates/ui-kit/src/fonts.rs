//! Loads the platform's system sans-serif and monospace fonts so UI typography
//! uses crisp native weight hierarchy (Regular / Medium / Semibold) at zero APK
//! size cost.

use std::fs;
use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily};

pub const FAMILY_MEDIUM: &str = "medium";
pub const FAMILY_SEMIBOLD: &str = "semibold";

pub fn medium_family() -> FontFamily {
    FontFamily::Name(Arc::from(FAMILY_MEDIUM))
}

pub fn semibold_family() -> FontFamily {
    FontFamily::Name(Arc::from(FAMILY_SEMIBOLD))
}

/// Installs platform system fonts (Roboto on Android, DejaVu/Liberation on Linux)
/// into `ctx`, falling back safely to egui's bundled fonts if unavailable.
pub fn install_system_fonts(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();

    let regular = load_first(&[
        "/system/fonts/Roboto-Regular.ttf",
        "/system/fonts/RobotoStatic-Regular.ttf",
        "/system/fonts/DroidSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    ]);
    let medium = load_first(&[
        "/system/fonts/Roboto-Medium.ttf",
        "/system/fonts/RobotoStatic-Medium.ttf",
        "/system/fonts/Roboto-Bold.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    ]);
    let semibold = load_first(&[
        "/system/fonts/Roboto-Bold.ttf",
        "/system/fonts/RobotoStatic-Bold.ttf",
        "/system/fonts/Roboto-Medium.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    ]);
    let mono = load_first(&[
        "/system/fonts/DroidSansMono.ttf",
        "/system/fonts/RobotoMono-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
    ]);

    let default_prop = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    if let Some(bytes) = regular {
        defs.font_data.insert(
            "sys_regular".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        if let Some(list) = defs.families.get_mut(&FontFamily::Proportional) {
            list.insert(0, "sys_regular".to_owned());
        }
    }

    let mut medium_list = default_prop.clone();
    if let Some(bytes) = medium {
        defs.font_data.insert(
            "sys_medium".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        medium_list.insert(0, "sys_medium".to_owned());
    }
    defs.families.insert(medium_family(), medium_list);

    let mut semibold_list = default_prop;
    if let Some(bytes) = semibold {
        defs.font_data.insert(
            "sys_semibold".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        semibold_list.insert(0, "sys_semibold".to_owned());
    }
    defs.families.insert(semibold_family(), semibold_list);

    if let Some(bytes) = mono {
        defs.font_data
            .insert("sys_mono".to_owned(), Arc::new(FontData::from_owned(bytes)));
        if let Some(list) = defs.families.get_mut(&FontFamily::Monospace) {
            list.insert(0, "sys_mono".to_owned());
        }
    }

    ctx.set_fonts(defs);
}

fn load_first(paths: &[&str]) -> Option<Vec<u8>> {
    for path in paths {
        if let Ok(bytes) = fs::read(path) {
            if !bytes.is_empty() {
                return Some(bytes);
            }
        }
    }
    None
}
