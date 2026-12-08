//! Runs every file in a directory through `engine::open` and prints a Markdown
//! summary table. Exits non-zero if any file times out or fails to read.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use engine::{DocumentView, InfoReason};
use guard::Limits;

#[derive(Default)]
struct Counts {
    full: usize,
    fallback_text: usize,
    encrypted: usize,
    info: usize,
    timeouts: usize,
}

fn main() -> ExitCode {
    let dir = env::args()
        .nth(1)
        .unwrap_or_else(|| "corpus/samples".to_owned());
    let mut files = Vec::new();
    collect_files(Path::new(&dir), &mut files);
    files.sort();

    if files.is_empty() {
        eprintln!("No files found under {dir}");
        return ExitCode::FAILURE;
    }

    let limits = Limits::default();
    let mut by_format: BTreeMap<&'static str, Counts> = BTreeMap::new();
    let mut total_timeouts = 0usize;

    for path in &files {
        let Ok(bytes) = fs::read(path) else {
            eprintln!("Failed to read {}", path.display());
            return ExitCode::FAILURE;
        };
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown")
            .to_owned();

        let doc = engine::open(name, bytes, limits);
        let entry = by_format.entry(doc.kind.label()).or_default();
        match &doc.view {
            DocumentView::RichDoc { banner: None, .. }
            | DocumentView::Spreadsheet { banner: None, .. }
            | DocumentView::Pdf { .. }
            | DocumentView::Text { banner: None, .. } => entry.full += 1,
            DocumentView::RichDoc {
                banner: Some(_), ..
            }
            | DocumentView::Spreadsheet {
                banner: Some(_), ..
            }
            | DocumentView::Text {
                banner: Some(_), ..
            } => entry.fallback_text += 1,
            DocumentView::Encrypted => entry.encrypted += 1,
            DocumentView::Info {
                reason: InfoReason::TimedOut,
                ..
            } => {
                entry.timeouts += 1;
                total_timeouts += 1;
            }
            DocumentView::Info { .. } => entry.info += 1,
        }
    }

    println!("### Corpus runner ({} files)", files.len());
    println!();
    println!("| Format | Full | Fallback text | Encrypted | Info | Timeouts |");
    println!("| --- | ---: | ---: | ---: | ---: | ---: |");
    for (fmt, c) in &by_format {
        println!(
            "| {fmt} | {} | {} | {} | {} | {} |",
            c.full, c.fallback_text, c.encrypted, c.info, c.timeouts
        );
    }

    if total_timeouts > 0 {
        eprintln!("{total_timeouts} file(s) timed out");
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn collect_files(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}
