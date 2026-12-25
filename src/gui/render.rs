use fontdue::Font;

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
