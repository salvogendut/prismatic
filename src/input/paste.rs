//! Bounded US keyboard typing for graphical guests; no guest clipboard service.
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use winit::keyboard::KeyCode;

const LIMIT: usize = 4096;
const INTERVAL: Duration = Duration::from_millis(40);

pub(super) struct Paste {
    keys: VecDeque<(KeyCode, bool)>,
    due: Instant,
}

impl Paste {
    pub fn new(text: &str, now: Instant) -> Result<Self, String> {
        if text.is_empty() {
            return Err("The host clipboard is empty.".into());
        }
        if text.len() > LIMIT {
            return Err("Paste is too large; paste at most 4 KiB at a time.".into());
        }
        // Validate the entire text before releasing any keys or sending input.
        let mut keys = VecDeque::new();
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            let ch = if ch == '\r' {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                '\n'
            } else {
                ch
            };
            keys.push_back(us_key(ch).ok_or_else(|| {
                format!(
                    "Cannot paste U+{:04X}; graphical paste supports ASCII, tabs and newlines.",
                    ch as u32
                )
            })?);
        }
        Ok(Self {
            keys,
            due: now + INTERVAL,
        })
    }

    pub fn remaining(&self) -> usize {
        self.keys.len()
    }

    pub fn next(&mut self, now: Instant) -> Option<(KeyCode, bool)> {
        if now < self.due {
            return None;
        }
        // Never catch up in a burst after a slow frame or suspended host.
        self.due = now + INTERVAL;
        self.keys.pop_front()
    }
}

fn us_key(ch: char) -> Option<(KeyCode, bool)> {
    use KeyCode::*;
    const LETTERS: [KeyCode; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO,
        KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    const SYMBOLS: [KeyCode; 21] = [
        Backquote,
        Digit1,
        Digit2,
        Digit3,
        Digit4,
        Digit5,
        Digit6,
        Digit7,
        Digit8,
        Digit9,
        Digit0,
        Minus,
        Equal,
        BracketLeft,
        BracketRight,
        Backslash,
        Semicolon,
        Quote,
        Comma,
        Period,
        Slash,
    ];
    if ch.is_ascii_alphabetic() {
        return Some((
            LETTERS[(ch.to_ascii_lowercase() as u8 - b'a') as usize],
            ch.is_ascii_uppercase(),
        ));
    }
    for (symbols, shifted) in [
        ("`1234567890-=[]\\;',./", false),
        ("~!@#$%^&*()_+{}|:\"<>?", true),
    ] {
        if let Some(index) = symbols.chars().position(|c| c == ch) {
            return Some((SYMBOLS[index], shifted));
        }
    }
    Some((
        match ch {
            ' ' => Space,
            '\t' => Tab,
            '\n' => Enter,
            _ => return None,
        },
        false,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_validation_is_atomic_and_newlines_are_normalized() {
        let now = Instant::now();
        for text in [
            "",
            "hello é",
            "hello\x1b[31m",
            "a\0b",
            "a\x7fb",
            &"x".repeat(4097),
        ] {
            assert!(Paste::new(text, now).is_err(), "{text:?}");
        }
        let p = Paste::new("A!a\r\nb\rc\n\t", now).unwrap();
        assert_eq!(
            p.keys,
            [
                (KeyCode::KeyA, true),
                (KeyCode::Digit1, true),
                (KeyCode::KeyA, false),
                (KeyCode::Enter, false),
                (KeyCode::KeyB, false),
                (KeyCode::Enter, false),
                (KeyCode::KeyC, false),
                (KeyCode::Enter, false),
                (KeyCode::Tab, false),
            ]
        );
        for ch in ' '..='~' {
            assert!(us_key(ch).is_some(), "{ch:?}");
        }
        assert_eq!(
            Paste::new(&"x".repeat(4096), now).unwrap().remaining(),
            4096
        );
    }

    #[test]
    fn delayed_ticks_never_flush_the_queue_in_a_burst() {
        let now = Instant::now();
        let mut p = Paste::new("abc", now).unwrap();
        assert!(p.next(now).is_none());
        assert_eq!(p.next(now + INTERVAL), Some((KeyCode::KeyA, false)));
        assert!(p.next(now + INTERVAL).is_none());
        let late = now + Duration::from_secs(60);
        assert_eq!(p.next(late), Some((KeyCode::KeyB, false)));
        assert!(p.next(late).is_none());
        assert_eq!(p.remaining(), 1);
    }
}
