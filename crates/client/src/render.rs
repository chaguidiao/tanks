//! The only module that touches raylib (CLAUDE.md rule 1). Everything else in the client uses
//! these plain types: screen-space drawing calls, an input snapshot and texture handles.

use raylib::ffi;
use raylib::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl From<Rgba> for Color {
    fn from(c: Rgba) -> Self {
        Color::new(c.0, c.1, c.2, c.3)
    }
}

pub type P2 = [f32; 2];

fn v(p: P2) -> Vector2 {
    Vector2::new(p[0], p[1])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Space,
    Tab,
    Enter,
    Escape,
    Backspace,
    Up,
    Down,
    Left,
    Right,
    F(u8),
    Num(u8),
    Char(char),
    LeftBracket,
    RightBracket,
    Minus,
    Equal,
    Delete,
    PageUp,
    PageDown,
}

#[derive(Debug, Clone, Default)]
pub struct Input {
    pub mouse: P2,
    pub wheel: f32,
    pub left_pressed: bool,
    pub left_down: bool,
    pub left_released: bool,
    pub right_pressed: bool,
    pub right_down: bool,
    pub right_released: bool,
    pub middle_down: bool,
    pub mouse_delta: P2,
    pub ctrl: bool,
    pub shift: bool,
    /// Keys pressed this frame.
    pub pressed: Vec<Key>,
    /// Keys held down (navigation keys only).
    pub held: Vec<Key>,
    pub screen: P2,
    pub frame_time: f32,
    /// Physical keys pressed this frame, before rebinding (the key rebinding screen).
    pub raw: Vec<Key>,
    /// Printable ASCII typed this frame, as the keyboard layout gives it (text fields).
    pub typed: Vec<char>,
    /// Clipboard text when Ctrl+V was pressed this frame (text fields).
    pub paste: Option<String>,
}

impl Input {
    pub fn hit(&self, k: Key) -> bool {
        self.pressed.contains(&k)
    }
    pub fn down(&self, k: Key) -> bool {
        self.held.contains(&k)
    }
}

pub struct Tex {
    t: Texture2D,
    pub w: usize,
    pub h: usize,
}

pub struct Gfx {
    // Declared before `rl`: fonts are unloaded before the window closes.
    fonts: Fonts,
    rl: RaylibHandle,
    thread: RaylibThread,
    fullscreen: bool,
    /// Window size to return to when leaving fullscreen.
    windowed: (i32, i32),
    /// UI scale (J3): everything is drawn through a scale matrix and the layout sees a screen
    /// `1 / scale` the window's size.
    scale: f32,
    /// Loaded sounds (J4): per sound, a few aliases so shots can overlap; empty without an audio
    /// device.
    sounds: Vec<Vec<ffi::Sound>>,
    next_voice: Vec<usize>,
}

impl Drop for Gfx {
    fn drop(&mut self) {
        if self.sounds.is_empty() {
            return;
        }
        // SAFETY: handles loaded by `init_audio`; aliases before their base, then the device.
        unsafe {
            for voices in self.sounds.drain(..) {
                for a in &voices[1..] {
                    ffi::UnloadSoundAlias(*a);
                }
                ffi::UnloadSound(voices[0]);
            }
            ffi::CloseAudioDevice();
        }
    }
}

// ---------------------------------------------------------------- key rebinding (J3)

/// Rebound keys: (the key the game expects, the key the player presses).
static REMAP: std::sync::RwLock<Vec<(Key, Key)>> = std::sync::RwLock::new(Vec::new());

/// Set the rebindings (from the options file).
pub fn set_key_remap(pairs: Vec<(Key, Key)>) {
    if let Ok(mut r) = REMAP.write() {
        *r = pairs;
    }
}

/// What a pressed physical key means to the game: its rebinding, itself, or nothing when the key
/// it stands for was moved elsewhere.
fn logical(k: Key) -> Option<Key> {
    let r = REMAP.read().map(|r| r.clone()).unwrap_or_default();
    if let Some(&(d, _)) = r.iter().find(|(_, p)| *p == k) {
        return Some(d);
    }
    if r.iter().any(|(d, _)| *d == k) { None } else { Some(k) }
}

/// Parse a key name as written in the options file and on buttons ("m", "F9", "SPACE").
pub fn parse_key(s: &str) -> Option<Key> {
    let l = s.trim().to_lowercase();
    Some(match l.as_str() {
        "space" => Key::Space,
        "tab" => Key::Tab,
        "enter" => Key::Enter,
        "esc" | "escape" => Key::Escape,
        "backspace" => Key::Backspace,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "del" | "delete" => Key::Delete,
        "pgup" => Key::PageUp,
        "pgdn" => Key::PageDown,
        "[" => Key::LeftBracket,
        "]" => Key::RightBracket,
        "-" => Key::Minus,
        "=" => Key::Equal,
        _ if l.len() >= 2 && l.starts_with('f') && l[1..].parse::<u8>().is_ok() => Key::F(l[1..].parse().ok()?),
        _ if l.len() == 1 => {
            let c = l.chars().next()?;
            if let Some(d) = c.to_digit(10) { Key::Num(d as u8) } else { Key::Char(c) }
        }
        _ => return None,
    })
}

/// A key's label as buttons show it.
pub fn key_name(k: Key) -> String {
    match k {
        Key::Space => "SPACE".into(),
        Key::Tab => "TAB".into(),
        Key::Enter => "ENTER".into(),
        Key::Escape => "ESC".into(),
        Key::Backspace => "BACKSPACE".into(),
        Key::Up => "UP".into(),
        Key::Down => "DOWN".into(),
        Key::Left => "LEFT".into(),
        Key::Right => "RIGHT".into(),
        Key::F(n) => format!("F{n}"),
        Key::Num(n) => format!("{n}"),
        Key::Char(c) => c.to_uppercase().collect(),
        Key::LeftBracket => "[".into(),
        Key::RightBracket => "]".into(),
        Key::Minus => "-".into(),
        Key::Equal => "=".into(),
        Key::Delete => "DEL".into(),
        Key::PageUp => "PGUP".into(),
        Key::PageDown => "PGDN".into(),
    }
}

/// The label a button shows for its key, after rebinding.
pub fn shown_key(label: &str) -> std::borrow::Cow<'_, str> {
    let r = REMAP.read().map(|r| r.clone()).unwrap_or_default();
    if r.is_empty() {
        return label.into();
    }
    match parse_key(label).and_then(|d| r.iter().find(|(x, _)| *x == d).map(|&(_, p)| p)) {
        Some(p) => key_name(p).into(),
        None => label.into(),
    }
}

/// UI font sizes (logical px, as used by `style::FONT*`) that get their own glyph atlas.
const FONT_SIZES: &[i32] = &[8, 9, 10, 11, 12, 13, 14, 16, 18, 20, 24, 32, 48];

/// Glyphs in the atlas: printable ASCII plus the few symbols the UI prints.
const FONT_CHARS: &str =
    " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~°·×–—→≤≥²³";

/// TrueType UI font, one atlas per logical size, rasterised at the pixel size whose character
/// advance matches raylib's built-in font (layouts were made with it) and shifted so capitals
/// sit where the built-in font puts them. Empty = built-in font.
#[derive(Default)]
struct Fonts {
    faces: Vec<Face>,
}

struct Face {
    logical: i32,
    px: f32,
    dy: f32,
    font: Font,
}

/// Top and height (px) of the inked part of `H`, at the font's base size.
fn cap_box(font: &impl AsRef<ffi::Font>) -> (f32, f32) {
    // SAFETY: plain value calls on a loaded font.
    unsafe {
        let g = ffi::GetGlyphInfo(*font.as_ref(), 'H' as i32);
        let b = ffi::GetImageAlphaBorder(g.image, 0.25);
        (g.offsetY as f32 + b.y, b.height)
    }
}

impl Fonts {
    fn face(&self, size: i32) -> Option<&Face> {
        self.faces.iter().min_by_key(|f| (f.logical - size).abs())
    }

    /// Text of logical `size` at UI scale `sc`: the atlas nearest the scaled pixel size, that
    /// size, and the vertical offset; widths are the unscaled ones times `sc`.
    fn scaled(&self, size: i32, sc: f32) -> Option<(&Font, f32, f32)> {
        let f = self.face(size)?;
        let px = f.px * size as f32 / f.logical as f32 * sc;
        let g = self.faces.iter().min_by(|a, b| (a.px - px).abs().total_cmp(&(b.px - px).abs()))?;
        Some((&g.font, px, f.dy * sc))
    }
}

const KEYMAP: &[(KeyboardKey, Key)] = &[
    (KeyboardKey::KEY_SPACE, Key::Space),
    (KeyboardKey::KEY_TAB, Key::Tab),
    (KeyboardKey::KEY_ENTER, Key::Enter),
    (KeyboardKey::KEY_ESCAPE, Key::Escape),
    (KeyboardKey::KEY_BACKSPACE, Key::Backspace),
    (KeyboardKey::KEY_UP, Key::Up),
    (KeyboardKey::KEY_DOWN, Key::Down),
    (KeyboardKey::KEY_LEFT, Key::Left),
    (KeyboardKey::KEY_RIGHT, Key::Right),
    (KeyboardKey::KEY_LEFT_BRACKET, Key::LeftBracket),
    (KeyboardKey::KEY_RIGHT_BRACKET, Key::RightBracket),
    (KeyboardKey::KEY_MINUS, Key::Minus),
    (KeyboardKey::KEY_EQUAL, Key::Equal),
    (KeyboardKey::KEY_F1, Key::F(1)),
    (KeyboardKey::KEY_F2, Key::F(2)),
    (KeyboardKey::KEY_F3, Key::F(3)),
    (KeyboardKey::KEY_F4, Key::F(4)),
    (KeyboardKey::KEY_F5, Key::F(5)),
    (KeyboardKey::KEY_F6, Key::F(6)),
    (KeyboardKey::KEY_F7, Key::F(7)),
    (KeyboardKey::KEY_F8, Key::F(8)),
    (KeyboardKey::KEY_F9, Key::F(9)),
    (KeyboardKey::KEY_F10, Key::F(10)),
    (KeyboardKey::KEY_F11, Key::F(11)),
    (KeyboardKey::KEY_ZERO, Key::Num(0)),
    (KeyboardKey::KEY_ONE, Key::Num(1)),
    (KeyboardKey::KEY_TWO, Key::Num(2)),
    (KeyboardKey::KEY_THREE, Key::Num(3)),
    (KeyboardKey::KEY_FOUR, Key::Num(4)),
    (KeyboardKey::KEY_FIVE, Key::Num(5)),
    (KeyboardKey::KEY_SIX, Key::Num(6)),
    (KeyboardKey::KEY_SEVEN, Key::Num(7)),
    (KeyboardKey::KEY_EIGHT, Key::Num(8)),
    (KeyboardKey::KEY_NINE, Key::Num(9)),
    (KeyboardKey::KEY_A, Key::Char('a')),
    (KeyboardKey::KEY_B, Key::Char('b')),
    (KeyboardKey::KEY_D, Key::Char('d')),
    (KeyboardKey::KEY_E, Key::Char('e')),
    (KeyboardKey::KEY_F, Key::Char('f')),
    (KeyboardKey::KEY_G, Key::Char('g')),
    (KeyboardKey::KEY_L, Key::Char('l')),
    (KeyboardKey::KEY_M, Key::Char('m')),
    (KeyboardKey::KEY_N, Key::Char('n')),
    (KeyboardKey::KEY_P, Key::Char('p')),
    (KeyboardKey::KEY_R, Key::Char('r')),
    (KeyboardKey::KEY_T, Key::Char('t')),
    (KeyboardKey::KEY_V, Key::Char('v')),
    (KeyboardKey::KEY_X, Key::Char('x')),
    (KeyboardKey::KEY_DELETE, Key::Delete),
    (KeyboardKey::KEY_PAGE_UP, Key::PageUp),
    (KeyboardKey::KEY_PAGE_DOWN, Key::PageDown),
    (KeyboardKey::KEY_I, Key::Char('i')),
    (KeyboardKey::KEY_H, Key::Char('h')),
    (KeyboardKey::KEY_K, Key::Char('k')),
    (KeyboardKey::KEY_O, Key::Char('o')),
    (KeyboardKey::KEY_U, Key::Char('u')),
    (KeyboardKey::KEY_C, Key::Char('c')),
    (KeyboardKey::KEY_S, Key::Char('s')),
    (KeyboardKey::KEY_W, Key::Char('w')),
    (KeyboardKey::KEY_Y, Key::Char('y')),
    (KeyboardKey::KEY_Z, Key::Char('z')),
    (KeyboardKey::KEY_Q, Key::Char('q')),
    (KeyboardKey::KEY_J, Key::Char('j')),
    (KeyboardKey::KEY_COMMA, Key::Char(',')),
    (KeyboardKey::KEY_PERIOD, Key::Char('.')),
    (KeyboardKey::KEY_SLASH, Key::Char('/')),
];

const HELD: &[(KeyboardKey, Key)] = &[
    (KeyboardKey::KEY_UP, Key::Up),
    (KeyboardKey::KEY_DOWN, Key::Down),
    (KeyboardKey::KEY_LEFT, Key::Left),
    (KeyboardKey::KEY_RIGHT, Key::Right),
];

impl Gfx {
    pub fn open(w: i32, h: i32, title: &str, hidden: bool) -> Self {
        raylib::core::logging::set_trace_log(TraceLogLevel::LOG_WARNING);
        let mut b = raylib::init();
        b.size(w, h).title(title).resizable().msaa_4x().vsync();
        let (mut rl, thread) = b.build();
        if hidden {
            // Screenshot runs: keep going even without focus.
            rl.set_target_fps(0);
        } else {
            rl.set_target_fps(60);
        }
        rl.set_exit_key(None);
        Self {
            fonts: Fonts::default(),
            rl,
            thread,
            fullscreen: false,
            windowed: (w, h),
            scale: 1.0,
            sounds: Vec::new(),
            next_voice: Vec::new(),
        }
    }

    /// Borderless fullscreen on the current monitor (no video-mode change), or back to a window.
    pub fn set_fullscreen(&mut self, on: bool) {
        if on == self.fullscreen {
            return;
        }
        if on {
            self.windowed = (self.rl.get_screen_width(), self.rl.get_screen_height());
        }
        self.rl.toggle_borderless_windowed();
        if !on {
            self.rl.set_window_size(self.windowed.0, self.windowed.1);
        }
        self.fullscreen = on;
    }

    /// Frame-rate cap; 0 = vsync only.
    pub fn set_fps(&mut self, cap: u32) {
        self.rl.set_target_fps(cap);
    }

    /// Go back to raylib's built-in font (options screen).
    pub fn builtin_font(&mut self) {
        self.fonts.faces.clear();
    }

    /// Use a TrueType font for all UI text; on failure the built-in font stays.
    pub fn load_font(&mut self, path: &std::path::Path) -> Result<(), String> {
        let file = path.to_str().ok_or("font path is not UTF-8")?;
        let probe = self.rl.load_font_ex(&self.thread, file, 64, Some(FONT_CHARS)).map_err(|e| e.to_string())?;
        let adv = probe.measure_text("0000000000", 64.0, 0.0).x / 640.0;
        let default = self.rl.get_font_default();
        let (d_top, d_h) = cap_box(&default);
        let d_base = default.base_size() as f32;
        let mut faces = Vec::new();
        for &size in FONT_SIZES {
            let want = self.rl.measure_text("0000000000", size) as f32 / 10.0;
            let px = (want / adv).round().max(6.0);
            let font =
                self.rl.load_font_ex(&self.thread, file, px as i32, Some(FONT_CHARS)).map_err(|e| e.to_string())?;
            // Bilinear: at a scaled UI the glyphs land on fractional pixels, and point
            // sampling drops thin strokes there; at the atlas size and whole pixels it is exact.
            // SAFETY: a texture owned by the just-loaded font.
            unsafe { ffi::SetTextureFilter(font.texture, ffi::TextureFilter::TEXTURE_FILTER_BILINEAR as i32) };
            let (top, h) = cap_box(&font);
            let scale = size.max(10) as f32 / d_base;
            let dy = ((d_top + d_h / 2.0) * scale - (top + h / 2.0)).round();
            faces.push(Face { logical: size, px, dy, font });
        }
        self.fonts.faces = faces;
        Ok(())
    }

    pub fn should_close(&self) -> bool {
        self.rl.window_should_close()
    }

    /// Open the audio device and load sounds from in-memory WAV files; without a device (a
    /// headless run) nothing is loaded and `play` does nothing.
    pub fn init_audio(&mut self, wavs: &[Vec<u8>]) {
        // SAFETY: raylib audio calls on the main thread; buffers outlive the load calls.
        unsafe {
            ffi::InitAudioDevice();
            if !ffi::IsAudioDeviceReady() {
                return;
            }
            for w in wavs {
                let wave = ffi::LoadWaveFromMemory(c".wav".as_ptr(), w.as_ptr(), w.len() as i32);
                let base = ffi::LoadSoundFromWave(wave);
                ffi::UnloadWave(wave);
                let mut voices = vec![base];
                for _ in 0..3 {
                    voices.push(ffi::LoadSoundAlias(base));
                }
                self.sounds.push(voices);
                self.next_voice.push(0);
            }
        }
    }

    /// Play sound `id` (index in the list given to `init_audio`) at `volume` 0..1.
    pub fn play(&mut self, id: usize, volume: f32) {
        let Some(voices) = self.sounds.get(id) else { return };
        if volume <= 0.01 {
            return;
        }
        let k = self.next_voice[id];
        self.next_voice[id] = (k + 1) % voices.len();
        // SAFETY: a loaded sound handle owned by this struct.
        unsafe {
            ffi::SetSoundVolume(voices[k], volume.clamp(0.0, 1.0));
            ffi::PlaySound(voices[k]);
        }
    }

    /// Keep sound `id` playing in a loop at `volume` while `on`, else stop it (TODO V4 menu music).
    pub fn loop_sound(&mut self, id: usize, on: bool, volume: f32) {
        let Some(voices) = self.sounds.get(id) else { return };
        let s = voices[0];
        // SAFETY: a loaded sound handle owned by this struct.
        unsafe {
            let playing = ffi::IsSoundPlaying(s);
            if on && volume > 0.01 {
                ffi::SetSoundVolume(s, volume.clamp(0.0, 1.0));
                if !playing {
                    ffi::PlaySound(s);
                }
            } else if playing {
                ffi::StopSound(s);
            }
        }
    }

    /// UI scale (0.75–2): the whole frame is drawn through a scale matrix.
    pub fn set_scale(&mut self, s: f32) {
        self.scale = s.clamp(0.5, 3.0);
    }

    pub fn input(&mut self) -> Input {
        let sc = self.scale;
        let rl = &mut self.rl;
        let m = rl.get_mouse_position();
        let d = rl.get_mouse_delta();
        let (m, d) = (Vector2::new(m.x / sc, m.y / sc), Vector2::new(d.x / sc, d.y / sc));
        let mut inp = Input {
            mouse: [m.x, m.y],
            wheel: rl.get_mouse_wheel_move(),
            left_pressed: rl.is_mouse_button_pressed(MouseButton::MOUSE_BUTTON_LEFT),
            left_down: rl.is_mouse_button_down(MouseButton::MOUSE_BUTTON_LEFT),
            left_released: rl.is_mouse_button_released(MouseButton::MOUSE_BUTTON_LEFT),
            right_pressed: rl.is_mouse_button_pressed(MouseButton::MOUSE_BUTTON_RIGHT),
            right_down: rl.is_mouse_button_down(MouseButton::MOUSE_BUTTON_RIGHT),
            right_released: rl.is_mouse_button_released(MouseButton::MOUSE_BUTTON_RIGHT),
            middle_down: rl.is_mouse_button_down(MouseButton::MOUSE_BUTTON_MIDDLE),
            mouse_delta: [d.x, d.y],
            ctrl: rl.is_key_down(KeyboardKey::KEY_LEFT_CONTROL) || rl.is_key_down(KeyboardKey::KEY_RIGHT_CONTROL),
            shift: rl.is_key_down(KeyboardKey::KEY_LEFT_SHIFT) || rl.is_key_down(KeyboardKey::KEY_RIGHT_SHIFT),
            screen: [rl.get_screen_width() as f32 / sc, rl.get_screen_height() as f32 / sc],
            frame_time: rl.get_frame_time(),
            ..Default::default()
        };
        for &(rk, k) in KEYMAP {
            if rl.is_key_pressed(rk) {
                inp.raw.push(k);
                if let Some(k) = logical(k) {
                    inp.pressed.push(k);
                }
            }
        }
        // A tap shorter than the frame is gone from the key state, but stays in raylib's queue.
        while let Some(rk) = rl.get_key_pressed() {
            if let Some(&(_, k)) = KEYMAP.iter().find(|(m, _)| *m == rk) {
                if !inp.raw.contains(&k) {
                    inp.raw.push(k);
                }
                if let Some(k) = logical(k)
                    && !inp.pressed.contains(&k)
                {
                    inp.pressed.push(k);
                }
            }
        }
        while let Some(c) = rl.get_char_pressed() {
            if (' '..='~').contains(&c) {
                inp.typed.push(c);
            }
        }
        if inp.ctrl && rl.is_key_pressed(KeyboardKey::KEY_V) {
            // SAFETY: plain call; GLFW returns null for an empty or non-text clipboard.
            let text = unsafe {
                let p = ffi::GetClipboardText();
                if p.is_null() { None } else { std::ffi::CStr::from_ptr(p).to_str().ok().map(str::to_owned) }
            };
            inp.paste = text;
        }
        for &(rk, k) in HELD {
            if rl.is_key_down(rk)
                && let Some(k) = logical(k)
            {
                inp.held.push(k);
            }
        }
        inp
    }

    /// Upload an RGBA8 image (row 0 = top) as a bilinear-filtered texture.
    pub fn texture(&mut self, w: usize, h: usize, rgba: &[u8]) -> Tex {
        let img = Image::gen_image_color(w as i32, h as i32, Color::BLANK);
        let t = self.rl.load_texture_from_image(&self.thread, &img).expect("texture upload");
        let mut tex = Tex { t, w, h };
        self.update(&mut tex, rgba);
        // SAFETY: valid texture handle owned by `tex`.
        unsafe { ffi::SetTextureFilter(*tex.t, ffi::TextureFilter::TEXTURE_FILTER_BILINEAR as i32) };
        tex
    }

    pub fn update(&mut self, tex: &mut Tex, rgba: &[u8]) {
        assert_eq!(rgba.len(), tex.w * tex.h * 4);
        // SAFETY: buffer size matches the texture's RGBA8 format.
        unsafe { ffi::UpdateTexture(*tex.t, rgba.as_ptr() as *const _) };
    }

    /// Replace a sub-rectangle (x, y, w, h in texels, row 0 = top).
    pub fn update_rect(&mut self, tex: &mut Tex, x: usize, y: usize, w: usize, h: usize, rgba: &[u8]) {
        assert_eq!(rgba.len(), w * h * 4);
        let rec = ffi::Rectangle { x: x as f32, y: y as f32, width: w as f32, height: h as f32 };
        // SAFETY: buffer size matches the rectangle in RGBA8.
        unsafe { ffi::UpdateTextureRec(*tex.t, rec, rgba.as_ptr() as *const _) };
    }

    pub fn frame(&mut self, draw: impl FnOnce(&mut Frame)) {
        let sc = self.scale;
        let d = self.rl.begin_drawing(&self.thread);
        let mut f = Frame { d, fonts: &self.fonts, ink: None, scale: sc };
        if sc != 1.0 {
            // SAFETY: matrix stack calls inside a drawing frame, balanced below.
            unsafe {
                ffi::rlPushMatrix();
                ffi::rlScalef(sc, sc, 1.0);
            }
        }
        draw(&mut f);
        if sc != 1.0 {
            // SAFETY: pops the matrix pushed above, before the frame ends.
            unsafe { ffi::rlPopMatrix() };
        }
    }

    pub fn screenshot(&mut self, path: &str) {
        self.rl.take_screenshot(&self.thread, path);
    }
}

/// A cached map layer (TODO N3): what a layer draws, kept in a window-sized render texture and
/// redrawn only when its key changes (camera, zoom band, map, theme, scale). A still camera then
/// costs one textured quad instead of thousands of contour segments. Render textures are
/// framebuffer objects, available on the OpenGL 2.1 build (EXT_framebuffer_object, as raylib
/// uses there); if one cannot be made the layer is drawn directly every frame.
#[derive(Default)]
pub struct Layer {
    rt: std::cell::Cell<Option<ffi::RenderTexture2D>>,
    key: std::cell::Cell<Option<u64>>,
    /// Redraws so far (tests and checks).
    redraws: std::cell::Cell<u64>,
    /// The driver could not make a complete framebuffer: draw directly from now on.
    failed: std::cell::Cell<bool>,
}

impl Layer {
    /// Drop the cached image: the next frame draws the layer again.
    pub fn invalidate(&self) {
        self.key.set(None);
    }

    pub fn redraws(&self) -> u64 {
        self.redraws.get()
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        if let Some(rt) = self.rt.take() {
            // SAFETY: a render texture loaded by `Frame::cached`; layers are dropped before the
            // window (the app is declared after `Gfx`).
            unsafe { ffi::UnloadRenderTexture(rt) };
        }
    }
}

pub struct Frame<'a> {
    d: RaylibDrawHandle<'a>,
    fonts: &'a Fonts,
    /// Colour transform for everything but textures (map themes: `style::world_ink`).
    ink: Option<fn(Rgba) -> Rgba>,
    /// UI scale of the frame's matrix; text is drawn outside it at the scaled size (J3).
    scale: f32,
}

impl Frame<'_> {
    /// Set (or clear) the colour transform applied to lines, shapes and text.
    pub fn set_ink(&mut self, ink: Option<fn(Rgba) -> Rgba>) {
        self.ink = ink;
    }

    fn tone(&self, c: Rgba) -> Color {
        Color::from(self.ink.map_or(c, |f| f(c)))
    }

    /// Draw through `layer`'s cache: `draw` runs only when `key` differs from the cached one
    /// (or the window size changed); otherwise the cached image is drawn.
    pub fn cached(&mut self, layer: &Layer, key: u64, draw: impl FnOnce(&mut Frame)) {
        let key = key ^ (self.ink.map_or(0, |f| f as usize as u64)).rotate_left(17) ^ self.scale.to_bits() as u64;
        // SAFETY: plain queries and render-texture calls inside the drawing frame; the texture
        // mode is ended before returning and the frame's scale matrix put back.
        unsafe {
            let (w, h) = (ffi::GetRenderWidth(), ffi::GetRenderHeight());
            let mut rt = layer.rt.take();
            if rt.is_some_and(|r| r.texture.width != w || r.texture.height != h) {
                ffi::UnloadRenderTexture(rt.take().expect("some"));
                layer.key.set(None);
            }
            if rt.is_none() {
                if layer.failed.get() {
                    draw(self);
                    return;
                }
                let r = ffi::LoadRenderTexture(w, h);
                // An incomplete framebuffer (seen with Mesa llvmpipe under Xvfb) draws as an
                // opaque black sheet over the map: fall back to drawing the layer directly.
                if !ffi::IsRenderTextureValid(r) || !ffi::rlFramebufferComplete(r.id) {
                    if ffi::IsRenderTextureValid(r) {
                        ffi::UnloadRenderTexture(r);
                    }
                    layer.failed.set(true);
                    draw(self);
                    return;
                }
                rt = Some(r);
            }
            let rt = rt.expect("render texture");
            if layer.key.get() != Some(key) {
                // The frame's scale matrix is a pushed transform (see `text`): end it around the
                // texture mode, which resets the model-view matrix, and push it again inside.
                let sc = self.scale;
                if sc != 1.0 {
                    ffi::rlPopMatrix();
                }
                ffi::BeginTextureMode(rt);
                ffi::ClearBackground(ffi::Color { r: 0, g: 0, b: 0, a: 0 });
                if sc != 1.0 {
                    ffi::rlPushMatrix();
                    ffi::rlScalef(sc, sc, 1.0);
                }
                // Colour blended as usual, alpha accumulated: the texture holds premultiplied
                // colour, composited below without darkening translucent lines.
                ffi::rlSetBlendFactorsSeparate(
                    ffi::RL_SRC_ALPHA as i32,
                    ffi::RL_ONE_MINUS_SRC_ALPHA as i32,
                    ffi::RL_ONE as i32,
                    ffi::RL_ONE_MINUS_SRC_ALPHA as i32,
                    ffi::RL_FUNC_ADD as i32,
                    ffi::RL_FUNC_ADD as i32,
                );
                ffi::BeginBlendMode(ffi::BlendMode::BLEND_CUSTOM_SEPARATE as i32);
                draw(self);
                ffi::EndBlendMode();
                if sc != 1.0 {
                    ffi::rlPopMatrix();
                }
                ffi::EndTextureMode();
                if sc != 1.0 {
                    ffi::rlPushMatrix();
                    ffi::rlScalef(sc, sc, 1.0);
                }
                layer.key.set(Some(key));
                layer.redraws.set(layer.redraws.get() + 1);
            }
            // Render textures are stored bottom-up: flip on the way out.
            let src = ffi::Rectangle { x: 0.0, y: 0.0, width: w as f32, height: -(h as f32) };
            let dst = ffi::Rectangle { x: 0.0, y: 0.0, width: w as f32 / self.scale, height: h as f32 / self.scale };
            ffi::BeginBlendMode(ffi::BlendMode::BLEND_ALPHA_PREMULTIPLY as i32);
            ffi::DrawTexturePro(
                rt.texture,
                src,
                dst,
                ffi::Vector2 { x: 0.0, y: 0.0 },
                0.0,
                ffi::Color { r: 255, g: 255, b: 255, a: 255 },
            );
            ffi::EndBlendMode();
            layer.rt.set(Some(rt));
        }
    }

    pub fn clear(&mut self, c: Rgba) {
        self.d.clear_background(Color::from(c));
    }

    /// Draw the whole texture into a screen rectangle.
    pub fn texture(&mut self, t: &Tex, x: f32, y: f32, w: f32, h: f32, tint: Rgba) {
        let src = Rectangle::new(0.0, 0.0, t.w as f32, t.h as f32);
        let dst = Rectangle::new(x, y, w, h);
        self.d.draw_texture_pro(&t.t, src, dst, Vector2::zero(), 0.0, Color::from(tint));
    }

    pub fn line(&mut self, a: P2, b: P2, width: f32, c: Rgba) {
        if width <= 1.0 {
            self.d.draw_line_v(v(a), v(b), self.tone(c));
        } else {
            self.d.draw_line_ex(v(a), v(b), width, self.tone(c));
        }
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgba) {
        self.d.draw_rectangle_v(Vector2::new(x, y), Vector2::new(w, h), self.tone(c));
    }

    pub fn rect_lines(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgba) {
        let (a, b, cc, dd) = ([x, y], [x + w, y], [x + w, y + h], [x, y + h]);
        for (p, q) in [(a, b), (b, cc), (cc, dd), (dd, a)] {
            self.line(p, q, 1.0, c);
        }
    }

    pub fn circle(&mut self, p: P2, r: f32, c: Rgba) {
        self.d.draw_circle_v(v(p), r, self.tone(c));
    }

    pub fn circle_lines(&mut self, p: P2, r: f32, c: Rgba) {
        self.d.draw_circle_lines_v(v(p), r, self.tone(c));
    }

    pub fn ellipse_lines(&mut self, p: P2, rx: f32, ry: f32, c: Rgba) {
        self.d.draw_ellipse_lines(p[0] as i32, p[1] as i32, rx, ry, self.tone(c));
    }

    /// Filled convex polygon (any winding).
    pub fn poly(&mut self, pts: &[P2], c: Rgba) {
        if pts.len() < 3 {
            return;
        }
        let area: f32 = (0..pts.len())
            .map(|i| {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum();
        // raylib's triangle fan wants counter-clockwise order on screen (y down).
        let mut vs: Vec<Vector2> = pts.iter().map(|&p| v(p)).collect();
        if area > 0.0 {
            vs.reverse();
        }
        self.d.draw_triangle_fan(&vs, self.tone(c));
    }

    pub fn text(&mut self, s: &str, x: f32, y: f32, size: i32, c: Rgba) {
        let sc = self.scale;
        if sc == 1.0 {
            match self.fonts.face(size) {
                Some(f) => {
                    // Exact atlas size, whole-pixel position: crisp glyphs.
                    let px = f.px * size as f32 / f.logical as f32;
                    let pos = Vector2::new(x.round(), (y + f.dy).round());
                    self.d.draw_text_ex(&f.font, s, pos, px, 0.0, self.tone(c));
                }
                None => self.d.draw_text(s, x as i32, y as i32, size, self.tone(c)),
            }
            return;
        }
        // Scaled UI: glyphs scaled through the matrix lose thin strokes, so the text is drawn
        // outside it at whole screen pixels, with the atlas nearest the scaled size.
        let tone = self.tone(c);
        // SAFETY: matrix stack calls inside a drawing frame; `frame` pushed the scale matrix
        // and it is restored right after the text.
        unsafe { ffi::rlPopMatrix() };
        match self.fonts.scaled(size, sc) {
            Some((font, px, dy)) => {
                let pos = Vector2::new((x * sc).round(), (y * sc + dy).round());
                self.d.draw_text_ex(font, s, pos, px, 0.0, tone);
            }
            None => {
                let sz = (size as f32 * sc).round() as i32;
                self.d.draw_text(s, (x * sc).round() as i32, (y * sc).round() as i32, sz, tone)
            }
        }
        // SAFETY: as above: puts back the frame's scale matrix.
        unsafe {
            ffi::rlPushMatrix();
            ffi::rlScalef(sc, sc, 1.0);
        }
    }

    pub fn text_width(&self, s: &str, size: i32) -> f32 {
        let sc = self.scale;
        if sc == 1.0 {
            return match self.fonts.face(size) {
                Some(f) => f.font.measure_text(s, f.px * size as f32 / f.logical as f32, 0.0).x,
                None => self.d.measure_text(s, size) as f32,
            };
        }
        let w = match self.fonts.scaled(size, sc) {
            Some((font, px, _)) => font.measure_text(s, px, 0.0).x,
            None => self.d.measure_text(s, (size as f32 * sc).round() as i32) as f32,
        };
        w / sc
    }
}
