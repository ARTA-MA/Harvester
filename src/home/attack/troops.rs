use super::{AttackSession, HomeIo, Point, Region, battle_hud, burst_balance};
use crate::{
    home::vision,
    imaging::{Box4, Component, Frame, components},
};
use anyhow::{Result, bail, ensure};
use std::time::{Duration, Instant};

macro_rules! portraits {
    ($($name:literal),+ $(,)?) => { &[$(($name, include_bytes!(concat!("../../../assets/home/attack/", $name, ".png")) as &'static [u8])),+] };
}
const PORTRAITS: &[(&str, &[u8])] = portraits!(
    "event_trio",
    "sneaky_goblin",
    "super_wall_breaker",
    "dragon",
    "electro_dragon",
    "super_dragon",
    "meteor_golem",
    "thrower",
    "witch",
    "valkyrie",
    "troops/archer",
    "troops/balloon",
    "troops/barbarian",
    "troops/goblin",
    "troops/giant",
    "troops/wizard",
    "troops/pekka",
    "troops/golem",
    "troops/apprentice_warden",
    "troops/baby_dragon",
    "troops/bomber",
    "troops/bowler",
    "troops/dragon_rider",
    "troops/druid",
    "troops/electro_titan",
    "troops/furnace",
    "troops/headhunter",
    "troops/healer",
    "troops/hog_rider",
    "troops/ice_golem",
    "troops/ice_hound",
    "troops/lava_hound",
    "troops/miner",
    "troops/minion",
    "troops/rocket_balloon",
    "troops/root_rider",
    "troops/ruin_witch",
    "troops/super_archer",
    "troops/super_baby_dragon",
    "troops/super_barbarian",
    "troops/super_bomber",
    "troops/super_bowler",
    "troops/super_hog_rider",
    "troops/super_miner",
    "troops/super_minion",
    "troops/super_valkyrie",
    "troops/super_witch",
    "troops/super_wizard",
    "troops/super_yeti",
    "troops/yeti",
    // Each squad has its own stack. Match the grouped artwork between the
    // count, level and shortcut overlays, even when one member is also a troop.
    "squads/wall_breakers",
    "squads/balloons",
    "squads/hog_riders",
    "squads/healers",
    "squads/dragon_and_rider",
    "squads/giant_and_wizard",
    "squads/minions",
    "squads/golem_and_witch",
    "squads/miners",
    "squads/pekka_and_electro_titan",
    "squads/baby_dragons",
);

#[derive(Clone, Copy, Debug)]
struct Header {
    digits: Box4,
    portrait: Region,
    glyph_height: f64,
}
impl Header {
    fn center_x(&self) -> f64 {
        (self.portrait[0] + self.portrait[2]) * 0.5
    }
    fn top(&self) -> i32 {
        self.digits[1]
    }
}

fn white_x(mask: &[u8], width: usize, c: &Component) -> bool {
    // The stack prefix in the GPG fixtures, sampled on a ten-by-ten grid.
    const GLYPH: [u16; 10] = [391, 463, 494, 252, 252, 248, 252, 510, 462, 903];
    let misses: usize = GLYPH
        .iter()
        .enumerate()
        .map(|(row, &bits)| {
            (0..10)
                .filter(|&col| {
                    let x = c.x + (2 * col + 1) * c.width / 20;
                    let y = c.y + (2 * row + 1) * c.height / 20;
                    (mask[y * width + x] != 0) != (bits & (1 << (9 - col)) != 0)
                })
                .count()
        })
        .sum();
    misses <= 23
}

fn headers(f: &Frame) -> Vec<Header> {
    let (w, h) = (f.width, f.height);
    let top = h * 77 / 100;
    let bottom = h * 94 / 100;
    let mask: Vec<_> = f.bgr[(top * w * 3)..(bottom * w * 3)]
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| u8::from(p.iter().all(|v| *v > 207)))
        .collect();
    let glyphs: Vec<_> = components(&mask, w, bottom - top)
        .into_iter()
        .filter(|c| {
            c.height >= h * 10 / 1000
                && c.height <= h * 31 / 1000
                && c.width >= 2
                && c.width <= c.height * 2
        })
        .collect();
    let mut slots = Vec::new();
    for prefix in &glyphs {
        let ph = prefix.height;
        if prefix.width * 10 < ph * 7 || prefix.width * 10 > ph * 14 || !white_x(&mask, w, prefix) {
            continue;
        }
        let mut following: Vec<_> = glyphs
            .iter()
            .filter(|c| {
                c.x >= prefix.x + prefix.width
                    && c.x < prefix.x + ph * 6
                    && c.height * 10 >= ph * 9
                    && c.height * 10 <= ph * 17
                    && (prefix.y + ph).abs_diff(c.y + c.height) <= (ph / 3).max(1)
            })
            .collect();
        following.sort_by_key(|c| c.x);
        let mut right = prefix.x + prefix.width;
        let mut digits = Vec::new();
        for c in following {
            if c.x.saturating_sub(right) > ph * 2 / 3 {
                break;
            }
            right = c.x + c.width;
            digits.push(c);
        }
        if digits.is_empty() || digits.len() > 3 {
            continue;
        }
        let y = digits.iter().map(|c| c.y).min().unwrap_or(prefix.y) + top;
        let end = digits
            .iter()
            .map(|c| c.y + c.height)
            .max()
            .unwrap_or(prefix.y + ph)
            + top;
        let pad = (ph / 8).max(1);
        let box_right = (right + ph / 2).min(w);
        let box_left = box_right.saturating_sub(ph * 7 + ph / 2);
        let portrait = [
            box_left as f64 / w as f64,
            (end + pad) as f64 / h as f64,
            box_right as f64 / w as f64,
            ((end + ph * 9).min(h)) as f64 / h as f64,
        ];
        slots.push(Header {
            digits: [
                digits[0].x.saturating_sub(pad) as i32,
                y.saturating_sub(pad) as i32,
                (right + pad).min(w) as i32,
                (end + pad).min(h) as i32,
            ],
            portrait,
            glyph_height: ph as f64,
        });
    }
    slots.sort_by_key(|c| c.digits[0]);
    slots
}

#[derive(Clone, Copy)]
pub(super) struct Card {
    pub(super) identity: &'static str,
    png: &'static [u8],
    tap: Point,
    header: Header,
    pub(super) count: usize,
}

fn read_count(io: &mut dyn HomeIo, f: &Frame, h: &Header) -> Result<Option<usize>> {
    let [x, y, right, bottom] = h.digits;
    for area in [
        h.digits,
        [
            x.saturating_sub(1).max(0),
            y.saturating_sub(1).max(0),
            (right + 1).min(f.width as i32),
            (bottom + 1).min(f.height as i32),
        ],
    ] {
        if let Some(n) = io.number(&f.crop(area)?)?.filter(|n| (0..=400).contains(n)) {
            return Ok(Some(n as usize));
        }
    }
    Ok(None)
}

pub(super) fn available(
    io: &mut impl HomeIo,
    frame: &Frame,
    used: &[&str],
) -> Result<Option<Card>> {
    for header in headers(frame) {
        if let Some(card) = recognize(io, frame, header, used)? {
            return Ok(Some(card));
        }
    }
    Ok(None)
}

pub(super) fn inventory(io: &mut impl HomeIo, frame: &Frame) -> Result<Vec<Card>> {
    let mut army = Vec::new();
    for header in headers(frame) {
        if let Some(card) = recognize(io, frame, header, &[])? {
            army.push(card);
        }
    }
    Ok(army)
}

fn recognize(
    io: &mut impl HomeIo,
    frame: &Frame,
    header: Header,
    used: &[&str],
) -> Result<Option<Card>> {
    // Spell stacks have purple headers. Narrow the portrait search to this
    // count-labelled card; portraits for donations never qualify by themselves.
    let [x0, _, x1, _] = header.portrait;
    let x = ((x0 + (x1 - x0) * 0.20) * frame.width as f64) as usize;
    let y = (header.top() as f64 + header.glyph_height * 0.6) as usize;
    let i = (y * frame.width + x) * 3;
    let [b, g, r] = [frame.bgr[i], frame.bgr[i + 1], frame.bgr[i + 2]];
    if b.saturating_sub(g) > 45 && r.saturating_sub(g) > 13 && b > r {
        return Ok(None);
    }
    for &(identity, png) in PORTRAITS {
        if used.contains(&identity) {
            continue;
        }
        let Some(hit) = vision::find(frame, png, header.portrait, 0.84) else {
            continue;
        };
        if let Some(count) = read_count(io, frame, &header)?.filter(|n| *n > 0) {
            return Ok(Some(Card {
                identity,
                png,
                tap: hit.center,
                header,
                count,
            }));
        }
    }
    Ok(None)
}

fn same_slot(header: &Header, slots: &[Header]) -> Option<Header> {
    let max_delta = (header.portrait[2] - header.portrait[0]) * 0.40;
    slots
        .iter()
        .filter(|h| (h.center_x() - header.center_x()).abs() < max_delta)
        .min_by(|a, b| {
            (a.center_x() - header.center_x())
                .abs()
                .total_cmp(&(b.center_x() - header.center_x()).abs())
        })
        .copied()
}

fn raised(header: &Header, slots: &[Header]) -> bool {
    slots
        .iter()
        .any(|other| other.top() - header.top() > (header.glyph_height * 0.55) as i32)
}

fn selected_border(f: &Frame, header: &Header) -> bool {
    let width = (header.portrait[2] - header.portrait[0]) * f.width as f64;
    let right = header.portrait[2] * f.width as f64;
    // The selected card has a near-white top border just above its count.
    // Measure horizontal continuity so white lettering cannot satisfy the test.
    let row = header.top();
    let depth = header.glyph_height.ceil() as i32 / 2;
    (row - depth..=row + 1).any(|yy| {
        (1..=22)
            .filter(|n| {
                let x = (right - width * 0.78 + width * 0.022 * f64::from(*n))
                    .round()
                    .clamp(0., (f.width - 1) as f64) as usize;
                let y = yy.clamp(0, f.height as i32 - 1) as usize;
                let i = (y * f.width + x) * 3;
                let (b, g, r) = (f.bgr[i], f.bgr[i + 1], f.bgr[i + 2]);
                r.min(g).min(b) > 210 && r.max(g).max(b) - r.min(g).min(b) < 34
            })
            .count()
            >= 18
    })
}

pub(super) fn stack_at(io: &mut impl HomeIo, f: &Frame, x: f64) -> Result<Option<(usize, bool)>> {
    let Some(header) = headers(f)
        .into_iter()
        .find(|h| x >= h.portrait[0] && x <= h.portrait[2])
    else {
        return Ok(None);
    };
    Ok(read_count(io, f, &header)?.map(|n| (n, selected_border(f, &header))))
}

pub(super) fn select(io: &mut impl HomeIo, frame: &Frame, card: &Card) -> Result<(Card, Frame)> {
    if selected_border(frame, &card.header) && observed_count(io, frame, card)? == Some(card.count)
    {
        return Ok((*card, frame.clone()));
    }
    io.tap(card.tap)?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(1) {
        let f = io.frame()?;
        ensure!(
            battle_hud(&f),
            "Battle controls disappeared while selecting {}",
            card.identity
        );
        let slots = headers(&f);
        let Some(header) = same_slot(&card.header, &slots) else {
            continue;
        };
        let Some(hit) = vision::find(&f, card.png, header.portrait, 0.81) else {
            continue;
        };
        let moved = card.header.top() - header.top() > (card.header.glyph_height * 0.28) as i32;
        if (moved || raised(&header, &slots) || selected_border(&f, &header))
            && read_count(io, &f, &header)? == Some(card.count)
        {
            return Ok((
                Card {
                    tap: hit.center,
                    header,
                    ..*card
                },
                f,
            ));
        }
    }
    bail!(
        "The {} slot did not show a selected state and matching stack count",
        card.identity
    )
}

fn faded(f: &Frame, header: &Header) -> bool {
    let [x0, y0, x1, y1] = header.portrait;
    let left = ((x0 + (x1 - x0) * 0.25) * f.width as f64) as usize;
    let right = ((x0 + (x1 - x0) * 0.80) * f.width as f64) as usize;
    let top = ((y0 + (y1 - y0) * 0.13) * f.height as f64) as usize;
    let bottom = ((y0 + (y1 - y0) * 0.55) * f.height as f64) as usize;
    let mut grey = 0;
    let mut total = 0;
    for y in (top..bottom).step_by(3) {
        for x in (left..right).step_by(3) {
            let i = (y * f.width + x) * 3;
            let p = &f.bgr[i..i + 3];
            if p.iter().max().unwrap() - p.iter().min().unwrap() < 14 {
                grey += 1;
            }
            total += 1;
        }
    }
    total > 0 && grey * 100 >= total * 83
}

#[derive(Clone, Copy)]
pub(super) struct Placement {
    pub(super) card: Card,
    pub(super) before: usize,
    pub(super) sent: usize,
}

pub(super) fn observed_count(io: &mut dyn HomeIo, f: &Frame, card: &Card) -> Result<Option<usize>> {
    if let Some(header) = same_slot(&card.header, &headers(f))
        && let Some(n) = read_count(io, f, &header)?
        && (n == 0 || vision::find(f, card.png, header.portrait, 0.79).is_some())
    {
        return Ok(Some(n));
    }
    Ok(faded(f, &card.header).then_some(0))
}

pub(super) fn deploy_wave(
    io: &mut impl HomeIo,
    session: &mut AttackSession,
    card: Card,
    mut frame: Frame,
    goal: usize,
    wave: &str,
    mut route: impl FnMut(&AttackSession, &Frame) -> Result<Vec<Point>>,
) -> Result<Option<Frame>> {
    let mut remaining = card.count;
    let mut next_site = 0;
    let mut missed_sites = 0;
    while remaining > goal {
        ensure!(
            battle_hud(&frame),
            "Battle controls disappeared before posting {} troops",
            card.identity
        );
        session.verify_opponent(&frame)?;
        let points = route(session, &frame)?;
        ensure!(!points.is_empty(), "No verified troop placement points");
        let batch = io.deployment_batch(remaining - goal);
        let drops: Vec<_> = (0..batch)
            .map(|j| points[(next_site + j) % points.len()])
            .collect();
        session.pending = Some(Placement {
            card,
            before: remaining,
            sent: batch,
        });
        session.deployment_started.get_or_insert_with(Instant::now);
        let start = Instant::now();
        io.drops(&drops, session.drop_mode)?;
        let dispatch_time = start.elapsed();
        let Some((after, next)) = burst_balance(io, session, remaining, goal, batch, |io, f| {
            observed_count(io, f, &card)
        })?
        else {
            session.accepted = true;
            session.pending = None;
            return Ok(None);
        };
        if after == remaining {
            ensure!(
                missed_sites < points.len(),
                "{} stack stayed at {remaining} across all {} placement sites",
                card.identity,
                points.len()
            );
            missed_sites += batch;
            next_site += batch;
        } else {
            next_site += remaining - after;
            missed_sites = 0;
        }
        session.drop_mode.reconcile(batch, remaining - after);
        session.accepted |= after < remaining;
        session.pending = None;
        io.progress(format!(
            "{wave} {} stack {remaining} to {after} ({batch} taps submitted in {:.1} ms)",
            card.identity,
            dispatch_time.as_secs_f64() * 1000.
        ));
        remaining = after;
        frame = next;
    }
    Ok(Some(frame))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr::{Backend, OcrEngine};
    use std::path::Path;

    #[test]
    fn squad_portraits_match_only_their_own_counted_card() {
        // Composite of the squad sheet and recorded x23 headers. Alternate
        // selected and resting sizes, with the menu overlays obscured.
        let frame = super::super::fixture_crop("squads", 240, 910);
        let expected = [
            "event_trio",
            "squads/wall_breakers",
            "squads/balloons",
            "squads/hog_riders",
            "squads/healers",
            "squads/dragon_and_rider",
            "squads/giant_and_wizard",
            "squads/minions",
            "squads/golem_and_witch",
            "squads/miners",
            "squads/pekka_and_electro_titan",
            "squads/baby_dragons",
        ];
        let slots = headers(&frame);
        assert_eq!(slots.len(), expected.len());
        let small = crate::imaging::resize_area(&frame, 1280, 720);
        let scaled = headers(&small);
        assert_eq!(scaled.len(), slots.len());
        for (i, name) in expected.into_iter().enumerate() {
            assert_eq!(selected_border(&frame, &slots[i]), i % 2 == 1, "{name}");
            assert!(!faded(&frame, &slots[i]), "{name}");
            let mut matches = PORTRAITS
                .iter()
                .filter(|(_, png)| vision::find(&small, png, scaled[i].portrait, 0.84).is_some());
            let &(identity, png) = matches.next().unwrap_or_else(|| panic!("missing {name}"));
            assert_eq!(identity, name, "card {i}");
            assert!(matches.next().is_none(), "ambiguous match for {name}");
            assert!(
                vision::find(&frame, png, slots[i].portrait, 0.84).is_some(),
                "{name}"
            );
        }
    }

    #[test]
    fn selected_and_unselected_gpg_troop_crops_preserve_quantity_and_identity() {
        let mut ocr = OcrEngine::new(Backend::Cpu).unwrap();
        for (name, selected) in [("unselected", false), ("selected", true)] {
            let frame = super::super::fixture_crop(name, 280, 910);
            let slots = headers(&frame);
            assert_eq!(slots.len(), 1, "{name}");
            let slot = slots[0];
            assert_eq!(selected_border(&frame, &slot), selected, "{name}");
            assert!(!faded(&frame, &slot), "{name}");
            assert!(faded(&super::super::fixture_crop("spent", 280, 910), &slot));
            assert!(
                vision::find(&frame, PORTRAITS[0].1, slot.portrait, 0.84).is_some(),
                "{name}"
            );
            let digits = frame.crop(slot.digits).unwrap();
            assert_eq!(ocr.read_raw(&digits).unwrap().value, Some(23), "{name}");
            assert_eq!(
                ocr.read_logits(&crate::imaging::prep(&digits, true))
                    .unwrap()
                    .value,
                Some(23),
                "{name}"
            );
        }
    }
    #[test]
    fn identifies_troop_quantities_and_open_edge_in_gpg_capture() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/screenshots/Screenshot 2026-11-14 082937.png");
        let f = Frame::load(&file).unwrap();
        let slots = headers(&f);
        assert!(
            slots
                .iter()
                .any(|h| (h.digits[0] - 375).abs() < 6 && (h.digits[2] - 425).abs() < 6),
            "{slots:?}"
        );
        assert!(
            slots
                .iter()
                .any(|h| (h.digits[0] - 526).abs() < 6 && (h.digits[2] - 540).abs() < 6),
            "{slots:?}"
        );
        assert!(super::super::scout_visible(&f));
        assert!(super::super::battle_hud(&f));
        let points = super::super::camera::deployment_line(&f).unwrap();
        assert!(points.len() > 15);
        let [x, y] = points[0];
        // Confirm the algorithm chooses open grass above the upper-left red boundary.
        let boundary = -0.75 * x * 1920. + 909.;
        assert!(
            (boundary - y * 1080. - 14.).abs() < 7.,
            "{x} {y} {boundary}"
        );
    }
    #[test]
    fn blank_capture_exposes_no_troops_or_deployment_line() {
        let f = Frame::solid(960, 540, [40, 122, 70]);
        assert!(headers(&f).is_empty());
        assert!(super::super::camera::deployment_line(&f).is_none());
    }
}
