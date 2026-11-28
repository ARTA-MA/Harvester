use super::{
    AttackSession, BattleView, HomeIo, battle_view,
    camera::{Half, Perimeter},
    return_button, return_to_village, support, troops, until, wait_for_results,
};
use crate::imaging::Frame;
use anyhow::{Context, Result, ensure};
use std::time::Duration;

#[derive(Clone, Copy, Default)]
enum Phase {
    #[default]
    UpperTroops,
    LowerTroops,
    LowerSpells,
    UpperSpells,
    HeroesAndSiege,
    Results,
}

#[derive(Clone, Copy)]
struct Stack {
    card: troops::Card,
    first: usize,
}

#[derive(Default)]
pub(super) struct Around {
    phase: Phase,
    map: Option<Perimeter>,
    army: Vec<Stack>,
    overview: bool,
}

// Alternate odd remainders across stacks so the whole army also splits ceil/floor.
fn first_share(already_assigned: usize, count: usize) -> usize {
    (already_assigned + count).div_ceil(2) - already_assigned.div_ceil(2)
}

pub(crate) fn deploy_around_and_return(
    io: &mut impl HomeIo,
    session: &mut AttackSession,
) -> Result<()> {
    io.step("Around the Base / verify qualifying opponent or saved battle");
    let (mut frame, view) = until(
        io,
        Duration::from_secs(7),
        |_, f| Ok(battle_view(f, session).map(|view| (f.clone(), view))),
        "Could not confirm the qualifying opponent, results, or village",
    )?;
    match view {
        BattleView::Results(home) => return return_to_village(io, session, home),
        BattleView::Village => return Ok(()),
        BattleView::Scout | BattleView::Battle => {}
    }
    session.verify_opponent(&frame)?;
    if let Some(pending) = session.pending {
        let now = troops::observed_count(io, &frame, &pending.card)?
            .context("Interrupted troop count could not be read")?;
        ensure!(
            now <= pending.before && pending.before - now <= pending.sent,
            "Interrupted troop count is outside the posted batch"
        );
        session.accepted |= now < pending.before;
        session.pending = None;
    }
    if session.around.map.is_none() {
        io.step("Around the Base / read troop stacks");
        let cards = troops::inventory(io, &frame)?;
        ensure!(
            !cards.is_empty(),
            "No recognized troop stack with a positive count"
        );
        let mut assigned = 0;
        session.around.army = cards
            .into_iter()
            .map(|card| {
                let first = first_share(assigned, card.count);
                assigned += card.count;
                Stack { card, first }
            })
            .collect();
        support::prepare(io, session, &frame)?;
        let mut map = Perimeter::start(io, frame)?;
        frame = io.frame()?;
        session.verify_opponent(&frame)?;
        // Record both halves while the scouting boundary and exterior terrain
        // are visible. Later troop effects can cover the original ground.
        for half in [Half::LowerLeft, Half::UpperRight] {
            if map.half_visible(&frame, half).is_err() {
                frame = map.position(io, half, frame)?;
                session.verify_opponent(&frame)?;
            }
            for stack in &session.around.army {
                let count = if half == Half::UpperRight {
                    stack.first
                } else {
                    stack.card.count - stack.first
                };
                map.remember(&frame, half, count, false)?;
            }
            map.remember(&frame, half, 24, true)?;
            map.remember(&frame, half, 5, false)?;
        }
        session.around.overview = [Half::UpperRight, Half::LowerLeft]
            .into_iter()
            .all(|half| map.routes_visible(&frame, half).is_ok());
        session.around.map = Some(map);
    }
    loop {
        let phase = session.around.phase;
        let (next, result) = match phase {
            Phase::UpperTroops => (
                if session.around.overview {
                    Phase::UpperSpells
                } else {
                    Phase::LowerTroops
                },
                deploy_half(io, session, Half::UpperRight, frame),
            ),
            Phase::LowerTroops => (
                Phase::LowerSpells,
                deploy_half(io, session, Half::LowerLeft, frame),
            ),
            Phase::LowerSpells => {
                io.step("Around the Base / cast lower-left Totems");
                (
                    Phase::UpperSpells,
                    support_phase(io, session, Half::LowerLeft, true, frame),
                )
            }
            Phase::UpperSpells => {
                io.step("Around the Base / cast remaining Totems");
                (
                    Phase::HeroesAndSiege,
                    support_phase(io, session, Half::UpperRight, true, frame),
                )
            }
            Phase::HeroesAndSiege => (
                Phase::Results,
                support_phase(io, session, Half::UpperRight, false, frame),
            ),
            Phase::Results => {
                session.report_deployment(io);
                io.step("Around the Base / wait for battle results");
                let home = wait_for_results(io, session)?;
                return return_to_village(io, session, home);
            }
        };
        match result {
            Ok(Some(observed)) => {
                frame = observed;
                session.around.phase = next;
            }
            Ok(None) => {
                let home = wait_for_results(io, session)?;
                return return_to_village(io, session, home);
            }
            Err(error) => {
                // A battle can finish between any two frames, including during a camera move.
                if session.accepted
                    && let Some(home) = return_button(&io.frame()?)
                {
                    return return_to_village(io, session, home.center);
                }
                return Err(error);
            }
        }
    }
}

fn position(
    io: &mut impl HomeIo,
    session: &mut AttackSession,
    half: Half,
    frame: Frame,
) -> Result<Frame> {
    let view = if session.around.overview {
        frame
    } else {
        session
            .around
            .map
            .as_mut()
            .context("Missing perimeter map")?
            .position(io, half, frame)?
    };
    session.verify_opponent(&view)?;
    Ok(view)
}

fn support_phase(
    io: &mut impl HomeIo,
    session: &mut AttackSession,
    half: Half,
    spell: bool,
    frame: Frame,
) -> Result<Option<Frame>> {
    let f = position(io, session, half, frame)?;
    let count = if spell { 24 } else { 5 };
    let map = session
        .around
        .map
        .as_ref()
        .context("Missing perimeter map")?;
    let mut points = map.points(&f, half, count, spell)?;
    let mut wave = if half == Half::LowerLeft {
        support::SpellWave::First
    } else {
        support::SpellWave::Second
    };
    if session.around.overview && spell {
        points.extend(map.points(&f, Half::LowerLeft, count, true)?);
        wave = support::SpellWave::All;
    }
    if spell {
        support::cast_totems(io, session, &points, wave, f)
    } else {
        support::deploy_units(io, session, &points, f)
    }
}

fn deploy_half(
    io: &mut impl HomeIo,
    session: &mut AttackSession,
    half: Half,
    frame: Frame,
) -> Result<Option<Frame>> {
    let mut current = position(io, session, half, frame)?;
    io.step(match half {
        Half::UpperRight => "Around the Base / deploy upper-right half of troop stacks",
        Half::LowerLeft => "Around the Base / deploy lower-left half of troop stacks",
    });
    for i in 0..session.around.army.len() {
        let stack = session.around.army[i];
        let lower_count = stack.card.count - stack.first;
        let (quota, goal) = match (session.around.overview, half) {
            (true, _) => (stack.card.count, 0),
            (_, Half::UpperRight) => (stack.first, lower_count),
            (_, Half::LowerLeft) => (lower_count, 0),
        };
        if quota == 0 {
            continue;
        }
        session.verify_opponent(&current)?;
        let mut card = stack.card;
        card.count = troops::observed_count(io, &current, &card)?
            .context("Could not verify the troop stack before deployment")?;
        ensure!(
            (goal..=goal + quota).contains(&card.count),
            "Troop count changed outside the planned half"
        );
        if card.count == goal {
            continue;
        }
        let (card, frame) = troops::select(io, &current, &card)?;
        let wave = match half {
            Half::UpperRight => "Around the Base / UpperRight",
            Half::LowerLeft => "Around the Base / LowerLeft",
        };
        let Some(observed) =
            troops::deploy_wave(io, session, card, frame, goal, wave, |session, frame| {
                let map = session
                    .around
                    .map
                    .as_ref()
                    .context("Missing perimeter map")?;
                let points = if session.around.overview {
                    let mut both = map.points(frame, Half::UpperRight, stack.first, false)?;
                    both.extend(map.points(frame, Half::LowerLeft, lower_count, false)?);
                    both
                } else {
                    map.points(frame, half, quota, false)?
                };
                // Interleave the three sections and resume at the observed position in the wave.
                let third = points.len().div_ceil(3);
                Ok((0..third)
                    .flat_map(|i| points[i..].iter().step_by(third).copied())
                    .skip(quota - (card.count - goal))
                    .collect())
            })?
        else {
            return Ok(None);
        };
        current = observed;
    }
    Ok(Some(current))
}

#[cfg(test)]
mod tests {
    use super::first_share;
    #[test]
    fn odd_stacks_share_the_extra_troop_across_the_army() {
        assert_eq!(first_share(0, 23), 12);
        assert_eq!(first_share(23, 1), 0);
        assert_eq!(first_share(24, 5), 3);
    }
}
