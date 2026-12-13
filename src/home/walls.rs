use super::HomeIo;
use crate::imaging::Frame;
use anyhow::{Context, Result, anyhow, bail, ensure};
use std::time::Duration;

mod screen;
#[cfg(test)]
mod tests;
use screen::List;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Resource {
    Gold,
    Elixir,
}
impl Resource {
    const ALL: [Self; 2] = [Self::Gold, Self::Elixir];
    fn name(self) -> &'static str {
        match self {
            Self::Gold => "gold",
            Self::Elixir => "elixir",
        }
    }
    fn balance(self, balances: [i64; 2]) -> i64 {
        balances[self as usize]
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Refusal {
    BusyBuilder,
    Shortage,
}

#[derive(Clone, Copy)]
struct Purchase {
    resource: Resource,
    before: [i64; 2],
    price: i64,
    confirmed: bool,
    refused: Option<Refusal>,
}

/// Worker-session checkpoint. A paused Confirm is reconciled before any new
/// action, including when the window disappeared during the original tap.
#[derive(Default)]
pub struct Round {
    completed: u32,
    pending: Option<Purchase>,
    draining: bool,
    probing_shortage: bool,
    // A shortage at this price can still allow a cheaper wall.
    rejected_price: [Option<i64>; 2],
    busy: [bool; 2],
}
impl Round {
    fn eligible(&self, r: Resource, balances: [i64; 2], cost: i64) -> bool {
        r.balance(balances) >= cost
            && !self.busy[r as usize]
            && self.rejected_price[r as usize].is_none_or(|limit| cost < limit)
    }

    fn can_try(&self, resource: Resource, balances: [i64; 2], cost: i64) -> bool {
        if self.probing_shortage {
            resource.balance(balances) < cost && !self.busy[resource as usize]
        } else {
            self.eligible(resource, balances, cost)
        }
    }

    pub fn can_resume_from(&self, f: &Frame) -> bool {
        if self.pending.is_some() {
            return screen::dialog(f)
                || refusal(f).is_some()
                || screen::header(f).is_some()
                || screen::home(f);
        }
        !screen::dialog(f)
            && refusal(f).is_none()
            && (screen::header(f).is_some() || screen::home(f))
    }

    pub fn active(&self) -> bool {
        self.draining || self.pending.is_some()
    }

    pub fn completed(&self) -> u32 {
        self.completed
    }
}

fn frame_after(io: &mut impl HomeIo, ms: u64) -> Result<Frame> {
    io.wait(Duration::from_millis(ms))?;
    io.frame()
}

fn wait_for(
    io: &mut impl HomeIo,
    predicate: impl Fn(&Frame) -> bool,
    reason: &str,
) -> Result<Frame> {
    for _ in 0..10 {
        let frame = frame_after(io, 180)?;
        if predicate(&frame) {
            return Ok(frame);
        }
    }
    bail!("{reason}")
}

fn open(io: &mut impl HomeIo) -> Result<Frame> {
    io.step("Walls / open Buildings & Heroes");
    let frame = io.frame()?;
    if screen::header(&frame).is_some() {
        reject_dialogs(&frame)?;
        ensure!(
            !screen::dialog(&frame),
            "an existing upgrade confirmation needs attention"
        );
        // Reading both storage bars also rejects a dimmed, obstructed panel.
        screen::balances(io, &frame)?;
        return Ok(frame);
    }
    ensure!(
        screen::home(&frame),
        "Home Village Build and storage HUD are missing"
    );
    io.tap(screen::build(&frame).ok_or_else(|| anyhow!("Build button disappeared"))?)?;
    wait_for(
        io,
        |f| screen::header(f).is_some(),
        "Build tap did not open Buildings & Heroes",
    )
}

fn return_to_village(io: &mut impl HomeIo) -> Result<()> {
    io.step("Walls / close Build list and verify Home Village");
    let f = io.frame()?;
    if screen::home(&f) {
        return Ok(());
    }
    reject_dialogs(&f)?;
    ensure!(
        !screen::dialog(&f),
        "a wall confirmation still covers the Build list"
    );
    io.tap(screen::close_list(&f).ok_or_else(|| anyhow!("list close button is missing"))?)?;
    wait_for(
        io,
        screen::home,
        "closing Build did not restore the Home Village HUD",
    )?;
    Ok(())
}

fn finish_round(io: &mut impl HomeIo, round: &mut Round, message: &'static str) -> Result<()> {
    return_to_village(io)?;
    // Selecting walls in the Build list zooms the Home Village camera in.
    // Zoom back out before returning to matchmaking so scouting starts unzoomed.
    io.step("Walls / zoom out Home Village after wall upgrades");
    io.zoom([0.5, 0.46], -12)?;
    io.wait(Duration::from_millis(250))?;
    round.draining = false;
    io.step(message);
    Ok(())
}

fn reject_dialogs(f: &Frame) -> Result<()> {
    ensure!(
        !screen::goblin(f),
        "all regular builders are busy; Goblin Builder requested extra gems"
    );
    ensure!(
        !screen::need(f),
        "game displayed Need resources; the wall purchase was not accepted"
    );
    Ok(())
}

fn refusal(f: &Frame) -> Option<Refusal> {
    if screen::goblin(f) {
        Some(Refusal::BusyBuilder)
    } else if screen::need(f) {
        Some(Refusal::Shortage)
    } else {
        None
    }
}

// Keep the refusal in the checkpoint until the original wallet is visible.
// A Pause just after closing the prompt must not replay the purchase.
fn dismiss_refusal(io: &mut impl HomeIo, round: &mut Round, f: &Frame) -> Result<bool> {
    let purchase = round.pending.context("Missing wall attempt")?;
    let visible = refusal(f);
    let Some(reason) = purchase.refused.or(visible) else {
        return Ok(false);
    };
    round.pending.as_mut().unwrap().refused = Some(reason);
    if visible.is_some() {
        io.step("Walls / dismiss gem offer");
        let close = screen::refusal_close(f)
            .context("Cannot identify the red close button on the gem offer")?;
        io.tap(close)?;
    }
    let mut stable = 0;
    let mut closed_confirmation = false;
    for _ in 0..14 {
        let view = frame_after(io, 150)?;
        if refusal(&view).is_some() {
            stable = 0;
            continue;
        }
        if screen::dialog(&view) {
            stable = 0;
            if !closed_confirmation && let Some(close) = screen::dialog_close(&view) {
                io.step("Walls / close declined Wall confirmation");
                io.tap(close)?;
                closed_confirmation = true;
            }
            continue;
        }
        if (screen::header(&view).is_some() || screen::home(&view))
            && screen::balances(io, &view).is_ok_and(|n| n == purchase.before)
        {
            stable += 1;
            if stable == 2 {
                let index = purchase.resource as usize;
                match reason {
                    Refusal::BusyBuilder => round.busy[index] = true,
                    Refusal::Shortage => round.rejected_price[index] = Some(purchase.price),
                }
                round.pending = None;
                io.progress(format!(
                    "Walls / {} offer declined; wallet unchanged",
                    purchase.resource.name()
                ));
                return Ok(true);
            }
        } else {
            stable = 0;
        }
    }
    bail!("Could not verify the wallet after dismissing the gem offer")
}

fn settle(io: &mut impl HomeIo, round: &mut Round) -> Result<()> {
    let mut p = round
        .pending
        .ok_or_else(|| anyhow!("missing pending wall purchase"))?;
    if !p.confirmed {
        io.step("Walls / verify Wall confirmation, currency and price");
        let mut confirmation = Err(anyhow!(
            "hammer tap did not produce the Wall upgrade dialog"
        ));
        for _ in 0..10 {
            let f = frame_after(io, 160)?;
            if dismiss_refusal(io, round, &f)? {
                return Ok(());
            }
            if screen::dialog(&f) {
                confirmation = screen::confirm(io, &f, p.resource, p.price);
                if confirmation.is_ok() {
                    break;
                }
            }
        }
        let at = confirmation?;
        io.step("Walls / confirm gold or elixir upgrade");
        // Record the intent before delivery. An interrupted or partially
        // delivered click must never cause a second Confirm on resume.
        p.confirmed = true;
        round.pending = Some(p);
        io.tap(at)?;
    }
    io.step("Walls / verify resource debit after Confirm");
    let mut matches = 0;
    for _ in 0..16 {
        let f = frame_after(io, 230)?;
        if dismiss_refusal(io, round, &f)? {
            return Ok(());
        }
        // The exact debit on two independent captures proves the transaction
        // even if the other storage bar is obscured or the counter animates.
        let expected = p.resource.balance(p.before) - p.price;
        let valid = !screen::dialog(&f) && (screen::header(&f).is_some() || screen::home(&f));
        if valid && screen::balance(io, &f, p.resource).is_ok_and(|n| n == expected) {
            matches += 1;
            if matches == 2 {
                // A free purchase proves the builder is available again.
                round.busy = [false; 2];
                let mut after = p.before;
                after[p.resource as usize] = expected;
                round.probing_shortage = after.into_iter().all(|n| n < p.price);
                round.completed += 1;
                round.pending = None;
                return Ok(());
            }
        } else {
            matches = 0
        }
    }
    bail!(
        "could not verify an exact {} {} debit; the pending confirmation will not be replayed",
        p.price,
        p.resource.name()
    )
}

fn move_list(
    io: &mut impl HomeIo,
    list: List,
    down: bool,
    distance: f64,
) -> Result<(Frame, Vec<[u8; 3]>)> {
    list.scroll(io, down, distance)?;
    let mut last = frame_after(io, 340)?;
    let mut prior = List::locate(&last)?.stamp(&last);
    for _ in 0..8 {
        last = frame_after(io, 140)?;
        let stamp = List::locate(&last)?.stamp(&last);
        if screen::same(&prior, &stamp) {
            return Ok((last, stamp));
        }
        prior = stamp;
    }
    bail!("Buildings & Heroes list did not settle after scrolling")
}

// An unchanged capture can mean either the end of a list or an ignored
// background drag. Moving away and overscrolling back to the identical
// page proves the endpoint without trusting message delivery.
fn page(io: &mut impl HomeIo, f: &Frame, down: bool) -> Result<Option<Frame>> {
    io.step(if down {
        "Walls / scroll to the next Build list entries"
    } else {
        "Walls / find the start of the Build list"
    });
    let list = List::locate(f)?;
    let before = list.stamp(f);
    let (next, after) = move_list(io, list, down, 0.25)?;
    if !screen::same(&before, &after) {
        ensure!(
            list.overlaps(f, &next, down),
            "Build list moved without a verified overlap between consecutive pages"
        );
        return Ok(Some(next));
    }
    if down && list.empty_tail(&next) {
        return Ok(None);
    }
    io.step("Walls / verify Build list scroll endpoint");
    let (_, reverse) = move_list(io, list, !down, 0.18)?;
    ensure!(
        !screen::same(&before, &reverse),
        "list gesture showed no movement in either direction"
    );
    let (end, back) = move_list(io, list, down, 0.54)?;
    ensure!(
        !screen::same(&reverse, &back),
        "return scroll was rejected by the game"
    );
    if screen::same(&before, &back) {
        Ok(None)
    } else {
        ensure!(
            list.overlaps(f, &end, down),
            "Build list endpoint probe skipped unverified entries"
        );
        Ok(Some(end))
    }
}

enum PageSelection {
    NoEligibleRow,
    Attempted,
    MissingHammer,
}

fn select_on_page(io: &mut impl HomeIo, frame: &Frame, round: &mut Round) -> Result<PageSelection> {
    let list = List::locate(frame)?;
    let rows = list.rows(frame);
    if rows.is_empty() {
        return Ok(PageSelection::NoEligibleRow);
    }
    io.step("Walls / read eligible Wall rows and storage");
    let balances = screen::balances(io, frame)?;
    for row in rows {
        let cost = list.cost(io, frame, &row)?;
        // With Build sorted by minimum cost, the first visible Wall is the
        // cheapest remaining upgrade. Check its gem offer on this page.
        round.probing_shortage = balances.into_iter().all(|n| n < cost);
        if !Resource::ALL
            .into_iter()
            .any(|r| round.can_try(r, balances, cost))
        {
            continue;
        }
        io.step("Walls / select Wall entry");
        let fresh = io.frame()?;
        let current_list = List::locate(&fresh)?;
        let current = current_list
            .rows(&fresh)
            .into_iter()
            .find(|h| (row.center[1] - h.center[1]).abs() < row.size[1] * 0.34)
            .ok_or_else(|| anyhow!("selected Wall row moved before the tap"))?;
        ensure!(
            current_list.cost(io, &fresh, &current)? == cost,
            "selected Wall row price changed"
        );
        io.tap(current.center)?;
        io.step("Walls / inspect selected single Wall and upgrade hammers");
        let mut detail = wait_for(
            io,
            screen::selected,
            "Wall row did not open a single Wall action bar",
        )?;
        let mut before = screen::balances(io, &detail)?;
        if balances != before {
            // A single frame after camera pan can catch an animated effect over a bar.
            let settled = frame_after(io, 150)?;
            if screen::selected(&settled) {
                detail = settled;
                before = screen::balances(io, &detail)?;
            }
        }
        ensure!(
            balances == before,
            "storage changed while selecting the Wall ({balances:?} -> {before:?})"
        );
        let mut view = detail;
        for attempt in 0..4 {
            if attempt > 0 {
                view = frame_after(io, 150)?;
                ensure!(
                    screen::selected(&view) && screen::balances(io, &view)? == before,
                    "Wall selection or wallet changed while checking upgrade buttons"
                );
            }
            let best = screen::offers(&view)?
                .into_iter()
                .filter(|(r, _)| round.can_try(*r, before, cost))
                .max_by_key(|(r, _)| r.balance(before));
            let Some((resource, point)) = best else {
                continue;
            };
            io.step(if round.probing_shortage {
                "Walls / check for the resource gem offer"
            } else {
                "Walls / open upgrade with selected resource"
            });
            round.pending = Some(Purchase {
                resource,
                before,
                price: cost,
                confirmed: false,
                refused: None,
            });
            io.tap(point)?;
            settle(io, round)?;
            return Ok(PageSelection::Attempted);
        }
        return Ok(PageSelection::MissingHammer);
    }
    Ok(PageSelection::NoEligibleRow)
}

fn triggered(io: &mut impl HomeIo, mut frame: Frame, threshold: u8) -> Result<bool> {
    let mut retries = 3;
    loop {
        let readings = Resource::ALL.map(|r| screen::storage_bar(&frame, r));
        let full = readings
            .iter()
            .any(|v| v.as_ref().is_ok_and(|&n| n >= threshold));
        if full || readings.iter().all(Result::is_ok) {
            let [gold, elixir] =
                readings.map(|v| v.map_or_else(|_| "unreadable".into(), |n| format!("{n}%")));
            io.progress(format!(
                "Walls / gold {gold} and elixir {elixir} (trigger {threshold}%)"
            ));
            return Ok(full);
        }
        if retries == 0 {
            let [gold, elixir] = readings;
            return Ok(gold?.max(elixir?) >= threshold);
        }
        retries -= 1;
        frame = frame_after(io, 150)?;
    }
}

pub fn run(io: &mut impl HomeIo, threshold: u8, round: &mut Round) -> Result<()> {
    if !round.draining && round.pending.is_none() {
        io.step("Walls / check Home Village storage fill");
        let mut frame = io.frame()?;
        let mut list_open = screen::header(&frame).is_some();
        if !list_open && !screen::home(&frame) {
            frame = wait_for(
                io,
                |f| screen::home(f) || screen::header(f).is_some(),
                "Home Village storage HUD is missing",
            )?;
            list_open = screen::header(&frame).is_some();
        }
        if list_open {
            reject_dialogs(&frame)?;
            ensure!(
                !screen::dialog(&frame),
                "an existing upgrade confirmation needs attention"
            );
        }
        if !triggered(io, frame, threshold)? {
            if list_open {
                return_to_village(io)?;
            }
            io.step("Walls / storage below trigger");
            return Ok(());
        }
        round.rejected_price = [None; 2];
        round.busy = [false; 2];
        round.probing_shortage = false;
        round.draining = true;
    }
    if round.pending.is_some() {
        settle(io, round)?
    }
    loop {
        if round.probing_shortage && round.rejected_price.iter().any(Option::is_some) {
            return finish_round(
                io,
                round,
                "Walls / both wallets exhausted; resource gem offer dismissed",
            );
        }
        if round.busy == [true, true] {
            return finish_round(io, round, "Walls / both currencies require a busy builder");
        }
        let mut f = open(io)?;
        // Search the visible entries first. Only search above the opening
        // position if we exhausted the lower pages and missed the section start.
        let mut down = true;
        let mut saw_start = false;
        let mut attempted = false;
        for _ in 0..128 {
            io.step("Walls / find eligible Wall entries");
            saw_start |= List::locate(&f)?.section(&f);
            match select_on_page(io, &f, round)? {
                PageSelection::Attempted => {
                    attempted = true;
                    break;
                }
                PageSelection::MissingHammer => {
                    return finish_round(
                        io,
                        round,
                        "Walls / eligible currency button unreadable; wall round deferred",
                    );
                }
                PageSelection::NoEligibleRow => {}
            }
            // The final wall group can disappear after its last upgrade.
            // End the round here if the last verified price exhausted both wallets.
            if !round.probing_shortage && (down || !saw_start) {
                let now = io.frame()?;
                if let Some(next) = page(io, &now, down)? {
                    f = next;
                    continue;
                }
                if down && !saw_start {
                    down = false;
                    f = io.frame()?;
                    continue;
                }
            }
            return finish_round(
                io,
                round,
                if round.busy.contains(&true) {
                    "Walls / all affordable offers require a busy builder"
                } else {
                    "Walls / no affordable eligible Wall in the Build list"
                },
            );
        }
        ensure!(attempted, "could not verify the end of the Build list");
    }
}
