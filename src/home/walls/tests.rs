use super::*;
use crate::ocr::{Backend, OcrEngine};
use std::path::Path;

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Home,
    First,
    WallRow,
    Detail,
    Confirm,
    Blocked,
    Middle,
    Paid,
    Shortage,
    Declined,
}
use Screen::*;

struct Replay {
    screen: Screen,
    frames: Vec<Frame>,
    arrival_frames: std::collections::VecDeque<Frame>,
    ocr: OcrEngine,
    after_confirm: Screen,
    refused_once: Option<Resource>,
    pause_confirm: bool,
    reject_scroll: bool,
    wallet: [i64; 2],
    selected: Resource,
    purchases: Vec<Resource>,
    build_opens: u32,
    confirms: u32,
    shortage_dismissals: u32,
    drags: u32,
    zooms: Vec<i16>,
}
fn private_wall_fixture(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/screenshots/walls")
        .join(format!("{name}.png"))
}

fn shortage_fixtures_available() -> bool {
    ["shortage-overlay", "underlying-confirm"]
        .iter()
        .all(|name| private_wall_fixture(name).is_file())
}

impl Replay {
    fn new() -> Result<Self> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/walls");
        let frames = [
            "village",
            "build-list",
            "build-scroll2",
            "wall-detail",
            "wall-confirm",
            "wall-after",
            "build-scroll",
        ]
        .into_iter()
        .map(|n| Frame::load(&root.join(format!("{n}.png"))))
        .collect::<Result<Vec<_>>>()?;
        let mut frames = frames;
        if shortage_fixtures_available() {
            frames.push(Frame::load(&private_wall_fixture("shortage-overlay"))?);
            frames.push(Frame::load(&private_wall_fixture("underlying-confirm"))?);
        }
        Ok(Self {
            screen: Home,
            frames,
            arrival_frames: Default::default(),
            ocr: OcrEngine::new(Backend::Cpu)?,
            after_confirm: Paid,
            refused_once: None,
            pause_confirm: false,
            reject_scroll: false,
            wallet: [28_037_917, 30_048_411],
            selected: Resource::Elixir,
            purchases: Vec::new(),
            build_opens: 0,
            confirms: 0,
            shortage_dismissals: 0,
            drags: 0,
            zooms: Vec::new(),
        })
    }
}
impl HomeIo for Replay {
    fn frame(&mut self) -> Result<Frame> {
        if let Some(frame) = self.arrival_frames.pop_front() {
            return Ok(frame);
        }
        let index = match self.screen {
            Paid => WallRow as usize,
            Shortage => 7,
            Declined => 8,
            other => other as usize,
        };
        let mut frame = self
            .frames
            .get(index)
            .context("missing private shortage fixture")?
            .clone();
        if self.screen == Confirm && self.selected == Resource::Gold {
            // The saved confirmation is for elixir. Substitute only the
            // currency badge pixels for the simulated gold transaction.
            for y in 930..990 {
                let row = y * frame.width;
                let badge = &mut frame.bgr[(row + 1425) * 3..(row + 1500) * 3];
                for pixel in badge.as_chunks_mut::<3>().0 {
                    let [b, g, r] = *pixel;
                    if b.saturating_sub(g) > 43 && r.saturating_sub(g) > 48 {
                        *pixel = [30, 204, 245];
                    }
                }
            }
        }
        Ok(frame)
    }
    fn tap(&mut self, [x, y]: [f64; 2]) -> Result<()> {
        self.screen = match self.screen {
            Home if x > 0.89 && y > 0.87 => {
                self.build_opens += 1;
                First
            }
            WallRow | Paid if x > 0.72 && y > 0.62 && y < 0.79 => Detail,
            Detail if (0.26..0.31).contains(&x) && y > 0.8 => {
                self.selected = Resource::Gold;
                Confirm
            }
            Detail if (0.34..0.39).contains(&x) && y > 0.8 => {
                self.selected = Resource::Elixir;
                Confirm
            }
            Confirm if x > 0.64 && x < 0.78 && y > 0.77 => {
                self.confirms += 1;
                let next = if self.refused_once == Some(self.selected) {
                    self.refused_once = None;
                    Blocked
                } else if self.selected.balance(self.wallet) < 8_000_000 {
                    Shortage
                } else {
                    self.after_confirm
                };
                if next == Paid {
                    let balance = &mut self.wallet[self.selected as usize];
                    ensure!(*balance >= 8_000_000, "unaffordable replay purchase");
                    *balance -= 8_000_000;
                    self.purchases.push(self.selected);
                }
                if self.pause_confirm {
                    self.screen = next;
                    bail!("paused as Confirm was delivered")
                }
                next
            }
            Blocked if (0.80..0.86).contains(&x) && (0.22..0.30).contains(&y) => WallRow,
            Shortage if (0.65..0.69).contains(&x) && (0.31..0.37).contains(&y) => {
                self.shortage_dismissals += 1;
                Declined
            }
            Declined if (0.86..0.91).contains(&x) && (0.04..0.11).contains(&y) => WallRow,
            Paid | WallRow | First if x > 0.96 && y < 0.11 => Home,
            _ => bail!(
                "unexpected input {:?} on replay screen {}",
                [x, y],
                self.screen as usize
            ),
        };
        Ok(())
    }
    fn drag(&mut self, from: [f64; 2], to: [f64; 2], _: Duration) -> Result<()> {
        self.drags += 1;
        ensure!(from[0] > 0.86 && to[0] > 0.86, "drag missed list");
        if !self.reject_scroll {
            self.screen = match (self.screen, from[1] > to[1]) {
                (First, true) | (WallRow | Paid, false) => Middle,
                (_, true) => WallRow,
                (_, false) => First,
            };
        }
        Ok(())
    }
    fn zoom(&mut self, _: [f64; 2], notches: i16) -> Result<()> {
        ensure!(
            self.screen == Home && notches < 0,
            "unexpected zoom {notches} on screen {}",
            self.screen as usize
        );
        self.zooms.push(notches);
        Ok(())
    }
    fn wait(&mut self, _: Duration) -> Result<()> {
        Ok(())
    }
    fn number(&mut self, crop: &Frame) -> Result<Option<i64>> {
        let v = self.ocr.read_verified_number(crop)?;
        // Only the simulated wallet changes. Row prices and the
        // confirmation text still go through OCR on the captured pixels.
        Ok(match v {
            Some(28_037_917) => Some(self.wallet[0]),
            Some(30_048_411) => Some(self.wallet[1]),
            other => other,
        })
    }
    fn step(&mut self, _: &'static str) {}
}

#[test]
fn captured_wall_debit_survives_pause_and_continues_until_both_balances_are_unaffordable()
-> Result<()> {
    if !shortage_fixtures_available() {
        return Ok(());
    }
    let mut io = Replay::new()?;
    let mut round = Round::default();
    io.pause_confirm = true;
    io.wallet = [7_000_000, 18_100_000];
    let err = run(&mut io, 90, &mut round).unwrap_err();
    assert!(err.to_string().contains("paused as Confirm"), "{err:#}");
    assert_eq!(round.completed(), 0);
    assert_eq!(io.confirms, 1);
    io.pause_confirm = false;
    run(&mut io, 90, &mut round)?;
    assert_eq!(round.completed(), 2);
    assert_eq!(io.confirms, 3);
    assert_eq!(io.shortage_dismissals, 1);
    assert!(!round.draining);
    assert!(io.screen == Home);
    Ok(())
}

#[test]
fn both_affordable_wallets_use_the_larger_balance_until_neither_can_pay() -> Result<()> {
    if !shortage_fixtures_available() {
        return Ok(());
    }
    let mut io = Replay::new()?;
    io.wallet = [16_000_000, 17_000_000];
    let mut round = Round::default();
    run(&mut io, 90, &mut round)?;
    use Resource::{Elixir, Gold};
    assert_eq!(io.purchases, [Elixir, Gold, Elixir, Gold]);
    assert_eq!(io.wallet, [0, 1_000_000]);
    assert_eq!(round.completed(), 4);
    assert_eq!(io.shortage_dismissals, 1);
    assert!(round.pending.is_none() && !round.draining && io.screen == Home);
    Ok(())
}

#[test]
fn opening_a_hammer_requires_full_confirmation_before_spending() -> Result<()> {
    if !shortage_fixtures_available() {
        return Ok(());
    }
    let mut io = Replay::new()?;
    io.screen = WallRow;
    io.wallet = [9_000_000, 10_000_000];

    let mut round = Round {
        draining: true,
        ..Default::default()
    };
    run(&mut io, 90, &mut round)?;
    assert_eq!(io.purchases, [Resource::Elixir, Resource::Gold]);
    assert_eq!(io.wallet, [1_000_000, 2_000_000]);
    assert_eq!(io.shortage_dismissals, 1);
    assert_eq!(io.drags, 0);
    assert!(io.screen == Home && !round.draining);
    Ok(())
}

#[test]
fn either_storage_bar_triggers_and_below_threshold_never_opens_build() -> Result<()> {
    if !shortage_fixtures_available() {
        return Ok(());
    }
    let mut io = Replay::new()?;
    io.wallet = [543; 2];
    let full = io.frames[Home as usize].clone();
    let initial = screen::storage_fill(&full)?;
    assert!(
        initial.iter().all(|&n| (90..=100).contains(&n)),
        "{initial:?}"
    );
    let mut low = full.clone();
    // Lower each bar independently and then both, keeping the HUD anchors.
    for (i, (top, bottom)) in [(31, 67), (92, 129)].into_iter().enumerate() {
        let mut frame = full.clone();
        for y in top..=bottom {
            let start = (y * frame.width + 1568) * 3;
            let end = (y * frame.width + 1720) * 3;
            frame.bgr[start..end].as_chunks_mut::<3>().0.fill([92; 3]);
            low.bgr[start..end].as_chunks_mut::<3>().0.fill([92; 3]);
        }
        let read = screen::storage_fill(&frame)?;
        assert!(read[i] < 70 && read[1 - i] >= 90, "{read:?}");
        io.frames[Home as usize] = frame;
        run(&mut io, 90, &mut Round::default())?;
        assert_eq!(io.build_opens, i as u32 + 1);
    }
    io.frames[Home as usize] = low;
    run(&mut io, 90, &mut Round::default())?;
    assert_eq!(io.build_opens, 2);
    assert!(io.screen == Home && io.confirms == 2 && io.shortage_dismissals == 2);
    Ok(())
}

#[test]
fn captured_premium_builder_offer_is_rejected_and_not_counted() -> Result<()> {
    let mut io = Replay::new()?;
    let mut round = Round::default();
    io.after_confirm = Blocked;
    let before = io.wallet;
    run(&mut io, 2, &mut round)?;
    assert_eq!(io.confirms, 2);
    assert_eq!(round.busy, [true, true]);
    assert_eq!(io.wallet, before);
    assert!(io.screen == Home);
    assert_eq!(round.completed(), 0);
    assert!(round.pending.is_none());
    Ok(())
}

#[test]
fn unaffordable_rows_exhaust_list_and_rejected_scroll_pauses() -> Result<()> {
    if !shortage_fixtures_available() {
        return Ok(());
    }
    let mut io = Replay::new()?;
    let mut round = Round::default();
    io.wallet = [543; 2];
    run(&mut io, 1, &mut round)?;
    assert!(io.screen == Home);
    io.reject_scroll = true;
    let err = run(&mut io, 1, &mut round).unwrap_err();
    assert!(err.to_string().contains("no movement"), "{err:#}");
    assert_eq!(round.completed(), 0);
    assert_eq!(io.confirms, 1);
    assert_eq!(io.shortage_dismissals, 1);
    Ok(())
}

#[test]
fn cheapest_visible_wall_drains_both_wallets_then_closes_recorded_stacked_dialogs_without_scrolling()
-> Result<()> {
    if !shortage_fixtures_available() {
        return Ok(());
    }
    let mut io = Replay::new()?;
    io.screen = WallRow;
    io.wallet = [8_500_000, 9_000_000];
    io.reject_scroll = true;
    let mut round = Round::default();
    run(&mut io, 90, &mut round)?;
    assert_eq!(io.purchases, [Resource::Elixir, Resource::Gold]);
    assert_eq!(io.wallet, [500_000, 1_000_000]);
    assert_eq!(io.confirms, 3);
    assert_eq!(io.shortage_dismissals, 1);
    assert_eq!(io.drags, 0);
    assert!(io.screen == Home && !round.active());
    Ok(())
}

#[test]
fn blank_space_below_entries_only_proves_the_bottom_of_the_list() -> Result<()> {
    let mut io = Replay::new()?;
    io.screen = WallRow;
    io.reject_scroll = true;
    let mut frame = io.frame()?;
    let list = List::locate(&frame)?;
    let [left, top, right, bottom] = list.body;
    let first_row = ((top + (bottom - top) * 0.85) * frame.height as f64) as usize;
    let last_row = (bottom * frame.height as f64).ceil() as usize;
    let first_col = (left * frame.width as f64) as usize;
    let last_col = (right * frame.width as f64).ceil() as usize;
    for y in first_row..last_row {
        let start = (y * frame.width + first_col) * 3;
        let end = (y * frame.width + last_col) * 3;
        frame.bgr[start..end]
            .as_chunks_mut::<3>()
            .0
            .fill([55, 70, 90]);
    }
    io.frames[WallRow as usize] = frame.clone();
    assert!(list.empty_tail(&frame));
    assert!(page(&mut io, &frame, true)?.is_none());
    let error = page(&mut io, &frame, false).expect_err("rejected upward drag");
    assert!(error.to_string().contains("no movement"), "{error:#}");
    Ok(())
}

#[test]
fn suggested_upgrades_and_grand_warden_pages_can_be_scanned_downward() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/walls");
    let first = Frame::load(&root.join("build-suggested.png"))?;
    let next = Frame::load(&root.join("build-warden.png"))?;
    let list = List::locate(&first)?;
    assert!(list.section(&first));
    assert!(list.rows(&first).is_empty());
    assert!(list.overlaps(&first, &next, true));
    assert!(List::locate(&next)?.rows(&next).is_empty());
    Ok(())
}

#[test]
fn starting_on_a_visible_wall_attempts_it_before_scrolling() -> Result<()> {
    let mut io = Replay::new()?;
    io.screen = WallRow;
    io.reject_scroll = true;
    io.after_confirm = Blocked;
    let mut round = Round::default();
    run(&mut io, 1, &mut round)?;
    assert_eq!(io.confirms, 2);
    assert_eq!(round.completed(), 0);
    assert_eq!(io.zooms, vec![-12]);
    Ok(())
}

#[test]
fn confirmation_rejects_changed_currency_or_price() -> Result<()> {
    let mut io = Replay::new()?;
    io.screen = Confirm;
    let f = io.frame()?;
    assert!(screen::confirm(&mut io, &f, Resource::Gold, 8_000_000).is_err());
    assert!(screen::confirm(&mut io, &f, Resource::Elixir, 4_000_000).is_err());
    Ok(())
}

#[test]
fn captured_elixir_list_reads_both_wall_prices() -> Result<()> {
    let mut io = Replay::new()?;
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/walls/wall-list-elixir.png");
    let mut capture = Frame::load(&path)?;
    let frame = capture.normalize();
    let list = List::locate(&frame)?;
    let rows = list.rows(&frame);
    assert_eq!(rows.len(), 2);
    assert_eq!(list.cost(&mut io, &frame, &rows[0])?, 2_000_000);
    assert_eq!(list.cost(&mut io, &frame, &rows[1])?, 3_000_000);

    // Move the Royal Champion's dark elixir badge onto the first Wall row.
    for y in 480..512 {
        let src = (y * capture.width + 1815) * 3;
        let dst = ((y + 83) * capture.width + 1815) * 3;
        capture.bgr.copy_within(src..src + 30 * 3, dst);
    }
    let unsupported = capture.normalize();
    assert!(list.cost(&mut io, &unsupported, &rows[0]).is_err());
    Ok(())
}

#[test]
fn background_wall_row_reads_coin_and_unaffordable_price() -> Result<()> {
    let mut io = Replay::new()?;
    io.screen = WallRow;
    let mut frame = io.frame()?;
    // This row has a subtler coin outline than the initial Wall capture.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/walls");
    let strip = Frame::load(&root.join("wall-row-background.png"))?;
    for (y, row) in strip.bgr.chunks_exact(strip.width * 3).enumerate() {
        let start = ((757 + y) * frame.width + 1485) * 3;
        frame.bgr[start..start + row.len()].copy_from_slice(row);
    }
    let list = screen::List::locate(&frame)?;
    let rows = list.rows(&frame);
    assert_eq!(rows.len(), 1);
    assert_eq!(list.cost(&mut io, &frame, &rows[0])?, 8_000_000);

    // Preserve the real glyphs and switch them to their unaffordable color.
    for y in 796..829 {
        for x in 1651..1880 {
            let i = (y * frame.width + x) * 3;
            if frame.bgr[i..i + 3].iter().all(|&c| c > 213) {
                frame.bgr[i..i + 3].copy_from_slice(&[50, 62, 235]);
            }
        }
    }
    assert_eq!(list.cost(&mut io, &frame, &rows[0])?, 8_000_000);
    Ok(())
}

#[test]
fn interrupted_refusal_switches_wallet_and_finishes_all_affordable_walls() -> Result<()> {
    if !shortage_fixtures_available() {
        return Ok(());
    }
    let mut io = Replay::new()?;
    io.wallet = [16_000_000, 17_000_000];
    io.refused_once = Some(Resource::Elixir);
    io.pause_confirm = true;
    let mut round = Round::default();
    assert!(run(&mut io, 90, &mut round).is_err());
    io.pause_confirm = false;
    run(&mut io, 90, &mut round)?;
    assert_eq!(io.purchases.first(), Some(&Resource::Gold));
    assert_eq!(io.confirms, 6);
    assert_eq!(io.shortage_dismissals, 1);
    assert_eq!(round.completed(), 4);
    assert_eq!(io.wallet, [0, 1_000_000]);
    Ok(())
}

fn with_translucent_storage(mut frame: Frame) -> Result<Frame> {
    let crop = Frame::load(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/walls/translucent-storage.png"),
    )?;
    for (y, row) in crop.bgr.chunks_exact(crop.width * 3).enumerate() {
        let i = (y * frame.width + 1500) * 3;
        frame.bgr[i..i + row.len()].copy_from_slice(row);
    }
    Ok(frame)
}

#[test]
fn returning_village_waits_for_storage_before_checking_the_wall_trigger() -> Result<()> {
    let mut io = Replay::new()?;
    let ready = with_translucent_storage(io.frames[Home as usize].clone())?;
    let clouds = Frame::solid(ready.width, ready.height, [105; 3]);
    io.arrival_frames = [clouds.clone(), clouds, ready].into();
    let mut round = Round::default();
    run(&mut io, 75, &mut round)?;
    assert!(io.arrival_frames.is_empty());
    assert_eq!(io.build_opens, 0);
    assert!(!round.active());
    Ok(())
}

#[test]
fn recorded_transparent_storage_bars_cross_the_configured_trigger() -> Result<()> {
    let frame = with_translucent_storage(Frame::solid(1920, 1080, [0; 3]))?;
    let fill = screen::storage_fill(&frame)?;
    assert!(
        (25..=29).contains(&fill[0]) && (26..=30).contains(&fill[1]),
        "{fill:?}"
    );
    Ok(())
}

#[test]
fn transparent_build_list_reads_recorded_wallet() -> Result<()> {
    let crop = Frame::load(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/walls/build-list-balances.png"),
    )?;
    let mut frame = Frame::solid(1920, 1080, [0; 3]);
    for (y, row) in crop.bgr.chunks_exact(crop.width * 3).enumerate() {
        let i = (y * frame.width + 1020) * 3;
        frame.bgr[i..i + row.len()].copy_from_slice(row);
    }
    let mut io = Replay::new()?;
    assert_eq!(screen::balances(&mut io, &frame)?, [23_803_841, 1_878_956]);
    let list = List::locate(&frame)?;
    let rows = list.rows(&frame);
    assert_eq!(rows.len(), 1);
    assert_eq!(list.cost(&mut io, &frame, &rows[0])?, 4_000_000);
    Ok(())
}

#[test]
fn recorded_gold_debit_keeps_both_wallets_readable_over_translucent_scenery() -> Result<()> {
    let before = private_wall_fixture("debit-replay-before");
    let after = private_wall_fixture("debit-replay-after");
    if !before.is_file() || !after.is_file() {
        return Ok(());
    }
    let before = Frame::load(&before)?;
    let after = Frame::load(&after)?;
    let mut io = Replay::new()?;
    assert_eq!(
        screen::balances(&mut io, &before)?,
        [27_304_775, 25_275_000]
    );
    assert_eq!(screen::balances(&mut io, &after)?, [24_304_775, 25_275_000]);
    Ok(())
}

#[test]
fn recorded_gold_counters_keep_their_leading_digits_across_wall_debits() -> Result<()> {
    let bars = Frame::load(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/walls/wall-gold-debits.png"),
    )?;
    // Each replay contributes its gold bar before and after Confirm, at the
    // original window scale. Run the same full-window normalization as capture.
    let strip_bytes = 88 * bars.width * 3;
    let windows = [[1920, 1080], [1934, 1094], [1934, 1094]];
    assert_eq!(bars.bgr.len(), windows.len() * 2 * strip_bytes);
    let mut io = Replay::new()?;
    let mut readings = Vec::new();
    for (pair, [width, height]) in bars.bgr.chunks_exact(2 * strip_bytes).zip(windows) {
        for strip in pair.chunks_exact(strip_bytes) {
            let mut frame = Frame::solid(width, height, [0; 3]);
            for (y, row) in strip.chunks_exact(bars.width * 3).enumerate() {
                let start = ((4 + y) * width + 1032) * 3;
                frame.bgr[start..start + row.len()].copy_from_slice(row);
            }
            readings.push(screen::balance(
                &mut io,
                &frame.normalize(),
                Resource::Gold,
            )?);
        }
    }
    assert_eq!(
        readings,
        [
            17_163_865, 9_163_865, 25_335_533, 17_335_533, 29_000_000, 21_000_000
        ]
    );
    Ok(())
}
