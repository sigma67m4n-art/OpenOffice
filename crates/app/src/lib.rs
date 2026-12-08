//! OpenOffice UI built with egui following Apple's layout, typography, and
//! fluid motion principles. Runs as an Android NativeActivity (`cdylib`) and as
//! a desktop test target.

mod doc_view;
mod history;
mod pdf_view;
mod sheet_view;

use std::collections::HashMap;

use eframe::egui::{
    self, pos2, vec2, ColorImage, CornerRadius, FontId, Margin, Rect, RichText, Sense, Stroke,
    TextureHandle, TextureOptions, Vec2,
};
use engine::{BannerKind, DocumentView, InfoReason, OpenDocument};
use extract::{Block, SectionLabel};
use guard::Limits;
use history::{HistoryStore, RecentEntry};
use platform_android::SystemPrefs;
use ui_kit::{icons, widgets, Palette, Radius, Spacing, Spring, TypeScale};

type ImageCache = HashMap<(usize, usize), Option<(TextureHandle, [f32; 2])>>;

pub struct OpenOfficeApp {
    prefs: SystemPrefs,
    limits: Limits,
    history: HistoryStore,
    recents: Vec<RecentEntry>,
    active: Option<OpenDocument>,
    show_info_sheet: bool,
    chrome_visible: bool,
    chrome_spring: Spring,
    sheet_spring: Spring,
    theme_spring: Spring,
    view_spring: Spring,
    doc_zoom: Spring,
    image_cache: ImageCache,
    rich_image_cache: doc_view::DocImageCache,
    sheet_view: sheet_view::SheetViewState,
    pdf_view: pdf_view::PdfViewState,
    fonts_installed: bool,
    theme_initialized: bool,
}

impl Default for OpenOfficeApp {
    fn default() -> Self {
        Self::new(SystemPrefs::default())
    }
}

impl OpenOfficeApp {
    pub fn new(prefs: SystemPrefs) -> Self {
        Self::with_history(prefs, HistoryStore::default())
    }

    fn with_history(prefs: SystemPrefs, history: HistoryStore) -> Self {
        let recents = history.load();
        OpenOfficeApp {
            prefs,
            limits: Limits::default(),
            history,
            recents,
            active: None,
            show_info_sheet: false,
            chrome_visible: true,
            chrome_spring: Spring::smooth(1.0),
            sheet_spring: Spring::smooth(0.0),
            theme_spring: Spring {
                response: 0.28,
                ..Spring::smooth(if prefs.dark_mode { 1.0 } else { 0.0 })
            },
            view_spring: Spring {
                response: 0.30,
                ..Spring::smooth(0.0)
            },
            doc_zoom: Spring::smooth(1.0),
            image_cache: HashMap::new(),
            rich_image_cache: HashMap::new(),
            sheet_view: sheet_view::SheetViewState::default(),
            pdf_view: pdf_view::PdfViewState::default(),
            fonts_installed: false,
            theme_initialized: false,
        }
    }

    pub fn from_android() -> Self {
        let prefs = platform_android::read_system_prefs();
        let history = HistoryStore::new(platform_android::data_dir());
        let mut app = Self::with_history(prefs, history);
        if let Some(file) = platform_android::poll_incoming_file() {
            app.open_bytes(file.name, file.bytes);
        }
        app
    }

    pub fn set_dark_mode(&mut self, dark: bool) {
        self.prefs.dark_mode = dark;
        self.theme_spring.set_target(if dark { 1.0 } else { 0.0 });
        self.theme_initialized = false;
    }

    pub fn open_bytes(&mut self, name: String, bytes: Vec<u8>) {
        let doc = engine::open(name.clone(), bytes.clone(), self.limits);
        self.history
            .record(&mut self.recents, name, doc.kind, doc.size_bytes, bytes);
        self.active = Some(doc);
        self.show_info_sheet = false;
        self.chrome_visible = true;
        self.chrome_spring.set_target(1.0);
        self.sheet_spring.snap(0.0);
        self.view_spring.snap(0.0);
        self.view_spring.set_target(1.0);
        self.doc_zoom.snap(1.0);
        self.image_cache.clear();
        self.rich_image_cache.clear();
        self.sheet_view.reset();
        self.pdf_view.reset();
    }

    pub fn render(&mut self, ctx: &egui::Context) {
        if !self.fonts_installed {
            self.fonts_installed = true;
            ui_kit::install_system_fonts(ctx);
            // egui applies set_fonts on the next frame; repaint once before using
            // custom medium/semibold font families.
            ctx.request_repaint();
            return;
        }

        // Pick up files delivered by ACTION_OPEN_DOCUMENT, ACTION_VIEW, or ACTION_SEND.
        if let Some(file) = platform_android::poll_incoming_file() {
            self.open_bytes(file.name, file.bytes);
        }
        #[cfg(target_os = "android")]
        ctx.request_repaint_after(std::time::Duration::from_millis(250));

        let dt = ctx.input(|i| i.unstable_dt).max(1.0 / 120.0);
        self.chrome_spring
            .set_target(if self.chrome_visible { 1.0 } else { 0.0 });
        self.sheet_spring
            .set_target(if self.show_info_sheet { 1.0 } else { 0.0 });
        self.view_spring.set_target(1.0);
        let moving = self.chrome_spring.step(dt, self.prefs.reduced_motion)
            | self.sheet_spring.step(dt, self.prefs.reduced_motion)
            | self.theme_spring.step(dt, self.prefs.reduced_motion)
            | self.view_spring.step(dt, self.prefs.reduced_motion);
        if moving {
            ctx.request_repaint();
        }

        if !self.theme_initialized {
            self.theme_initialized = true;
            ui_kit::apply_theme(ctx, self.prefs.dark_mode, self.prefs.font_scale);
        }
        let palette = Palette::lerp(self.theme_spring.value);

        if self.active.is_some() {
            self.show_viewer(ctx, palette);
        } else {
            self.show_home(ctx, palette);
        }
    }

    fn show_home(&mut self, ctx: &egui::Context, palette: Palette) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(palette.desk))
            .show(ctx, |ui| {
                // Safe-area top spacing + Apple Large Title header.
                ui.add_space(self.prefs.top_inset + Spacing::LG);

                egui::Frame::NONE
                    .inner_margin(Margin::symmetric(Spacing::EDGE as i8, 0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(strings::HOME_TITLE)
                                    .font(TypeScale::large_title())
                                    .color(palette.text_primary),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let rot = self.theme_spring.value * std::f32::consts::PI;
                                    if widgets::icon_button(ui, palette, true, |p, c, col| {
                                        icons::paint_theme_icon(p, c, palette.dark, rot, col);
                                    })
                                    .clicked()
                                    {
                                        self.set_dark_mode(!self.prefs.dark_mode);
                                    }
                                    ui.add_space(Spacing::SM);
                                    if widgets::header_primary_button(
                                        ui,
                                        strings::HOME_OPEN_SHORT,
                                        palette,
                                    )
                                    .clicked()
                                    {
                                        platform_android::open_file_picker();
                                    }
                                },
                            );
                        });
                    });

                if self.recents.is_empty() {
                    self.show_empty_home(ui, palette);
                } else {
                    ui.add_space(Spacing::LG);
                    self.show_recent_list(ui, palette);
                }
            });
    }

    fn show_empty_home(&mut self, ui: &mut egui::Ui, palette: Palette) {
        let avail = ui.available_size();
        let enter_rise = (1.0 - self.view_spring.value).clamp(0.0, 1.0) * 10.0;
        ui.vertical_centered(|ui| {
            // Optical center: slightly above true vertical midpoint + calm entrance rise.
            ui.add_space((avail.y * 0.20).max(Spacing::XXL) + enter_rise);

            let (art_rect, _) = ui.allocate_exact_size(Vec2::new(88.0, 84.0), Sense::hover());
            icons::paint_empty_desk(
                ui.painter(),
                art_rect.center(),
                palette.page_paper,
                palette.desk,
                palette.hairline,
                palette.accent,
            );

            ui.add_space(Spacing::XL);
            ui.label(
                RichText::new(strings::HOME_EMPTY_TITLE)
                    .font(TypeScale::title())
                    .color(palette.text_primary),
            );
            ui.add_space(Spacing::SM);

            let max_w = (avail.x - Spacing::XXL * 2.0).clamp(220.0, 320.0);
            ui.allocate_ui(Vec2::new(max_w, 0.0), |ui| {
                ui.label(
                    RichText::new(strings::HOME_EMPTY_BODY)
                        .font(TypeScale::secondary())
                        .line_height(Some(21.0))
                        .color(palette.text_secondary),
                );
            });

            ui.add_space(Spacing::XL + Spacing::XS);
            if widgets::button(ui, strings::HOME_OPEN_FILE, true, palette).clicked() {
                platform_android::open_file_picker();
            }
            ui.add_space(Spacing::MD);
            if widgets::button(ui, strings::HOME_OPEN_SAMPLE, false, palette).clicked() {
                self.open_bytes("Welcome.txt".to_owned(), SAMPLE_WELCOME.as_bytes().to_vec());
            }
        });
    }

    /// iOS Inset Grouped List: one continuous rounded surface with inset
    /// hairline dividers aligned to the text column, right disclosure chevrons,
    /// and a quiet "Clear" history action.
    fn show_recent_list(&mut self, ui: &mut egui::Ui, palette: Palette) {
        let mut clicked: Option<(String, Vec<u8>)> = None;
        let mut clear_requested = false;

        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Frame::NONE
                .inner_margin(Margin {
                    left: Spacing::EDGE as i8,
                    right: Spacing::EDGE as i8,
                    top: Spacing::XS as i8,
                    bottom: (self.prefs.bottom_inset + Spacing::XL) as i8,
                })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{}", self.recents.len()))
                                .font(TypeScale::mono_meta())
                                .color(palette.text_muted),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let resp = ui.add(
                                egui::Button::new(
                                    RichText::new(strings::ACTION_CLEAR_HISTORY)
                                        .font(TypeScale::secondary())
                                        .color(palette.text_secondary),
                                )
                                .frame(false),
                            );
                            if resp.clicked() {
                                clear_requested = true;
                            }
                        });
                    });
                    ui.add_space(Spacing::SM);

                    egui::Frame::NONE
                        .fill(palette.surface)
                        .stroke(Stroke::new(1.0_f32, palette.hairline))
                        .corner_radius(CornerRadius::same(Radius::CARD as u8))
                        .shadow(palette.paper_shadow())
                        .show(ui, |ui| {
                            let count = self.recents.len();
                            for (idx, entry) in self.recents.iter().enumerate() {
                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), 68.0),
                                    Sense::click(),
                                );
                                if resp.is_pointer_button_down_on() {
                                    ui.painter().rect_filled(
                                        rect,
                                        CornerRadius::same(Radius::CONTROL as u8),
                                        palette.raised,
                                    );
                                }

                                let icon_rect = egui::Rect::from_center_size(
                                    pos2(rect.left() + 30.0, rect.center().y),
                                    Vec2::new(26.0, 34.0),
                                );
                                icons::paint_folded_page(
                                    ui.painter(),
                                    icon_rect,
                                    palette.family_color(entry.kind.family()),
                                    palette.page_paper,
                                    palette.text_muted,
                                );

                                let text_x = rect.left() + 58.0;
                                let max_text_w = (rect.right() - 40.0 - text_x).max(40.0);
                                let mut name_job = egui::text::LayoutJob::single_section(
                                    entry.name.clone(),
                                    egui::TextFormat::simple(
                                        TypeScale::body_medium(),
                                        palette.text_primary,
                                    ),
                                );
                                name_job.wrap.max_width = max_text_w;
                                name_job.wrap.max_rows = 1;
                                name_job.wrap.break_anywhere = true;
                                let name_galley = ui.painter().layout_job(name_job);
                                ui.painter().galley(
                                    pos2(
                                        text_x,
                                        rect.center().y - 10.0 - name_galley.size().y * 0.5,
                                    ),
                                    name_galley,
                                    egui::Color32::TRANSPARENT,
                                );

                                let meta = format!(
                                    "{} · {}",
                                    entry.kind.label(),
                                    strings::format_bytes(entry.size_bytes)
                                );
                                let text_clip = Rect::from_min_max(
                                    pos2(text_x, rect.top()),
                                    pos2(text_x + max_text_w, rect.bottom()),
                                );
                                ui.painter().with_clip_rect(text_clip).text(
                                    pos2(text_x, rect.center().y + 11.0),
                                    egui::Align2::LEFT_CENTER,
                                    meta,
                                    TypeScale::mono_meta(),
                                    palette.text_muted,
                                );

                                icons::paint_chevron_right(
                                    ui.painter(),
                                    pos2(rect.right() - 18.0, rect.center().y),
                                    palette.text_muted,
                                );

                                if idx + 1 < count {
                                    ui.painter().line_segment(
                                        [
                                            pos2(text_x, rect.bottom()),
                                            pos2(rect.right(), rect.bottom()),
                                        ],
                                        Stroke::new(1.0_f32, palette.hairline),
                                    );
                                }

                                if resp.clicked() {
                                    if let Some(bytes) = self.history.load_bytes(entry) {
                                        clicked = Some((entry.name.clone(), bytes));
                                    }
                                }
                            }
                        });
                });
        });

        if clear_requested {
            self.history.clear(&mut self.recents);
        } else if let Some((name, bytes)) = clicked {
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
                .show_separator_line(false)
                .frame(
                    egui::Frame::NONE
                        .fill(palette.surface_floating.gamma_multiply(alpha))
                        .stroke(Stroke::new(1.0_f32, palette.hairline.gamma_multiply(alpha)))
                        .inner_margin(Margin {
                            left: Spacing::MD as i8,
                            right: Spacing::MD as i8,
                            top: (self.prefs.top_inset + Spacing::XS) as i8,
                            bottom: Spacing::XS as i8,
                        }),
                )
                .show(ctx, |ui| {
                    ui.set_min_height(Spacing::TOP_BAR);
                    ui.horizontal_centered(|ui| {
                        if widgets::back_button(ui, strings::HOME_TITLE, palette).clicked() {
                            go_back = true;
                        }
                        ui.add_space(Spacing::SM);

                        let (glyph_rect, _) =
                            ui.allocate_exact_size(Vec2::new(18.0, 23.0), Sense::hover());
                        icons::paint_folded_page(
                            ui.painter(),
                            glyph_rect,
                            palette.family_color(doc_kind.family()),
                            palette.page_paper,
                            palette.text_muted,
                        );
                        ui.add_space(Spacing::SM);

                        let title_w =
                            (ui.available_width() - Spacing::TOUCH_ROW - Spacing::SM).max(40.0);
                        ui.allocate_ui_with_layout(
                            vec2(title_w, Spacing::TOUCH_ROW),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&doc_name)
                                            .font(TypeScale::nav_title())
                                            .color(palette.text_primary),
                                    )
                                    .truncate(),
                                );
                            },
                        );

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::icon_button(ui, palette, false, icons::paint_info_icon)
                                .clicked()
                            {
                                toggle_info = true;
                            }
                        });
                    });
                });
        }

        if self.sheet_spring.value > 0.02 {
            egui::TopBottomPanel::bottom("info_sheet")
                .show_separator_line(false)
                .frame(
                    egui::Frame::NONE
                        .fill(palette.surface)
                        .stroke(Stroke::new(1.0_f32, palette.hairline))
                        .corner_radius(CornerRadius {
                            nw: Radius::CARD as u8,
                            ne: Radius::CARD as u8,
                            sw: 0,
                            se: 0,
                        })
                        .inner_margin(Margin {
                            left: Spacing::EDGE as i8,
                            right: Spacing::EDGE as i8,
                            top: Spacing::LG as i8,
                            bottom: (self.prefs.bottom_inset + Spacing::LG) as i8,
                        }),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(strings::ACTION_INFO)
                                .font(TypeScale::title())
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
                    widgets::meta_row(ui, strings::META_FORMAT, doc_kind.label(), true, palette);
                    widgets::meta_row(
                        ui,
                        strings::META_SIZE,
                        &strings::format_bytes(doc_size),
                        false,
                        palette,
                    );
                });
        } else if let Some(doc) = self.active.as_ref() {
            match &doc.view {
                DocumentView::Spreadsheet { workbook, .. } => {
                    sheet_view::show_bottom_bar(
                        ctx,
                        workbook,
                        &mut self.sheet_view,
                        self.prefs.reduced_motion,
                        self.prefs.bottom_inset,
                        palette,
                    );
                }
                DocumentView::Pdf { doc: pdf_doc } => {
                    pdf_view::show_bottom_bar(
                        ctx,
                        pdf_doc,
                        &mut self.pdf_view,
                        self.prefs.reduced_motion,
                        self.prefs.bottom_inset,
                        palette,
                    );
                }
                DocumentView::RichDoc { .. } | DocumentView::Text { .. } => {
                    show_text_zoom_bar(
                        ctx,
                        &mut self.doc_zoom,
                        self.prefs.reduced_motion,
                        self.prefs.bottom_inset,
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
                        DocumentView::RichDoc { doc: rich, banner } => {
                            doc_view::show(
                                ctx,
                                ui,
                                rich,
                                *banner,
                                self.doc_zoom.value,
                                &mut self.rich_image_cache,
                                self.prefs.bottom_inset,
                                palette,
                            );
                        }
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
                            show_text_document(
                                ctx,
                                ui,
                                sections,
                                *banner,
                                self.doc_zoom.value,
                                &mut self.image_cache,
                                self.prefs.bottom_inset,
                                palette,
                            );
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
            self.view_spring.snap(0.0);
            self.view_spring.set_target(1.0);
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

fn show_text_zoom_bar(
    ctx: &egui::Context,
    zoom: &mut Spring,
    reduced_motion: bool,
    bottom_inset: f32,
    palette: Palette,
) {
    let (touch_zoom, wheel_zoom) = ctx.input(|i| {
        let mt = i.multi_touch().map(|m| m.zoom_delta);
        (mt, i.zoom_delta())
    });
    if let Some(zd) = touch_zoom {
        if (zd - 1.0).abs() > 0.0005 {
            zoom.snap((zoom.value * zd).clamp(0.6, 2.5));
            ctx.request_repaint();
        }
    } else if (wheel_zoom - 1.0).abs() > 0.001 {
        zoom.set_target((zoom.target * wheel_zoom).clamp(0.6, 2.5));
    }
    let dt = ctx.input(|i| i.unstable_dt).max(1.0 / 120.0);
    if zoom.step(dt, reduced_motion) {
        ctx.request_repaint();
    }

    egui::TopBottomPanel::bottom("text_zoom_bar")
        .show_separator_line(false)
        .frame(
            egui::Frame::NONE
                .fill(egui::Color32::TRANSPARENT)
                .inner_margin(Margin {
                    left: Spacing::LG as i8,
                    right: Spacing::LG as i8,
                    top: Spacing::SM as i8,
                    bottom: (bottom_inset + Spacing::MD) as i8,
                }),
        )
        .show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                egui::Frame::NONE
                    .fill(palette.surface_floating)
                    .stroke(Stroke::new(1.0_f32, palette.hairline))
                    .corner_radius(CornerRadius::same(Radius::PILL as u8))
                    .shadow(palette.floating_shadow())
                    .inner_margin(Margin::symmetric(Spacing::SM as i8, Spacing::XS as i8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if widgets::pill_action(ui, "-", palette).clicked() {
                                zoom.set_target((zoom.target - 0.2).clamp(0.6, 2.5));
                            }
                            ui.label(
                                RichText::new(format!("{}%", (zoom.value * 100.0).round() as i32))
                                    .font(FontId::monospace(TypeScale::CAPTION))
                                    .color(palette.text_secondary),
                            );
                            if widgets::pill_action(ui, "+", palette).clicked() {
                                zoom.set_target((zoom.target + 0.2).clamp(0.6, 2.5));
                            }
                        });
                    });
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn show_text_document(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    sections: &[extract::Section],
    banner: Option<BannerKind>,
    zoom: f32,
    image_cache: &mut ImageCache,
    bottom_inset: f32,
    palette: Palette,
) {
    let z = zoom.clamp(0.6, 2.5);
    let body_px = (TypeScale::BODY * z).clamp(11.0, 36.0);
    let line_h = body_px * 1.5;

    egui::ScrollArea::vertical().show(ui, |ui| {
        let avail_w = ui.available_width();
        let page_w = (avail_w - Spacing::EDGE * 2.0).clamp(200.0, 720.0);
        let side = ((avail_w - page_w) * 0.5).max(Spacing::MD);
        let content_w = (page_w - Spacing::XL * 2.0).max(120.0);

        egui::Frame::NONE
            .inner_margin(Margin {
                left: side as i8,
                right: side as i8,
                top: Spacing::LG as i8,
                bottom: (bottom_inset + Spacing::XXL) as i8,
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

                for (sec_idx, section) in sections.iter().enumerate() {
                    if sec_idx > 0 {
                        ui.add_space(Spacing::LG);
                    }
                    egui::Frame::NONE
                        .fill(palette.page_paper)
                        .stroke(Stroke::new(1.0_f32, palette.hairline))
                        .corner_radius(CornerRadius::same(Radius::CARD as u8))
                        .shadow(palette.paper_shadow())
                        .inner_margin(Margin::same(Spacing::XL as i8))
                        .show(ui, |ui| {
                            ui.set_width(content_w);
                            match section.label {
                                SectionLabel::None => {}
                                SectionLabel::Sheet(n) => {
                                    ui.label(
                                        RichText::new(strings::sheet_label(n))
                                            .font(TypeScale::mono_meta())
                                            .color(palette.text_muted),
                                    );
                                    ui.add_space(Spacing::SM);
                                }
                                SectionLabel::Slide(n) => {
                                    ui.label(
                                        RichText::new(strings::slide_label(n))
                                            .font(TypeScale::mono_meta())
                                            .color(palette.text_muted),
                                    );
                                    ui.add_space(Spacing::SM);
                                }
                            }

                            if section.blocks.is_empty() {
                                ui.label(
                                    RichText::new(&section.text)
                                        .font(FontId::proportional(body_px))
                                        .line_height(Some(line_h))
                                        .color(palette.text_primary),
                                );
                            } else {
                                for (blk_idx, block) in section.blocks.iter().enumerate() {
                                    if blk_idx > 0 {
                                        ui.add_space(Spacing::MD);
                                    }
                                    match block {
                                        Block::Text(text) => {
                                            ui.label(
                                                RichText::new(text)
                                                    .font(FontId::proportional(body_px))
                                                    .line_height(Some(line_h))
                                                    .color(palette.text_primary),
                                            );
                                        }
                                        Block::Image { name, bytes } => {
                                            let key = (sec_idx, blk_idx);
                                            let entry =
                                                image_cache.entry(key).or_insert_with(|| {
                                                    decode_embedded_image(ctx, key, bytes)
                                                });
                                            if let Some((tex, [iw, ih])) = entry {
                                                // Strict aspect-ratio-preserving fit inside page width.
                                                let max_w = content_w;
                                                let target_w = (*iw * z).min(max_w).max(48.0);
                                                let aspect = (*ih / (*iw).max(1.0)).clamp(0.1, 4.0);
                                                let target_h = (target_w * aspect).min(560.0 * z);
                                                let final_w = (target_h / aspect).min(max_w);
                                                egui::Frame::NONE
                                                    .stroke(Stroke::new(1.0_f32, palette.hairline))
                                                    .corner_radius(CornerRadius::same(
                                                        Radius::TAG as u8,
                                                    ))
                                                    .show(ui, |ui| {
                                                        ui.image((
                                                            tex.id(),
                                                            vec2(final_w, target_h),
                                                        ));
                                                    });
                                            } else {
                                                ui.label(
                                                    RichText::new(format!("Image: {name}"))
                                                        .font(TypeScale::mono_meta())
                                                        .color(palette.text_muted),
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                        });
                }
            });
    });
}

fn decode_embedded_image(
    ctx: &egui::Context,
    key: (usize, usize),
    bytes: &[u8],
) -> Option<(TextureHandle, [f32; 2])> {
    let raw = bytes.to_vec();
    let decoded = guard::catch(move || {
        let img = image::load_from_memory(&raw).ok()?;
        let max_side = 1280u32;
        let img = if img.width() > max_side || img.height() > max_side {
            img.thumbnail(max_side, max_side)
        } else {
            img
        };
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        Some((w as usize, h as usize, rgba.into_raw()))
    })
    .ok()
    .flatten()?;

    let (w, h, pixels) = decoded;
    let color = ColorImage::from_rgba_unmultiplied([w, h], &pixels);
    let tex = ctx.load_texture(
        format!("doc_img_{}_{}", key.0, key.1),
        color,
        TextureOptions::LINEAR,
    );
    Some((tex, [w as f32, h as f32]))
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
    let card_w = (avail_w - Spacing::EDGE * 2.0).clamp(220.0, 420.0);
    let side = ((avail_w - card_w) * 0.5).max(Spacing::MD);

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
                        let (r, _) = ui.allocate_exact_size(Vec2::new(26.0, 26.0), Sense::hover());
                        icons::paint_lock_icon(ui.painter(), r.center(), palette.text_secondary);
                        ui.add_space(Spacing::MD);
                    }
                    ui.label(
                        RichText::new(title)
                            .font(TypeScale::title())
                            .color(palette.text_primary),
                    );
                    ui.add_space(Spacing::SM);
                    ui.label(
                        RichText::new(body)
                            .font(TypeScale::secondary())
                            .line_height(Some(21.0))
                            .color(palette.text_secondary),
                    );
                    ui.add_space(Spacing::LG);
                    widgets::meta_row(ui, strings::META_FORMAT, doc.kind.label(), true, palette);
                    widgets::meta_row(
                        ui,
                        strings::META_SIZE,
                        &strings::format_bytes(doc.size_bytes),
                        false,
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
    platform_android::init(app.vm_as_ptr(), app.activity_as_ptr());

    let _ = guard::catch(move || {
        let options = eframe::NativeOptions {
            android_app: Some(app),
            ..Default::default()
        };
        if let Err(err) = eframe::run_native(
            strings::APP_NAME,
            options,
            Box::new(|cc| {
                ui_kit::install_system_fonts(&cc.egui_ctx);
                let mut app = OpenOfficeApp::from_android();
                app.fonts_installed = true;
                Ok(Box::new(app))
            }),
        ) {
            log::error!("eframe exited with error: {err}");
        }
    });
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
