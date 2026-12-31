//! Picker presentation.
use super::{Page, Picker, ROW_TOP, render::*, SettingsPage::*};
use std::{io, num::NonZeroU32};
use unicode_segmentation::UnicodeSegmentation;

fn fit_column(font: &ScaledFont, value: &str, width: usize) -> String {
    if text_width(font, value) <= width { return value.to_owned(); }
    let ellipsis = text_width(font, "…");
    if ellipsis > width { return String::new(); }
    let mut result = String::new();
    let mut used = ellipsis;
    for grapheme in value.graphemes(true) {
        let next = text_width(font, grapheme);
        if used.saturating_add(next) > width { break; }
        used += next; result.push_str(grapheme);
    }
    result.push('…');
    result
}

// Only data lists have a useful count; menus and input screens show actions.
fn footer_text(page: Page, count: usize, cached: usize, busy: bool, exclusions: Option<&str>) -> String {
    match page {
        Page::Files if busy => format!("{count} results | Scanning... | Tab | Esc"),
        Page::Files if count > cached => format!("{count} results (showing {cached}) | Tab | Enter | Esc"),
        Page::Files => format!("{count} results | Tab | Enter | Esc"),
        Page::Applications if busy => "Loading applications... | Tab | Esc".into(),
        Page::Applications if count > cached => format!("{count} applications (showing {cached}) | Tab | Enter | Esc"),
        Page::Applications => format!("{count} applications | Tab | Enter | Esc"),
        Page::Windows if busy => "Loading windows... | Tab | Esc".into(),
        Page::Windows if count > cached => format!("{count} windows (showing {cached}) | Tab | Enter | Esc"),
        Page::Windows => format!("{count} windows | Tab | Enter | Esc"),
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

pub(super) fn text_help(multiline: bool) -> Vec<(String, &'static str)> {
    let mut rows = vec![
        ("Backspace / Delete".into(), "Delete text"),
        ("Left / Right, Home / End".into(), "Move text cursor"),
        ("Shift / mouse drag".into(), "Select text"),
        ("Ctrl+A / C / X / V".into(), "Select all / copy / cut / paste"),
        ("Typing".into(), "Enter text"),
    ];
    if multiline {
        rows.push(("Up / Down".into(), "Move between lines"));
        rows.push(("Ctrl+Home / End".into(), "Start / end of text"));
    }
    rows
}

impl Picker {
    pub(super) fn help_hint(&self) -> &'static str {
        if self.help { "F1: Close help" } else if self.shortcut_warning { "F1: Help (!)" } else { "F1: Help" }
    }

    fn help_lines(&self) -> Vec<(String, &'static str)> {
        let row = |key: &str, description: &'static str| (key.to_owned(), description);
        let mut lines = if let Some(dialog) = &self.updater {
            dialog.help_lines()
        } else { self.picker_help_lines() };
        #[cfg(feature = "password-edit")]
        if self.updater.is_none() {
            if let Some(dialog) = &self.deletion {
                lines = if dialog.running() { vec![row("—", "Deleting; cannot interrupt")] }
                    else { vec![row("Enter", "Confirm deletion (full entry must be visible)"), row("Esc", "Cancel deletion")] };
            } else if let Some(field) = &self.field { lines = field.help_lines(&self.shortcuts); }
        }
        // Quit is guarded by the active operation and is not a remappable action.
        lines.push(row("Ctrl+Q", "Quit / cancel when safe"));
        if self.shortcut_warning { lines.insert(0, row("Configuration", "Invalid shortcuts; defaults used")); }
        lines
    }

    fn picker_help_lines(&self) -> Vec<(String, &'static str)> {
        use super::Action;
        let row = |key: &str, description: &'static str| (key.to_owned(), description);
        if self.copy_result.is_some() { return vec![row("Esc", "Cancel password copy")]; }
        if self.application_launch.is_some() { return vec![row("—", "Waiting for system activation")]; }
        let mut lines = Vec::new();
        match self.page {
            Page::Files if self.pick.is_some() => {
                lines.push(row("Tab / Shift+Tab", "Files / Recent / Downloads / Network"));
                lines.push(row("Enter", if self.pick.as_ref().is_some_and(|p| p.clipboard) { "Copy files / enter directory" } else { "Confirm file selection / enter directory" }));
                lines.push(row("Ctrl+Enter", "Confirm selection from any row"));
                if self.pick.as_ref().is_some_and(|p| p.clipboard) { lines.push(row("Ctrl+V in target app", "Paste copied files or file paths")); }
                lines.push(row("Shift+Up / Down", "Extend / shrink range"));
                lines.push(row("Space (list) / Ctrl+Space", "Toggle file"));
                lines.push(row("Ctrl+click", "Toggle file"));
                lines.push(row("Click Search / type", "Edit search (spaces allowed)"));
                lines.push(row("Shift+click", "Select range"));
                lines.push((self.shortcuts.label(Action::Locations), "Choose location (or click path header)"));
                lines.push((self.shortcuts.label(Action::Parent), "Parent directory"));
            }
            Page::Files => {
                lines.push(row("Tab / Shift+Tab", "Files / Recent / Downloads / Network"));
                lines.push(row("Enter", "Open file / enter directory"));
                for (action, description) in [
                    (Action::Locations, "Choose location (or click path header)"),
                    (Action::Parent, "Parent directory"),
                    (Action::OpenSystem, "Open with system application"),
                    (Action::CopyPath, "Copy full path and close"),
                ] {
                    let mut key = self.shortcuts.label(action);
                    if action == Action::CopyPath && key == "Ctrl+C" { key.push_str(" (no selection)"); }
                    lines.push((key, description));
                }
                lines.push(row("F / D / L / !", "File / directory / link / broken"));
            }
            Page::Passwords => {
                lines.push(row("Enter", "Copy password and close"));
                #[cfg(feature = "password-edit")]
                lines.push((self.shortcuts.label(Action::DeletePassword), "Delete selected entry (confirm)"));
            }
            Page::Applications => { lines.push(row("Enter", "Launch application")); lines.push(row("Tab / header", "Switch to running windows")); },
            Page::Windows => { lines.push(row("Search", "Number = ID; text = application name")); lines.push(row("Enter", "Activate selected window")); lines.push(row("Tab / header", "Switch to installed applications")); },
            Page::Drives => lines.push(row("Enter", "Choose location")),
            Page::Settings(ManualEditor) => {
                lines.push(row("Tab / Shift+Tab", "Complete executable path"));
                lines.push(row("Enter", "Open directory / save editor"));
            }
            Page::Settings(AddExclusion) => lines.push(row("Enter", "Add exclusion")),
            Page::Settings(CurrentExclusions) => {}
            Page::Settings(GlobalFileChooser) if cfg!(windows) => {
                lines.push(row("Selio (clipboard)", "Enable Alt+O; system dialog unchanged"));
                lines.push(row("Ctrl+V in target app", "Paste copied files or file paths"));
            }
            _ => lines.push(row("Enter", "Select / confirm")),
        }
        if self.dated_columns() { lines.push(row("Modified", "Local time; * = creation time; — = unknown")); }
        if self.network_active() { lines.push(row("Path header", "Choose connected network share")); }
        lines.push(row("Esc", if self.page == Page::Files && self.pick.is_some() { "Clear selected files / close if none" } else if super::direct_escape_quits(self.direct_mode, self.page, false) { "Close picker" } else { "Back / cancel / close" }));
        if !matches!(self.page, Page::Settings(ManualEditor | AddExclusion)) {
            lines.push(row("Up / Down", "Select result"));
            lines.push(row("Mouse wheel", "Move selection"));
            lines.push(row("Left click", if self.page == Page::Settings(CurrentExclusions) { "Select directory name" } else if self.page == Page::Files && self.pick.is_some() { "Select file / directory" } else { "Activate result" }));
        }
        lines.extend(text_help(false));
        lines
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
        let count = if matches!(self.page, Page::Files | Page::Passwords | Page::Applications | Page::Windows) { self.count } else { self.cached.len() };
        let values: std::collections::HashMap<String, String> = if self.page == Page::Settings(Root) {
            let yes_no = |v: io::Result<bool>| v.map(|v| if v { "Yes" } else { "No" }.to_owned()).unwrap_or_else(|_| "Error".into());
            std::collections::HashMap::from([
                ("Editor", selio::config::editor().map(|args| if args.is_empty() { self.default_editor.clone() } else { shlex::try_join(args.iter().map(String::as_str)).unwrap_or_else(|_| "Invalid".into()) }).unwrap_or_else(|_| "Error".into())),
                ("Hidden files", yes_no(selio::config::hidden("hidden_files"))),
                ("Hidden directories", yes_no(selio::config::hidden("hidden_directories"))),
                ("Global file chooser", selio::config::global_file_chooser_label().unwrap_or_else(|_| "Error".into())),
                ("Password manager", selio::pass::Manager::setting_label().unwrap_or_else(|_| "Error".into())),
                ("Use exclusions", yes_no(selio::config::use_exclusions())),
                ("Excluded directories", selio::config::exclusions().map(|v| v.len().to_string()).unwrap_or_else(|_| "Error".into())),
            ]).into_iter().map(|(key, value)| (key.to_owned(), value)).collect()
        } else {
            let current = match self.page {
                Page::Settings(Editor) => selio::config::editor().ok().and_then(|args| if args.is_empty() { Some(self.default_editor.clone()) } else { shlex::try_join(args.iter().map(String::as_str)).ok() }),
                Page::Settings(HiddenFiles | HiddenDirectories) => selio::config::hidden(if self.page == Page::Settings(HiddenFiles) { "hidden_files" } else { "hidden_directories" }).ok().map(|v| if v { "Yes" } else { "No" }.to_owned()),
                Page::Settings(UseExclusions) => selio::config::use_exclusions().ok().map(|v| if v { "Yes" } else { "No" }.to_owned()),
                Page::Settings(GlobalFileChooser) => selio::config::global_file_chooser_label().ok(),
                Page::Settings(PasswordManager) => selio::config::password_manager().ok(),
                _ => None,
            };
            current.into_iter().map(|key| (key, "Current".to_owned())).collect()
        };
        let busy = self.busy();
        #[cfg(feature = "password-edit")]
        let delete_hint = self.can_delete() && self.error.is_empty();
        let hint = self.help_hint();
        let help_lines = self.help.then(|| self.help_lines());
        #[cfg(feature = "password-edit")]
        let delete_label = self.delete_hint_label();
        let row_top = self.row_top();
        let file_mode = self.page == Page::Files;
        let pick_mode = file_mode && self.pick.is_some();
        let file_tab = self.file_tabs.tab;
        let dated_columns = self.dated_columns();
        let scope_shift = self.file_scope_height();
        let pick_count = self.pick.as_ref().map_or(0, |pick| pick.count());
        let surface = self.surface.as_mut().ok_or("No surface")?;
        surface.resize(w,h).map_err(|e| e.to_string())?;
        let mut buf = surface.buffer_mut().map_err(|e| e.to_string())?;
        let (w,h) = (w.get() as usize,h.get() as usize);
        buf.fill(0x202124);
        let font = ScaledFont { font: &self.font, scale: scale as f32 };
        let font = &font;
        let hint_x = super::header_hint_x(w, scale, text_width(font, hint));
        if let Some(lines) = help_lines {
            header_text(&mut buf,w,h,font,px(20),"Help",0xc5ad78);
            text(&mut buf,w,h,font,hint_x,px(31),hint,0xaaaaaa);
            if h >= px(48) { buf[px(46)*w..px(48)*w].fill(0x494c50); }
            let column = lines.iter().map(|(key,_)| text_width(font,key)).max().unwrap_or(0) + px(36);
            let step = px(21).max(1);
            let capacity = h.saturating_sub(px(80)).checked_div(step).unwrap_or(0).max(1);
            self.help_offset = self.help_offset.min(lines.len().saturating_sub(capacity));
            for (i,(key,description)) in lines.iter().skip(self.help_offset).take(capacity).enumerate() {
                let y = px(52)+i*step;
                if y+step > h.saturating_sub(px(18)) { break; }
                if i%2 == 0 { for line in y..(y+step).min(h) { buf[line*w..(line+1)*w].fill(0x292b2e); } }
                let baseline = y+step.saturating_sub(px(3));
                text(&mut buf,w,h,font,px(20),baseline,key,0xefc36b);
                text(&mut buf,w,h,font,column,baseline,description,0xdddddd);
            }
            let footer = if lines.len() > capacity { "Up / Down: scroll | F1 / Esc: Close help" } else { "F1 / Esc: Close help" };
            text(&mut buf,w,h,font,px(20),h.saturating_sub(px(12)),footer,0xaaaaaa);
            window_border(&mut buf,w,h);
            return buf.present().map_err(|e| e.to_string());
        }
        if let Some(dialog) = &self.updater {
            dialog.draw(&mut buf,w,h,font);
            window_border(&mut buf,w,h);
            return buf.present().map_err(|e| e.to_string());
        }
        #[cfg(feature = "password-edit")]
        if let Some(field) = &mut self.field {
            field.draw(&mut buf, w, h, font, &self.error, self.focused, &self.shortcuts);
            window_border(&mut buf,w,h);
            return buf.present().map_err(|e| e.to_string());
        }
        #[cfg(feature = "password-edit")]
        if let Some(dialog) = &self.deletion {
            dialog.draw(&mut buf,w,h,font);
            window_border(&mut buf,w,h);
            return buf.present().map_err(|e| e.to_string());
        }
        #[cfg(feature = "password-edit")]
        let manage_heading = self.management.heading();
        let heading = if file_mode {"Files"} else if self.page == Page::Passwords {"Passwords"} else if self.page == Page::Applications {"Applications"} else if self.page == Page::Windows {"Running apps"} else {match self.page {Page::Drives if file_tab == super::file_tabs::Tab::Network => "Network / Shares", Page::Drives => "Files / Locations",#[cfg(feature = "password-edit")] Page::Manage => &manage_heading,Page::Settings(Root) =>"Set",Page::Settings(Editor) =>"Set / Editor",Page::Settings(ManualEditor) =>"Set / Editor / Manual",Page::Settings(HiddenFiles) =>"Set / Hidden files",Page::Settings(HiddenDirectories) =>"Set / Hidden directories",Page::Settings(Exclusions) =>"Set / Excluded directories",Page::Settings(AddExclusion) =>"Set / Exclusions / Add",Page::Settings(RemoveExclusion) =>"Set / Exclusions / Remove",Page::Settings(UseExclusions) =>"Set / Use exclusions",Page::Settings(CurrentExclusions) =>"Set / Current exclusions",Page::Settings(PasswordManager) =>"Set / Password manager",Page::Settings(GlobalFileChooser) =>"Set / Global file chooser",Page::Settings(RestoreDefaults) =>"Set / Restore all defaults",_=>"Selio"}};
        let split = heading.rfind(" / ").map(|i| i+3);
        if file_mode {
            let positions = super::file_tab_positions(font);
            for (index, (tab, start, width)) in positions.into_iter().enumerate() {
                let active = file_tab == tab;
                let color = if active { 0xffaa50 } else { 0xa0a4aa };
                header_text(&mut buf,w,h,font,start,tab.label(),color);
                if active {
                    for y in px(39)..px(41).min(h) {
                        buf[y*w+start.min(w)..y*w+(start+width).min(w)].fill(color);
                    }
                }
                if index + 1 < super::file_tabs::Tab::ALL.len() {
                    let divider = (start + width + px(18)).min(w);
                    if divider < w {
                        for y in px(13)..px(34).min(h) { buf[y*w+divider] = 0x55595f; }
                    }
                }
            }
        } else if matches!(self.page, Page::Applications | Page::Windows) {
            let (left, second) = super::app_tab_positions(font);
            let first_width = text_width_at(font,"Applications",19.0);
            let second_width = text_width_at(font,"Running apps",19.0);
            let active = 0xffaa50;
            let inactive = 0xa0a4aa;
            header_text(&mut buf,w,h,font,left,"Applications",if self.page == Page::Applications {active} else {inactive});
            header_text(&mut buf,w,h,font,second,"Running apps",if self.page == Page::Windows {active} else {inactive});
            // A separated, underlined active tab is distinguishable without colour alone.
            let divider = (left + first_width + px(18)).min(w);
            if divider < w {
                for y in px(13)..px(34).min(h) { buf[y*w+divider] = 0x55595f; }
            }
            let (start, width) = if self.page == Page::Applications { (left, first_width) } else { (second, second_width) };
            for y in px(39)..px(41).min(h) {
                buf[y*w+start.min(w)..y*w+(start+width).min(w)].fill(active);
            }
        } else if let Some(i) = split {
            header_text(&mut buf,w,h,font,px(20),&heading[..i],0xa0a4aa);
            header_text(&mut buf,w,h,font,px(20)+text_width_at(font,&heading[..i],19.0),&heading[i..],0xc5ad78);
        } else { header_text(&mut buf,w,h,font,px(20),heading,0xc5ad78); }
        for y in 0..px(46).min(h) { buf[y*w+hint_x.saturating_sub(px(8))..(y+1)*w].fill(0x202124); }
        text(&mut buf,w,h,font,hint_x,px(31),hint,0xaaaaaa);

        if h >= px(48) { buf[px(46)*w..px(48)*w].fill(0x494c50); }
        if file_mode {
            let scope = if file_tab == super::file_tabs::Tab::Recent { "System recent file history".to_owned() }
                else if file_tab == super::file_tabs::Tab::Network && self.file_root.is_none() {
                    if self.network_list.is_some() { "Discovering connected shares...".into() } else { "Choose a network share".into() }
                } else { self.file_root.as_ref().map(|p| selio::files::display_path(p)).unwrap_or_else(|| "Location unavailable".into()) };
            let scope = fit_column(font,&scope,w.saturating_sub(px(40)));
            text(&mut buf,w,h,font,px(20),px(67),&scope,0xc5ad78);
        }
        if w > px(40) { for y in px(52+scope_shift)..px(80+scope_shift).min(h) { buf[y*w+px(20)..(y+1)*w-px(20)].fill(0x2b2e33); } }
        let prompt = Self::query_prompt(self.page);
        text(&mut buf,w,h,font,px(28),px(72+scope_shift),prompt,0xa0a4aa);
        let area = Self::query_area(self.page, font, w, scope_shift);
        self.query.draw(&mut buf,w,h,font,area,false,self.focused && !(pick_mode && self.pick.as_ref().is_some_and(|pick| pick.list_focused)));
        let value_x = if values.is_empty() { 0 } else {
            px(28) + self.entries.iter().map(|key| text_width(font,key)).max().unwrap_or(0) + px(24)
        };
        // The extra header row is part of the list geometry in Running apps.
        // Fixed ID and bounded workspace columns leave the remaining width
        // for the application name, even on narrow/large-DPI windows.
        let id_x = px(28);
        let id_width = text_width(font, &self.windows.len().to_string()).max(text_width(font,"ID"));
        let workspace_x = id_x + id_width + px(24);
        let workspace_width = self.windows.iter().map(|target| text_width(font,&target.workspace))
            .max().unwrap_or(0).max(text_width(font,"Workspace"))
            .min(px(220)).min(w.saturating_sub(workspace_x + px(100)));
        let app_x = workspace_x + workspace_width + px(24);
        let app_width = w.saturating_sub(app_x + px(28));
        let numeric = self.page == Page::Windows && super::numeric_window_index(&self.query,self.windows.len()).is_some();
        if self.page == Page::Windows {
            let header_y = px(ROW_TOP) + px(18);
            text(&mut buf,w,h,font,id_x,header_y,"ID",0xa0a4aa);
            text(&mut buf,w,h,font,workspace_x,header_y,&fit_column(font,"Workspace",workspace_width),0xa0a4aa);
            text(&mut buf,w,h,font,app_x,header_y,&fit_column(font,"Application",app_width),0xa0a4aa);
        }
        // A right-hand date column, bounded on narrow windows; the name is
        // shortened independently, without changing its path or search key.
        let date_width = if dated_columns {
            let digit = "0123456789".chars().map(|c| text_width(font, &c.to_string())).max().unwrap_or(0);
            (digit * 12 + text_width(font, "-- :*")).max(text_width(font, "Modified"))
                .min(w.saturating_sub(px(128)))
        } else { 0 };
        let date_x = w.saturating_sub(px(28) + date_width);
        let name_width = date_x.saturating_sub(px(52) + px(16));
        if dated_columns {
            let header_y = px(row_top - super::WINDOW_COLUMNS_HEIGHT) + px(18);
            text(&mut buf,w,h,font,px(52),header_y,&fit_column(font,"Name",name_width),0xa0a4aa);
            text(&mut buf,w,h,font,date_x,header_y,&fit_column(font,"Modified",date_width),0xa0a4aa);
        }
        for (i,row) in rows.iter().enumerate() {
            let y = px(row_top)+i*px(26);
            let selected = i+self.offset == self.selected;
            let marked = pick_mode && self.file_rows.get(i+self.offset)
                .is_some_and(|(path, _)| self.pick.as_ref().is_some_and(|pick| pick.contains(path)));
            if selected || marked {
                let fill = if pick_mode && !marked { 0x343b40 } else { 0x465747 };
                for line in y..(y+px(26)).min(h) {
                    if w > px(40) { buf[line*w+px(20)..(line+1)*w-px(20)].fill(fill); }
                }
                // A thin underline distinguishes the active row from all
                // selected full-width rows, without a checkbox or indicator.
                if pick_mode && selected && w > px(40) {
                    let bottom = (y+px(26)).min(h);
                    for line in bottom.saturating_sub(px(1).max(1))..bottom {
                        buf[line*w+px(20)..(line+1)*w-px(20)].fill(0xc5ad78);
                    }
                }
            }
            if self.page == Page::Windows {
                if let Some(&index) = self.window_rows.get(i + self.offset) {
                    if let Some(target) = self.windows.get(index) {
                        let id = (index + 1).to_string();
                        text(&mut buf,w,h,font,id_x,y+px(19),&id,if numeric {0xefc36b} else {0xb0b4ba});
                        let workspace = fit_column(font,&target.workspace,workspace_width);
                        text(&mut buf,w,h,font,workspace_x,y+px(19),&workspace,0xa0a4aa);
                        let name = fit_column(font,&target.label,app_width);
                        let ranges = if numeric { Vec::new() } else { self.compiled_search.as_ref().and_then(|q| q.match_ranges(&target.label)).unwrap_or_default() };
                        text_row(&mut buf,w,h,font,app_x,y+px(19),&name,0xe2e4e6,&ranges,0);
                    }
                }
                continue;
            }
            let destructive = (self.page == Page::Settings(Root) && row == "Restore all defaults") || (self.page == Page::Settings(RestoreDefaults) && row == "Confirm restore all defaults");
            #[cfg(feature = "password-edit")]
            let missing = self.page == Page::Manage && self.management.missing(row);
            #[cfg(not(feature = "password-edit"))]
            let missing = false;
            let settings_entry = self.page == Page::Menu && row == "Set";
            let ranges = if destructive || missing || settings_entry { Vec::new() } else if self.page == Page::Applications {
                self.application_rows.get(i + self.offset).and_then(|&index| self.applications.get(index))
                    .and_then(|app| self.compiled_search.as_ref().and_then(|q| q.match_ranges(&app.name))).unwrap_or_default()
            } else if matches!(self.page, Page::Files | Page::Passwords) {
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
            if dated_columns {
                let name = fit_column(font, row, name_width);
                text_row(&mut buf,w,h,font,px(52),y+px(19),&name,0xe2e4e6,&ranges,prefix);
                let date = self.file_dates.get(i+self.offset).map(String::as_str).unwrap_or("—");
                text(&mut buf,w,h,font,date_x,y+px(19),&fit_column(font,date,date_width),0xc0c4ca);
                continue;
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
        let footer = if self.application_launch.is_some() { if self.page == Page::Windows { "Activating window...".into() } else { "Launching application...".into() } } else if !self.error.is_empty() { self.error.clone() }
        else if self.page == Page::Drives && file_tab == super::file_tabs::Tab::Network { format!("{count} shares | Enter | Esc") }
        else if pick_mode { format!("{pick_count} selected | {count} results{} | Tab | Esc: {}", if busy { " | Scanning..." } else { "" }, if pick_count > 0 { "clear" } else { "close" }) }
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
        if pick_mode && w > px(132) {
            let left = w.saturating_sub(px(132));
            let right = w.saturating_sub(px(20));
            if right > left {
                for line in footer_top.saturating_add(px(3))..h.saturating_sub(px(3)) {
                    buf[line*w+left..line*w+right].fill(0x465747);
                }
                let action = if self.pick.as_ref().is_some_and(|p| p.clipboard) { "Copy" } else { "Open" };
                let label = if pick_count > 0 { format!("{action} ({pick_count})") } else { action.into() };
                let x = left + (right-left).saturating_sub(text_width(font,&label))/2;
                text(&mut buf,w,h,font,x,baseline,&label,0xe2e4e6);
            }
        }
        #[cfg(feature = "password-edit")]
        if delete_hint {
            let x = super::delete::hint_x(w,font,&delete_label);
            text(&mut buf,w,h,font,x,baseline,&delete_label,0x9acb8b);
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
            Page::Settings(UseExclusions), Page::Settings(PasswordManager), Page::Settings(GlobalFileChooser), Page::Settings(RestoreDefaults)] {
            assert_eq!(footer_text(page, 5, 5, false, None), "Enter | Esc");
        }
        assert_eq!(footer_text(Page::Settings(Exclusions), 5, 5, false, status), "Exclusions: enabled | Esc");
        assert_eq!(footer_text(Page::Settings(CurrentExclusions), 13, 13, false, status), "13 matching names | Exclusions: enabled | Esc");
        assert_eq!(footer_text(Page::Settings(RemoveExclusion), 13, 13, false, None), "13 matching names | Enter | Esc");
        assert_eq!(footer_text(Page::Settings(AddExclusion), 0, 0, false, None), "Enter: Add | Esc");
        assert_eq!(footer_text(Page::Files, 4, 4, false, None), "4 results | Tab | Enter | Esc");
        assert_eq!(footer_text(Page::Files, 1500, 1000, false, None), "1500 results (showing 1000) | Tab | Enter | Esc");
        assert_eq!(footer_text(Page::Files, 4, 4, true, None), "4 results | Scanning... | Tab | Esc");
        assert_eq!(footer_text(Page::Applications, 0, 0, true, None), "Loading applications... | Tab | Esc");
        assert_eq!(footer_text(Page::Applications, 4, 4, false, None), "4 applications | Tab | Enter | Esc");
        assert_eq!(footer_text(Page::Windows, 4, 4, false, None), "4 windows | Tab | Enter | Esc");
        assert_eq!(footer_text(Page::Passwords, 0, 0, true, None), "Loading passwords... | Esc");
        assert_eq!(footer_text(Page::Passwords, 4, 4, false, None), "4 results | Enter | Esc");
        assert_eq!(footer_text(Page::Drives, 2, 2, false, None), "2 locations | Enter | Esc");
        #[cfg(feature = "password-edit")]
        assert_eq!(footer_text(Page::Manage, 3, 3, false, None), "3 matches | Enter | Esc");
    }
}
