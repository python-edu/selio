//! Picker presentation.
use super::{Page, Picker, ROW_TOP, render::*, SettingsPage::*};
use std::{io, num::NonZeroU32};

// Only data lists have a useful count; menus and input screens show actions.
fn footer_text(page: Page, count: usize, cached: usize, busy: bool, exclusions: Option<&str>) -> String {
    match page {
        Page::Files if busy => format!("{count} results | Scanning... | Esc"),
        Page::Files if count > cached => format!("{count} results (showing {cached}) | Enter | Esc"),
        Page::Files => format!("{count} results | Enter | Esc"),
        Page::Passwords if busy => "Loading passwords... | Esc".into(),
        Page::Passwords if count > cached => format!("{count} results (showing {cached}) | Enter | Esc"),
        Page::Passwords => format!("{count} results | Enter | Esc"),
        #[cfg(feature = "password-edit")]
        Page::Manage if busy => "Loading passwords... | Esc".into(),
        #[cfg(feature = "password-edit")]
        Page::Manage => format!("{count} matches | Enter | Esc"),
        Page::Drives => format!("{count} locations | Enter | Esc"),
        Page::Settings(Exclusions) => format!("{} | Esc", exclusions.unwrap_or_default()),
        Page::Settings(CurrentExclusions) => format!("{count} matching names | {} | Esc", exclusions.unwrap_or_default()),
        Page::Settings(RemoveExclusion) => format!("{count} matching names | Enter | Esc"),
        Page::Settings(AddExclusion) => "Enter: Add | Esc".into(),
        Page::Settings(ManualEditor) => "Ctrl+V: Paste | Tab: Complete | Enter: Open / Save | Esc".into(),
        _ => "Enter | Esc".into(),
    }
}

impl Picker {
    pub(super) fn draw(&mut self) -> Result<(), String> {
        self.adjust();
        let window = self.window.as_ref().ok_or("No window")?;
        let size = window.inner_size();
        let scale = window.scale_factor() * self.gui_scale;
        let px = |n: usize| (n as f64 * scale).round() as usize;
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return Ok(()); };
        let rows: Vec<String> = self.cached.iter().skip(self.offset).take(self.visible()).cloned().collect();
        let count = if matches!(self.page, Page::Files | Page::Passwords) { self.count } else { self.cached.len() };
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
        #[cfg(feature = "password-edit")]
        let delete_hint = self.can_delete() && self.error.is_empty();
        let surface = self.surface.as_mut().ok_or("No surface")?;
        surface.resize(w,h).map_err(|e| e.to_string())?;
        let mut buf = surface.buffer_mut().map_err(|e| e.to_string())?;
        let (w,h) = (w.get() as usize,h.get() as usize);
        buf.fill(0x202124);
        let font = ScaledFont { font: &self.font, scale: scale as f32 };
        let font = &font;
        if let Some(dialog) = &self.updater {
            dialog.draw(&mut buf,w,h,font);
            window_border(&mut buf,w,h);
            return buf.present().map_err(|e| e.to_string());
        }
        #[cfg(feature = "password-edit")]
        if let Some(field) = &mut self.field {
            field.draw(&mut buf, w, h, font, &self.error, self.focused);
            window_border(&mut buf,w,h);
            return buf.present().map_err(|e| e.to_string());
        }
        #[cfg(feature = "password-edit")]
        if let Some(dialog) = &self.deletion {
            dialog.draw(&mut buf,w,h,font);
            window_border(&mut buf,w,h);
            return buf.present().map_err(|e| e.to_string());
        }
        let drive_button = self.page == Page::Files && !self.help;
        let hint = if self.help { "F1: Close help" } else { "F1: Help" };
        let hint_x = w.saturating_sub(text_width(font, hint) + px(if drive_button { 54 } else { 20 }));
        if self.help {
            header_text(&mut buf,w,h,font,px(20),"Help",0xc5ad78);
            text(&mut buf,w,h,font,hint_x,px(31),hint,0xaaaaaa);
            if h >= px(48) { buf[px(46)*w..px(48)*w].fill(0x494c50); }
            let mut lines = vec![("Up / Down", "Select result"), ("Backspace / Delete", "Delete text"), ("Left / Right, Home / End", "Move text cursor"), ("Shift / mouse drag", "Select text"), ("Ctrl+A / C / X / V", "Select all / copy / cut / paste"), ("Typing", "Search / enter text"), ("Esc", "Back / close"), ("Ctrl+Q", "Quit Selio"), ("F1", "Toggle help")];
            if self.page == Page::Files {
                lines.extend([("Enter", "Open file / enter directory"), ("Alt+Enter", "Open with system application"), ("Alt+Up", "Parent directory"), ("Ctrl+C (no selection)", "Copy full path and close"), ("F / D / L / !", "File / directory / link / broken")]);

                lines.push(("Ctrl+D / drive icon", "Choose location"));
            } else if self.page == Page::Settings(ManualEditor) {
                lines.extend([("Tab / Shift+Tab", "Next / previous path"), ("Enter", "Open directory / save editor")]);
            } else if self.page == Page::Passwords {
                lines.push(("Enter", "Copy password and close"));
                #[cfg(feature = "password-edit")]
                lines.push(("Ctrl+Del", "Delete selected entry (confirm)"));
            } else if self.page != Page::Settings(CurrentExclusions) {
                lines.push(("Enter", "Select / confirm"));
            }
            lines.extend([("Mouse wheel", "Move selection"), ("Left click", if self.page == Page::Settings(CurrentExclusions) { "Select directory name" } else { "Activate result" })]);
            let column = lines.iter().map(|(key,_)| text_width(font,key)).max().unwrap_or(0) + px(36);
            let step = px(24).min(h.saturating_sub(px(72))/lines.len()).max(px(16).max(1));
            for (i,(key,description)) in lines.iter().enumerate() {
                let y = px(52)+i*step;
                if y+step > h.saturating_sub(px(18)) { break; }
                if i%2 == 0 { for line in y..(y+step).min(h) { buf[line*w..(line+1)*w].fill(0x292b2e); } }
                let baseline = y+step.saturating_sub(px(3));
                text(&mut buf,w,h,font,px(20),baseline,key,0xefc36b);
                text(&mut buf,w,h,font,column,baseline,description,0xdddddd);
            }
            text(&mut buf,w,h,font,px(20),h.saturating_sub(px(12)),"F1 / Esc: Close help",0xaaaaaa);
            window_border(&mut buf,w,h);
            return buf.present().map_err(|e| e.to_string());
        }
        let scope = self.file_root.as_ref().map(|p| format!("Scope: {}", p.display())).unwrap_or_default();
        #[cfg(feature = "password-edit")]
        let manage_heading = self.management.heading();
        let heading = if self.page == Page::Files {&scope} else if self.page == Page::Passwords {"Passwords"} else {match self.page {Page::Drives => "Files / Locations",#[cfg(feature = "password-edit")] Page::Manage => &manage_heading,Page::Settings(Root) =>"Set",Page::Settings(Editor) =>"Set / Editor",Page::Settings(ManualEditor) =>"Set / Editor / Manual",Page::Settings(HiddenFiles) =>"Set / Hidden files",Page::Settings(HiddenDirectories) =>"Set / Hidden directories",Page::Settings(Exclusions) =>"Set / Excluded directories",Page::Settings(AddExclusion) =>"Set / Exclusions / Add",Page::Settings(RemoveExclusion) =>"Set / Exclusions / Remove",Page::Settings(UseExclusions) =>"Set / Use exclusions",Page::Settings(CurrentExclusions) =>"Set / Current exclusions",Page::Settings(PasswordManager) =>"Set / Password manager",Page::Settings(RestoreDefaults) =>"Set / Restore all defaults",_=>"Selio"}};
        let split = if self.page == Page::Files { heading.find(": ").map(|i| i+2) } else { heading.rfind(" / ").map(|i| i+3) };
        if let Some(i) = split {
            header_text(&mut buf,w,h,font,px(20),&heading[..i],0xa0a4aa);
            header_text(&mut buf,w,h,font,px(20)+text_width_at(font,&heading[..i],19.0),&heading[i..],0xc5ad78);
        } else { header_text(&mut buf,w,h,font,px(20),heading,0xc5ad78); }
        for y in 0..px(46).min(h) { buf[y*w+hint_x.saturating_sub(px(8))..(y+1)*w].fill(0x202124); }
        text(&mut buf,w,h,font,hint_x,px(31),hint,0xaaaaaa);

        if drive_button {
            let (xs, ys) = super::drive_button_bounds(w, scale);
            // Small anti-aliased drive outline; no filled button background.
            let outline = [(-7.0, -1.0), (-4.0, -5.0), (4.0, -5.0), (7.0, -1.0),
                (7.0, 4.0), (6.0, 5.0), (-6.0, 5.0), (-7.0, 4.0), (-7.0, -1.0)];
            let cx = (xs.start + xs.end) as f64 / 2.0;
            let cy = (ys.start + ys.end) as f64 / 2.0;
            for y in ys.clone().take_while(|&y| y < h) {
                for x in xs.clone() {
                    let dx = (x as f64 + 0.5 - cx) / scale;
                    let dy = (y as f64 + 0.5 - cy) / scale;
                    let distance = |(ax, ay): (f64, f64), (bx, by): (f64, f64)| {
                        let (vx, vy) = (bx - ax, by - ay);
                        let t = (((dx - ax)*vx + (dy - ay)*vy) / (vx*vx + vy*vy)).clamp(0.0, 1.0);
                        (dx - ax - t*vx).hypot(dy - ay - t*vy)
                    };
                    let d = outline.windows(2).map(|p| distance(p[0], p[1]))
                        .fold(distance((-7.0, -1.0), (7.0, -1.0)), f64::min)
                        .min((dx - 4.0).hypot(dy - 2.0));
                    let alpha = ((0.65 - d)*scale + 0.5).clamp(0.0, 1.0);
                    if alpha > 0.0 {
                        let pixel = &mut buf[y*w+x];
                        let mut color = 0;
                        for shift in [0, 8, 16] {
                            let old = ((*pixel >> shift) & 255) as f64;
                            let ink = ((0xa0a4aa_u32 >> shift) & 255) as f64;
                            color |= ((old + (ink - old)*alpha).round() as u32) << shift;
                        }
                        *pixel = color;
                    }
                }
            }
        }
        if h >= px(48) { buf[px(46)*w..px(48)*w].fill(0x494c50); }
        if w > px(40) { for y in px(52)..px(80).min(h) { buf[y*w+px(20)..(y+1)*w-px(20)].fill(0x2b2e33); } }
        let prompt = Self::query_prompt(self.page);
        text(&mut buf,w,h,font,px(28),px(72),prompt,0xa0a4aa);
        let area = Self::query_area(self.page, font, w);
        self.query.draw(&mut buf,w,h,font,area,false,self.focused);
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
            let ranges = if destructive || missing || settings_entry { Vec::new() } else if matches!(self.page, Page::Files | Page::Passwords) {
                self.compiled_search.as_ref().and_then(|q| q.match_ranges(row)).unwrap_or_default()
            } else { selio::match_ranges(&self.query,row,false) };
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
        let exclusion_status = if matches!(self.page, Page::Settings(Exclusions | CurrentExclusions)) {
            Some(match selio::config::use_exclusions() {
                Ok(true) => ("Exclusions: enabled", 0x9acb8b),
                Ok(false) => ("Exclusions: disabled", 0xefc36b),
                Err(_) => ("Exclusion setting could not be read", 0xefc36b),
            })
        } else { None };
        let footer = if !self.error.is_empty() { self.error.clone() }
        else { footer_text(self.page, count, self.cached.len(), busy, exclusion_status.map(|(status, _)| status)) };
        let footer_top = h.saturating_sub(px(34));
        if footer_top < h { buf[footer_top*w..(footer_top+1)*w].fill(0x414449); }
        let baseline = h.saturating_sub(px(12));
        let color = if self.error.is_empty() || self.editor_completion.is_some() {0xb0b4ba} else {0xefc36b};
        if let Some((status, status_color)) = exclusion_status.filter(|_| self.error.is_empty()) {
            if let Some((before, after)) = footer.split_once(status) {
                let x = px(20);
                text(&mut buf,w,h,font,x,baseline,before,color);
                let x = x + text_width(font,before);
                text(&mut buf,w,h,font,x,baseline,status,status_color);
                text(&mut buf,w,h,font,x+text_width(font,status),baseline,after,color);
            } else { text(&mut buf,w,h,font,px(20),baseline,&footer,color); }
        } else { text(&mut buf,w,h,font,px(20),baseline,&footer,color); }
        #[cfg(feature = "password-edit")]
        if delete_hint {
            let x = super::delete::hint_x(w,font);
            text(&mut buf,w,h,font,x,baseline,super::delete::HINT,0x9acb8b);
        }
        window_border(&mut buf,w,h);
        buf.present().map_err(|e| e.to_string())
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn footer_counts_only_data_lists() {
        let status = Some("Exclusions: enabled");
        for page in [Page::Menu, Page::Settings(Root), Page::Settings(Editor),
            Page::Settings(HiddenFiles), Page::Settings(HiddenDirectories),
            Page::Settings(UseExclusions), Page::Settings(PasswordManager), Page::Settings(RestoreDefaults)] {
            assert_eq!(footer_text(page, 5, 5, false, None), "Enter | Esc");
        }
        assert_eq!(footer_text(Page::Settings(Exclusions), 5, 5, false, status), "Exclusions: enabled | Esc");
        assert_eq!(footer_text(Page::Settings(CurrentExclusions), 13, 13, false, status), "13 matching names | Exclusions: enabled | Esc");
        assert_eq!(footer_text(Page::Settings(RemoveExclusion), 13, 13, false, None), "13 matching names | Enter | Esc");
        assert_eq!(footer_text(Page::Settings(AddExclusion), 0, 0, false, None), "Enter: Add | Esc");
        assert_eq!(footer_text(Page::Files, 4, 4, false, None), "4 results | Enter | Esc");
        assert_eq!(footer_text(Page::Files, 1500, 1000, false, None), "1500 results (showing 1000) | Enter | Esc");
        assert_eq!(footer_text(Page::Files, 4, 4, true, None), "4 results | Scanning... | Esc");
        assert_eq!(footer_text(Page::Passwords, 0, 0, true, None), "Loading passwords... | Esc");
        assert_eq!(footer_text(Page::Passwords, 4, 4, false, None), "4 results | Enter | Esc");
        assert_eq!(footer_text(Page::Drives, 2, 2, false, None), "2 locations | Enter | Esc");
        #[cfg(feature = "password-edit")]
        assert_eq!(footer_text(Page::Manage, 3, 3, false, None), "3 matches | Enter | Esc");
    }
}
