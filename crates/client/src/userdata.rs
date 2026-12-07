//! Files the player keeps next to the options file (`<config dir>/tanks/`): saved vehicle
//! configurations (`configs/*.ron`), the last quick-battle setup (`quickbattle.ron`) and the
//! campaign record (`progress.ron`, TODO J2) and the playbook of plan templates (`plays/*.ron`,
//! TODO G5).
//! Plain RON in the data format, so they can be shared or dropped into a mod.

use std::path::PathBuf;

use sim_data::{BattleParams, VehicleConfig};

use crate::settings::Settings;

fn dir() -> Option<PathBuf> {
    Settings::path().and_then(|p| p.parent().map(PathBuf::from))
}

fn configs_dir() -> Option<PathBuf> {
    dir().map(|d| d.join("configs"))
}

/// A file name for a configuration: its base and name, letters, digits and `-` only.
fn file_name(c: &VehicleConfig) -> String {
    let clean: String =
        c.id().chars().map(|ch| if ch.is_ascii_alphanumeric() { ch.to_ascii_lowercase() } else { '-' }).collect();
    format!("{clean}.ron")
}

/// Saved configurations, sorted by id (unreadable files are skipped).
pub fn load_configs() -> Vec<VehicleConfig> {
    let Some(d) = configs_dir() else { return Vec::new() };
    let mut out: Vec<VehicleConfig> = std::fs::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "ron"))
        .filter_map(|e| sim_data::load_ron::<VehicleConfig>(&e.path()).ok())
        .map(|mut c| {
            sim_data::legacy::upgrade_config(&mut c);
            c
        })
        .collect();
    out.sort_by_key(VehicleConfig::id);
    out.dedup_by_key(|c| c.id());
    out
}

pub fn save_config(c: &VehicleConfig) -> Result<PathBuf, String> {
    let d = configs_dir().ok_or("NO CONFIG DIRECTORY")?;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let path = d.join(file_name(c));
    let text = sim_data::ron_options()
        .to_string_pretty(c, ron::ser::PrettyConfig::default().struct_names(false))
        .map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn delete_config(c: &VehicleConfig) -> Result<(), String> {
    let d = configs_dir().ok_or("NO CONFIG DIRECTORY")?;
    std::fs::remove_file(d.join(file_name(c))).map_err(|e| e.to_string())
}

/// Saved plays (plan templates in the platoon's own frame, TODO G5): (name, plan), by name.
pub fn load_plays() -> Vec<(String, sim::view::Plan)> {
    let Some(d) = dir().map(|d| d.join("plays")) else { return Vec::new() };
    let mut out: Vec<(String, sim::view::Plan)> = std::fs::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "ron"))
        .filter_map(|e| {
            let name = e.path().file_stem()?.to_string_lossy().to_uppercase();
            Some((name, sim_data::load_ron::<sim::view::Plan>(&e.path()).ok()?))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Save a play as `plays/play-<n>.ron` with the first free number; returns its name.
pub fn save_play(plan: &sim::view::Plan) -> Result<String, String> {
    let d = dir().ok_or("NO CONFIG DIRECTORY")?.join("plays");
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let n = (1..).find(|n| !d.join(format!("play-{n}.ron")).exists()).expect("a free name");
    let text = sim_data::ron_options()
        .to_string_pretty(plan, ron::ser::PrettyConfig::default().struct_names(false))
        .map_err(|e| e.to_string())?;
    std::fs::write(d.join(format!("play-{n}.ron")), text).map_err(|e| e.to_string())?;
    Ok(format!("PLAY-{n}"))
}

pub fn load_setup() -> Option<BattleParams> {
    let mut p: BattleParams = sim_data::load_ron(&dir()?.join("quickbattle.ron")).ok()?;
    sim_data::legacy::upgrade_battle(&mut p);
    Some(p)
}

pub fn save_setup(p: &BattleParams) -> Result<(), String> {
    let d = dir().ok_or("NO CONFIG DIRECTORY")?;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let text = sim_data::ron_options()
        .to_string_pretty(p, ron::ser::PrettyConfig::default().struct_names(false))
        .map_err(|e| e.to_string())?;
    std::fs::write(d.join("quickbattle.ron"), text).map_err(|e| e.to_string())
}

/// Where a batch's CSV is written.
pub fn batch_csv() -> Option<PathBuf> {
    dir().map(|d| d.join("batch.csv"))
}

/// Best result per authored scenario (TODO J2): scenario id and whether the player has won it.
pub type Progress = std::collections::BTreeMap<String, bool>;

pub fn load_progress() -> Progress {
    dir().and_then(|d| sim_data::load_ron(&d.join("progress.ron")).ok()).unwrap_or_default()
}

/// Record a finished scenario; a win is kept once won.
pub fn record_result(scenario: &str, won: bool) -> Result<(), String> {
    let d = dir().ok_or("NO CONFIG DIRECTORY")?;
    let mut p = load_progress();
    let e = p.entry(scenario.to_owned()).or_insert(false);
    *e |= won;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let text =
        sim_data::ron_options().to_string_pretty(&p, ron::ser::PrettyConfig::default()).map_err(|e| e.to_string())?;
    std::fs::write(d.join("progress.ron"), text).map_err(|e| e.to_string())
}
