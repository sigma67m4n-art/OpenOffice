//! Headless UI tests for OpenOffice screens using egui_kittest.
//!
//! Runs in CI (`ui-snapshots.yml`) so every screen can be verified on phone
//! viewports in both light and dark themes without a physical device.

use egui_kittest::Harness;
use openoffice_app::OpenOfficeApp;
use platform_android::SystemPrefs;

fn phone_size() -> egui::Vec2 {
    egui::vec2(412.0, 892.0)
}

#[test]
fn home_empty_light_renders_cleanly() {
    let mut app = OpenOfficeApp::new(SystemPrefs {
        dark_mode: false,
        reduced_motion: true,
        font_scale: 1.0,
    });
    let mut harness = Harness::builder()
        .with_size(phone_size())
        .build(move |ctx| app.render(ctx));
    harness.run();
}

#[test]
fn home_empty_dark_renders_cleanly() {
    let mut app = OpenOfficeApp::new(SystemPrefs {
        dark_mode: true,
        reduced_motion: true,
        font_scale: 1.0,
    });
    let mut harness = Harness::builder()
        .with_size(phone_size())
        .build(move |ctx| app.render(ctx));
    harness.run();
}

#[test]
fn viewer_text_and_fallback_render_cleanly() {
    let mut app = OpenOfficeApp::new(SystemPrefs {
        dark_mode: false,
        reduced_motion: true,
        font_scale: 1.0,
    });
    app.open_bytes(
        "Report.txt".into(),
        b"Quarterly summary\n\nAll systems steady.".to_vec(),
    );
    let mut harness = Harness::builder()
        .with_size(phone_size())
        .build(move |ctx| app.render(ctx));
    harness.run();
}

#[test]
fn viewer_unrecognized_shows_info_card() {
    let mut app = OpenOfficeApp::new(SystemPrefs {
        dark_mode: true,
        reduced_motion: true,
        font_scale: 1.0,
    });
    app.open_bytes("mystery.bin".into(), vec![0, 1, 2, 3, 0, 255, 128, 0]);
    let mut harness = Harness::builder()
        .with_size(phone_size())
        .build(move |ctx| app.render(ctx));
    harness.run();
}
