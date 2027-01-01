//! Two-key bindings for mode-specific actions. Shared editing and safety keys
//! remain fixed; neither OS hotkeys nor subprocess commands are configurable here.
use super::{Key, ModifiersState, NamedKey, Page};
use std::io;
use winit::event::KeyEvent;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Trigger { Letter(u8), Named(NamedKey) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Chord { modifiers: ModifiersState, trigger: Trigger }

impl Chord {
    fn parse(value: &str) -> Option<Self> {
        let (modifier, key) = value.split_once('+')?;
        let modifiers = match modifier.to_ascii_lowercase().as_str() {
            "ctrl" => ModifiersState::CONTROL,
            "alt" => ModifiersState::ALT,
            _ => return None,
        };
        let trigger = match key.to_ascii_lowercase().as_str() {
            "enter" => Trigger::Named(NamedKey::Enter),
            "up" => Trigger::Named(NamedKey::ArrowUp),
            "down" => Trigger::Named(NamedKey::ArrowDown),
            "left" => Trigger::Named(NamedKey::ArrowLeft),
            "right" => Trigger::Named(NamedKey::ArrowRight),
            "delete" => Trigger::Named(NamedKey::Delete),
            letter if letter.len() == 1 && letter.as_bytes()[0].is_ascii_alphabetic() =>
                Trigger::Letter(letter.as_bytes()[0]),
            _ => return None,
        };
        Some(Self { modifiers, trigger })
    }

    fn matches(self, key: &Key, modifiers: ModifiersState) -> bool {
        modifiers == self.modifiers && match (self.trigger, key) {
            (Trigger::Letter(letter), Key::Character(c)) =>
                c.len() == 1 && c.as_bytes()[0].to_ascii_lowercase() == letter,
            (Trigger::Named(expected), Key::Named(actual)) => expected == *actual,
            _ => false,
        }
    }

    fn label(self) -> String {
        let modifier = if self.modifiers == ModifiersState::CONTROL { "Ctrl" } else { "Alt" };
        let key = match self.trigger {
            Trigger::Letter(letter) => (letter.to_ascii_uppercase() as char).to_string(),
            Trigger::Named(key) => match key {
                NamedKey::Enter => "Enter", NamedKey::ArrowUp => "Up", NamedKey::ArrowDown => "Down",
                NamedKey::ArrowLeft => "Left", NamedKey::ArrowRight => "Right", NamedKey::Delete => "Delete",
                _ => unreachable!("only parsed named keys are stored"),
            }.to_owned(),
        };
        format!("{modifier}+{key}")
    }

    fn reserved(self, action: Action) -> bool {
        // Ctrl+C is the one intentional fallback after text-selection copying.
        if self.modifiers == ModifiersState::CONTROL {
            matches!(self.trigger, Trigger::Letter(b'a' | b'x' | b'v' | b'q'))
                || (self.trigger == Trigger::Letter(b'c') && action != Action::CopyPath)
        } else {
            // OS launch shortcuts are separate (and may intercept these keys).
            matches!(self.trigger, Trigger::Letter(b'f' | b'p'))
                || (cfg!(windows) && matches!(self.trigger, Trigger::Letter(b'a' | b'd' | b'o')))
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Context { Files, Passwords, PasswordEditor, Notes }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action { Locations, Parent, OpenSystem, CopyPath, DeletePassword, EditPassword, NewPassword, Generate, SaveNotes }

const SPECS: [(Action, Context, &str, &str, &str); 9] = [
    (Action::Locations, Context::Files, "files", "locations", "Ctrl+D"),
    (Action::Parent, Context::Files, "files", "parent", "Alt+Up"),
    (Action::OpenSystem, Context::Files, "files", "open_system", "Alt+Enter"),
    (Action::CopyPath, Context::Files, "files", "copy_path", "Ctrl+C"),
    (Action::DeletePassword, Context::Passwords, "passwords", "delete", "Ctrl+D"),
    (Action::EditPassword, Context::Passwords, "passwords", "edit", "Ctrl+E"),
    (Action::NewPassword, Context::Passwords, "passwords", "new", "Ctrl+N"),
    (Action::Generate, Context::PasswordEditor, "password_editor", "generate", "Ctrl+G"),
    (Action::SaveNotes, Context::Notes, "notes", "save", "Ctrl+S"),
];

pub(super) struct Bindings { chords: [Chord; SPECS.len()] }

impl Default for Bindings {
    fn default() -> Self {
        Self { chords: SPECS.map(|(_, _, _, _, value)| Chord::parse(value).expect("valid default shortcut")) }
    }
}

impl Bindings {
    fn from_item(item: Option<&toml_edit::Item>) -> io::Result<Self> {
        let mut result = Self::default();
        let invalid = || io::Error::other("Invalid or conflicting [shortcuts] configuration");
        if let Some(item) = item {
            let table = item.as_table_like().ok_or_else(invalid)?;
            for (context, group) in table.iter() {
                if !SPECS.iter().any(|spec| spec.2 == context) { return Err(invalid()); }
                for (name, value) in group.as_table_like().ok_or_else(invalid)?.iter() {
                    let i = SPECS.iter().position(|spec| spec.2 == context && spec.3 == name).ok_or_else(invalid)?;
                    let chord = value.as_str().and_then(Chord::parse).ok_or_else(invalid)?;
                    if chord.reserved(SPECS[i].0) { return Err(invalid()); }
                    result.chords[i] = chord;
                }
            }
        }
        for i in 0..SPECS.len() {
            for j in 0..i {
                if SPECS[i].1 == SPECS[j].1 && result.chords[i] == result.chords[j] {
                    return Err(invalid());
                }
            }
        }
        Ok(result)
    }

    pub(super) fn load() -> io::Result<Self> {
        Self::from_item(selio::config::shortcut_config()?.as_ref())
    }

    pub(super) fn action(&self, context: Context, key: &Key, modifiers: ModifiersState) -> Option<Action> {
        SPECS.iter().zip(&self.chords).find_map(|(&(action, scope, ..), &chord)| {
            (scope == context && chord.matches(key, modifiers)).then_some(action)
        })
    }

    pub(super) fn picker_action(&self, page: Page, key: &Key, modifiers: ModifiersState) -> Option<Action> {
        let context = match page {
            Page::Files => Context::Files,
            #[cfg(feature = "password-edit")]
            Page::Passwords => Context::Passwords,
            _ => return None,
        };
        self.action(context, key, modifiers)
    }

    pub(super) fn label(&self, action: Action) -> String {
        self.chords[SPECS.iter().position(|spec| spec.0 == action).expect("registered action")].label()
    }
}

// Fixed shortcuts are intentionally not remappable. Match *exact* modifiers.
pub(super) fn plain(event: &KeyEvent, modifiers: ModifiersState, key: NamedKey) -> bool {
    modifiers.is_empty() && event.logical_key == Key::Named(key)
}

pub(super) fn ctrl(key: &Key, modifiers: ModifiersState, letter: &str) -> bool {
    modifiers == ModifiersState::CONTROL && matches!(key, Key::Character(c) if c.eq_ignore_ascii_case(letter))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn config(text: &str) -> io::Result<Bindings> {
        let doc = text.parse::<toml_edit::DocumentMut>().unwrap();
        Bindings::from_item(doc.get("shortcuts"))
    }
    #[test]
    fn management_shortcuts_are_feature_gated_and_contextual() {
        let b = Bindings::default();
        for (letter, action) in [("e", Action::EditPassword), ("n", Action::NewPassword)] {
            let key = Key::Character(letter.into());
            assert_eq!(b.picker_action(Page::Files, &key, ModifiersState::CONTROL), None);
            assert_eq!(b.picker_action(Page::Passwords, &key, ModifiersState::CONTROL),
                if cfg!(feature = "password-edit") { Some(action) } else { None });
        }
        let override_ = config("[shortcuts.passwords]\nedit = 'Ctrl+R'\nnew = 'Ctrl+B'").unwrap();
        assert_eq!(override_.label(Action::EditPassword), "Ctrl+R");
        assert_eq!(override_.label(Action::NewPassword), "Ctrl+B");
        assert!(config("[shortcuts.passwords]\nedit = 'Ctrl+N'").is_err());
    }
    #[test]
    fn same_key_is_scoped_and_exact() {
        let b = Bindings::default();
        let d = Key::Character("D".into());
        assert_eq!(b.action(Context::Files, &d, ModifiersState::CONTROL), Some(Action::Locations));
        assert_eq!(b.action(Context::Passwords, &d, ModifiersState::CONTROL), Some(Action::DeletePassword));
        assert_eq!(b.picker_action(Page::Drives, &d, ModifiersState::CONTROL), None);
        #[cfg(not(feature = "password-edit"))]
        assert_eq!(b.picker_action(Page::Passwords, &d, ModifiersState::CONTROL), None);
        assert_eq!(b.action(Context::Files, &d, ModifiersState::CONTROL | ModifiersState::SHIFT), None);
        assert_eq!(b.action(Context::Files, &d, ModifiersState::CONTROL | ModifiersState::ALT), None);
        assert_eq!(b.action(Context::Passwords, &Key::Named(NamedKey::Delete), ModifiersState::CONTROL), None);
    }
    #[test]
    fn application_hotkeys_reserved_only_on_windows() {
        for chord in ["Alt+A", "Alt+D", "Alt+O"] {
            let text = format!("[shortcuts.files]\nlocations = '{chord}'");
            assert_eq!(config(&text).is_err(), cfg!(windows));
        }
    }
    #[test]
    fn partial_override_and_conflicts() {
        let b = config("[shortcuts.files]\nlocations = 'Alt+G'\n[shortcuts.passwords]\ndelete = 'Alt+G'").unwrap();
        assert_eq!(b.label(Action::Locations), "Alt+G");
        assert_eq!(b.label(Action::DeletePassword), "Alt+G");
        assert_eq!(b.label(Action::Parent), "Alt+Up");
        assert_eq!(b.action(Context::Files, &Key::Character("d".into()), ModifiersState::CONTROL), None);
        for text in [
            "[shortcuts.files]\nlocations = 'Alt+Up'",
            "[shortcuts.files]\nlocations = 'Ctrl+C'",
            "[shortcuts.passwords]\ndelete = 'Ctrl+Q'",
            "[shortcuts.passwords]\ndelete = 'Ctrl+C'",
            "[shortcuts.files]\nlocations = 'Ctrl+Alt+D'",
            "[shortcuts.files]\nlocations = 'D'",
            "[shortcuts.files]\nunknown = 'Alt+D'",
            "[shortcuts.unknown]\nlocations = 'Alt+D'",
        ] { assert!(config(text).is_err(), "{text}"); }
    }
}
