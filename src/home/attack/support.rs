use super::{AttackSession, HomeIo, Point, Region, battle_hud, return_button, troops};
use crate::{home::vision, imaging::Frame};
use anyhow::{Context, Result, ensure};
use std::time::{Duration, Instant};

const TOTEM: &[u8] = include_bytes!("../../../assets/home/attack/support/totem.png");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Hero,
    Siege,
}

#[derive(Clone, Copy, Debug)]
struct Slot {
    center: Point,
    // The card's observed width as a fraction of the full frame.
    width: f64,
    height: f64,
}

impl Slot {
    fn at(self, dx: f64, dy: f64) -> Point {
        [
            self.center[0] + dx * self.width,
            self.center[1] + dy * self.height,
        ]
    }

    fn sample(self, f: &Frame, dx: f64, dy: f64) -> [u8; 3] {
        let [x, y] = self.at(dx, dy);
        let x = (x * f.width as f64).round().clamp(0., (f.width - 1) as f64) as usize;
        let y = (y * f.height as f64)
            .round()
            .clamp(0., (f.height - 1) as f64) as usize;
        let i = (y * f.width + x) * 3;
        [f.bgr[i], f.bgr[i + 1], f.bgr[i + 2]]
    }

    fn faded(self, f: &Frame) -> bool {
        let mut grey = 0;
        for y in 0..12 {
            for x in 0..14 {
                let p = self.sample(f, f64::from(x - 7) * 0.045, f64::from(y - 6) * 0.045);
                if p.iter().max().unwrap() - p.iter().min().unwrap() < 16 {
                    grey += 1;
                }
            }
        }
        grey >= 144
    }

    fn health(self, f: &Frame) -> bool {
        // A real meter has a horizontal strip of one fill color between dark
        // rims. Scenery behind an undeployed card can be just as green.
        let pixel = |col: i32, row: i32| {
            self.sample(f, -0.36 + f64::from(col) * 0.03, f64::from(row) / 100.)
        };
        let dark_rim = |row| {
            (0..24)
                .filter(|&col| {
                    let [b, g, r] = pixel(col, row);
                    let high = r.max(g).max(b);
                    // A thin dark rim can take on the cyan or violet card tint.
                    high < 96
                        && (high - r.min(g).min(b) < 32
                            || (high < 80 && u16::from(r) + 2 * u16::from(g) + u16::from(b) < 200))
                })
                .count()
                >= 17
        };
        (-79..=-44).any(|row| {
            let mut anchor = [0u8; 3];
            let mut length = 0;
            for col in 0..24 {
                let color @ [b, g, r] = pixel(col, row);
                if g <= 115 || g.saturating_sub(r) <= 54 || g.saturating_sub(b) <= 68 {
                    length = 0;
                    continue;
                }
                if length == 0
                    || color
                        .iter()
                        .zip(anchor)
                        .any(|(&component, first)| component.abs_diff(first) > 14)
                {
                    anchor = color;
                    length = 0;
                }
                length += 1;
                if length >= 5 {
                    return (1..=10).any(|dy| dark_rim(row - dy))
                        && (1..=10).any(|dy| dark_rim(row + dy));
                }
            }
            false
        })
    }

    fn spell_header(self, f: &Frame) -> bool {
        // Stack-labelled spells have a flat purple strip across the top. The
        // donated spell shield is to the left of these samples.
        [-0.43, -0.40, -0.36].iter().any(|&dy| {
            let [b, g, r] = self.sample(f, 0., dy);
            b > 125
                && b.saturating_sub(g) > 72
                && r.saturating_sub(g) > 8
                && (0..11)
                    .map(|x| self.sample(f, -0.17 + f64::from(x) * 0.034, dy))
                    .filter(|p| p.iter().zip([b, g, r]).all(|(&a, c)| a.abs_diff(c) < 11))
                    .count()
                    >= 5
        })
    }

    fn selected(self, f: &Frame) -> bool {
        // Selection raises the card and draws a white frame across its top.
        (-22..=5).any(|row| {
            (0..24)
                .filter(|&col| {
                    let [b, g, r] = self.sample(
                        f,
                        -0.38 + f64::from(col) * 0.033,
                        -0.5 + f64::from(row) * 0.005,
                    );
                    b.min(g).min(r) > 213 && b.max(g).max(r) - b.min(g).min(r) < 34
                })
                .count()
                >= 18
        })
    }
}

fn hits(frame: &Frame, png: &'static [u8], region: Region, threshold: f64) -> Vec<vision::Hit> {
    let mut regions = vec![region];
    let mut found = Vec::new();
    while let Some([x0, y0, x1, y1]) = regions.pop() {
        if let Some(hit) = vision::find(frame, png, [x0, y0, x1, y1], threshold) {
            let pad = hit.size[0] * 0.48;
            regions.extend([
                [x0, y0, hit.center[0] - pad, y1],
                [hit.center[0] + pad, y0, x1, y1],
            ]);
            found.push(hit);
        }
    }
    found.sort_by(|a, b| a.center[0].total_cmp(&b.center[0]));
    found
}

fn hero_slots(frame: &Frame) -> Vec<Slot> {
    // A Hero Potion turns the black level badge magenta. Its green channel
    // stays dark throughout the glow, and the surrounding card rim is bluer.
    let top = frame.height * 86 / 100;
    let badge_mask: Vec<u8> = frame.bgr[top * frame.width * 3..]
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[b, g, r]| {
            let dark = b.max(g).max(r) < 60;
            let boosted = g < 40 && b.min(r).saturating_sub(g) > 15 && b.saturating_sub(r) < 35;
            u8::from(dark || boosted)
        })
        .collect();
    let mut slots = Vec::new();
    for badge in crate::imaging::components(&badge_mask, frame.width, frame.height - top) {
        let h = badge.height as f64;
        let size = h / frame.height as f64;
        let aspect = badge.width as f64 / h;
        if !(0.019..=0.034).contains(&size) || !(0.85..=1.6).contains(&aspect) {
            continue;
        }
        let y = top + badge.y;
        let mut white = 0;
        for row in y..y + badge.height {
            let start = (row * frame.width + badge.x) * 3;
            white += frame.bgr[start..start + badge.width * 3]
                .as_chunks::<3>()
                .0
                .iter()
                .filter(|p| p.iter().all(|&c| c > 185))
                .count();
        }
        if white * 100 < 4 * badge.width * badge.height {
            continue;
        }
        let slot = Slot {
            center: [
                (badge.x as f64 + h * 1.65) / frame.width as f64,
                (y as f64 - h * 1.15) / frame.height as f64,
            ],
            width: h * 3.85 / frame.width as f64,
            height: size * 5.,
        };
        // Require violet card frame on both sides of the portrait.
        let violet_edge = |side: f64| {
            (0..32)
                .filter(|i| {
                    let [b, g, r] = slot.sample(
                        frame,
                        side * (0.36 + f64::from(i % 4) * 0.035),
                        -0.46 + f64::from(i / 4) * 0.10,
                    );
                    b > 75
                        && b.saturating_sub(r) > 37
                        && b.saturating_sub(g) > 43
                        && r < 157
                        && g < 140
                })
                .count()
                >= 4
        };
        if violet_edge(-1.) && violet_edge(1.) && !slot.spell_header(frame) {
            slots.push(slot);
        }
    }
    slots.sort_by(|a, b| a.center[0].total_cmp(&b.center[0]));
    slots
}

fn framed_slots(frame: &Frame, kind: Kind) -> Vec<Slot> {
    let top = frame.height * 82 / 100;
    let mask: Vec<_> = frame.bgr[(top * frame.width * 3)..]
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[b, g, r]| {
            u8::from(match kind {
                Kind::Hero => {
                    b > 75
                        && b.saturating_sub(r) > 37
                        && b.saturating_sub(g) > 43
                        && r < 157
                        && g < 140
                }
                Kind::Siege => {
                    g > 88
                        && b > 95
                        && b.saturating_sub(r) > 67
                        && g.saturating_sub(r) > 63
                        && b.abs_diff(g) < 76
                }
            })
        })
        .collect();
    let mut slots = Vec::new();
    for component in crate::imaging::components(&mask, frame.width, frame.height - top) {
        let height = component.height as f64 / frame.height as f64;
        let ratio = component.width as f64 / component.height as f64;
        if !(0.095..=0.17).contains(&height)
            || !(0.52..=0.90).contains(&ratio)
            || (component.y + top + component.height) < frame.height * 96 / 100
        {
            continue;
        }
        // The level badge and keyboard overlay sometimes split the cyan/purple
        // border. Its left edge and lower rim remain fixed across portraits.
        let nominal_height = if kind == Kind::Siege && height > 0.14 {
            height * 0.83
        } else {
            height
        };
        let width = nominal_height * frame.height as f64 * 0.77 / frame.width as f64;
        let slot = Slot {
            center: [
                component.x as f64 / frame.width as f64 + width / 2.,
                (component.y + top + component.height) as f64 / frame.height as f64
                    - nominal_height / 2.,
            ],
            width,
            height: nominal_height,
        };
        if kind == Kind::Hero && slot.spell_header(frame) {
            continue;
        }
        if slots
            .iter()
            .any(|other: &Slot| (other.center[0] - slot.center[0]).abs() < width * 0.5)
        {
            continue;
        }
        slots.push(slot);
    }
    slots.sort_by(|a, b| a.center[0].total_cmp(&b.center[0]));
    slots
}

fn unit_slots(frame: &Frame, kind: Kind) -> Vec<Slot> {
    let framed = framed_slots(frame, kind);
    if kind == Kind::Siege {
        return framed;
    }
    // The badge identifies the card even when its portrait splits the rim.
    // Use the measured rim, when present, for health and selection sampling.
    hero_slots(frame)
        .into_iter()
        .map(|badge| {
            framed
                .iter()
                .copied()
                .find(|rim| {
                    (rim.center[0] - badge.center[0]).abs() < badge.width * 0.25
                        && (rim.center[1] - badge.center[1]).abs() < badge.height * 0.2
                })
                .unwrap_or(badge)
        })
        .collect()
}

fn totems(frame: &Frame) -> Vec<Slot> {
    hits(frame, TOTEM, [0., 0.80, 1., 1.], 0.86)
        .into_iter()
        .map(|hit| Slot {
            center: hit.center,
            width: hit.size[0],
            height: hit.size[1] * 2.15,
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Ready,
    SelectionSent,
    PlacementSent,
    Deployed,
    AbilitySent(u8),
    Finished,
}

#[derive(Clone, Copy)]
struct Unit {
    slot: Slot,
    kind: Kind,
    stage: Stage,
}

#[derive(Clone, Copy)]
struct Spell {
    slot: Slot,
    initial: usize,
    remaining: usize,
    pending_target: Option<usize>,
    selected_during_pan: bool,
}

impl Spell {
    fn accounts_for_pan_cast(self, observed: usize, card_confirmed: bool) -> bool {
        self.selected_during_pan
            && self.pending_target.is_none()
            && observed.checked_add(1) == Some(self.remaining)
            && card_confirmed
    }
}

#[derive(Default)]
pub(super) struct Roster {
    units: Option<Vec<Unit>>,
    spells: Option<Vec<Spell>>,
}

impl Roster {
    pub(super) fn before_camera_drag(
        &mut self,
        io: &mut impl HomeIo,
        frame: &Frame,
    ) -> Result<bool> {
        for spell in self.spells.iter_mut().flatten() {
            if spell.remaining > 0
                && spell.remaining < spell.initial
                && let Some((count, true)) = spell_count(io, frame, spell.slot)?
            {
                // An unconfirmed drag may be retried. Never extend the allowance
                // from an unverified count or charge it to a different card.
                if count == spell.remaining {
                    spell.selected_during_pan = true;
                }
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn battle_frame(io: &mut impl HomeIo, session: &AttackSession) -> Result<Option<Frame>> {
    let frame = io.frame()?;
    if battle_hud(&frame) {
        session.verify_opponent(&frame)?;
        return Ok(Some(frame));
    }
    ensure!(
        return_button(&frame).is_some(),
        "Battle controls disappeared during support deployment"
    );
    Ok(None)
}

fn observe_support(
    io: &mut impl HomeIo,
    session: &AttackSession,
    timeout: Duration,
    ready: impl Fn(&Frame) -> bool,
) -> Result<Option<Frame>> {
    let start = Instant::now();
    loop {
        let Some(frame) = battle_frame(io, session)? else {
            return Ok(None);
        };
        if ready(&frame) || start.elapsed() >= timeout {
            return Ok(Some(frame));
        }
    }
}

impl Unit {
    fn needs_placement(self) -> bool {
        matches!(self.stage, Stage::Ready | Stage::PlacementSent)
    }
    fn placed(self, frame: &Frame) -> bool {
        self.slot.health(frame) || self.slot.faded(frame)
    }
}

pub(super) fn prepare(
    io: &mut impl HomeIo,
    session: &mut AttackSession,
    frame: &Frame,
) -> Result<()> {
    if session.support.spells.is_none() {
        let mut spells = Vec::new();
        for slot in totems(frame) {
            let (initial, _) = spell_count(io, frame, slot)?
                .context("The Totem Spell stack has no readable count")?;
            spells.push(Spell {
                slot,
                initial,
                remaining: initial,
                pending_target: None,
                selected_during_pan: false,
            });
        }
        session.support.spells = Some(spells);
    }
    if session.support.units.is_none() {
        let mut units = Vec::new();
        for kind in [Kind::Hero, Kind::Siege] {
            for slot in unit_slots(frame, kind) {
                if session
                    .support
                    .spells
                    .as_ref()
                    .unwrap()
                    .iter()
                    .any(|spell| (spell.slot.center[0] - slot.center[0]).abs() < slot.width * 0.4)
                {
                    continue;
                }
                if troops::stack_at(io, frame, slot.center[0])?.is_none() {
                    units.push(Unit {
                        slot,
                        kind,
                        stage: Stage::Ready,
                    });
                }
            }
        }
        let siege_slots: Vec<_> = units
            .iter()
            .filter(|unit| unit.kind == Kind::Siege)
            .map(|unit| unit.slot)
            .collect();
        units.retain(|unit| {
            unit.kind == Kind::Siege
                || !siege_slots
                    .iter()
                    .any(|slot| (slot.center[0] - unit.slot.center[0]).abs() < slot.width * 0.5)
        });
        session.support.units = Some(units);
    }
    Ok(())
}

pub(super) fn deploy_units(
    io: &mut impl HomeIo,
    session: &mut AttackSession,
    points: &[Point],
    mut frame: Frame,
) -> Result<Option<Frame>> {
    ensure!(
        !points.is_empty(),
        "No verified support deployment positions"
    );
    prepare(io, session, &frame)?;
    let units = session.support.units.as_mut().unwrap();
    let count = units.len();
    if units
        .iter()
        .any(|u| u.kind == Kind::Hero && u.stage != Stage::Finished)
    {
        io.step("Auto Attack / deploy all heroes");
        let mut placements = Vec::new();
        for (i, u) in units
            .iter_mut()
            .enumerate()
            .filter(|(_, u)| u.kind == Kind::Hero)
        {
            if u.stage == Stage::Ready && !u.placed(&frame) {
                u.stage = Stage::PlacementSent;
                placements.extend([u.slot.center, points[spread(i, count, points.len())]]);
            }
        }
        io.sequential_drops(&placements)?;
        let units = session.support.units.as_ref().unwrap();
        let Some(next) = observe_support(io, session, Duration::from_millis(125), |f| {
            units
                .iter()
                .filter(|u| u.kind == Kind::Hero)
                .all(|u| !u.needs_placement() || u.placed(f))
        })?
        else {
            return Ok(None);
        };
        frame = next;
        for i in 0..count {
            let unit = session.support.units.as_ref().unwrap()[i];
            if unit.kind != Kind::Hero || !unit.needs_placement() || unit.placed(&frame) {
                continue;
            }
            if !unit.slot.selected(&frame) {
                io.tap(unit.slot.center)?;
                let Some(selected) =
                    observe_support(io, session, Duration::from_millis(700), |f| {
                        unit.placed(f) || unit.slot.selected(f)
                    })?
                else {
                    return Ok(None);
                };
                frame = selected;
                if unit.placed(&frame) {
                    continue;
                }
                ensure!(
                    unit.slot.selected(&frame),
                    "Hero card {} did not show selection or deployment",
                    i + 1
                );
            }
            session.support.units.as_mut().unwrap()[i].stage = Stage::PlacementSent;
            io.tap(points[spread(i, count, points.len())])?;
            let Some(next) =
                observe_support(io, session, Duration::from_millis(700), |f| unit.placed(f))?
            else {
                return Ok(None);
            };
            frame = next;
            ensure!(
                unit.placed(&frame),
                "Support card did not show a confirmed deployment"
            );
        }
        for u in session.support.units.as_mut().unwrap().iter_mut() {
            if u.kind == Kind::Hero && u.needs_placement() {
                u.stage = Stage::Deployed;
            }
        }
        return activate_heroes(io, session, points, frame);
    }
    deploy_siege(io, session, points, frame)
}

#[derive(PartialEq, Eq, Debug)]
enum SiegeAction {
    Select,
    Place,
    Observe,
    Done,
}

impl Unit {
    fn siege_action(self, frame: &Frame) -> SiegeAction {
        if self.stage == Stage::Finished || self.placed(frame) {
            return SiegeAction::Done;
        }
        match self.stage {
            Stage::Ready | Stage::SelectionSent if self.slot.selected(frame) => SiegeAction::Place,
            Stage::Ready => SiegeAction::Select,
            _ => SiegeAction::Observe,
        }
    }
}

fn deploy_siege(
    io: &mut impl HomeIo,
    session: &mut AttackSession,
    points: &[Point],
    mut frame: Frame,
) -> Result<Option<Frame>> {
    let count = session.support.units.as_ref().unwrap().len();
    for i in 0..count {
        let unit = session.support.units.as_ref().unwrap()[i];
        if unit.kind != Kind::Siege || unit.stage == Stage::Finished {
            continue;
        }
        io.step("Auto Attack / deploy siege machine");
        let mut since = Instant::now();
        loop {
            let unit = session.support.units.as_ref().unwrap()[i];
            match unit.siege_action(&frame) {
                SiegeAction::Done => break,
                SiegeAction::Select => {
                    // A second card tap after deployment releases the Clan Castle troops.
                    // Retain the selection attempt even if input is interrupted.
                    session.support.units.as_mut().unwrap()[i].stage = Stage::SelectionSent;
                    io.tap(unit.slot.center)?;
                    since = Instant::now();
                }
                SiegeAction::Place => {
                    session.support.units.as_mut().unwrap()[i].stage = Stage::PlacementSent;
                    io.tap(points[spread(i, count, points.len())])?;
                    since = Instant::now();
                }
                SiegeAction::Observe if since.elapsed() >= Duration::from_millis(1500) => {
                    io.progress(
                        "Siege selection or placement unconfirmed; continuing battle".into(),
                    );
                    break;
                }
                SiegeAction::Observe => io.wait(Duration::from_millis(50))?,
            }
            let Some(next) = battle_frame(io, session)? else {
                return Ok(None);
            };
            frame = next;
        }
        session.support.units.as_mut().unwrap()[i].stage = Stage::Finished;
    }
    Ok(Some(frame))
}

#[derive(Clone, Copy)]
struct AbilityWatch {
    faded_since: Option<Instant>,
    ready: u8,
    since: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum AbilityAction {
    Watch,
    Tap(Stage),
    Spent,
    Unverified,
}

impl AbilityWatch {
    fn new() -> Self {
        Self {
            faded_since: None,
            ready: 0,
            since: Instant::now(),
        }
    }
    fn observe(&mut self, stage: Stage, faded: bool, healthy: bool, now: Instant) -> AbilityAction {
        // A placement flash or a stale capture can briefly grey a ready card.
        if faded {
            let since = self.faded_since.get_or_insert(now);
            if now.duration_since(*since) >= Duration::from_millis(220) {
                return AbilityAction::Spent;
            }
        } else {
            self.faded_since = None;
        }
        self.ready = if !faded && healthy {
            self.ready.saturating_add(1)
        } else {
            0
        };
        let elapsed = now.saturating_duration_since(self.since);
        match stage {
            Stage::Deployed if self.ready > 0 => return AbilityAction::Tap(Stage::AbilitySent(1)),
            Stage::AbilitySent(n)
                if n < 3 && self.ready >= 2 && elapsed >= Duration::from_millis(650) =>
            {
                return AbilityAction::Tap(Stage::AbilitySent(n + 1));
            }
            _ => {}
        }
        if elapsed >= Duration::from_millis(3000) {
            AbilityAction::Unverified
        } else {
            AbilityAction::Watch
        }
    }
}

// Each hero has its own retry budget and animation deadline. Only an invalid
// battle or an interrupted session should propagate out of ability handling.
fn activate_heroes(
    io: &mut impl HomeIo,
    session: &mut AttackSession,
    points: &[Point],
    mut frame: Frame,
) -> Result<Option<Frame>> {
    io.step("Auto Attack / activate deployed heroes");
    let mut watches = vec![AbilityWatch::new(); session.support.units.as_ref().unwrap().len()];
    let mut siege_pending = true;
    loop {
        let mut waiting = false;
        for (i, watch) in watches.iter_mut().enumerate() {
            let unit = session.support.units.as_ref().unwrap()[i];
            if unit.kind != Kind::Hero || unit.stage == Stage::Finished {
                continue;
            }
            let action = watch.observe(
                unit.stage,
                unit.slot.faded(&frame),
                unit.slot.health(&frame),
                Instant::now(),
            );
            match action {
                AbilityAction::Spent | AbilityAction::Unverified => {
                    session.support.units.as_mut().unwrap()[i].stage = Stage::Finished;
                    if action == AbilityAction::Unverified {
                        io.progress(format!(
                            "Auto Attack / hero card {} ability unverified; continuing battle",
                            i + 1
                        ));
                    }
                }
                AbilityAction::Tap(stage) => {
                    session.support.units.as_mut().unwrap()[i].stage = stage;
                    io.tap_ability(unit.slot.center)?;
                    watch.ready = 0;
                    watch.since = Instant::now();
                    let Some(observed) = battle_frame(io, session)? else {
                        return Ok(None);
                    };
                    frame = observed;
                    waiting = true;
                }
                AbilityAction::Watch => waiting = true,
            }
        }
        // Start siege after the first hero activation pass, before waiting on any
        // animation or retry. Its own selection and placement remain indivisible.
        if siege_pending {
            let Some(next) = deploy_siege(io, session, points, frame)? else {
                return Ok(None);
            };
            frame = next;
            siege_pending = false;
        }
        if !waiting {
            return Ok(Some(frame));
        }
        io.wait(Duration::from_millis(60))?;
        let Some(observed) = battle_frame(io, session)? else {
            return Ok(None);
        };
        frame = observed;
    }
}

// Quantiles preserve coverage when the route contains many more samples than
// placements, including a one-unit army that should deploy near the middle.
fn spread(index: usize, count: usize, points: usize) -> usize {
    ((2 * index + 1) * points / (2 * count)).min(points - 1)
}

fn spell_count(io: &mut impl HomeIo, frame: &Frame, slot: Slot) -> Result<Option<(usize, bool)>> {
    if let Some(value) = troops::stack_at(io, frame, slot.center[0])? {
        return Ok(Some(value));
    }
    Ok(slot.faded(frame).then_some((0, false)))
}

#[derive(Clone, Copy)]
pub(super) enum SpellWave {
    First,
    Second,
    All,
}

pub(super) fn cast_totems(
    io: &mut impl HomeIo,
    session: &mut AttackSession,
    points: &[Point],
    wave: SpellWave,
    mut frame: Frame,
) -> Result<Option<Frame>> {
    ensure!(
        !points.is_empty(),
        "No verified positions ahead of the troop line"
    );
    prepare(io, session, &frame)?;
    let spells = session.support.spells.as_ref().unwrap();
    let target = |s: Spell| {
        if matches!(wave, SpellWave::First) {
            s.initial / 2
        } else {
            0
        }
    };
    let share = |s: Spell| match wave {
        SpellWave::First => s.initial.div_ceil(2),
        SpellWave::Second => s.initial / 2,
        SpellWave::All => s.initial,
    };
    let total = spells.iter().copied().map(share).sum();
    let mut offset = 0;
    for i in 0..spells.len() {
        let spell = session.support.spells.as_ref().unwrap()[i];
        let expected = target(spell);
        let stack_end = offset + share(spell);
        offset = stack_end;
        if spell.remaining <= expected {
            continue;
        }
        io.step("Around the Base / select Totem Spell stack");
        let (mut before, selected) =
            spell_count(io, &frame, spell.slot)?.context("Cannot verify the Totem Spell count")?;
        let pan_cast = spell.accounts_for_pan_cast(
            before,
            if before == 0 {
                spell.slot.faded(&frame)
            } else {
                selected
            },
        );
        ensure!(
            before <= spell.remaining
                && (pan_cast || before >= spell.pending_target.unwrap_or(spell.remaining))
                && before >= expected
                && before - expected <= share(spell),
            "Totem Spell count changed outside its deployment batch"
        );
        if pan_cast {
            io.wait(Duration::from_millis(60))?;
            let Some(check) = battle_frame(io, session)? else {
                return Ok(None);
            };
            ensure!(
                spell_count(io, &check, spell.slot)? == Some((before, selected))
                    && (before > 0 || spell.slot.faded(&check)),
                "Totem Spell count after the camera pan was not confirmed"
            );
            frame = check;
        }
        if before > 0 {
            ensure!(
                vision::find(
                    &frame,
                    TOTEM,
                    [
                        (spell.slot.center[0] - spell.slot.width * 0.84).max(0.),
                        (spell.slot.center[1] - spell.slot.height * 0.55).max(0.),
                        (spell.slot.center[0] + spell.slot.width * 0.84).min(1.),
                        (spell.slot.center[1] + spell.slot.height * 0.55).min(1.)
                    ],
                    0.86
                )
                .is_some(),
                "The saved slot no longer contains a Totem Spell"
            );
        }
        if pan_cast {
            io.progress(format!(
                "Around the Base / confirmed one Totem spent during the pan ({before} remaining)"
            ));
        }
        let state = &mut session.support.spells.as_mut().unwrap()[i];
        state.remaining = before;
        state.selected_during_pan = false;
        if before == expected {
            state.pending_target = None;
            continue;
        }
        // In a full wave the previously used stack is empty. The first
        // count readback can confirm both the new selection and its casts.
        let combined = matches!(wave, SpellWave::All) && spell.pending_target.is_none();
        let mut needs_selection = !selected;
        io.step("Around the Base / cast Totem Spells in front of troops");
        let mut retried = false;
        while before > expected {
            if needs_selection {
                io.tap(spell.slot.center)?;
                if !combined || retried {
                    let start = Instant::now();
                    loop {
                        let Some(f) = battle_frame(io, session)? else {
                            return Ok(None);
                        };
                        if spell_count(io, &f, spell.slot)? == Some((before, true)) {
                            break;
                        }
                        ensure!(
                            start.elapsed() < Duration::from_secs(1),
                            "The Totem Spell card did not show selection and its expected count"
                        );
                    }
                }
            }

            let outstanding = before - expected;
            let batch = io.deployment_batch(outstanding);
            let drops: Vec<_> = (0..batch)
                .map(|j| points[spread(stack_end - outstanding + j, total, points.len())])
                .collect();
            session.support.spells.as_mut().unwrap()[i].pending_target = Some(before - batch);
            let start = Instant::now();
            io.drops(&drops, session.drop_mode)?;
            let dispatch_time = start.elapsed();
            let Some((after, next)) =
                super::burst_balance(io, session, before, expected, batch, |io, f| {
                    if expected == 0 && spell.slot.faded(f) {
                        return Ok(Some(0));
                    }
                    Ok(spell_count(io, f, spell.slot)?.and_then(|(n, selected)| {
                        (n == expected || selected || (combined && n == before)).then_some(n)
                    }))
                })?
            else {
                return Ok(None);
            };
            ensure!(
                after < before || !retried,
                "Totem Spell stack stayed at {before} after retrying the burst"
            );
            retried = after == before;
            needs_selection = retried;
            session.drop_mode.reconcile(batch, before - after);
            io.progress(format!(
                "Around the Base / Totem Spell stack {before} to {after} ({batch} taps submitted in {:.1} ms)",
                dispatch_time.as_secs_f64() * 1000.
            ));
            let state = &mut session.support.spells.as_mut().unwrap()[i];
            state.remaining = after;
            state.pending_target = None;
            before = after;
            frame = next;
        }
    }
    Ok(Some(frame))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn frame(name: &str, w: usize, x: usize, y: usize) -> Frame {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/home/attack/support");
        let crop = Frame::load(&root.join(format!("{name}.png"))).unwrap();
        let mut f = Frame::solid(w, 1080, [0; 3]);
        for (n, row) in crop.bgr.chunks_exact(crop.width * 3).enumerate() {
            let i = ((y + n) * w + x) * 3;
            f.bgr[i..i + row.len()].copy_from_slice(row);
        }
        f
    }
    #[test]
    fn a_pan_can_account_for_only_one_cast_from_the_confirmed_card() {
        let spell = Spell {
            slot: Slot {
                center: [0.57, 0.92],
                width: 0.06,
                height: 0.14,
            },
            initial: 11,
            remaining: 5,
            pending_target: None,
            selected_during_pan: true,
        };
        assert!(spell.accounts_for_pan_cast(4, true));
        assert!(!spell.accounts_for_pan_cast(3, true));
        assert!(!spell.accounts_for_pan_cast(4, false));
        assert!(
            !Spell {
                selected_during_pan: false,
                ..spell
            }
            .accounts_for_pan_cast(4, true)
        );
        assert!(
            !Spell {
                pending_target: Some(2),
                ..spell
            }
            .accounts_for_pan_cast(4, true)
        );
    }

    #[test]
    fn icy_scenery_in_empty_slots_does_not_create_a_fifth_hero() {
        for name in ["icy-scout-162118", "icy-scout-916834"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/screenshots/support")
                .join(format!("{name}.png"));
            if !path.is_file() {
                continue;
            }
            let crop = Frame::load(&path).unwrap();
            let mut scout = Frame::solid(1920, 1080, [0; 3]);
            scout.bgr[884 * 1920 * 3..].copy_from_slice(&crop.bgr);
            let heroes = unit_slots(&scout, Kind::Hero);
            let centers: Vec<_> = heroes
                .iter()
                .map(|s| (s.center[0] * 1920.).round() as i32)
                .collect();
            assert_eq!(centers.len(), 4, "{name}: {centers:?}");
            for (x, expected) in centers.iter().zip([601, 724, 843, 964]) {
                assert!((*x - expected).abs() <= 7, "{name}: {centers:?}");
            }
        }
    }

    #[test]
    fn ability_retries_only_a_still_ready_hero_and_times_out_individually() {
        let mut watch = AbilityWatch::new();
        let now = watch.since;
        let at = |ms| now + Duration::from_millis(ms);
        assert_eq!(
            watch.observe(Stage::Deployed, false, true, now),
            AbilityAction::Tap(Stage::AbilitySent(1))
        );
        assert_eq!(
            watch.observe(Stage::AbilitySent(1), true, true, at(100)),
            AbilityAction::Watch
        );
        assert_eq!(
            watch.observe(Stage::AbilitySent(1), false, true, at(400)),
            AbilityAction::Watch
        );
        assert_eq!(
            watch.observe(Stage::AbilitySent(1), false, true, at(800)),
            AbilityAction::Tap(Stage::AbilitySent(2))
        );
        assert_eq!(
            watch.observe(Stage::AbilitySent(2), false, true, at(1600)),
            AbilityAction::Tap(Stage::AbilitySent(3))
        );
        assert_eq!(
            watch.observe(Stage::AbilitySent(3), true, true, at(1700)),
            AbilityAction::Watch
        );
        assert_eq!(
            watch.observe(Stage::AbilitySent(3), true, true, at(1750)),
            AbilityAction::Watch
        );
        assert_eq!(
            watch.observe(Stage::AbilitySent(3), true, true, at(2000)),
            AbilityAction::Spent
        );
        assert_eq!(
            AbilityWatch::new().observe(Stage::AbilitySent(3), false, true, at(4000)),
            AbilityAction::Unverified
        );
    }

    #[test]
    fn recorded_hero_portraits_fade_at_different_times() {
        let get = |name: &str| frame(name, 1920, 555, 862);
        let heroes = unit_slots(&get("ability-roster"), Kind::Hero);
        assert_eq!(heroes.len(), 4);
        let changing = get("ability-changing");
        let faded = heroes.iter().filter(|h| h.faded(&changing)).count();
        assert!(faded > 0 && faded < heroes.len());
        let finished = get("ability-finished");
        assert!(heroes.iter().all(|h| h.faded(&finished)));
    }

    #[test]
    fn separates_hero_siege_and_totem_cards_from_other_spells() {
        let f = frame("roster", 1920, 297, 895);
        let hero = unit_slots(&f, Kind::Hero);
        let xs = |slots: &[Slot]| {
            slots
                .iter()
                .map(|s| (s.center[0] * 1920.).round() as i32)
                .collect::<Vec<_>>()
        };
        let heroes = xs(&hero);
        assert_eq!(heroes.len(), 4, "{heroes:?}");
        for (x, expected) in heroes.iter().zip([615, 729, 843, 957]) {
            assert!((x - expected).abs() < 6);
        }
        let siege = xs(&unit_slots(&f, Kind::Siege));
        assert_eq!(siege.len(), 1, "{siege:?}");
        assert!((siege[0] - 489).abs() < 7);
        let spells = xs(&totems(&f));
        assert_eq!(spells.len(), 2, "{spells:?}");
        assert!((spells[0] - 1085).abs() < 6 && (spells[1] - 1325).abs() < 6);
    }
    #[test]
    fn green_terrain_and_selected_cards_do_not_count_as_deployed_heroes() {
        let scout = frame("grass-scout", 1920, 550, 862);
        let battle = frame("grass-battle", 1920, 550, 862);
        let heroes = unit_slots(&scout, Kind::Hero);
        assert_eq!(heroes.len(), 4);
        assert!(heroes.iter().all(|s| !s.health(&scout)));
        let deployed: Vec<_> = heroes.iter().map(|s| s.health(&battle)).collect();
        assert_eq!(deployed, [true, true, false, false]);
        assert!(heroes[0].faded(&battle) && heroes[1].faded(&battle));
        assert!(!heroes[2].faded(&battle) && !heroes[3].faded(&battle));
    }

    #[test]
    fn recorded_warden_remains_ready_after_the_other_three_abilities_and_siege() {
        let scout = frame("warden-scout", 1920, 410, 852);
        let heroes = unit_slots(&scout, Kind::Hero);
        let siege = unit_slots(&scout, Kind::Siege)[0];
        assert_eq!(heroes.len(), 4);
        for (name, deployed) in [("warden-ready", false), ("warden-siege", true)] {
            let observed = frame(name, 1920, 410, 852);
            assert_eq!(siege.health(&observed), deployed);
            assert!(heroes.iter().all(|hero| hero.health(&observed)));
            assert_eq!(
                heroes
                    .iter()
                    .map(|hero| hero.faded(&observed))
                    .collect::<Vec<_>>(),
                [true, false, true, true]
            );
        }
    }

    #[test]
    fn siege_deploys_before_retrying_a_still_ready_warden() -> Result<()> {
        use crate::home::attack::{fixture_crop, opponent::Opponent};
        #[derive(Debug, PartialEq)]
        enum Input {
            Ability,
            SelectSiege,
            PlaceSiege,
        }
        struct Replay {
            view: Frame,
            deployed: Frame,
            warden: Slot,
            siege: Slot,
            inputs: Vec<Input>,
        }
        impl HomeIo for Replay {
            fn frame(&mut self) -> Result<Frame> {
                Ok(self.view.clone())
            }
            fn tap_ability(&mut self, p: Point) -> Result<()> {
                assert_eq!(p, self.warden.center);
                if self.inputs.contains(&Input::Ability) {
                    // Model the game accepting the retry by fading the portrait.
                    let [x, y] = self.warden.center;
                    let (cx, cy) = ((x * 1920.) as usize, (y * 1080.) as usize);
                    for row in cy - 43..cy + 43 {
                        for col in cx - 42..cx + 42 {
                            let at = (row * 1920 + col) * 3;
                            let shade = self.view.bgr[at + 1];
                            self.view.bgr[at..at + 3].fill(shade);
                        }
                    }
                }
                self.inputs.push(Input::Ability);
                Ok(())
            }
            fn tap(&mut self, p: Point) -> Result<()> {
                if p == self.siege.center {
                    self.inputs.push(Input::SelectSiege);
                    // Paint the selected card's white rim as in the game.
                    let [x, y] = self.siege.at(0., -0.5);
                    let (cx, cy) = ((x * 1920.) as usize, (y * 1080.) as usize);
                    for row in cy - 2..cy + 2 {
                        self.view.bgr[(row * 1920 + cx - 43) * 3..(row * 1920 + cx + 43) * 3]
                            .fill(255);
                    }
                } else {
                    assert_eq!(p, [0.3, 0.5]);
                    self.inputs.push(Input::PlaceSiege);
                    self.view = self.deployed.clone();
                }
                Ok(())
            }
            fn wait(&mut self, d: Duration) -> Result<()> {
                std::thread::sleep(d);
                Ok(())
            }
            fn number(&mut self, _: &Frame) -> Result<Option<i64>> {
                unreachable!()
            }
            fn drag(&mut self, _: Point, _: Point, _: Duration) -> Result<()> {
                unreachable!()
            }
            fn zoom(&mut self, _: Point, _: i16) -> Result<()> {
                unreachable!()
            }
            fn step(&mut self, _: &'static str) {}
        }
        let scout = frame("warden-scout", 1920, 410, 852);
        let warden = unit_slots(&scout, Kind::Hero)[1];
        let siege = unit_slots(&scout, Kind::Siege)[0];
        let battle = |name: &str| -> Result<Frame> {
            let mut f = frame(name, 1920, 410, 852);
            let hud = Frame::load(
                &Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/fixtures/home/attack/battle-hud.png"),
            )?;
            for overlay in [fixture_crop("opponent", 0, 0), hud] {
                for (dst, src) in f.bgr.iter_mut().zip(overlay.bgr) {
                    *dst = (*dst).max(src);
                }
            }
            Ok(f)
        };
        let view = battle("warden-ready")?;
        let mut session = AttackSession {
            accepted: true,
            opponent: Some(Opponent::read(&view)?),
            ..Default::default()
        };
        session.support.units = Some(vec![
            Unit {
                slot: warden,
                kind: Kind::Hero,
                stage: Stage::Deployed,
            },
            Unit {
                slot: siege,
                kind: Kind::Siege,
                stage: Stage::Ready,
            },
        ]);
        let mut io = Replay {
            view: view.clone(),
            deployed: battle("warden-siege")?,
            warden,
            siege,
            inputs: vec![],
        };
        assert!(activate_heroes(&mut io, &mut session, &[[0.3, 0.5]], view)?.is_some());
        assert_eq!(
            io.inputs,
            [
                Input::Ability,
                Input::SelectSiege,
                Input::PlaceSiege,
                Input::Ability
            ]
        );
        Ok(())
    }

    #[test]
    fn siege_uses_one_card_tap_across_delayed_frames_and_resume() {
        let initial = frame("before-probe", 1909, 430, 875);
        let selected = frame("siege-selected", 1909, 430, 875);
        let deployed = frame("siege-deployed", 1909, 430, 875);
        let slot = unit_slots(&initial, Kind::Siege)[0];
        let mut unit = Unit {
            slot,
            kind: Kind::Siege,
            stage: Stage::Ready,
        };
        assert_eq!(unit.siege_action(&initial), SiegeAction::Select);
        assert_eq!(unit.siege_action(&selected), SiegeAction::Place);
        unit.stage = Stage::SelectionSent;
        assert_eq!(unit.siege_action(&initial), SiegeAction::Observe);
        assert_eq!(unit.siege_action(&selected), SiegeAction::Place);
        unit.stage = Stage::PlacementSent;
        for old in [&initial, &selected] {
            assert_eq!(unit.siege_action(old), SiegeAction::Observe);
        }
        assert_eq!(unit.siege_action(&deployed), SiegeAction::Done);
    }

    #[test]
    fn live_hero_and_siege_health_selection_and_ability_states() {
        let get = |n: &str| frame(n, 1909, 430, 875);
        let f = get("before-probe");
        let h = unit_slots(&f, Kind::Hero)[0];
        let s = unit_slots(&f, Kind::Siege)[0];
        assert!(!h.health(&f) && !h.selected(&f) && !h.faded(&f));
        assert!(!s.health(&f) && !s.selected(&f) && !s.faded(&f));
        let f = get("hero-selected");
        assert!(h.selected(&f) && !h.health(&f) && !h.faded(&f));
        let f = get("hero-deployed");
        assert!(h.health(&f) && !h.faded(&f));
        let f = get("hero-ability");
        assert!(h.health(&f) && h.faded(&f));
        let f = get("siege-selected");
        assert!(s.selected(&f) && !s.health(&f));
        let f = get("siege-deployed");
        assert!(s.health(&f) && !s.faded(&f));
    }
}
