//! OpenOffice UI built with egui. Runs as an Android NativeActivity (`cdylib`)
//! and as a desktop binary for fast iteration and CI snapshot tests.

mod pdf_view;
mod sheet_view;

use eframe::egui::{self, CornerRadius, FontId, Margin, RichText, Sense, Stroke, Vec2};
use engine::{BannerKind, DocumentView, InfoReason, OpenDocument};
use extract::SectionLabel;
use guard::Limits;
use platform_android::SystemPrefs;
use sniff::FileKind;
use ui_kit::{icons, widgets, Palette, Radius, Spacing, Spring, TypeScale};

#[derive(Debug, Clone)]
pub struct RecentEntry {
    pub name: String,
    pub kind: FileKind,
    pub size_bytes: u64,
    pub bytes: Vec<u8>,
}

pub struct OpenOfficeApp {
    prefs: SystemPrefs,
    limits: Limits,
    recents: Vec<RecentEntry>,
    active: Option<OpenDocument>,
    show_info_sheet: bool,
    chrome_visible: bool,
    chrome_spring: Spring,
    sheet_spring: Spring,
    sheet_view: sheet_view::SheetViewState,
    pdf_view: pdf_view::PdfViewState,
    theme_initialized: bool,
}

impl Default for OpenOfficeApp {
    fn default() -> Self {
        Self::new(SystemPrefs::default())
    }
}

impl OpenOfficeApp {
    pub fn new(prefs: SystemPrefs) -> Self {
        OpenOfficeApp {
            prefs,
            limits: Limits::default(),
            recents: Vec::new(),
            active: None,
            show_info_sheet: false,
            chrome_visible: true,
            chrome_spring: Spring::smooth(1.0),
            sheet_spring: Spring::smooth(0.0),
            sheet_view: sheet_view::SheetViewState::default(),
            pdf_view: pdf_view::PdfViewState::default(),
            theme_initialized: false,
        }
    }

    pub fn from_android() -> Self {
        let prefs = platform_android::read_system_prefs();
        let mut app = Self::new(prefs);
        if let Some(file) = platform_android::read_launch_intent(app.limits.max_file_bytes) {
            app.open_bytes(file.name, file.bytes);
        }
        app
    }

    pub fn set_dark_mode(&mut self, dark: bool) {
        self.prefs.dark_mode = dark;
        self.theme_initialized = false;
    }

    pub fn open_bytes(&mut self, name: String, bytes: Vec<u8>) {
        let doc = engine::open(name.clone(), bytes.clone(), self.limits);
        self.recents.retain(|r| r.name != name);
        self.recents.insert(
            0,
            RecentEntry {
                name,
                kind: doc.kind,
                size_bytes: doc.size_bytes,
                bytes,
            },
        );
        self.recents.truncate(12);
        self.active = Some(doc);
        self.show_info_sheet = false;
        self.chrome_visible = true;
        self.chrome_spring.set_target(1.0);
        self.sheet_spring.snap(0.0);
        self.sheet_view.reset();
        self.pdf_view.reset();
    }

    pub fn render(&mut self, ctx: &egui::Context) {
        let palette = if !self.theme_initialized {
            self.theme_initialized = true;
            ui_kit::apply_theme(ctx, self.prefs.dark_mode, self.prefs.font_scale)
        } else {
            Palette::for_mode(self.prefs.dark_mode)
        };

        let dt = ctx.input(|i| i.unstable_dt).max(1.0 / 120.0);
        self.chrome_spring
            .set_target(if self.chrome_visible { 1.0 } else { 0.0 });
        self.sheet_spring
            .set_target(if self.show_info_sheet { 1.0 } else { 0.0 });
        let moving = self.chrome_spring.step(dt, self.prefs.reduced_motion)
            | self.sheet_spring.step(dt, self.prefs.reduced_motion);
        if moving {
            ctx.request_repaint();
        }

        if self.active.is_some() {
            self.show_viewer(ctx, palette);
        } else {
            self.show_home(ctx, palette);
        }
    }

    fn show_home(&mut self, ctx: &egui::Context, palette: Palette) {
        egui::TopBottomPanel::top("home_top")
            .exact_height(Spacing::TOP_BAR)
            .frame(
                egui::Frame::NONE
                    .fill(palette.surface)
                    .stroke(Stroke::new(1.0_f32, palette.hairline))
                    .inner_margin(Margin::symmetric(Spacing::LG as i8, 0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new(strings::HOME_TITLE)
                            .size(TypeScale::TITLE)
                            .color(palette.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::icon_button(ui, palette, |p, c, col| {
                            icons::paint_theme_icon(p, c, palette.dark, col);
                        })
                        .clicked()
                        {
                            self.set_dark_mode(!self.prefs.dark_mode);
                        }
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(palette.desk))
            .show(ctx, |ui| {
                if self.recents.is_empty() {
                    self.show_empty_home(ui, palette);
                } else {
                    self.show_recent_list(ui, palette);
                }
            });
    }

    fn show_empty_home(&mut self, ui: &mut egui::Ui, palette: Palette) {
        let avail = ui.available_size();
        ui.vertical_centered(|ui| {
            ui.add_space((avail.y * 0.22).max(Spacing::XXL));

            let (art_rect, _) = ui.allocate_exact_size(Vec2::new(96.0, 84.0), Sense::hover());
            icons::paint_empty_desk(
                ui.painter(),
                art_rect.center(),
                palette.page_paper,
                palette.text_muted,
                palette.accent,
            );

            ui.add_space(Spacing::XL);
            ui.label(
                RichText::new(strings::HOME_EMPTY_TITLE)
                    .size(TypeScale::TITLE)
                    .color(palette.text_primary),
            );
            ui.add_space(Spacing::SM);

            let max_w = (avail.x - Spacing::XXL * 2.0).clamp(200.0, 340.0);
            ui.allocate_ui(Vec2::new(max_w, 0.0), |ui| {
                ui.label(
                    RichText::new(strings::HOME_EMPTY_BODY)
                        .size(TypeScale::SECONDARY)
                        .color(palette.text_secondary),
                );
            });

            ui.add_space(Spacing::XL);
            if widgets::button(ui, strings::HOME_OPEN_SAMPLE, true, palette).clicked() {
                self.open_bytes("Welcome.txt".to_owned(), SAMPLE_WELCOME.as_bytes().to_vec());
            }
        });
    }

    fn show_recent_list(&mut self, ui: &mut egui::Ui, palette: Palette) {
        let mut clicked: Option<(String, Vec<u8>)> = None;

        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(Spacing::LG as i8, Spacing::LG as i8))
                .show(ui, |ui| {
                    for entry in &self.recents {
                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 60.0),
                            Sense::click(),
                        );
                        let pressed = resp.is_pointer_button_down_on();
                        let fill = if pressed {
                            palette.raised
                        } else {
                            palette.surface
                        };
                        ui.painter().rect(
                            rect,
                            CornerRadius::same(Radius::CONTROL as u8),
                            fill,
                            Stroke::new(1.0_f32, palette.hairline),
                            egui::StrokeKind::Inside,
                        );

                        let icon_rect = egui::Rect::from_center_size(
                            egui::pos2(rect.left() + 26.0, rect.center().y),
                            Vec2::new(22.0, 28.0),
                        );
                        icons::paint_folded_page(
                            ui.painter(),
                            icon_rect,
                            palette.family_color(entry.kind.family()),
                            palette.page_paper,
                            palette.text_muted,
                        );

                        let text_x = rect.left() + 50.0;
                        ui.painter().text(
                            egui::pos2(text_x, rect.center().y - 9.0),
                            egui::Align2::LEFT_CENTER,
                            &entry.name,
                            FontId::proportional(TypeScale::BODY),
                            palette.text_primary,
                        );
                        let meta = format!(
                            "{}  {}",
                            entry.kind.label(),
                            strings::format_bytes(entry.size_bytes)
                        );
                        ui.painter().text(
                            egui::pos2(text_x, rect.center().y + 10.0),
                            egui::Align2::LEFT_CENTER,
                            meta,
                            FontId::monospace(TypeScale::META),
                            palette.text_muted,
                        );

                        if resp.clicked() {
                            clicked = Some((entry.name.clone(), entry.bytes.clone()));
                        }
                        ui.add_space(Spacing::SM);
                    }
                });
        });

        if let Some((name, bytes)) = clicked {
            self.open_bytes(name, bytes);
        }
    }

    fn show_viewer(&mut self, ctx: &egui::Context, palette: Palette) {
        let mut go_back = false;
        let mut toggle_info = false;
        let mut request_raw_text = false;

        let Some(doc) = self.active.as_ref() else {
            return;
        };
        let doc_name = doc.name.clone();
        let doc_kind = doc.kind;
        let doc_size = doc.size_bytes;

        if self.chrome_spring.value > 0.02 {
            let alpha = self.chrome_spring.value.clamp(0.0, 1.0);
            egui::TopBottomPanel::top("viewer_top")
                .exact_height(Spacing::TOP_BAR)
                .frame(
                    egui::Frame::NONE
                        .fill(palette.surface_floating.gamma_multiply(alpha))
                        .stroke(Stroke::new(1.0_f32, palette.hairline.gamma_multiply(alpha)))
                        .inner_margin(Margin::symmetric(Spacing::SM as i8, 0)),
                )
                .show(ctx, |ui| {
                    ui.horizontal_centered(|ui| {
                        if widgets::icon_button(ui, palette, icons::paint_back_arrow).clicked() {
                            go_back = true;
                        }
                        ui.add_space(Spacing::XS);

                        let (glyph_rect, _) =
                            ui.allocate_exact_size(Vec2::new(18.0, 22.0), Sense::hover());
                        icons::paint_folded_page(
                            ui.painter(),
                            glyph_rect,
                            palette.family_color(doc_kind.family()),
                            palette.page_paper,
                            palette.text_muted,
                        );
                        ui.add_space(Spacing::SM);

                        ui.label(
                            RichText::new(&doc_name)
                                .size(TypeScale::BODY)
                                .color(palette.text_primary),
                        );

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::icon_button(ui, palette, icons::paint_info_icon).clicked() {
                                toggle_info = true;
                            }
                        });
                    });
                });
        }

        if self.sheet_spring.value > 0.02 {
            egui::TopBottomPanel::bottom("info_sheet")
                .frame(
                    egui::Frame::NONE
                        .fill(palette.surface)
                        .stroke(Stroke::new(1.0_f32, palette.hairline))
                        .inner_margin(Margin::same(Spacing::LG as i8)),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(strings::ACTION_INFO)
                                .size(TypeScale::TITLE)
                                .color(palette.text_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::button(ui, strings::ACTION_CLOSE, false, palette).clicked()
                            {
                                toggle_info = true;
                            }
                        });
                    });
                    ui.add_space(Spacing::MD);
                    widgets::meta_row(ui, strings::META_FORMAT, doc_kind.label(), palette);
                    widgets::meta_row(
                        ui,
                        strings::META_SIZE,
                        &strings::format_bytes(doc_size),
                        palette,
                    );
                });
        } else if let Some(doc) = self.active.as_ref() {
            match &doc.view {
                DocumentView::Spreadsheet { workbook, .. } => {
                    sheet_view::show_bottom_bar(ctx, workbook, &mut self.sheet_view, palette);
                }
                DocumentView::Pdf { doc: pdf_doc } => {
                    pdf_view::show_bottom_bar(
                        ctx,
                        pdf_doc,
                        &mut self.pdf_view,
                        self.prefs.reduced_motion,
                        palette,
                    );
                }
                _ => {}
            }
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(palette.desk))
            .show(ctx, |ui| {
                if let Some(doc) = self.active.as_ref() {
                    match &doc.view {
                        DocumentView::Spreadsheet { workbook, banner } => {
                            sheet_view::show_grid(
                                ui,
                                workbook,
                                *banner,
                                &mut self.sheet_view,
                                palette,
                            );
                        }
                        DocumentView::Pdf { doc: pdf_doc } => {
                            pdf_view::show_page(ctx, ui, pdf_doc, &mut self.pdf_view, palette);
                        }
                        DocumentView::Text { sections, banner } => {
                            show_text_document(ui, sections, *banner, palette);
                        }
                        DocumentView::Encrypted => {
                            show_encrypted_screen(ui, doc, palette);
                        }
                        DocumentView::Info {
                            reason,
                            looks_like_text,
                        } => {
                            if show_info_screen(ui, doc, *reason, *looks_like_text, palette) {
                                request_raw_text = true;
                            }
                        }
                    }
                }
            });

        if go_back {
            self.active = None;
            self.show_info_sheet = false;
        }
        if toggle_info {
            self.show_info_sheet = !self.show_info_sheet;
        }
        if request_raw_text {
            if let Some(doc) = self.active.as_mut() {
                doc.show_as_raw_text(&self.limits);
            }
        }
    }
}

fn show_text_document(
    ui: &mut egui::Ui,
    sections: &[extract::Section],
    banner: Option<BannerKind>,
    palette: Palette,
) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        let avail_w = ui.available_width();
        let page_w = (avail_w - Spacing::LG * 2.0).clamp(200.0, 720.0);
        let side = ((avail_w - page_w) * 0.5).max(Spacing::SM);

        egui::Frame::NONE
            .inner_margin(Margin {
                left: side as i8,
                right: side as i8,
                top: Spacing::LG as i8,
                bottom: Spacing::XXL as i8,
            })
            .show(ui, |ui| {
                ui.set_width(page_w);

                if let Some(kind) = banner {
                    let msg = match kind {
                        BannerKind::Partial => strings::BANNER_PARTIAL,
                        BannerKind::Truncated => strings::BANNER_TRUNCATED,
                        BannerKind::Rough => strings::BANNER_ROUGH,
                        BannerKind::PlainTextPreview => strings::BANNER_PLAIN_PREVIEW,
                    };
                    widgets::notice_banner(ui, msg, palette);
                    ui.add_space(Spacing::MD);
                }

                for (idx, section) in sections.iter().enumerate() {
                    if idx > 0 {
                        ui.add_space(Spacing::LG);
                    }
                    egui::Frame::NONE
                        .fill(palette.page_paper)
                        .stroke(Stroke::new(1.0_f32, palette.hairline))
                        .corner_radius(CornerRadius::same(Radius::CONTROL as u8))
                        .shadow(palette.paper_shadow())
                        .inner_margin(Margin::same(Spacing::XL as i8))
                        .show(ui, |ui| {
                            ui.set_width((page_w - Spacing::XL * 2.0).max(120.0));
                            match section.label {
                                SectionLabel::None => {}
                                SectionLabel::Sheet(n) => {
                                    ui.label(
                                        RichText::new(strings::sheet_label(n))
                                            .size(TypeScale::META)
                                            .color(palette.text_muted),
                                    );
                                    ui.add_space(Spacing::SM);
                                }
                                SectionLabel::Slide(n) => {
                                    ui.label(
                                        RichText::new(strings::slide_label(n))
                                            .size(TypeScale::META)
                                            .color(palette.text_muted),
                                    );
                                    ui.add_space(Spacing::SM);
                                }
                            }
                            ui.label(
                                RichText::new(&section.text)
                                    .size(TypeScale::BODY)
                                    .color(palette.text_primary),
                            );
                        });
                }
            });
    });
}

fn show_encrypted_screen(ui: &mut egui::Ui, doc: &OpenDocument, palette: Palette) {
    show_card_screen(
        ui,
        doc,
        palette,
        strings::ENCRYPTED_TITLE,
        strings::ENCRYPTED_BODY,
        true,
        false,
    );
}

fn show_info_screen(
    ui: &mut egui::Ui,
    doc: &OpenDocument,
    reason: InfoReason,
    looks_like_text: bool,
    palette: Palette,
) -> bool {
    let (title, body) = match reason {
        InfoReason::TooLarge => (strings::INFO_TOO_LARGE_TITLE, strings::INFO_TOO_LARGE_BODY),
        InfoReason::TimedOut => (strings::INFO_TIMED_OUT_TITLE, strings::INFO_TIMED_OUT_BODY),
        InfoReason::FormatNotReady => (strings::INFO_NOT_READY_TITLE, strings::INFO_NOT_READY_BODY),
        InfoReason::Damaged => (strings::INFO_DAMAGED_TITLE, strings::INFO_DAMAGED_BODY),
        InfoReason::Unrecognized => (
            strings::INFO_UNRECOGNIZED_TITLE,
            strings::INFO_UNRECOGNIZED_BODY,
        ),
        InfoReason::Empty => (strings::INFO_EMPTY_TITLE, strings::INFO_EMPTY_BODY),
    };
    show_card_screen(ui, doc, palette, title, body, false, looks_like_text)
}

fn show_card_screen(
    ui: &mut egui::Ui,
    doc: &OpenDocument,
    palette: Palette,
    title: &str,
    body: &str,
    locked: bool,
    offer_raw_text: bool,
) -> bool {
    let mut show_text = false;
    let avail_w = ui.available_width();
    let card_w = (avail_w - Spacing::LG * 2.0).clamp(220.0, 420.0);
    let side = ((avail_w - card_w) * 0.5).max(Spacing::SM);

    egui::Frame::NONE
        .inner_margin(Margin {
            left: side as i8,
            right: side as i8,
            top: Spacing::XXL as i8,
            bottom: Spacing::XL as i8,
        })
        .show(ui, |ui| {
            egui::Frame::NONE
                .fill(palette.surface)
                .stroke(Stroke::new(1.0_f32, palette.hairline))
                .corner_radius(CornerRadius::same(Radius::CARD as u8))
                .shadow(palette.paper_shadow())
                .inner_margin(Margin::same(Spacing::XL as i8))
                .show(ui, |ui| {
                    ui.set_width((card_w - Spacing::XL * 2.0).max(160.0));
                    if locked {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(24.0, 24.0), Sense::hover());
                        icons::paint_lock_icon(ui.painter(), r.center(), palette.text_secondary);
                        ui.add_space(Spacing::MD);
                    }
                    ui.label(
                        RichText::new(title)
                            .size(TypeScale::TITLE)
                            .color(palette.text_primary),
                    );
                    ui.add_space(Spacing::SM);
                    ui.label(
                        RichText::new(body)
                            .size(TypeScale::SECONDARY)
                            .color(palette.text_secondary),
                    );
                    ui.add_space(Spacing::LG);
                    widgets::meta_row(ui, strings::META_FORMAT, doc.kind.label(), palette);
                    widgets::meta_row(
                        ui,
                        strings::META_SIZE,
                        &strings::format_bytes(doc.size_bytes),
                        palette,
                    );

                    if offer_raw_text {
                        ui.add_space(Spacing::LG);
                        if widgets::button(ui, strings::ACTION_SHOW_TEXT, true, palette).clicked() {
                            show_text = true;
                        }
                    }
                });
        });

    show_text
}

impl eframe::App for OpenOfficeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.render(ctx);
    }
}

#[cfg(target_os = "android")]
#[no_mangle]
pub fn android_main(app: winit::platform::android::activity::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default().with_max_level(log::LevelFilter::Info),
    );
    let options = eframe::NativeOptions {
        android_app: Some(app),
        ..Default::default()
    };
    if let Err(err) = eframe::run_native(
        strings::APP_NAME,
        options,
        Box::new(|_cc| Ok(Box::new(OpenOfficeApp::from_android()))),
    ) {
        log::error!("eframe exited with error: {err}");
    }
}

const SAMPLE_WELCOME: &str = "\
OpenOffice\n\
\n\
This is a sample text file.\n\
\n\
Open any document from Files, Mail, or a messaging app and choose Open with OpenOffice. \
Supported formats are detected from their contents, not only their file extension.\n\
\n\
Phases 0-2 include format detection, crash and timeout isolation, a virtualized spreadsheet \
grid (XLSX, XLS, ODS, CSV), pure-Rust PDF rendering, and tolerant text extraction for \
DOCX, PPTX, ODT, ODP, RTF, TXT, DOC, and PPT.";
