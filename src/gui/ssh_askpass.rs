//! Separate, short-lived native OpenSSH askpass helper.
//! The only successful output is the credential to the inherited SSH pipe.
use std::{io::{self, Write}, num::NonZeroU32, path::PathBuf, rc::Rc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH}};
use winit::{application::ApplicationHandler, event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, ModifiersState, NamedKey}, window::{Window, WindowId}};
use super::render;

const LIMIT: usize = 4096;
struct Secret(Vec<u8>);
impl Secret {
    fn new() -> Self { Self(Vec::with_capacity(LIMIT)) }
    fn append(&mut self, text: &str) {
        if self.0.len()+text.len()<=LIMIT && !text.chars().any(char::is_control) {
            self.0.extend_from_slice(text.as_bytes());
        }
    }
    fn erase_from(&mut self, start:usize) {
        for byte in &mut self.0[start..] {
            // SAFETY: the initialized byte is exclusively borrowed.
            unsafe { std::ptr::write_volatile(byte, 0); }
        }
        self.0.truncate(start);
    }
    fn backspace(&mut self) {
        if let Some(mut i)=self.0.len().checked_sub(1) {
            while i>0 && self.0[i]&0xc0==0x80 {i-=1;}
            self.erase_from(i);
        }
    }
    fn mask(&self) -> String {
        "•".repeat(self.0.iter().filter(|&&b| b&0xc0!=0x80).count().min(64))
    }
    // Borrow the existing secret only while painting; do not make a plaintext copy.
    fn plaintext(&self) -> &str {std::str::from_utf8(&self.0).unwrap_or("")}
    fn send(&self) -> io::Result<()> {
        let mut out=io::stdout().lock();
        out.write_all(&self.0)?;
        out.write_all(b"\n")?;
        out.flush()
    }
}
impl Drop for Secret {
    fn drop(&mut self) {self.erase_from(0);}
}
fn clean_prompt(prompt:&str)->String {
    prompt.chars().filter(|c| !c.is_control()).take(300).collect()
}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
enum PromptKind { KeyPassphrase, AccountPassword, Password, Other }
impl PromptKind {
    fn classify(prompt:&str)->Self {
        let prompt=prompt.trim().to_ascii_lowercase();
        if prompt.starts_with("enter passphrase for key ") {
            Self::KeyPassphrase
        } else if prompt.ends_with("'s password:") {
            Self::AccountPassword
        } else if prompt=="password:" || prompt.starts_with("password for ") {
            Self::Password
        } else {
            // Keyboard-interactive prompts can request a token or other
            // credential. Do not guess its type or change the SSH prompt.
            Self::Other
        }
    }
    fn title(self)->&'static str {
        match self {
            Self::KeyPassphrase=>"SSH key passphrase",
            Self::AccountPassword=>"SSH server account password",
            Self::Password=>"SSH password",
            Self::Other=>"SSH authentication",
        }
    }
    fn instruction(self)->&'static str {
        match self {
            Self::KeyPassphrase=>"Unlock the private SSH key on this computer.",
            Self::AccountPassword=>"Enter the password for the server account shown below.",
            Self::Password=>"Enter the password requested by the SSH server.",
            Self::Other=>"Enter the response requested by SSH:",
        }
    }
}
const EYE_Y:f32=163.0;
struct Prompt {
    guard:PathBuf, deadline:Instant, prompt:String, secret:Secret, accepted:bool,
    font:fontdue::Font, scale:f64, focused:bool, modifiers:ModifiersState,
    visible:bool, mouse:(f64,f64), center:Option<(i32,i32)>,
    window:Option<Rc<Window>>, surface:Option<softbuffer::Surface<Rc<Window>,Rc<Window>>>,
}
impl Prompt {
    fn alive(&self)->bool {Instant::now()<self.deadline && self.guard.is_file()}
    fn draw(&mut self)->io::Result<()> {
        let (Some(window),Some(surface))=(&self.window,&mut self.surface) else {return Ok(());};
        let size=window.inner_size();
        let (Some(width),Some(height))=(NonZeroU32::new(size.width),NonZeroU32::new(size.height)) else {return Ok(());};
        surface.resize(width,height).map_err(|e|io::Error::other(e.to_string()))?;
        let mut buf=surface.buffer_mut().map_err(|e|io::Error::other(e.to_string()))?;
        let (w,h)=(size.width as usize,size.height as usize);
        let font=render::ScaledFont{font:&self.font,scale:(window.scale_factor()*self.scale) as f32};
        let px=|n:f32|(n*font.scale).round() as usize;
        buf.fill(0x202124);
        let kind=PromptKind::classify(&self.prompt);
        render::header_text(&mut buf,w,h,&font,px(20.0),kind.title(),0xefc36b);
        render::small_text(&mut buf,w,h,&font,px(20.0),px(54.0),kind.instruction(),0xb0b4ba);
        let lines=super::view::wrap_audit_value(&font,&self.prompt,w.saturating_sub(px(40.0)));
        for (i,line) in lines.iter().take(3).enumerate() {
            render::text(&mut buf,w,h,&font,px(20.0),px(80.0+21.0*i as f32),line,0xe2e4e6);
        }
        let left=px(20.0).min(w);
        let right=w.saturating_sub(px(20.0)).max(left);
        let bg=0x292c30;
        for y in px(EYE_Y-17.0).min(h)..px(EYE_Y+17.0).min(h) {
            buf[y*w+left..y*w+right].fill(bg);
        }
        let mask;
        let shown=if self.visible {self.secret.plaintext()} else {
            mask=self.secret.mask();mask.as_str()
        };
        let clip=px(28.0).min(w)..w.saturating_sub(px(60.0));
        if clip.start<clip.end {
            let overflow=render::text_width(&font,shown).saturating_sub(clip.len());
            render::input_text(&mut buf,w,h,&font,clip.start as isize-overflow as isize,px(EYE_Y+6.0),shown,clip);
        }
        render::password_eye(&mut buf,w,h,&font,EYE_Y,self.visible,bg);
        render::footer_hints(&mut buf,w,h,&font,&[
            ("Enter".into()," authenticate".into()),
            ("F2".into(),if self.visible {" hide".into()}else{" show".into()}),
            ("Esc".into()," cancel".into()),
        ]);
        render::window_border(&mut buf,w,h);
        buf.present().map_err(|e|io::Error::other(e.to_string()))
    }
}
impl ApplicationHandler for Prompt {
    fn resumed(&mut self, el:&ActiveEventLoop) {
        if self.window.is_some() {return;}
        if !self.alive() {el.exit();return;}
        let result=(||->Result<_,String>{
            let attrs=Window::default_attributes().with_title("Selio — SSH authentication")
                .with_inner_size(winit::dpi::LogicalSize::new(660.0*self.scale,244.0*self.scale))
                .with_min_inner_size(winit::dpi::LogicalSize::new(560.0*self.scale,230.0*self.scale));
            #[cfg(target_os="linux")]
            let attrs={
                use winit::platform::x11::{WindowAttributesExtX11,WindowType};
                attrs.with_x11_window_type(vec![WindowType::Dialog])
            };
            let window=Rc::new(el.create_window(attrs).map_err(|e|e.to_string())?);
            // Windows and X11 allow positioning; Wayland leaves placement to
            // the compositor. Coordinates came from the parent Selio window.
            if let Some((x,y))=self.center {
                let size=window.outer_size();
                window.set_outer_position(winit::dpi::PhysicalPosition::new(
                    x.saturating_sub((size.width/2) as i32),y.saturating_sub((size.height/2) as i32)));
            }
            let context=softbuffer::Context::new(window.clone()).map_err(|e|e.to_string())?;
            let surface=softbuffer::Surface::new(&context,window.clone()).map_err(|e|e.to_string())?;
            Ok((window,surface))
        })();
        match result {
            Ok((window,surface))=>{window.request_redraw();self.window=Some(window);self.surface=Some(surface);}
            Err(_)=>el.exit(),
        }
    }
    fn about_to_wait(&mut self,el:&ActiveEventLoop) {
        if !self.alive() {el.exit();}
        else {el.set_control_flow(ControlFlow::WaitUntil(Instant::now()+Duration::from_millis(250)));}
    }
    fn window_event(&mut self,el:&ActiveEventLoop,_:WindowId,event:WindowEvent) {
        if !self.alive() {el.exit();return;}
        match event {
            WindowEvent::CloseRequested=>el.exit(),
            WindowEvent::Focused(focused)=>{
                self.focused=focused;
                if !focused {
                    self.modifiers=ModifiersState::empty();
                    // Never leave a revealed password on screen when switching apps.
                    self.visible=false;
                }
                if let Some(w)=&self.window {w.request_redraw();}
            },
            WindowEvent::CursorMoved{position,..}=>self.mouse=(position.x,position.y),
            WindowEvent::CursorLeft{..}=>self.mouse=(-1.0,-1.0),
            WindowEvent::MouseInput{state:ElementState::Pressed,button:MouseButton::Left,..} if self.focused=>{
                if let Some(w)=&self.window {
                    if render::password_eye_hit(self.mouse,f64::from(w.inner_size().width),w.scale_factor()*self.scale,f64::from(EYE_Y)) {
                        self.visible=!self.visible;
                        w.request_redraw();
                    }
                }
            },
            WindowEvent::ModifiersChanged(m)=>self.modifiers=m.state(),
            WindowEvent::RedrawRequested=>{if self.draw().is_err(){el.exit();}},
            WindowEvent::Resized(_)|WindowEvent::ScaleFactorChanged{..}=>{if let Some(w)=&self.window{w.request_redraw();}},
            WindowEvent::KeyboardInput{event,is_synthetic:false,..} if self.focused && event.state==ElementState::Pressed=>{
                let key=&event.logical_key;
                if super::quit_shortcut(key,self.modifiers,true) {el.exit();return;}
                if self.modifiers.is_empty() && *key==Key::Named(NamedKey::F2) {
                    if !event.repeat {
                        self.visible=!self.visible;
                        if let Some(w)=&self.window {w.request_redraw();}
                    }
                    return;
                }
                if self.modifiers.is_empty() && *key==Key::Named(NamedKey::Enter) && !event.repeat {
                    self.accepted=!self.secret.0.is_empty();
                    if self.accepted {el.exit();}
                    return;
                }
                if self.modifiers.is_empty() && *key==Key::Named(NamedKey::Backspace) {self.secret.backspace();}
                else if super::shortcuts::ctrl(key,self.modifiers,"a") {self.secret.erase_from(0);}
                else if let Some(text)=event.text.as_deref() {if super::accepts_text(self.modifiers,text){self.secret.append(text);}}
                if let Some(w)=&self.window{w.request_redraw();}
            }
            _=>{}
        }
    }
}
pub(crate) fn open(prompt:&str,guard:PathBuf,deadline:u64)->io::Result<()> {
    let now=SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?.as_secs();
    let remaining=deadline.saturating_sub(now).min(120);
    if remaining==0 || !guard.is_file(){return Err(io::Error::other("Authentication cancelled"));}
    // Bound the read and accept only two integer coordinates, no secret data.
    let center=(|| {
        use std::io::Read;
        let mut text=String::new();
        std::fs::File::open(&guard).ok()?.take(64).read_to_string(&mut text).ok()?;
        let mut fields=text.split_whitespace();
        let x=fields.next()?.parse().ok()?;
        let y=fields.next()?.parse().ok()?;
        if fields.next().is_some(){return None;}
        Some((x,y))
    })();
    let mut helper=Prompt{guard,deadline:Instant::now()+Duration::from_secs(remaining),prompt:clean_prompt(prompt),
        secret:Secret::new(),accepted:false,font:super::load_font()?,
        scale:selio::config::gui_scale().unwrap_or_else(|_|selio::config::default_gui_scale()),
        focused:false,modifiers:ModifiersState::empty(),visible:false,mouse:(-1.0,-1.0),center,window:None,surface:None};
    EventLoop::new().map_err(|e|io::Error::other(e.to_string()))?.run_app(&mut helper).map_err(|e|io::Error::other(e.to_string()))?;
    if helper.accepted && helper.alive(){helper.secret.send()}else{Err(io::Error::other("Authentication cancelled"))}
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn secret_editing_is_bounded_and_utf8_safe() {
        let mut secret=Secret::new();
        secret.append("aą");
        assert_eq!(secret.mask(),"••");
        assert_eq!(secret.plaintext(),"aą");
        secret.backspace();
        assert_eq!(secret.0.as_slice(),b"a");
        secret.append("\n");
        assert_eq!(secret.0.as_slice(),b"a");
        secret.erase_from(0);
        secret.append(&"x".repeat(LIMIT+1));
        assert!(secret.0.is_empty());
    }
    #[test]
    fn distinguishes_ssh_prompt_types_without_guessing() {
        assert_eq!(PromptKind::classify("Enter passphrase for key 'C:/Users/Test/.ssh/id_ed25519': "),PromptKind::KeyPassphrase);
        assert_eq!(PromptKind::classify("git@server.example's password: "),PromptKind::AccountPassword);
        assert_eq!(PromptKind::classify("Password:"),PromptKind::Password);
        assert_eq!(PromptKind::classify("Verification code:"),PromptKind::Other);
    }
    #[test]
    fn password_eye_hit_area_scales_with_dpi() {
        assert!(render::password_eye_hit((964.0,326.0),1040.0,2.0,f64::from(EYE_Y)));
        assert!(!render::password_eye_hit((800.0,326.0),1040.0,2.0,f64::from(EYE_Y)));
        assert!(!render::password_eye_hit((964.0,200.0),1040.0,2.0,f64::from(EYE_Y)));
    }
    #[test]
    fn prompt_is_bounded_and_has_no_control_chars() {
        assert_eq!(clean_prompt("a\n\x1bb"),"ab");
        assert_eq!(clean_prompt(&"a".repeat(500)).len(),300);
    }
}
