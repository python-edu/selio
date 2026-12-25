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
