//! Software-rendered desktop picker.
use std::{io, path::PathBuf, rc::Rc, num::NonZeroU32};
use winit::{application::ApplicationHandler, event::{WindowEvent, ElementState, MouseButton, MouseScrollDelta}, event_loop::{ActiveEventLoop, EventLoop}, keyboard::{Key, NamedKey}, window::{Window, WindowId}};
use fontdue::{Font, FontSettings};

struct Picker {
    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    font: Font,
    root: Option<PathBuf>,
    entries: Vec<String>,
    query: String,
    selected: usize,
    offset: usize,
    mouse: (f64, f64),
    error: String,
    passwords: bool,
}
impl Picker {
    fn load(&mut self) {
        self.passwords = true;
        self.query.clear(); self.selected = 0; self.offset = 0;
        self.entries.clear(); self.error.clear();
        match selio::pass::store_path().and_then(|root| Ok((selio::pass::entries(&root)?, root))) {
            Ok((entries, root)) => { self.entries = entries; self.root = Some(root); }
            Err(e) => self.error = e.to_string(),
        }
    }
    fn matches(&self) -> Vec<&str> {
        let mut rows: Vec<_> = self.entries.iter().filter_map(|s| selio::match_rank(&self.query, s, false).map(|r| (r,s.as_str()))).collect();
        rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| selio::natural_cmp(a.1, b.1))); rows.into_iter().map(|(_,s)| s).collect()
    }
    fn visible(&self) -> usize { self.window.as_ref().map(|w| (w.inner_size().height.saturating_sub(100)/26).max(1) as usize).unwrap_or(1) }
    fn adjust(&mut self) {
        self.selected = self.selected.min(self.matches().len().saturating_sub(1));
        if self.selected < self.offset { self.offset = self.selected; }
        if self.selected >= self.offset + self.visible() { self.offset = self.selected + 1 - self.visible(); }
    }
    fn activate(&mut self, el: &ActiveEventLoop) {
        let Some(entry) = self.matches().get(self.selected).map(|s| s.to_string()) else { return; };
        if !self.passwords { self.load(); return; }
        if let Some(root) = &self.root {
            match selio::pass::copy(root, &entry) { Ok(()) => el.exit(), Err(e) => self.error = e.to_string() }
        }
    }
    fn draw(&mut self) -> Result<(), String> {
        self.adjust();
        let window = self.window.as_ref().ok_or("No window")?;
        let size = window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return Ok(()); };
        let rows: Vec<String> = self.matches().into_iter().skip(self.offset).take(self.visible()).map(str::to_owned).collect();
        let count = self.matches().len();
        let surface = self.surface.as_mut().ok_or("No surface")?;
        surface.resize(w,h).map_err(|e| e.to_string())?;
        let mut buf = surface.buffer_mut().map_err(|e| e.to_string())?;
        let (w,h) = (w.get() as usize,h.get() as usize);
        buf.fill(0x202124);
        let font = &self.font;
        text(&mut buf,w,h,font,12,24,if self.passwords {"Passwords"} else {"Selio"},0xcccccc);
        text(&mut buf,w,h,font,12,52,&format!("Search: {}",self.query),0xffffff);
        for (i,row) in rows.iter().enumerate() {
            let y = 62+i*26;
            let selected = i+self.offset == self.selected;
            if selected { for line in y..(y+26).min(h) { buf[line*w..(line+1)*w].fill(0x41483d); } }
            text_highlight(&mut buf,w,h,font,12,y+19,row,0xdddddd,&selio::match_ranges(&self.query,row,false));
        }
        let footer = if self.error.is_empty() { format!("{count} results | Up/Down | Enter | Esc") } else { self.error.clone() };
        text(&mut buf,w,h,font,12,h.saturating_sub(12),&footer,0xaaaaaa);
        buf.present().map_err(|e| e.to_string())
    }
}
fn text(buf: &mut [u32], w: usize,h: usize,font: &Font, x: usize, baseline: usize,s: &str,color:u32) {
    text_highlight(buf,w,h,font,x,baseline,s,color,&[]);
}
fn text_highlight(buf: &mut [u32], w: usize,h: usize,font: &Font, mut x: usize, baseline: usize,s: &str,normal:u32,ranges:&[std::ops::Range<usize>]) {
    for (index,c) in s.char_indices() {
        let color = if ranges.iter().any(|r| r.contains(&index)) {0xffc34b} else {normal};
        let (m,bitmap) = font.rasterize(c,16.0);
        for yy in 0..m.height { for xx in 0..m.width {
            let px=x as isize+m.xmin as isize+xx as isize;
            let py=baseline as isize-m.height as isize-m.ymin as isize+yy as isize;
            if px<0 || py<0 || px>=w as isize || py>=h as isize {continue;}
            let a=bitmap[yy*m.width+xx] as u32;
            let p=&mut buf[py as usize*w+px as usize];
            let mut out=0;
            for shift in [0,8,16] {out |= ((((color>>shift)&255)*a+((*p>>shift)&255)*(255-a))/255)<<shift;}
            *p=out;
        }}
        x+=m.advance_width.round().max(0.0) as usize;
        if x>=w {break;}
    }
}
impl ApplicationHandler for Picker {
    fn resumed(&mut self, el:&ActiveEventLoop) {
        if self.window.is_some() {return;}
        let result = (|| -> Result<_,String> {
            let window=Rc::new(el.create_window(Window::default_attributes().with_title("Selio").with_inner_size(winit::dpi::LogicalSize::new(520,360))).map_err(|e|e.to_string())?);
            let context=softbuffer::Context::new(window.clone()).map_err(|e|e.to_string())?;
            let surface=softbuffer::Surface::new(&context,window.clone()).map_err(|e|e.to_string())?;
            Ok((window,surface))
        })();
        match result {Ok((window,surface))=>{window.request_redraw();self.window=Some(window);self.surface=Some(surface);},Err(e)=>{eprintln!("{e}");el.exit();}}
    }
    fn window_event(&mut self,el:&ActiveEventLoop,_:WindowId,event:WindowEvent) {
        match event {
            WindowEvent::CloseRequested=>el.exit(),
            WindowEvent::RedrawRequested=>{if let Err(e)=self.draw(){eprintln!("{e}");el.exit();}return;},
            WindowEvent::KeyboardInput{event,..} if event.state==ElementState::Pressed=>{
                match event.logical_key {
                    Key::Named(NamedKey::Escape)=>el.exit(),
                    Key::Named(NamedKey::Enter)=>self.activate(el),
                    Key::Named(NamedKey::ArrowUp)=>self.selected=self.selected.saturating_sub(1),
                    Key::Named(NamedKey::ArrowDown)=>self.selected=self.selected.saturating_add(1),
                    Key::Named(NamedKey::Backspace)=>{self.query.pop();self.selected=0;self.offset=0;},
                    _=>{if let Some(s)=event.text {if !s.chars().any(char::is_control){self.query.push_str(&s);self.selected=0;self.offset=0;}}}
                }
            },
            WindowEvent::CursorMoved{position,..}=>self.mouse=(position.x,position.y),
            WindowEvent::MouseInput{state:ElementState::Pressed,button:MouseButton::Left,..}=>{
                if self.mouse.1>=62.0 {let row=((self.mouse.1-62.0)/26.0) as usize; if row<self.visible() && row+self.offset<self.matches().len(){self.selected=row+self.offset;self.activate(el);}}
            },
            WindowEvent::MouseWheel{delta,..}=>{let y=match delta{MouseScrollDelta::LineDelta(_,y)=>y as f64,MouseScrollDelta::PixelDelta(p)=>p.y/26.0};if y>0.0{self.selected=self.selected.saturating_sub(y.ceil() as usize);}else{self.selected=self.selected.saturating_add((-y).ceil() as usize);}},
            _=>{}
        }
        if let Some(w)=&self.window {w.request_redraw();}
    }
}
pub fn open(passwords:bool)->io::Result<()> {
    let paths=["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf","/usr/share/fonts/TTF/DejaVuSans.ttf","/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf","C:/Windows/Fonts/segoeui.ttf"];
    let bytes=std::env::var_os("SELIO_FONT").and_then(|p|std::fs::read(p).ok()).or_else(||paths.iter().find_map(|p|std::fs::read(p).ok())).ok_or_else(||io::Error::other("Set SELIO_FONT to a local TrueType font"))?;
    let font=Font::from_bytes(bytes,FontSettings::default()).map_err(io::Error::other)?;
    let mut picker=Picker{window:None,surface:None,font,root:None,entries:vec!["Passwords".into()],query:String::new(),selected:0,offset:0,mouse:(0.0,0.0),error:String::new(),passwords:false};
    if passwords {picker.load();}
    EventLoop::new().map_err(|e|io::Error::other(e.to_string()))?.run_app(&mut picker).map_err(|e|io::Error::other(e.to_string()))
}
