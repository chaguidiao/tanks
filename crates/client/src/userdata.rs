//! Files the player keeps next to the options file (`<config dir>/tanks/`): saved vehicle
//! configurations (`configs/*.ron`) and the last quick-battle setup (`quickbattle.ron`).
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
