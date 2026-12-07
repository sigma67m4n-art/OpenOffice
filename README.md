# OpenOffice

A lightweight, read-only Office viewer for Android written in Rust. It uses `NativeActivity` and `egui`, with no Kotlin, Java, or Gradle, and builds its APK in GitHub Actions under a 10 MB size budget.

## Supported formats

- Phases 0-2 (current):
  - Format detection by file signature, crash and timeout isolation, and fallback ladder.
  - Spreadsheets (`XLSX`, `XLS`, `ODS`, `CSV`): virtualized grid with column headers, right-aligned numbers, sheet tabs, and cell detail bar (`calamine` + CSV parser).
  - PDF (`PDF`): pure-Rust CPU page rendering (`hayro`), zoom controls + pinch-to-zoom with spring smoothing, and page navigation.
  - Plain-text viewing (`TXT`) and tolerant text extraction for `DOCX`, `PPTX`, `ODT`, `ODP`, `RTF`, `DOC`, and `PPT`. Encrypted files show a clear lock screen.
- Planned phases: Word/ODT pagination (Phase 3), slides (Phase 4), legacy binary records and EMF/WMF (Phase 5), password-protected files (Phase 6).

## Building via GitHub Actions

Push this repository to GitHub. The workflows under `.github/workflows/` run automatically:

- `ci.yml`: checks formatting (`rustfmt`), lints (`clippy` with `unwrap_used` and `indexing_slicing` denied), runs unit tests, and runs `corpus-runner` across `corpus/samples/`.
- `android.yml`: compiles `libopenoffice_app.so` for `arm64-v8a` with `cargo-ndk`, packages and aligns the APK with `aapt2` and `zipalign -P 16`, verifies it stays under 10 MB, and uploads `openoffice-apk` as a workflow artifact.
- `ui-snapshots.yml`: runs headless `egui_kittest` tests across light and dark phone viewports.
- `emulator.yml`: installs an `x86_64` APK on an Android API 34 emulator, launches the app, checks `logcat` for crashes, and uploads a screenshot.
- `fuzz.yml`: runs nightly `cargo-fuzz` targets on `sniff` and `extract`.
- `release.yml`: publishes a signed APK on `v*` tags.

The Android package ID is derived automatically from the GitHub repository owner as `io.github.<owner>.openoffice`.

### Optional signing secrets

Without signing secrets, `android.yml` signs with an ephemeral debug key so you can sideload test builds right away. For release builds, add these repository secrets:

- `KEYSTORE_B64`: base64-encoded `.jks` or `.p12` keystore
- `KEYSTORE_PASS`: keystore password
- `KEY_ALIAS`: key alias
- `KEY_PASS`: key password (optional if identical to `KEYSTORE_PASS`)
