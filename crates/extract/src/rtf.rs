//! Tolerant RTF plain-text extractor.
//!
//! Skips non-content destinations (font tables, color tables, stylesheets,
//! embedded pictures) and decodes `\'hh` hex escapes and `\uN` Unicode escapes.

use crate::sink::Sink;

const SKIP_DESTINATIONS: &[&str] = &[
    "fonttbl",
    "colortbl",
    "stylesheet",
    "info",
    "pict",
    "object",
    "header",
    "footer",
    "headerl",
    "headerr",
    "headerf",
    "footerl",
    "footerr",
    "footerf",
    "fldinst",
    "listtable",
    "listoverridetable",
    "revtbl",
    "rsidtbl",
    "generator",
    "themedata",
    "colorschememapping",
    "latentstyles",
    "datastore",
    "xmlnstbl",
    "mmathPr",
];

#[derive(Clone, Copy)]
struct GroupState {
    skip: bool,
    uc: usize,
}

pub fn to_text(bytes: &[u8], max_chars: usize) -> Sink {
    let mut sink = Sink::new(max_chars);
    let mut stack = vec![GroupState { skip: false, uc: 1 }];
    let mut i = 0usize;
    let mut skip_chars = 0usize;
    let mut ignorable_next = false;

    while i < bytes.len() && !sink.is_full() {
        let Some(&b) = bytes.get(i) else { break };
        match b {
            b'{' => {
                let top = stack
                    .last()
                    .copied()
                    .unwrap_or(GroupState { skip: false, uc: 1 });
                if stack.len() < 256 {
                    stack.push(top);
                }
                ignorable_next = false;
                i += 1;
            }
            b'}' => {
                if stack.len() > 1 {
                    stack.pop();
                }
                ignorable_next = false;
                i += 1;
            }
            b'\r' | b'\n' => {
                i += 1;
            }
            b'\\' => {
                i += 1;
                let Some(&next) = bytes.get(i) else { break };
                match next {
                    b'\\' | b'{' | b'}' => {
                        emit_char(&mut sink, &stack, &mut skip_chars, next as char);
                        i += 1;
                    }
                    b'*' => {
                        ignorable_next = true;
                        i += 1;
                    }
                    b'~' => {
                        emit_char(&mut sink, &stack, &mut skip_chars, '\u{00A0}');
                        i += 1;
                    }
                    b'-' => {
                        i += 1;
                    }
                    b'_' => {
                        emit_char(&mut sink, &stack, &mut skip_chars, '-');
                        i += 1;
                    }
                    b'\r' | b'\n' => {
                        emit_char(&mut sink, &stack, &mut skip_chars, '\n');
                        i += 1;
                    }
                    b'\'' => {
                        i += 1;
                        if let (Some(&h1), Some(&h2)) = (bytes.get(i), bytes.get(i + 1)) {
                            if let (Some(n1), Some(n2)) = (hex_val(h1), hex_val(h2)) {
                                let byte = (n1 << 4) | n2;
                                let buf = [byte];
                                let (decoded, _, _) = encoding_rs::WINDOWS_1252.decode(&buf);
                                for c in decoded.chars() {
                                    emit_char(&mut sink, &stack, &mut skip_chars, c);
                                }
                            }
                            i += 2;
                        }
                    }
                    b if b.is_ascii_alphabetic() => {
                        let start = i;
                        while bytes.get(i).is_some_and(u8::is_ascii_alphabetic) {
                            i += 1;
                        }
                        let word = std::str::from_utf8(bytes.get(start..i).unwrap_or_default())
                            .unwrap_or_default();

                        let neg = bytes.get(i) == Some(&b'-');
                        if neg {
                            i += 1;
                        }
                        let num_start = i;
                        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                            i += 1;
                        }
                        let param: Option<i32> = if i > num_start {
                            let raw =
                                std::str::from_utf8(bytes.get(num_start..i).unwrap_or_default())
                                    .unwrap_or_default();
                            raw.parse::<i32>().ok().map(|v| if neg { -v } else { v })
                        } else {
                            None
                        };
                        if bytes.get(i) == Some(&b' ') {
                            i += 1;
                        }

                        if ignorable_next || SKIP_DESTINATIONS.contains(&word) {
                            if let Some(top) = stack.last_mut() {
                                top.skip = true;
                            }
                            ignorable_next = false;
                            continue;
                        }
                        ignorable_next = false;

                        match word {
                            "par" | "line" => emit_char(&mut sink, &stack, &mut skip_chars, '\n'),
                            "tab" => emit_char(&mut sink, &stack, &mut skip_chars, '\t'),
                            "emdash" => emit_char(&mut sink, &stack, &mut skip_chars, '\u{2014}'),
                            "endash" => emit_char(&mut sink, &stack, &mut skip_chars, '\u{2013}'),
                            "lquote" => emit_char(&mut sink, &stack, &mut skip_chars, '\u{2018}'),
                            "rquote" => emit_char(&mut sink, &stack, &mut skip_chars, '\u{2019}'),
                            "ldblquote" => {
                                emit_char(&mut sink, &stack, &mut skip_chars, '\u{201C}')
                            }
                            "rdblquote" => {
                                emit_char(&mut sink, &stack, &mut skip_chars, '\u{201D}')
                            }
                            "bullet" => emit_char(&mut sink, &stack, &mut skip_chars, '\u{2022}'),
                            "uc" => {
                                if let Some(n) = param {
                                    if let Some(top) = stack.last_mut() {
                                        top.uc = n.clamp(0, 16) as usize;
                                    }
                                }
                            }
                            "u" => {
                                if let Some(code) = param {
                                    let u16_val = if code < 0 {
                                        (code + 65536) as u32
                                    } else {
                                        code as u32
                                    };
                                    if let Some(c) = char::from_u32(u16_val) {
                                        if !is_skipping(&stack) {
                                            sink.push_char(c);
                                        }
                                    }
                                    skip_chars = stack.last().map_or(1, |s| s.uc);
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {
                        i += 1;
                    }
                }
            }
            _ => {
                emit_char(&mut sink, &stack, &mut skip_chars, b as char);
                i += 1;
            }
        }
    }

    sink
}

fn is_skipping(stack: &[GroupState]) -> bool {
    stack.last().is_some_and(|s| s.skip)
}

fn emit_char(sink: &mut Sink, stack: &[GroupState], skip_chars: &mut usize, c: char) {
    if is_skipping(stack) {
        return;
    }
    if *skip_chars > 0 {
        *skip_chars -= 1;
        return;
    }
    sink.push_char(c);
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_paragraphs_and_skips_header_tables() {
        let rtf = br"{\rtf1\ansi{\fonttbl{\f0 Arial;}}Hello\par Caf\'e9 \u8364?}";
        assert_eq!(to_text(rtf, 1024).finish(), "Hello\nCaf\u{00E9} \u{20AC}");
    }

    #[test]
    fn skips_ignorable_destinations() {
        let rtf = br"{\rtf1{\*\generator LibreOffice}Visible text}";
        assert_eq!(to_text(rtf, 1024).finish(), "Visible text");
    }
}
