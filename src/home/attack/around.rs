use super::{
    AttackSession, BattleView, HomeIo, battle_view,
    camera::{BattleMap, Half, Perimeter},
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

fn troop_routes(army: &[Stack], half: Half) -> Vec<(usize, bool)> {
    army.iter()
        .map(|stack| match half {
            Half::UpperRight => stack.first,
            Half::LowerLeft => stack.card.count - stack.first,
        })
        .filter(|&n| n > 0)
        .map(|n| (n, false))
        .collect()
}

#[derive(Default)]
pub(super) struct Around {
    phase: Phase,
    map: Option<BattleMap>,
    army: Vec<Stack>,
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
        BattleView::Results => return return_to_village(io, session),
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
        // The game can hide the deployment boundary until a troop is selected.
        // Confirm the card and count before collecting any boundary samples.
        io.step("Around the Base / select troop to reveal deployment boundary");
        let first = &mut session.around.army[0];
        let (selected, selected_view) = troops::select(io, &frame, &first.card)?;
        first.card = selected;
        session.verify_opponent(&selected_view)?;
        let opponent = session
            .opponent
            .as_ref()
            .context("Missing the qualifying opponent")?;
        let (mut map, zoomed) = Perimeter::start(io, selected_view, opponent, selected)?;
        frame = zoomed;
        session.verify_opponent(&frame)?;
        // Record both halves while the scouting boundary and exterior terrain
        // are visible. Later troop effects can cover the original ground.
        let mut scout = |half, frame| -> Result<_> {
            let view = map.position(io, half, frame)?;
            session.verify_opponent(&view)?;
            let mut requests = troop_routes(&session.around.army, half);
            requests.extend([(24, true), (5, false)]);
            let saved = map
                .save_half(&view, half, &requests)
                .map_err(|error| map.survey_failure(io, error))?;
            Ok((view, saved))
        };
        let (view, lower) = scout(Half::LowerLeft, frame)?;
        let (view, upper) = scout(Half::UpperRight, view)?;
        frame = view;
        session.around.map = Some(BattleMap::new(lower, upper));
    }
    loop {
        let phase = session.around.phase;
        let (next, result) = match phase {
            Phase::UpperTroops => (
                Phase::LowerTroops,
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
                wait_for_results(io, session)?;
                return return_to_village(io, session);
            }
        };
        match result {
            Ok(Some(observed)) => {
                frame = observed;
                session.around.phase = next;
            }
            Ok(None) => {
                wait_for_results(io, session)?;
                return return_to_village(io, session);
            }
            Err(error) => {
                // A battle can finish between any two frames, including during a camera move.
                if session.accepted && return_button(&io.frame()?).is_some() {
                    return return_to_village(io, session);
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
    requests: &[(usize, bool)],
) -> Result<Frame> {
    let view = session
        .around
        .map
        .as_mut()
        .context("Missing perimeter map")?
        .position(io, half, frame, requests, |io, frame| {
            session.support.before_camera_drag(io, frame)
        })?;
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
    let count = if spell { 24 } else { 5 };
    let f = position(io, session, half, frame, &[(count, spell)])?;
    let map = session
        .around
        .map
        .as_ref()
        .context("Missing perimeter map")?;
    let points = map.points(&f, half, count, spell)?;
    let wave = if half == Half::LowerLeft {
        support::SpellWave::First
    } else {
        support::SpellWave::Second
    };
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
    let routes = troop_routes(&session.around.army, half);
    let mut current = position(io, session, half, frame, &routes)?;
    io.step(match half {
        Half::UpperRight => "Around the Base / deploy upper-right half of troop stacks",
        Half::LowerLeft => "Around the Base / deploy lower-left half of troop stacks",
    });
    for i in 0..session.around.army.len() {
        let stack = session.around.army[i];
        let lower_count = stack.card.count - stack.first;
        // A count change in a combined burst cannot tell which half accepted the troops.
        let (quota, goal) = match half {
            Half::UpperRight => (stack.first, lower_count),
            Half::LowerLeft => (lower_count, 0),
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
                let points = map.points(frame, half, quota, false)?;
                // Interleave the three sections and resume at the observed position in the wave.
                let third = points.len().div_ceil(3);
                let mut route: Vec<_> = (0..third)
                    .flat_map(|i| points[i..].iter().step_by(third).copied())
                    .collect();
                route.rotate_left(quota - (card.count - goal));
                Ok(route)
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
