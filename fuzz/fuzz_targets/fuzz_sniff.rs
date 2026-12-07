#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = sniff::detect(data, None);
    let _ = sniff::detect(data, Some("input.docx"));
});
