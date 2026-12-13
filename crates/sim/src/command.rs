use ai::picture::{ContactId, ContactLevel, Graphic, Plan, PlatoonId, TriggerCondition, WeaponsStatus};
pub use ai::picture::{FireKind, PositionKind};
use serde::{Deserialize, Serialize};
use sim_data::{Formation, Technique};

use crate::{EntityId, SideId, Vec2};

/// Who an order is addressed to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Addressee {
    Unit(EntityId),
    Platoon(PlatoonId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SmokeMode {
    /// Fire a grenade salvo now, towards the nearest known threat (or ahead).
    Screen,
    EngineOn,
    EngineOff,
}

/// Orders into the simulation. Intent-level: platoon and vehicle AI decide how to execute them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Command {
    /// Move a single vehicle to a point by the fastest route, through checkpoints `via` in order
    /// (route with checkpoints, FM 1-02.2 / ADP 3-90 control measures).
    Move {
        unit: EntityId,
        destination: Vec2,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        via: Vec<Vec2>,
        speed_limit_mps: Option<f64>,
    },
    /// Halt in place, keeping the interrupted order (route, battle position) for `Resume`.
    Halt {
        to: Addressee,
    },
    /// Continue the order interrupted by the last `Halt`.
    Resume {
        to: Addressee,
    },
    /// Platoon movement in a formation using a movement technique (ATP 3-20.15 ch. 3), along a
    /// route through checkpoints `via` in order.
    PlatoonMove {
        platoon: PlatoonId,
        destination: Vec2,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        via: Vec<Vec2>,
        formation: Option<Formation>,
        technique: Technique,
        /// March speed: no vehicle exceeds it (None = as fast as the formation allows).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        speed_limit_mps: Option<f64>,
    },
    /// Change the speed limit of the current (or held) move and later platoon moves.
    SetSpeed {
        to: Addressee,
        #[serde(default)]
        speed_limit_mps: Option<f64>,
    },
    SetFormation {
        platoon: PlatoonId,
        formation: Formation,
    },
    /// Change the movement technique of the current (or held) move and later platoon moves
    /// (ATP 3-20.15 ch. 3).
    SetTechnique {
        platoon: PlatoonId,
        technique: Technique,
    },
    /// Service-station resupply (docs/plans/M8C-LOGISTICS.md): the platoon goes to supply point
    /// `point` (an id from `PerceivedWorld.supply_points`), is served a few vehicles at a time,
    /// reports and holds there.
    Resupply {
        platoon: PlatoonId,
        point: u32,
    },
    /// Tailgate resupply (docs/plans/M8C-TAILGATE-TRUCKS.md): the supply trucks of platoon
    /// `trucks` drive to `platoon`, which holds in its positions, and serve its vehicles one by
    /// one, then drive back.
    Tailgate {
        platoon: PlatoonId,
        trucks: PlatoonId,
    },
    /// Obstacles built during the battle (TODO D9; FM 90-7 (1994) ch. 2, ATP 3-90.8 (2014)):
    /// the engineer squads of dismount platoon `platoon` build an obstacle of `kind` (a kind
    /// with `build_s_per_100m` in `obstacles.ron`) along `from`-`to`, working from the side they
    /// come from; it exists once finished.
    BuildObstacle {
        platoon: PlatoonId,
        kind: String,
        from: Vec2,
        to: Vec2,
    },
    /// Retrieve a laid bridge (TODO D13; FM 5-34, FM 90-13 (1998) ch. 4: the AVLB recovers its
    /// bridge from either bank once the force has crossed, to lay it again at the next gap): the
    /// bridge layer of `platoon` whose bridge is down drives to the nearer end, waits until no
    /// vehicle is on it, and takes it up. Without a laid bridge the order is ignored.
    RetrieveBridge {
        platoon: PlatoonId,
    },
    /// Recovery (docs/plans/M8C-RECOVERY.md): the recovery vehicles of platoon `by` tow the
    /// immobilised vehicles of `platoon`, one at a time, to the collection point (where they are
    /// when the order arrives), where they are repaired.
    Recover {
        platoon: PlatoonId,
        by: PlatoonId,
    },
    /// Occupy a battle position (ATP 3-20.15 ch. 5): circle area, threat direction (compass rad).
    OccupyPosition {
        platoon: PlatoonId,
        centre: Vec2,
        radius_m: f64,
        facing: f64,
        kind: PositionKind,
    },
    WeaponsControl {
        to: Addressee,
        status: WeaponsStatus,
    },
    /// Micro-order: engage a known contact.
    Engage {
        unit: EntityId,
        contact: ContactId,
    },
    /// Employ smoke: screen now, or switch engine smoke on or off.
    Smoke {
        to: Addressee,
        mode: SmokeMode,
    },
    /// Choose the round type the crews fire (None = crews pick by target class).
    SelectAmmo {
        to: Addressee,
        kind: Option<sim_data::AmmoKind>,
    },
    /// Fire smoke shells at a point (tank main gun): `rounds` per vehicle, screening a line square
    /// to the line of fire when several vehicles fire.
    FireSmoke {
        to: Addressee,
        at: Vec2,
        rounds: u32,
    },
    /// Battle drill "break contact" (ATP 3-20.15 App. F): screen with smoke and withdraw from the
    /// threat, bypassing the react-to-contact halt.
    BreakContact {
        platoon: PlatoonId,
    },
    /// Hand the side to its commander AI (the scenario's plan) or take it back (TODO F3).
    AutoCommander {
        on: bool,
    },
    /// Call for fire (ATP 3-09.42): `battery` fires `volleys` fire-for-effect volleys at `at`
    /// after the FDC delay.
    CallForFire {
        battery: u32,
        at: Vec2,
        kind: FireKind,
        volleys: u32,
    },
    /// Adjust fire (ATP 3-09.42): the observer corrects the last aim point by `shift` (m, map
    /// frame) and the battery fires `volleys` volleys of the same kind after a short delay.
    AdjustFire {
        battery: u32,
        shift: Vec2,
        volleys: u32,
    },
    /// Drive backwards `distance_m` along the hull axis without turning (FM 3-20.21 ch. 2:
    /// reverse out of a firing position keeping the gun on the threat). A single vehicle leaves
    /// its platoon's task; a platoon's own order ends.
    Reverse {
        to: Addressee,
        distance_m: f64,
    },
    /// Order queue: `then` is carried out once the platoon has finished its current task (moved
    /// to its destination, set in its battle position, finished its plan). One radio order; the
    /// queued orders run without further delay. Any new direct movement order clears the queue.
    QueueOrder {
        platoon: PlatoonId,
        then: Box<Command>,
    },
    /// Cease fire: the battery stops firing; rounds already in the air still land.
    CeaseFire {
        battery: u32,
    },
    /// Give a platoon a checkpoint plan, starting at step id `start` (an empty plan clears it).
    /// One radio order (DESIGN.md §14 #22).
    SetPlan {
        platoon: PlatoonId,
        plan: Plan,
        start: u16,
    },
    /// Ask air asset `asset` (an id from `PerceivedWorld.air`) for close air support or an
    /// attack by fire (plan AIR-SUPPORT §3.1, §4.1; JP 3-09.3 immediate request). One radio order.
    RequestAir {
        asset: u32,
        request: ai::picture::AirRequest,
    },
    /// Abort the attack in progress before release (JP 3-09.3 abort): a control signal, at once.
    AbortAir {
        asset: u32,
    },
    /// Send the asset home (helicopters leave their battle position).
    ReturnAir {
        asset: u32,
    },
    /// Set what the platoon does under air attack (plan AIR-SUPPORT §5).
    SetAirReaction {
        platoon: PlatoonId,
        reaction: ai::picture::AirReaction,
    },
    /// Smoke when the platoon leaves a set battle position under fire (M12).
    SetDisplaceSmoke {
        platoon: PlatoonId,
        setting: ai::picture::DisplaceSmoke,
    },
    /// Set what the platoon does on meeting the enemy (ATP 3-20.15 App. F battle drills).
    SetContactReaction {
        platoon: PlatoonId,
        reaction: ai::picture::ContactReaction,
    },
    /// Set what the platoon does when ambushed at close range (plan M8F1-INFANTRY-AI §2).
    /// ON OBSTACLE (M8d): what the platoon does at an obstacle on its route.
    SetObstacleReaction {
        platoon: PlatoonId,
        reaction: ai::picture::ObstacleReaction,
    },
    SetAmbushReaction {
        platoon: PlatoonId,
        reaction: ai::picture::AmbushReaction,
    },
    /// Set whether the platoon's routes go through built-up ground (plan M8F1-INFANTRY-AI §3).
    SetBuiltUp {
        platoon: PlatoonId,
        built_up: ai::picture::BuiltUp,
    },
    /// Set whether the platoon's crews shift off a target their rounds do not hurt.
    SetShiftFire {
        platoon: PlatoonId,
        shift_fire: ai::picture::ShiftFire,
    },
    /// Send a pre-arranged code word to every platoon of the side at once (FM 6-0 execution
    /// matrix; no radio delay, never missed in v1).
    CodeWord {
        word: u8,
    },
    /// Draw a control measure (not a radio order: no delay).
    AddGraphic {
        graphic: Graphic,
    },
    RemoveGraphic {
        id: u32,
    },
    /// Change a drawn control measure in place (moved, resized, turned); keeps its id, so
    /// triggers and plans that refer to it follow it.
    UpdateGraphic {
        id: u32,
        graphic: Graphic,
    },
    /// Contingency order: `then` is executed without radio delay when the condition is met.
    AddTrigger {
        condition: TriggerCondition,
        then: Box<Command>,
    },
    /// Off-map LOGPAC from a scenario re-arm event (`ScenarioDef.logistics`; M8c, C4). Issued by
    /// the simulation only: ignored when given from outside.
    Logpac {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        platoons: Vec<PlatoonId>,
        kind: LogpacKind,
    },
    /// Cancel a contingency order that has not fired.
    RemoveTrigger {
        id: u32,
    },
    /// Change the condition of a contingency order that has not fired.
    UpdateTrigger {
        id: u32,
        condition: TriggerCondition,
    },
    /// Put the squads out (plan M8B-INFANTRY §6, TODO B14): `platoon` is the carrier platoon or
    /// its dismount platoon. Carriers halt for the ramp drill.
    Dismount {
        platoon: PlatoonId,
    },
    /// Squads walk back to their carriers and board; the carriers halt and wait.
    Mount {
        platoon: PlatoonId,
    },
    /// Squads walk into a building (`BakedBuilding::id`) through an entrance and occupy it, as
    /// many as it holds (TODO B7).
    OccupyBuilding {
        to: Addressee,
        building: u32,
    },
}

impl Command {
    /// Control measures (graphics, triggers, code words): applied at once, no radio delay.
    pub fn is_control(&self) -> bool {
        matches!(
            self,
            Command::AddGraphic { .. }
                | Command::RemoveGraphic { .. }
                | Command::UpdateGraphic { .. }
                | Command::AddTrigger { .. }
                | Command::RemoveTrigger { .. }
                | Command::UpdateTrigger { .. }
                | Command::CodeWord { .. }
                | Command::AutoCommander { .. }
                | Command::AbortAir { .. }
        )
    }
}

/// What a LOGPAC delivers (see `sim_data::LogisticsKind`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LogpacKind {
    Rearm {
        fraction: f64,
    },
    Refuel {
        fraction: f64,
    },
    /// Rounds for battery `battery` (an id from `PerceivedWorld.fire_support`).
    Battery {
        battery: u32,
        he: u32,
        smoke: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimedCommand {
    /// Tick the order was given.
    pub tick: u64,
    pub side: SideId,
    pub cmd: Command,
    /// Pre-planned (code-word / trigger / planning-phase) orders take effect without radio delay.
    pub immediate: bool,
    /// Issued by the simulation itself (commander AI, triggers): not re-injected on replay.
    #[serde(default)]
    pub generated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KillKind {
    Mobility,
    Firepower,
    Catastrophic,
    Crew,
}

/// Structured events out of the simulation. The client turns them into radio text (brevity,
/// grids, mils) in the display layer. Each event is addressed to one side.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The weather changed as the scenario schedules (TODO J11): the new preset's name and
    /// visibility.
    WeatherChanged {
        label: String,
        visibility_m: f64,
    },
    OrderReceived {
        side: SideId,
        to: Addressee,
    },
    RoutePlanned {
        unit: EntityId,
        length_m: f64,
    },
    NoRoute {
        unit: EntityId,
    },
    Arrived {
        unit: EntityId,
    },
    Halted {
        unit: EntityId,
    },
    Stuck {
        unit: EntityId,
    },
    OutOfFuel {
        unit: EntityId,
    },
    /// A vehicle or squad ran into an obstacle it cannot cross (M8d): obstacle id = index in the
    /// pictures' `obstacles` ids.
    ObstacleMet {
        unit: EntityId,
        obstacle: u32,
    },
    /// A side's weapon-locating radar located an enemy battery at `at` (TODO F13).
    BatteryLocated {
        side: SideId,
        at: Vec2,
    },
    /// A building collapsed to rubble under HE (TODO D4): its id (`BakedBuilding::id`).
    BuildingCollapsed {
        building: u32,
        at: Vec2,
    },
    /// A side blew a bridge it had prepared for demolition (M8d).
    BridgeBlown {
        side: SideId,
        at: Vec2,
    },
    /// A side learned of an enemy obstacle by seeing it.
    ObstacleSeen {
        side: SideId,
        obstacle: u32,
    },
    /// A vehicle set off a mine: `kit` = the plough or roller took it; else the damage done.
    MineStrike {
        unit: EntityId,
        kit: bool,
        kill: Option<KillKind>,
    },
    /// A spot report reached the side's picture.
    SpotReport {
        side: SideId,
        reporter: EntityId,
        contact: ContactId,
        level: ContactLevel,
        new: bool,
        range_m: f64,
    },
    /// Own vehicle fired.
    Fired {
        unit: EntityId,
        range_m: f64,
        from: Vec2,
        to: Vec2,
        hit: bool,
    },
    TriggerFired {
        side: SideId,
        id: u32,
    },
    CodeWordSent {
        side: SideId,
        word: u8,
    },
    /// Own vehicle observed its round strike.
    ShotResult {
        unit: EntityId,
        hit: bool,
        kill: Option<KillKind>,
    },
    /// Own vehicle was hit.
    Hit {
        unit: EntityId,
        penetrated: bool,
        kill: Option<KillKind>,
    },
    /// A vehicle fired a smoke grenade salvo (`auto` = self-screening on its own initiative).
    SmokeLaunched {
        unit: EntityId,
        auto: bool,
    },
    PlatoonReport {
        side: SideId,
        platoon: PlatoonId,
        report: PlatoonReport,
    },
    /// Fire-support net traffic from battery `battery` (index into the side's battery list).
    FireSupport {
        side: SideId,
        battery: u32,
        at: Vec2,
        report: FireReport,
    },
    ScenarioEnd {
        winner: Option<SideId>,
        reason: EndReason,
    },
    /// A squad lost men: `by` fired the burst or round, if a unit did (None: artillery or the
    /// loss of its carrier).
    Casualties {
        unit: EntityId,
        by: Option<EntityId>,
        lost: u8,
        left: u8,
        cause: CasualtyCause,
    },
    /// A small-arms or machine-gun volley (squad weapons or a coax): `casualties` it caused.
    Volley {
        unit: EntityId,
        from: Vec2,
        to: Vec2,
        casualties: u8,
    },
    /// Squads left their carrier (`unit`), or boarded it.
    Dismounted {
        unit: EntityId,
    },
    Mounted {
        unit: EntityId,
    },
    /// An active protection system defeated an incoming round (M9 T1), or a roof screen set off a
    /// top-attack warhead (T2).
    ApsIntercept {
        unit: EntityId,
        screen: bool,
    },
    /// An own vehicle hit by own fire (M8e2 fratricide).
    Fratricide {
        side: SideId,
        shooter: EntityId,
        victim: EntityId,
    },
    /// A jammer knocked out by an artillery burst (E9); it is off the air for good.
    JammerSilenced {
        side: SideId,
        callsign: String,
    },
    /// Air net traffic of air asset `asset` (index into the sim's asset list; plan AIR-SUPPORT §9).
    Air {
        side: SideId,
        asset: u32,
        report: AirReport,
    },
    /// An own vehicle damaged, or own men lost, to an own battery's burst (E10): fire called on
    /// a false contact or too close to friends.
    FiresFratricide {
        side: SideId,
        /// Index into the side's battery list.
        battery: u32,
        victim: EntityId,
        /// Damage to a vehicle; None for a squad.
        kill: Option<KillKind>,
        /// Men lost from a squad (0 for a vehicle).
        men: u32,
    },
}

/// Why an air request is refused (plan AIR-SUPPORT §3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AirDeny {
    /// Not yet available, or past its window.
    NotAvailable,
    /// No sorties left, or every aircraft lost or damaged.
    Spent,
    /// Rearming after its last sortie.
    Rearming,
    /// An own unit inside the weapons' risk-estimate distance, danger close not accepted.
    DangerClose,
    /// The request does not fit the asset (CAS to helicopters or attack by fire to jets).
    WrongTask,
    /// A laser mark asked for and no laser designator in service.
    NoLaser,
}

/// Air net traffic, in brevity terms (ATP 1-02.1; plan AIR-SUPPORT §9).
#[derive(Debug, Clone, PartialEq)]
pub enum AirReport {
    Accepted {
        eta_s: f64,
    },
    Denied(AirDeny),
    /// Helicopters in their battle position.
    OnStation,
    /// Starting an attack pass on the heading (compass rad).
    In {
        callsign: String,
        heading: f64,
    },
    /// Target acquired.
    Tally {
        callsign: String,
    },
    /// Target not found by the release point: a dry pass.
    NoTally {
        callsign: String,
    },
    /// No release: an own unit inside the risk-estimate distance.
    AbortFriendlies {
        callsign: String,
    },
    Aborted,
    /// Off target, passes left for the flight.
    Off {
        callsign: String,
        passes_left: u32,
    },
    Winchester,
    Bingo,
    Returning,
    Rearming {
        ready_in_s: f64,
    },
    OnCall,
    /// An aircraft hit and returning, or shot down.
    Hit {
        callsign: String,
    },
    ShotDown {
        callsign: String,
    },
    /// Own artillery held while aircraft are in the coordination area (JP 3-09.3).
    CheckFire {
        battery: u32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DenyReason {
    OutOfRange,
    TooClose,
    NoAmmo,
    Busy,
    /// Nothing to adjust: the battery has not fired a mission.
    NoMission,
    /// The battery is moving to a new position (C3).
    Displacing,
    /// Every gun of the battery has been destroyed (TODO F13).
    OutOfAction,
}

/// What took a squad's men out (AAR and the infantry validation harness).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CasualtyCause {
    /// Rifles, machine guns and coax.
    SmallArms,
    /// HE fragments and blast: main-gun and autocannon HE, artillery.
    HighExplosive,
    /// Riding in a carrier that was penetrated or destroyed.
    Carrier,
    /// Inside a building that collapsed (TODO D4).
    Collapse,
}

/// Fire-support radio traffic (ATP 3-09.42 call-for-fire sequence).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FireReport {
    /// Message to observer: mission accepted, first rounds in about `eta_s` seconds.
    Accepted {
        eta_s: f64,
    },
    Denied(DenyReason),
    /// Rounds have left the guns.
    Shot,
    /// Rounds impact in five seconds.
    Splash,
    RoundsComplete,
    Ceased,
    /// Rounds arrived: a LOGPAC (M8c re-arm event) or the battery's own resupply from the trains (C3).
    Resupplied {
        he: u32,
        smoke: u32,
    },
    /// Ammunition low: the ammunition section has gone to the trains (C3).
    Restocking {
        ready_in_s: f64,
    },
    /// Survivability move after firing (C3): no missions until `InPosition`.
    Displacing {
        ready_in_s: f64,
    },
    InPosition,
    /// Counter-battery fire destroyed a gun (TODO F13); `left` still in action.
    GunLost {
        left: u32,
    },
    /// Mission held: aircraft in the airspace on the line of fire (JP 3-09.3 check fire).
    CheckFireAir,
}

/// Structured platoon reports; the client renders them as radio text.
#[derive(Debug, Clone, PartialEq)]
pub enum PlatoonReport {
    /// Its net is jammed: rough bearing to the jammer (compass rad) (FM 6-02.53 MIJI report).
    Jamming {
        bearing: f64,
    },
    /// A transmission to it failed and is repeated.
    SayAgain,
    /// Code word received and acted on.
    Wilco {
        word: u8,
    },
    SetAt {
        pos: Vec2,
    },
    NoRoute,
    SetInPosition {
        /// Not hull-down and with no view of the threat: needs moving, unlike `exposed`.
        masked: u8,
        hull_down: u8,
        turret_down: u8,
        exposed: u8,
        /// Hull hidden, but the sight sees less than half of the threat (M11).
        partial: u8,
        facing: f64,
    },
    /// Battle drill "react to contact": halted and engaging towards `toward`.
    Contact {
        at: Vec2,
        toward: Vec2,
    },
    ContinuingMission,
    /// React to ambush (near): rockets or missiles fired at the platoon from `from`; `reaction`
    /// is what it does about it.
    Ambush {
        at: Vec2,
        from: Vec2,
        reaction: ai::picture::AmbushReaction,
    },
    /// React to air attack (plan AIR-SUPPORT §5; FM 17-15 (1996) air attack drill): helicopters or
    /// a jet attacking from `bearing` (compass rad from the platoon).
    AirAttack {
        helicopters: bool,
        bearing: f64,
        reaction: ai::picture::AirReaction,
    },
    /// React to obstacle (M8d): an obstacle of kind `kind` (its name) at `at` on the route;
    /// `reaction` is what the platoon does about it.
    Obstacle {
        kind: String,
        at: Vec2,
        reaction: ai::picture::ObstacleReaction,
    },
    /// No acceptable bypass: halted short of the obstacle, waiting for orders or a lane.
    NoBypass,
    /// Ordered to breach without a plough, roller or engineers able to: halted.
    NoBreachAsset,
    /// Breach started at `at` (the point of breach).
    Breaching {
        at: Vec2,
    },
    /// A lane is open through the obstacle at `at`.
    LaneOpen {
        at: Vec2,
    },
    /// The breach stopped short (breacher lost or the kit wrecked): halted.
    BreachFailed,
    /// An obstacle the platoon was building is finished at `at` (TODO D9).
    ObstacleBuilt {
        kind: String,
        at: Vec2,
    },
    /// Building stopped: no engineers left fit to work.
    BuildStopped,
    /// The platoon's bridge layer has taken its bridge back up at `at` (TODO D13).
    BridgeRetrieved {
        at: Vec2,
    },
    /// Bridge retrieval stopped: the bridge layer lost or immobilised.
    RetrieveStopped,
    /// Reconnaissance (TODO E7; FM 3-98 ch. 4): enemy at `enemy`, bypass via `via`.
    Bypass {
        enemy: Vec2,
        via: Vec2,
    },
    /// Break-contact drill: screening and withdrawing away from `threat`.
    /// `threat`: the nearest contact in the picture; None when falling back with none seen.
    BreakingContact {
        threat: Option<Vec2>,
    },
    Bounding {
        section: u8,
    },
    /// Battle drill "react to indirect fire": `clearing` = moving out of the impact area, else
    /// buttoned up and holding.
    IndirectFire {
        at: Vec2,
        clearing: bool,
    },
    /// Plan: arrived at checkpoint `n` (1-based); `waiting` = holding for its condition.
    AtCheckpoint {
        n: u16,
        waiting: bool,
    },
    /// Plan: branch taken, now moving to checkpoint `to`.
    PlanBranch {
        to: u16,
    },
    PlanComplete,
    /// Service-station resupply: the first vehicle is being served at supply point `point`
    /// (index in the picture's `supply_points` ids).
    AtSupplyPoint {
        point: u32,
    },
    /// Resupply finished: `complete` = every vehicle full, else the point or the trucks ran short.
    Resupplied {
        complete: bool,
    },
    /// Supply trucks done with a tailgate resupply, driving back with what they have left.
    TrucksReturning {
        fuel_l: f64,
        rounds: u32,
    },
    /// Supply trucks under fire: they stop serving and withdraw to the release point.
    TrucksWithdrawing,
    /// Recovery vehicle on its way to immobilised `vehicle` (callsign).
    RecoveryMoving {
        vehicle: String,
    },
    /// Recovery vehicle has `vehicle` on the tow bar, towing to the collection point.
    RecoveryTowing {
        vehicle: String,
    },
    /// Nothing more to recover: `recovered` vehicles brought in by this order.
    RecoveryComplete {
        recovered: u8,
    },
    /// `vehicle` of this platoon repaired at the collection point, operational again.
    Repaired {
        vehicle: String,
    },
    /// `vehicle`, recovered to the collection point, is beyond the unit's repair and is
    /// evacuated (TODO C6): it stays immobilised for the rest of the battle.
    BeyondRepair {
        vehicle: String,
    },
    /// An off-map LOGPAC arrived: `refuel` = fuel, else ammunition.
    LogpacReceived {
        refuel: bool,
    },
    /// Every carrier of the platoon has put its squads out.
    Dismounted,
    /// Every squad of the dismount platoon is aboard.
    Mounted,
    /// Losses: members remaining.
    Strength {
        remaining: u8,
        of: u8,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EndReason {
    /// The side lost its victory-condition fraction of tanks.
    ForceDestroyed { side: SideId },
    /// The attacker seized and held the objective.
    ObjectiveSeized { side: SideId },
    /// Time ran out; `holder` holds the objective (if any).
    TimeLimit { holder: Option<SideId> },
}
