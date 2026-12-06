//! Key rebinding screen (TODO J15), opened from OPTIONS. Each cell is a game key (the key the
//! buttons and the help name); click it, press the key you want to use for it, and the pair
//! is saved as a `key.<game key> = <your key>` line in the options file. Backspace or Delete
//! while a cell waits puts the key back; Escape cancels.

use crate::hud::{self, Button, Look, Rect};
use crate::render::{Frame, Input, Key, P2, key_name};
use crate::settings::Settings;
use crate::style;

/// Game keys that can be rebound: the letters and the punctuation the game's hotkeys use.
pub const BINDABLE: [Key; 36] = [
    Key::Char('a'),
    Key::Char('b'),
    Key::Char('c'),
    Key::Char('d'),
    Key::Char('e'),
    Key::Char('f'),
    Key::Char('g'),
    Key::Char('h'),
    Key::Char('i'),
    Key::Char('j'),
    Key::Char('k'),
    Key::Char('l'),
    Key::Char('m'),
    Key::Char('n'),
    Key::Char('o'),
    Key::Char('p'),
    Key::Char('q'),
    Key::Char('r'),
    Key::Char('s'),
    Key::Char('t'),
    Key::Char('u'),
    Key::Char('v'),
    Key::Char('w'),
    Key::Char('x'),
    Key::Char('y'),
    Key::Char('z'),
    Key::Space,
    Key::Tab,
    Key::Minus,
    Key::Equal,
    Key::LeftBracket,
    Key::RightBracket,
    Key::Char(','),
    Key::Char('.'),
    Key::Delete,
    Key::Enter,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeysAction {
    Cell(usize),
    Reset,
    Back,
}

/// The screen's state: the cell waiting for a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeysScreen {
    pub waiting: Option<usize>,
    pub over_pause: bool,
}

const COLS: usize = 4;
const CELL_H: f32 = 30.0;
const GAP: f32 = 6.0;

fn frame(screen: P2) -> Rect {
    let rows = BINDABLE.len().div_ceil(COLS) as f32;
    crate::menu::modal(screen, 780.0, 130.0 + rows * (CELL_H + GAP) + 70.0)
}

impl KeysScreen {
    pub fn buttons(&self, screen: P2, s: &Settings) -> Vec<Button<KeysAction>> {
        let r = frame(screen);
        let w = (r.w - 40.0 - (COLS as f32 - 1.0) * GAP) / COLS as f32;
        let mut out = Vec::new();
        for (k, key) in BINDABLE.iter().enumerate() {
            let (col, row) = ((k % COLS) as f32, (k / COLS) as f32);
            let rect = Rect::new(r.x + 20.0 + col * (w + GAP), r.y + 100.0 + row * (CELL_H + GAP), w, CELL_H);
            let phys = s.keys.iter().find(|(d, _)| d == key).map(|(_, p)| *p);
            let value = if self.waiting == Some(k) {
                "PRESS A KEY".to_owned()
            } else {
                phys.map_or(String::new(), |p| format!("USE {}", key_name(p)))
            };
            out.push(
                Button::new(rect, Look::Row, key_name(*key), KeysAction::Cell(k))
                    .value(value)
                    .active(self.waiting == Some(k) || phys.is_some())
                    .tip("CLICK, THEN PRESS THE KEY YOU WANT TO USE FOR THIS GAME KEY (BACKSPACE RESTORES IT)"),
            );
        }
        let y = r.y + r.h - 20.0 - 38.0;
        out.push(Button::new(Rect::new(r.x + 20.0, y, 200.0, 38.0), Look::Menu, "RESET ALL", KeysAction::Reset));
        out.push(
            Button::new(Rect::new(r.x + r.w - 220.0, y, 200.0, 38.0), Look::Menu, "BACK", KeysAction::Back).key("ESC"),
        );
        out
    }

    /// One frame. Returns (close, settings changed).
    pub fn update(&mut self, inp: &Input, s: &mut Settings) -> (bool, bool) {
        if let Some(k) = self.waiting {
            if inp.hit(Key::Escape) {
                self.waiting = None;
                return (false, false);
            }
            let game = BINDABLE[k];
            if inp.hit(Key::Backspace) || inp.hit(Key::Delete) && game != Key::Delete {
                s.rebind(game, None);
                self.waiting = None;
                return (false, true);
            }
            if let Some(&p) = inp.raw.iter().find(|p| **p != Key::Escape) {
                s.rebind(game, Some(p));
                self.waiting = None;
                return (false, true);
            }
        }
        let b = self.buttons(inp.screen, s);
        let a = hud::clicked(&b, inp.mouse, inp.left_pressed);
        if self.waiting.is_none() && inp.hit(Key::Escape) {
            return (true, false);
        }
        match a {
            Some(KeysAction::Cell(k)) => self.waiting = Some(k),
            Some(KeysAction::Reset) => {
                s.keys.clear();
                return (false, true);
            }
            Some(KeysAction::Back) => return (true, false),
            None => {}
        }
        (false, false)
    }

    pub fn draw(&self, f: &mut Frame, inp: &Input, s: &Settings) {
        let screen = inp.screen;
        let r = frame(screen);
        f.rect(0.0, 0.0, screen[0], screen[1], crate::render::Rgba(0, 0, 0, 120));
        hud::panel(f, r);
        f.text("KEYS", r.x + 20.0, r.y + 20.0, style::FONT_L, style::AMBER);
        f.text(
            "CLICK A GAME KEY, THEN PRESS THE KEY YOU WANT FOR IT. SAVED AT ONCE",
            r.x + 20.0,
            r.y + 46.0,
            style::FONT_S,
            style::TEXT_DIM,
        );
        f.text(
            "BUTTONS, TOOLTIPS AND F7 HELP SHOW THE REBOUND KEY. ESC CANCELS A WAITING CELL",
            r.x + 20.0,
            r.y + 64.0,
            style::FONT_S,
            style::TEXT_DIM,
        );
        let b = self.buttons(screen, s);
        crate::menu::draw_buttons(f, &b, inp.mouse, screen);
    }
}
