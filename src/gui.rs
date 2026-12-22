//! Desktop picker. Password values never enter the GUI.
use eframe::egui;
use std::{io, path::PathBuf};

struct Picker {
    root: Option<PathBuf>,
    entries: Vec<String>,
    query: String,
    selected: usize,
    focus: bool,
    error: Option<String>,
    passwords: bool,
}

impl Picker {
    fn new(passwords: bool) -> Self {
        let mut picker = Self {
            root: None, entries: vec!["Passwords".into()], query: String::new(),
            selected: 0, focus: true, error: None, passwords: false,
        };
        if passwords { picker.load_passwords(); }
        picker
    }

    fn load_passwords(&mut self) {
        self.passwords = true;
        self.query.clear();
        self.selected = 0;
        self.focus = true;
        self.error = None;
        self.entries.clear();
        match selio::pass::store_path().and_then(|root| {
            let entries = selio::pass::entries(&root)?;
            Ok((root, entries))
        }) {
            Ok((root, entries)) => { self.root = Some(root); self.entries = entries; }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn activate(&mut self, ctx: &egui::Context, entry: &str) {
        if !self.passwords { self.load_passwords(); return; }
        if let Some(root) = &self.root {
            // Pass owns the clipboard and any GPG prompt. Do not capture secrets.
            match selio::pass::copy(root, entry) {
                Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Err(error) => self.error = Some(error.to_string()),
            }
        }
    }
}

impl eframe::App for Picker {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.label(if self.passwords { "Passwords" } else { "Selio" });
            let response = ui.add(egui::TextEdit::singleline(&mut self.query)
                .hint_text("Search").desired_width(f32::INFINITY));
            if self.focus { response.request_focus(); self.focus = false; }
            if response.changed() { self.selected = 0; }
            let mut matches: Vec<_> = self.entries.iter().filter_map(|entry| {
                selio::match_rank(&self.query, entry, false).map(|rank| (rank, entry))
            }).collect();
            matches.sort();
            self.selected = self.selected.min(matches.len().saturating_sub(1));
            let (up, down, enter) = ctx.input(|i| (
                i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::Enter),
            ));
            if up { self.selected = self.selected.saturating_sub(1); }
            if down { self.selected = (self.selected + 1).min(matches.len().saturating_sub(1)); }
            ui.label(format!("{} results", matches.len()));
            if let Some(error) = &self.error { ui.colored_label(egui::Color32::LIGHT_RED, error); }
            let mut activate = None;
            egui::TopBottomPanel::bottom("hints").show_inside(ui, |ui| {
                ui.label("↑ ↓ Navigate    Enter Select / Copy    Esc Close");
            });
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (index, (_, entry)) in matches.iter().enumerate() {
                    let selected = index == self.selected;
                    let mut text = egui::text::LayoutJob::default();
                    let normal = ui.visuals().text_color();
                    let mut start = 0;
                    for range in selio::match_ranges(&self.query, entry, false) {
                        text.append(&entry[start..range.start], 0.0, egui::TextFormat { color: normal, ..Default::default() });
                        text.append(&entry[range.clone()], 0.0, egui::TextFormat { color: egui::Color32::from_rgb(255, 195, 75), ..Default::default() });
                        start = range.end;
                    }
                    text.append(&entry[start..], 0.0, egui::TextFormat { color: normal, ..Default::default() });
                    let row = ui.selectable_label(selected, text);
                    if selected && (up || down || response.changed()) { row.scroll_to_me(None); }
                    if row.clicked() { self.selected = index; activate = Some(entry.to_string()); }
                }
            });
            if enter && activate.is_none() {
                activate = matches.get(self.selected).map(|(_, entry)| entry.to_string());
            }
            drop(matches);
            if let Some(entry) = activate { self.activate(ctx, &entry); }
        });
    }
}

pub fn open(passwords: bool) -> io::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([520.0, 360.0]),
        ..Default::default()
    };
    eframe::run_native("Selio", options, Box::new(move |cc| {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        Ok(Box::new(Picker::new(passwords)))
    })).map_err(|error| io::Error::other(error.to_string()))
}
