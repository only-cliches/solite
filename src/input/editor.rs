//! The committed buffer lives in InputState. Parley receives a display
//! projection, including masks, placeholder text and transient composition.
use super::*;
use std::collections::VecDeque;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone)]
struct Snapshot {
    text: String,
    anchor: usize,
    focus: usize,
}

#[derive(Default, Debug, Clone)]
pub(crate) struct Editing {
    undo: VecDeque<Snapshot>,
    redo: Vec<Snapshot>,
    typed: Option<(usize, Instant)>,
    pub preedit: Option<(String, Option<(usize, usize)>)>,
    pub multiline: bool,
    pub initialized: bool,
    pub max_length: Option<usize>,
}

impl InputState {
    pub(crate) fn anchor(&self) -> usize {
        self.selection_anchor_chars.unwrap_or(self.caret_chars)
    }

    pub(crate) fn anchor_byte(&self) -> usize {
        self.byte_index_of(self.anchor())
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            text: self.value.clone(),
            anchor: self.anchor(),
            focus: self.caret_chars,
        }
    }

    pub(crate) fn end_typing(&mut self) {
        self.editing.typed = None;
    }

    pub(crate) fn reset_history(&mut self) {
        self.editing.undo.clear();
        self.editing.redo.clear();
        self.editing.preedit = None;
        self.end_typing();
    }

    /// Group consecutive printable keystrokes, breaking at selection changes,
    /// explicit commands, and one second of inactivity.
    pub(crate) fn edit(&mut self, typing: bool, operation: impl FnOnce(&mut Self) -> bool) -> bool {
        if self.disabled || self.readonly || !self.is_text_like() {
            return false;
        }
        let now = Instant::now();
        let join = typing
            && !self.has_selection()
            && self.editing.typed.is_some_and(|(pos, time)| {
                pos == self.caret_chars && now.duration_since(time).as_secs() == 0
            });
        let previous = (!join).then(|| self.snapshot());
        if !operation(self) {
            return false;
        }
        if let Some(previous) = previous {
            if self.editing.undo.len() == 100 {
                self.editing.undo.pop_front();
            }
            self.editing.undo.push_back(previous);
        }
        self.editing.redo.clear();
        self.editing.typed = typing.then_some((self.caret_chars, now));
        true
    }

    pub(crate) fn undo(&mut self, redo: bool) -> bool {
        if self.disabled || self.readonly {
            return false;
        }
        self.end_typing();
        let entry = if redo {
            self.editing.redo.pop()
        } else {
            self.editing.undo.pop_back()
        };
        let Some(entry) = entry else { return false };
        let current = self.snapshot();
        if redo {
            self.editing.undo.push_back(current);
        } else {
            self.editing.redo.push(current);
        }
        self.editing.preedit = None;
        self.value = entry.text;
        self.set_selection(entry.anchor, entry.focus);
        true
    }

    pub(crate) fn replace_text(&mut self, s: &str, typing: bool) -> bool {
        let mut text = s.replace("\r\n", "\n").replace('\r', "\n");
        if !self.editing.multiline {
            text.retain(|ch| ch != '\n');
        }
        if let Some(limit) = self.editing.max_length {
            let (start, end) = self.selection_byte_range();
            let retained = self.value[..start].graphemes(true).count()
                + self.value[end..].graphemes(true).count();
            if let Some((end, _)) = text
                .grapheme_indices(true)
                .nth(limit.saturating_sub(retained))
            {
                text.truncate(end);
            }
        }
        if text.is_empty() {
            return false;
        }
        self.edit(typing, |state| {
            if state.is_number() {
                state.insert_numeric_str(&text)
            } else {
                state.insert_str(&text)
            }
        })
    }

    pub(super) fn previous_grapheme(&self) -> usize {
        let byte = self.caret_byte_index();
        self.value[..byte]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(index, _)| index)
    }

    pub(super) fn next_grapheme(&self) -> usize {
        let byte = self.caret_byte_index();
        byte + self.value[byte..]
            .graphemes(true)
            .next()
            .map_or(0, str::len)
    }

    pub(super) fn grapheme_start(&self, byte: usize) -> usize {
        if byte >= self.value.len() {
            return self.len_chars();
        }
        let start = self
            .value
            .grapheme_indices(true)
            .take_while(|(i, _)| *i <= byte)
            .last()
            .map_or(0, |(i, _)| i);
        self.char_index_for_byte(start)
    }

    pub(crate) fn set_byte_selection(&mut self, anchor: usize, focus: usize) {
        self.set_selection_chars(self.grapheme_start(anchor), self.grapheme_start(focus));
        self.end_typing();
    }

    pub(crate) fn delete_surrounding(&mut self, before: usize, after: usize) -> bool {
        let (start, end) = self.selection_byte_range();
        let end = end.saturating_add(after).min(self.value.len());
        let end = self
            .value
            .grapheme_indices(true)
            .find(|(i, _)| *i >= end)
            .map_or(self.value.len(), |(i, _)| i);
        self.edit(false, |s| {
            s.set_byte_selection(start.saturating_sub(before), end);
            s.delete_selection()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clusters_move_and_delete_together() {
        let mut field = InputState::default();
        field.set_value("e\u{301}👩🏽‍🚀");
        field.move_left();
        assert_eq!(field.caret_byte_index(), "e\u{301}".len());
        field.backspace();
        assert_eq!(field.value(), "👩🏽‍🚀");
        field.delete_forward();
        assert_eq!(field.value(), "");
    }

    #[test]
    fn limited_typing_replaces_selection_and_undo_restores_it() {
        let mut field = InputState::default();
        field.editing.max_length = Some(2);
        field.replace_text("a", true);
        field.replace_text("👨‍👧x", true);
        assert_eq!(field.value(), "a👨‍👧");
        assert!(field.undo(false));
        assert_eq!(field.value(), "");
        assert!(field.undo(true));
        field.select_all();
        field.replace_text("中\r\n文", false);
        assert_eq!(field.value(), "中文");
        assert!(field.undo(false));
        assert_eq!(field.selected_text(), Some("a👨‍👧".into()));
    }
}
