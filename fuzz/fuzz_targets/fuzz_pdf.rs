#![no_main]

use std::sync::Arc;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(doc) = fmt_pdf::PdfDoc::open(Arc::new(data.to_vec())) {
        let _ = doc.render_page(0, 1.0);
    }
});
