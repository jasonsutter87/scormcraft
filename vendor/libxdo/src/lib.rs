//! Pressing Ctrl and a key, for the Edit menu on Linux.
//!
//! muda (Dioxus's menus) does Copy, Cut, Paste and Select all by having the C
//! library libxdo press the keys. Linking to it made SCORMCraft need
//! `libxdo.so.3` to start, which Fedora no longer has. This asks the X server
//! itself, and has only what muda calls.

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt as _, KEY_PRESS_EVENT, KEY_RELEASE_EVENT};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

const CONTROL_L: u32 = 0xffe3;

#[derive(Debug)]
pub struct Error;

pub struct XDo {
    connection: RustConnection,
    root: u32,
}

impl XDo {
    pub fn new(display: Option<&str>) -> Result<XDo, Error> {
        let (connection, screen) = x11rb::connect(display).map_err(|_| Error)?;
        let root = connection.setup().roots.get(screen).ok_or(Error)?.root;
        Ok(XDo { connection, root })
    }

    /// `ctrl+` and one letter, in either case, is all there is here.
    pub fn send_keysequence(&self, sequence: &str, _delay_microsecs: u32) -> Result<(), Error> {
        let letter = letter(sequence).ok_or(Error)?;
        self.press(letter).map_err(|_| Error)
    }

    fn press(&self, letter: u32) -> Result<(), Box<dyn std::error::Error>> {
        let c = &self.connection;
        let (first, last) = (c.setup().min_keycode, c.setup().max_keycode);
        let map = c.get_keyboard_mapping(first, last - first + 1)?.reply()?;
        let each = usize::from(map.keysyms_per_keycode).max(1);
        let code = |sym: u32| map.keysyms.chunks(each).position(|syms| syms.contains(&sym)).map(|i| first + i as u8).ok_or("no such key");
        let (ctrl, key) = (code(CONTROL_L)?, code(letter)?);
        for (event, code) in [(KEY_PRESS_EVENT, ctrl), (KEY_PRESS_EVENT, key), (KEY_RELEASE_EVENT, key), (KEY_RELEASE_EVENT, ctrl)] {
            c.xtest_fake_input(event, code, 0, self.root, 0, 0, 0)?;
        }
        // Answered once the server has done all of the above.
        c.get_input_focus()?.reply()?;
        Ok(())
    }
}

/// The key symbol of the letter in `ctrl+c`: the same number as its character.
fn letter(sequence: &str) -> Option<u32> {
    let mut rest = sequence.strip_prefix("ctrl+")?.chars();
    let c = rest.next().filter(char::is_ascii_alphabetic)?;
    rest.next().is_none().then(|| u32::from(c.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use x11rb::protocol::xproto::{CreateWindowAux, EventMask, InputFocus, WindowClass};
    use x11rb::protocol::Event;

    #[test]
    fn only_ctrl_and_a_letter() {
        assert_eq!(letter("ctrl+c"), Some(0x63));
        assert_eq!(letter("ctrl+X"), Some(0x78));
        for bad in ["c", "ctrl+", "ctrl+cc", "alt+c", "ctrl+1"] {
            assert_eq!(letter(bad), None, "{bad}");
        }
    }

    /// Needs an X server: `xvfb-run cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn the_window_in_front_gets_the_keys() {
        let (c, screen) = x11rb::connect(None).unwrap();
        let root = c.setup().roots[screen].root;
        let win = c.generate_id().unwrap();
        c.create_window(0, win, root, 0, 0, 50, 50, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new().event_mask(EventMask::KEY_PRESS | EventMask::EXPOSURE)).unwrap();
        c.map_window(win).unwrap();
        c.flush().unwrap();
        while !matches!(c.wait_for_event().unwrap(), Event::Expose(_)) {}
        c.set_input_focus(InputFocus::PARENT, win, 0u32).unwrap().check().unwrap();

        for sequence in ["ctrl+c", "ctrl+X", "ctrl+v", "ctrl+a"] {
            XDo::new(None).unwrap().send_keysequence(sequence, 0).unwrap();
            let mut pressed = Vec::new();
            while pressed.len() < 2 {
                if let Event::KeyPress(e) = c.wait_for_event().unwrap() {
                    let sym = c.get_keyboard_mapping(e.detail, 1).unwrap().reply().unwrap().keysyms[0];
                    pressed.push((sym, u16::from(e.state) & 4 != 0));
                }
            }
            assert_eq!(pressed, [(CONTROL_L, false), (letter(sequence).unwrap(), true)], "{sequence}");
        }
    }
}
