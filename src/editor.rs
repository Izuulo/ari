//! A one-line text editor for the settings screen's text rows.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use unicode_width::UnicodeWidthChar;

#[derive(Clone, Debug, PartialEq)]
pub struct Editor {
    /// The settings row it edits.
    pub key: String,
    pub label: String,
    /// The value it opened on, to notice the file changing underneath.
    pub was: String,
    text: Vec<char>,
    at: usize,
}

/// What a key press means for the edit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    More,
    Save,
    Cancel,
}

impl Editor {
    /// Opens on `text`, cursor at the end.
    pub fn new(key: &str, label: &str, was: &str) -> Editor {
        let text: Vec<char> = was.chars().collect();
        Editor {
            key: key.into(),
            label: label.into(),
            was: was.into(),
            at: text.len(),
            text,
        }
    }

    pub fn text(&self) -> String {
        self.text.iter().collect()
    }

    pub fn press(&mut self, k: KeyEvent) -> Press {
        match k.code {
            KeyCode::Enter => return Press::Save,
            KeyCode::Esc => return Press::Cancel,
            KeyCode::Char('u') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                self.text.clear();
                self.at = 0;
            }
            KeyCode::Char(c)
                if !k
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.insert(c);
            }
            KeyCode::Backspace if self.at > 0 => {
                self.at -= 1;
                self.text.remove(self.at);
            }
            KeyCode::Delete if self.at < self.text.len() => {
                self.text.remove(self.at);
            }
            KeyCode::Left => self.at = self.at.saturating_sub(1),
            KeyCode::Right => self.at = (self.at + 1).min(self.text.len()),
            KeyCode::Home => self.at = 0,
            KeyCode::End => self.at = self.text.len(),
            _ => {}
        }
        Press::More
    }

    /// Pasted text; it stays one line.
    pub fn paste(&mut self, s: &str) {
        for c in s
            .trim_end_matches(['\r', '\n'])
            .replace("\r\n", "\n")
            .chars()
        {
            self.insert(if c.is_control() { ' ' } else { c });
        }
    }

    fn insert(&mut self, c: char) {
        self.text.insert(self.at, c);
        self.at += 1;
    }

    /// The part around the cursor that fits `w` columns: before it, under it, after it.
    pub fn line(&self, w: usize) -> [String; 3] {
        // A saved value can hold a newline or tab; it shows as a space and stays as it is.
        let show = |c: char| if c.is_control() { ' ' } else { c };
        let width = |c: char| show(c).width().unwrap_or(0);
        let under = self.text.get(self.at).map_or(' ', |c| show(*c));
        let mut left = w.saturating_sub(width(under));
        let mut from = self.at;
        while from > 0 && width(self.text[from - 1]) <= left {
            from -= 1;
            left -= width(self.text[from]);
        }
        let mut to = (self.at + 1).min(self.text.len());
        while to < self.text.len() && width(self.text[to]) <= left {
            left -= width(self.text[to]);
            to += 1;
        }
        let part = |a: usize, b: usize| self.text[a..b.max(a)].iter().map(|c| show(*c)).collect();
        [
            part(from, self.at),
            under.into(),
            part((self.at + 1).min(to), to),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_width::UnicodeWidthStr;

    fn press(e: &mut Editor, codes: &[KeyCode]) {
        for c in codes {
            assert_eq!(e.press(KeyEvent::from(*c)), Press::More, "{c:?}");
        }
    }

    #[test]
    fn types_moves_and_deletes() {
        let mut e = Editor::new("k", "l", "ab");
        press(&mut e, &[KeyCode::Char('q'), KeyCode::Left, KeyCode::Left]);
        press(&mut e, &[KeyCode::Char('X'), KeyCode::Delete]);
        assert_eq!(e.text(), "aXq");
        press(&mut e, &[KeyCode::Home, KeyCode::Backspace, KeyCode::Left]);
        press(&mut e, &[KeyCode::End, KeyCode::Right, KeyCode::Delete]);
        press(&mut e, &[KeyCode::Backspace]);
        assert_eq!(e.text(), "aX");
        assert_eq!(e.press(KeyEvent::from(KeyCode::Enter)), Press::Save);
        assert_eq!(e.press(KeyEvent::from(KeyCode::Esc)), Press::Cancel);
    }

    #[test]
    fn control_keys_are_not_text() {
        let mut e = Editor::new("k", "l", "ab");
        let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
        e.press(ctrl('w'));
        assert_eq!(e.text(), "ab");
        e.press(ctrl('u'));
        assert_eq!(e.text(), "");
        press(&mut e, &[KeyCode::Backspace, KeyCode::Delete]);
    }

    #[test]
    fn a_paste_stays_one_line() {
        let mut e = Editor::new("k", "l", "<>");
        press(&mut e, &[KeyCode::Left]);
        e.paste("bash a.sh\r\necho b\tc\n");
        assert_eq!(e.text(), "<bash a.sh echo b c>");
    }

    #[test]
    fn a_long_value_scrolls_with_the_cursor() {
        let long: String = ('a'..='z').cycle().take(4_000).collect();
        let mut e = Editor::new("k", "l", &long);
        let [before, under, after] = e.line(20);
        assert_eq!(
            (before.width(), under.as_str(), after.as_str()),
            (19, " ", "")
        );
        assert!(long.ends_with(&before));
        press(&mut e, &[KeyCode::Home]);
        let [before, under, after] = e.line(20);
        assert_eq!(
            (before.as_str(), under.as_str(), after.width()),
            ("", "a", 19)
        );
        assert_eq!(e.text(), long, "nothing is cut");
    }

    #[test]
    fn wide_characters_and_control_characters_fit() {
        let mut e = Editor::new("k", "l", "日本語\nテスト");
        for _ in 0..9 {
            for w in 2..12 {
                let width: usize = e.line(w).iter().map(|s| s.width()).sum();
                assert!(width <= w, "{width} in {w}");
            }
            press(&mut e, &[KeyCode::Left]);
        }
        assert!(e.text().contains('\n'), "kept as it was");
    }
}
