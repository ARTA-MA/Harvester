use super::{HomeIo, Resource};
use crate::{
    home::vision::{self, Hit},
    imaging::Frame,
};
use anyhow::{Context, Result, anyhow, ensure};

pub(super) type Rect = [f64; 4];
type Point = [f64; 2];

macro_rules! asset {
    ($name:literal) => {
        include_bytes!(concat!("../../../assets/home/walls/", $name, ".png"))
    };
}

fn find(f: &Frame, asset: &'static [u8], roi: Rect) -> Option<Hit> {
    vision::find(f, asset, roi.map(|n| n.clamp(0., 1.)), 0.87)
}

pub(super) fn build(f: &Frame) -> Option<Point> {
    find(f, asset!("build"), [0.8, 0.80, 1., 1.]).map(|h| h.center)
}
pub(super) fn header(f: &Frame) -> Option<Hit> {
    find(f, asset!("list-header"), [0.66, 0., 0.98, 0.17])
}
pub(super) fn close_list(f: &Frame) -> Option<Point> {
    header(f)?;
    find(f, asset!("list-close"), [0.91, 0., 1., 0.17]).map(|h| h.center)
}
pub(super) fn selected(f: &Frame) -> bool {
    find(f, asset!("selection"), [0.08, 0.55, 0.72, 0.84]).is_some()
}
pub(super) fn dialog(f: &Frame) -> bool {
    find(f, asset!("dialog-title"), [0.13, 0., 0.78, 0.24]).is_some()
}
pub(super) fn goblin(f: &Frame) -> bool {
    find(f, asset!("goblin"), [0.45, 0.12, 0.87, 0.47]).is_some()
}
fn close_on_title(f: &Frame, title: Hit, right: f64) -> Option<Point> {
    let y = title.center[1];
    let padding = (title.size[1] * 1.8).max(0.055);
    let region = [
        title.center[0] + title.size[0] * 0.5,
        y - padding,
        right,
        y + padding,
    ];
    find(f, asset!("modal-close"), region)
        .or_else(|| find(f, asset!("offer-close"), region))
        .or_else(|| find(f, asset!("list-close"), region))
        .map(|hit| hit.center)
}

pub(super) fn refusal_close(f: &Frame) -> Option<Point> {
    if let Some(title) = find(f, asset!("need"), [0.14, 0.09, 0.90, 0.73]) {
        return close_on_title(f, title, 0.94);
    }
    let title = find(f, asset!("goblin"), [0.45, 0.12, 0.87, 0.47])?;
    close_on_title(f, title, 0.94)
}

pub(super) fn dialog_close(f: &Frame) -> Option<Point> {
    let title = find(f, asset!("dialog-title"), [0.13, 0., 0.78, 0.24])?;
    close_on_title(f, title, 0.94)
}

pub(super) fn need(f: &Frame) -> bool {
    find(f, asset!("need"), [0.14, 0.09, 0.9, 0.73]).is_some()
}

fn bounds(f: &Frame, roi: Rect) -> [i32; 4] {
    let [x0, y0, x1, y1] = roi.map(|n| n.clamp(0., 1.));
    [
        (x0 * f.width as f64).floor() as i32,
        (y0 * f.height as f64).floor() as i32,
        (x1 * f.width as f64).ceil() as i32,
        (y1 * f.height as f64).ceil() as i32,
    ]
}

fn read_digits(io: &mut impl HomeIo, crop: &Frame) -> Result<i64> {
    try_read_digits(io, crop)?.ok_or_else(|| anyhow!("resource number could not be verified"))
}

// Locate the edges of the white numerals inside the known game price field.
// Surrounding a number with a changing amount of empty bar hurts CTC recognition.
fn try_read_digits(io: &mut impl HomeIo, crop: &Frame) -> Result<Option<i64>> {
    let (mut x0, mut y0, mut x1, mut y1) = (crop.width, crop.height, 0, 0);
    for (i, &[b, g, r]) in crop.bgr.as_chunks::<3>().0.iter().enumerate() {
        if r.min(g).min(b) > 213 && r.max(g).max(b) - r.min(g).min(b) < 38 {
            let (x, y) = (i % crop.width, i / crop.width);
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
        }
    }
    if x1 < x0 || y1 <= y0 + 2 {
        return Ok(None);
    }
    let trimmed = crop.crop([
        x0.saturating_sub(2) as i32,
        y0.saturating_sub(2) as i32,
        (x1 + 3) as i32,
        (y1 + 3) as i32,
    ])?;
    Ok(io
        .number(&trimmed)?
        .filter(|n| (0..=2_000_000_000).contains(n)))
}

// HUD storage digits are white with a dark outline over a translucent bar.
fn outlined_ink(crop: &Frame, floor: u8, chroma: u8, outline_max: u8, radius: usize) -> Vec<bool> {
    let (w, h) = (crop.width, crop.height);
    let mut dark = vec![false; w * h];
    for (i, &[b, g, r]) in crop.bgr.as_chunks::<3>().0.iter().enumerate() {
        let luma = (u16::from(b) + 2 * u16::from(g) + u16::from(r)) / 4;
        dark[i] = luma <= u16::from(outline_max);
    }
    let mut white = vec![false; w * h];
    let mut near_outline = vec![false; w * h];
    for y in 0..h {
        let y0 = y.saturating_sub(radius);
        let y1 = (y + radius).min(h - 1);
        for x in 0..w {
            let idx = y * w + x;
            let p = idx * 3;
            let (b, g, r) = (crop.bgr[p], crop.bgr[p + 1], crop.bgr[p + 2]);
            let low = b.min(g).min(r);
            if low <= floor || b.max(g).max(r) - low >= chroma {
                continue;
            }
            white[idx] = true;
            let x0 = x.saturating_sub(radius);
            let x1 = (x + radius).min(w - 1);
            'search: for yy in y0..=y1 {
                let row = yy * w;
                for xx in x0..=x1 {
                    if dark[row + xx] {
                        near_outline[idx] = true;
                        break 'search;
                    }
                }
            }
        }
    }
    // Trace the whole white stroke before measuring its outline. A gold-bar
    // highlight can break the visible outline of a '1' or '2' midway down.
    // Its top and bottom still identify the digit and distinguish it from a glint.
    let min_height = (h * 42 / 100).max(5);
    let mut filtered = vec![false; w * h];
    let mut stack = Vec::new();
    let mut members = Vec::new();
    for start in 0..w * h {
        if !white[start] {
            continue;
        }
        white[start] = false;
        stack.push(start);
        members.clear();
        let (mut outline_top, mut outline_bottom) = (h, 0);
        while let Some(i) = stack.pop() {
            members.push(i);
            let (x, y) = (i % w, i / w);
            if near_outline[i] {
                outline_top = outline_top.min(y);
                outline_bottom = outline_bottom.max(y);
            }
            for yy in y.saturating_sub(3)..=(y + 3).min(h - 1) {
                for xx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let j = yy * w + xx;
                    if white[j] {
                        white[j] = false;
                        stack.push(j);
                    }
                }
            }
        }
        if outline_bottom + 1 >= outline_top + min_height {
            for &i in &members {
                filtered[i] = true;
            }
        }
    }
    filtered
}

pub(super) fn balance(io: &mut impl HomeIo, f: &Frame, resource: Resource) -> Result<i64> {
    let png = match resource {
        Resource::Gold => asset!("hud-gold").as_slice(),
        Resource::Elixir => asset!("hud-elixir").as_slice(),
    };
    let h = find(f, png, [0.53, 0., 1., 0.30])
        .with_context(|| format!("{} storage icon is missing", resource.name()))?;
    let [x, y] = h.center;
    let [w, height] = h.size;
    let crop = f.crop(bounds(
        f,
        [
            x - 5.6 * w,
            y - height * 0.27,
            x - w * 0.62,
            y + height * 0.27,
        ],
    ))?;
    // The wallet is right-aligned on a translucent bar. Background scenery
    // can add white pixels far to the left of or between the actual digits.
    let radius = ((crop.height + 8) / 10).clamp(2, 5);
    let outlined = outlined_ink(&crop, 213, 38, 85, radius);
    let mut ink = vec![false; crop.width];
    for y in 0..crop.height {
        for x in 0..crop.width {
            ink[x] |= outlined[y * crop.width + x];
        }
    }
    if !ink.iter().any(|&on| on) {
        for row in crop.bgr.chunks_exact(crop.width * 3) {
            for (x, &[b, g, r]) in row.as_chunks::<3>().0.iter().enumerate() {
                ink[x] |= r.min(g).min(b) > 213 && r.max(g).max(b) - r.min(g).min(b) < 38;
            }
        }
    }
    let mut left = ink
        .iter()
        .rposition(|&on| on)
        .context("Storage balance has no digits")?;
    // Group separators beside a narrow 1 can span more than half the bar's
    // text height. Count the empty columns between ink, excluding the digit.
    let max_gap = (crop.height * 2 / 3).max(8);
    while let Some(previous) = ink[..left].iter().rposition(|&on| on) {
        if left - previous - 1 > max_gap {
            break;
        }
        left = previous;
    }
    let digits = crop.crop([
        left.saturating_sub(2) as i32,
        0,
        crop.width as i32,
        crop.height as i32,
    ])?;
    // Erase stray translucent scenery/reflections while preserving the original
    // antialiased RGB pixels and dark outlines around every valid digit component.
    let digit_mask = outlined_ink(&digits, 197, 45, 90, radius);
    if digit_mask.iter().any(|&on| on) {
        let mut cleaned = Frame::solid(digits.width, digits.height, [0; 3]);
        let pad = 2usize;
        for y in 0..digits.height {
            let y0 = y.saturating_sub(pad);
            let y1 = (y + pad).min(digits.height - 1);
            for x in 0..digits.width {
                let x0 = x.saturating_sub(pad);
                let x1 = (x + pad).min(digits.width - 1);
                let mut near_digit = false;
                'keep: for yy in y0..=y1 {
                    let row = yy * digits.width;
                    for xx in x0..=x1 {
                        if digit_mask[row + xx] {
                            near_digit = true;
                            break 'keep;
                        }
                    }
                }
                if near_digit {
                    let i = (y * digits.width + x) * 3;
                    cleaned.bgr[i..i + 3].copy_from_slice(&digits.bgr[i..i + 3]);
                }
            }
        }
        if let Some(value) = try_read_digits(io, &cleaned)? {
            return Ok(value);
        }
        let render_mask = |mask: &[bool]| {
            let mut out = Frame::solid(digits.width + 8, digits.height + 8, [0; 3]);
            for (i, &on) in mask.iter().enumerate() {
                if on {
                    let j = ((i / digits.width + 4) * out.width + i % digits.width + 4) * 3;
                    out.bgr[j..j + 3].fill(255);
                }
            }
            out
        };
        let out_a = io.number(&render_mask(&digit_mask))?;
        let out_b = io.number(&render_mask(&outlined_ink(&digits, 220, 32, 80, radius)))?;
        if let Some(value) = out_a.filter(|n| Some(*n) == out_b && (0..=2_000_000_000).contains(n))
        {
            return Ok(value);
        }
    }
    if let Some(value) = try_read_digits(io, &digits)? {
        return Ok(value);
    }
    // The translucent resource bar can touch the outline of otherwise clear
    // lettering. Compare two independent neutral-ink masks on the same field.
    let masked = |floor: u8, chroma: u8| {
        let mut out = Frame::solid(digits.width + 8, digits.height + 8, [0; 3]);
        for (i, &[b, g, r]) in digits.bgr.as_chunks::<3>().0.iter().enumerate() {
            let low = b.min(g).min(r);
            if low > floor && b.max(g).max(r) - low < chroma {
                let j = ((i / digits.width + 4) * out.width + i % digits.width + 4) * 3;
                out.bgr[j..j + 3].fill(255);
            }
        }
        out
    };
    let first = io.number(&masked(197, 45))?;
    let second = io.number(&masked(220, 32))?;
    first
        .filter(|n| Some(*n) == second && (0..=2_000_000_000).contains(n))
        .with_context(|| format!("Cannot read the {} storage balance", resource.name()))
}

pub(super) fn balances(io: &mut impl HomeIo, f: &Frame) -> Result<[i64; 2]> {
    Ok([
        balance(io, f, Resource::Gold)?,
        balance(io, f, Resource::Elixir)?,
    ])
}

pub(super) fn home(f: &Frame) -> bool {
    let hud = [0.82, 0., 1., 0.34];
    build(f).is_some()
        && (find(f, asset!("home-dark"), hud).is_some()
            || (find(f, asset!("hud-gold"), hud).is_some()
                && find(f, asset!("hud-elixir"), hud).is_some()))
}

// Home Village storage fills from the icon on the right toward the left.
// Sample the solid strips above and below the number, using each icon as the
// anchor so window chrome and HUD scale move both ends together.
pub(super) fn storage_bar(f: &Frame, resource: Resource) -> Result<u8> {
    let png = match resource {
        Resource::Gold => asset!("hud-gold").as_slice(),
        Resource::Elixir => asset!("hud-elixir").as_slice(),
    };
    let hit = find(f, png, [0.53, 0., 1., 0.30])
        .ok_or_else(|| anyhow!("{} storage bar is missing", resource.name()))?;
    let mut samples = [false; 100];
    let mut recognizable = 0;
    for (n, sample) in samples.iter_mut().enumerate() {
        let x = hit.center[0] + (-5.78 + (n as f64 + 0.5) * 5.29 / 100.) * hit.size[0];
        let mut color = 0;
        let mut empty = 0;
        let mut lightest = 0;
        let mut darkest = 255;
        for dy in [-0.26, -0.22, 0.24, 0.28] {
            let px = (x * f.width as f64) as usize;
            let py = ((hit.center[1] + dy * hit.size[1]) * f.height as f64) as usize;
            ensure!(
                px < f.width && py < f.height,
                "Storage bar outside the captured window"
            );
            let at = (py * f.width + px) * 3;
            let [b, g, r] = [f.bgr[at], f.bgr[at + 1], f.bgr[at + 2]];
            let luminance = (u16::from(r) + 2 * u16::from(g) + u16::from(b)) / 4;
            lightest = lightest.max(luminance);
            darkest = darkest.min(luminance);
            let filled = if resource == Resource::Gold {
                r > 142 && g > 95 && g.saturating_sub(b) > 50 && r >= g
            } else {
                r > 110 && b.saturating_sub(g) > 40 && r.saturating_sub(g) > 48
            };
            color += usize::from(filled);
            empty += usize::from(r.max(g).max(b) - r.min(g).min(b) < 35 && (35..195).contains(&r));
        }
        *sample = color >= 2;
        // Scenery shows through the empty bar. Its upper highlight and lower
        // shadow remain visible even when the background is blue or green.
        recognizable += usize::from(*sample || empty >= 2 || lightest - darkest >= 20);
    }
    // Fit a single transition from empty to filled. Isolated terrain colors
    // and price glyphs should not move the measured boundary.
    let mut errors = samples.iter().filter(|&&on| !on).count() as i32;
    let (mut best, mut boundary) = (errors, 0);
    for (i, &on) in samples.iter().enumerate() {
        errors += if on { 1 } else { -1 };
        if errors < best {
            best = errors;
            boundary = i + 1;
        }
    }
    ensure!(
        recognizable >= 90 && best <= 10,
        "Could not read the {} storage fill",
        resource.name()
    );
    Ok((100 - boundary) as u8)
}

#[cfg(test)]
pub(super) fn storage_fill(f: &Frame) -> Result<[u8; 2]> {
    Ok([
        storage_bar(f, Resource::Gold)?,
        storage_bar(f, Resource::Elixir)?,
    ])
}

#[derive(Clone, Copy)]
pub(super) struct List {
    pub body: Rect,
    row_height: f64,
}
impl List {
    pub fn locate(f: &Frame) -> Result<Self> {
        let h = header(f).ok_or_else(|| anyhow!("Buildings & Heroes list header is missing"))?;
        let [x, y] = h.center;
        let [w, height] = h.size;
        // Bounds come from the list header so HUD shifts, window chrome and
        // changes between windowed and borderless modes track the active panel.
        Ok(Self {
            body: [
                (x - w * 1.06).max(0.),
                y + height * 1.25,
                (x + w * 1.02).min(1.),
                (y + height * 28.9).min(0.92),
            ],
            row_height: height * 2.63,
        })
    }

    pub fn rows(&self, f: &Frame) -> Vec<Hit> {
        let [left, top, right, bottom] = self.body;
        let width = right - left;
        // Only the start of a row title can be "Wall". Farther right, the
        // "Ward" in "Grand Warden" can match this small label.
        let mut regions = vec![[left + width * 0.13, top, left + width * 0.31, bottom]];
        let mut rows = Vec::new();
        while let Some(roi) = regions.pop() {
            if let Some(h) = find(f, asset!("wall-label"), roi) {
                let [_, y] = h.center;
                let gap = h.size[1] * 0.67;
                if y - gap > roi[1] + gap {
                    regions.push([roi[0], roi[1], roi[2], y - gap]);
                }
                if y + gap < roi[3] - gap {
                    regions.push([roi[0], y + gap, roi[2], roi[3]]);
                }
                if y + self.row_height * 0.49 < bottom {
                    rows.push(h);
                }
            }
        }
        rows.sort_by(|a, b| a.center[1].total_cmp(&b.center[1]));
        rows
    }

    pub fn cost(&self, io: &mut impl HomeIo, f: &Frame, row: &Hit) -> Result<i64> {
        let [left, _, right, _] = self.body;
        let y = row.center[1];
        let badge_region = [
            left + (right - left) * 0.86,
            y,
            right,
            y + self.row_height * 0.65,
        ];
        let badge = [
            (Resource::Gold, asset!("row-gold").as_slice()),
            (Resource::Elixir, asset!("row-elixir").as_slice()),
        ]
        .into_iter()
        .find_map(|(resource, icon)| {
            vision::find(f, icon, badge_region, 0.81).filter(|h| {
                currency(
                    f,
                    h.center[0],
                    h.center[1],
                    h.size[0] * 0.17,
                    h.size[1] * 0.17,
                ) == Some(resource)
            })
        })
        .ok_or_else(|| anyhow!("Wall row has no recognized gold or elixir price"))?;
        let [x, y] = badge.center;
        let [w, h] = badge.size;
        let mut price = f.crop(bounds(
            f,
            [
                left + (right - left) * 0.48,
                y - h * 0.48,
                x - w * 0.52,
                y + h * 0.45,
            ],
        ))?;
        normalize_red_price(&mut price);
        let cost = read_digits(io, &price)?;
        ensure!(cost > 0, "zero wall price is ambiguous");
        Ok(cost)
    }

    pub fn section(&self, f: &Frame) -> bool {
        find(f, asset!("section"), self.body).is_some()
            || find(f, asset!("suggested-upgrades"), self.body).is_some()
    }
    pub fn empty_tail(&self, f: &Frame) -> bool {
        let [left, _, right, bottom] = self.body;
        let roi = [
            left + (right - left) * 0.12,
            bottom - self.row_height * 0.75,
            right - (right - left) * 0.09,
            bottom - self.row_height * 0.12,
        ];
        let [x0, y0, x1, y1] = bounds(f, roi);
        let mut count = 0;
        let mut dark_panel = 0;
        for y in (y0..y1).step_by(4) {
            for x in (x0..x1).step_by(4) {
                let i = (y as usize * f.width + x as usize) * 3;
                let [b, g, r] = [f.bgr[i], f.bgr[i + 1], f.bgr[i + 2]];
                // Empty space between and below the solid brown entry cards.
                dark_panel += usize::from(
                    (35..=82).contains(&b)
                        && (48..=93).contains(&g)
                        && (65..=116).contains(&r)
                        && r > g
                        && g > b,
                );
                count += 1;
            }
        }
        count > 20 && dark_panel * 100 > count * 98
    }
    pub fn stamp(&self, f: &Frame) -> Vec<[u8; 3]> {
        let [x0, y0, x1, y1] = bounds(f, self.body);
        let mut samples = Vec::with_capacity(48 * 96);
        for y in 0..96 {
            for x in 0..48 {
                let ix = x0 + ((2 * x + 1) * (x1 - x0)) / 96;
                let iy = y0 + ((2 * y + 1) * (y1 - y0)) / 192;
                let i = (iy as usize * f.width + ix as usize) * 3;
                samples.push([f.bgr[i], f.bgr[i + 1], f.bgr[i + 2]]);
            }
        }
        samples
    }
    // One bit per sampled column records the white type in each list row.
    // A vertical translation with matching strokes proves the pages overlap,
    // even when the village animates or a scrollbar moves outside the text.
    fn text_rows(&self, f: &Frame) -> Vec<u64> {
        let [left, top, right, bottom] = self.body;
        let width = right - left;
        // Building names stay fixed while construction timers tick and prices animate.
        let [x0, y0, x1, y1] = bounds(f, [left + width * 0.16, top, left + width * 0.67, bottom]);
        (y0..y1)
            .map(|y| {
                let mut bits = 0u64;
                for x in 0..64 {
                    let px = x0 + ((x1 - x0) * (x * 2 + 1)) / 128;
                    let i = (y as usize * f.width + px as usize) * 3;
                    if f.bgr[i..i + 3].iter().all(|c| *c > 210) {
                        bits |= 1 << x;
                    }
                }
                bits
            })
            .collect()
    }
    pub fn overlaps(&self, first: &Frame, next: &Frame, down: bool) -> bool {
        if first.width != next.width || first.height != next.height {
            return false;
        }
        let mut a = self.text_rows(first);
        let mut b = self.text_rows(next);
        if !down {
            std::mem::swap(&mut a, &mut b);
        }
        let min_rows = (self.row_height * first.height as f64 * 0.72).ceil() as usize;
        (1..a.len().saturating_sub(min_rows)).any(|shift| {
            let mut different = 0;
            let mut strokes = 0;
            for (&x, &y) in a[shift..].iter().zip(&b).step_by(3) {
                different += (x ^ y).count_ones();
                strokes += (x | y).count_ones();
            }
            strokes >= 30 && different * 100 < strokes * 26
        })
    }
    pub fn scroll(&self, io: &mut impl HomeIo, down: bool, distance: f64) -> Result<()> {
        let [left, top, right, bottom] = self.body;
        let x = left + (right - left) * 0.89;
        let middle = (top + bottom) * 0.5;
        let offset = (bottom - top) * distance * if down { 0.5 } else { -0.5 };
        io.drag(
            [x, middle + offset],
            [x, middle - offset],
            std::time::Duration::from_millis(165),
        )
    }
}

// Either currency can display red numerals for an unaffordable price.
fn normalize_red_price(crop: &mut Frame) {
    fn red([b, g, r]: [u8; 3]) -> bool {
        r > 155 && r.saturating_sub(g) > 70 && r.saturating_sub(b) > 70
    }
    let pixels = crop.bgr.as_chunks::<3>().0;
    let red_count = pixels.iter().filter(|&&p| red(p)).count();
    let white_count = pixels.iter().filter(|p| p.iter().all(|&c| c > 213)).count();
    if red_count > white_count.max(8) {
        for p in crop.bgr.as_chunks_mut::<3>().0 {
            let shade = if red(*p) { 255 } else { 0 };
            *p = [shade; 3];
        }
    }
}

pub(super) fn same(a: &[[u8; 3]], b: &[[u8; 3]]) -> bool {
    let changed = a
        .iter()
        .zip(b)
        .filter(|(p, q)| (0..3).any(|i| p[i].abs_diff(q[i]) > 18))
        .count();
    changed * 100 < a.len() * 2
}

// Cost badges are sampled inside their circular interiors. A ring or gem has
// neither the gold nor the elixir chroma profile.
fn currency(f: &Frame, x: f64, y: f64, rx: f64, ry: f64) -> Option<Resource> {
    let [x0, y0, x1, y1] = bounds(f, [x - rx, y - ry, x + rx, y + ry]);
    let (mut gold, mut elixir, mut total) = (0, 0, 0);
    for yy in y0..y1 {
        for xx in x0..x1 {
            let i = (yy as usize * f.width + xx as usize) * 3;
            let (b, g, r) = (
                u16::from(f.bgr[i]),
                u16::from(f.bgr[i + 1]),
                u16::from(f.bgr[i + 2]),
            );
            gold += u32::from(r > 175 && g > 110 && b + 55 < g && g + 65 >= r);
            elixir += u32::from(r > 135 && b > 130 && r > g + 48 && b > g + 43);
            total += 1;
        }
    }
    if total < 4 {
        return None;
    }
    if gold * 10 > total * 6 {
        Some(Resource::Gold)
    } else if elixir * 10 > total * 6 {
        Some(Resource::Elixir)
    } else {
        None
    }
}

// A few pixels of template alignment or HUD scaling can put the nominal
// sample on the shaded rim. Look for an agreed color inside the same badge.
fn hammer_currency(f: &Frame, h: Hit) -> Option<Resource> {
    let [x, y] = h.center;
    let [w, height] = h.size;
    let mut votes = [0; 2];
    for dx in [0.60, 0.64, 0.68] {
        for dy in [0.70, 0.75, 0.80] {
            if let Some(r) = currency(f, x + dx * w, y - dy * height, w * 0.045, height * 0.05) {
                votes[r as usize] += 1;
            }
        }
    }
    match votes {
        [gold, 0] if gold >= 2 => Some(Resource::Gold),
        [0, elixir] if elixir >= 2 => Some(Resource::Elixir),
        _ => None,
    }
}

pub(super) fn offers(f: &Frame) -> Result<Vec<(Resource, Point)>> {
    ensure!(selected(f), "single Wall level heading is missing");
    let mut region = [0.05, 0.72, 0.9, 1.];
    let mut options = Vec::new();
    // Search either side of the best-matching hammer. The two tiles may
    // have identical artwork and their order changes with screen layout.
    let Some(first) = find(f, asset!("hammer"), region) else {
        return Ok(options);
    };
    let mut hits = Vec::new();
    let cut = first.center[0];
    let half = first.size[0] * 0.55;
    let full = region;
    region[2] = cut - half;
    if region[2] > region[0]
        && let Some(h) = find(f, asset!("hammer"), region)
    {
        hits.push(h);
    }
    region = [cut + half, full[1], full[2], full[3]];
    if region[2] > region[0]
        && let Some(h) = find(f, asset!("hammer"), region)
    {
        hits.push(h);
    }
    hits.push(first);
    for h in hits {
        if let Some(r) = hammer_currency(f, h) {
            // The action bar animates and may show only the trailing price digits.
            // This tile opens a dialog; confirm() verifies the full price and currency.
            options.push((r, h.center));
        }
    }
    Ok(options)
}

pub(super) fn confirm(
    io: &mut impl HomeIo,
    f: &Frame,
    expected: Resource,
    cost: i64,
) -> Result<Point> {
    ensure!(dialog(f), "Upgrade Wall dialog title is missing");
    let h = find(f, asset!("confirm"), [0.40, 0.58, 0.91, 0.95])
        .ok_or_else(|| anyhow!("green Confirm button is missing"))?;
    let [x, y] = h.center;
    let [w, height] = h.size;
    ensure!(
        currency(f, x + w * 0.82, y + height * 2.02, w * 0.065, height * 0.22) == Some(expected),
        "wall confirmation currency changed"
    );
    let mut price = f.crop(bounds(
        f,
        [
            x - w * 1.00,
            y + height * 1.34,
            x + w * 0.52,
            y + height * 2.58,
        ],
    ))?;
    normalize_red_price(&mut price);
    let displayed = read_digits(io, &price)?;
    ensure!(
        displayed == cost,
        "wall confirmation price {displayed} differs from selected price {cost}"
    );
    Ok(h.center)
}
