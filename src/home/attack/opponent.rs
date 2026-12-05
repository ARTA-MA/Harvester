use crate::imaging::{self, Frame};
use anyhow::{Context, Result, ensure};

const WIDTH: usize = 500;
const HEIGHT: usize = 42;

#[derive(Clone, Copy)]
struct Banner {
    left: f64,
    top: f64,
    pitch: f64,
}

impl Banner {
    fn locate(frame: &Frame) -> Option<Self> {
        let [gold, _] = imaging::loot_boxes(frame)?;
        let size = f64::from(gold[3] - gold[1] - 8);
        Some(Self {
            left: f64::from(gold[0]) + 0.1 * size,
            top: f64::from(gold[1]) - 2.43 * size,
            pitch: size / 40.,
        })
    }
}

struct Letters {
    mask: Vec<bool>,
    count: usize,
}

impl Letters {
    fn read(frame: &Frame, banner: Banner, min_ink: u8) -> Option<Self> {
        let mut mask = vec![false; WIDTH * HEIGHT];
        let mut count = 0;
        let mut blank = 0;
        let radius = (banner.pitch * 4.).floor().max(1.) as i32;
        let pixel = |x: i32, y: i32| {
            if x < 0 || x >= frame.width as i32 || y < 0 || y >= frame.height as i32 {
                return None;
            }
            let i = (y as usize * frame.width + x as usize) * 3;
            Some([frame.bgr[i], frame.bgr[i + 1], frame.bgr[i + 2]])
        };
        for col in 0..WIDTH {
            let x = (banner.left + col as f64 * banner.pitch).round() as i32;
            let mut ink = false;
            for row in 0..HEIGHT {
                let y = (banner.top + row as f64 * banner.pitch).round() as i32;
                let [b, g, r] = pixel(x, y)?;
                let min = r.min(g).min(b);
                if min <= min_ink || r.max(g).max(b) - min >= 36 {
                    continue;
                }
                // Opponent names have white letters and a dark stroke. Scenery
                // and animated effects behind the transparent HUD are excluded.
                let outlined = [
                    (-1, 0),
                    (1, 0),
                    (0, -1),
                    (0, 1),
                    (-1, -1),
                    (1, -1),
                    (-1, 1),
                    (1, 1),
                ]
                .iter()
                .any(|&(dx, dy)| {
                    pixel(x + dx * radius, y + dy * radius)
                        .is_some_and(|p| p.into_iter().all(|c| c < 91))
                });
                if outlined {
                    mask[row * WIDTH + col] = true;
                    count += 1;
                    ink = true;
                }
            }
            blank = if ink { 0 } else { blank + 1 };
            if blank >= 22 && count > 0 {
                break;
            }
        }
        (count >= 40).then_some(Self { mask, count })
    }

    fn matches(&self, other: &Self) -> bool {
        let required = self.count.max(other.count) * 72;
        for dy in -2_i32..=2 {
            for dx in -2_i32..=2 {
                let mut shared = 0;
                for (i, &ink) in self.mask.iter().enumerate() {
                    if !ink {
                        continue;
                    }
                    let x = (i % WIDTH) as i32 + dx;
                    let y = (i / WIDTH) as i32 + dy;
                    if (0..WIDTH as i32).contains(&x)
                        && (0..HEIGHT as i32).contains(&y)
                        && other.mask[y as usize * WIDTH + x as usize]
                    {
                        shared += 1;
                    }
                }
                if shared * 100 >= required {
                    return true;
                }
            }
        }
        false
    }
}

pub(super) struct Opponent {
    banner: Banner,
    letters: Letters,
    min_ink: u8,
}

impl Opponent {
    pub(super) fn read(frame: &Frame) -> Result<Self> {
        let banner = Banner::locate(frame)
            .context("Could not locate the opponent name above available loot")?;
        // Thin Unicode glyphs can be entirely antialiased gray. Keep the
        // same threshold for every subsequent comparison with this opponent.
        let (min_ink, letters) = Letters::read(frame, banner, 211)
            .filter(|s| s.count >= 160)
            .map(|s| (211, s))
            .or_else(|| Letters::read(frame, banner, 175).map(|s| (175, s)))
            .context("The qualifying opponent's name was unreadable")?;
        Ok(Self {
            banner,
            letters,
            min_ink,
        })
    }

    pub(super) fn verify(&self, frame: &Frame) -> Result<()> {
        let matches = |banner| {
            Letters::read(frame, banner, self.min_ink)
                .is_some_and(|letters| self.letters.matches(&letters))
        };
        // The same anchor normally survives camera movement. A window resize
        // can relocate the entire HUD; reacquire it from the resource icons.
        ensure!(
            matches(self.banner) || Banner::locate(frame).is_some_and(matches),
            "Opponent name changed or became unreadable after loot qualification"
        );
        Ok(())
    }
}
