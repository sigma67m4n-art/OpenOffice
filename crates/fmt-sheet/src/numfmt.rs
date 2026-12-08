//! ECMA-376 §18.8.30 Excel number, currency, percentage, and date/time formatter.

/// Returns `true` when the Excel number format ID or custom code represents a date/time.
pub(crate) fn is_date_format(fmt_id: Option<u32>, fmt_code: Option<&str>) -> bool {
    if let Some(id) = fmt_id {
        if matches!(id, 14..=22 | 45..=47) {
            return true;
        }
    }
    let Some(raw) = fmt_code else {
        return false;
    };
    let lower = strip_quoted_and_brackets(raw).to_ascii_lowercase();
    if lower.is_empty() || lower == "general" {
        return false;
    }
    // Check for date/time tokens outside currency/color brackets and quotes.
    let mut prev_alpha = false;
    for b in lower.bytes() {
        if b.is_ascii_alphabetic() {
            if !prev_alpha && matches!(b, b'y' | b'd' | b'h' | b's') {
                return true;
            }
            if b == b'm' && !lower.contains('#') && !lower.contains('0') {
                return true;
            }
            prev_alpha = true;
        } else {
            prev_alpha = false;
        }
    }
    lower.contains("yy") || lower.contains("dd") || lower.contains("hh")
}

/// Formats a numeric value using either an Excel built-in `numFmtId` or custom `numFmt` code.
/// Returns `None` for `General` (ID 0) so the caller falls back to default precision rules.
pub(crate) fn format_number(
    val: f64,
    fmt_id: Option<u32>,
    fmt_code: Option<&str>,
) -> Option<String> {
    if !val.is_finite() {
        return None;
    }
    if is_date_format(fmt_id, fmt_code) {
        let pat = fmt_code.unwrap_or_else(|| builtin_pattern(fmt_id.unwrap_or(14)));
        return Some(format_excel_serial_with_pattern(val, pat));
    }

    if let Some(code) = fmt_code {
        let trimmed = code.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("general") || trimmed == "@" {
            return None;
        }
        return Some(apply_custom_number_format(val, trimmed));
    }

    let id = fmt_id?;
    match id {
        0 => None,
        1 => Some(format_digits(val, 0, false)),
        2 => Some(format_digits(val, 2, false)),
        3 => Some(format_digits(val, 0, true)),
        4 => Some(format_digits(val, 2, true)),
        9 => Some(format!("{}%", (val * 100.0).round() as i64)),
        10 => Some(format!("{:.2}%", val * 100.0)),
        11 => Some(format!("{val:.2E}")),
        37 => Some(format_accounting(val, 0, "")),
        38 => Some(format_accounting(val, 0, "")),
        39 => Some(format_accounting(val, 2, "")),
        40 => Some(format_accounting(val, 2, "")),
        41 | 43 => Some(format_accounting(val, 0, "")),
        42 | 44 => Some(format_accounting(val, 2, "$")),
        _ => None,
    }
}

fn builtin_pattern(id: u32) -> &'static str {
    match id {
        14 => "yyyy-mm-dd",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "yyyy-mm-dd hh:mm",
        45 => "mm:ss",
        46 => "hh:mm:ss",
        47 => "mm:ss",
        _ => "yyyy-mm-dd",
    }
}

/// Formats an Excel serial date/time (days since 1899-12-30) cleanly according to `pattern`.
pub(crate) fn format_excel_serial_with_pattern(serial: f64, pattern: &str) -> String {
    if !serial.is_finite() || serial < 0.0 {
        return format!("{serial:.2}");
    }

    let days = serial.floor() as i64;
    let frac = serial.fract();
    let lower = strip_quoted_and_brackets(pattern).to_ascii_lowercase();

    let total_secs = (frac * 86_400.0).round() as u32;
    let hour24 = (total_secs / 3600) % 24;
    let minute = (total_secs / 60) % 60;
    let second = total_secs % 60;
    let has_ampm = lower.contains("am/pm") || lower.contains("a/p");
    let has_time = lower.contains('h')
        || lower.contains(':')
        || lower.contains("ss")
        || lower.contains("am/pm");
    let has_date = lower.contains('y') || lower.contains('d') || (lower.contains('m') && !has_time);

    if days == 0 && !has_date {
        if has_ampm {
            let (h12, suffix) = to_12h(hour24);
            return if lower.contains("ss") {
                format!("{h12}:{minute:02}:{second:02} {suffix}")
            } else {
                format!("{h12}:{minute:02} {suffix}")
            };
        }
        return if lower.contains("ss") {
            format!("{hour24:02}:{minute:02}:{second:02}")
        } else {
            format!("{hour24:02}:{minute:02}")
        };
    }

    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    // Excel epoch 1899-12-30 is -25569 days from 1970-01-01.
    let z = days - 25569 + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let y = if m <= 2 { y + 1 } else { y };

    const MONTHS_SHORT: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mon_name = MONTHS_SHORT
        .get(m.saturating_sub(1) as usize)
        .copied()
        .unwrap_or("Jan");

    let date_str = if lower.contains("dd/mm") || lower.contains("d/m") {
        format!("{d:02}/{m:02}/{y:04}")
    } else if lower.contains("mm/dd") || lower.contains("m/d") {
        format!("{m:02}/{d:02}/{y:04}")
    } else if lower.contains("mmm") && lower.contains('d') {
        format!("{d:02} {mon_name} {y:04}")
    } else if lower.contains("mmm") && !lower.contains('d') {
        format!("{mon_name}-{:02}", y.rem_euclid(100))
    } else {
        format!("{y:04}-{m:02}-{d:02}")
    };

    if has_time && frac > 1e-5 {
        if has_ampm {
            let (h12, suffix) = to_12h(hour24);
            format!("{date_str} {h12}:{minute:02} {suffix}")
        } else if lower.contains("ss") {
            format!("{date_str} {hour24:02}:{minute:02}:{second:02}")
        } else {
            format!("{date_str} {hour24:02}:{minute:02}")
        }
    } else if frac > 1e-4 && !lower.contains("dd") && !lower.contains("yy") {
        format!("{date_str} {hour24:02}:{minute:02}")
    } else {
        date_str
    }
}

fn to_12h(hour24: u32) -> (u32, &'static str) {
    match hour24 {
        0 => (12, "AM"),
        1..=11 => (hour24, "AM"),
        12 => (12, "PM"),
        _ => (hour24 - 12, "PM"),
    }
}

fn apply_custom_number_format(val: f64, raw: &str) -> String {
    let sections = split_unquoted_sections(raw);
    let sec = if val < 0.0 && sections.len() >= 2 {
        sections.get(1).copied().unwrap_or(raw)
    } else if val == 0.0 && sections.len() >= 3 {
        sections.get(2).copied().unwrap_or(raw)
    } else {
        sections.first().copied().unwrap_or(raw)
    };

    // Accounting dash zero format like `_("-"* "-"` or `"-"`.
    if val == 0.0
        && sec.contains('"')
        && sec.contains('-')
        && !sec.contains('0')
        && !sec.contains('#')
    {
        return "-".into();
    }

    let parens = sec.contains('(') && sec.contains(')');
    let is_pct = contains_unquoted(sec, '%');
    let explicit_sec = sections.len() >= 2 && val < 0.0;

    let currency = extract_currency(sec);
    let num_part = strip_quoted_and_brackets(sec);
    let has_comma = num_part.contains(',');
    let decimals = count_decimals(&num_part);

    let scaled = if is_pct { val * 100.0 } else { val };
    let abs_scaled = scaled.abs();
    let formatted_core = format_digits(abs_scaled, decimals, has_comma);

    let mut out = String::new();
    if val < 0.0 && parens {
        out.push('(');
    } else if val < 0.0 && (!explicit_sec || contains_unquoted(&num_part, '-')) {
        out.push('-');
    }
    if let Some(cur) = currency {
        out.push_str(&cur);
    }
    out.push_str(&formatted_core);
    if is_pct {
        out.push('%');
    }
    if val < 0.0 && parens {
        out.push(')');
    }
    out
}

fn format_accounting(val: f64, decimals: usize, prefix: &str) -> String {
    if val == 0.0 {
        return "-".into();
    }
    let abs_s = format_digits(val.abs(), decimals, true);
    if val < 0.0 {
        if prefix.is_empty() {
            format!("({abs_s})")
        } else {
            format!("{prefix}({abs_s})")
        }
    } else if prefix.is_empty() {
        abs_s
    } else {
        format!("{prefix}{abs_s}")
    }
}

fn format_digits(val: f64, decimals: usize, thousands: bool) -> String {
    let neg = val < 0.0;
    let abs = val.abs();
    let raw = format!("{abs:.prec$}", prec = decimals.min(6));
    let (int_part, frac_part) = raw.split_once('.').unwrap_or((raw.as_str(), ""));

    let mut grouped = String::with_capacity(int_part.len() + 6);
    if thousands {
        for (i, ch) in int_part.chars().enumerate() {
            if i > 0 && (int_part.len() - i).is_multiple_of(3) {
                grouped.push(',');
            }
            grouped.push(ch);
        }
    } else {
        grouped.push_str(int_part);
    }

    let mut out = String::with_capacity(grouped.len() + frac_part.len() + 2);
    if neg && abs >= 0.5_f64.powi(decimals as i32 + 4) {
        out.push('-');
    }
    out.push_str(&grouped);
    if !frac_part.is_empty() {
        out.push('.');
        out.push_str(frac_part);
    }
    out
}

fn split_unquoted_sections(raw: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut in_quotes = false;
    let mut escaped = false;
    let mut start = 0usize;
    for (idx, b) in raw.bytes().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if b == b'\\' {
            escaped = true;
        } else if b == b'"' {
            in_quotes = !in_quotes;
        } else if b == b';' && !in_quotes {
            if let Some(s) = raw.get(start..idx) {
                parts.push(s);
            }
            start = idx + 1;
        }
    }
    if let Some(s) = raw.get(start..) {
        parts.push(s);
    }
    parts
}

fn contains_unquoted(raw: &str, wanted: char) -> bool {
    let mut in_quotes = false;
    let mut in_brackets = false;
    let mut escaped = false;
    for c in raw.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '"' => in_quotes = !in_quotes,
            '[' if !in_quotes => in_brackets = true,
            ']' if !in_quotes => in_brackets = false,
            _ if !in_quotes && !in_brackets && c == wanted => return true,
            _ => {}
        }
    }
    false
}

fn extract_currency(sec: &str) -> Option<String> {
    // Look for ECMA-376 `[$Rp-421]` or `[$€-2]`.
    let mut rest = sec;
    while let Some(pos) = rest.find("[$") {
        let after = rest.get(pos + 2..)?;
        if let Some(end) = after.find(']') {
            let body = after.get(..end)?;
            let sym = body.split('-').next().unwrap_or(body).trim();
            if !sym.is_empty() {
                if sym.len() <= 4 && !sym.ends_with(' ') {
                    return Some(if sym.len() > 1 {
                        format!("{sym} ")
                    } else {
                        sym.to_owned()
                    });
                }
                return Some(sym.to_owned());
            }
        }
        rest = after;
    }

    // Look for quoted currency literal like `"Rp "` or `"IDR "`.
    let mut chars = sec.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            let mut lit = String::new();
            for q in chars.by_ref() {
                if q == '"' {
                    break;
                }
                lit.push(q);
            }
            let trim = lit.trim();
            if matches!(
                trim,
                "$" | "Rp" | "IDR" | "USD" | "EUR" | "€" | "£" | "¥" | "RM" | "S$"
            ) {
                return Some(lit);
            }
        }
    }

    for sym in ['$', '€', '£', '¥'] {
        if contains_unquoted(sec, sym) {
            return Some(sym.to_string());
        }
    }
    None
}

fn strip_quoted_and_brackets(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_quotes = false;
    let mut in_brackets = false;
    let mut escaped = false;
    let mut skip_next = false;

    for c in raw.chars() {
        if skip_next {
            skip_next = false;
            continue;
        }
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '"' => in_quotes = !in_quotes,
            '[' if !in_quotes => in_brackets = true,
            ']' if !in_quotes => in_brackets = false,
            '_' | '*' if !in_quotes && !in_brackets => skip_next = true,
            _ if !in_quotes && !in_brackets => out.push(c),
            _ => {}
        }
    }
    out
}

fn count_decimals(num_part: &str) -> usize {
    let Some((_, after)) = num_part.split_once('.') else {
        return 0;
    };
    after
        .chars()
        .take_while(|c| matches!(c, '0' | '#' | '?'))
        .count()
        .min(6)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn formats_currency_percent_and_dates() {
        assert_eq!(
            format_number(1234567.89, Some(164), Some("[$Rp-421]#,##0")).as_deref(),
            Some("Rp 1,234,568")
        );
        assert_eq!(
            format_number(0.256, Some(10), None).as_deref(),
            Some("25.60%")
        );
        assert_eq!(
            format_number(-4200.5, None, Some("#,##0.00;(#,##0.00);\"-\"")).as_deref(),
            Some("(4,200.50)")
        );
        assert_eq!(
            format_number(0.0, None, Some("#,##0.00;(#,##0.00);\"-\"")).as_deref(),
            Some("-")
        );
        assert_eq!(
            format_number(45321.0, Some(14), Some("dd/mm/yyyy")).as_deref(),
            Some("30/01/2024")
        );
    }
}
