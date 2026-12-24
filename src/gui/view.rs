//! Picker presentation.
use super::{Page, Picker, ROW_TOP, render::*, SettingsPage::*};
use std::{io, num::NonZeroU32};

impl Picker {
    pub(super) fn draw(&mut self) -> Result<(), String> {
        self.adjust();
        let window = self.window.as_ref().ok_or("No window")?;
        let size = window.inner_size();
        let scale = window.scale_factor() * self.gui_scale;
        let px = |n: usize| (n as f64 * scale).round() as usize;
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return Ok(()); };
        let rows: Vec<String> = self.cached.iter().skip(self.offset).take(self.visible()).cloned().collect();
        let count = if self.page == Page::Files { self.count } else { self.cached.len() };
        let values: std::collections::HashMap<String, String> = if self.page == Page::Settings(Root) {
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
            let current = match self.page {
                Page::Settings(Editor) => selio::config::editor().ok().and_then(|args| if args.is_empty() { Some(self.default_editor.clone()) } else { shlex::try_join(args.iter().map(String::as_str)).ok() }),
                Page::Settings(HiddenFiles | HiddenDirectories) => selio::config::hidden(if self.page == Page::Settings(HiddenFiles) { "hidden_files" } else { "hidden_directories" }).ok().map(|v| if v { "Yes" } else { "No" }.to_owned()),
                Page::Settings(UseExclusions) => selio::config::use_exclusions().ok().map(|v| if v { "Yes" } else { "No" }.to_owned()),
                Page::Settings(PasswordManager) => selio::config::password_manager().ok(),
                _ => None,
            };
            current.into_iter().map(|key| (key, "Current".to_owned())).collect()
        };
        let busy = self.busy();
        let surface = self.surface.as_mut().ok_or("No surface")?;
        surface.resize(w,h).map_err(|e| e.to_string())?;
        let mut buf = surface.buffer_mut().map_err(|e| e.to_string())?;
        let (w,h) = (w.get() as usize,h.get() as usize);
        buf.fill(0x202124);
        let font = ScaledFont { font: &self.font, scale: scale as f32 };
        let font = &font;
        #[cfg(feature = "password-edit")]
        if let Some(field) = &self.field {
            field.draw(&mut buf, w, h, font, &self.error);
            return buf.present().map_err(|e| e.to_string());
        }
        let drive_button = cfg!(windows) && self.page == Page::Files && !self.help;
        let hint = if self.help { "F1: Close help" } else { "F1: Help" };
        let hint_x = w.saturating_sub(text_width(font, hint) + px(if drive_button { 68 } else { 20 }));
        if self.help {
            header_text(&mut buf,w,h,font,px(20),"Help",0xc5ad78);
            text(&mut buf,w,h,font,hint_x,px(31),hint,0xaaaaaa);
            if h >= px(48) { buf[px(46)*w..px(48)*w].fill(0x494c50); }
            let mut lines = vec![("Up / Down", "Select result"), ("Backspace / Delete", "Erase last character"), ("Typing", "Search / enter text"), ("Esc", "Back / close"), ("Ctrl+Q", "Quit Selio"), ("F1", "Toggle help")];
            if self.page == Page::Files {
                lines.extend([("Enter", "Open file / enter directory"), ("Alt+Enter", "Open with system application"), ("Alt+Up", "Parent directory"), ("Ctrl+C", "Copy full path and close"), ("F / D", "File / directory"), ("L / !", "Symbolic link / broken link")]);
                #[cfg(windows)]
                lines.push(("Ctrl+D / drive icon", "Choose drive"));
            } else if self.page == Page::Settings(ManualEditor) {
                lines.extend([("Ctrl+V", "Paste editor path"), ("Tab", "Complete editor path"), ("Enter", "Save editor")]);
            } else if self.page == Page::Passwords {
                lines.push(("Enter", "Copy password and close"));
            } else if self.page != Page::Settings(CurrentExclusions) {
                lines.push(("Enter", "Select / confirm"));
            }
            lines.extend([("Mouse wheel", "Move selection"), ("Left click", if self.page == Page::Settings(CurrentExclusions) { "Select directory name" } else { "Activate result" })]);
            let column = lines.iter().map(|(key,_)| text_width(font,key)).max().unwrap_or(0) + px(36);
            for (i,(key,description)) in lines.iter().enumerate() {
                let y = px(52)+i*px(24);
                if i%2 == 0 { for line in y..(y+px(24)).min(h) { buf[line*w..(line+1)*w].fill(0x292b2e); } }
                text(&mut buf,w,h,font,px(20),y+px(18),key,0xefc36b);
                text(&mut buf,w,h,font,column,y+px(18),description,0xdddddd);
            }
            text(&mut buf,w,h,font,px(20),h.saturating_sub(px(12)),"F1 / Esc: Close help",0xaaaaaa);
            return buf.present().map_err(|e| e.to_string());
        }
        let scope = self.file_root.as_ref().map(|p| format!("Scope: {}", p.display())).unwrap_or_default();
        #[cfg(feature = "password-edit")]
        let manage_heading = self.management.heading();
        let heading = if self.page == Page::Files {&scope} else if self.page == Page::Passwords {"Passwords"} else {match self.page {#[cfg(windows)] Page::Drives => "Files / Drives",#[cfg(feature = "password-edit")] Page::Manage => &manage_heading,Page::Settings(Root) =>"Set",Page::Settings(Editor) =>"Set / Editor",Page::Settings(ManualEditor) =>"Set / Editor / Manual",Page::Settings(HiddenFiles) =>"Set / Hidden files",Page::Settings(HiddenDirectories) =>"Set / Hidden directories",Page::Settings(Exclusions) =>"Set / Excluded directories",Page::Settings(AddExclusion) =>"Set / Exclusions / Add",Page::Settings(RemoveExclusion) =>"Set / Exclusions / Remove",Page::Settings(UseExclusions) =>"Set / Use exclusions",Page::Settings(CurrentExclusions) =>"Set / Current exclusions",Page::Settings(PasswordManager) =>"Set / Password manager",Page::Settings(RestoreDefaults) =>"Set / Restore all defaults",_=>"Selio"}};
        let split = if self.page == Page::Files { heading.find(": ").map(|i| i+2) } else { heading.rfind(" / ").map(|i| i+3) };
        if let Some(i) = split {
            header_text(&mut buf,w,h,font,px(20),&heading[..i],0xa0a4aa);
            header_text(&mut buf,w,h,font,px(20)+text_width_at(font,&heading[..i],19.0),&heading[i..],0xc5ad78);
        } else { header_text(&mut buf,w,h,font,px(20),heading,0xc5ad78); }
        for y in 0..px(46).min(h) { buf[y*w+hint_x.saturating_sub(px(8))..(y+1)*w].fill(0x202124); }
        text(&mut buf,w,h,font,hint_x,px(31),hint,0xaaaaaa);
        #[cfg(windows)]
        if drive_button {
            let (xs, ys) = super::drive_button_bounds(w, scale);
            // Draw a drive with an outlined case and two indicator lights.
            for y in ys.clone().take_while(|&y| y < h) {
                for x in xs.clone() {
                    let dx = (x - xs.start) as f64 / scale;
                    let dy = (y - ys.start) as f64 / scale;
                    let left = if dy < 16.0 { 12.0 - (dy - 8.0) * 0.5 } else { 8.0 };
                    let edge = (8.0..=24.0).contains(&dy)
                        && ((dx-left).abs() <= 0.9 || (dx-(36.0-left)).abs() <= 0.9);
                    let top = (dy-8.0).abs() <= 0.9 && (12.0..=24.0).contains(&dx);
                    let line = ((dy-16.0).abs() <= 0.9 || (dy-24.0).abs() <= 0.9)
                        && (8.0..=28.0).contains(&dx);
                    let lights = (dy-20.0).abs() <= 1.0
                        && ((dx-21.0).abs() <= 1.0 || (dx-25.0).abs() <= 1.0);
                    buf[y*w+x] = if edge || top || line || lights { 0xd0d3d6 } else { 0x2b2e33 };
                }
            }
        }
        if h >= px(48) { buf[px(46)*w..px(48)*w].fill(0x494c50); }
        if w > px(40) { for y in px(52)..px(80).min(h) { buf[y*w+px(20)..(y+1)*w-px(20)].fill(0x2b2e33); } }
        let prompt = if self.page == Page::Settings(ManualEditor) {"Command: "} else if self.page == Page::Settings(AddExclusion) {"Name: "} else {"Search: "};
        text(&mut buf,w,h,font,px(28),px(72),prompt,0xa0a4aa);
        let query_x = px(28) + text_width(font,prompt);
        let mut query = self.query.as_str();
        if self.page == Page::Settings(ManualEditor) {
            // Keep the end of long paths visible while typing or completing.
            let limit = w.saturating_sub(query_x + px(28));
            let mut width = text_width(font, query);
            while width > limit {
                let Some(c) = query.chars().next() else { break; };
                width = width.saturating_sub(font.font.metrics(c, 16.0 * font.scale).advance_width.round().max(0.0) as usize);
                query = &query[c.len_utf8()..];
            }
        }
        text(&mut buf,w,h,font,query_x,px(72),query,0xf0f0f0);
        let caret = query_x.saturating_add(text_width(font,query));
        if self.focused && caret < w.saturating_sub(px(20)) { for y in px(57)..px(74).min(h) { buf[y*w+caret] = 0xefc36b; } }
        let value_x = if values.is_empty() { 0 } else {
            px(28) + self.entries.iter().map(|key| text_width(font,key)).max().unwrap_or(0) + px(24)
        };
        for (i,row) in rows.iter().enumerate() {
            let y = px(ROW_TOP)+i*px(26);
            let selected = i+self.offset == self.selected;
            if selected { for line in y..(y+px(26)).min(h) { if w > px(40) { buf[line*w+px(20)..(line+1)*w-px(20)].fill(0x465747); } } }
            let destructive = (self.page == Page::Settings(Root) && row == "Restore all defaults") || (self.page == Page::Settings(RestoreDefaults) && row == "Confirm restore all defaults");
            #[cfg(feature = "password-edit")]
            let missing = self.page == Page::Manage && self.management.missing(row);
            #[cfg(not(feature = "password-edit"))]
            let missing = false;
            let settings_entry = self.page == Page::Menu && row == "Set";
            let ranges = if destructive || missing || settings_entry { Vec::new() } else { selio::match_ranges(&self.query,row,false) };
            let prefix = if self.page == Page::Files || self.page == Page::Passwords { row.rfind(['/', '\\']).map_or(0, |i| i+1) } else { 0 };
            if self.page == Page::Files {
                use selio::files::EntryKind::*;
                if let Some((_, kind)) = self.file_rows.get(i + self.offset) {
                    let (marker, color) = match kind { File => ("F", 0x9acb8b), Directory => ("D", 0x92b5d5), Link => ("L", 0xb69bcf), BrokenLink => ("!", 0xdf8b80) };
                    text(&mut buf,w,h,font,px(28),y+px(19),marker,color);
                }
            }
            text_row(&mut buf,w,h,font,if self.page == Page::Files {px(52)} else if self.page == Page::Settings(CurrentExclusions) {px(20) + text_width(font, "00000000")} else {px(28)},y+px(19),row,if destructive {0xf0a050} else if settings_entry {0xdf8b80} else if missing {0x85888c} else {0xe2e4e6},&ranges,prefix);
            if let Some(value) = values.get(row.as_str()) { text(&mut buf,w,h,font,value_x,y+px(19),value,if self.page == Page::Settings(Root) {0xaaaaaa} else {0x9acb8b}); }
        }
        let footer = if self.error.is_empty() && self.page == Page::Settings(ManualEditor) { "Ctrl+V: Paste | Tab: Complete | Enter: Save | Esc".into() } else if self.error.is_empty() { if busy { format!("{count} results | Scanning...") } else { format!("{count} results (showing {}) | Enter | Esc", self.cached.len()) } } else { self.error.clone() };
        let footer_top = h.saturating_sub(px(34));
        if footer_top < h { buf[footer_top*w..(footer_top+1)*w].fill(0x414449); }
        text(&mut buf,w,h,font,px(20),h.saturating_sub(px(12)),&footer,if self.error.is_empty() {0xb0b4ba} else {0xefc36b});
        buf.present().map_err(|e| e.to_string())
    }
}
