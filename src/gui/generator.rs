//! Two-row generator form; no store access.
use super::{Key, NamedKey, ModifiersState, render::{ScaledFont, text, text_width, text_width_at, text_row_at}};
use selio::generator::Options;
use winit::event::KeyEvent;

pub(super) struct Generator {
    options: Options,
    length: String,
    focus: usize,
    replace: bool,
}
impl Generator {
    pub(super) fn new(options: Options) -> Self {
        Self { length: options.length.to_string(), options, focus: 0, replace: true }
    }
    fn input(&mut self) -> Option<&mut String> {
        match self.focus { 0 => Some(&mut self.length), 4 => Some(&mut self.options.include), 5 => Some(&mut self.options.exclude), _ => None }
    }
    pub(super) fn key(&mut self, event: &KeyEvent, modifiers: ModifiersState) -> Result<Option<String>, &'static str> {
        let named = |key| event.logical_key == Key::Named(key);
        let ctrl = |s: &str| modifiers == ModifiersState::CONTROL && matches!(&event.logical_key, Key::Character(c) if c.eq_ignore_ascii_case(s));
        if named(NamedKey::Enter) && modifiers.is_empty() && !event.repeat {
            self.options.length = self.length.parse().map_err(|_| "Invalid length")?;
            return self.options.generate().map(Some).map_err(|_| "Cannot generate: check length, character sets or system randomness");
        }
        if named(NamedKey::Tab) && (modifiers.is_empty() || modifiers == ModifiersState::SHIFT) {
            self.focus = (self.focus + if modifiers == ModifiersState::SHIFT { 5 } else { 1 }) % 6;
            self.replace = true;
        } else if (1..=3).contains(&self.focus) {
            if (named(NamedKey::Space) || matches!(&event.logical_key, Key::Character(c) if c.as_str() == " ")) && modifiers.is_empty() && !event.repeat { self.options.enabled[Self::group(self.focus)] ^= true; }
        } else if ctrl("a") { self.replace = true; }
        else if named(NamedKey::Backspace) || named(NamedKey::Delete) {
            let replace = self.replace;
            if let Some(s) = self.input() { if replace { s.clear(); } else { s.pop(); } }
            self.replace = false;
        } else {
            let pasted;
            let value = if ctrl("v") && !event.repeat {
                pasted = selio::clipboard::paste().map_err(|_| "Clipboard unavailable")?;
                Some(pasted.as_str())
            } else { event.text.as_deref().filter(|s| super::accepts_text(modifiers, s)) };
            if let Some(value) = value {
                if value.contains(['\0','\r','\n']) || (self.focus == 0 && !value.chars().all(|c| c.is_ascii_digit())) { return Ok(None); }
                let replace = self.replace;
                if let Some(s) = self.input() { if replace { s.clear(); } s.push_str(value); }
                self.replace = false;
            }
        }
        Ok(None)
    }
    fn group(control: usize) -> usize { [0, 2, 1][control - 1] }
    // Logical positions shared by rendering and mouse hit testing.
    fn bounds(width: f64) -> [(f64,f64,f64,f64);6] {
        let half = width / 2.0;
        [(76.,20.,140.,50.), (150.,20.,270.,50.), (275.,20.,375.,50.), (380.,20.,width-20.,50.),
         (84.,60.,half-10.,90.), (half+82.,60.,width-20.,90.)]
    }
    pub(super) fn click(&mut self, mouse: (f64,f64), width: f64, scale: f64) {
        let (x,y) = (mouse.0/scale, mouse.1/scale);
        for (i,(l,t,r,b)) in Self::bounds(width/scale).into_iter().enumerate() {
            if x >= l && x < r && y >= t && y < b {
                self.focus = i; self.replace = true;
                if (1..=3).contains(&i) { self.options.enabled[Self::group(i)] ^= true; }
                break;
            }
        }
    }
    pub(super) fn draw(&self, buf: &mut [u32], w: usize, h: usize, font: &ScaledFont, error: &str) {
        let px = |n: f64| (n * font.scale as f64).round() as usize;
        let width = w as f64 / font.scale as f64;
        let half = width/2.;
        for (label,x,y) in [("Length",20.,41.),("Include",20.,81.),("Exclude",half+8.,81.)] {
            text(buf,w,h,font,px(x),px(y),label,0xdddddd);
        }
        let checks = ["a-z A-Z 0-9", self.options.sets[4].as_str(), self.options.sets[3].as_str()];
        for (i,(l,t,r,b)) in Self::bounds(width).into_iter().enumerate() {
            let (l,t,r,b) = (px(l).min(w),px(t).min(h),px(r).min(w),px(b).min(h));
            if r <= l || b <= t { continue; }
            let bg = if self.focus == i { 0x465747 } else { 0x2b2e33 };
            for y in t..b { buf[y*w+l..y*w+r].fill(bg); }
            if (1..=3).contains(&i) {
                let enabled = self.options.enabled[Self::group(i)];
                // Draw the mark directly: independent of font glyph coverage.
                for yy in 0usize..16 {
                    for xx in 0usize..16 {
                        let color = if xx == 0 || yy == 0 || xx == 15 || yy == 15 {
                            0xa4a8aa
                        } else if enabled && ((3..=6).contains(&xx) && yy.abs_diff(xx+4) <= 1
                            || (6..=12).contains(&xx) && yy.abs_diff(16-xx) <= 1) {
                            0xf0f0f0
                        } else if enabled { 0x465747 } else { 0x202124 };
                        let (x0,y0) = (l+px(4.+xx as f64),t+px(7.+yy as f64));
                        let (x1,y1) = (l+px(5.+xx as f64),t+px(8.+yy as f64));
                        for y in y0.min(b)..y1.min(b) { buf[y*w+x0.min(r)..y*w+x1.min(r)].fill(color); }
                    }
                }
                let available = r.saturating_sub(l+px(28.));
                let mut label = checks[i-1].to_owned();
                if text_width_at(font,&label,14.0) > available {
                    while !label.is_empty() && text_width_at(font,&format!("{label}…"),14.0) > available { label.pop(); }
                    label.push('…');
                }
                text_row_at(buf,w,h,font,l+px(24.),t+px(21.),&label,0xf0f0f0,&[],0,14.0);
                continue;
            }
            let value = match i { 0 => &self.length, 4 => &self.options.include, _ => &self.options.exclude };
            let mut shown = value.as_str();
            if matches!(i,0|4|5) {
                while text_width(font,shown) > r.saturating_sub(l+px(8.)) && !shown.is_empty() { shown = &shown[shown.chars().next().unwrap().len_utf8()..]; }
            }
            text(buf,w,h,font,l+px(4.),t+px(21.),shown,0xf0f0f0);
        }
        let hints = [("Tab:", " navigate"), ("Space:", " toggle"), ("Enter:", " generate"), ("Esc:", " cancel")];
        let total: usize = hints.iter().map(|(key, action)| text_width_at(font,key,12.0) + text_width_at(font,action,12.0)).sum();
        let available = w.saturating_sub(px(40.));
        let gap = px(32.).min(available.saturating_sub(total)/3);
        let mut x = w.saturating_sub(total + 3*gap)/2;
        for (key, action) in hints {
            text_row_at(buf,w,h,font,x,px(140.),key,0x9acb8b,&[],0,12.0);
            x += text_width_at(font,key,12.0);
            text_row_at(buf,w,h,font,x,px(140.),action,0xaaaaaa,&[],0,12.0);
            x += text_width_at(font,action,12.0) + gap;
        }
        if !error.is_empty() { text(buf,w,h,font,px(20.),px(165.),error,0xefc36b); }
    }
}
