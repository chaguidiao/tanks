# Changelog

All notable changes to Tanks (working title). Dates are release dates. Per-feature detail,
sources and the reasons behind each decision are in `docs/DESIGN.md` (§13.1 status, §14
decisions); open work is in `docs/TODO.md`.

## Unreleased

### Vehicle side views
- The DATABASE shows wireframe side views instead of boxes and circles, for the 23 vehicles whose
  public reference drawing passed a scale check. The other vehicles show their numbers alone.
  Every picture says that it is an estimate from public sources, not to scale and not an accurate
  model. DESIGN.md §14 #109.

### National tank fleets
- Seventeen main battle tanks from eight nations: LEOPARD 1A5, 2A4 and 2A6 (Germany); AMX-30B2
  and LECLERC (France); CHALLENGER 1 and 2 (UK); TYPE 96A, 99 and 99A (China); MERKAVA MK 2, 3
  and 4 (Israel, the Mk 4 with Trophy from 2011); M60T and ALTAY (Turkey); AL-KHALID (Pakistan);
  ZULFIQAR-1 (Iran). Twenty-three new rounds, including the rifled British 120 mm with HESH.
- Each nation is a mod pack in the quick battle's SIDE list (GERMAN ARMY, FRENCH ARMY, ...): the
  base doctrine unchanged, a national tank platoon. A mod pack can now inherit another pack's
  doctrine with `inherit.ron` (`data/mods/README.md`). DESIGN.md §14 #95.
- Cold War workhorses: M60A1, M60A3 TTS, M48A5, CHIEFTAIN MK 11, T-55AM, T-62M, T-80U, T-80UD,
  TYPE 59 and TYPE 69-II, with 100 mm and 115 mm ammunition and the 9M117 gun-launched missiles.
  The national packs field them before their modern tanks.
- National infantry carriers and scouts: MARDER 1A3, PUMA, LUCHS, WARRIOR, SCORPION, CV9040,
  CV9035, AMX-10P, VBCI, AMX-10 RC, CENTAURO, BMP-3, ZBD-04A, TYPE 86, BTR-80, BTR-82A, NAMER,
  M113A2 and ACV-15, with their autocannon rounds, MILAN and HJ-73. Each national pack's mech,
  engineer and scout platoons now use them. DESIGN.md §14 #96; sources in
  `docs/plans/NAT-RESEARCH.md`.
- Modern tanks of more nations: T-72B3, T-80BVM, T-90M, M1A2 SEPV3, LEOPARD 2A7, K2 BLACK
  PANTHER, K1A1, TYPE 90, TYPE 10, STRV 122, C1 ARIETE, PT-91 TWARDY, T-84 OPLOT-M and ARJUN MK 1,
  with their rounds (3BM59/60, Refleks-M, M829A4, K279, Type 10 APFSDS and others). New national
  packs: RUSSIAN, KOREAN, JAPANESE, SWEDISH, ITALIAN, POLISH, UKRAINIAN and INDIAN ARMY.
  DESIGN.md §14 #97.

### National air support and air defence
- National attack helicopters: PAH-1 and TIGER UHT (Germany), GAZELLE HOT and TIGER HAD
  (France), LYNX AH.7 and APACHE AH1 (UK), A129 MANGUSTA (Italy), T129 ATAK and AH-1W (Turkey),
  AH-1J (Iran), AH-1S (Japan, Korea, Pakistan, Turkey, Israel), HKP 9A (Sweden), Z-9W and Z-10
  (China), MI-24P and MI-28N, with the HOT, HOT 2, HOT 3, PARS 3 LR, HJ-8E, HJ-10 and UMTAS
  missiles. A national side in a quick battle with AIR SUPPORT now calls in its own nation's
  helicopters. DESIGN.md §14 #98.
- National air defence: GEPARD, ROLAND (Marder and AMX-30), TRACKED RAPIER, STORMER HVM, TYPE 87,
  K30 BIHO, PGZ-95, SIDAM 25, AVENGER and TOR-M1, and national missile teams (Mistral, Blowpipe,
  Javelin, Starstreak, RBS 70, HN-5, QW-1/2, Anza, Misagh, Grom, Piorun, Type 91, Chiron). A
  national side facing enemy aircraft now brings its own nation's air defence. DESIGN.md §14 #99.
- National artillery: PZH 2000, M109A3G, AS-90, AUF1, CAESAR, ARCHER, FH77, K9, T-155 FIRTINA,
  TYPE 99, TYPE 75, KRAB, 2S19 MSTA-S, PLZ-05 and DANA batteries with their own range, rate of fire
  and time in and out of action. National sides now fire their own nation's guns. DESIGN.md §14
  #100.
- National attack jets: HARRIER GR3 and GR7, ALPHA JET, JAGUAR A and IS, SU-22M4, MIG-27ML, SU-25SM,
  A-4N, AMX, Q-5, F-16, F-1, F-2, AJ 37 VIGGEN, JAS 39 GRIPEN and F-5E. National sides now call in
  their own jets, Western ones the A-10 in years with no national type. DESIGN.md §14 #101.
- LAHAT for the Merkava Mk 3 and Mk 4 and the GP125 for the Type 99 and 99A (gun-launched
  missiles). WORKSHOP modules for the Leopard 2, Merkava and Challenger families. DESIGN.md §14
  #102.
- The 3BM42 and 3BM22 sabots (T-72, T-64, T-80 families) now penetrate 520 and 420 mm at 2 km, as
  the *125 mm smoothbore ammunition* article gives (were 470 and 380). Balance batch: 7 of 184
  authored battles change, Blue losses +1 %.
- Every sabot with a published penetration now reaches it at 2 km: the long-rod model is anchored
  to the reference and gives only the change with range. The Russian 3BM42, 3BM46, 3BM59 and 3BM60
  were 5-18 % short of their figures; the T-90M and T-80BVM now penetrate the M1A2 SEP's hull
  front, the T-72B, T-80U and PT-91 the M1A1's front inside 2 km. Balance batch: 9 of 184 authored battles change, Blue wins 144 -> 143. DESIGN.md §14 #103.
- Generated battles bring the battalion's mortars beside the brigade's battery (MORTARS 1/2):
  M252, M120 or 2B11 by year. HE kills men in the open out to 50 m (was 35 m). DESIGN.md §14
  #106.
- Russian and Chinese doctrine (TODO NAT6): the two packs now fight to their public US Army descriptions (ATP 7-100.1,
  ATP 7-100.3): wider Russian dispersion, heavier fires, attack from the march, a manoeuvre defence and early
  counterattacks; Chinese massed fires, envelopment and defence in depth. DESIGN.md §14 #108.
- Older fleets (TODO NAT4): Leopard 1A3, Italian Leopard 1A2, AMX-30B, Chieftain Mk 5, Type 74, K1, Type 88B,
  Type 85-IIAP, Magach 6B, the AML-90 armoured car and the M113A1, so every national pack fields its own vehicles
  from 1975.
- STRV 103B and 103C for the Swedish pack: no turret, the gun laid by turning the whole tank and
  tilting the suspension. The K2's and Type 10's suspension tilt is now its own figure. DESIGN.md
  §14 #107.
- National helicopters: Toophan missiles for the Iranian AH-1J, the British AH-64E (2022), the
  Indian RUDRA and PRACHAND.
- Tanks set in a battle position no longer fire smoke grenades when shot at (they fight from
  the position); they fire a salvo as they pull out under fire. ON CONTACT ▸ SMOKE ON
  DISPLACEMENT (AUTO / OFF), per platoon or plan leg. DESIGN.md §14 #105.
- Lighter artillery and mortars: a battery's HE shell charge sets the size of its bursts (cube
  root against the 155 mm shell, as bombs). New 122 MM SP (2S1), 105 MM LIGHT GUN (L118), 81 MM
  MORTAR SECTION (M252), 120 MM MORTAR SECTION (M120) and 120 MM MORTAR BATTERY (2B11) for the
  scenario editor; the DATABASE shows each battery's charge and radii. DESIGN.md §14 #104.

## 0.5.0 (2026-12-09)

The first major release after 0.1.3. It covers the M8 capability phases (engineers,
reconnaissance and communications, the commander AI, plans and control), air support,
real-world maps, the quick battle generator and the OPERATION campaign. The planned 0.1.4 was
folded into it.

### Playtest fixes (2026-12-09)
- Scenario and map lists scroll; the briefing opens with each operation battle and is in the
  Esc menu of every game; AUTO is now **AI CMD** and asks for a second press; Shift+click in
  the roster adds a platoon; Enter after a phase line closes the tool (the next Enter is
  EXECUTE); RESUME sits last in the main menu; MOVE TO on a contact; a held route is reported
  on the radio; the order preview says when a point is off the map; Space no longer restarts
  the clock behind the mission-end panel; HUD panels are opaque. See
  `docs/PLAYTEST-2026-12-09.md` and TODO PT2.

### New ways to play
- **QUICK BATTLE**: pick a map (or generate a new one from a recipe and seed), a mission
  (attack, defend, meeting engagement, reconnaissance in force, delay, defend against waves), a
  year, your platoons, the enemy's strength and mix, crew quality, engineers, air support and a
  battery. The game places both sides by doctrine ratios and writes the computer's plan.
  RUN BATCH plays the same setup many times without graphics (what-if comparisons).
- **OPERATION**: one force through a chain of generated battles. Destroyed vehicles stay lost,
  damaged ones miss a battle in repair, one replacement arrives after each battle. Each platoon's
  crews gain experience from the battles it fights. The enemy is worn down by its losses and
  partly made good by replacements. Before each battle you take the next mission or skip ahead,
  and pick the map.
- **WORKSHOP**: vehicle configurations from sourced modules (armour packages, sights, rounds),
  a resolved data sheet, and a duel against an enemy vehicle.
- **Real-world maps**: import a DEM GeoTIFF and OpenStreetMap extract as an authoring package
  (roads, rivers, buildings, land cover, canopy); imported maps play quick battles.
- Twenty-three scenarios (was seventeen), including MECHANISED ASSAULT, ENGINEERS FORWARD,
  HOLD AFTER THE MARCH, DELIBERATE BREACH, close air support and attack-helicopter scenarios.
- **Doctrine mods**: `data/mods/<mod>/` adds doctrine packs; example national pack SOVIET 1985.

### Engineers and obstacles
- Minefields, wire, abatis, anti-tank ditches, dragon's teeth; obstacle sighting, the react to
  obstacle drill (bypass, breach or halt, per leg: ON OBSTACLE), lanes and mine strikes.
- Breaching kits: mine ploughs and rollers, line charges (M58 MICLIC, UR-77) with lane proofing,
  bridge layers (M60 AVLB, MTU-72) whose bridges carry a load class with caution crossings and
  can be retrieved and laid again, combat engineer vehicles (M728 with its 165 mm demolition
  gun, IMR-2) with dozer blades.
- Engineer squads breach by hand from their carriers and build wire, abatis and hasty
  minefields during the battle (BUILD OBST).
- Bridges with load classes by road class; bridges prepared for demolition, blown by time, code
  word or enemy proximity. Fords.
- Scatterable minefields fired by artillery (RAAMS, Soviet 152 mm mining round).
- Buildings collapse to rubble under HE; tanks push through wooden houses at the risk of a
  thrown track.

### Commander AI
- Courses of action chosen by utility and turned into checkpoint plans with code words
  (scheme of manoeuvre); playbook and execution matrix.
- Attacks plan the breach of an obstacle across the approach (suppress, obscure, secure,
  reduce, assault), give each lane to the platoon whose kit fits, and send a bridge layer to a
  gap it can span. A town objective is cleared by sectors, block by block.
- Defences site alternate positions, counter-attack, have their engineers lay a minefield in
  front of the battle position, fire scatterable mines across the enemy's approach and fire on
  the enemy held at their obstacles. An attack, once on its objective, fires scatterable mines on its threatened flank.
- Fire support: counter-battery fire from weapon-locating radar, reconnaissance that reports a
  bypass and calls fire, preplanned air requests on the objective.
- Logistics: commanders send platoons to resupply, recovery vehicles to immobilised tanks, and
  firepower kills back for repair at a unit maintenance collection point.

### Air support (crewed aircraft only)
- Close air support (A-10C class: gun, laser-guided bombs with a ground laser mark, smoke marks)
  and attack helicopters (AH-64 class) entering firing positions from the rear, low.
- Organic air defence, power lines as a helicopter hazard, check fire.

### Reconnaissance, communications, identification
- Radio nets with jamming and direction finding, code words with acknowledgements, NO ACK
  marks; friendly fire recorded in the AAR. Soft-kill active protection (Shtora-1) against
  infrared-tracked missiles.

### Plans and control
- Plans for a group of platoons, phase-line checkpoints, combined branch conditions, NO EFFECT
  leg setting; catch-up speed and limited-visibility march speed.
- Typed order line (G7): a strict text front-end to the existing commands.
- Weather that changes during a scenario; seasons (water level and river ice by month).

### Infantry and anti-armour
- Metis and RPG-29 teams; RPG-7 and 9M111M data checked against sources; arming distance,
  operator in the loop, trees against HEAT, roof ERA.
- Built-up clutter slows finding a squad in a building.

### Interface
- Counter-battery and direction-finding screens, AIR SUPPORT panel, obstacle and lane graphics,
  RETRIEVE BRIDGE, damage overlay for sight lines.
- DATABASE: silhouettes, vehicle comparison, radio, jammer, kit and bridge sheets.
- Scenario editor: text fields, AI plans, jammers, realism, events, cargo, demolitions,
  obstacles and kits, air support, supply points. Terrain editor: settlement polygons and
  bridges. Editors work at 75 % UI scale and on the PAPER map.
- Realism overrides in OPTIONS, in-game key rebinding, localisation-ready strings, optional menu
  music, AAR from a replay by re-simulation with graphics.
- Playtest fixes from the 2026-11-06 newcomer playtest (input, radio, framing, order UI).

### Data
- Real designations for every vehicle and round (`mirrors` names the variant modelled).
- Crew quality levels (green, trained, veteran).
- Wheeled running gear: turning radius, multi-point turns, tyre coefficients per soil.

### Engine
- Tiled, incremental re-bake; canopy and density rasters; planning rasters decoded on first use;
  pathfinder scratch cut to 9 bytes a cell; contour layer cached.
- `SIM_VERSION` 17, `BAKER_VERSION` 8. Maps regenerate on first start if missing.

### Known limits (in `docs/TODO.md`)
- No multiplayer; damage comes from tables, not an internal component model.
- An operation has no operational map; the enemy's composition is not carried over (only its
  strength).
- The commander does not retrieve bridges by itself; the demolition gun is not used against
  obstacles.

## 0.1.3 (2026-11-04)
End of M8c logistics: recovery vehicles tow immobilised vehicles to a collection point, where
they are repaired; balance batch identical to 0.1.2 on the existing scenarios.

## 0.1.2 (2026-10-31)
Catch-up release: infantry squads and their carriers, anti-tank teams and ambushes, plans and
editor support for infantry, the market town, supply points, LOGPACs and battery resupply.

## 0.1.1 (2026-10-24)
First published release (Linux, Windows, macOS packages): tanks, terrain, platoon AI, plans,
smoke, weather and night, fire support, content and packaging (v1.0 milestones M0-M7).

## 0.1.0 (2026-10-21)
Tagged but never built by the release workflow; superseded by 0.1.1.
