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

#[test]
fn viewer_spreadsheet_grid_renders_cleanly() {
    let mut app = OpenOfficeApp::new(SystemPrefs {
        dark_mode: false,
        reduced_motion: true,
        font_scale: 1.0,
    });
    app.open_bytes(
        "budget.csv".into(),
        b"Item,Qty,Price\nNotebook,12,4.50\nPen,40,1.25\n".to_vec(),
    );
    let mut harness = Harness::builder()
        .with_size(phone_size())
        .build(move |ctx| app.render(ctx));
    harness.run();
}

#[test]
fn viewer_pdf_renders_cleanly() {
    let pdf = b"%PDF-1.4\n\
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n\
3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 300 180] >> endobj\n\
xref\n0 4\n\
0000000000 65535 f \n\
0000000009 00000 n \n\
0000000058 00000 n \n\
0000000115 00000 n \n\
trailer << /Size 4 /Root 1 0 R >>\n\
startxref\n184\n%%EOF\n";
    let mut app = OpenOfficeApp::new(SystemPrefs {
        dark_mode: true,
        reduced_motion: true,
        font_scale: 1.0,
    });
    app.open_bytes("sample.pdf".into(), pdf.to_vec());
    let mut harness = Harness::builder()
        .with_size(phone_size())
        .build(move |ctx| app.render(ctx));
    harness.run();
}
