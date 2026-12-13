use crate::imaging::{self, Frame};
use anyhow::{Context, Result};

#[derive(Debug)]
pub(crate) struct OpponentMismatch;

impl std::fmt::Display for OpponentMismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Opponent name changed or became unreadable after loot qualification")
    }
}

impl std::error::Error for OpponentMismatch {}

const WIDTH: usize = 500;
// The clan name starts immediately below this band on smaller HUD layouts.
const HEIGHT: usize = 35;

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

#[derive(Clone, Copy)]
enum Ink {
    Text { floor: u8, chroma: u8, outline: u8 },
    Symbols(u8),
}

impl Ink {
    fn text(floor: u8) -> Self {
        Self::Text {
            floor,
            chroma: 36,
            outline: 91,
        }
    }

    fn mark(self, [b, g, r]: [u8; 3], near: impl Fn(i32, i32) -> Option<[u8; 3]>) -> u8 {
        let low = b.min(g).min(r);
        let high = b.max(g).max(r);
        const AXES: [(i32, i32); 4] = [(1, 0), (0, 1), (1, 1), (1, -1)];
        match self {
            Self::Text {
                floor,
                chroma,
                outline,
            } => u8::from(
                low > floor
                    && high - low < chroma
                    && AXES.iter().any(|&(dx, dy)| {
                        [near(dx, dy), near(-dx, -dy)]
                            .into_iter()
                            .flatten()
                            .any(|p| p.into_iter().all(|c| c < outline))
                    }),
            ),
            Self::Symbols(floor) => {
                if low <= floor || u16::from(low) * 3 < u16::from(high) * 2 {
                    return 0;
                }
                // Emoji can have light strokes on a flat colored field. Use
                // the field on both sides of the stroke to retain its hue.
                for (dx, dy) in AXES {
                    let (Some(a), Some(b)) = (near(dx, dy), near(-dx, -dy)) else {
                        continue;
                    };
                    if (0..3).any(|i| a[i].abs_diff(b[i]) > high / 5) {
                        continue;
                    }
                    let field = std::array::from_fn(|i| a[i].midpoint(b[i]));
                    let [b, g, r] = field;
                    let darkest = b.min(g).min(r);
                    let brightest = b.max(g).max(r);
                    if brightest - darkest > brightest / 3 && low.saturating_sub(darkest) > high / 4
                    {
                        return 1 + (imaging::hsv(field)[0] + 15) % 180 / 30;
                    }
                }
                0
            }
        }
    }

    fn dimmed(self) -> [Self; 3] {
        match self {
            Self::Symbols(_) => [120, 90, 72].map(Self::Symbols),
            Self::Text { floor, .. } => {
                let scale = f64::from(floor) / 211.;
                [(150, 30, 72), (120, 28, 65), (96, 26, 56)].map(|(ink, chroma, outline)| {
                    Self::Text {
                        floor: (f64::from(ink) * scale).round().clamp(72., 170.) as u8,
                        chroma,
                        outline,
                    }
                })
            }
        }
    }
}

struct NameMask {
    mask: Vec<u8>,
    count: usize,
    last_column: usize,
}

impl NameMask {
    fn read(frame: &Frame, banner: Banner, ink: Ink) -> Option<Self> {
        let mut mask = vec![0; WIDTH * HEIGHT];
        let mut count = 0;
        let mut blank = 0;
        let mut last_column = 0;
        let (first_row, radius) = match ink {
            Ink::Text { .. } => (0, (banner.pitch * 4.).floor()),
            Ink::Symbols(_) => (4, (banner.pitch * 5.).round()),
        };
        let radius = radius.max(1.) as i32;
        let pixel = |x: i32, y: i32| {
            if x < 0 || x >= frame.width as i32 || y < 0 || y >= frame.height as i32 {
                return None;
            }
            let i = (y as usize * frame.width + x as usize) * 3;
            Some([frame.bgr[i], frame.bgr[i + 1], frame.bgr[i + 2]])
        };
        for col in 0..WIDTH {
            let x = (banner.left + col as f64 * banner.pitch).round() as i32;
            let mut marked = false;
            for row in first_row..HEIGHT {
                let y = (banner.top + row as f64 * banner.pitch).round() as i32;
                let mark = ink.mark(pixel(x, y)?, |dx, dy| {
                    pixel(x + dx * radius, y + dy * radius)
                });
                if mark != 0 {
                    mask[row * WIDTH + col] = mark;
                    count += 1;
                    marked = true;
                }
            }
            if marked {
                last_column = col;
                blank = 0;
            } else {
                blank += 1;
            }
            if blank >= 22 && (count > 0 || matches!(ink, Ink::Symbols(_))) {
                break;
            }
        }
        (count >= 40).then_some(Self {
            mask,
            count,
            last_column,
        })
    }

    // A brighter background can push more antialiased edge pixels over the
    // gray-text threshold. Check the full name and its brighter strokes at
    // their original coordinates before attributing the extra ink to scenery.
    fn matches_brighter_text(&self, full: &Self, core: &Self) -> bool {
        if full.count <= self.count || self.last_column.abs_diff(full.last_column) > 2 {
            return false;
        }
        let shared = |other: &Self| {
            self.mask
                .iter()
                .zip(&other.mask)
                .filter(|(a, b)| **a != 0 && a == b)
                .count()
        };
        shared(full) * 100 >= self.count * 90
            && shared(core) * 100 >= self.count.max(core.count) * 80
    }

    fn matches(&self, other: &Self, percent: usize) -> bool {
        let required = self.count.max(other.count) * percent;
        for dy in -4_i32..=4 {
            for dx in -3_i32..=3 {
                let mut shared = 0;
                for (i, &ink) in self.mask.iter().enumerate() {
                    if ink == 0 {
                        continue;
                    }
                    let x = (i % WIDTH) as i32 + dx;
                    let y = (i / WIDTH) as i32 + dy;
                    if (0..WIDTH as i32).contains(&x)
                        && (0..HEIGHT as i32).contains(&y)
                        && other.mask[y as usize * WIDTH + x as usize] == ink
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
    name: NameMask,
    ink: Ink,
}

impl Opponent {
    pub(super) fn read(frame: &Frame) -> Result<Self> {
        let banner = Banner::locate(frame)
            .context("Could not locate the opponent name above available loot")?;
        // Thin Unicode glyphs can be entirely antialiased gray. Keep the
        // same threshold for every subsequent comparison with this opponent.
        let (ink, name) = [
            (Ink::text(211), 160),
            (Ink::text(175), 40),
            (Ink::Symbols(150), 40),
        ]
        .into_iter()
        .find_map(|(ink, minimum)| {
            NameMask::read(frame, banner, ink)
                .filter(|name| name.count >= minimum)
                .map(|name| (ink, name))
        })
        .context("The qualifying opponent's name was unreadable")?;
        Ok(Self { banner, name, ink })
    }

    pub(super) fn verify(&self, frame: &Frame) -> Result<()> {
        let matches = |banner| {
            let percent = match self.ink {
                Ink::Text { .. } => 72,
                Ink::Symbols(_) => 84,
            };
            let agrees = |ink| {
                NameMask::read(frame, banner, ink)
                    .is_some_and(|other| self.name.matches(&other, percent))
            };
            if let Some(full) = NameMask::read(frame, banner, self.ink) {
                if self.name.matches(&full, percent) {
                    return true;
                }
                if let Ink::Text { floor, .. } = self.ink
                    && floor < 211
                    && let Some(core) =
                        NameMask::read(frame, banner, Ink::text(floor.midpoint(211)))
                    && self.name.matches_brighter_text(&full, &core)
                {
                    return true;
                }
            }
            self.ink.dimmed().into_iter().any(agrees)
        };
        // The same anchor normally survives camera movement. A window resize
        // can relocate the entire HUD; reacquire it from the resource icons.
        if matches(self.banner) || Banner::locate(frame).is_some_and(matches) {
            Ok(())
        } else {
            Err(OpponentMismatch.into())
        }
    }
}
