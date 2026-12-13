# AIR air support: design plan

Status: **agreed 2026-12-06 (lead, under the production roadmap)**: the eighteen recommendations of §12 accepted, with #5 (cluster munitions) and #6 (medium-altitude attack) recorded as decisions not to build (DESIGN.md §14 #60). TODO.md AIR: AS1–AS8. **Built 2026-12-07** (slices 1–9; `wp/air`, `wp/air2`): AS1–AS8 ticked, exit scenarios `air-cas-attack` and `air-helo-defence`, decisions DESIGN.md §14 #60 and #62..6; follow-ups AS9, AS10.

Goal: a company commander can ask for close air support and for attack helicopters, and must fight under the enemy's. A pair of attack aircraft or a team of attack helicopters arrives late, needs a target it can find, is dangerous to friends near the target, and can be driven off or shot down by air defence. Tanks and IFVs can see and shoot a helicopter that shows itself. Everything is a side asset with dated data, requested through the picture, never a code branch per era. Exit: two scenarios (fixed-wing CAS in the attack, attack helicopters in the defence) with scenario tests, the golden hash unchanged for every scenario without aircraft.

Scope rule (CLAUDE.md): **manned attack aircraft and manned attack helicopters only.** Every aircraft in this plan has a crew; air defence is crewed vehicles and crewed missile teams.

## Sources

Public sources only. Read state is given honestly: "read" means read for this plan; the rest are to be read in slice 1 before any number is taken from them, as M8D and M8E did.

Doctrine (to read in slice 1; the PDFs listed could not be text-extracted for this draft):
- **JP 3-09.3 *Close Air Support*** (2014, copy at irp.fas.org/doddir/dod/jp3_09_3.pdf; the 2003 JTTP edition is DTIC ADA429336, marked approved for public release): request types (preplanned, immediate), types of terminal attack control, the CAS brief ("9-line"), marks, danger close, abort, airspace coordination areas (formal, informal: lateral, altitude, time separation), check fire. If the current edition is not releasable, only the 2003 and 2014 editions are used.
- **ATP 3-09.32 *JFIRE: Multi-Service TTP for the Joint Application of Firepower*** (2023 edition listed by ALSSA; FM 3-09.32 2007 edition): risk-estimate distance tables for aircraft-delivered ordnance (the danger-close check), the close combat attack (CCA) brief for attack helicopters. Distribution to be checked; if restricted, the 2007 FM edition only.
- **FM 3-04 *Army Aviation*** (2020) and **ATP 3-04.1 *Aviation Tactical Employment*** (2016): attack by fire, battle positions and firing positions, terrain flight (nap of the earth, contour, low level), the forward arming and refuelling point (FARP).
- **FM 1-112 *Attack Helicopter Operations*** (1997) and **FM 3-04.126 *Attack Reconnaissance Helicopter Operations*** (2007, supersedes it): holding area, attack position, battle position selection, unmask and remask, hover, running and diving fire, Hellfire modes, threat stand-off.
- **FM 90-21 *Joint Air Attack Team Operations*** (1983): A-10 and attack helicopters together against an armoured attack, the Cold War pattern this plan models.
- **FM 44-8 *Small Unit Self-Defense Against Air Attack*** (1981) and **FM 44-100 *US Army Air and Missile Defense Operations*** (2000): air guards, passive and active measures, weapons control status for air defence, volume fire.
- **FM 17-15 *Tank Platoon*** (1996) ch. 4 and **ATP 3-20.15** (2025): the platoon battle drill *react to air attack* (a DTIC index of tank platoon drills lists it; steps to be read).
- **ATP 1-02.1 *Multi-Service Brevity Codes***: radio terms (IN, OFF, TALLY, CLEARED HOT, ABORT, PLAYTIME).
- **FM 100-2-1** (1984) aviation in the offensive and air defence of the march and attack; **FM 100-2-3** (1991) equipment data for Frogfoot, Hind, ZSU-23-4, SA-13, SA-14/16/18 and the regimental air defence battery.

Equipment (read December 2026; secondary summaries, so `low` at best, `estimate` where they give nothing):
- Wikipedia: *Fairchild Republic A-10 Thunderbolt II* (A-10A operational October 1977; A-10C upgrade 2005–2011; about 300 kn in the attack; titanium "bathtub" about 540 kg, tested against 23 mm; Desert Storm: 4 lost to missiles, 11 hit by guns). *GAU-8 Avenger* (3,900 rounds/min, 1,174 rounds carried, 1,010 m/s, 80 % of rounds in a 12 m circle at 1,220 m from a 30° dive, bursts of 1–2 s; PGU-14 API about 69 mm at 600 m). *Sukhoi Su-25* (in service 1981; GSh-30-2 with 250 rounds; S-5/S-8/S-24/S-25 rockets, FAB-250/500, Kh-25ML and Kh-29L; Afghanistan: 21–23 lost in about 60,000 sorties).
- *Boeing AH-64 Apache* (AH-64A introduced 1986, AH-64D delivered 1997; 16 Hellfire, or 8 Hellfire and 38 rockets; 1,200 rounds of 30 mm; endurance about 2.5 h; crew compartment rated against 23 mm; Desert Storm 278 tanks claimed; Karbala 2003: 31 damaged, 1 lost to ground fire). *Bell AH-1 Cobra* (TOW Cobras from the mid-1970s, AH-1F the final Army version, Army active service to 1999; M197 20 mm). *Mil Mi-24* (Shturm carried; S-8 preferred rocket; tub armour; Afghanistan: Stinger the main threat, tactics moved to nap of the earth with flares). *Kamov Ka-50* (fielded 1995, 18–19 built; 12 Vikhr, about 8 km, laser guided; 2A42 with 460 rounds; cockpit rated against 12.7 mm), Ka-52 (in service 2011).
- *AGM-114 Hellfire* (114A semi-active laser, about 8 km; 114K tandem from 1993, 11 km; 114L millimetre-wave radar, fire-and-forget, from 1995). *9K114 Shturm* (1976, SACLOS radio command, 0.4–5 km, 345 m/s, 560–600 mm). 9M120 Ataka, AGM-65 Maverick, Vikhr penetration and dates: to read (`estimate` until then).
- Air defence: *ZSU-23-4 Shilka* (1965; 2,000 rounds, 3,400–4,000 rounds/min, effective about 2.5 km slant and 1.5 km altitude, radar about 20 km, bursts of 3–10 rounds per barrel). *9K35 Strela-10* (1976; 9M37 0.8–5 km, 25–3,500 m; 4 ready, 8 reloads; 9M333 from 1989). *2K22 Tunguska* (1982, limited service 1984; 30 mm guns 0.2–4 km with 1,904 rounds; 9M311 radio command to 8 km; radar 18 km; gun reaction 8–10 s). *M163 VADS* (1968–1994 in US service; effective about 1,200 m; range-only radar, visual acquisition). *FIM-92 Stinger* (1981; 0.2–4.8 km, to 3.8 km altitude; FIM-92C from 1989; two-man team; Afghan Pk claims from 79 % (Mujahideen reports) down to about 10 % (Soviet loss figures)). *9K38 Igla* (Igla-1 1981, Igla 1983, Strela-3 1974; Igla-1 manufacturer Pk 0.30–0.48, 0.24 against flares).

## 0. Scope

In: fixed-wing close air support by a pair of aircraft (AS2), attack helicopter teams on call (AS3), air defence vehicles and missile teams and ground weapons against helicopters (AS4), automatic airspace coordination with artillery check fire (AS5), commander AI use and scenario and quick-battle availability (AS6), power lines as a helicopter hazard (AS7), client, editor, database and guide (AS8).

Out (not built; none of these is a deferred item): air-to-air combat and fighter cover; interdiction beyond the map; air assault and transport helicopters; medium-altitude attack profiles with targeting pods (decision #6); cluster munitions (decision #5); aircraft as player-steered units with checkpoint plans (decision #3); suppression of enemy air defence as a planned mission (the player can still call artillery on an air defence vehicle); electronic warfare against aircraft beyond flares; aircraft losses carried between battles (campaign, V1). Tank combat stays the theme: aircraft are modelled to the level a company commander sees them (arrival, passes, effects, losses), not as flight simulation.

## 1. What exists

| Need | Already in the code | Gap |
|---|---|---|
| A side asset called through the net | Batteries (`SideDef.fire_support`, `sim::fires`, FIRE SUPPORT panel); calls cross the net with the doctrine's order delay and jamming (`Sim::step` §1) | no asset with a flight path or an on-station window |
| Line of sight to a raised point | `terrain::los::sight(g, from, eye_agl, to, heights)`: eye and target heights are above ground | nothing sits above a few metres; heights for a hovering or flying aircraft are just larger numbers |
| Detection | Johnson / TTPF / ACQUIRE with per-band atmosphere and smoke (`sensors.rs`), cueing (`cued`) | target looks for an aircraft (size, sky background, rotor and noise cues) |
| Shots and damage | `gunnery::resolve` with plunge angle and a top face; guided missiles with the operator in the loop (`antiarmour.rs`); `Outcomes` tables | aircraft as targets (thin armour, own damage table); a strafing burst from above; bombs and rockets |
| HE bursts | `fires::burst` (one global `HeEffects`) | per-munition radii and tables for bombs and rockets |
| Squads with special launchers | `anti_armour` on squad types (§14 #32) | an `anti_air` launcher for missile teams |
| Doctrine default + leg setting + branch | ON CONTACT, ON AMBUSH, ON OBSTACLE (§14 #34) | ON AIR ATTACK and an AIR ATTACK branch |
| Map features | authoring linear features; TERRAIN.md §5.7 lists power lines as display only | not in the generator, baker or display |

## 2. Model

### 2.1 Entities (decision #1)

- **Air assets** are scenario items of a side, like batteries: `SideDef.air_support: Vec<AirAssign>` (callsign, aircraft type, number of aircraft, availability, sorties, base point). The asset holds the state: ON CALL, EN ROUTE, ON STATION, ATTACKING, RETURNING, REARMING, SPENT, LOST.
- **Aircraft are World entities only while they are over the battle.** A new optional component `air: Option<AirState>` (altitude above ground, flight phase, airspeed, fuel and time left, asset index) sits next to the existing ones (DESIGN.md §4.4, CLAUDE.md rule 5). The entity has `vehicle: Some(vi)` pointing at a *target definition* that `sim-data` resolves from the aircraft data at load (dimensions, armour, sensors, fire control, armament, class), the same way the workshop resolves `<base>~<config>` into a plain `VehicleDef`, so sensors and gunnery need no second code path. It has no ground mobility state; the air module moves it.
- **Helicopters** are on the map for the whole sortie (holding, moving, hovering in a battle position, returning). **Fixed-wing aircraft** exist from the moment they enter the map to the moment they leave it after their last pass: tens of seconds per pass. Off-map transit and turnaround are timers on the asset.
- Aircraft are **not platoons**: no platoon AI, no checkpoint plans. The air module runs their behaviour (1 Hz decisions, 20 Hz movement). They are not force for victory and do not hold objectives (as support vehicles, §14 #36); losses appear in the AAR and the score.

### 2.2 Flight (decision #2)

Kinematic, not aerodynamic: a 3D polyline flown at a data airspeed with limits on climb, descent and turn rate, with terrain following at a clearance above ground and canopy (`Ground::height` + canopy + clearance). Data per type: cruise, attack and nap-of-the-earth speeds, clearance per flight mode (nap of the earth, contour, low level; numbers from ATP 3-04.1 in slice 1), hover. Helicopter routes are planned on a coarse flight raster that costs exposure to known enemy air defence (its picture only, rule 3) and forbids crossing a power line below wire height (§7). Positions off the map are allowed for fixed-wing run-ins; ground height there is the nearest edge value.

### 2.3 Seeing aircraft and being seen

- **Line of sight** uses `sight()` unchanged: the aircraft's sample heights are its altitude above ground plus its own heights (skids, fuselage, rotor). A helicopter hovering behind a crest at a few metres is masked; at unmask height it is seen like a tank on the skyline. A mast-mounted sight (where the type has one, by date) gives a higher eye than the fuselage, so the crew can look before it shows the fuselage.
- **Detection** by ground observers uses the same Johnson / ACQUIRE pipeline with an aircraft target look: size from the data, a sky-background contrast factor when the line of sight ends above the horizon, and cue factors from data (rotor flicker and noise for helicopters, speed and noise for jets; all `estimate`). Air defence vehicles with a search radar acquire any aircraft above the radar's minimum altitude inside its range and line of sight, without the optical search.
- **Aircrew** see the ground through their own sensors (eyes, sights, thermal imagers, Maverick seekers, by date) from altitude, through the same pipeline. A fixed-wing pass needs the crew to acquire the target before release (§3.3).
- The picture gets two contact kinds, `RotaryWing` and `FixedWing`, with the usual spot reports. A jet seen for a few seconds becomes a short-lived contact; its run-in heading is reported (`2: AIR, FIXED WING, TWO, HEADING 2700.`).

### 2.4 Shooting at aircraft and being shot by them

- **Helicopter weapons** are an `armament` with a load of rounds like a Bradley's (gun, rockets, missiles), fired through the existing vehicle gunnery and `resolve`. SACLOS and laser missiles keep the helicopter unmasked until impact (operator in the loop, `antiarmour.rs` rule); a fire-and-forget missile (AGM-114L from its date) lets it remask at launch.
- **Ground fire at helicopters** goes through `resolve` against the helicopter's silhouette: tank main guns (HEAT and multipurpose rounds; sabot only as a last choice), IFV autocannon, coax and squad small arms (burst model, a small chance per hit). Armour is per face and thin (tub armour against 12.7 mm or 23 mm by type). A new damage table `aircraft` (shot down / damaged / no effect) replaces the tank tables for the class.
- **Air defence** (§5) engages both helicopters and jets. Jets are engaged only by air defence (no volume small-arms fire at jets, decision #7).
- **Fixed-wing weapons** (§3.4) use the same penetration and damage code where a round strikes a vehicle, and a per-munition HE burst for bombs and rockets.

### 2.5 Damage to aircraft (decision #8)

Three outcomes: **shot down** (entity destroyed, wreck marker), **damaged** (mission kill: the aircraft breaks off and returns; the asset loses it for the battle), **no effect**. A damaged helicopter or jet ends its pass at once (`HOG 12: HIT, RETURNING.`). Flares (by date, per type) cut the chance of an infrared missile hitting by a data factor per launch.

## 3. Fixed-wing close air support (AS2)

### 3.1 Request

`Command::RequestAir { asset, target, mark, heading, danger_close }` from the AIR SUPPORT panel, the map context menu or a plan action REQUEST AIR at a checkpoint (as CALL FOR FIRE is today):
- **target**: a point, or a contact (its position is updated from the picture until the brief is passed);
- **mark** (JP 3-09.3 marks): NONE, SMOKE (an own smoke or WP cloud within a data radius of the target when the flight reaches the IP; the request can ask a battery for one WP round timed for it), LASER (an own unit with a designator in line of sight, by date and type; Blue FIST class only, data);
- **heading**: final attack heading, optional; by default the run-in is chosen parallel to the line between the requester's nearest own units and the target (JP 3-09.3: a run-in parallel to the friendly line keeps the long and short errors off friends), avoiding known enemy air defence rings where possible;
- **danger_close**: the commander accepts friendly units inside the risk-estimate distance (§3.5).

The request is a radio order (doctrine order delay, jamming repeats), then the asset's **response time**: from ON CALL (ground or airborne alert, data per assign) to the IP. If the asset is ON STATION, only a brief delay (data, `estimate`) remains. Refusals have reasons, like `DenyReason`: NOT AVAILABLE, SPENT, NO SORTIES, OUT OF WINDOW.

### 3.2 The pass

At tasking the asset builds a deterministic flight path from an IP beyond the map edge on the run-in heading: low-level ingress at the data clearance and speed, pop-up at a data distance from the target, roll-in to a dive angle per weapon, release at the weapon's release range, pull-off and egress low, turning away from the requester's side. Data per weapon delivery: dive angle, release slant range, pop-up distance and apex height (`estimate` unless ATP 3-04.1 or JP 3-09.3 gives typical values). Two aircraft fly the pass in trail, the second a data interval behind. Each aircraft makes up to the type's passes per sortie, limited by playtime and weapons. Radio: `HOG 11: IN, HEADING 2700.`, `HOG 11: OFF, TWO PASSES REMAINING.`, `HOG 11: WINCHESTER.` (no weapons left), `HOG 11: BINGO, RETURNING.`

### 3.3 Acquisition, mark and dry passes

From the pop-up the crew searches for the target with the detection pipeline. A mark cues the search (the existing `cued` rule: no field-of-view search penalty) and puts the aim on the marked point; no mark leaves a talk-on: an uncued search from the briefed point. The pilot releases only on a vehicle or squad acquired within a data radius of the briefed target: `HOG 11: TALLY.` If not acquired by the release point, the pass is dry (`HOG 11: NO TALLY, RE-ATTACKING.`) and costs playtime. Aircrew attack what they acquire near the briefed point; whether they can take an own vehicle for the target is the M8e2 misidentification option (decision #12), off by default.

### 3.4 Weapons (decision #5)

Aircraft weapons are ammunition data (`data/ammo/`), with dates, sources and confidence, and a delivery block:
- **Gun** (GAU-8, GSh-30-2): a strafe of `burst_s × rate` rounds along a short line through the aim point, each round scattered by the gun's dispersion (5 mil, 80 % circle). A round hits a vehicle if its ground point falls in the vehicle's footprint widened by its height over the tangent of the dive angle; the face is the top above the damage table's top-hit angle, else by aspect, and penetration and damage go through the shared `resolve` code. API against roof armour is the A-10's tank kill, as designed.
- **Rockets** (Hydra 70 / S-8 class): a salvo with wide dispersion; HEAT rockets resolve as hits, HE rockets as small bursts.
- **Unguided bombs** (Mk 82 / FAB-250/500): one impact per bomb with a delivery error from data; the burst uses per-munition HE effect radii and tables (generalising `fires::burst` from one global `HeEffects` to a set by id).
- **Guided missiles** (AGM-65 A/B/D by date, Kh-25ML and Kh-29L with the Su-25's own laser rangefinder-designator (Klen-PS class; to confirm)): one missile per target, through `resolve` with the dive as plunge angle.
- **Laser-guided bombs** (GBU-12 class): only with a laser mark (§3.1); else not loaded.
Each type has load presets (ANTI-ARMOUR, GENERAL) per date. The crew picks the weapon for the acquired target from the load: gun or missile against armour, bombs and rockets against groups and infantry.

### 3.5 Danger close and abort

- Each weapon has a **risk-estimate distance** at 0.1 % probability of incapacitation from the ATP 3-09.32 table (value, source, confidence in data). The request is refused (`DANGER CLOSE, NOT ACCEPTED`) if an own unit is inside it, unless the commander accepts danger close. The check runs again at release: an own unit inside the distance and no acceptance means no release (`HOG 11: ABORTING, FRIENDLIES.`). Own positions are the side's own reported positions (with M8e2 position lag where that option is on).
- **ABORT** (player command, any time before release; radio delay as a control signal: immediate, like a code word) stops the pass; the aircraft re-attacks or returns as its playtime allows.
- The AI never accepts danger close (decision #9).

## 4. Attack helicopters (AS3)

### 4.1 Request and task

`Command::RequestAir { asset, task }` with task **ATTACK BY FIRE**: an engagement area (point and radius, or an existing EA graphic), optional battle position area, and a time window or "until winchester". **RETURN** sends the team home. The request crosses the net like any order; the team leaves its base (an off-map edge point or a FARP point placed in the scenario) after the asset's response time. Radio terms follow the CCA brief (ATP 3-09.32): target, friendly positions, mark.

### 4.2 Battle position and firing positions

Like the hull-down finder (`ai::position`), but for a hover: the team (2 aircraft, data) picks firing positions inside the BP area (or, without one, within the stand-off band of the EA: beyond the known enemy air defence and direct-fire threat, inside the missile's range, both from data and the picture) where the aircraft is masked from the EA at its masked hover height and sees it at its unmask height. Positions are a few hundred metres apart (data). Route in at nap of the earth (§2.2).

### 4.3 Engagement cycle (FM 1-112 / FM 3-04.126; to confirm in slice 1)

Mask → unmask (rise to unmask height: data time) → search (sensor pipeline from the sight) → fire (gun or missile by target and range, the usual round selection) → keep the target in the sight for a command or laser missile's flight → remask → move to another firing position after a data number of shots or seconds unmasked. Hover fire only in the first build; running fire for rockets and the gun at the edge of the EA if the data says so. Weapons control status applies as for a platoon (the team takes WEAPONS FREE / TIGHT / HOLD). Under fire (suppression on the aircraft, a missile launch seen at it) the team remasks at once and shifts.

### 4.4 Return, rearm and refuel

At winchester, at bingo fuel (endurance from data minus transit), damaged, or on RETURN, the team flies out and the asset is REARMING for its turnaround time (`estimate`), then ON CALL again while sorties remain. A team that loses one aircraft goes on with one if doctrine allows (data, default: returns).

## 5. Air defence (AS4)

- **Air defence vehicles** are vehicles with class `AirDefence` and an `air_defence` block: search radar (range, minimum altitude) or optical acquisition only, reaction time from acquisition to first shot, and either a **gun** mode (burst length, a hit chance per burst by slant range against fixed- and rotary-wing targets from a small data table, then the aircraft damage table per hit) or a **missile** mode (missiles ready and reloads, minimum and maximum range and altitude, flight speed, a kill chance per missile against a non-manoeuvring target, guidance: infrared (fire-and-forget, flare factor by the target's countermeasures date) or radio command (the gunner must keep the target in sight until impact)). Gun systems also fire at ground targets through their normal armament (the ZSU-23-4 against light armour).
- **Missile teams** (Stinger, Igla, Strela-3) are squads with an `anti_air` launcher entry, as AT teams carry `anti_armour` (§14 #32): set-up time, the same missile data, one shot then reload.
- **Engagement rules**: an air defence crew fires only at an aircraft recognised as enemy, under its weapons control status (FM 44-100: weapons free / tight / hold). Fratricide of own aircraft only with the M8e2 option (decision #12). Each engagement is one burst or one missile; a missile in flight is an object with a time of flight (a fleeing jet may leave its envelope).
- **Calibration** (decision #7): the kill chances are `estimate`, set so that the historical patterns hold: low-flying jets and helicopters that stay over a covered force lose aircraft (Yom Kippur ZSU-23-4, Afghanistan, Karbala 2003); a helicopter team engaging from stand-off beyond the guns and outside a masked area survives (Desert Storm); flares cut infrared missile kills by a large factor (the Igla-1 figure of 0.30–0.48 falling to 0.24). The manufacturer figures are an upper bound; a combat degradation factor in data brings them down (the 79 % against 10 % Stinger dispute is the warning). A `tanks-headless airdef` harness gives Pk per engagement against range for each pairing, like `duel`.
- **React to air attack** (FM 17-15 / ATP 3-20.15 drill, FM 44-8; steps to be read): a platoon that sees an air attack on itself or is fired on by a helicopter reports (`1: AIR ATTACK, HELICOPTERS, DIRECTION 4800.`) and, by its leg setting **ON AIR ATTACK**: DISPERSE (default: a moving platoon opens its intervals and steers off the attack heading to the nearest cover within a data distance, then resumes) or CONTINUE. Helicopters in range are engaged under the normal weapons control. Branch condition **AIR ATTACK** (§14 #34 standing rule).

## 6. Airspace coordination (AS5)

Each CAS pass opens an **informal airspace coordination area** (JP 3-09.3: separation by lateral distance and time): a corridor along the pass from the map edge through the target and the egress, with a data width, from a data lead time before the flight enters until it leaves. While it is open, the side's batteries hold any mission whose line of fire crosses it (`CHECK FIRE, AIR`), and missions resume afterwards (a delayed mission, not a refused one); a call made during the window is accepted with a later ETA. Helicopter battle positions get the same treatment around the BP while the team is in it. The corridor is drawn on the map. No altitude separation is modelled (every aircraft is low), and the enemy's artillery does not hit aircraft. No player-drawn restricted operations zone in the first build (decision #11).

## 7. Terrain for aviation (AS7)

- **Power lines** become an authoring linear feature (`power_line`, pylon height and spacing; TERRAIN.md §2.2 and §2.4 already list the type), baked into a list of segments with wire height. They are drawn on the map (both sides know them: map data). They do not block ground sight or ground movement.
- Helicopter routes may cross a line only by climbing above the wires (a short exposure) or at a pylon; nap-of-the-earth flight under wires is never chosen. No wire strikes (the AI flies only known lines), so the hazard is a cost in exposure and route choice.
- The generator adds lines only on recipes that ask for them, so `demo`, `uplands` and `town` keep their baked output; a bake format change bumps `BAKER_VERSION` (maps regenerate, nothing else moves).

## 8. Commander AI and scenarios (AS6)

- **Doctrine** gets an optional `air_support` block per pack: when to request (attack: on entering the battle phase, CAS on the freshest group of contacts on the objective that is not danger close; defence: when contacts cross the commander's trigger or reach a battle position, attack helicopters on the engagement area in front of it and CAS on the largest fresh group), minimum gap between requests, and that danger close is never accepted. Red's pack uses the same mechanism for Su-25 and Mi-24 (FM 100-2-1: aviation fire support of the attack); no code branch per side. The AI reads only its picture and its own asset views.
- **Scenarios**: `SideDef.air_support` (`AirAssign`: callsign, type, aircraft, availability window from/to, response time, sorties, base point, load preset). Air defence vehicles and teams are ordinary units. The validator checks dates and that the base point is on or beyond the map edge.
- **Quick battle**: an AIR SUPPORT row (NONE / OWN / ENEMY / BOTH). The generator takes the side's air assets from the doctrine pack's `orbat.ron` by year (first in service), and adds the pack's organic air defence (a ZSU-23-4 or Strela-10 section with Red platoons; an M163 or Stinger team with Blue, by year) to a side facing air. Assists list it.

## 9. Client (AS8)

- **Symbols** (APP-6D / FM 1-02.2): military fixed wing and rotary wing in the air frame with the attack modifier, air defence units (guns, missiles, man-portable) in the land frame. Contacts age as usual; a seen jet shows its heading.
- **Map**: the attack run as a line with the IP side, release point and egress; the open airspace coordination corridor; helicopter BP area and firing positions while a team is tasked; holding point and FARP; power lines.
- **AIR SUPPORT panel** (like FIRE SUPPORT): each asset with type and number, state and time (ON CALL 15 MIN, ON STATION 18 MIN PLAYTIME, REARMING 20 MIN, LOST 1), load; REQUEST tool (target or contact, mark, heading, DANGER CLOSE toggle), ABORT, RETURN. Context menu on a contact: REQUEST CAS / REQUEST ATTACK HELICOPTERS. Plan action REQUEST AIR at a checkpoint. ON AIR ATTACK leg setting and AIR ATTACK branch in the existing lists.
- **Radio**: terse brevity as listed above; requests, IN / OFF, TALLY / NO TALLY, ABORT (no separate CLEARED HOT call: the accepted request is the clearance), WINCHESTER, BINGO, HIT, SHOT DOWN, CHECK FIRE.
- **DATABASE**: AIRCRAFT tab (types, dates, weapons by date, protection, endurance), aircraft weapons under AMMUNITION, AIR DEFENCE rows on vehicle and squad sheets, risk-estimate distances; source and confidence on every row.
- **Scenario editor**: an AIR page (assets per side with the rows above), air defence units from the existing unit rows, the base point by click. Problem list entries for dates.
- **Guide**: a chapter section "Air support and air defence".
- Screenshots of each with the CLI scripting (`--screen`, `--advance`), as for every client slice.

## 10. Determinism, hash, replays, performance

- One new seeded stream `air` for every air and air-defence draw. Air state (assets, aircraft entities, missiles in flight, coordination areas) is hashed only when a side has air assets or air defence fires; scenarios without either draw nothing new, so the golden hash and the balance batch are unchanged (checked in the first sim commit and said so).
- New commands (`RequestAir`, `AbortAir`, `ReturnAir`) and scenario fields are additive (`#[serde(default)]`); `SIM_VERSION` bump; old replays refused cleanly as before.
- Cost: a few aircraft add a few rows to the 4 Hz sensor loop; jets exist for tens of seconds. Air defence radar acquisition is one sight check per radar and aircraft per sensor tick. `tanks-headless bench` re-run on the exit scenarios.

## 11. Tests and exit scenarios

- Unit tests: flight path is deterministic and respects clearance; a strafe pattern against a reference dispersion (80 % in 12 m at 1,220 m); the risk-estimate check; flare factor; per-munition burst radii.
- Synthetic scenario tests (`crates/sim/tests/air.rs`): a helicopter hovering behind a crest at masked height is not seen by a tank 2 km beyond, and is seen once unmasked; a SACLOS missile misses if the helicopter is forced to remask before impact; a CAS request with an own platoon inside the distance is refused without danger close and accepted with it; ABORT before release means no impact; a battery mission whose line of fire crosses the corridor is held and then fired; a ZSU-23-4 covering a target makes a low pass costly (Pk over seeds within a band); a team returns at winchester and comes back after its turnaround.
- **Exit scenario 1, `air-cas-attack`** (1987, `uplands`): a Blue tank company attacks a Red company position covered by a ZSU-23-4 and a Strela-10, with a pair of A-10A on call and a battery for marks. Tests: the pass arrives within response plus transit; with a WP mark the flight acquires and kills; the Red air defence sometimes damages an aircraft; Blue seizes the objective more often with CAS than without (AI-vs-AI batch, seeds 1–8).
- **Exit scenario 2, `air-helo-defence`** (1987, `uplands`): a Blue company defends with an AH-64A team on call against a Red tank battalion's attack with an organic ZSU-23-4 / Strela-10 / Igla cover and a Mi-24V pair in support. Tests: the team occupies a BP, kills from stand-off, shifts after firing, returns to rearm; Red's helicopters are engaged by Blue tanks and the Stinger team.
- `crates/headless/tests/scenarios.rs` runs both twice for equal hashes; balance batch of the two plus the full set (unchanged expected).

## 12. Decisions (recommendations in bold)

| # | Question | Recommendation |
|---|---|---|
| 1 | Entity model | **Helicopters are World entities with an `air` component for their whole sortie; fixed-wing aircraft are World entities only while over the map (each pass), otherwise timers on a side asset like a battery.** Both use a target definition resolved by `sim-data` into a plain `VehicleDef`, so sensors, gunnery and damage need no second path. A pure fire-support model (no entity) for jets was rejected: air defence, the picture and the AAR then need special cases |
| 2 | Flight model | **Kinematic 3D paths with speed, climb and turn limits and terrain following at a data clearance**; no aerodynamics, no player flying |
| 3 | Control | **Intent-level requests to an asset** (CAS on a target with mark and heading; ATTACK BY FIRE on an engagement area with an optional BP; ABORT; RETURN), plus a plan action REQUEST AIR at a checkpoint. Aircraft are not platoons and take no checkpoint plans |
| 4 | Request flow | **One radio order through the side's net** (order delay and jamming as today) **plus the asset's response time**; the JTAC/TACP chain is abstracted into that delay. One control type: the aircrew must acquire the target themselves (marks help) |
| 5 | Weapons in the first build | **Gun, rockets, unguided bombs (Mk 82 / FAB-250/500 class), AGM-65 and Kh-25ML/Kh-29L, laser-guided bombs only with a laser mark; helicopter ATGMs TOW, Hellfire (A, K, L by date), 9M114 Shturm, 9M120 Ataka, 9K121 Vikhr.** **Not built (decision, 2026-12-06):** cluster munitions (Mk 20 Rockeye, CBU-87, RBK-500) would need a submunition-pattern effect that kills armour over an area in one pass, which would change the tank-scale game; low-level CAS with guns, rockets, bombs and missiles is the company-level pattern |
| 6 | Attack profiles | **Low-level only** (the Cold War and FM 90-21 pattern: ingress low, pop-up, dive, egress low). **Not built (decision, 2026-12-06):** medium-altitude attack with targeting pods (post-1991) makes the aircraft immune to most short-range air defence, which would change the tank-scale game; low-level CAS is the company-level pattern |
| 7 | Who can shoot at aircraft | **Air defence vehicles and missile teams at everything; tank guns, IFV autocannon, coax and small arms at helicopters only.** No volume small-arms fire at jets (its effect at tank scale is negligible). Kill chances are `estimate`, calibrated to the historical patterns in §5 with a `tanks-headless airdef` harness |
| 8 | Aircraft damage | **Shot down / damaged (mission kill, out for the battle) / no effect**, from one `aircraft` damage table; flares by date. Aircraft are not force for victory; losses count in the AAR and score |
| 9 | Danger close | **Risk-estimate distances at 0.1 % PI from ATP 3-09.32 per weapon; refused unless the player accepts danger close; checked again at release; the AI never accepts it** |
| 10 | Marks and acquisition | **Aircrew acquire through the detection pipeline from the aircraft; a smoke or laser mark cues the search (existing `cued` rule); no mark = uncued talk-on with a risk of a dry pass.** The request can ask a battery for one WP marking round |
| 11 | Airspace coordination | **Automatic informal ACA per pass and per occupied helicopter BP (lateral and time separation): own artillery missions whose line of fire crosses it are held, then fired.** No altitude separation, no player-drawn zones in the first build |
| 12 | Fratricide | **Air defence fires only at aircraft recognised as enemy, and aircrew attack only enemy they acquire; both can go wrong only under the M8e2 misidentification option** (§14 #45), off by default. HE from bombs and rockets already hits friend and foe alike, so danger close is real without the option |
| 13 | React to air attack | **A platoon drill with a doctrine default (DISPERSE), a leg setting ON AIR ATTACK (DISPERSE / CONTINUE) and a branch condition AIR ATTACK**, following §14 #34; steps from FM 17-15 / ATP 3-20.15 and FM 44-8 read in slice 1 |
| 14 | Power lines | **Display and helicopter route hazard only** (climb over, never under; no wire strikes, no effect on ground sight or movement); added by recipes that ask, so the built-in maps keep their bake |
| 15 | Availability | **`SideDef.air_support` with a window, response time and sorties; quick battle AIR SUPPORT row (NONE / OWN / ENEMY / BOTH) by year from the ORBAT, with the pack's organic air defence added to a side facing air.** Authored v1 scenarios unchanged |
| 16 | Aircraft and air defence set in the first build | **Blue: A-10A (1977), AH-1F (TOW Cobra, to 1999), AH-64A (1986), AH-64D (1997). Red: Su-25 (1981), Mi-24V (Shturm), Ka-50 (1995, noted as built in tiny numbers), Ka-52 (2011). Air defence: ZSU-23-4, 2K22, 9K35 Strela-10, M163 VADS (to 1994), Stinger and Igla teams (Strela-3 before 1983).** Harrier (AV-8B, 1985) as an optional second Blue fixed-wing type in the data slice if a source set is found; Tornado left out (an interdiction aircraft, not company-level CAS). A modern Blue air defence vehicle (Avenger / M6 class) is added if the 2005 quick battles need one; dates checked in slice 1 |
| 17 | Hash and determinism | **One `air` stream; air state hashed only when present; golden hash unchanged; `SIM_VERSION` bump for the new commands** |
| 18 | Exit | **Two scenarios on `uplands`, 1987: CAS in the attack, attack helicopters in the defence**, with the tests in §11, plus quick-battle coverage of every mission with air on |

*Update 2026-12-13 to decision #16 (TODO NAT13, NAT14, NAT16): national types added as data after the first build: attack helicopters, air defence vehicles and missile teams, and attack jets including the Harrier GR3 and GR7 (a Wikipedia source set was found); interdiction aircraft (Tornado, Su-24, Su-34, JH-7, Mirage 2000D) stay out as decided.*

## 13. Order of work (each about one commit)

1. Sources read (§Sources), `REFERENCES.md` section; data: `data/aircraft/*.ron` (aircraft with dates, speeds, endurance, playtime, turnaround, protection, sensors, loads by date), aircraft weapons in `data/ammo/` (with delivery blocks and risk-estimate distances), per-munition HE effects, the `aircraft` damage table, air defence vehicles and missile teams; loader tests; DATABASE rows.
2. Sim core: `air` component, resolved target definitions, kinematic flight with terrain following, sensors and line of sight with altitude for observers and targets, `RotaryWing` / `FixedWing` contacts; synthetic tests (masked and unmasked helicopter).
3. AS3 attack helicopters: asset state machine, `RequestAir` (ATTACK BY FIRE, RETURN), hover BP finder, engagement cycle, operator in the loop, ground fire at helicopters, return and rearm; tests.
4. AS4 air defence: `air_defence` vehicles, `anti_air` teams, acquisition, reaction, gun bursts and missiles in flight, flares, aircraft damage; react-to-air-attack drill with ON AIR ATTACK and the branch; `tanks-headless airdef`; tests.
5. AS2 fixed-wing CAS: request, response, path, acquisition and marks, weapons delivery (strafe, rockets, bombs, missiles), danger close, ABORT, re-attack; AS5 coordination corridor and check fire; tests.
6. AS6 commander AI (`air_support` doctrine blocks, both packs) and the scenario format; tests.
7. AS7 power lines: feature, bake, display, routing; `BAKER_VERSION`; recipe flag.
8. AS8 client: symbols, map graphics, AIR SUPPORT panel and request tool, context menu, plan action, radio, DATABASE tab, editor AIR page, quick-battle row; screenshots.
9. Exit scenarios and tests, AI batch, balance batch, DESIGN.md §13.1 and §14, TODO ticks, guide section; then the user's hand play before any release (release scope rule).
