use super::HomeIo;
use crate::imaging::Frame;
use anyhow::{Result, anyhow, bail, ensure};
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

#[derive(Clone, Copy)]
struct Purchase {
    resource: Resource,
    before: [i64; 2],
    price: i64,
    confirmed: bool,
}
impl Purchase {
    fn settled(self, now: [i64; 2]) -> bool {
        let mut expected = self.before;
        expected[self.resource as usize] -= self.price;
        now == expected
    }
}

/// Worker-session checkpoint. A paused Confirm is reconciled before any new
/// action, including when the window disappeared during the original tap.
#[derive(Default)]
pub struct Round {
    completed: u32,
    pending: Option<Purchase>,
    draining: bool,
}
impl Round {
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

fn rejected_purchase(f: &Frame, round: &mut Round) -> Result<()> {
    if let Err(reason) = reject_dialogs(f) {
        // An explicit game refusal ends the transaction. The pending intent
        // remains latched for ambiguous frames and interrupted delivery.
        round.pending = None;
        return Err(reason);
    }
    Ok(())
}

fn settle(io: &mut impl HomeIo, round: &mut Round) -> Result<()> {
    let mut p = round
        .pending
        .ok_or_else(|| anyhow!("missing pending wall purchase"))?;
    if !p.confirmed {
        io.step("Walls / verify Wall confirmation, currency and price");
        let mut confirmation = None;
        for _ in 0..10 {
            let f = frame_after(io, 160)?;
            rejected_purchase(&f, round)?;
            if screen::dialog(&f) {
                confirmation = Some(screen::confirm(io, &f, p.resource, p.price)?);
                break;
            }
        }
        let at = confirmation
            .ok_or_else(|| anyhow!("hammer tap did not produce the Wall upgrade dialog"))?;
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
        rejected_purchase(&f, round)?;
        // Bright, normal HUD plus the exact same debit on two independent
        // captures proves the transaction completed (the animated counter
        // can otherwise briefly cross the expected balance).
        let valid = !screen::dialog(&f) && (screen::header(&f).is_some() || screen::home(&f));
        if valid && screen::balances(io, &f).is_ok_and(|n| p.settled(n)) {
            matches += 1;
            if matches == 2 {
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

fn select_on_page(io: &mut impl HomeIo, frame: &Frame, round: &mut Round) -> Result<bool> {
    let list = List::locate(frame)?;
    let rows = list.rows(frame);
    if rows.is_empty() {
        return Ok(false);
    }
    io.step("Walls / read eligible Wall rows and storage");
    let balances = screen::balances(io, frame)?;
    for row in rows {
        let cost = list.cost(io, frame, &row)?;
        if balances.into_iter().all(|b| b < cost) {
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
        let detail = wait_for(
            io,
            screen::selected,
            "Wall row did not open a single Wall action bar",
        )?;
        let before = screen::balances(io, &detail)?;
        ensure!(
            balances == before,
            "storage changed while selecting the Wall"
        );
        let offers = screen::offers(io, &detail, before, cost)?;
        ensure!(
            !offers.is_empty(),
            "wall upgrade hammers show no recognized gold or elixir price"
        );
        let best = offers
            .into_iter()
            .filter(|(r, _)| r.balance(before) >= cost)
            .max_by_key(|(r, _)| r.balance(before));
        if let Some((resource, point)) = best {
            io.step("Walls / open upgrade with selected resource");
            round.pending = Some(Purchase {
                resource,
                before,
                price: cost,
                confirmed: false,
            });
            io.tap(point)?;
            settle(io, round)?;
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn run(io: &mut impl HomeIo, threshold: u8, round: &mut Round) -> Result<()> {
    if !round.draining && round.pending.is_none() {
        io.step("Walls / check Home Village storage fill");
        let frame = io.frame()?;
        let list_open = screen::header(&frame).is_some();
        if list_open {
            reject_dialogs(&frame)?;
            ensure!(
                !screen::dialog(&frame),
                "an existing upgrade confirmation needs attention"
            );
        } else {
            ensure!(screen::home(&frame), "Home Village storage HUD is missing");
        }
        let [gold, elixir] = screen::storage_fill(&frame)?;
        io.progress(format!(
            "Walls / gold {gold}% and elixir {elixir}% (trigger {threshold}%)"
        ));
        if gold.max(elixir) < threshold {
            if list_open {
                return_to_village(io)?;
            }
            io.step("Walls / storage below trigger");
            return Ok(());
        }
        round.draining = true;
    }
    if round.pending.is_some() {
        settle(io, round)?
    }
    loop {
        let mut f = open(io)?;
        // Search the visible entries first. Only search above the opening
        // position if we exhausted the lower pages and missed the section start.
        let mut down = true;
        let mut saw_start = false;
        let mut bought = false;
        for _ in 0..128 {
            io.step("Walls / find eligible Wall entries");
            saw_start |= List::locate(&f)?.section(&f);
            if select_on_page(io, &f, round)? {
                bought = true;
                break;
            }
            // Selection can recenter the village; re-acquire the panel before scrolling.
            let now = io.frame()?;
            if down || !saw_start {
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
            return_to_village(io)?;
            round.draining = false;
            io.step("Walls / no affordable eligible Wall in the Build list");
            return Ok(());
        }
        ensure!(bought, "could not verify the end of the Build list");
    }
}
