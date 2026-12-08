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

fn phone_prefs(dark_mode: bool) -> SystemPrefs {
    SystemPrefs {
        dark_mode,
        reduced_motion: true,
        font_scale: 1.0,
        top_inset: 36.0,
        bottom_inset: 24.0,
    }
}

#[test]
fn home_empty_light_renders_cleanly() {
    let mut app = OpenOfficeApp::new(phone_prefs(false));
    let mut harness = Harness::builder()
        .with_size(phone_size())
        .build(move |ctx| app.render(ctx));
    harness.run();
}

#[test]
fn home_empty_dark_renders_cleanly() {
    let mut app = OpenOfficeApp::new(phone_prefs(true));
    let mut harness = Harness::builder()
        .with_size(phone_size())
        .build(move |ctx| app.render(ctx));
    harness.run();
}

#[test]
fn viewer_text_and_fallback_render_cleanly() {
    let mut app = OpenOfficeApp::new(phone_prefs(false));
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
    let mut app = OpenOfficeApp::new(phone_prefs(true));
    app.open_bytes("mystery.bin".into(), vec![0, 1, 2, 3, 0, 255, 128, 0]);
    let mut harness = Harness::builder()
        .with_size(phone_size())
        .build(move |ctx| app.render(ctx));
    harness.run();
}

#[test]
fn viewer_spreadsheet_grid_renders_cleanly() {
    let mut app = OpenOfficeApp::new(phone_prefs(false));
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
    let mut app = OpenOfficeApp::new(phone_prefs(true));
    app.open_bytes("sample.pdf".into(), pdf.to_vec());
    let mut harness = Harness::builder()
        .with_size(phone_size())
        .build(move |ctx| app.render(ctx));
    harness.run();
}

fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write;
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, data) in entries {
            let _ = w.start_file(*name, opts);
            let _ = w.write_all(data);
        }
        let _ = w.finish();
    }
    buf.into_inner()
}

#[test]
fn viewer_styled_docx_renders_cleanly() {
    let bytes = make_zip(&[
        (
            "word/styles.xml",
            br#"<w:styles><w:style w:type="paragraph" w:styleId="Heading1"><w:pPr><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:color w:val="1F5FBF"/></w:rPr></w:style></w:styles>"#,
        ),
        (
            "word/numbering.xml",
            br#"<w:numbering><w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="1"/></w:num></w:numbering>"#,
        ),
        (
            "word/document.xml",
            br#"<w:document><w:body>
              <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Annual Brief</w:t></w:r></w:p>
              <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>Revenue grew</w:t></w:r></w:p>
              <w:tbl><w:tblGrid><w:gridCol w:w="2880"/><w:gridCol w:w="4320"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:shd w:fill="F3F4F6"/></w:tcPr><w:p><w:r><w:t>Metric</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Value</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
            </w:body></w:document>"#,
        ),
    ]);
    let mut app = OpenOfficeApp::new(phone_prefs(false));
    app.open_bytes("report.docx".into(), bytes);
    let mut harness = Harness::builder()
        .with_size(phone_size())
        .build(move |ctx| app.render(ctx));
    harness.run();
}

#[test]
fn viewer_styled_xlsx_renders_cleanly() {
    let bytes = make_zip(&[
        (
            "[Content_Types].xml",
            br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#,
        ),
        (
            "_rels/.rels",
            br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#,
        ),
        (
            "xl/workbook.xml",
            br#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Budget" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
        ),
        (
            "xl/styles.xml",
            br#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="[$Rp-421]#,##0"/></numFmts><fonts count="1"><font><b/><color rgb="FFFFFFFF"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FF1F4E78"/></patternFill></fill></fills><borders count="1"><border><left style="thin"/><right style="thin"/><top style="thin"/><bottom style="thin"/></border></borders><cellXfs count="1"><xf numFmtId="164" fontId="0" fillId="2" borderId="0"><alignment horizontal="right" wrapText="1"/></xf></cellXfs></styleSheet>"#,
        ),
        (
            "xl/worksheets/sheet1.xml",
            br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" state="frozen"/></sheetView></sheetViews><sheetData><row r="1" ht="26"><c r="A1" s="0"><v>150000</v></c><c r="B1" s="0" t="inlineStr"><is><t>Q1 Total</t></is></c></row></sheetData><mergeCells count="1"><mergeCell ref="B1:C1"/></mergeCells></worksheet>"#,
        ),
    ]);
    let mut app = OpenOfficeApp::new(phone_prefs(false));
    app.open_bytes("budget.xlsx".into(), bytes);
    let mut harness = Harness::builder()
        .with_size(phone_size())
        .build(move |ctx| app.render(ctx));
    harness.run();
}
