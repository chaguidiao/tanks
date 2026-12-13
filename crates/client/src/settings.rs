//! Player options (OPTIONS screen), kept in a small `key = value` text file in the user's
//! config directory. Unknown keys and bad values are ignored, so old and new files both load.

use std::path::PathBuf;

/// Frame-rate caps offered by the options screen (0 = no cap beyond vsync).
pub const FPS_CAPS: [u32; 4] = [30, 60, 120, 0];
/// UI scales offered by the options screen.
pub const UI_SCALES: [f32; 5] = [0.75, 1.0, 1.25, 1.5, 2.0];
/// Keyboard / edge pan speeds (screen px per second).
pub const PAN_SPEEDS: [(f32, &str); 3] = [(300.0, "SLOW"), (600.0, "NORMAL"), (1200.0, "FAST")];

/// What stops the clock by itself during play, beyond the menu and code-word options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoPause {
    Off,
    /// A new enemy contact is reported.
    Contact,
    /// ...or an own vehicle is destroyed.
    ContactLoss,
    /// ...or a platoon reports indirect fire.
    All,
}

impl AutoPause {
    pub const ALL: [AutoPause; 4] = [AutoPause::Off, AutoPause::Contact, AutoPause::ContactLoss, AutoPause::All];

    pub fn label(self) -> &'static str {
        match self {
            AutoPause::Off => "OFF",
            AutoPause::Contact => "NEW CONTACT",
            AutoPause::ContactLoss => "CONTACT, LOSS",
            AutoPause::All => "CONTACT, LOSS, FIRE",
        }
    }

    fn key(self) -> &'static str {
        match self {
            AutoPause::Off => "off",
            AutoPause::Contact => "contact",
            AutoPause::ContactLoss => "contact_loss",
            AutoPause::All => "all",
        }
    }

    pub fn next(self) -> Self {
        Self::ALL[(Self::ALL.iter().position(|a| *a == self).unwrap_or(0) + 1) % Self::ALL.len()]
    }

    pub fn on_contact(self) -> bool {
        self != AutoPause::Off
    }

    pub fn on_loss(self) -> bool {
        matches!(self, AutoPause::ContactLoss | AutoPause::All)
    }

    pub fn on_fire(self) -> bool {
        self == AutoPause::All
    }
}

/// A realism option as OPTIONS offers it (TODO E10): authored scenarios carry their own
/// setting; the player may force it on or off for every battle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tri {
    Scenario,
    On,
    Off,
}

impl Tri {
    pub fn next(self) -> Self {
        match self {
            Tri::Scenario => Tri::On,
            Tri::On => Tri::Off,
            Tri::Off => Tri::Scenario,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tri::Scenario => "SCENARIO DEFAULT",
            Tri::On => "ON",
            Tri::Off => "OFF",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Tri::Scenario => "scenario",
            Tri::On => "on",
            Tri::Off => "off",
        }
    }

    fn parse(v: &str) -> Option<Self> {
        [Tri::Scenario, Tri::On, Tri::Off].into_iter().find(|t| t.key() == v)
    }

    /// The scenario's value, or the override.
    pub fn apply(self, scenario: bool) -> bool {
        match self {
            Tri::Scenario => scenario,
            Tri::On => true,
            Tri::Off => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub fullscreen: bool,
    pub fps_cap: u32,
    /// IBM Plex Mono (true) or raylib's built-in font.
    pub ttf_font: bool,
    pub pan_speed: f32,
    /// Pan the map when the mouse touches a screen edge.
    pub edge_pan: bool,
    /// Map layers shown when a map opens.
    pub contours: bool,
    pub grid: bool,
    /// The clock stops while the context menu is open.
    pub pause_on_menu: bool,
    /// The clock stops when every platoon waiting on a code word reports set.
    pub pause_on_ready: bool,
    /// Events that stop the clock.
    pub auto_pause: AutoPause,
    /// Realism overrides (E10): crews mistake friends for enemies; own positions lag.
    pub fratricide: Tri,
    pub position_lag: Tri,
    /// How the map is drawn (NIGHT OPS or PAPER MAP).
    pub map_theme: crate::style::MapTheme,
    /// Whole-interface scale (J3 accessibility).
    pub ui_scale: f32,
    /// Sound volume 0..1 (J4).
    pub volume: f32,
    /// Quiet synthesised music on the menu screens (TODO V4); off unless chosen.
    pub menu_music: bool,
    /// Rebound keys: (the key the game expects, the key the player presses), from `key.x = y`
    /// lines in the options file.
    pub keys: Vec<(crate::render::Key, crate::render::Key)>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            fullscreen: false,
            fps_cap: 60,
            ttf_font: true,
            pan_speed: 600.0,
            edge_pan: false,
            contours: true,
            grid: true,
            pause_on_menu: true,
            pause_on_ready: false,
            // A newcomer's first game stops at first contact and at a loss (playtest 2026-12-09
            // M14); `parse` keeps OFF for an options file written before this default.
            auto_pause: AutoPause::ContactLoss,
            fratricide: Tri::Scenario,
            position_lag: Tri::Scenario,
            map_theme: crate::style::MapTheme::NightOps,
            ui_scale: 1.0,
            volume: 0.75,
            menu_music: false,
            keys: Vec::new(),
        }
    }
}

fn replay_dir_for(settings_file: Option<&std::path::Path>) -> PathBuf {
    match settings_file.and_then(std::path::Path::parent) {
        Some(d) => d.join("replays"),
        None => std::env::temp_dir().join("tanks").join("replays"),
    }
}

fn on_off(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

impl Settings {
    /// `$TANKS_CONFIG`, else `<config dir>/tanks/settings.cfg` (XDG, `~/.config`, `%APPDATA%`).
    pub fn path() -> Option<PathBuf> {
        if let Some(p) = std::env::var_os("TANKS_CONFIG") {
            return Some(PathBuf::from(p));
        }
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))?;
        Some(base.join("tanks").join("settings.cfg"))
    }

    /// Where replays are saved: `replays/` next to the settings file, so it does not depend on the
    /// working directory (a packaged game may start from a shortcut or a read-only folder).
    /// Without a config directory, the system temp folder.
    pub fn volume_label(&self) -> String {
        if self.volume <= 0.0 { "OFF".into() } else { format!("{:.0} %", self.volume * 100.0) }
    }

    pub fn next_volume(&mut self) {
        let steps = [0.0, 0.25, 0.5, 0.75, 1.0];
        let i = steps.iter().position(|v| (*v - self.volume).abs() < 0.01).unwrap_or(3);
        self.volume = steps[(i + 1) % steps.len()];
    }

    pub fn ui_scale_label(&self) -> String {
        format!("{:.0} %", self.ui_scale * 100.0)
    }

    pub fn next_ui_scale(&mut self) {
        let i = UI_SCALES.iter().position(|u| (*u - self.ui_scale).abs() < 0.01).unwrap_or(1);
        self.ui_scale = UI_SCALES[(i + 1) % UI_SCALES.len()];
    }

    pub fn replay_dir() -> PathBuf {
        replay_dir_for(Self::path().as_deref())
    }

    pub fn load() -> Self {
        Self::path().and_then(|p| std::fs::read_to_string(p).ok()).map_or_else(Self::default, |t| Self::parse(&t))
    }

    pub fn save(&self) -> Result<(), String> {
        let p = Self::path().ok_or("no config directory")?;
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        std::fs::write(&p, self.to_text()).map_err(|e| format!("{}: {e}", p.display()))
    }

    pub fn parse(text: &str) -> Self {
        // An existing options file keeps its owner's choice: one without the key had OFF.
        let mut s = Self { auto_pause: AutoPause::Off, ..Self::default() };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            let flag = match v {
                "on" | "true" => Some(true),
                "off" | "false" => Some(false),
                _ => None,
            };
            match (k, flag) {
                ("fullscreen", Some(b)) => s.fullscreen = b,
                ("ttf_font", Some(b)) => s.ttf_font = b,
                ("edge_pan", Some(b)) => s.edge_pan = b,
                ("contours", Some(b)) => s.contours = b,
                ("grid", Some(b)) => s.grid = b,
                ("pause_on_menu", Some(b)) => s.pause_on_menu = b,
                ("pause_on_ready", Some(b)) => s.pause_on_ready = b,
                ("menu_music", Some(b)) => s.menu_music = b,
                ("volume", _) => {
                    if let Ok(n) = v.parse::<f32>()
                        && n.is_finite()
                    {
                        s.volume = n.clamp(0.0, 1.0);
                    }
                }
                ("ui_scale", _) => {
                    if let Ok(n) = v.parse::<f32>()
                        && let Some(&u) = UI_SCALES.iter().find(|u| (**u - n).abs() < 0.01)
                    {
                        s.ui_scale = u;
                    }
                }
                (k, _) if k.starts_with("key.") => {
                    if let (Some(d), Some(p)) = (crate::render::parse_key(&k[4..]), crate::render::parse_key(v))
                        && d != p
                    {
                        s.keys.retain(|(x, _)| *x != d);
                        s.keys.push((d, p));
                    }
                }
                ("map_theme", _) => {
                    if let Some(t) = crate::style::MapTheme::from_key(v) {
                        s.map_theme = t;
                    }
                }
                ("fratricide", _) => {
                    if let Some(t) = Tri::parse(v) {
                        s.fratricide = t;
                    }
                }
                ("position_lag", _) => {
                    if let Some(t) = Tri::parse(v) {
                        s.position_lag = t;
                    }
                }
                ("auto_pause", _) => {
                    if let Some(a) = AutoPause::ALL.into_iter().find(|a| a.key() == v) {
                        s.auto_pause = a;
                    }
                }
                ("fps_cap", _) => {
                    if let Ok(n) = v.parse::<u32>()
                        && FPS_CAPS.contains(&n)
                    {
                        s.fps_cap = n;
                    }
                }
                ("pan_speed", _) => {
                    if let Ok(n) = v.parse::<f32>()
                        && n.is_finite()
                    {
                        s.pan_speed = n.clamp(100.0, 3000.0);
                    }
                }
                _ => {}
            }
        }
        s
    }

    pub fn to_text(&self) -> String {
        format!(
            "# Tanks options (written by the OPTIONS screen)\n\
             fullscreen = {}\nfps_cap = {}\nttf_font = {}\npan_speed = {}\nedge_pan = {}\ncontours = {}\ngrid = {}\npause_on_menu = {}\npause_on_ready = {}\nauto_pause = {}\nfratricide = {}\nposition_lag = {}\nmap_theme = {}\nui_scale = {}\nvolume = {}\nmenu_music = {}\n\
             # Key rebinding: key.<key the game uses> = <key you press>, e.g. key.m = j\n{}",
            on_off(self.fullscreen),
            self.fps_cap,
            on_off(self.ttf_font),
            self.pan_speed,
            on_off(self.edge_pan),
            on_off(self.contours),
            on_off(self.grid),
            on_off(self.pause_on_menu),
            on_off(self.pause_on_ready),
            self.auto_pause.key(),
            self.fratricide.key(),
            self.position_lag.key(),
            self.map_theme.key(),
            self.ui_scale,
            self.volume,
            on_off(self.menu_music),
            self.keys
                .iter()
                .map(|(d, p)| format!(
                    "key.{} = {}\n",
                    crate::render::key_name(*d).to_lowercase(),
                    crate::render::key_name(*p).to_lowercase()
                ))
                .collect::<String>(),
        )
    }

    /// Force the realism options the player set in OPTIONS onto a scenario about to be played.
    pub fn apply_realism(&self, def: &mut sim_data::ScenarioDef) {
        def.realism.fratricide = self.fratricide.apply(def.realism.fratricide);
        def.realism.position_lag = self.position_lag.apply(def.realism.position_lag);
    }

    /// Rebind game key `game` to physical key `phys` (None or the same key: back to the default).
    pub fn rebind(&mut self, game: crate::render::Key, phys: Option<crate::render::Key>) {
        self.keys.retain(|(d, p)| *d != game && Some(*p) != phys);
        if let Some(p) = phys
            && p != game
        {
            self.keys.push((game, p));
        }
    }

    pub fn fps_label(&self) -> String {
        if self.fps_cap == 0 { "VSYNC".into() } else { format!("{} FPS", self.fps_cap) }
    }

    pub fn next_fps(&mut self) {
        let k = FPS_CAPS.iter().position(|&c| c == self.fps_cap).unwrap_or(1);
        self.fps_cap = FPS_CAPS[(k + 1) % FPS_CAPS.len()];
    }

    pub fn pan_label(&self) -> &'static str {
        PAN_SPEEDS.iter().find(|(v, _)| *v == self.pan_speed).map_or("CUSTOM", |(_, l)| l)
    }

    pub fn next_pan(&mut self) {
        let k = PAN_SPEEDS.iter().position(|(v, _)| *v == self.pan_speed).map_or(0, |k| (k + 1) % PAN_SPEEDS.len());
        self.pan_speed = PAN_SPEEDS[k].0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replays_go_next_to_the_settings_file_not_the_working_directory() {
        let dir = replay_dir_for(Some(std::path::Path::new("/home/u/.config/tanks/settings.cfg")));
        assert_eq!(dir, PathBuf::from("/home/u/.config/tanks/replays"));
        assert!(replay_dir_for(None).is_absolute(), "fallback is the temp dir");
        assert!(replay_dir_for(None).ends_with("tanks/replays"));
    }

    /// M14: a new player gets auto-pause on contact and loss; an existing options file without
    /// the key keeps OFF, and one with it keeps its value.
    #[test]
    fn auto_pause_is_on_for_newcomers_only() {
        assert_eq!(Settings::default().auto_pause, AutoPause::ContactLoss);
        assert_eq!(Settings::parse("fullscreen = false\n").auto_pause, AutoPause::Off);
        let s = Settings { auto_pause: AutoPause::Contact, ..Settings::default() };
        assert_eq!(Settings::parse(&s.to_text()).auto_pause, AutoPause::Contact);
    }

    #[test]
    fn round_trip() {
        let s = Settings { fullscreen: true, fps_cap: 0, edge_pan: true, grid: false, ..Settings::default() };
        assert_eq!(Settings::parse(&s.to_text()), s);
    }

    #[test]
    fn realism_overrides_round_trip_and_apply() {
        let s = Settings { fratricide: Tri::On, position_lag: Tri::Off, ..Settings::default() };
        let back = Settings::parse(&s.to_text());
        assert_eq!((back.fratricide, back.position_lag), (Tri::On, Tri::Off));
        assert_eq!(Settings::default().fratricide, Tri::Scenario);
        assert!(Tri::On.apply(false) && !Tri::Off.apply(true) && Tri::Scenario.apply(true));
    }

    #[test]
    fn rebinding_replaces_and_clears() {
        use crate::render::Key;
        let mut s = Settings::default();
        s.rebind(Key::Char('m'), Some(Key::Char('j')));
        s.rebind(Key::Char('k'), Some(Key::Char('j')));
        assert_eq!(s.keys, vec![(Key::Char('k'), Key::Char('j'))], "a physical key serves one game key");
        s.rebind(Key::Char('k'), None);
        assert!(s.keys.is_empty());
    }

    #[test]
    fn auto_pause_round_trips_and_cycles() {
        let s = Settings { auto_pause: AutoPause::ContactLoss, ..Settings::default() };
        assert_eq!(Settings::parse(&s.to_text()).auto_pause, AutoPause::ContactLoss);
        assert_eq!(AutoPause::All.next(), AutoPause::Off);
        assert!(AutoPause::All.on_fire() && !AutoPause::Contact.on_loss() && AutoPause::Contact.on_contact());
    }

    #[test]
    fn junk_is_ignored() {
        let s = Settings::parse("fullscreen = maybe\nfps_cap = 7\nnoise\npan_speed = 1200\nfuture_key = 3");
        assert_eq!(s, Settings { pan_speed: 1200.0, auto_pause: AutoPause::Off, ..Settings::default() });
    }

    #[test]
    fn cycles_wrap() {
        let mut s = Settings::default();
        for _ in 0..FPS_CAPS.len() {
            s.next_fps();
        }
        assert_eq!(s.fps_cap, 60);
        for _ in 0..PAN_SPEEDS.len() {
            s.next_pan();
        }
        assert_eq!(s.pan_speed, 600.0);
    }
}

#[cfg(test)]
mod access_tests {
    use super::*;
    use crate::render::Key;

    #[test]
    fn ui_scale_and_key_rebinding_round_trip() {
        let s = Settings::parse("ui_scale = 1.5\nkey.m = j\nkey.f9 = f10\nkey.q = q\n");
        assert_eq!(s.ui_scale, 1.5);
        assert_eq!(
            s.keys,
            vec![(Key::Char('m'), Key::Char('j')), (Key::F(9), Key::F(10))],
            "a key bound to itself is dropped"
        );
        let back = Settings::parse(&s.to_text());
        assert_eq!(back, s);
    }
}
