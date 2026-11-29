# Quick battle generator and vehicle workshop: design plan

Status: **2026-11-29, built (Q1–Q6), waiting for the user's hand play**; results in DESIGN.md §13.1 QB. Agreed (§9: the user accepted the recommendations and left the design to Claude end to end, for release 0.1.4; DESIGN.md §14 #42). Refinements taken while building are in §11. TODO.md phase QB: Q1–Q7. Related open items folded in: J1 (map preview, new map from a recipe), I3 (mutual-engagement duel), I5 (database comparison), F3 (auto-commander for the player's side, only in the AI-vs-AI batch).

Goal: the player sets up a battle in under a minute instead of picking from the authored list: a built-in map, a mission, a date, time and weather, their own platoons and the enemy's strength, and the generator places both forces, the objective, the defender's positions and both commander AI plans. The player also configures their vehicles (ammunition load first, then guns, sights, fire control, armour and ERA kits, smoke launchers, powerpack), with every module sourced like the rest of the data and its effect visible as calculated values before the battle. The same battle can be run AI against AI over many seeds to answer what-if questions (does Kontakt-5 class ERA change the 1989 exchange ratio? is the 120 mm gun worth fewer rounds on the A0 hull?), or played with listed assists for a quicker, arcade-like game. The simulation itself does not change: a generated battle is an ordinary `ScenarioDef`, and a configured vehicle resolves to an ordinary `VehicleDef` before `Sim::new` sees it. Exit: a quick battle on each built-in map for each mission plays from the menu; a configured vehicle behaves exactly like a hand-written data file with the same numbers (test); a 16-seed what-if batch runs from the client and from `tanks-headless`; the golden hash and every authored scenario are unchanged.

Doctrine and data sources to add to `REFERENCES.md` (public; read before coding, cite in doc comments; none of them has been read for this plan yet):
- FM 3-90-1 (2013) *Offense and Defense, Vol. 1*, historical minimum planning ratios (attack 3:1, hasty attack about 2.5:1, defend 1:3, delay 1:6): the strength presets of §2.2. FM 3-90 (2023) for current terms.
- ATP 3-20.15 (2025) *Tank Platoon* and FM 17-15 (1996): platoon battle position frontage and depth, engagement-area development (the seven steps), for placing the defender. FM 3-98 (2023) for recon ahead of the main body.
- ATP 3-90.8 (2014) *Combined Arms Countermobility*: obstacle effects (block, turn, fix, disrupt) and their placement relative to the engagement area, for the optional defender obstacles.
- FM 100-2-3 (1991) *The Soviet Army: Troops, Organization and Equipment* and TC 7-100.4 (2015) *Hybrid Threat Force Structure*: OPFOR platoon and company structure (3-tank platoons, MR platoons) for `generic-opfor` ORBAT templates; FM 17-15 and ATP 3-20.15 for the 4-tank Blue platoon.
- Upgrade histories for module data: R. P. Hunnicutt, *Abrams* (1990) (M1 to M1E1/M1A1: gun change, mass, stowage); S. Zaloga, *T-72 Main Battle Tank 1974–93* (Osprey, 1993) and *T-80 Standard Tank* (Osprey, 2009) (Kontakt-1 and Kontakt-5 class kits, sights, powerpacks); Jane's *Armour and Artillery* (public editions) for kit masses. Figures with no public source get `estimate` with the reasoning.
- For crew quality (slice Q7 only): J. Scribner, D. A. Smith, R. Baldwin, R. Phillips, "Are Smart Tankers Better? AFQT and Military Productivity", *Armed Forces & Society* 12(2), 1986 (tank gunnery scores by aptitude category).

## 0. Scope

In: a deterministic battle generator (parameters + seed → `ScenarioDef`) with four missions on the built-in maps (§2); a QUICK BATTLE screen with randomise, locks and a battle code (§5); vehicle configurations resolved into ordinary vehicle data, first the ammunition load and then swappable modules (§3); what-if tools: an AI-vs-AI batch with a results table and CSV, and a duel test in the workshop (§4); arcade assists that are listed on every result (§6).

Out (decision #9): crew quality (Q7, needs sim multipliers and the source above); new maps from a recipe and seed on the fly (J1, Q7); delay and endless-wave missions (Q7); speculative modules such as active protection (M9 T1: they arrive as modules once the sim models them); a points-cost system (decision #4); campaign (V1).

## 1. What exists

- `ScenarioDef` already holds everything a battle needs: map, date, start time, weather, sides with doctrine and tech year, units, platoons, carriers and squads, batteries, obstacles, supply points, objectives, victory, briefing, and a commander `AiPlan` per side (Attack, Defend with alternates and counter-attack, Recon, Reserve; release on contact). Side 0 is the player's; any side can be Blue or Red.
- `ai::position` finds hull-down positions against a threat azimuth; `terrain::path::Pathfinder` routes on the planning speed raster; `terrain::los` gives viewsheds; the baked map knows buildings, bridges, roads and land cover. The generator reuses these.
- Vehicles are single data files; subsystems are already separate structs with in-service dates (`SensorDef`, `FireControlDef`, `ArmamentDef`, `AmmoLoad`, `ArmourDef`/`EraDef`, `SmokeLauncherDef`, `SmallArmDef`) and dated entries inside one vehicle (the kurgan's ERA from 1988, dated stowage).
- `UnitDef` already takes per-unit overrides (`kit`, `ammo_fraction`, `fuel_fraction`, `cargo`), so a per-unit configuration fits the pattern.
- The DATABASE screen computes CALC values with the sim's own functions (power-to-weight, ground pressure, penetration by range, the range at which each round defeats each vehicle's front). `tanks-headless duel` and `run --seed n --summary` exist, but only as a binary.
- The scenario editor's `problems()` lists what stops a scenario from starting; it lives in the client.
- `Replay` stores the scenario by id only, so a generated battle cannot be replayed yet.

## 2. Battle generator (Q1)

**Crate** `battlegen` (graphics-agnostic, depends on `sim-data`, `terrain`, `ai`; no `sim` types): `generate(params: &BattleParams, data: &DataSet, map: &BakedMap) -> Result<ScenarioDef, GenError>`. Every RANDOM choice draws from one ChaCha stream seeded by `params.seed`; the generator never touches the sim's streams. Same parameters and seed give the same scenario byte for byte (test). Runs on the loading thread after the map is loaded.

**Parameters** (`sim_data::BattleParams`, RON, every field fixed or RANDOM):
- Map: `demo`, `uplands`, `town` or any baked map in `data/maps/`.
- Mission for the player: ATTACK, DEFEND, MEETING ENGAGEMENT, RECON IN FORCE (attack with release on contact, a recon element first).
- Date (year, so era decides what exists), per-side tech year (the existing override), start time (DAWN, DAY, DUSK, NIGHT or an hour), weather preset, wind, battle length.
- Player force: side doctrine pack, 1–3 platoons plus an optional HQ section; each platoon is a template from the pack (§2.2) with a vehicle or a saved configuration.
- Enemy force: doctrine pack; AUTO (a strength preset and a mix: tanks, mechanised, combined, with recon) or an explicit list like the player's.
- Support, each on or off per side: a battery, defender obstacles, a supply point, dismounts in carriers.
- Assists (§6) and the victory rule (objective and time, or destroy).

**2.1 Placement**, in this order, each step scored and seeded, each a pure function with its own test:
1. *Axis.* Pick the direction of the engagement (one of eight map-edge pairs, seeded), the attacker's and defender's zones in opposite thirds of the map at least the doctrine's engagement range apart, and reject axes whose zones are mostly water, built-up or impassable.
2. *Objective.* Candidates in the middle third: settlements, road junctions, crests. Score by viewshed over the attacker's approach, prominence, roads and buildings; take the best of a seeded sample. Radius from the force size.
3. *Defender.* Battle positions at the objective's forward edge facing the attacker's zone with `ai::position` (hull-down against the threat azimuth), frontage and depth per platoon from ATP 3-20.15; alternates behind; a reserve assembly area for a third platoon; optional obstacles across the main approach at the engagement area's far edge (ATP 3-90.8: turn or block in front of the BPs, within direct-fire coverage).
4. *Attacker.* One or two axes from its zone to the objective with the pathfinder (main and supporting), an assault position short of the objective, recon ahead with release on contact for the main body.
5. *Meeting engagement.* Both sides attack the same objective from opposite zones, each with recon ahead.
6. *Units.* Platoons placed in their zones on trafficable, dry, non-built-up ground in the pack's formation, facing the enemy; dismounts in carriers; batteries behind their side's zone within range of the objective.
7. *Plans.* An `AiPlan` for **both** sides from the mission (Attack, Defend, Recon, Reserve), so the computer can command either side; the player's plan is simply not used when a human plays it (it is what the AI-vs-AI batch runs, §4).
8. *Briefing.* Generated terse text in the radio style: situation (enemy strength as the picture would estimate it, direction), mission with grid and time, support, and the assists in force. No flavour text.
9. *Check.* The scenario passes `sim_data::validate_scenario` (the editor's `problems()` moved into `sim-data` so the editor and generator share it); a failure retries with the next seeded axis, then reports the reason on the loading screen.

**2.2 Forces as data.** Each doctrine pack gains `orbat.ron`: platoon templates (`TANK PLATOON`: 4 × mbt for `western-combined`, 3 × mbt for `generic-opfor`; `MECH PLATOON` with squads; `RECON SECTION`), each with an ordered vehicle preference list; AUTO takes the first vehicle in service for the side's tech year (era is data; no bloc tag on vehicles needed). Strength presets follow FM 3-90-1's planning ratios (ATTACK 3:1, HASTY 2.5:1, EVEN 1:1, DEFEND 1:3 from the enemy's view), counted in platoons of the enemy's template, capped at a battalion element.

**2.3 Headless.** `tanks-headless battle --params p.ron [--seed n] --out s.ron` writes the scenario; `run` takes `--params` as well as a scenario id.

## 3. Vehicle workshop: configurations (Q3, Q4)

**Principle.** A configuration is data, resolved in `sim-data` into a plain `VehicleDef` before the sim starts: `resolve(base, config, data, date) -> Result<VehicleDef, ConfigError>`. The sim, its formulas and its hash rules do not change; a scenario without configurations is unchanged. The resolved vehicle gets the id `<base>~<config name>` and a `mirrors` note naming its modules.

```
VehicleConfig { name, base: "bulwark_a0", modules: ["gun_120_l44", "era_none", ...], load: [("apfsds_120a", 28), ("heat_120a", 12)] }
ScenarioDef.configs: Vec<VehicleConfig>      // embedded: scenarios stay self-contained
UnitDef.config: Option<String>               // name of one of those configs
```
Saved configurations live in `<config dir>/tanks/configs/*.ron` (the options file's directory) and are copied into a battle's `ScenarioDef` when used; mod packs can ship them in `data/configs/`.

**3.1 Ammunition load (Q3, first).** Every `AmmoDef` gains `gun: <gun family>` (`120-SB`, `125-2A46`, `105-RIFLED`, `25-AC`, `TOW`...). Every vehicle gains a stowage capacity per family (`stowage: [("120-SB", 40)]`, sourced) and keeps its current load as the STOCK load. The player sets counts per round of the family; the total cannot exceed the capacity; rounds outside their in-service date are refused in HISTORICAL mode and flagged in WHAT-IF mode (decision #6). Missiles and autocannon rounds work the same way.

**3.2 Modules (Q4).** A module file in `data/modules/<slot>/` is one of the existing subsystem structs plus metadata: `id`, `name`, `slot`, `in_service`, `fits` (vehicle families, or explicit ids), `mass_kg` (Stat), `requires`/`excludes`, `source`/`confidence`/`notes` on every number. Slots and what they replace:

| Slot | Replaces | Examples to source |
|---|---|---|
| MAIN GUN | `armament.gun`, reload, gun family, stowage | 105 mm rifled vs 120 mm smoothbore on the BULWARK family; improved 125 mm on the KURGAN family |
| GUNNER SIGHT | the gunner's `SensorDef` entries | day only, image intensifier, 1st- and 2nd-generation thermal |
| COMMANDER SIGHT | the commander's `SensorDef` | periscopes, independent thermal viewer (hunter-killer) |
| FIRE CONTROL | `FireControlDef` | stadiametric, laser and analogue computer, digital with stabilised sight |
| ARMOUR KIT | `ArmourDef` faces (added mm, CE factor) | applique turret armour, heavy-armour package |
| ERA KIT | `ArmourDef.era` | none, Kontakt-1 class, Kontakt-5 class (adds KE gain) |
| SMOKE | `smoke_launcher` | none, grenade banks |
| POWERPACK | `engine_power_w`, fuel use | the KURGAN family's two engine classes |
| MINE KIT | existing `UnitDef.kit` | plough, roller (already data) |

Every module adds its mass to `combat_mass_kg`, so power-to-weight, ground pressure, acceleration, slopes and bridge load class follow from the existing physics; a kit that makes a tank too heavy for a bridge is a consequence, not a rule. `fits` keeps it plausible: a module fits only the families its source shows it on (HISTORICAL), or also families the data marks `what_if` with an `estimate` note on why it would fit (WHAT-IF, decision #6). No arbitrary guns on arbitrary hulls.

**3.3 Rules on the result.** The existing stock vehicle files stay the reference: a configuration that picks the stock modules resolves to a `VehicleDef` equal to the file (test for every vehicle, so the module data can never drift from the stock data). Dated blocks inside a vehicle (ERA from 1988) become dated STOCK choices of the matching slot. DATABASE shows modules as a sixth tab with sources and confidence.

## 4. What-if tools (Q5)

- **Library.** The duel and batch harnesses move from the `headless` binary into a library target (`headless` lib, or `crates/analysis`) so the client runs them on a worker thread without rendering. Both produce the same CSV as today.
- **Batch.** From the QUICK BATTLE screen: RUN BATCH (8, 16, 32 seeds), AI against AI with both generated plans, the scenario fixed and only the sim seed varied. Results: wins per side, losses per side by vehicle type and configuration, exchange ratio, mean and spread of the end time, first-round hits, kills by round type, with the assists listed. A COMPARE mode runs the same batch twice with one change (configuration A against B, or one parameter) and shows the two columns side by side. CSV export. `tanks-headless battle --params p.ron --seeds 1-16 --summary` gives the same numbers.
- **Duel test** in the workshop: configuration against an enemy vehicle or configuration at a range and aspect, both firing (TODO I3, mutual engagement), N trials: Ph of the first round, P(kill) within a time, time to first kill, rounds used. CALC values next to it: penetration of each loaded round by range against the opponent's front and side, and the reverse.

## 5. Client

- **Main menu:** QUICK BATTLE first, then SCENARIOS (the authored list, renamed from PLAY SCENARIO; decision #1), SCENARIO EDITOR, TERRAIN EDITOR, WORKSHOP, DATABASE, OPTIONS, QUIT.
- **QUICK BATTLE screen:** value rows as on the scenario editor's pages (same widget, keyboard and mouse), in four groups: BATTLE (mission, map, date, time, weather, length, victory), YOUR FORCE (side and doctrine; platoon rows `1 · TANK PLATOON · 4 × BULWARK A1 · STOCK`, with EDIT opening the workshop on that platoon's vehicle), ENEMY (doctrine, AUTO strength and mix or explicit platoons), SUPPORT (battery, obstacles, supply point, dismounts per side) and ASSISTS. Every row can be locked; RANDOMISE re-rolls the unlocked rows. The battle code (seed plus a short parameter hash) is shown and can be typed in to repeat a battle. Right: the map preview with both zones, the objective, the axes and the defender's positions (outline only), regenerated as rows change (J1's map preview). Buttons: START, RUN BATCH, SAVE AS SCENARIO (writes `<name>-custom`, then editable in the scenario editor), PRESETS.
- **WORKSHOP screen:** base vehicle list filtered by date; the slot rows; the resolved data sheet with CALC values and sources (DATABASE's sheet code); DUEL TEST; save, rename, delete configurations. HISTORICAL / WHAT-IF switch with anachronisms marked in text, not only colour.
- **After a quick battle:** the mission-end panel adds REMATCH (same code), NEW SEED, BACK TO SETUP; the score summary (§6) is shown for every battle.
- `Replay` gains the full `ScenarioDef` when the scenario is generated or configured (`scenario_def: Option<ScenarioDef>`), so AAR, `--save-replay` and `tanks-headless replay` work for quick battles.

## 6. Arcade assists

The simulation stays a simulation: assists change parameters, never rule 3 (the player still sees only the picture; truth only in the AAR). Each is off by default, shown in the briefing, on the result screen and in batch output, so assisted results are never mixed with plain ones:
- FAST REPORTS: the player side's report and order delays set to their minimum (a per-battle doctrine override).
- FREE TIME COMPRESSION: compression stays available in contact (still more ticks, rule 4).
- FULL RESUPPLY: an unlimited supply point in the player's zone.
- SHORT BATTLE: 15 or 20 min time limit, forces placed closer (zones two-thirds of the normal distance).
- Score summary for every battle: result, losses and kills by type, exchange ratio, rounds fired and first-round hit rate, time; it reads the AAR recorder (truth after the battle is allowed there).

## 7. Determinism, hash, tests

- Generation precedes the sim and uses its own seeded stream; resolution of configurations is a pure function. Neither touches sim state, so the golden hash in `m1.rs` and every authored scenario are unchanged (test: hash with `configs` empty equals today's).
- `battlegen` tests: same params and seed ⇒ identical RON; for each built-in map × each mission × 20 seeds the scenario validates, every unit stands on trafficable ground outside buildings and water, the attacker has a path to the objective, zones are at least the minimum distance apart, the defender's BPs are hull-down against the threat azimuth, and the sim runs 120 s without panic with the same state hash twice.
- Configuration tests: STOCK resolves to the vehicle file for every vehicle; mass and derived mobility follow a heavy kit; a load over the capacity and a module that does not fit are refused with a reason; an out-of-date module is refused in HISTORICAL.
- AI scenario test on a generated DEFEND: the defender occupies its BPs within 120 s; on a generated ATTACK: the attacker's recon makes contact before the main body is released.
- Balance check: a generated battle with the parameters of an authored one (e.g. `cw-village-defence`'s forces and date on `demo`) gives a win rate in the same band over 16 seeds (`run --summary`), as a sanity check of the placement, not a tuning target.

## 8. Picture and UI details

- Generated objectives, BPs and axes are control graphics of the player's side where they belong to it (they are the commander's plan), drawn as today; the enemy's are never shown.
- Radio and briefing text follow the brevity rule; grid references use the existing MGRS-style format.
- Configured vehicles show their configuration name on the status card and in the roster tooltip; DATA opens the resolved sheet.

## 9. Decisions (recommendations in bold)

| # | Question | Recommendation |
|---|---|---|
| 1 | Replace the authored scenario list? | **Keep it as SCENARIOS, put QUICK BATTLE first.** The authored scenarios are the exit tests of each phase and the curated content; removing them loses both. Quick battle becomes the main way in |
| 2 | Where does the generator live? | **A new graphics-agnostic crate `battlegen` producing a plain `ScenarioDef`.** No sim change; editor, replay, AAR and headless all work on its output; SAVE AS SCENARIO is free |
| 3 | Which missions first? | **ATTACK, DEFEND, MEETING ENGAGEMENT, RECON IN FORCE** (all map onto existing commander tasks). DELAY and endless waves later (Q7) |
| 4 | How is strength balanced? | **Platoon counts and FM 3-90-1 planning-ratio presets, no points.** A points cost would be an invented number per vehicle with no source; ratios are doctrinal and the batch shows the result |
| 5 | How deep is vehicle configuration? | **Two slices: ammunition load first (Q3), then modules for gun, sights, fire control, armour, ERA, smoke and powerpack (Q4)**, all resolved into a plain `VehicleDef`. Crew quality later (Q7) |
| 6 | Historical or free configuration? | **HISTORICAL by default (modules and rounds only on families and dates their sources show), WHAT-IF as a switch** that also allows data-marked plausible fits and out-of-date items, each flagged in text on every screen and result. Never arbitrary combinations |
| 7 | What-if analysis | **AI-vs-AI batch with COMPARE and CSV from the client, and a mutual duel test in the workshop**, from a shared harness library; `tanks-headless battle` gives the same numbers |
| 8 | Arcade | **Assists only (fast reports, free time compression, full resupply, short battle) plus a score summary**; all listed on every result; the fog of war and the physics stay |
| 9 | What is out? | **Crew quality, on-the-fly maps from a recipe and seed, DELAY and wave missions (Q7), speculative modules (with M9), campaign (V1)** |
| 10 | When? | **After release 0.1.4 and before M8e coding**: QB is client, data and a new crate, touches no sim behaviour and makes every later capability playable without authoring a scenario. M8e's plan decisions can be taken meanwhile. Releases follow the release-scope rule: 0.1.5 ships Q1–Q3 once validated by hand play |

## 10. Order of work (each about one commit)

1. Sources read and listed in `REFERENCES.md`; `BattleParams` and `orbat.ron` for both packs with sources; `validate_scenario` moved from the scenario editor into `sim-data`; tests.
2. `battlegen`: axis, objective scoring, defender BPs, attacker axes, unit placement, both `AiPlan`s, briefing; determinism and placement tests on the three maps; `tanks-headless battle`.
3. `Replay` with an embedded `ScenarioDef`; replay test for a generated battle.
4. Client QUICK BATTLE screen: rows, locks, randomise, battle code, start through the loading thread; menu change; screenshots.
5. Map preview on the setup screen; SAVE AS SCENARIO; REMATCH / NEW SEED; screenshots. **Q1–Q2 done.**
6. Ammunition: `AmmoDef.gun`, stowage capacity per vehicle (sourced), `VehicleConfig` with load, `ScenarioDef.configs`, `UnitDef.config`, `resolve`; STOCK-equality test for every vehicle; golden hash test.
7. WORKSHOP screen v1 (base vehicle, ammunition load, resolved sheet with CALC values, saved configurations); platoon rows open it. **Q3 done; candidate 0.1.5 after hand play.**
8. Module data per slot with sources and confidence (one commit per slot family: guns and stowage; sights and fire control; armour and ERA kits; smoke and powerpack); `fits`, `requires`, HISTORICAL / WHAT-IF; DATABASE modules tab.
9. WORKSHOP v2: slot rows, anachronism marks, mass and mobility effects shown. **Q4 done.**
10. Harness library; mutual duel (I3); duel test in the workshop; client batch runner with results and COMPARE; CSV. **Q5 done.**
11. Assists and score summary; presets. **Q6 done.** DESIGN.md §10.4, §13.1 and §14, TODO ticks, guide chapter (quick battle, workshop, what-if), then the user's hand play before any release.

## 11. Refinements taken while building (2026-11-29)

- **Parameters are concrete.** `BattleParams` holds no RANDOM fields: the setup screen's RANDOMISE fills the unlocked rows from its own seeded stream, and the generator's seed only drives placement. The last setup is kept in `<config dir>/tanks/quickbattle.ron`, so a battle is repeated with the same setup and seed, and shared as a saved scenario.
- **Dates stay strict in both modes.** WHAT-IF widens which vehicles a module or round fits, never the dates: an anachronism is asked for with the side's TECH YEAR, which scenarios already have. So era stays data and the sim's date filters (sensors, ERA tiles, dated stowage, rounds) are never bypassed.
- **Modules borrow from vehicles.** Most modules are a slot taken from a donor vehicle file (the A1's gun, the B's ERA), so no number is copied and each keeps its source; a module adds only its installed mass, its fits and its notes.
- **A configured vehicle is named `<base>~<config>`** in `UnitDef.vehicle`, its definition carried in `ScenarioDef.configs` and resolved by `DataSet::with_configs` in `Sim::new`. It plans on its base vehicle's speed raster (`BakedMap::mobility` falls back to the id before `~`); a heavier kit changes its physics and bridge loads in the sim but not the baked planning raster.
- **Assists:** time compression is already free in contact, so FREE TIME COMPRESSION is dropped. FAST REPORTS sets the player side's report and order delays to the doctrine's minimum in `Sim::new`, only when the flag is set.
- **Meeting engagements:** `VictoryDef.meeting` (default off): no attacker; a side holding the objective uncontested for the seize time wins; at the time limit the holder wins, otherwise a draw.
- **What-if batch:** the batch varies only the sim seed on one generated battle (same layout, new dice), so two batches differ only by the row changed. It runs on up to four threads; every run is deterministic on its own.
- **Workshop duel test** (I3, plan §4) is not built for 0.1.4: the batch with a baseline answers the same questions at platoon scale. It stays in TODO Q7.
- **Slots:** the workshop lists every slot the base has a stock module for; module data exists for the BULWARK and KURGAN families; other vehicles take ammunition loads only (TODO Q7).
