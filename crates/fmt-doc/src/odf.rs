//! Rich ODT parser: reads `content.xml` into headings, paragraphs, tables, and
//! embedded images (`Pictures/*`).

use std::io::{Cursor, Read};

use guard::Limits;
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use crate::{
    local_name, Align, CellContent, DocBlock, DocError, DocImage, PageSetup, Paragraph,
    RichDocument, RunStyle, Table, TableCell, TableRow, TextRun,
};

const MAX_IMAGES: usize = 64;
const MAX_IMAGE_BYTES: usize = 12 * 1024 * 1024;

pub fn parse(bytes: &[u8], limits: &Limits) -> Result<RichDocument, DocError> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| DocError::Container(e.to_string()))?;

    let mut xml = Vec::new();
    {
        let entry = archive
            .by_name("content.xml")
            .map_err(|e| DocError::Container(e.to_string()))?;
        entry
            .take(limits.max_part_bytes)
            .read_to_end(&mut xml)
            .map_err(|e| DocError::Container(e.to_string()))?;
    }

    let mut blocks = Vec::new();
    let mut partial = false;
    let mut truncated = false;
    let mut chars_used = 0usize;
    let mut images_left = MAX_IMAGES;

    let mut reader = Reader::from_reader(xml.as_slice());
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();

    let mut current_table: Option<Table> = None;
    let mut current_row: Option<TableRow> = None;
    let mut current_cell: Option<TableCell> = None;
    let mut current_para: Option<Paragraph> = None;
    let mut text_buf = String::new();

    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let qname = e.name();
                match local_name(qname.as_ref()) {
                    b"table" if current_table.is_none() => {
                        current_table = Some(Table::default());
                    }
                    b"table-row" if current_table.is_some() => {
                        current_row = Some(TableRow::default());
                    }
                    b"table-cell" if current_row.is_some() => {
                        let span = attr_val(&e, b"number-columns-spanned")
                            .and_then(|v| v.parse::<usize>().ok())
                            .unwrap_or(1)
                            .clamp(1, 32);
                        current_cell = Some(TableCell {
                            col_span: span,
                            ..TableCell::default()
                        });
                    }
                    b"h" => {
                        let lvl = attr_val(&e, b"outline-level")
                            .and_then(|v| v.parse::<u8>().ok())
                            .unwrap_or(1)
                            .clamp(1, 6);
                        current_para = Some(Paragraph {
                            heading: lvl,
                            align: Align::Left,
                            space_before_pt: 10.0,
                            space_after_pt: 4.0,
                            ..Paragraph::default()
                        });
                        text_buf.clear();
                    }
                    b"p" => {
                        current_para = Some(Paragraph {
                            space_after_pt: 6.0,
                            ..Paragraph::default()
                        });
                        text_buf.clear();
                    }
                    b"image" => {
                        if let Some(img) = load_odf_image(&e, &mut archive, &mut images_left) {
                            if let Some(cell) = current_cell.as_mut() {
                                cell.content.push(CellContent::Image(img));
                            } else if current_table.is_none() {
                                blocks.push(DocBlock::Image(img));
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                let qname = e.name();
                match local_name(qname.as_ref()) {
                    b"s" => push(
                        &mut text_buf,
                        " ",
                        &mut chars_used,
                        limits.max_text_chars,
                        &mut truncated,
                    ),
                    b"tab" => push(
                        &mut text_buf,
                        "    ",
                        &mut chars_used,
                        limits.max_text_chars,
                        &mut truncated,
                    ),
                    b"line-break" => push(
                        &mut text_buf,
                        "\n",
                        &mut chars_used,
                        limits.max_text_chars,
                        &mut truncated,
                    ),
                    b"image" => {
                        if let Some(img) = load_odf_image(&e, &mut archive, &mut images_left) {
                            if let Some(cell) = current_cell.as_mut() {
                                cell.content.push(CellContent::Image(img));
                            } else if current_table.is_none() {
                                blocks.push(DocBlock::Image(img));
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(e)) if current_para.is_some() => {
                if let Ok(t) = e.unescape() {
                    push(
                        &mut text_buf,
                        &t,
                        &mut chars_used,
                        limits.max_text_chars,
                        &mut truncated,
                    );
                }
            }
            Ok(Event::End(e)) => {
                let qname = e.name();
                match local_name(qname.as_ref()) {
                    b"h" | b"p" => {
                        if let Some(mut p) = current_para.take() {
                            let bold = p.heading > 0;
                            if !text_buf.trim().is_empty() {
                                p.runs.push(TextRun {
                                    text: std::mem::take(&mut text_buf),
                                    style: RunStyle {
                                        bold,
                                        ..RunStyle::default()
                                    },
                                });
                            } else {
                                text_buf.clear();
                            }
                            if let Some(cell) = current_cell.as_mut() {
                                if !p.is_empty() {
                                    cell.content.push(CellContent::Paragraph(p));
                                }
                            } else if !p.is_empty() {
                                blocks.push(DocBlock::Paragraph(p));
                            }
                        }
                    }
                    b"table-cell" => {
                        if let (Some(cell), Some(row)) = (current_cell.take(), current_row.as_mut())
                        {
                            row.cells.push(cell);
                        }
                    }
                    b"table-row" => {
                        if let (Some(row), Some(tbl)) = (current_row.take(), current_table.as_mut())
                        {
                            let cols: usize = row.cells.iter().map(|c| c.col_span.max(1)).sum();
                            tbl.col_count = tbl.col_count.max(cols);
                            tbl.rows.push(row);
                        }
                    }
                    b"table" => {
                        if let Some(tbl) = current_table.take() {
                            if !tbl.rows.is_empty() {
                                blocks.push(DocBlock::Table(tbl));
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => {
                partial = true;
                break;
            }
            _ => {}
        }
        if truncated {
            break;
        }
    }

    if blocks.is_empty() {
        return Err(DocError::Empty);
    }

    Ok(RichDocument {
        blocks,
        header: Vec::new(),
        footer: Vec::new(),
        page_setup: PageSetup::default(),
        default_size_pt: 11.0,
        partial,
        truncated,
    })
}

fn load_odf_image(
    e: &BytesStart<'_>,
    archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    images_left: &mut usize,
) -> Option<DocImage> {
    if *images_left == 0 {
        return None;
    }
    let href = attr_val(e, b"href")?;
    let path = href.trim_start_matches("./");
    let mut entry = archive.by_name(path).ok()?;
    let mut bytes = Vec::new();
    entry
        .by_ref()
        .take((MAX_IMAGE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
        return None;
    }
    *images_left = images_left.saturating_sub(1);
    let name = path.rsplit('/').next().unwrap_or(path).to_owned();
    Some(DocImage {
        name,
        bytes,
        width_pt: None,
        height_pt: None,
    })
}

fn attr_val(e: &BytesStart<'_>, wanted_local: &[u8]) -> Option<String> {
    for attr in e.attributes().flatten() {
        if local_name(attr.key.as_ref()) == wanted_local {
            return String::from_utf8(attr.value.into_owned()).ok();
        }
    }
    None
}

fn push(dst: &mut String, src: &str, used: &mut usize, max: usize, truncated: &mut bool) {
    if *truncated {
        return;
    }
    for c in src.chars() {
        if *used >= max {
            *truncated = true;
            return;
        }
        dst.push(c);
        *used += 1;
    }
}
