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

// A single structured footer format: blank key = status, otherwise yellow key
// and plain-language grey action. Keep the action text aligned across views.
type FooterItem = (String, String);
fn key_hint(key: &str, action: &str) -> FooterItem { (key.to_owned(), format!(" {action}")) }
fn notice(value: impl Into<String>) -> FooterItem { (String::new(), value.into()) }
fn count_label(count: usize, cached: usize, noun: &str) -> String {
    if count > cached { format!("{count} {noun} ({cached} shown)") } else { format!("{count} {noun}") }
}
fn needs_quit_hint(page: Page, direct: bool, temporary: bool, marked: bool) -> bool {
    temporary || marked || (page != Page::Menu && !super::direct_escape_quits(direct,page,false))
}
fn footer_items(page: Page, count: usize, cached: usize, busy: bool, direct: bool, exclusions: Option<&str>) -> Vec<FooterItem> {
    let back = key_hint("Esc", if direct && matches!(page, Page::Passwords | Page::Files | Page::Applications | Page::Windows) || page == Page::Menu { "close" } else { "back" });
    let count = |noun| notice(count_label(count,cached,noun));
    let tab = || key_hint("Tab","switch tabs");
    let enter = |what| key_hint("Enter",what);
    let mut items = match page {
        Page::Files if busy => vec![count("results"),notice("Searching..."),tab()],
        Page::Files => vec![count("results"),tab(),enter("open")],
        Page::Applications if busy && cached>0 => vec![count("apps"),notice("Finding more..."),tab(),enter("launch app")],
        Page::Applications if busy => vec![notice("Finding apps..."),tab()],
        Page::Applications => vec![count("apps"),tab(),enter("launch app")],
        Page::Windows if busy => vec![notice("Finding running apps..."),tab()],
        Page::Windows => vec![count("running apps"),tab(),enter("switch to app")],
        Page::Passwords if busy => vec![notice("Loading passwords...")],
        Page::Passwords => vec![count("results"),tab(),enter("copy")],
        Page::Sync => vec![tab()],
        Page::Repository=>vec![tab(),enter("check now")],
        Page::PasswordSettings=>vec![tab(),key_hint("←/→","switch settings tabs"),enter("edit")],
        Page::SyncSetup => vec![key_hint("Ctrl+V","paste value"),enter("save")],
        #[cfg(feature = "password-edit")]
        Page::Manage if busy => vec![notice("Loading passwords...")],
        #[cfg(feature = "password-edit")]
        Page::Manage => vec![count("results"),tab(),enter("select or add")],
        Page::Drives => vec![count("locations"),enter("choose location")],
        Page::Settings(Exclusions) => vec![notice(exclusions.unwrap_or_default()),enter("select")],
        Page::Settings(CurrentExclusions) => vec![count("results"),notice(exclusions.unwrap_or_default())],
        Page::Settings(RemoveExclusion) => vec![count("results"),enter("remove")],
        Page::Settings(AddExclusion) => vec![enter("add")],
        Page::Settings(ManualEditor) => vec![key_hint("Ctrl+V","paste"),key_hint("Tab","complete path"),enter("open or save")],
        Page::Settings(RestoreDefaults) => vec![enter("select")],
        Page::Settings(Root) | Page::Menu => vec![enter("open")],
        _ => vec![enter("choose")],
    };
    items.push(back);
    items
}

// Wrap long paths and commit identifiers at grapheme boundaries. The same
// report can be scrolled at any DPI/window size; never overlap the footer.
pub(super) fn wrap_audit_value(font: &ScaledFont, value: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut used = 0usize;
    for part in value.graphemes(true) {
        let next = text_width(font,part);
        if !current.is_empty() && used.saturating_add(next) > width {
            lines.push(std::mem::take(&mut current)); used = 0;
        }
        current.push_str(part); used = used.saturating_add(next);
    }
    if !current.is_empty() || lines.is_empty() { lines.push(current); }
    lines
}

fn draw_sync_audit(state: &mut super::sync::State, error: &str, buf: &mut [u32], w: usize, h: usize, font: &ScaledFont) {
    use super::sync::AuditAction;
    let px = |n: f32| (n*font.scale).round() as usize;
    let mut feedback_x=px(20.0);
    for (action, area) in super::sync::audit_buttons(font) {
        feedback_x=area.end+px(14.0);
        let active = (action == AuditAction::Overview && !state.details) || (action == AuditAction::Details && state.details);
        let color = if active || (action==AuditAction::Check && state.checking()) { 0x3e4543 } else { 0x292b2e };
        for y in px(54.0)..px(82.0).min(h) {
            buf[y*w+area.start.min(w)..y*w+area.end.min(w)].fill(color);
        }
        text(buf,w,h,font,area.start+px(10.0),px(73.0),action.label(),if active || (action==AuditAction::Check && state.checking()) {0xffaa50} else {0xe2e4e6});
        if active && px(81.0)<h {buf[px(81.0)*w+area.start.min(w)..px(81.0)*w+area.end.min(w)].fill(0xefc36b);}
    }
    let (feedback,success)=state.check_feedback();
    text(buf,w,h,font,feedback_x,px(73.0),&fit_column(font,&feedback,w.saturating_sub(feedback_x+px(20.0))),if success {0x9acb8b} else if state.current_check_error().is_some(){0xe48686}else{0xefc36b});
    let left = px(24.0);
    let value_x = px(244.0).min(w/2);
    let width = w.saturating_sub(value_x+px(26.0)).max(1);
    let mut lines = Vec::new();
    if !error.is_empty() {
        for (i,line) in wrap_audit_value(font,error,width).into_iter().enumerate() {
            lines.push((if i==0 {"Action"} else {""},line,0xefc36b));
        }
    }
    if state.details {
        if let Some(message)=state.current_check_error() {
            for (i,line) in wrap_audit_value(font,message,width).into_iter().enumerate() {
                lines.push((if i==0 {"Check error"} else {""},line,0xefc36b));
            }
        }
    }
    for (label,value) in state.rows() {
        let color = if label=="Check error" || (label=="Last check" && value.contains("Check failed")) {0xe48686} else if label=="Warning" {0xefc36b} else if value=="0" && label.starts_with("Commits") {0x9acb8b} else {0xe2e4e6};
        for (i,line) in wrap_audit_value(font,&value,width).into_iter().enumerate() {
            lines.push((if i==0 {label} else {""},line,color));
        }
    }
    let top = px(92.0);
    let step = px(27.0).max(1);
    let bottom = h.saturating_sub(px(36.0));
    let capacity = bottom.saturating_sub(top)/step;
    state.scroll = state.scroll.min(lines.len().saturating_sub(capacity.max(1)));
    for (i,(label,value,color)) in lines.iter().skip(state.scroll).take(capacity).enumerate() {
        let y = top+i*step;
        if i%2==0 && w>2*left {
            for yy in y..y+step { buf[yy*w+left..yy*w+w-left].fill(0x282a2d); }
        }
        let baseline = y+px(19.0);
        if *label=="Local password repository" || *label=="Remote password repository" {
            text(buf,w,h,font,left+px(4.0),baseline,label,0xefc36b);
            continue;
        }
        text(buf,w,h,font,left+px(4.0),baseline,&fit_column(font,label,value_x.saturating_sub(left+px(12.0))),0xa0a4aa);
        text(buf,w,h,font,value_x,baseline,value,*color);
    }
    let mut hints = vec![key_hint("Tab","switch tabs"), key_hint("←/→","switch views"),key_hint("Enter","check now"),];
    if lines.len()>capacity { hints.push(key_hint("↑/↓","scroll")); }
    hints.push(key_hint("Esc","back"));
    footer_hints(buf,w,h,font,&with_quit_hint(hints,w,font));
}

fn draw_sync_summary(state:&mut super::sync::State,error:&str,buf:&mut[u32],w:usize,h:usize,font:&ScaledFont) {
    let px=|n:f32|(n*font.scale).round() as usize;
    let left=px(24.0); let value_x=px(244.0).min(w/2);
    if state.confirming_push() || state.confirming_pull() {
        let pull=state.confirming_pull();
        text(buf,w,h,font,left,px(80.0),if pull {"Do you want to download these changes:"}else{"Do you want to send these changes:"},0xefc36b);
        let lines=if pull {state.pull_change_lines()}else{state.push_change_lines()};
        // Same confirmation view for both actions; fit the extra Pull counts
        // at the minimum window height without changing Push's layout.
        let start=if pull {105.0}else{115.0};
        let step=if pull {23.0}else{27.0};
        for (i,line) in lines.iter().enumerate() {
            text(buf,w,h,font,left+px(20.0),px(start+step*i as f32),line,0xe2e4e6);
        }
        let bottom=start+step*lines.len() as f32;
        text(buf,w,h,font,left,px(bottom+8.0),if pull {"from the central repository?"}else{"to the central repository?"},0xefc36b);
        let y=px(bottom+if pull {43.0}else{55.0});
        text(buf,w,h,font,left,y,"Enter",0xefc36b);
        text(buf,w,h,font,left+text_width(font,"Enter "),y,"(Yes)",0xe2e4e6);
        let no_x=left+px(205.0);
        text(buf,w,h,font,no_x,y,"Esc",0xefc36b);
        text(buf,w,h,font,no_x+text_width(font,"Esc "),y,"(No)",0xe2e4e6);
        footer_hints(buf,w,h,font,&vec![key_hint("Ctrl+Q","quit")]);
        return;
    }
    let mut lines=Vec::new();
    if !error.is_empty(){for line in wrap_audit_value(font,error,w.saturating_sub(value_x+px(26.0)).max(1)){lines.push(("Action",line,0xe48686));}}
    if let Some((notice,ok))=state.pull_notice() {
        for (i,line) in wrap_audit_value(font,notice,w.saturating_sub(value_x+px(26.0)).max(1)).into_iter().enumerate() {
            lines.push((if i==0 {"Download result"}else{""},line,if ok{0x9acb8b}else{0xe48686}));
        }
    }
    for (label,value) in state.sync_summary() {
        for (i,line) in wrap_audit_value(font,&value,w.saturating_sub(value_x+px(26.0)).max(1)).into_iter().enumerate() {
            lines.push((if i==0 {label}else{""},line,if label=="Check error" || (label=="Last check" && value.contains("Check failed")) {0xe48686} else if label=="Warning" {0xefc36b} else if value=="0" && label.starts_with("Commits") {0x9acb8b} else {0xe2e4e6}));
        }
    }
    lines.push(("Pull — download",state.pull_progress().into(),0xe2e4e6));
    lines.push(("Push — upload",if state.push_busy() {"Uploading…".into()}else if cfg!(feature="password-edit") {"Ctrl+P to upload".into()}else{"Read-only build".into()},if cfg!(feature="password-edit"){0xe2e4e6}else{0x777b80}));
    if let Some((notice,ok))=state.push_notice() {
        for line in wrap_audit_value(font,notice,w.saturating_sub(value_x+px(26.0)).max(1)) {
            lines.push(("Upload result",line,if ok{0x9acb8b}else{0xe48686}));
        }
    }
    let top=px(58.0);let step=px(30.0).max(1);let bottom=h.saturating_sub(px(36.0));
    let capacity=bottom.saturating_sub(top)/step;
    state.scroll=state.scroll.min(lines.len().saturating_sub(capacity.max(1)));
    for (i,(label,value,color)) in lines.iter().skip(state.scroll).take(capacity).enumerate(){
        let y=top+i*step;
        if i%2==0 && w>2*left {for yy in y..y+step {buf[yy*w+left..yy*w+w-left].fill(0x282a2d);}}
        text(buf,w,h,font,left+px(4.0),y+px(21.0),&fit_column(font,label,value_x.saturating_sub(left+px(12.0))),if *color==0x777b80{*color}else{0xa0a4aa});
        text(buf,w,h,font,value_x,y+px(21.0),value,*color);
    }
    if state.manual_transfer_busy() {
        footer_hints(buf,w,h,font,&[(String::new(),"Wait for the transfer to finish".into())]);
        return;
    }
    let mut items=vec![key_hint("Tab","switch tabs")];
    if lines.len()>capacity{items.push(key_hint("↑/↓","scroll"));}
    items.push(key_hint("Enter","check changes (Pull)"));
    if cfg!(feature="password-edit") {items.push(key_hint("Ctrl+P","upload changes"));}
    items.push(key_hint("Esc","back")); footer_hints(buf,w,h,font,&with_quit_hint(items,w,font));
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
                lines.push(row("Sync tab", "Check whether this device and server differ"));
                #[cfg(feature = "password-edit")]
                {
                    lines.push(row("Tab / header", "Switch between password tabs"));
                    lines.push((self.shortcuts.label(Action::EditPassword), "Edit selected independent field"));
                    lines.push((self.shortcuts.label(Action::NewPassword), "Add entry in Manage passwords"));
                    lines.push((self.shortcuts.label(Action::DeletePassword), "Delete selected entry (confirm)"));
                }
                #[cfg(not(feature = "password-edit"))]
                { lines.push(row("Manage passwords", "Unavailable in this read-only build")); lines.push(row("Tab / header", "Switch to Sync")); }
            }
            #[cfg(feature = "password-edit")]
            Page::Manage => {
                lines.push(row("Tab / header", "Switch between password tabs"));
                lines.push(row("Enter", "Select group, subject or field"));
                lines.push(row("Typing", "Enter a new name when there is no match"));
            }
            Page::Repository => {
                lines.push(row("Tab / header", "Switch password tabs"));
                lines.push(row("Left / Right", "Switch Overview / Details immediately"));
                lines.push(row("Enter", "Check server now"));
                lines.push(row("Up / Down / wheel", "Scroll through information"));
                lines.push(row("Automatic pull", "Once daily at startup; configure in Settings"));
            }
            Page::Sync=>{lines.push(row("Tab / header","Switch password tabs"));lines.push(row("Enter","Check changes, then confirm Pull"));if cfg!(feature="password-edit") {lines.push(row("Ctrl+P","Upload commits after confirmation"));}else{lines.push(row("Push","Unavailable in read-only build"));}lines.push(row("Repository","Check server status without downloading changes"));}
            Page::PasswordSettings=>{lines.push(row("Left / Right","Switch Selio / Manager settings tabs"));lines.push(row("Enter","Edit the selected available setting"));}
            Page::SyncSetup => { lines.push(row("Enter", "Save this value")); lines.push(row("Esc","Cancel editing")); }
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
        if matches!(self.page,Page::Sync|Page::Repository) { lines.push(row("Esc","Back to passwords")); return lines; }
        if self.dated_columns() { lines.push(row("Modified", "Local time; * = creation time; — = unknown")); }
        if self.network_active() { lines.push(row("Path header", "Choose connected network share")); }
        lines.push(row("Esc", if self.page == Page::Passwords { if self.direct_mode { "Clear search / close if empty" } else { "Clear search / back if empty" } } else if self.page == Page::Files && self.pick.is_some() { "Clear selected files / close if none" } else if super::direct_escape_quits(self.direct_mode, self.page, false) { "Close picker" } else { "Back / cancel / close" }));
        if !matches!(self.page, Page::Settings(ManualEditor | AddExclusion)) {
            lines.push(row("Up / Down", "Select result"));
            lines.push(row("Mouse wheel", "Move selection"));
            lines.push(row("Left click", if self.page == Page::Passwords { "Select password (Enter to copy)" } else if self.page == Page::Settings(CurrentExclusions) { "Select directory name" } else if self.page == Page::Files && self.pick.is_some() { "Select file / directory" } else { "Activate result" }));
        }
        lines.extend(text_help(false));
        lines
    }
}
impl Picker {
    #[cfg(feature = "password-edit")]
    fn password_footer_items(&self) -> Vec<(String,String)> {
        let count = if self.count > self.cached.len() {
            count_label(self.count, self.cached.len(), "results")
        } else { format!("{} results", self.count) };
        let mut items = vec![(String::new(),count), ("Tab".into(), " switch tabs".into()),
            (self.shortcuts.label(super::Action::EditPassword), " edit".into()),
            (self.shortcuts.label(super::Action::NewPassword), " add".into())];
        if self.can_delete() { items.push((self.shortcuts.label(super::Action::DeletePassword), " delete".into())); }
        items.extend([("Enter".into()," copy".into()), ("Esc".into(), if super::password_search_active(self.page,&self.query) { " clear search".into() } else if self.direct_mode { " close".into() } else { " back".into() })]);
        items
    }

    #[cfg(feature = "password-edit")]
    pub(super) fn password_delete_hit(&self, width: usize, height: usize, font: &ScaledFont, point: (f64,f64)) -> bool {
        if !self.can_delete() || !self.error.is_empty() { return false; }
        let mut items = self.password_footer_items();
        if !self.direct_mode || super::password_search_active(self.page,&self.query) { items = with_quit_hint(items,width,font); }
        let top = height.saturating_sub((34.0*font.scale).round() as usize);
        let right = width.saturating_sub((20.0*font.scale).round() as usize);
        let Some(index) = items.iter().position(|(_,action)| action == " delete") else { return false; };
        let Some(range) = footer_positions(font,&items).get(index).cloned() else { return false; };
        (range.start as f64..range.end.min(right) as f64).contains(&point.0)
            && (top as f64..height as f64).contains(&point.1)
    }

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
        } else if self.page==Page::PasswordSettings {self.sync.settings_values()} else if self.page==Page::SyncSetup && self.sync.choosing_manager() {
            selio::config::password_manager().ok().map(|name| [(name,"Current".to_owned())].into_iter().collect()).unwrap_or_default()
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
        let password_hints = (self.page == Page::Passwords && !busy && self.error.is_empty()).then(|| self.password_footer_items());
        let hint = self.help_hint();
        let help_lines = self.help.then(|| self.help_lines());
        let row_top = self.row_top();
        let file_mode = self.page == Page::Files;
        let pick_mode = file_mode && self.pick.is_some();
        let file_tab = self.file_tabs.tab;
        let dated_columns = self.dated_columns();
        let scope_shift = self.file_scope_height();
        let pick_count = self.pick.as_ref().map_or(0, |pick| pick.count());
        let can_quit = !self.sync.setting_busy()
            && self.updater.as_ref().map_or(true, super::updater::Updater::can_quit);
        #[cfg(feature = "password-edit")]
        let can_quit = can_quit && !self.field.as_ref().is_some_and(super::field::Field::saving)
            && !self.deletion.as_ref().is_some_and(super::delete::Deletion::running);
        let clearing_password_search = super::password_search_active(self.page,&self.query)
            && self.copy_result.is_none() && self.application_launch.is_none();
        let show_quit = can_quit && (clearing_password_search || needs_quit_hint(self.page,self.direct_mode,
            self.copy_result.is_some() || self.application_launch.is_some(),pick_mode && pick_count>0));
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
            let mut items = Vec::new();
            if lines.len() > capacity { items.push(key_hint("Up / Down", "scroll")); }
            items.push(key_hint("F1 / Esc", "close help"));
            if can_quit { items = with_quit_hint(items,w,font); }
            footer_hints(&mut buf,w,h,font,&items);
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
        } else if super::password_tabs_visible(self.page) {
            for (index,(tab,start,width)) in super::password_tab_positions(font).into_iter().enumerate() {
                let active = super::PasswordTab::active(self.page)==Some(tab);
                let color = if !tab.enabled() { 0x66696e } else if active { 0xffaa50 } else { 0xa0a4aa };
                text_row_at(&mut buf,w,h,font,start,px(31),tab.label(),color,&[],0,16.0);
                if active {
                    for y in px(39)..px(41).min(h) {
                        buf[y*w+start.min(w)..y*w+(start+width).min(w)].fill(color);
                    }
                }
                if index + 1 < super::PasswordTab::ALL.len() {
                    let divider = (start+width+px(10)).min(w);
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
        if self.page==Page::Sync {
            draw_sync_summary(&mut self.sync,&self.error,&mut buf,w,h,font);
            window_border(&mut buf,w,h);
            return buf.present().map_err(|e|e.to_string());
        }
        if self.page == Page::Repository {
            draw_sync_audit(&mut self.sync,&self.error,&mut buf,w,h,font);
            window_border(&mut buf,w,h);
            return buf.present().map_err(|e| e.to_string());
        }
        if file_mode {
            let scope = if file_tab == super::file_tabs::Tab::Recent { "System recent file history".to_owned() }
                else if file_tab == super::file_tabs::Tab::Network && self.file_root.is_none() {
                    if self.network_list.is_some() { "Discovering connected shares...".into() } else { "Choose a network share".into() }
                } else { self.file_root.as_ref().map(|p| selio::files::display_path(p)).unwrap_or_else(|| "Location unavailable".into()) };
            let scope = fit_column(font,&scope,w.saturating_sub(px(40)));
            text(&mut buf,w,h,font,px(20),px(67),&scope,0xc5ad78);
        }
        #[cfg(feature = "password-edit")]
        if self.page == Page::Manage {
            let scope = fit_column(font, &manage_heading, w.saturating_sub(px(40)));
            text(&mut buf,w,h,font,px(20),px(67),&scope,0xc5ad78);
        }
        if self.page == Page::Passwords && self.sync.configured() {
            let scope = fit_column(font,&self.sync.status(),w.saturating_sub(px(40)));
            text(&mut buf,w,h,font,px(20),px(67),&scope,0xc5ad78);
        }
        if self.page==Page::PasswordSettings {
            let positions=super::sync::settings_tab_positions(font);
            for (i,(tab,x,width)) in positions.into_iter().enumerate() {
                let active=self.sync.settings_group==tab;
                text_row_at(&mut buf,w,h,font,x,px(67),tab.label(),if active{0xffaa50}else{0xa0a4aa},&[],0,16.0);
                if active && px(72)<h {buf[px(72)*w+x.min(w)..px(72)*w+(x+width).min(w)].fill(0xffaa50);}
                if i<2 {
                    let divider=(x+width+px(10)).min(w.saturating_sub(1));
                    for y in px(52)..px(72).min(h) {buf[y*w+divider]=0x494c50;}
                }
            }
        }
        if self.page==Page::SyncSetup {
            let scope = self.sync.edit_instruction().to_owned();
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
            let setting_readonly = self.page == Page::PasswordSettings && super::sync::State::setting_readonly(row);
            let ranges = if destructive || missing || settings_entry || setting_readonly { Vec::new() } else if self.page == Page::Applications {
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
            text_row(&mut buf,w,h,font,if self.page == Page::Files {px(52)} else if self.page == Page::Settings(CurrentExclusions) {px(20) + text_width(font, "00000000")} else {px(28)},y+px(19),row,if destructive {0xf0a050} else if settings_entry {0xdf8b80} else if missing || setting_readonly {0x85888c} else {0xe2e4e6},&ranges,prefix);
            if let Some(value) = values.get(row.as_str()) { text(&mut buf,w,h,font,value_x,y+px(19),&fit_column(font,value,w.saturating_sub(value_x+px(24))),if setting_readonly {0x85888c} else if matches!(self.page,Page::Settings(Root)|Page::PasswordSettings) {0xaaaaaa} else {0x9acb8b}); }
        }
        let exclusion_status = if matches!(self.page, Page::Settings(Exclusions | CurrentExclusions)) {
            Some(match selio::config::use_exclusions() {
                Ok(true) => ("Exclusions: enabled", 0x9acb8b),
                Ok(false) => ("Exclusions: disabled", 0xefc36b),
                Err(_) => ("Exclusion setting could not be read", 0xefc36b),
            })
        } else { None };
        let footer_top = h.saturating_sub(px(34));
        let baseline = h.saturating_sub(px(12));
        #[cfg(feature = "password-edit")]
        let items = password_hints;
        #[cfg(not(feature = "password-edit"))]
        let items: Option<Vec<FooterItem>> = None;
        let items = items.unwrap_or_else(|| {
            if self.copy_result.is_some() { vec![notice("Copying password..."),key_hint("Esc","cancel")] }
            else if self.application_launch.is_some() { vec![notice("Opening app...")] }
            else if !self.error.is_empty() { vec![notice(self.error.clone()),key_hint("Esc",if pick_mode && pick_count>0 {"clear selection"} else if super::direct_escape_quits(self.direct_mode,self.page,false) || self.page == Page::Menu {"close"} else {"back"})] }
            else if self.page == Page::Drives && file_tab == super::file_tabs::Tab::Network {
                vec![notice(format!("{count} shares")),key_hint("Enter","choose share"),key_hint("Esc","back")]
            } else if self.page==Page::SyncSetup && self.sync.choosing_manager() {
                vec![key_hint("↑/↓","choose manager"),key_hint("Enter","save"),key_hint("Esc","cancel")]
            } else if self.page==Page::SyncSetup && self.sync.choosing_provider_bool() {
                vec![key_hint("↑/↓","choose setting"),key_hint("Enter","save"),key_hint("Esc","cancel")]
            } else if pick_mode {
                vec![notice(format!("{pick_count} selected, {count} results")),key_hint("Tab","switch tabs"),
                    key_hint("Enter","choose files"),key_hint("Esc",if pick_count > 0 { "clear selection" } else { "close" })]
            } else {
                let mut items = footer_items(self.page,count,self.cached.len(),busy,self.direct_mode,exclusion_status.map(|(status,_)| status));
                if self.page == Page::Files && !busy {
                    items.insert(2,key_hint(&self.shortcuts.label(super::Action::Locations),"choose location"));
                }
                items
            }
        });
        let mut items = items;
        if clearing_password_search {
            if let Some((_,action)) = items.iter_mut().find(|(key,_)| key == "Esc") {
                *action = " clear search".into();
            }
        }
        let items = if self.sync.setting_busy() { vec![notice("Saving — please wait")] }
            else if show_quit { with_quit_hint(items,if pick_mode {w.saturating_sub(px(132))} else {w},font) }
            else { items };
        footer_hints(&mut buf,w,h,font,&items);
        if pick_mode && w > px(132) {
            let left = w.saturating_sub(px(132));
            let right = w.saturating_sub(px(20));
            if right > left {
                for line in footer_top.saturating_add(px(3))..h.saturating_sub(px(3)) {
                    buf[line*w+left..line*w+right].fill(0x465747);
                }
                let action = if self.pick.as_ref().is_some_and(|p| p.clipboard) { "Copy" } else { "Open" };
                let label = if pick_count > 0 { format!("{action} ({pick_count})") } else { action.into() };
                let x = left + (right-left).saturating_sub(small_width(font,&label))/2;
                small_text(&mut buf,w,h,font,x,baseline,&label,0xe2e4e6);
            }
        }
        window_border(&mut buf,w,h);
        buf.present().map_err(|e| e.to_string())
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quit_hint_only_when_escape_is_not_quit() {
        assert!(!needs_quit_hint(Page::Menu,false,false,false));
        for page in [Page::Files,Page::Passwords,Page::Applications,Page::Windows] {
            assert!(!needs_quit_hint(page,true,false,false));
            assert!(needs_quit_hint(page,false,false,false));
            assert!(needs_quit_hint(page,true,true,false));
        }
        assert!(needs_quit_hint(Page::Files,true,false,true));
        for page in [Page::Drives,Page::Settings(Root),Page::Sync,Page::Repository,Page::PasswordSettings,Page::SyncSetup] {
            assert!(needs_quit_hint(page,true,false,false));
            assert!(needs_quit_hint(page,false,false,false));
        }
        #[cfg(feature = "password-edit")]
        assert!(needs_quit_hint(Page::Manage,true,false,false));
    }
    #[test]
    fn footer_explains_actions_and_counts() {
        let files = footer_items(Page::Files,12,12,false,true,None);
        assert!(files.contains(&key_hint("Tab","switch tabs")));
        assert!(files.contains(&key_hint("Enter","open")));
        assert_eq!(files.last(), Some(&key_hint("Esc","close")));
        let menu = footer_items(Page::Menu,5,5,false,false,None);
        assert_eq!(menu, vec![key_hint("Enter","open"),key_hint("Esc","close")]);
        assert_eq!(footer_items(Page::Applications,5,5,false,false,None).last(), Some(&key_hint("Esc","back")));
        let partial=footer_items(Page::Applications,5,5,true,true,None);
        assert!(partial.contains(&key_hint("Enter","launch app")));
        assert!(partial.contains(&notice("Finding more...")));
        assert!(footer_items(Page::Windows,12,12,false,true,None).contains(&key_hint("Enter","switch to app")));
        assert_eq!(footer_items(Page::Files,1500,1000,false,true,None)[0],notice("1500 results (1000 shown)"));
        #[cfg(feature = "password-edit")]
        assert!(footer_items(Page::Manage,3,3,false,true,None).contains(&key_hint("Enter","select or add")));
    }
}
