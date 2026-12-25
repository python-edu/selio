//! Shared UTF-8 editor. Values stay in their owning input; no history or logging.
use super::{accepts_text, render::{self, ScaledFont}, Key, ModifiersState, NamedKey};
use std::ops::{Deref, Range};
use unicode_segmentation::UnicodeSegmentation;
use winit::event::KeyEvent;

#[derive(Clone, Copy)]
pub(super) enum Input {
    Query,
    #[cfg(feature = "password-edit")]
    Single,
    #[cfg(feature = "password-edit")]
    Notes,
    #[cfg(feature = "password-edit")]
    Digits,
}

impl Input {
    fn pasted(self, value: &str) -> Option<&str> {
        let value = if matches!(self, Self::Query) { value.trim_end_matches(['\r', '\n']) } else { value };
        self.valid(value).then_some(value)
    }

    fn valid(self, value: &str) -> bool {
        !value.is_empty() && match self {
            Self::Query => !value.chars().any(char::is_control),
            #[cfg(feature = "password-edit")]
            Self::Single => !value.contains(['\0', '\r', '\n']),
            #[cfg(feature = "password-edit")]
            Self::Notes => !value.contains('\0'),
            #[cfg(feature = "password-edit")]
            Self::Digits => value.chars().all(|c| c.is_ascii_digit()),
        }
    }

    fn multiline(self) -> bool {
        #[cfg(feature = "password-edit")]
        if matches!(self, Self::Notes) { return true; }
        false
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Effect { Ignored, Handled, Changed }

#[derive(Clone, Copy)]
pub(super) enum Pointer { Press(bool), Move }

#[derive(Clone, Copy)]
pub(super) struct Area {
    pub left: usize,
    pub right: usize,
    pub top: usize,
    pub row_height: usize,
    pub baseline: usize,
    pub rows: usize,
}

impl Area {
    fn contains(self, (x, y): (f64, f64)) -> bool {
        x >= self.left as f64 && x < self.right as f64 && y >= self.top as f64
            && y < (self.top + self.row_height * self.rows) as f64
    }

    fn width(self) -> usize { self.right.saturating_sub(self.left).max(1) }
}

#[derive(Default)]
pub(super) struct TextEdit {
    value: String,
    cursor: usize,
    anchor: usize,
    scroll_x: usize,
    first_row: usize,
    dragging: bool,
}

impl Deref for TextEdit {
    type Target = str;
    fn deref(&self) -> &str { &self.value }
}

impl TextEdit {
    pub fn new(value: String) -> Self {
        let cursor = value.len();
        Self { value, cursor, anchor: cursor, ..Self::default() }
    }

    pub fn as_str(&self) -> &str { &self.value }

    pub fn set(&mut self, value: String) { *self = Self::new(value); }

    pub fn clear(&mut self) { *self = Self::default(); }

    pub fn select_all(&mut self) { self.anchor = 0; self.cursor = self.value.len(); }

    #[cfg(feature = "password-edit")]
    pub fn deselect(&mut self) { self.anchor = self.cursor; }

    pub fn stop_drag(&mut self) { self.dragging = false; }

    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    fn previous(&self) -> usize {
        self.value.grapheme_indices(true).take_while(|(i, _)| *i < self.cursor).last().map_or(0, |(i,_)| i)
    }

    fn next(&self) -> usize {
        self.value[self.cursor..].grapheme_indices(true).nth(1).map_or(self.value.len(), |(i,_)| self.cursor + i)
    }

    // Inserting/deleting may join adjacent graphemes (e.g. a combining mark).
    fn boundary_at_or_after(&self, index: usize) -> usize {
        self.value.grapheme_indices(true).find(|(i,_)| *i >= index).map_or(self.value.len(), |(i,_)| i)
    }

    fn move_to(&mut self, index: usize, extend: bool) {
        self.cursor = index;
        if !extend { self.anchor = index; }
    }

    fn replace(&mut self, range: Range<usize>, value: &str) -> bool {
        let changed = &self.value[range.clone()] != value;
        let end = range.start + value.len();
        self.value.replace_range(range, value);
        let cursor = self.boundary_at_or_after(end);
        self.move_to(cursor, false);
        changed
    }

    #[cfg(any(feature = "password-edit", test))]
    pub fn insert(&mut self, value: &str, input: Input) -> bool {
        if !input.valid(value) { return false; }
        self.replace(self.selection(), value);
        true
    }

    fn lines(&self) -> Vec<Range<usize>> {
        let mut start = 0;
        let mut lines = Vec::new();
        for (i,c) in self.value.char_indices() {
            if c == '\n' {
                // A CRLF is one grapheme, but never render the CR.
                let end = if i > start && self.value.as_bytes()[i-1] == b'\r' { i-1 } else { i };
                lines.push(start..end);
                start = i+1;
            }
        }
        lines.push(start..self.value.len());
        lines
    }

    fn row(&self, lines: &[Range<usize>]) -> usize {
        lines.iter().position(|line| self.cursor <= line.end).unwrap_or(lines.len()-1)
    }

    pub(super) fn navigate(&mut self, key: NamedKey, extend: bool, multiline: bool, whole: bool) -> Effect {
        let selection = self.selection();
        if matches!(key, NamedKey::Backspace | NamedKey::Delete) {
            let range = if !selection.is_empty() { selection }
                else if key == NamedKey::Backspace { self.previous()..self.cursor }
                else { self.cursor..self.next() };
            return if self.replace(range, "") { Effect::Changed } else { Effect::Handled };
        }
        let target = match key {
            NamedKey::ArrowLeft => if !extend && !selection.is_empty() { selection.start } else { self.previous() },
            NamedKey::ArrowRight => if !extend && !selection.is_empty() { selection.end } else { self.next() },
            NamedKey::Home if whole || !multiline => 0,
            NamedKey::End if whole || !multiline => self.value.len(),
            NamedKey::Home | NamedKey::End => {
                let lines = self.lines();
                let line = &lines[self.row(&lines)];
                if key == NamedKey::Home { line.start } else { line.end }
            }
            NamedKey::ArrowUp | NamedKey::ArrowDown if multiline => {
                let lines = self.lines();
                let row = self.row(&lines);
                let next = if key == NamedKey::ArrowUp { row.checked_sub(1) }
                    else { (row+1 < lines.len()).then_some(row+1) };
                let Some(next) = next else { return Effect::Handled; };
                let col = self.value[lines[row].start..self.cursor].graphemes(true).count();
                let line = &lines[next];
                line.start + self.value[line.clone()].graphemes(true).take(col).map(str::len).sum::<usize>()
            }
            _ => return Effect::Ignored,
        };
        self.move_to(target, extend);
        Effect::Handled
    }

    fn copy_selection(&mut self, cut: bool, repeat: bool, copy: impl FnOnce(&str) -> Result<(), &'static str>) -> Result<Effect, &'static str> {
        let selection = self.selection();
        if selection.is_empty() {
            // Files retains Ctrl+C to copy the selected result when no text is selected.
            return Ok(if cut { Effect::Handled } else { Effect::Ignored });
        }
        if repeat { return Ok(Effect::Handled); }
        copy(&self.value[selection.clone()])?;
        if cut { self.replace(selection, ""); return Ok(Effect::Changed); }
        Ok(Effect::Handled)
    }

    fn paste(&mut self, value: &str, input: Input) -> Result<Effect, &'static str> {
        let value = input.pasted(value).ok_or("Invalid clipboard value for this field")?;
        Ok(if self.replace(self.selection(), value) { Effect::Changed } else { Effect::Handled })
    }

    pub fn key(&mut self, event: &KeyEvent, modifiers: ModifiersState, input: Input, secret: bool) -> Result<Effect, &'static str> {
        if modifiers.super_key() { return Ok(Effect::Ignored); }
        let ctrl = |s: &str| modifiers == ModifiersState::CONTROL
            && matches!(&event.logical_key, Key::Character(c) if c.eq_ignore_ascii_case(s));
        if ctrl("a") { self.select_all(); return Ok(Effect::Handled); }
        if ctrl("c") || ctrl("x") {
            return self.copy_selection(ctrl("x"), event.repeat, |text| {
                selio::clipboard::copy(text, secret).map_err(|_| "Clipboard unavailable")
            });
        }
        if ctrl("v") {
            if event.repeat { return Ok(Effect::Handled); }
            let value = selio::clipboard::paste().map_err(|_| "Clipboard unavailable")?;
            return self.paste(&value, input);
        }
        if let Key::Named(key) = &event.logical_key {
            let whole = modifiers.control_key() && !modifiers.alt_key()
                && matches!(key, NamedKey::Home | NamedKey::End);
            if whole || (!modifiers.control_key() && !modifiers.alt_key()) {
                let result = self.navigate(*key, modifiers.shift_key(), input.multiline(), whole);
                if result != Effect::Ignored { return Ok(result); }
            }
        }
        if let Some(value) = event.text.as_deref().filter(|s| accepts_text(modifiers, s)) {
            if input.valid(value) {
                return Ok(if self.replace(self.selection(), value) { Effect::Changed } else { Effect::Handled });
            }
            return Ok(Effect::Handled);
        }
        Ok(Effect::Ignored)
    }

    fn width(font: &ScaledFont, value: &str, masked: bool) -> usize {
        if masked { value.graphemes(true).count().saturating_mul(render::text_width(font, "•")) }
        else { render::text_width(font, value) }
    }

    fn viewport(&mut self, area: Area, measure: impl Fn(&str) -> usize) -> (Vec<Range<usize>>, usize) {
        let lines = self.lines();
        let row = self.row(&lines);
        self.first_row = self.first_row.min(lines.len().saturating_sub(area.rows.max(1)));
        if row < self.first_row { self.first_row = row; }
        if row >= self.first_row + area.rows.max(1) { self.first_row = row + 1 - area.rows.max(1); }
        let line = &lines[row];
        let caret = measure(&self.value[line.start..self.cursor]);
        let full = measure(&self.value[line.clone()]);
        self.scroll_x = self.scroll_x.min(full.saturating_add(1).saturating_sub(area.width()));
        if caret < self.scroll_x { self.scroll_x = caret; }
        if caret >= self.scroll_x.saturating_add(area.width()) { self.scroll_x = caret + 1 - area.width(); }
        (lines, row)
    }

    fn hit(line: &str, target: f64, mut width: impl FnMut(&str) -> usize) -> usize {
        let mut x = 0.0;
        for (i, glyph) in line.grapheme_indices(true) {
            let advance = width(glyph) as f64;
            if target < x + advance / 2.0 { return i; }
            x += advance;
        }
        line.len()
    }

    pub fn pointer(&mut self, action: Pointer, mouse: (f64, f64), area: Area, font: &ScaledFont, masked: bool) -> bool {
        let extend = match action {
            Pointer::Press(extend) if area.contains(mouse) => { self.dragging = true; extend }
            Pointer::Move if self.dragging => true,
            _ => return false,
        };
        let (lines, _) = self.viewport(area, |s| Self::width(font,s,masked));
        let dy = ((mouse.1 - area.top as f64) / area.row_height.max(1) as f64).floor() as isize;
        if matches!(action, Pointer::Move) {
            if dy < 0 { self.first_row = self.first_row.saturating_sub(1); }
            if dy >= area.rows as isize && self.first_row + area.rows < lines.len() { self.first_row += 1; }
            if mouse.0 < area.left as f64 { self.scroll_x = self.scroll_x.saturating_sub(render::text_width(font, "M").max(1)); }
            if mouse.0 >= area.right as f64 { self.scroll_x = self.scroll_x.saturating_add(render::text_width(font, "M").max(1)); }
        }
        let row = (self.first_row + dy.max(0).min(area.rows.saturating_sub(1) as isize) as usize).min(lines.len()-1);
        let line = &lines[row];
        let target = (mouse.0 - area.left as f64 + self.scroll_x as f64).max(0.0);
        let index = line.start + Self::hit(&self.value[line.clone()], target, |s| Self::width(font,s,masked));
        self.move_to(index, extend);
        true
    }

    pub fn draw(&mut self, buf: &mut [u32], w: usize, h: usize, font: &ScaledFont, area: Area, masked: bool, caret: bool) {
        if area.right <= area.left || area.rows == 0 { return; }
        let (lines, cursor_row) = self.viewport(area, |s| Self::width(font,s,masked));
        let selection = self.selection();
        let clip = area.left.min(w)..area.right.min(w);
        for (visible_row, line) in lines.iter().skip(self.first_row).take(area.rows).enumerate() {
            let row = visible_row + self.first_row;
            let top = area.top + visible_row*area.row_height;
            let bottom = (top+area.row_height).min(h);
            let origin = area.left as isize - self.scroll_x as isize;
            let position = |index: usize| origin + Self::width(font, &self.value[line.start..index], masked) as isize;
            let max_index = if row+1 < lines.len() { lines[row+1].start } else { line.end };
            if !selection.is_empty() && selection.start < max_index && selection.end > line.start {
                let left = position(selection.start.clamp(line.start, line.end));
                let right = if selection.end > line.end && row+1 < lines.len() {
                    area.right as isize
                } else { position(selection.end.clamp(line.start,line.end)) };
                let left = left.clamp(clip.start as isize, clip.end as isize) as usize;
                let right = right.clamp(clip.start as isize, clip.end as isize) as usize;
                if right > left { for y in top.min(h)..bottom { buf[y*w+left..y*w+right].fill(0x465747); } }
            }
            let bullets;
            let value = if masked {
                bullets = "•".repeat(self.value[line.clone()].graphemes(true).count());
                bullets.as_str()
            } else { &self.value[line.clone()] };
            render::input_text(buf,w,h,font,origin,top+area.baseline,value,clip.clone());
            if caret && row == cursor_row {
                let x = position(self.cursor);
                if x >= clip.start as isize && x < clip.end as isize {
                    for y in top.min(h)..bottom { buf[y*w+x as usize] = 0xefc36b; }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edit_unicode_in_middle() {
        let mut e = TextEdit::new("aą🦀z".into());
        e.navigate(NamedKey::ArrowLeft,false,false,false);
        e.navigate(NamedKey::Backspace,false,false,false);
        e.insert("中",Input::Query);
        assert_eq!(e.as_str(),"aą中z");
        e.navigate(NamedKey::Home,false,false,false);
        e.navigate(NamedKey::ArrowRight,false,false,false);
        e.navigate(NamedKey::Delete,false,false,false);
        assert_eq!(e.as_str(),"a中z");
    }
    #[test]
    fn graphemes_and_selection() {
        let mut e = TextEdit::new("á👩‍💻z".into());
        e.navigate(NamedKey::ArrowLeft,true,false,false);
        e.navigate(NamedKey::ArrowLeft,true,false,false);
        assert_eq!(&e[e.selection()],"👩‍💻z");
        e.insert("!",Input::Query);
        assert_eq!(e.as_str(),"á!");
        e.navigate(NamedKey::Home,false,false,false);
        e.navigate(NamedKey::Delete,false,false,false);
        assert_eq!(e.as_str(),"!");
        e.select_all();
        e.navigate(NamedKey::Backspace,false,false,false);
        assert!(e.is_empty());
    }
    #[test]
    fn mouse_hit_and_replacement() {
        let mut e = TextEdit::new("aą🦀z".into());
        let index = TextEdit::hit(&e, 22.0, |_| 10);
        assert_eq!(index,"aą".len());
        e.move_to(index,false);
        let end = TextEdit::hit(&e, 38.0, |_| 10);
        e.move_to(end,true);
        assert_eq!(&e[e.selection()],"🦀z");
        e.insert("x",Input::Query);
        assert_eq!(e.as_str(),"aąx");
    }
    #[test]
    fn stop_drag_keeps_selection() {
        let mut e = TextEdit::new("abc".into());
        e.move_to(1, false);
        e.dragging = true;
        e.move_to(3, true);
        e.stop_drag();
        assert!(!e.dragging);
        assert_eq!(&e[e.selection()], "bc");
    }
    #[test]
    fn copy_cut_and_paste_selection() {
        let mut e = TextEdit::new("one🦀two".into());
        e.move_to(3,false);
        e.navigate(NamedKey::ArrowRight,true,false,false);
        assert!(matches!(e.copy_selection(true,false, |_| Err("no clipboard")),Err("no clipboard")));
        assert_eq!(e.as_str(),"one🦀two");
        assert!(matches!(e.copy_selection(false,false, |s| { assert_eq!(s,"🦀"); Ok(()) }),Ok(Effect::Handled)));
        assert!(matches!(e.copy_selection(true,false, |s| { assert_eq!(s,"🦀"); Ok(()) }),Ok(Effect::Changed)));
        assert_eq!(e.as_str(),"onetwo");
        assert!(matches!(e.copy_selection(false,false, |_| panic!("no selection")),Ok(Effect::Ignored)));
        e.navigate(NamedKey::ArrowRight,true,false,false);
        assert!(matches!(e.paste("ą\r\n",Input::Query),Ok(Effect::Changed)));
        assert_eq!(e.as_str(),"oneąwo");
        assert!(e.paste("a\nb",Input::Query).is_err());
        assert_eq!(e.as_str(),"oneąwo");
    }
    #[test]
    fn viewport_follows_cursor() {
        let area = Area { left: 0, right: 31, top: 0, row_height: 20, baseline: 15, rows: 1 };
        let mut e = TextEdit::new("abcdef".into());
        let measure = |s: &str| s.graphemes(true).count()*10;
        e.viewport(area, measure);
        assert_eq!(e.scroll_x,30);
        e.navigate(NamedKey::Home,false,false,false);
        e.viewport(area, measure);
        assert_eq!(e.scroll_x,0);
        e.set("one\ntwo\nthree".into());
        let area = Area { rows: 2, ..area };
        e.viewport(area,measure);
        assert_eq!(e.first_row,1);
        e.move_to(0,false);
        e.viewport(area,measure);
        assert_eq!(e.first_row,0);
    }
    #[test]
    fn query_paste_validation() {
        assert_eq!(Input::Query.pasted("C:\\Program Files\\Editor\\editor.exe\r\n"),Some("C:\\Program Files\\Editor\\editor.exe"));
        assert_eq!(Input::Query.pasted("/opt/zażółć/editor "),Some("/opt/zażółć/editor "));
        assert_eq!(Input::Query.pasted("first\nsecond"),None);
        assert_eq!(Input::Query.pasted("a\0b"),None);
    }
    #[cfg(feature = "password-edit")]
    #[test]
    fn multiline_and_validation() {
        let mut e = TextEdit::new("aą\r\nb🦀".into());
        e.navigate(NamedKey::ArrowUp,false,true,false);
        assert_eq!(e.cursor,"aą".len());
        e.navigate(NamedKey::Home,true,true,false);
        assert_eq!(&e[e.selection()],"aą");
        e.insert("X",Input::Notes);
        assert_eq!(e.as_str(),"X\r\nb🦀");
        e.navigate(NamedKey::Delete,false,true,false);
        assert_eq!(e.as_str(),"Xb🦀");
        assert!(!e.insert("\n",Input::Single));
        assert!(!e.insert("a",Input::Digits));
        e.select_all();
        assert!(e.insert("42",Input::Digits));
        assert_eq!(e.as_str(),"42");
    }
}
