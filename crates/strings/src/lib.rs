//! All user-facing English copy lives here.
//!
//! Written plain and direct: no exclamation marks, no trailing periods on
//! short labels or headings, no hype words.

/// Single source of truth for the app name in Rust code.
/// Also defined in `android/res/values/strings.xml`.
pub const APP_NAME: &str = "OpenOffice";

pub const HOME_TITLE: &str = "Recent";
pub const HOME_EMPTY_TITLE: &str = "No files yet";
pub const HOME_EMPTY_BODY: &str =
    "Open a document from this device, or choose Open with OpenOffice from another app.";
pub const HOME_OPEN_FILE: &str = "Open file";
pub const HOME_OPEN_SHORT: &str = "Open";
pub const HOME_OPEN_SAMPLE: &str = "Open sample";
pub const ACTION_CLEAR_HISTORY: &str = "Clear";

pub const ACTION_BACK: &str = "Back";
pub const ACTION_INFO: &str = "File info";
pub const ACTION_SHOW_TEXT: &str = "Show as text";
pub const ACTION_CLOSE: &str = "Close";
pub const ACTION_PREV: &str = "Prev";
pub const ACTION_NEXT: &str = "Next";

pub const PDF_PAGE_ERROR: &str = "This page could not be rendered";
pub const SHEET_EMPTY: &str = "This sheet is empty";

pub const BANNER_PARTIAL: &str = "Part of this file could not be read. The rest is shown below";
pub const BANNER_TRUNCATED: &str = "This file is very large. Showing the beginning";
pub const BANNER_ROUGH: &str = "Showing extracted text from a legacy binary file";
pub const BANNER_PLAIN_PREVIEW: &str = "Showing plain text. Full layout arrives in a later update";

pub const ENCRYPTED_TITLE: &str = "Password protected";
pub const ENCRYPTED_BODY: &str =
    "This file is encrypted. OpenOffice does not open password-protected files yet.";

pub const INFO_TOO_LARGE_TITLE: &str = "File is too large";
pub const INFO_TOO_LARGE_BODY: &str =
    "This file exceeds the memory safety limit and was not loaded.";

pub const INFO_TIMED_OUT_TITLE: &str = "Took too long to read";
pub const INFO_TIMED_OUT_BODY: &str =
    "Reading this file stopped after 20 seconds to keep the app responsive.";

pub const INFO_NOT_READY_TITLE: &str = "Viewer not ready for this format";
pub const INFO_NOT_READY_BODY: &str =
    "OpenOffice recognizes this file, and its renderer is scheduled for an upcoming phase.";

pub const INFO_DAMAGED_TITLE: &str = "File appears damaged";
pub const INFO_DAMAGED_BODY: &str = "The file structure could not be read normally.";

pub const INFO_UNRECOGNIZED_TITLE: &str = "Unrecognized file";
pub const INFO_UNRECOGNIZED_BODY: &str = "OpenOffice does not recognize this file format.";

pub const INFO_EMPTY_TITLE: &str = "Empty file";
pub const INFO_EMPTY_BODY: &str = "This file has no readable text.";

pub const META_FORMAT: &str = "Format";
pub const META_SIZE: &str = "Size";

pub fn sheet_label(num: usize) -> String {
    format!("Sheet {num}")
}

pub fn slide_label(num: usize) -> String {
    format!("Slide {num}")
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_byte_sizes() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2 KB");
        assert_eq!(format_bytes(3 * 1024 * 1024 + 200 * 1024), "3.2 MB");
    }
}
