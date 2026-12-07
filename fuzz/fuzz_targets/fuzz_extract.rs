#![no_main]

use std::time::Duration;

use guard::Limits;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let kind = sniff::detect(data, None);
    let limits = Limits {
        max_file_bytes: 1024 * 1024,
        max_part_bytes: 256 * 1024,
        max_total_bytes: 512 * 1024,
        max_text_chars: 64 * 1024,
        timeout: Duration::from_secs(2),
    };
    let _ = extract::extract(kind, data, &limits);
});
