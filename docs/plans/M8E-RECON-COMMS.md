# M8e reconnaissance, UAS and communications: design plan

Status: **2026-11-29, draft for the user's decisions** (§8). Nothing is built. TODO.md M8e: E1–E7; the exit scenario feeds I2.

Goal: the side's picture gets a new source (small UAS that the player and the AI task), artillery bursts are seen by whoever can see them rather than within a fixed radius, and the radio net can be degraded by enemy jamming, so reports and orders arrive late or have to be repeated and code words can be missed. The player sees all of this through the picture and the radio, and pre-planned plans, which need no transmission once sent (DESIGN.md §8.2), become worth more under jamming. Exit: a drones-and-jamming scenario with scenario tests (UAS contacts arrive only through the picture; a jammed platoon misses a code word and the player can resend it), the AI-vs-AI batch, and the golden hash unchanged for every scenario without UAS or jammers.

Doctrine and data sources to add to `REFERENCES.md` (public; read before coding, cite in doc comments; none of them has been read for this plan yet):
- FM 3-98 (2023) *Reconnaissance and Security Operations* and ATP 3-20.98 (2019) *Scout Platoon*: reconnaissance fundamentals (gain and keep contact, avoid decisive engagement, report all information), observation posts.
- ATP 3-04.64 (2015) *Multi-Service TTP for the Tactical Employment of Unmanned Aircraft Systems*: UAS employment at company and battalion level, tasking, sensor footprints, reporting.
- Public specifications of the mirrored systems: the RQ-11 Raven class (US Army and manufacturer fact sheets: endurance about 60–90 min, range about 10 km, 30–150 m above ground, EO and later IR camera) and the Orlan-10 class (open sources such as RUSI and CSIS reports: endurance of many hours, range up to about 120 km with relay, artillery spotting). Figures with no clear public source get `estimate`.
- J. Watling and N. Reynolds, *Preliminary Lessons in Conventional Warfighting from Russia's Invasion of Ukraine* (RUSI, 2022) and *Stormbreak* / *Meatgrinder* (RUSI, 2023): the UAS-to-artillery kill chain and its timings, the effect of electronic warfare on radios and UAS.
- FM 24-33 (1990) *Communications Techniques: Electronic Counter-Countermeasures* and FM 6-02.53 (2009) *Tactical Radio Operations*: jamming effects, anti-jam measures, MIJI reporting, net discipline. FM 3-12 (2021) *Cyberspace and Electronic Warfare Operations* for current terms.
- FM 100-2-1 (1984) *The Soviet Army: Operations and Tactics*, radioelectronic combat: how the OPFOR uses jamming.
- For the later slice M8e2 (decision #1): OTA, *Who Goes There: Friend or Foe?* (OTA-ISC-537, 1993) and C. R. Shrader, *Amicicide* (CSI, 1982) on fratricide and combat identification.

## 0. Scope

In: small UAS as a side asset, tasked by the player and the commander AI, observing through the existing detection model from altitude and reporting through the existing report chain (E1); artillery bursts observed by line of sight (E2); enemy jamming of the company net, with radio and jammer data by in-service date, terrain masking and repeated transmissions (E3); code-word acknowledgement and code words missed under jamming (E4).

Out of M8e (decision #1): misidentification and fratricide (E5) and own-position lag (E6) go to a second slice, M8e2, with its own plan, because both change every existing scenario. Recon reacting to contact by calling fire or reporting a bypass (E7) is commander AI and moves to M8f2 next to the fire-support AI (F7). Also out: shooting UAS down, air defence, jamming UAS links, direction finding on emitters, loitering munitions (Tier 3, M9), and general net congestion (decision #6).

## 1. What exists

- Detection (`sim::sensors`, 4 Hz): Johnson-cycle detection, recognition and identification per observer–target pair, with line of sight from the observer's eye height, canopy, smoke, weather and light, and a search-rate penalty for sights narrower than the searched sector (§14 #33). Observers are vehicles and squads.
- The report chain (`sim::picture`): spot reports with a random delay between the doctrine's `report_delay_min_s` and `report_delay_max_s`, bearing and range error, fusion into contacts, ageing. Orders carry the doctrine's order delay. Code words reach every platoon in the same tick (§8.2, §14 #24).
- Bursts enter a side's picture only within `IMPACT_VIEW_M` (1.5 km) of one of its units, with no line-of-sight check (`lib.rs`), which is why ADJUST is often unavailable (retired issue 8, TODO E2).
- Side assets with panels and editor pages: batteries (FIRES page and FIRE SUPPORT panel), supply points, obstacles, demolitions. Support-class vehicles (trucks) that are last as targets and outside victory.
- Plan conditions and branches read the side's picture; the standing rule for new drills is a doctrine default, a per-leg setting and a branch condition (§14 #34).
- The commander AI calls fire on fresh contacts when the doctrine has a `fire_support` block, so any new source of contacts also feeds Red's artillery.

## 2. Small UAS (E1)

**Data** (`data/combat/uas.ron`, fictional names that mirror real classes, chosen in slice 1): per class an in-service date, cruise speed, height above ground, endurance, launch and turnaround times, the wind and rain it flies in, its camera (field of view, resolution as for vehicle sights, IR from a later date), the operator's report delay and the geolocation error of a report. First classes: a hand-launched fixed-wing class (Raven class, Blue, from about 2003), a quadcopter class (commercial, both sides, from about 2015) and a larger fixed-wing class (Orlan-10 class, Red, from about 2010). A scenario gives a side its UAS: `SideDef.uas` (class, count, launch point).

**Sim**: a UAS is an entity with an air-mobility component (kinematic flight: no terrain, a turn rate and the cruise speed), a sensor and an endurance clock; it is never a target in M8e. Tasks: ORBIT a point at a radius, FLY a route, RECOVER. When its endurance runs down to a reserve it returns to its launch point on its own, then needs its turnaround time before it can fly again. It does not launch above its wind limit or in rain, and a camera without IR sees nothing at night.

**Sensing**: the same detection model with the observer at the UAS's height. Line of sight from above passes over hedges and crests, but canopy still hides what is under it. The camera's field of view against the orbit's area gives the search-rate penalty of §14 #33, so a UAS searching a large box is slow and one looking at a road junction is fast. Its sightings become spot reports after the operator's delay, with the class's geolocation error, and fuse into contacts like any other (rule 3: no truth leaks; the exit test checks it).

**Control**: a company asset like a battery. The player tasks it from a UAS panel next to FIRE SUPPORT and from the ground context menu (UAS: OBSERVE HERE, FLY ROUTE, RECOVER), through the side's order delay. The picture shows own UAS as own units with an APP-6 unmanned-aircraft symbol, the camera footprint and the endurance left. The enemy does not see or react to UAS in M8e.

**Commander AI**: scenario UAS tasks in `SideDef.ai` (orbit a point, from a time or on release like other tasks), and a default when none is given: orbit ahead of the main body on its axis in an attack, over the threat avenue in a defence. Contacts it finds feed the existing call for fire, which is the Orlan-to-artillery pattern of the RUSI reports.

## 3. Bursts seen by line of sight (E2)

A burst enters a side's picture when any of its units or UAS has line of sight to the burst point (a few metres up: the flash, dust and smoke column) within an observation range limited by visibility and light (data, `estimate` unless a source gives one), or when it falls within 1.5 km of one of its units as today (heard and seen nearby, no line of sight needed). Recon vehicles gain from their better sights through the data, not through a special rule. ADJUST and its tooltip follow. The AI does not read bursts today, so only the player is affected; if the picture's bursts are part of the state hash, the golden hash is updated once, deliberately.

## 4. Jamming (E3)

**Data** (`data/combat/comms.ron`): radio classes by in-service date with a jamming resistance (single-channel VHF; frequency-hopping radios, Blue from about 1988, Red later), carried by each vehicle as a subsystem like its sights; jammer classes with an effective radius against a single-channel radio, by in-service date. A jammer is a support-class vehicle (a truck with a jammer subsystem): placed by the scenario, switched on at a time or on contact, visible and targetable like any truck.

**Effect**: the company net between the commander and each platoon. A transmission to or from a platoon in a jammer's radius and in its line of sight (terrain masks jamming as it masks sight) fails with a probability set by the distance and the radio's resistance. A failed spot report or order is repeated after a data delay ("SAY AGAIN"), up to a count, so it arrives late; a report that runs out of repeats is lost. An order is never lost silently: it keeps being repeated and the radio says so. A code word is one broadcast and is missed by a platoon whose reception fails (§5). Transmissions draw from their own seeded `comms` stream. Without a jammer nothing changes, so the v1 scenarios keep their behaviour and their hash.

**Reports and conditions**: a platoon that is jammed reports it once, with the jammer's rough bearing (a MIJI-style jamming report; the format is to be confirmed in FM 6-02.53 in slice 1): `2: JAMMING, DIRECTION 1600.` A JAMMED condition for waits and branches (IF JAMMED, GO TO CP n), following the standing rule for new drills (§14 #34). No automatic reaction: the plan already holds what the platoon does without orders.

**AI**: the commander AI suffers the same delays (its orders cross the same net). Red uses jammers only as the scenario places them.

## 5. Code-word acknowledgement and missed code words (E4)

A code word still reaches every platoon that hears it in the same tick. Each platoon that receives it acknowledges on the net a few seconds later (`1: HAMMER, WILCO.`), and the code-word strip marks which platoons acknowledged. A platoon that misses it (only under jamming) does not acknowledge, and the strip shows it as `NO ACK` after a short wait. Sending the word again reaches those that missed it; platoons that already acted on it are not affected (a word counts only after their wait began, §14 #24). Without jamming the acknowledgement is radio text and a strip mark only, with no change to behaviour.

## 6. Determinism, hash, replays

UAS, jammers and their state are hashed only when a scenario has them, as with obstacles and supply points in M8d. UAS sensing adds draws to the sensors stream only when UAS exist. Jamming has its own `comms` stream. Acknowledgements are events and picture state; if that changes the golden hash, it is updated once in its own commit, with the reason. Replays record UAS tasks and code-word resends as commands.

## 7. Picture and UI

- UAS: symbol, camera footprint (drawn faint, outline only), task line, endurance in the UAS panel and on its status card, context-menu items, DATABASE sheet per class with sources.
- Bursts: unchanged display; ADJUST is available more often.
- Jamming: the jamming report in the radio, a JAMMED mark on the roster row of an affected platoon (text, not colour only), the JAMMED condition in the wait and branch menus. The jammer itself appears only as a contact when seen.
- Code words: acknowledgements in the radio and on the strip; NO ACK; resend from the same key.
- Scenario editor: UAS on the FIRES page (renamed ASSETS) or a new page; jammers placed as units with a jammer row (activation time). Guide: a new chapter section on UAS and electronic warfare.

## 8. Decisions (recommendations in bold)

| # | Question | Recommendation |
|---|---|---|
| 1 | What is in M8e? | **E1 UAS, E2 bursts, E3 jamming, E4 code-word acknowledgement.** E5 (misidentification, fratricide) and E6 (own-position lag) form M8e2 with their own plan: both change every existing scenario (every engagement under WEAPONS FREE, every own icon and the commander AI's view of its own units), so they need their own validation and balance work. E7 moves to M8f2: it is commander AI and belongs with the fire-support AI (F7). M8e as recommended changes no v1 scenario except the ADJUST rule |
| 2 | How is a UAS represented? | **An entity with an air-mobility component, a sensor and an endurance clock** (architecture rule 5), using the existing detection model from altitude and the existing report chain. Not a target in M8e |
| 3 | Which UAS classes? | **Three data entries with in-service dates**: a hand-launched fixed-wing (Raven class), a quadcopter (commercial class) and a larger fixed-wing (Orlan-10 class). Scenarios decide who has what; no armed or one-way UAS (M9) |
| 4 | Who controls UAS and how? | **A company asset like a battery**: a UAS panel, context-menu tasks (OBSERVE HERE, FLY ROUTE, RECOVER) through the order delay; the commander AI uses scenario tasks with a default orbit ahead of its axis or over the threat avenue. A plan action for UAS tasks can come later (G-phase) |
| 5 | UAS limits in M8e | **Endurance with automatic return, turnaround, wind and rain limits, no night flying without IR.** Losses (air defence, small arms, jamming of the UAS link) and the enemy seeing UAS go to the TODO |
| 6 | Which communications effects? | **Enemy jamming only**: radios and jammers as dated data, terrain masking by line of sight, failed transmissions repeated with a delay (orders never lost silently, reports lost after the repeats run out), a JAMMING report and a JAMMED condition. No general net congestion: the existing random report and order delays stand, so v1 timings do not move. Direction finding on emitters goes to the TODO |
| 7 | Code words | **Still instant**; acknowledgement by radio and on the strip, missed only under jamming, resend reaches those that missed it |
| 8 | Bursts | **Line of sight within an observation range set by visibility and light, plus the existing 1.5 km radius** (heard and seen nearby). No special rule for recon vehicles: their sights do the work |
| 9 | Hash and determinism | **New state hashed only when present; a `comms` RNG stream; UAS sensing in the sensors stream.** Any golden-hash change from E2 or E4 is made once, deliberately, with the reason in the commit |
| 10 | Exit scenario | **A 2016 defence on `uplands`**: two BULWARK A2 platoons and a WARD M2 platoon with a Raven-class UAS against a KURGAN-C/B and SKIF attack spotted by an Orlan-class UAS for a 152 mm battery, with a jammer that switches on at H-hour. Tests: UAS contacts arrive only through the picture (delay, error, no truth); a platoon in the jammer's radius and sight misses a code word and acknowledges the resend; an order under jamming arrives late but arrives; a burst beyond 1.5 km is observed with line of sight. Batch: Red with its UAS inflicts more Blue losses than without it |

## 9. Order of work (each about one commit)

1. Sources read and added to `REFERENCES.md`; data files `uas.ron` and `comms.ron` (radios, jammers), the jammer truck, radio subsystems on every vehicle, with sources and confidence; loader tests; DATABASE rows.
2. Sim: UAS entity, flight, endurance and return, tasks, `Command::UasTask`, own UAS in the picture; tests (orbit, return on endurance, weather limits, hash only when present, replay).
3. UAS sensing: detection from altitude (line of sight, canopy, field-of-view search rate), operator delay and geolocation error; test that contacts arrive only through the picture.
4. E2: bursts by line of sight; ADJUST rule and tooltip; tests.
5. E3: jammers, masking, failed transmissions and repeats for reports and orders, JAMMING report, JAMMED condition; tests.
6. E4: acknowledgements, NO ACK, missed code words, resend; tests.
7. Commander AI: scenario UAS tasks and the default orbit; tests.
8. Client: UAS symbol, footprint, panel, context menu, status card; jamming marks and radio; code-word strip; condition menus; screenshots.
9. Scenario editor: UAS and jammers; screenshots.
10. Exit scenario, scenario tests, AI-vs-AI batch, DESIGN.md §13.1 and §14, TODO ticks (E5 and E6 to M8e2, E7 to M8f2), guide chapter, then the user's hand play before any release (release scope rule).
