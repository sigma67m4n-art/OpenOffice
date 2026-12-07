/// Accumulates text up to a character budget and tidies whitespace on finish.
pub struct Sink {
    buf: String,
    chars: usize,
    max: usize,
    truncated: bool,
}

impl Sink {
    pub fn new(max_chars: usize) -> Self {
        Sink {
            buf: String::new(),
            chars: 0,
            max: max_chars,
            truncated: false,
        }
    }

    pub fn push(&mut self, s: &str) {
        if self.truncated {
            return;
        }
        for c in s.chars() {
            if self.chars >= self.max {
                self.truncated = true;
                return;
            }
            self.buf.push(c);
            self.chars += 1;
        }
    }

    pub fn push_char(&mut self, c: char) {
        if self.chars >= self.max {
            self.truncated = true;
            return;
        }
        self.buf.push(c);
        self.chars += 1;
    }

    pub fn truncated(&self) -> bool {
        self.truncated
    }

    pub fn is_full(&self) -> bool {
        self.truncated
    }

    /// Normalizes line endings, drops control characters, strips trailing
    /// spaces and tabs on each line, and collapses runs of blank lines.
    pub fn finish(self) -> String {
        tidy(&self.buf)
    }
}

pub fn tidy(s: &str) -> String {
    let s = s.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(s.len());
    let mut blank_run = 0usize;
    for line in s.split('\n') {
        let clean: String = line
            .chars()
            .filter(|&c| c == '\t' || !c.is_control())
            .collect();
        let clean = clean.trim_end();
        if clean.is_empty() {
            blank_run += 1;
            if blank_run > 1 {
                continue;
            }
        } else {
            blank_run = 0;
        }
        out.push_str(clean);
        out.push('\n');
    }
    out.trim_matches('\n').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_characters() {
        let mut s = Sink::new(3);
        s.push("héllo");
        assert!(s.truncated());
        assert_eq!(s.finish(), "hél");
    }

    #[test]
    fn tidies_whitespace() {
        assert_eq!(tidy("a \t\r\n\r\n\r\n\nb\u{7}\n"), "a\n\nb");
    }
}
