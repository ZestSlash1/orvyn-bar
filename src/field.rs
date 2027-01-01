//! A line of text a person is writing: the letters, the caret, the selection and what undo goes back to.
//! It knows nothing of windows or fonts, so all of it can be tested.
use std::ops::Range;

/// As many letters as one line is laid out with.
const LONGEST: usize = 400;
const STEPS: usize = 60;

#[derive(Default)]
pub struct Field {
    text: String,
    /// Byte positions, always between two characters.
    caret: usize,
    anchor: usize,
    past: Vec<(String, usize)>,
    future: Vec<(String, usize)>,
    /// The last change was one more letter of the same word, so undo takes the word back at once.
    typing: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Left,
    Right,
    WordLeft,
    WordRight,
    Start,
    End,
    To(usize),
}

/// Marks that belong to the letter before them, so the caret never lands inside an accent or an emoji.
fn clings(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36F | 0x200D | 0xFE00..=0xFE0F | 0x1F3FB..=0x1F3FF | 0x20D0..=0x20FF)
}

impl Field {
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    pub fn caret(&self) -> usize {
        self.caret
    }
    pub fn selection(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }
    pub fn selected(&self) -> &str {
        &self.text[self.selection()]
    }

    fn before(&self, at: usize) -> usize {
        let mut i = at;
        while let Some(c) = self.text[..i].chars().next_back() {
            i -= c.len_utf8();
            let joined = self.text[..i].ends_with('\u{200D}');
            if !clings(c) && !joined {
                break;
            }
        }
        i
    }

    fn after(&self, at: usize) -> usize {
        let mut i = at;
        let mut join = true;
        for c in self.text[at..].chars() {
            if !join && !clings(c) {
                break;
            }
            join = c == '\u{200D}';
            i += c.len_utf8();
        }
        i
    }

    fn word_before(&self, at: usize) -> usize {
        let head = self.text[..at].trim_end();
        head.char_indices().rev().take_while(|(_, c)| !c.is_whitespace()).last().map_or(0, |(i, _)| i)
    }

    fn word_after(&self, at: usize) -> usize {
        let rest = &self.text[at..];
        let word = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let space = rest[word..].find(|c: char| !c.is_whitespace()).unwrap_or(rest.len() - word);
        at + word + space
    }

    fn target(&self, step: Step) -> usize {
        match step {
            Step::Left => self.before(self.caret),
            Step::Right => self.after(self.caret),
            Step::WordLeft => self.word_before(self.caret),
            Step::WordRight => self.word_after(self.caret),
            Step::Start => 0,
            Step::End => self.text.len(),
            Step::To(i) => {
                let mut i = i.min(self.text.len());
                while !self.text.is_char_boundary(i) {
                    i -= 1;
                }
                i
            }
        }
    }

    pub fn go(&mut self, step: Step, select: bool) {
        self.typing = false;
        let range = self.selection();
        self.caret = match step {
            // An arrow puts a selection down at the side it points to.
            Step::Left if !select && !range.is_empty() => range.start,
            Step::Right if !select && !range.is_empty() => range.end,
            _ => self.target(step),
        };
        if !select {
            self.anchor = self.caret;
        }
    }

    pub fn select_all(&mut self) {
        (self.anchor, self.caret, self.typing) = (0, self.text.len(), false);
    }

    pub fn select_word(&mut self, at: usize) {
        self.go(Step::To(at), false);
        let at = self.caret;
        self.anchor = self.text[..at].char_indices().rev().take_while(|(_, c)| c.is_alphanumeric()).last().map_or(at, |(i, _)| i);
        self.caret = at + self.text[at..].find(|c: char| !c.is_alphanumeric()).unwrap_or(self.text.len() - at);
    }

    fn remember(&mut self) {
        self.past.push((self.text.clone(), self.caret));
        if self.past.len() > STEPS {
            self.past.remove(0);
        }
        self.future.clear();
    }

    fn replace(&mut self, range: Range<usize>, with: &str) {
        self.text.replace_range(range.clone(), with);
        self.caret = range.start + with.len();
        self.anchor = self.caret;
    }

    /// Puts text in place of the selection. Returns whether anything changed.
    pub fn insert(&mut self, text: &str) -> bool {
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
        let range = self.selection();
        let mut room = LONGEST.saturating_sub(self.text.len() - range.len()).min(clean.len());
        while !clean.is_char_boundary(room) {
            room -= 1;
        }
        let clean = &clean[..room];
        if clean.is_empty() {
            return false;
        }
        let letter = clean.chars().count() == 1 && range.is_empty() && !clean.starts_with(char::is_whitespace);
        if !(letter && self.typing) {
            self.remember();
        }
        self.replace(range, clean);
        self.typing = letter;
        true
    }

    /// Takes away the selection, or else what lies between the caret and `step`.
    pub fn remove(&mut self, step: Step) -> bool {
        let mut range = self.selection();
        if range.is_empty() {
            let to = self.target(step);
            range = self.caret.min(to)..self.caret.max(to);
        }
        if range.is_empty() {
            return false;
        }
        self.remember();
        self.typing = false;
        self.replace(range, "");
        true
    }

    pub fn undo(&mut self, forward: bool) -> bool {
        self.typing = false;
        let (from, to) = if forward { (&mut self.future, &mut self.past) } else { (&mut self.past, &mut self.future) };
        let Some((text, caret)) = from.pop() else { return false };
        to.push((std::mem::replace(&mut self.text, text), self.caret));
        (self.caret, self.anchor) = (caret, caret);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(text: &str) -> Field {
        let mut f = Field::default();
        f.insert(text);
        f
    }

    #[test]
    fn moves_by_letters_and_words() {
        let mut f = with("open the  door");
        f.go(Step::WordLeft, false);
        assert_eq!(f.caret(), 10);
        f.go(Step::WordLeft, true);
        assert_eq!(f.selected(), "the  ");
        f.go(Step::Right, false);
        assert_eq!((f.caret(), f.selected()), (10, ""));
        f.go(Step::Start, false);
        f.go(Step::WordRight, false);
        assert_eq!(f.caret(), 5);
        f.select_word(7);
        assert_eq!(f.selected(), "the");
    }

    #[test]
    fn an_emoji_is_one_letter() {
        let family = "👩‍👩‍👧";
        let mut f = with(&format!("a{family}e\u{301}"));
        f.remove(Step::Left);
        assert_eq!(f.text(), format!("a{family}"));
        f.remove(Step::Left);
        assert_eq!(f.text(), "a");
        let mut f = with(&format!("{family}b"));
        f.go(Step::Start, false);
        f.go(Step::Right, false);
        assert_eq!(f.caret(), family.len());
    }

    #[test]
    fn undo_takes_back_a_word() {
        let mut f = Field::default();
        for c in "hi you".chars() {
            f.insert(&c.to_string());
        }
        f.undo(false);
        assert_eq!(f.text(), "hi ");
        f.undo(true);
        assert_eq!(f.text(), "hi you");
        f.select_all();
        f.insert("x");
        assert_eq!(f.text(), "x");
        f.undo(false);
        assert_eq!(f.text(), "hi you");
    }

    #[test]
    fn pasting_is_cleaned_and_bounded() {
        assert_eq!(with(" a\r\nb\u{7}\tc").text(), " abc");
        assert_eq!(with(&"é".repeat(LONGEST)).text().len(), LONGEST);
    }
}
