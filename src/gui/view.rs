//! Picker presentation.
use super::{Picker, ROW_TOP, render::*};
use std::{io, num::NonZeroU32};

impl Picker {
    pub(super) fn draw(&mut self) -> Result<(), String> {
        self.adjust();
        let window = self.window.as_ref().ok_or("No window")?;
        let size = window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return Ok(()); };
        let rows: Vec<String> = self.cached.iter().skip(self.offset).take(self.visible()).cloned().collect();
        let count = if self.files { self.count } else { self.cached.len() };
        let values: std::collections::HashMap<String, String> = if self.settings == 1 {
            let yes_no = |v: io::Result<bool>| v.map(|v| if v { "Yes" } else { "No" }.to_owned()).unwrap_or_else(|_| "Error".into());
            std::collections::HashMap::from([
                ("Editor", selio::config::editor().map(|args| if args.is_empty() { self.default_editor.clone() } else { shlex::try_join(args.iter().map(String::as_str)).unwrap_or_else(|_| "Invalid".into()) }).unwrap_or_else(|_| "Error".into())),
                ("Hidden files", yes_no(selio::config::hidden("hidden_files"))),
                ("Hidden directories", yes_no(selio::config::hidden("hidden_directories"))),
                ("Password manager", selio::pass::Manager::setting_label().unwrap_or_else(|_| "Error".into())),
                ("Use exclusions", yes_no(selio::config::use_exclusions())),
                ("Excluded directories", selio::config::exclusions().map(|v| v.len().to_string()).unwrap_or_else(|_| "Error".into())),
            ]).into_iter().map(|(key, value)| (key.to_owned(), value)).collect()
        } else {
            let current = match self.settings {
                2 => selio::config::editor().ok().and_then(|args| if args.is_empty() { Some(self.default_editor.clone()) } else { shlex::try_join(args.iter().map(String::as_str)).ok() }),
                4 | 5 => selio::config::hidden(if self.settings == 4 { "hidden_files" } else { "hidden_directories" }).ok().map(|v| if v { "Yes" } else { "No" }.to_owned()),
                10 => selio::config::use_exclusions().ok().map(|v| if v { "Yes" } else { "No" }.to_owned()),
                12 => selio::config::password_manager().ok(),
                _ => None,
            };
            current.into_iter().map(|key| (key, "Current".to_owned())).collect()
        };
        let surface = self.surface.as_mut().ok_or("No surface")?;
        surface.resize(w,h).map_err(|e| e.to_string())?;
        let mut buf = surface.buffer_mut().map_err(|e| e.to_string())?;
        let (w,h) = (w.get() as usize,h.get() as usize);
        buf.fill(0x202124);
        let font = &self.font;
        let hint = if self.help { "F1: Close help" } else { "F1: Help" };
        let hint_x = w.saturating_sub(text_width(font, hint) + 20);
        if self.help {
            header_text(&mut buf,w,h,font,20,"Help",0xc5ad78);
            text(&mut buf,w,h,font,hint_x,31,hint,0xaaaaaa);
            if h >= 48 { buf[46*w..48*w].fill(0x494c50); }
            let mut lines = vec![("Up / Down", "Select result"), ("Backspace / Delete", "Erase last character"), ("Typing", "Search / enter text"), ("Esc", "Back / close"), ("Ctrl+Q", "Quit Selio"), ("F1", "Toggle help")];
            if self.files {
                lines.extend([("Enter", "Open file / enter directory"), ("Alt+Enter", "Open with system application"), ("Alt+Up", "Parent directory"), ("Ctrl+C", "Copy full path and close"), ("F / D", "File / directory"), ("L / !", "Symbolic link / broken link")]);
            } else if self.passwords {
                lines.push(("Enter", "Copy password and close"));
            } else if self.settings != 11 {
                lines.push(("Enter", "Select / confirm"));
            }
            lines.extend([("Mouse wheel", "Move selection"), ("Left click", if self.settings == 11 { "Select directory name" } else { "Activate result" })]);
            let column = lines.iter().map(|(key,_)| text_width(font,key)).max().unwrap_or(0) + 36;
            for (i,(key,description)) in lines.iter().enumerate() {
                let y = 52+i*24;
                if i%2 == 0 { for line in y..(y+24).min(h) { buf[line*w..(line+1)*w].fill(0x292b2e); } }
                text(&mut buf,w,h,font,20,y+18,key,0xefc36b);
                text(&mut buf,w,h,font,column,y+18,description,0xdddddd);
            }
            text(&mut buf,w,h,font,20,h.saturating_sub(12),"F1 / Esc: Close help",0xaaaaaa);
            return buf.present().map_err(|e| e.to_string());
        }
        let scope = self.file_root.as_ref().map(|p| format!("Scope: {}", p.display())).unwrap_or_default();
        let heading = if self.files {&scope} else if self.passwords {"Passwords"} else {match self.settings {1=>"Set",2=>"Set / Editor",3=>"Set / Editor / Manual",4=>"Set / Hidden files",5=>"Set / Hidden directories",7=>"Set / Excluded directories",8=>"Set / Exclusions / Add",9=>"Set / Exclusions / Remove",10=>"Set / Use exclusions",11=>"Set / Current exclusions",12=>"Set / Password manager",13=>"Set / Restore all defaults",_=>"Selio"}};
        let split = if self.files { heading.find(": ").map(|i| i+2) } else { heading.rfind(" / ").map(|i| i+3) };
        if let Some(i) = split {
            header_text(&mut buf,w,h,font,20,&heading[..i],0xa0a4aa);
            header_text(&mut buf,w,h,font,20+text_width_at(font,&heading[..i],19.0),&heading[i..],0xc5ad78);
        } else { header_text(&mut buf,w,h,font,20,heading,0xc5ad78); }
        for y in 0..46.min(h) { buf[y*w+hint_x.saturating_sub(8)..(y+1)*w].fill(0x202124); }
        text(&mut buf,w,h,font,hint_x,31,hint,0xaaaaaa);
        if h >= 48 { buf[46*w..48*w].fill(0x494c50); }
        if w > 40 { for y in 52..80.min(h) { buf[y*w+20..(y+1)*w-20].fill(0x2b2e33); } }
        let prompt = if self.settings == 3 {"Command: "} else if self.settings == 8 {"Name: "} else {"Search: "};
        text(&mut buf,w,h,font,28,72,prompt,0xa0a4aa);
        let query_x = 28 + text_width(font,prompt);
        text(&mut buf,w,h,font,query_x,72,&self.query,0xf0f0f0);
        let caret = query_x.saturating_add(text_width(font,&self.query));
        if self.focused && caret < w.saturating_sub(20) { for y in 57..74.min(h) { buf[y*w+caret] = 0xefc36b; } }
        let value_x = if values.is_empty() { 0 } else {
            28 + self.entries.iter().map(|key| text_width(font,key)).max().unwrap_or(0) + 24
        };
        for (i,row) in rows.iter().enumerate() {
            let y = ROW_TOP+i*26;
            let selected = i+self.offset == self.selected;
            if selected { for line in y..(y+26).min(h) { if w > 40 { buf[line*w+20..(line+1)*w-20].fill(0x465747); } } }
            let destructive = (self.settings == 1 && row == "Restore all defaults") || (self.settings == 13 && row == "Confirm restore all defaults");
            let ranges = if destructive { Vec::new() } else { selio::match_ranges(&self.query,row,false) };
            let prefix = if self.files || self.passwords { row.rfind(['/', '\\']).map_or(0, |i| i+1) } else { 0 };
            if self.files {
                use selio::files::EntryKind::*;
                if let Some(kind) = self.file_kinds.get(row.as_str()) {
                    let (marker, color) = match kind { File => ("F", 0x9acb8b), Directory => ("D", 0x92b5d5), Link => ("L", 0xb69bcf), BrokenLink => ("!", 0xdf8b80) };
                    text(&mut buf,w,h,font,28,y+19,marker,color);
                }
            }
            text_row(&mut buf,w,h,font,if self.files {52} else if self.settings == 11 {20 + text_width(font, "00000000")} else {28},y+19,row,if destructive {0xf0a050} else {0xe2e4e6},&ranges,prefix);
            if let Some(value) = values.get(row.as_str()) { text(&mut buf,w,h,font,value_x,y+19,value,if self.settings == 1 {0xaaaaaa} else {0x9acb8b}); }
        }
        let footer = if self.error.is_empty() { if self.busy { format!("{count} results | Scanning...") } else { format!("{count} results (showing {}) | Enter | Esc", self.cached.len()) } } else { self.error.clone() };
        let footer_top = h.saturating_sub(34);
        if footer_top < h { buf[footer_top*w..(footer_top+1)*w].fill(0x414449); }
        text(&mut buf,w,h,font,20,h.saturating_sub(12),&footer,if self.error.is_empty() {0xb0b4ba} else {0xefc36b});
        buf.present().map_err(|e| e.to_string())
    }
}
