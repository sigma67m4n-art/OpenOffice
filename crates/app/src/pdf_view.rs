//! Pure-Rust PDF viewer with buttery 60 fps GPU-scaled zoom (re-rasterizes
//! crisp pixels only once zoom settles), 1:1 two-finger pinch, and page nav.

use eframe::egui::{
    self, vec2, ColorImage, CornerRadius, FontId, Margin, RichText, Stroke, TextureHandle,
    TextureOptions,
};
use fmt_pdf::PdfDoc;
use ui_kit::{widgets, Palette, Radius, Spacing, Spring, TypeScale};

const MAX_CACHED_PAGES: usize = 4;

struct CachedPage {
    page_index: usize,
    zoom_bucket: u16,
    texture: TextureHandle,
}

pub struct PdfViewState {
    pub page: usize,
    pub zoom: Spring,
    pinching: bool,
    cache: Vec<CachedPage>,
}

impl Default for PdfViewState {
    fn default() -> Self {
        PdfViewState {
            page: 0,
            zoom: Spring::smooth(1.0),
            pinching: false,
            cache: Vec::new(),
        }
    }
}

impl PdfViewState {
    pub fn reset(&mut self) {
        self.page = 0;
        self.zoom.snap(1.0);
        self.pinching = false;
        self.cache.clear();
    }

    /// Returns an already-cached texture for `page_index` (at any zoom) while
    /// actively zooming so GPU bilinear scaling keeps 60/120 fps with zero
    /// stutter; re-rasterizes at crisp target resolution once settled.
    fn get_or_render(
        &mut self,
        ctx: &egui::Context,
        doc: &PdfDoc,
        page_index: usize,
        render_scale: f32,
        defer_reraster: bool,
    ) -> Option<TextureHandle> {
        let zoom_bucket = (render_scale * 4.0).round().clamp(2.0, 16.0) as u16;
        if let Some(hit) = self
            .cache
            .iter()
            .find(|c| c.page_index == page_index && c.zoom_bucket == zoom_bucket)
        {
            return Some(hit.texture.clone());
        }

        if defer_reraster {
            if let Some(any_hit) = self.cache.iter().rev().find(|c| c.page_index == page_index) {
                return Some(any_hit.texture.clone());
            }
        }

        let bucket_scale = f32::from(zoom_bucket) / 4.0;
        let rendered = doc.render_page(page_index, bucket_scale)?;
        let image = ColorImage::from_rgba_premultiplied(
            [rendered.width, rendered.height],
            &rendered.premul_rgba,
        );
        let texture = ctx.load_texture(
            format!("pdf_p{page_index}_z{zoom_bucket}"),
            image,
            TextureOptions::LINEAR,
        );
        if self.cache.len() >= MAX_CACHED_PAGES {
            self.cache.remove(0);
        }
        self.cache.push(CachedPage {
            page_index,
            zoom_bucket,
            texture: texture.clone(),
        });
        Some(texture)
    }
}

pub fn show_bottom_bar(
    ctx: &egui::Context,
    doc: &PdfDoc,
    state: &mut PdfViewState,
    reduced_motion: bool,
    bottom_inset: f32,
    palette: Palette,
) {
    let page_count = doc.page_count();
    if page_count == 0 {
        return;
    }
    if state.page >= page_count {
        state.page = page_count - 1;
    }

    // 1:1 direct pinch-to-zoom tracking on Android touchscreens + trackpad zoom.
    let (touch_zoom, wheel_zoom) = ctx.input(|i| {
        let mt = i.multi_touch().map(|m| m.zoom_delta);
        (mt, i.zoom_delta())
    });

    if let Some(zd) = touch_zoom {
        state.pinching = true;
        if (zd - 1.0).abs() > 0.0005 {
            let next = (state.zoom.value * zd).clamp(0.5, 3.5);
            state.zoom.snap(next);
            ctx.request_repaint();
        }
    } else {
        if state.pinching {
            state.pinching = false;
            // Trigger one crisp re-raster pass now that fingers lifted.
            ctx.request_repaint();
        }
        if (wheel_zoom - 1.0).abs() > 0.001 {
            let next = (state.zoom.target * wheel_zoom).clamp(0.5, 3.5);
            state.zoom.set_target(next);
        }
    }

    let dt = ctx.input(|i| i.unstable_dt).max(1.0 / 120.0);
    if state.zoom.step(dt, reduced_motion) {
        ctx.request_repaint();
    }

    egui::TopBottomPanel::bottom("pdf_nav_bar")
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
                            if widgets::pill_action(ui, "<", palette).clicked() && state.page > 0 {
                                state.page -= 1;
                            }
                            ui.label(
                                RichText::new(format!("{} / {}", state.page + 1, page_count))
                                    .font(FontId::monospace(TypeScale::META))
                                    .color(palette.text_primary),
                            );
                            if widgets::pill_action(ui, ">", palette).clicked()
                                && state.page + 1 < page_count
                            {
                                state.page += 1;
                            }

                            ui.add_space(Spacing::SM);
                            if widgets::pill_action(ui, "-", palette).clicked() {
                                state
                                    .zoom
                                    .set_target((state.zoom.target - 0.25).clamp(0.5, 3.5));
                            }
                            ui.label(
                                RichText::new(format!(
                                    "{}%",
                                    (state.zoom.value * 100.0).round() as i32
                                ))
                                .font(FontId::monospace(TypeScale::CAPTION))
                                .color(palette.text_secondary),
                            );
                            if widgets::pill_action(ui, "+", palette).clicked() {
                                state
                                    .zoom
                                    .set_target((state.zoom.target + 0.25).clamp(0.5, 3.5));
                            }
                        });
                    });
            });
        });
}

pub fn show_page(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    doc: &PdfDoc,
    state: &mut PdfViewState,
    palette: Palette,
) {
    if doc.page_count() == 0 {
        return;
    }

    let avail_w = (ui.available_width() - Spacing::LG * 2.0).max(160.0);
    let [pt_w, pt_h] = doc.page_size(state.page).unwrap_or([595.0, 842.0]);
    let fit_scale = (avail_w / pt_w).clamp(0.25, 2.5);
    let display_scale = fit_scale * state.zoom.value;
    let display_size = vec2(pt_w * display_scale, pt_h * display_scale);

    let ppp = ctx.pixels_per_point().clamp(1.0, 3.0);
    let raster_scale = (display_scale * ppp).clamp(0.5, 3.5);
    let defer_reraster = state.pinching || !state.zoom.is_settled();
    let texture = state.get_or_render(ctx, doc, state.page, raster_scale, defer_reraster);

    egui::ScrollArea::both()
        .id_salt(("pdf_page_scroll", state.page))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let side = ((ui.available_width() - display_size.x) * 0.5).max(Spacing::MD);
            egui::Frame::NONE
                .inner_margin(Margin {
                    left: side as i8,
                    right: side as i8,
                    top: Spacing::LG as i8,
                    bottom: Spacing::XXL as i8,
                })
                .show(ui, |ui| {
                    egui::Frame::NONE
                        .fill(palette.page_paper)
                        .stroke(Stroke::new(1.0_f32, palette.hairline))
                        .corner_radius(CornerRadius::same(Radius::TAG as u8))
                        .shadow(palette.paper_shadow())
                        .show(ui, |ui| {
                            if let Some(tex) = texture {
                                ui.image((tex.id(), display_size));
                            } else {
                                ui.allocate_ui(vec2(avail_w.min(360.0), 140.0), |ui| {
                                    ui.centered_and_justified(|ui| {
                                        ui.label(
                                            RichText::new(strings::PDF_PAGE_ERROR)
                                                .size(TypeScale::SECONDARY)
                                                .color(palette.text_secondary),
                                        );
                                    });
                                });
                            }
                        });
                });
        });
}
