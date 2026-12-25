//! Two-row generator form; no store access.
use super::{Key, NamedKey, ModifiersState, render::{ScaledFont, text, text_width_at, text_row_at}, text_edit::{TextEdit, Input, Area, Pointer}};
use selio::generator::Options;
use winit::event::KeyEvent;

pub(super) struct Generator {
    options: Options,
    inputs: [TextEdit; 3],
    focus: usize,
}
impl Generator {
    pub(super) fn new(mut options: Options) -> Self {
        let mut length = TextEdit::new(options.length.to_string());
        length.select_all();
        let include = TextEdit::new(std::mem::take(&mut options.include));
        let exclude = TextEdit::new(std::mem::take(&mut options.exclude));
        Self { inputs: [length, include, exclude], options, focus: 0 }
    }
    fn input_index(focus: usize) -> Option<usize> {
        match focus { 0 => Some(0), 4 => Some(1), 5 => Some(2), _ => None }
    }

    pub(super) fn key(&mut self, event: &KeyEvent, modifiers: ModifiersState) -> Result<Option<String>, &'static str> {
        let named = |key| event.logical_key == Key::Named(key);
        if named(NamedKey::Enter) && modifiers.is_empty() && !event.repeat {
            self.options.length = self.inputs[0].parse().map_err(|_| "Invalid length")?;
            self.options.include = self.inputs[1].as_str().to_owned();
            self.options.exclude = self.inputs[2].as_str().to_owned();
            return self.options.generate().map(Some).map_err(|_| "Cannot generate: check length, character sets or system randomness");
        }
        if named(NamedKey::Tab) && (modifiers.is_empty() || modifiers == ModifiersState::SHIFT) {
            self.stop_drag();
            if let Some(i) = Self::input_index(self.focus) { self.inputs[i].deselect(); }
            self.focus = (self.focus + if modifiers == ModifiersState::SHIFT { 5 } else { 1 }) % 6;
            if let Some(i) = Self::input_index(self.focus) { self.inputs[i].select_all(); }
        } else if (1..=3).contains(&self.focus) {
            if (named(NamedKey::Space) || matches!(&event.logical_key, Key::Character(c) if c.as_str() == " ")) && modifiers.is_empty() && !event.repeat {
                self.options.enabled[Self::group(self.focus)] ^= true;
            }
        } else if let Some(i) = Self::input_index(self.focus) {
            let input = if i == 0 { Input::Digits } else { Input::Single };
            self.inputs[i].key(event, modifiers, input, true)?;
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
    fn area(control: usize, width: usize, font: &ScaledFont) -> Area {
        let px = |n: f64| (n * font.scale as f64).round() as usize;
        let (l,t,r,b) = Self::bounds(width as f64/font.scale as f64)[control];
        Area { left: px(l)+px(4.0), right: px(r).min(width).saturating_sub(px(4.0)),
            top: px(t), row_height: px(b).saturating_sub(px(t)).max(1), baseline: px(21.0), rows: 1 }
    }

    pub(super) fn stop_drag(&mut self) {
        for input in &mut self.inputs { input.stop_drag(); }
    }

    pub(super) fn pointer(&mut self, action: Pointer, mouse: (f64,f64), width: usize, font: &ScaledFont) -> bool {
        if matches!(action, Pointer::Press(_)) {
            self.stop_drag();
            let scale = font.scale as f64;
            let (x,y) = (mouse.0/scale, mouse.1/scale);
            let Some(i) = Self::bounds(width as f64/scale).iter().position(|&(l,t,r,b)| x >= l && x < r && y >= t && y < b) else { return false; };
            let old = self.focus;
            if old != i { if let Some(index) = Self::input_index(old) { self.inputs[index].deselect(); } }
            self.focus = i;
            if (1..=3).contains(&i) {
                self.options.enabled[Self::group(i)] ^= true;
                return true;
            }
            let Some(i) = Self::input_index(i) else { return false; };
            let area = Self::area(self.focus,width,font);
            if area.right <= area.left { return true; }
            let x = mouse.0.clamp(area.left as f64, (area.right-1) as f64);
            let y = mouse.1.clamp(area.top as f64, (area.top+area.row_height-1) as f64);
            if let Pointer::Press(extend) = action {
                self.inputs[i].pointer(Pointer::Press(extend && old == self.focus),(x,y),area,font,false);
            }
            return true;
        }
        let Some(i) = Self::input_index(self.focus) else { return false; };
        let area = Self::area(self.focus,width,font);
        self.inputs[i].pointer(action,mouse,area,font,false)
    }
    pub(super) fn draw(&mut self, buf: &mut [u32], w: usize, h: usize, font: &ScaledFont, error: &str, focused: bool) {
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
            let bg = if self.focus == i && (1..=3).contains(&i) { 0x465747 } else { 0x2b2e33 };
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
            if let Some(index) = Self::input_index(i) {
                let area = Self::area(i,w,font);
                self.inputs[index].draw(buf,w,h,font,area,false,focused && self.focus == i);
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generator_text_inputs() {
        let mut g = Generator::new(Options::default());
        assert!(g.inputs[0].insert("25", Input::Digits));
        assert_eq!(g.inputs[0].as_str(),"25");
        assert!(!g.inputs[0].insert("a", Input::Digits));
        let include = &mut g.inputs[1];
        assert!(include.insert("ą🦀z", Input::Single));
        include.navigate(NamedKey::ArrowLeft, true, false, false);
        assert!(include.insert("!", Input::Single));
        assert_eq!(include.as_str(),"ą🦀!");
        assert!(!include.insert("\n", Input::Single));
        assert!(g.inputs[2].is_empty());
    }
}
