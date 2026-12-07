//! Best-effort text extraction for legacy CFB formats (.doc, .xls, .ppt).
//!
//! Full binary record parsers arrive in Phase 5. Until then, scanning the main
//! OLE stream for readable UTF-16LE and ASCII runs lets the user read the words
//! instead of seeing an error.

use std::io::{Cursor, Read};

use guard::Limits;
use sniff::FileKind;

use crate::sink::Sink;
use crate::{ExtractError, Extracted, Section, SectionLabel};

pub fn scan(kind: FileKind, bytes: &[u8], limits: &Limits) -> Result<Extracted, ExtractError> {
    let mut cfb = cfb::CompoundFile::open(Cursor::new(bytes))
        .map_err(|e| ExtractError::Container(e.to_string()))?;

    let stream_name = match kind {
        FileKind::Doc => "/WordDocument",
        FileKind::Xls => {
            if cfb.is_stream("/Workbook") {
                "/Workbook"
            } else {
                "/Book"
            }
        }
        FileKind::Ppt => "/PowerPoint Document",
        _ => return Err(ExtractError::Unsupported),
    };

    let mut stream = cfb
        .open_stream(stream_name)
        .map_err(|e| ExtractError::Container(e.to_string()))?;

    let mut data = Vec::new();
    stream
        .take(limits.max_part_bytes)
        .read_to_end(&mut data)
        .map_err(|e| ExtractError::Container(e.to_string()))?;

    let mut sink = Sink::new(limits.max_text_chars);
    scan_utf16le_runs(&data, &mut sink);
    if sink.is_full() || sink.truncated() {
        return Ok(finish(sink));
    }

    let text = sink.finish();
    if !text.trim().is_empty() {
        return Ok(Extracted {
            sections: vec![Section {
                label: SectionLabel::None,
                text,
            }],
            partial: true,
            truncated: false,
            rough: true,
        });
    }

    let mut ascii_sink = Sink::new(limits.max_text_chars);
    scan_ascii_runs(&data, &mut ascii_sink);
    Ok(finish(ascii_sink))
}

fn finish(sink: Sink) -> Extracted {
    let truncated = sink.truncated();
    Extracted {
        sections: vec![Section {
            label: SectionLabel::None,
            text: sink.finish(),
        }],
        partial: true,
        truncated,
        rough: true,
    }
}

fn scan_utf16le_runs(data: &[u8], sink: &mut Sink) {
    let mut run = String::new();
    let mut i = 0usize;
    while i + 1 < data.len() && !sink.is_full() {
        let (Some(&lo), Some(&hi)) = (data.get(i), data.get(i + 1)) else {
            break;
        };
        let code = u16::from_le_bytes([lo, hi]);
        if is_readable_u16(code) {
            if let Some(c) = char::from_u32(u32::from(code)) {
                run.push(if c == '\r' { '\n' } else { c });
            }
            i += 2;
        } else {
            flush_run(&mut run, sink);
            i += 2;
        }
    }
    flush_run(&mut run, sink);
}

fn scan_ascii_runs(data: &[u8], sink: &mut Sink) {
    let mut run = String::new();
    for &b in data {
        if sink.is_full() {
            break;
        }
        if matches!(b, 0x20..=0x7E | b'\t' | b'\n' | b'\r') {
            run.push(if b == b'\r' { '\n' } else { b as char });
        } else {
            flush_run(&mut run, sink);
        }
    }
    flush_run(&mut run, sink);
}

fn flush_run(run: &mut String, sink: &mut Sink) {
    let trimmed = run.trim();
    if trimmed.chars().count() >= 4 && trimmed.chars().any(char::is_alphabetic) {
        sink.push(trimmed);
        sink.push_char('\n');
    }
    run.clear();
}

fn is_readable_u16(code: u16) -> bool {
    matches!(code, 0x0020..=0x007E | 0x00A0..=0x024F | 0x0009 | 0x000A | 0x000D)
}
