use fontdue::Font;

// A subtle single physical pixel on Linux; Windows retains its native frame.
// Draw last so every picker/dialog uses the same edge.
pub(super) fn window_border(buf: &mut [u32], w: usize, h: usize) {
    if !cfg!(target_os = "linux") || w == 0 || h == 0 { return; }
    let color = 0x494c50;
    buf[..w].fill(color);
    for row in buf[..w*h].chunks_exact_mut(w) {
        row[0] = color;
        row[w-1] = color;
    }
    buf[(h-1)*w..h*w].fill(color);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn window_border_only_touches_outer_pixels_on_linux() {
        let mut pixels = [0x202124; 12];
        window_border(&mut pixels, 4, 3);
        if cfg!(target_os = "linux") {
            assert_eq!(pixels, [
                0x494c50, 0x494c50, 0x494c50, 0x494c50,
                0x494c50, 0x202124, 0x202124, 0x494c50,
                0x494c50, 0x494c50, 0x494c50, 0x494c50,
            ]);
        } else {
            assert_eq!(pixels, [0x202124; 12]);
        }
        let mut single = [0];
        window_border(&mut single, 1, 1);
        assert_eq!(single, [if cfg!(target_os = "linux") { 0x494c50 } else { 0 }]);
    }
}

pub(super) struct ScaledFont<'a> {
    pub font: &'a Font,
    pub scale: f32,
}

pub(super) fn text_width(font: &ScaledFont, s: &str) -> usize {
    text_width_at(font,s,16.0)
}
pub(super) fn text_width_at(font: &ScaledFont, s: &str, size: f32) -> usize {
    s.chars().map(|c| font.font.metrics(c,size * font.scale).advance_width.round().max(0.0) as usize).sum()
}
pub(super) fn text(buf: &mut [u32], w: usize,h: usize,font: &ScaledFont, x: usize, baseline: usize,s: &str,color:u32) {
    text_highlight(buf,w,h,font,x,baseline,s,color,&[]);
}
pub(super) fn text_highlight(buf: &mut [u32], w: usize,h: usize,font: &ScaledFont, x: usize, baseline: usize,s: &str,normal:u32,ranges:&[std::ops::Range<usize>]) {
    text_row(buf,w,h,font,x,baseline,s,normal,ranges,0);
}
pub(super) fn header_text(buf: &mut [u32], w: usize,h: usize,font: &ScaledFont,x: usize,s: &str,color:u32) {
    text_row_at(buf,w,h,font,x,(31.0 * font.scale).round() as usize,s,color,&[],0,19.0);
}
pub(super) fn text_row(buf: &mut [u32], w: usize,h: usize,font: &ScaledFont, x: usize, baseline: usize,s: &str,normal:u32,ranges:&[std::ops::Range<usize>],prefix:usize) {
    text_row_at(buf,w,h,font,x,baseline,s,normal,ranges,prefix,16.0);
}
pub(super) fn text_row_at(buf: &mut [u32], w: usize,h: usize,font: &ScaledFont, x: usize, baseline: usize,s: &str,normal:u32,ranges:&[std::ops::Range<usize>],prefix:usize,size:f32) {
    let clip = 0..w.saturating_sub((20.0 * font.scale).round() as usize);
    row_clipped(buf,w,h,font,x as isize,baseline,s,normal,ranges,prefix,size,clip);
}
// Smaller than the 16px data rows; keep keyboard labels distinct from actions.
pub(super) const FOOTER_SIZE: f32 = 12.5;
pub(super) fn small_width(font: &ScaledFont, s: &str) -> usize {
    text_width_at(font, s, FOOTER_SIZE)
}
pub(super) fn small_text(buf: &mut [u32], w: usize, h: usize, font: &ScaledFont,
    x: usize, baseline: usize, s: &str, color: u32) {
    text_row_at(buf,w,h,font,x,baseline,s,color,&[],0,FOOTER_SIZE);
}
pub(super) fn footer_rule(buf: &mut [u32], w: usize, h: usize, font: &ScaledFont) {
    let top = h.saturating_sub((34.0 * font.scale).round() as usize);
    if top < h { buf[top*w..(top+1)*w].fill(0x414449); }
}
pub(super) fn footer_positions(font: &ScaledFont, items: &[(String,String)]) -> Vec<std::ops::Range<usize>> {
    let mut x = (20.0 * font.scale).round() as usize;
    let gap = small_width(font, "  |  ");
    items.iter().map(|(key,action)| {
        let start = x;
        let width = small_width(font,key) + small_width(font,action);
        x += width + gap;
        start..start+width
    }).collect()
}
// Keep the quit hint visible even on narrow windows or beside a picker button.
pub(super) fn with_quit_hint(mut items: Vec<(String,String)>, w: usize, font: &ScaledFont) -> Vec<(String,String)> {
    items.push(("Ctrl+Q".into(), " quit".into()));
    let right = w.saturating_sub((20.0 * font.scale).round() as usize);
    if footer_positions(font,&items).last().is_some_and(|area| area.end > right) {
        let quit = items.pop().unwrap();
        items.insert(0, quit);
    }
    items
}
pub(super) fn footer_hints(buf: &mut [u32], w: usize, h: usize, font: &ScaledFont, items: &[(String,String)]) {
    footer_rule(buf,w,h,font);
    let baseline = h.saturating_sub((12.0 * font.scale).round() as usize);
    let positions = footer_positions(font, items);
    for (i, ((key, action), area)) in items.iter().zip(positions).enumerate() {
        small_text(buf,w,h,font,area.start,baseline,key,0xefc36b);
        small_text(buf,w,h,font,area.start+small_width(font,key),baseline,action,0xb0b4ba);
        if i+1 < items.len() { small_text(buf,w,h,font,area.end,baseline,"  |  ",0x696d73); }
    }
}

// Shared password eye: the same hit area and icon at every DPI.
pub(super) fn password_eye_hit(mouse:(f64,f64),width:f64,scale:f64,center_y:f64)->bool {
    scale>0.0 && (20.0..56.0).contains(&((width-mouse.0)/scale))
        && (center_y-17.0..center_y+17.0).contains(&(mouse.1/scale))
}
pub(super) fn password_eye(buf:&mut[u32],w:usize,h:usize,font:&ScaledFont,center_y:f32,visible:bool,bg:u32) {
    let px=|n:f32|(n*font.scale).round() as usize;
    for y in px(center_y-17.0).min(h)..px(center_y+17.0).min(h) {
        for x in w.saturating_sub(px(56.0))..w.saturating_sub(px(20.0)) {
            let dx=(w-x) as f32/font.scale-38.0;
            let dy=y as f32/font.scale-center_y;
            let edge=7.0*(1.0-(dx/12.0).powi(2));
            let ink=(dy.abs()-edge).abs()<1.0 || dx*dx+dy*dy<10.0
                || (!visible && (dx-dy).abs()<1.2 && dx.abs()<10.0);
            buf[y*w+x]=if ink {0xd0d3d6}else{bg};
        }
    }
}

pub(super) fn input_text(buf: &mut [u32], w: usize, h: usize, font: &ScaledFont, x: isize, baseline: usize, s: &str, clip: std::ops::Range<usize>) {
    row_clipped(buf,w,h,font,x,baseline,s,0xf0f0f0,&[],0,16.0,clip);
}
fn row_clipped(buf: &mut [u32], w: usize,h: usize,font: &ScaledFont, mut x: isize, baseline: usize,s: &str,normal:u32,ranges:&[std::ops::Range<usize>],prefix:usize,size:f32,clip:std::ops::Range<usize>) {
    for (index,c) in s.char_indices() {
        let color = if ranges.iter().any(|r| r.contains(&index)) {0xefc36b} else if index < prefix {0x9ca1a8} else {normal};
        if x < clip.start as isize {
            let m = font.font.metrics(c,size * font.scale);
            if x + m.xmin as isize + m.width as isize <= clip.start as isize {
                x += m.advance_width.round().max(0.0) as isize;
                continue;
            }
        }
        let (m,bitmap) = font.font.rasterize(c,size * font.scale);
        for yy in 0..m.height { for xx in 0..m.width {
            let px=x+m.xmin as isize+xx as isize;
            let py=baseline as isize-m.height as isize-m.ymin as isize+yy as isize;
            if px<clip.start as isize || py<0 || px>=clip.end as isize || py>=h as isize {continue;}
            let a=bitmap[yy*m.width+xx] as u32;
            let p=&mut buf[py as usize*w+px as usize];
            let mut out=0;
            for shift in [0,8,16] {out |= ((((color>>shift)&255)*a+((*p>>shift)&255)*(255-a))/255)<<shift;}
            *p=out;
        }}
        x+=m.advance_width.round().max(0.0) as isize;
        if x>=clip.end as isize {break;}
    }
}
