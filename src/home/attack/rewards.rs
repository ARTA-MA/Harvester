use super::{Frame, return_button};
use crate::home::vision;
use anyhow::Result;
use serde::Serialize;

const BASE: [&[u8]; 3] = [
    include_bytes!("../../../assets/home/attack/rewards/gold.png"),
    include_bytes!("../../../assets/home/attack/rewards/elixir.png"),
    include_bytes!("../../../assets/home/attack/rewards/dark.png"),
];
const BONUS: [&[u8]; 3] = [
    include_bytes!("../../../assets/home/attack/rewards/bonus-gold.png"),
    include_bytes!("../../../assets/home/attack/rewards/bonus-elixir.png"),
    include_bytes!("../../../assets/home/attack/rewards/bonus-dark.png"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Rewards {
    base: [i64; 3],
    bonus: Option<[i64; 3]>,
}
impl Rewards {
    pub(crate) fn total(self) -> [i64; 3] {
        let bonus = self.bonus.unwrap_or_default();
        std::array::from_fn(|i| self.base[i] + bonus[i])
    }
}

// Text ends just before the icon. Isolate contiguous groups of white digits,
// dropping unrelated scenery on the left and retaining the gaps in "465 656".
fn amount(frame: &Frame, icon: vision::Hit, bonus: bool) -> Result<Option<Frame>> {
    let width = icon.size[0] * frame.width as f64;
    let x = icon.center[0] * frame.width as f64;
    let y = icon.center[1] * frame.height as f64;
    let right = x - width * (if bonus { 0.84 } else { 0.92 });
    let ypad = width * 0.50;
    let source = frame.crop([
        (right - width * 8.).max(0.) as i32,
        (y - ypad) as i32,
        right as i32,
        (y + ypad) as i32,
    ])?;
    let mut glyphs = Frame::solid(source.width, source.height, [0; 3]);
    let mut columns = vec![0; source.width];
    for (i, &[b, g, r]) in source.bgr.as_chunks::<3>().0.iter().enumerate() {
        let low = b.min(g).min(r);
        if low > 180 && b.max(g).max(r) - low < 36 {
            glyphs.bgr[i * 3..i * 3 + 3].fill(low);
            columns[i % source.width] += 1;
        }
    }
    let ink = |i: usize| columns[i] >= (width * 0.065).max(2.) as usize;
    let Some(last) = (0..source.width).rfind(|&i| ink(i)) else {
        return Ok(None);
    };
    if source.width - 1 - last > (width * 0.9) as usize {
        return Ok(None);
    }
    let mut first = last;
    for i in (0..last).rev() {
        if ink(i) {
            first = i;
        } else if first - i > (width * 0.43) as usize {
            break;
        }
    }
    if last - first < (width * 0.11) as usize {
        return Ok(None);
    }
    let strip = glyphs.crop([first as i32, 0, last as i32 + 1, source.height as i32])?;
    let mut padded = Frame::solid(strip.width + 8, strip.height + 8, [0; 3]);
    for (y, row) in strip.bgr.chunks_exact(strip.width * 3).enumerate() {
        let at = ((y + 4) * padded.width + 4) * 3;
        padded.bgr[at..at + row.len()].copy_from_slice(row);
    }
    Ok(Some(padded))
}

pub(crate) fn read(
    frame: &Frame,
    mut number: impl FnMut(&Frame) -> Result<Option<i64>>,
) -> Result<Option<Rewards>> {
    if return_button(frame).is_none() {
        return Ok(None);
    }
    let mut rewards = Rewards {
        base: [0; 3],
        bonus: None,
    };
    for bonus in [false, true] {
        let (icons, roi) = if bonus {
            (&BONUS, [0.64, 0.42, 0.90, 0.74])
        } else {
            (&BASE, [0.41, 0.36, 0.61, 0.68])
        };
        let hits = icons.map(|icon| vision::find(frame, icon, roi, 0.84));
        if bonus && hits.iter().all(Option::is_none) {
            let label = include_bytes!("../../../assets/home/attack/rewards/bonus-label.png");
            if vision::find(frame, label, [0.61, 0.34, 0.91, 0.62], 0.84).is_some() {
                return Ok(None);
            }
            continue;
        }
        let [Some(gold), Some(elixir), dark] = hits else {
            return Ok(None);
        };
        let spacing = elixir.center[1] - gold.center[1];
        if !(0.025..0.11).contains(&spacing) || (gold.center[0] - elixir.center[0]).abs() > 0.012 {
            return Ok(None);
        }
        let mut values = [0; 3];
        for (i, hit) in [Some(gold), Some(elixir), dark].into_iter().enumerate() {
            let Some(hit) = hit else {
                // Dark elixir can be absent at lower Town Hall levels. A third
                // number in the expected row means the icon is merely unreadable.
                let mut expected = elixir;
                expected.center[1] += spacing;
                if amount(frame, expected, bonus)?.is_some() {
                    return Ok(None);
                }
                continue;
            };
            if (hit.center[0] - gold.center[0]).abs() > 0.012
                || (hit.center[1] - gold.center[1] - i as f64 * spacing).abs() > 0.015
            {
                return Ok(None);
            }
            let Some(crop) = amount(frame, hit, bonus)? else {
                return Ok(None);
            };
            let Some(value) = number(&crop)?.filter(|n| (0..=99_999_999).contains(n)) else {
                return Ok(None);
            };
            values[i] = value;
        }
        if bonus {
            rewards.bonus = Some(values);
        } else {
            rewards.base = values;
        }
    }
    Ok(Some(rewards))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        imaging::resize_area,
        ocr::{Backend, OcrEngine},
    };
    #[test]
    fn reads_the_result_and_bonus_without_scanned_opponent_loot_or_storage() -> Result<()> {
        let mut ocr = OcrEngine::new(Backend::Cpu)?;
        let original = Frame::load(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/home/attack/result-rewards.png"),
        )?;
        let read_screen =
            |ocr: &mut OcrEngine, f: &Frame| read(f, |crop| ocr.read_verified_number(crop));
        for frame in [&original, &resize_area(&original, 1280, 720).normalize()] {
            let reward = read_screen(&mut ocr, frame)?.unwrap();
            assert_eq!(reward.base, [465656, 771722, 7555]);
            assert_eq!(reward.bonus, Some([288000, 288000, 2160]));
            assert_eq!(reward.total(), [753656, 1059722, 9715]);
        }
        let mut f = original.clone();
        let clear = |f: &mut Frame, left, top, right, bottom| {
            for y in top..bottom {
                f.bgr[(y * f.width + left) * 3..(y * f.width + right) * 3].fill(0);
            }
        };
        clear(&mut f, 1505, 518, 1565, 685);
        assert!(read_screen(&mut ocr, &f)?.is_none());
        clear(&mut f, 1265, 360, 1630, 730);
        assert_eq!(read_screen(&mut ocr, &f)?.unwrap().bonus, None);
        clear(&mut f, 740, 463, 1008, 526);
        assert!(read_screen(&mut ocr, &f)?.is_none());
        Ok(())
    }
}
