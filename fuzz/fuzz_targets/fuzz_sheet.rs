#![no_main]

use guard::Limits;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let kind = sniff::detect(data, Some("input.xlsx"));
    let _ = fmt_sheet::parse(kind, data, &Limits::default());
});
