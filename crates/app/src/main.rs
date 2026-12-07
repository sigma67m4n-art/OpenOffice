use std::env;
use std::fs;
use std::path::Path;

use openoffice_app::OpenOfficeApp;

fn main() -> eframe::Result {
    let mut app = OpenOfficeApp::default();

    if let Some(arg) = env::args().nth(1) {
        let path = Path::new(&arg);
        if let Ok(bytes) = fs::read(path) {
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Document")
                .to_owned();
            app.open_bytes(name, bytes);
        }
    }

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([412.0, 892.0])
            .with_title(strings::APP_NAME),
        ..Default::default()
    };

    eframe::run_native(
        strings::APP_NAME,
        options,
        Box::new(move |_cc| Ok(Box::new(app))),
    )
}
