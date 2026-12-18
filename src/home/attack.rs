use super::{
    DropMode, HomeIo,
    vision::{self, Hit},
};
use crate::imaging::{self, Frame};
use anyhow::{Context, Result, bail, ensure};
use std::time::{Duration, Instant};

mod around;
mod camera;
mod opponent;
pub(crate) mod rewards;
mod support;
#[cfg(test)]
mod tests;
mod troops;
pub(crate) use around::deploy_around_and_return;
pub(crate) use opponent::OpponentMismatch;

#[cfg(test)]
fn fixture_crop(name: &str, left: usize, top: usize) -> Frame {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("tests/fixtures/home/attack/{name}.png"));
    let crop = Frame::load(&path).unwrap();
    let mut frame = Frame::solid(1920, 1080, [0; 3]);
    for y in 0..crop.height {
        let p = ((top + y) * frame.width + left) * 3;
        let row = y * crop.width * 3;
        frame.bgr[p..p + crop.width * 3].copy_from_slice(&crop.bgr[row..row + crop.width * 3]);
    }
    frame
}

macro_rules! template {
    ($name:literal) => {
        include_bytes!(concat!("../../assets/home/attack/", $name, ".png"))
    };
}
const HOME_BATTLE: &[u8] = template!("attack");
const HOME_BUILD: &[u8] = template!("upgrade_menu");
const FIND_MATCH: &[u8] = template!("find_match");
const ATTACK: &[u8] = template!("attack1");
const NEXT: &[u8] = template!("next");
const END_GPG: &[u8] = template!("end_battle_gpg");
const END: &[u8] = template!("end_battle");
const SURRENDER: &[u8] = template!("surrender");
const RETURNS: [&[u8]; 3] = [
    template!("return_home_gpg"),
    template!("return_home"),
    template!("return_home_1"),
];

type Region = [f64; 4];
type Point = [f64; 2];
const LOWER_LEFT: Region = [0.0, 0.63, 0.27, 1.0];
const LOWER_RIGHT: Region = [0.73, 0.52, 1.0, 1.0];
const FIND_PANEL: Region = [0.01, 0.45, 0.55, 0.94];
const ARMY_PANEL: Region = [0.48, 0.56, 0.99, 0.99];
const RESULT: Region = [0.17, 0.55, 0.83, 1.0];

fn button(frame: &Frame, png: &'static [u8], region: Region) -> Option<Hit> {
    vision::find(frame, png, region, 0.84)
}

fn village_battle(f: &Frame) -> Option<Hit> {
    let battle = button(f, HOME_BATTLE, LOWER_LEFT)?;
    button(f, HOME_BUILD, LOWER_RIGHT)?;
    Some(battle)
}

pub fn scout_visible(f: &Frame) -> bool {
    next_button(f).is_some() && imaging::loot_boxes(f).is_some()
}

#[derive(Clone, Copy)]
pub(crate) struct NextButton {
    pub label: Point,
    pub body: Point,
}

pub(crate) fn next_button(frame: &Frame) -> Option<NextButton> {
    let hit = button(frame, NEXT, LOWER_RIGHT)?;
    // The label moves with the button. The clear orange patch between the
    // magnifier and price also accepts a press when the label ignores retries.
    let at = |dx: f64, dy: f64| {
        [
            hit.center[0] + dx * hit.size[0],
            hit.center[1] + dy * hit.size[1],
        ]
    };
    let orange = |p: Point| {
        if !p.iter().all(|v| (0.0..1.0).contains(v)) {
            return false;
        }
        let x = (p[0] * frame.width as f64) as usize;
        let y = (p[1] * frame.height as f64) as usize;
        let i = (y * frame.width + x) * 3;
        let [b, g, r] = [frame.bgr[i], frame.bgr[i + 1], frame.bgr[i + 2]];
        r > 160 && r.saturating_sub(g) > 25 && g.saturating_sub(b) > 30
    };
    let body = if [-0.58, -0.50]
        .into_iter()
        .all(|dx| [0.63, 0.79].into_iter().all(|dy| orange(at(dx, dy))))
    {
        at(-0.54, 0.71)
    } else {
        hit.center
    };
    Some(NextButton {
        label: hit.center,
        body,
    })
}
fn battle_hud(f: &Frame) -> bool {
    [END_GPG, SURRENDER, END]
        .into_iter()
        .any(|png| button(f, png, LOWER_LEFT).is_some())
}

pub(crate) fn deployment_tap_visible(f: &Frame, at: Point) -> bool {
    if let Some(home) = return_button(f) {
        return (0..2).all(|i| (at[i] - home.center[i]).abs() <= home.size[i] / 2.);
    }
    battle_hud(f)
}

fn return_button(f: &Frame) -> Option<Hit> {
    RETURNS.iter().find_map(|png| button(f, png, RESULT))
}

// The game may consume only part of a burst. Read fresh frames before reposting
// the balance. A completed burst needs only one reading.
fn burst_balance<I: HomeIo>(
    io: &mut I,
    session: &AttackSession,
    before: usize,
    goal: usize,
    posted: usize,
    mut read: impl FnMut(&mut I, &Frame) -> Result<Option<usize>>,
) -> Result<Option<(usize, Frame)>> {
    let start = Instant::now();
    let mut last = None;
    let mut changed = start;
    loop {
        let frame = io.frame()?;
        if battle_hud(&frame) {
            session.verify_opponent(&frame)?;
            let count = read(io, &frame)?;
            let repeated = count.is_some() && count == last;
            if count != last {
                last = count;
                changed = Instant::now();
            }
            if let Some(n) = count {
                ensure!(
                    (goal..=before).contains(&n),
                    "Observed stack {n} outside the posted range {goal}..={before}"
                );
                let settle = Duration::from_millis(if n == before { 600 } else { 80 });
                if n <= before - posted
                    || (goal == 0 && n < before && repeated)
                    || changed.elapsed() >= settle
                {
                    return Ok(Some((n, frame)));
                }
            }
        } else if return_button(&frame).is_some() {
            return Ok(None);
        } else {
            last = None;
        }
        ensure!(
            start.elapsed() < Duration::from_secs(2),
            "Stack count did not settle after the deployment burst"
        );
    }
}

fn until<T>(
    io: &mut impl HomeIo,
    timeout: Duration,
    mut inspect: impl FnMut(&mut dyn HomeIo, &Frame) -> Result<Option<T>>,
    missing: &'static str,
) -> Result<T> {
    let deadline = Instant::now() + timeout;
    loop {
        let frame = io.frame()?;
        if let Some(value) = inspect(io, &frame)? {
            return Ok(value);
        }
        ensure!(Instant::now() < deadline, "{missing}");
        io.wait(Duration::from_millis(120))?;
    }
}

#[derive(Clone, Copy)]
enum MatchScreen {
    Home(Point),
    Find(Point),
    Attack(Point),
    Opponent,
}

impl MatchScreen {
    fn same_button(self, other: Self) -> Option<Point> {
        match (self, other) {
            (Self::Home(at), Self::Home(before))
            | (Self::Find(at), Self::Find(before))
            | (Self::Attack(at), Self::Attack(before))
                if (0..2).all(|i| (at[i] - before[i]).abs() <= 0.004) =>
            {
                Some(at)
            }
            _ => None,
        }
    }
}

fn settled_screen(
    current: Option<MatchScreen>,
    previous: &mut Option<MatchScreen>,
) -> Option<MatchScreen> {
    let last = std::mem::replace(previous, current);
    match current? {
        MatchScreen::Opponent | MatchScreen::Home(_) => current,
        screen => screen.same_button(last?).map(|_| screen),
    }
}

fn matchmaking_screen(f: &Frame) -> Option<MatchScreen> {
    if scout_visible(f) {
        return Some(MatchScreen::Opponent);
    }
    if let Some(hit) = button(f, ATTACK, ARMY_PANEL) {
        return Some(MatchScreen::Attack(hit.center));
    }
    if let Some(hit) = button(f, FIND_MATCH, FIND_PANEL) {
        return Some(MatchScreen::Find(hit.center));
    }
    village_battle(f).map(|hit| MatchScreen::Home(hit.center))
}

/// A resume may begin in the village, the battle picker, army confirmation, or scouting.
pub(crate) fn matchmaking_recognized(f: &Frame) -> bool {
    matchmaking_screen(f).is_some()
}

pub(crate) fn matchmaking_in_progress(f: &Frame) -> bool {
    matches!(
        matchmaking_screen(f),
        Some(MatchScreen::Find(_) | MatchScreen::Attack(_) | MatchScreen::Opponent)
    )
}

pub fn matchmake(io: &mut impl HomeIo) -> Result<()> {
    io.step("Auto Attack / identify matchmaking screen");
    let mut previous = None;
    let mut screen = until(
        io,
        Duration::from_secs(5),
        |_, f| Ok(settled_screen(matchmaking_screen(f), &mut previous)),
        "Home Village, Find a Match, Attack!, and opponent scouting controls were absent",
    )?;
    loop {
        let (point, stage, seconds, error) = match screen {
            MatchScreen::Home(p) => (
                p,
                1,
                7,
                "Battle did not open the Home Village matchmaking panel",
            ),
            MatchScreen::Find(p) => (
                p,
                2,
                22,
                "Find a Match did not open army confirmation or reveal an opponent",
            ),
            MatchScreen::Attack(p) => (
                p,
                3,
                30,
                "Attack! did not reveal an opponent with loot and Next",
            ),
            MatchScreen::Opponent => return Ok(()),
        };
        io.step(match stage {
            1 => "Auto Attack / open Battle",
            2 => "Auto Attack / Find a Match",
            _ => "Auto Attack / confirm Attack!",
        });
        let touched = io.tap_match_button(point, true)?;
        let sent = Instant::now();
        let mut retried = false;
        screen = until(
            io,
            Duration::from_secs(seconds),
            |io, f| {
                let next = settled_screen(matchmaking_screen(f), &mut previous);
                if !retried
                    && sent.elapsed() >= Duration::from_millis(2500)
                    && let Some(at) = next.and_then(|current| current.same_button(screen))
                {
                    io.tap_match_button(at, !touched)?;
                    retried = true;
                }
                Ok(next.filter(|s| match s {
                    MatchScreen::Home(_) => false,
                    MatchScreen::Find(_) => stage == 1,
                    MatchScreen::Attack(_) => stage != 3,
                    MatchScreen::Opponent => true,
                }))
            },
            error,
        )?;
    }
}

fn position_camera(io: &mut impl HomeIo, mut frame: Frame) -> Result<Frame> {
    if camera::Deployment::at(&frame).is_some() {
        return Ok(frame);
    }
    // GPG maps wheel input to camera zoom. Only move the camera if the visible
    // world lacks an identifiable deployment edge. Never assume a sent message moved it.
    io.step("Auto Attack / zoom out to reveal deployment boundary");
    io.zoom([0.5, 0.46], -2)?;
    frame = match camera::confirmed_view(io, &frame, camera::Motion::ZoomOut)? {
        Some(zoomed) => zoomed,
        None => {
            // A stationary map can already be at its zoom limit. Check the
            // opposite direction and restore the view before panning.
            io.step("Auto Attack / check zoom limit with a small zoom in");
            io.zoom([0.5, 0.46], 1)?;
            let closer = camera::confirmed_view(io, &frame, camera::Motion::ZoomIn)?
                .context("The map stayed stationary in both zoom directions")?;
            io.step("Auto Attack / restore verified zoom-out after checking limit");
            io.zoom([0.5, 0.46], -2)?;
            camera::confirmed_view(io, &closer, camera::Motion::ZoomOut)?
                .context("The map stayed stationary while restoring zoom-out")?
        }
    };
    if camera::Deployment::at(&frame).is_some() {
        return Ok(frame);
    }
    for _ in 0..2 {
        io.step("Auto Attack / pan toward upper-left deployment boundary");
        io.drag([0.35, 0.34], [0.56, 0.54], Duration::from_millis(48))?;
        frame = camera::confirmed_view(io, &frame, camera::Motion::Pan)?
            .context("The battlefield stayed stationary after the deployment-side pan")?;
        if camera::Deployment::at(&frame).is_some() {
            return Ok(frame);
        }
    }
    bail!("No continuous red deployment boundary with open ground after two confirmed camera pans")
}

#[derive(Debug)]
pub(crate) struct UnmappedScout;

impl std::fmt::Display for UnmappedScout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Could not verify deployment routes on the scouting map")
    }
}
impl std::error::Error for UnmappedScout {}

/// Retained by the runtime only for the current qualifying opponent.
#[derive(Default)]
pub struct AttackSession {
    opponent: Option<opponent::Opponent>,
    pending: Option<troops::Placement>,
    accepted: bool,
    returning: bool,
    reward_recorded: bool,
    spent: Vec<&'static str>,
    around: around::Around,
    support: support::Roster,
    deployment_started: Option<Instant>,
    drop_mode: DropMode,
    single_edge: Option<camera::Deployment>,
    single_edge_complete: bool,
}

impl AttackSession {
    fn report_deployment(&mut self, io: &mut impl HomeIo) {
        if let Some(start) = self.deployment_started.take() {
            io.progress(format!(
                "Auto Attack / deployment confirmed in {:.0} ms from first drop",
                start.elapsed().as_secs_f64() * 1000.
            ));
        }
    }
    pub fn qualified(frame: &Frame) -> Result<Self> {
        ensure!(
            scout_visible(frame) && battle_hud(frame),
            "The qualified loot reading did not show opponent scouting controls"
        );
        Ok(Self {
            opponent: Some(opponent::Opponent::read(frame)?),
            ..Self::default()
        })
    }

    pub(crate) fn same_scout(&self, frame: &Frame) -> bool {
        scout_visible(frame) && self.verify_opponent(frame).is_ok()
    }

    pub(crate) fn can_requalify_scout(&self, frame: &Frame) -> bool {
        self.opponent.is_some()
            && self.deployment_started.is_none()
            && !self.accepted
            && self.pending.is_none()
            && !self.returning
            && battle_hud(frame)
            && scout_visible(frame)
    }

    pub(crate) fn results_visible(&self, frame: &Frame) -> bool {
        self.accepted && return_button(frame).is_some()
    }

    pub(crate) fn same_battle(&self, frame: &Frame) -> bool {
        battle_hud(frame) && self.verify_opponent(frame).is_ok()
    }

    fn verify_opponent(&self, frame: &Frame) -> Result<()> {
        self.opponent
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("The current battle has no qualifying opponent name"))?
            .verify(frame)
    }
}

enum BattleView {
    Scout,
    Battle,
    Results,
    Village,
}

fn battle_view(f: &Frame, session: &AttackSession) -> Option<BattleView> {
    if session.returning && village_battle(f).is_some() {
        return Some(BattleView::Village);
    }
    if session.accepted && return_button(f).is_some() {
        return Some(BattleView::Results);
    }
    if session.returning || !battle_hud(f) {
        return None;
    }
    if next_button(f).is_some() {
        return imaging::loot_boxes(f)
            .is_some()
            .then_some(BattleView::Scout);
    }
    (session.accepted || session.pending.is_some()).then_some(BattleView::Battle)
}

fn return_to_village(io: &mut impl HomeIo, session: &mut AttackSession) -> Result<()> {
    if !session.reward_recorded {
        io.step("Auto Attack / read battle rewards");
        io.record_result()?;
        session.reward_recorded = true;
    }
    io.step("Auto Attack / return to Home Village");
    // A pause may arrive after posting this tap but before the new frame arrives.
    session.returning = true;
    let mut presses = 0;
    let mut last_press: Option<Instant> = None;
    until(
        io,
        Duration::from_secs(30),
        |io, f| {
            if village_battle(f).is_some() {
                return Ok(Some(()));
            }
            if presses < 4
                && last_press.is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
                && let Some(button) = return_button(f)
            {
                io.tap(button.center)?;
                presses += 1;
                last_press = Some(Instant::now());
            }
            Ok(None)
        },
        "Return Home was sent but village Battle and Build controls did not appear",
    )
}

pub fn deploy_and_return(io: &mut impl HomeIo, session: &mut AttackSession) -> Result<()> {
    io.step("Auto Attack / confirm qualifying opponent or saved battle step");
    loop {
        let (frame, screen) = until(
            io,
            Duration::from_secs(7),
            |_, f| Ok(battle_view(f, session).map(|screen| (f.clone(), screen))),
            "The game does not show the qualifying opponent or the saved battle step",
        )?;
        match screen {
            BattleView::Village => return Ok(()),
            BattleView::Results => return return_to_village(io, session),
            BattleView::Scout | BattleView::Battle => {}
        }
        session.verify_opponent(&frame)?;
        // On resume the old deployment boundary can be hidden by battle effects.
        // Once all units are out, the remaining inputs are on the hero bar.
        if session.single_edge_complete {
            break;
        }
        if let Some(pending) = session.pending {
            let remaining = troops::observed_count(io, &frame, &pending.card)?
                .ok_or_else(|| anyhow::anyhow!("Could not verify the interrupted troop stack"))?;
            ensure!(
                remaining <= pending.before && pending.before - remaining <= pending.sent,
                "Troop stack changed outside the interrupted deployment batch"
            );
            session.accepted |= remaining < pending.before;
            session.pending = None;
        }
        ensure!(
            !matches!(screen, BattleView::Battle) || session.accepted,
            "Battle began without a confirmed troop placement on the qualifying opponent"
        );
        io.step("Auto Attack / identify troop stack");
        let Some(card) = troops::available(io, &frame, &session.spent)? else {
            ensure!(
                session.accepted,
                "No recognized troop portrait with a readable positive stack count"
            );
            let line = session
                .single_edge
                .as_mut()
                .context("Missing the saved deployment edge")?;
            let points = line.current(&frame)?.to_vec();
            let spells = points
                .iter()
                .map(|&[x, y]| [x + (0.5 - x) * 0.36, y + (0.46 - y) * 0.36])
                .collect::<Vec<_>>();
            if let Some(observed) =
                support::cast_totems(io, session, &spells, support::SpellWave::All, frame)?
                && support::deploy_units(io, session, &points, observed)?.is_some()
            {
                session.report_deployment(io);
            }
            break;
        };
        let frame = position_camera(io, frame)?;
        session.verify_opponent(&frame)?;
        support::prepare(io, session, &frame)?;
        io.step("Auto Attack / verify troop selection");
        let (selected, selected_frame) = troops::select(io, &frame, &card)?;
        session.verify_opponent(&selected_frame)?;
        io.step("Auto Attack / verify troop deployment on outer boundary");
        let mut line = camera::Deployment::at(&selected_frame).ok_or_else(|| {
            anyhow::anyhow!("Deployment boundary disappeared after troop selection")
        })?;
        session.single_edge = Some(line.clone());
        if troops::deploy_wave(
            io,
            session,
            selected,
            selected_frame,
            0,
            "Auto Attack",
            |_, frame| Ok(line.current(frame)?.to_vec()),
        )?
        .is_none()
        {
            break;
        }
        session.spent.push(card.identity);
    }
    session.single_edge_complete = true;
    io.step("Auto Attack / wait for battle results");
    wait_for_results(io, session)?;
    return_to_village(io, session)
}

fn wait_for_results(io: &mut impl HomeIo, session: &mut AttackSession) -> Result<()> {
    let mut mismatch_since = None;
    until(
        io,
        Duration::from_secs(230),
        |io, f| {
            if return_button(f).is_some() {
                return Ok(Some(()));
            }
            if battle_hud(f) {
                if let Err(error) = session.verify_opponent(f) {
                    // The results animation dims the name while the battle HUD is still visible.
                    // Send no input while waiting for Return Home or a readable battle frame.
                    let since = mismatch_since.get_or_insert_with(Instant::now);
                    if since.elapsed() >= Duration::from_secs(2) || next_button(f).is_some() {
                        return Err(error);
                    }
                } else {
                    mismatch_since = None;
                    if session.accepted && !session.returning && next_button(f).is_none() {
                        support::watch_heroes(io, session, f)?;
                    }
                }
            }
            Ok(None)
        },
        "Battle results did not show Return Home within 230 seconds",
    )
}
