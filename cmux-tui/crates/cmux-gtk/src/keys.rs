//! GDK key events to the session's key-chord names.
//!
//! Text goes through the input method and is written as text. Everything the
//! input method does not turn into text (Enter, arrows, Ctrl chords) is sent
//! as a named chord so the session encodes it for the terminal's current
//! modes with the same encoder the TUI uses.

use gtk::gdk::{Key, ModifierType};

/// The chord for one key press, or `None` when the key carries no input of
/// its own (a bare modifier, or a key this frontend does not map).
pub fn chord(key: Key, state: ModifierType) -> Option<String> {
    let ctrl = state.contains(ModifierType::CONTROL_MASK);
    let alt = state.contains(ModifierType::ALT_MASK);
    let shift = state.contains(ModifierType::SHIFT_MASK);

    if key == Key::ISO_Left_Tab {
        return Some(with_modifiers("backtab", ctrl, alt, false));
    }
    if let Some(name) = named(key) {
        return Some(with_modifiers(name, ctrl, alt, shift));
    }
    if !ctrl && !alt {
        return None;
    }
    let character = key.to_unicode()?;
    if character.is_control() {
        return None;
    }
    let lower: String = character.to_lowercase().collect();
    Some(with_modifiers(&lower, ctrl, alt, false))
}

fn with_modifiers(name: &str, ctrl: bool, alt: bool, shift: bool) -> String {
    let mut chord = String::new();
    if ctrl {
        chord.push_str("ctrl+");
    }
    if alt {
        chord.push_str("alt+");
    }
    if shift {
        chord.push_str("shift+");
    }
    chord.push_str(name);
    chord
}

fn named(key: Key) -> Option<&'static str> {
    Some(match key {
        Key::Return | Key::KP_Enter => "enter",
        Key::Tab => "tab",
        Key::Escape => "escape",
        Key::BackSpace => "backspace",
        Key::Delete | Key::KP_Delete => "delete",
        Key::Insert | Key::KP_Insert => "insert",
        Key::Up | Key::KP_Up => "up",
        Key::Down | Key::KP_Down => "down",
        Key::Left | Key::KP_Left => "left",
        Key::Right | Key::KP_Right => "right",
        Key::Home | Key::KP_Home => "home",
        Key::End | Key::KP_End => "end",
        Key::Page_Up | Key::KP_Page_Up => "pageup",
        Key::Page_Down | Key::KP_Page_Down => "pagedown",
        Key::F1 => "f1",
        Key::F2 => "f2",
        Key::F3 => "f3",
        Key::F4 => "f4",
        Key::F5 => "f5",
        Key::F6 => "f6",
        Key::F7 => "f7",
        Key::F8 => "f8",
        Key::F9 => "f9",
        Key::F10 => "f10",
        Key::F11 => "f11",
        Key::F12 => "f12",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_is_left_to_the_input_method() {
        assert_eq!(chord(Key::a, ModifierType::empty()), None);
        assert_eq!(chord(Key::A, ModifierType::SHIFT_MASK), None);
    }

    #[test]
    fn named_keys_carry_their_modifiers() {
        assert_eq!(chord(Key::Return, ModifierType::empty()).as_deref(), Some("enter"));
        assert_eq!(
            chord(Key::Left, ModifierType::CONTROL_MASK | ModifierType::SHIFT_MASK).as_deref(),
            Some("ctrl+shift+left")
        );
        assert_eq!(chord(Key::ISO_Left_Tab, ModifierType::SHIFT_MASK).as_deref(), Some("backtab"));
    }

    #[test]
    fn control_and_alt_chords_use_the_lowercase_key() {
        assert_eq!(chord(Key::c, ModifierType::CONTROL_MASK).as_deref(), Some("ctrl+c"));
        assert_eq!(chord(Key::X, ModifierType::ALT_MASK).as_deref(), Some("alt+x"));
        assert_eq!(chord(Key::Control_L, ModifierType::CONTROL_MASK), None);
    }
}
