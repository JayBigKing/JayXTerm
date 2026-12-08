use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Prediction {
    pending: String,
    confirmed: usize,
    visible: bool,
    last_input: Option<Instant>,
}
impl Prediction {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn input(&mut self, text: &str, eligible: bool) {
        if !eligible
            || text.len() != 1
            || !matches!(text.as_bytes()[0], b' '..=b'~')
            || self.pending.len() >= 128
        {
            self.reset();
            return;
        }
        self.pending.push_str(text);
        self.visible = self.confirmed >= 2;
        self.last_input = Some(Instant::now());
    }
    pub fn output(&mut self, bytes: &[u8]) {
        let Ok(text) = std::str::from_utf8(bytes) else {
            self.reset();
            return;
        };
        if text.is_empty() || !self.pending.starts_with(text) {
            self.reset();
            return;
        }
        self.pending.drain(..text.len());
        self.confirmed += text.len();
    }
    pub fn text(&mut self) -> &str {
        if self
            .last_input
            .is_some_and(|time| time.elapsed() > Duration::from_secs(1))
        {
            self.reset();
        }
        if self.visible { &self.pending } else { "" }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_requires_exact_echo_and_never_predicts_password_or_controls() {
        let mut p = Prediction::default();
        p.input("a", true);
        assert!(p.text().is_empty());
        p.output(b"a");
        p.input("b", true);
        assert!(p.text().is_empty());
        p.output(b"b");
        p.input("c", true);
        assert_eq!(p.text(), "c");
        p.output(b"c");
        assert!(p.text().is_empty());
        p.input("d", false);
        assert!(p.text().is_empty());
        p.input("\t", true);
        assert!(p.text().is_empty());
        p.output(b"unsolicited output");
        assert_eq!(p.confirmed, 0);
    }
}
