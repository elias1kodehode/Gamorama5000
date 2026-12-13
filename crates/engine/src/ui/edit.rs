//! Bounded extended-grapheme editing with reversible selection replacements.
use crate::{ClipboardError, InputEvent, Key, KeyTransition, WindowControl};
use std::collections::VecDeque;
use std::ops::Range;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

#[derive(Clone, Default)]
struct State {
    text: String,
    anchor: usize,
    caret: usize,
}
pub struct TextBuffer {
    state: State,
    undo: VecDeque<State>,
    redo: Vec<State>,
    multiline: bool,
    limit: usize,
    preedit: String,
}
impl TextBuffer {
    pub fn new(multiline: bool, byte_limit: usize) -> Self {
        Self {
            state: Default::default(),
            undo: Default::default(),
            redo: vec![],
            multiline,
            limit: byte_limit.min(65536),
            preedit: String::new(),
        }
    }
    pub fn text(&self) -> &str {
        &self.state.text
    }
    pub fn caret(&self) -> usize {
        self.state.caret
    }
    pub fn selection(&self) -> Range<usize> {
        self.state.anchor.min(self.caret())..self.state.anchor.max(self.caret())
    }
    pub fn preedit(&self) -> &str {
        &self.preedit
    }
    pub fn clear_preedit(&mut self) {
        self.preedit.clear();
    }
    pub fn reset(&mut self, text: &str) -> bool {
        if text.len() > self.limit || (!self.multiline && text.contains(['\r', '\n'])) {
            return false;
        }
        self.state = State {
            text: text.into(),
            caret: text.len(),
            anchor: text.len(),
        };
        self.undo.clear();
        self.redo.clear();
        self.clear_preedit();
        true
    }
    pub fn select_to(&mut self, byte: usize, extend: bool) -> bool {
        if !self.text().is_char_boundary(byte)
            || !GraphemeCursor::new(byte, self.text().len(), true)
                .is_boundary(self.text(), 0)
                .unwrap_or(false)
        {
            return false;
        }
        self.state.caret = byte;
        if !extend {
            self.state.anchor = byte;
        }
        true
    }
    pub fn replace(&mut self, s: &str) -> bool {
        let r = self.selection();
        if self.text().len() - r.len() + s.len() > self.limit
            || (!self.multiline && s.contains(['\r', '\n']))
        {
            return false;
        }
        if self.text()[r.clone()] == *s {
            return true;
        }
        if self.undo.len() == 32 {
            self.undo.pop_front();
        }
        self.undo.push_back(self.state.clone());
        self.redo.clear();
        let end = r.start + s.len();
        self.state.text.replace_range(r, s);
        if !self.select_to(end, false) {
            let next = GraphemeCursor::new(end, self.text().len(), true)
                .next_boundary(self.text(), 0)
                .ok()
                .flatten()
                .unwrap_or(self.text().len());
            self.select_to(next, false);
        }
        self.clear_preedit();
        true
    }
    pub fn undo(&mut self) {
        if let Some(s) = self.undo.pop_back() {
            self.redo.push(std::mem::replace(&mut self.state, s));
        }
    }
    pub fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            self.undo.push_back(std::mem::replace(&mut self.state, s));
        }
    }
    fn neighbor(&self, right: bool) -> usize {
        let mut cursor = GraphemeCursor::new(self.caret(), self.text().len(), true);
        if right {
            cursor
                .next_boundary(self.text(), 0)
                .ok()
                .flatten()
                .unwrap_or(self.text().len())
        } else {
            cursor
                .prev_boundary(self.text(), 0)
                .ok()
                .flatten()
                .unwrap_or(0)
        }
    }
    fn word_neighbor(&self, right: bool) -> usize {
        let text = self.text();
        let mut starts = text.unicode_word_indices().map(|(start, _)| start);
        let to = if right {
            starts
                .find(|&start| start > self.caret())
                .unwrap_or(text.len())
        } else {
            starts
                .take_while(|&start| start < self.caret())
                .last()
                .unwrap_or(0)
        };
        let mut cursor = GraphemeCursor::new(to, text.len(), true);
        if cursor.is_boundary(text, 0).unwrap_or(false) {
            to
        } else {
            cursor.prev_boundary(text, 0).ok().flatten().unwrap_or(0)
        }
    }

    fn erase(&mut self, edge: usize) {
        let before = self.state.clone();
        if self.selection().is_empty() {
            self.state.anchor = edge;
        }
        if !self.selection().is_empty() {
            self.replace("");
            if let Some(previous) = self.undo.back_mut() {
                *previous = before;
            }
        }
    }

    pub fn key(&mut self, key: Key, shift: bool, command: bool) -> bool {
        if command {
            match key {
                Key::A => {
                    self.state.anchor = 0;
                    self.state.caret = self.text().len();
                }
                Key::Z if shift => self.redo(),
                Key::Z => self.undo(),
                Key::Y => self.redo(),
                Key::ArrowLeft | Key::ArrowRight => {
                    self.select_to(self.word_neighbor(key == Key::ArrowRight), shift);
                }
                Key::Backspace | Key::Delete => self.erase(self.word_neighbor(key == Key::Delete)),
                Key::Home => {
                    self.select_to(0, shift);
                }
                Key::End => {
                    self.select_to(self.text().len(), shift);
                }
                _ => return false,
            }
            return true;
        }
        match key {
            Key::ArrowUp | Key::ArrowDown if self.multiline => {
                let text = self.text();
                let start = text[..self.caret()].rfind('\n').map_or(0, |i| i + 1);
                let column = text[start..self.caret()].graphemes(true).count();
                let other = if key == Key::ArrowUp {
                    if start == 0 {
                        return true;
                    }
                    text[..start - 1].rfind('\n').map_or(0, |i| i + 1)
                } else {
                    let Some(i) = text[self.caret()..].find('\n') else {
                        return true;
                    };
                    self.caret() + i + 1
                };
                let line = text[other..].split('\n').next().unwrap_or("");
                let byte = line
                    .grapheme_indices(true)
                    .nth(column)
                    .map_or(line.len(), |(i, _)| i);
                self.select_to(other + byte, shift);
            }
            Key::ArrowLeft | Key::ArrowRight => {
                let r = self.selection();
                let right = key == Key::ArrowRight;
                let to = if !shift && !r.is_empty() {
                    if right { r.end } else { r.start }
                } else {
                    self.neighbor(right)
                };
                self.select_to(to, shift);
            }
            Key::Home | Key::End => {
                let n = if key == Key::Home {
                    self.text()[..self.caret()].rfind('\n').map_or(0, |i| i + 1)
                } else {
                    self.text()[self.caret()..]
                        .find('\n')
                        .map_or(self.text().len(), |i| self.caret() + i)
                };
                self.select_to(n, shift);
            }
            Key::Backspace | Key::Delete => self.erase(self.neighbor(key == Key::Delete)),
            Key::Enter if self.multiline => return self.replace("\n"),
            _ => return false,
        }
        true
    }
    pub fn handle(
        &mut self,
        event: &InputEvent,
        window: &WindowControl<'_>,
    ) -> Result<bool, ClipboardError> {
        match event {
            InputEvent::TextCommitted(s) => Ok(self.replace(s)),
            InputEvent::ImeAvailable(false) => {
                self.clear_preedit();
                Ok(false)
            }
            InputEvent::TextComposition { text, .. } => {
                self.preedit.clear();
                if text.len() <= self.limit {
                    self.preedit.push_str(text);
                }
                Ok(true)
            }
            InputEvent::Key {
                key,
                transition,
                modifiers,
                ..
            } if *transition != KeyTransition::Released => {
                let command = modifiers.control || modifiers.super_key;
                if command && matches!(key, Key::X | Key::C | Key::V) {
                    if *transition != KeyTransition::Pressed {
                        return Ok(true);
                    }
                    let r = self.selection();
                    match key {
                        Key::V => {
                            if let Some(text) = window.read_clipboard_text()? {
                                return Ok(self.replace(&text.replace("\r\n", "\n")));
                            }
                        }
                        _ if !r.is_empty() => {
                            window.write_clipboard_text(&self.text()[r])?;
                            if *key == Key::X {
                                self.replace("");
                            }
                        }
                        _ => {}
                    }
                    Ok(true)
                } else {
                    Ok(self.key(*key, modifiers.shift, command))
                }
            }
            InputEvent::FocusChanged(false) => {
                self.clear_preedit();
                Ok(false)
            }
            _ => Ok(false),
        }
    }
    /// Parse a complete signed integer draft without rounding or accepting exponents.
    pub fn integer(&self, range: std::ops::RangeInclusive<i64>) -> Result<i64, &'static str> {
        let value = self
            .text()
            .trim()
            .parse::<i64>()
            .map_err(|_| "enter an integer")?;
        if range.contains(&value) {
            Ok(value)
        } else {
            Err("integer outside allowed range")
        }
    }

    pub fn number(&self, range: std::ops::RangeInclusive<f64>) -> Result<f64, &'static str> {
        let v = self
            .text()
            .trim()
            .parse::<f64>()
            .map_err(|_| "enter a number")?;
        if v.is_finite() && range.contains(&v) {
            Ok(v)
        } else {
            Err("number outside allowed range")
        }
    }
}
