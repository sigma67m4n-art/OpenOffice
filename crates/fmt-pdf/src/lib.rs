//! Pure-Rust PDF loader and on-demand page rasterizer backed by `hayro`.
//!
//! Renders one page at a time at the requested zoom scale (clamped to a safe
//! pixel ceiling) so multi-hundred-page PDFs stay light on RAM.

use std::sync::Arc;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};

const MAX_RENDER_DIMENSION: f32 = 4096.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfError {
    Encrypted,
    Invalid,
    Empty,
}

impl std::fmt::Display for PdfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PdfError::Encrypted => write!(f, "PDF is encrypted"),
            PdfError::Invalid => write!(f, "PDF could not be parsed"),
            PdfError::Empty => write!(f, "PDF has no pages"),
        }
    }
}

impl std::error::Error for PdfError {}

#[derive(Debug, Clone)]
pub struct RenderedPage {
    pub width: usize,
    pub height: usize,
    /// Premultiplied RGBA8 pixels ready for `egui::ColorImage::from_rgba_premultiplied`.
    pub premul_rgba: Vec<u8>,
}

#[derive(Clone)]
pub struct PdfDoc {
    pdf: Arc<Pdf>,
    page_sizes: Vec<[f32; 2]>,
}

impl std::fmt::Debug for PdfDoc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PdfDoc")
            .field("pages", &self.page_sizes.len())
            .finish()
    }
}

impl PdfDoc {
    pub fn open(bytes: Arc<Vec<u8>>) -> Result<Self, PdfError> {
        let pdf = Pdf::new(bytes).map_err(|err| match err {
            LoadPdfError::Decryption(_) => PdfError::Encrypted,
            LoadPdfError::Invalid => PdfError::Invalid,
        })?;

        let page_sizes: Vec<[f32; 2]> = pdf
            .pages()
            .iter()
            .map(|p| {
                let (w, h) = p.render_dimensions();
                [w.max(1.0), h.max(1.0)]
            })
            .collect();

        if page_sizes.is_empty() {
            return Err(PdfError::Empty);
        }

        Ok(PdfDoc {
            pdf: Arc::new(pdf),
            page_sizes,
        })
    }

    pub fn page_count(&self) -> usize {
        self.page_sizes.len()
    }

    pub fn page_size(&self, index: usize) -> Option<[f32; 2]> {
        self.page_sizes.get(index).copied()
    }

    /// Rasterizes a single page at `scale` (1.0 = 72 dpi), guarded against
    /// panics and capped at `MAX_RENDER_DIMENSION` pixels per side.
    pub fn render_page(&self, index: usize, scale: f32) -> Option<RenderedPage> {
        let [w, h] = self.page_size(index)?;
        let max_side = w.max(h).max(1.0);
        let safe_scale = scale.clamp(0.25, 6.0).min(MAX_RENDER_DIMENSION / max_side);

        let pdf = Arc::clone(&self.pdf);
        guard::catch(move || {
            let page = pdf.pages().get(index)?;
            let cache = RenderCache::new();
            let interpreter_settings = InterpreterSettings::default();
            let render_settings = RenderSettings::default();
            let pixmap_settings = PixmapSettings {
                x_scale: safe_scale,
                y_scale: safe_scale,
                bg_color: WHITE,
            };
            let pixmap = hayro::render(
                page,
                &cache,
                &interpreter_settings,
                &render_settings,
                &pixmap_settings,
            );
            Some(RenderedPage {
                width: usize::from(pixmap.width()),
                height: usize::from(pixmap.height()),
                premul_rgba: pixmap.data_as_u8_slice().to_vec(),
            })
        })
        .ok()
        .flatten()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Minimal valid 1-page blank PDF 1.4 document.
    const MINIMAL_PDF: &[u8] = b"%PDF-1.4\n\
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n\
3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] >> endobj\n\
xref\n0 4\n\
0000000000 65535 f \n\
0000000009 00000 n \n\
0000000058 00000 n \n\
0000000115 00000 n \n\
trailer << /Size 4 /Root 1 0 R >>\n\
startxref\n184\n%%EOF\n";

    #[test]
    fn opens_and_renders_minimal_pdf() {
        let doc = PdfDoc::open(Arc::new(MINIMAL_PDF.to_vec())).unwrap();
        assert_eq!(doc.page_count(), 1);
        let page = doc.render_page(0, 1.0).unwrap();
        assert_eq!(page.width, 200);
        assert_eq!(page.height, 100);
        assert_eq!(page.premul_rgba.len(), 200 * 100 * 4);
    }

    #[test]
    fn invalid_bytes_return_error_never_panic() {
        assert!(matches!(
            PdfDoc::open(Arc::new(b"%PDF-broken".to_vec())),
            Err(PdfError::Invalid)
        ));
    }
}
