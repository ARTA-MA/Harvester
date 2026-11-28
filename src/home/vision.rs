use crate::imaging::Frame;
use image::{RgbaImage, imageops};
use std::{cell::RefCell, collections::HashMap};

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub center: [f64; 2],
    pub size: [f64; 2],
}

#[derive(Clone, Copy)]
struct Sample {
    offset: usize,
    color: [u8; 3],
    luma: i32,
}

struct Pattern {
    width: usize,
    height: usize,
    channel: usize,
    dark: (usize, i32),
    light: (usize, i32),
    samples: Vec<Sample>,
    energy: f64,
    sum: i32,
}

fn luma([b, g, r]: [u8; 3]) -> i32 {
    (i32::from(b) + 2 * i32::from(g) + i32::from(r)) / 4
}

impl Pattern {
    fn new(image: &RgbaImage, width: usize, height: usize, stride: usize) -> Option<Self> {
        if width < 5 || height < 5 {
            return None;
        }
        let scaled;
        let image = if image.dimensions() == (width as u32, height as u32) {
            image
        } else {
            scaled = imageops::resize(
                image,
                width as u32,
                height as u32,
                imageops::FilterType::Triangle,
            );
            &scaled
        };
        let offset = |x: usize, y: usize| (y * stride + x) * 3;
        // A light and a dark patch with stable interiors cheaply eliminate most positions.
        let mut dark = [(0, i32::MAX); 3];
        let mut light = [(0, i32::MIN); 3];
        let radius = if width.min(height) >= 25 { 2 } else { 1 };
        for y in (radius..height - radius).step_by(radius) {
            for x in (radius..width - radius).step_by(radius) {
                let pixels = [
                    (x, y),
                    (x - radius, y),
                    (x + radius, y),
                    (x, y - radius),
                    (x, y + radius),
                ]
                .map(|(px, py)| image.get_pixel(px as u32, py as u32).0);
                if pixels.iter().any(|p| p[3] < 230) {
                    continue;
                }
                for c in 0..3 {
                    let low = pixels.iter().map(|p| i32::from(p[2 - c])).min()?;
                    let high = pixels.iter().map(|p| i32::from(p[2 - c])).max()?;
                    if high < dark[c].1 {
                        dark[c] = (offset(x, y), high);
                    }
                    if low > light[c].1 {
                        light[c] = (offset(x, y), low);
                    }
                }
            }
        }
        let channel = (0..3).max_by_key(|&c| light[c].1.saturating_sub(dark[c].1))?;
        if light[channel].1.saturating_sub(dark[channel].1) < 30 {
            return None;
        }

        let mut samples = Vec::new();
        let cols = width.min(23);
        let rows = height.min(13);
        for row in 0..rows {
            for col in 0..cols {
                let x = (2 * col + 1) * width / (2 * cols);
                let y = (2 * row + 1) * height / (2 * rows);
                let [r, g, b, a] = image.get_pixel(x as u32, y as u32).0;
                if a >= 230 {
                    let color = [b, g, r];
                    samples.push(Sample {
                        offset: offset(x, y),
                        color,
                        luma: luma(color),
                    });
                }
            }
        }
        if samples.len() < 12 {
            return None;
        }
        let sum = samples.iter().map(|s| s.luma).sum::<i32>();
        let count = samples.len() as f64;
        let sq: i32 = samples.iter().map(|s| s.luma * s.luma).sum();
        let energy = f64::from(sq) - f64::from(sum).powi(2) / count;
        (energy > count * 9.).then_some(Self {
            width,
            height,
            channel,
            dark: dark[channel],
            light: light[channel],
            samples,
            energy,
            sum,
        })
    }

    fn score(&self, pixels: &[u8]) -> f64 {
        let mut sum = 0;
        let mut sq = 0;
        let mut dot = 0;
        let mut color_error = 0;
        for s in &self.samples {
            let i = s.offset;
            let color = [pixels[i], pixels[i + 1], pixels[i + 2]];
            let v = luma(color);
            sum += v;
            sq += v * v;
            dot += v * s.luma;
            color_error += (0..3)
                .map(|c| u32::from(color[c].abs_diff(s.color[c])))
                .sum::<u32>();
        }
        let count = self.samples.len() as f64;
        let variance = f64::from(sq) - f64::from(sum).powi(2) / count;
        if variance < count * 4. || f64::from(color_error) > count * 3. * 60. {
            return 0.;
        }
        (f64::from(dot) - f64::from(sum) * f64::from(self.sum) / count)
            / (self.energy * variance).sqrt()
    }

    fn locate(
        &self,
        frame: &Frame,
        [left, top, right, bottom]: [usize; 4],
        min_score: f64,
    ) -> Option<(f64, Hit)> {
        if self.width > right - left || self.height > bottom - top {
            return None;
        }
        let mut best = None;
        let mut score_needed = min_score;
        let channel = self.channel;
        let (dark, low) = self.dark;
        let (light, high) = self.light;
        let contrast = (high - low) * 2 / 5;
        // Spread the first color checks across the artwork instead of sampling neighboring letters.
        let probes: [_; 8] =
            std::array::from_fn(|k| self.samples[(k * 37 + 11) % self.samples.len()]);
        for y in top..=bottom - self.height {
            let row = &frame.bgr[(y * frame.width + left) * 3..];
            for x in 0..=right - left - self.width {
                let at = x * 3;
                let bright = i32::from(row[at + light + channel]);
                if bright < high - 74 {
                    continue;
                }
                let shade = i32::from(row[at + dark + channel]);
                if shade > low + 74 || bright - shade < contrast {
                    continue;
                }
                let candidate = &row[at..];
                let mut error = 0;
                for p in &probes {
                    error += u32::from(candidate[p.offset + channel].abs_diff(p.color[channel]));
                }
                if error > 8 * 51 {
                    continue;
                }
                let score = self.score(candidate);
                if score >= score_needed {
                    score_needed = score;
                    best = Some((
                        score,
                        Hit {
                            center: [
                                (left as f64 + x as f64 + self.width as f64 * 0.5)
                                    / frame.width as f64,
                                (y as f64 + self.height as f64 * 0.5) / frame.height as f64,
                            ],
                            size: [
                                self.width as f64 / frame.width as f64,
                                self.height as f64 / frame.height as f64,
                            ],
                        },
                    ));
                    if score > 0.9998 {
                        return best;
                    }
                }
            }
        }
        best
    }
}

struct Template {
    original: RgbaImage,
    sizes: HashMap<(usize, usize), Option<Pattern>>,
}

#[derive(Default)]
struct Cache {
    frame_size: [usize; 2],
    templates: HashMap<(usize, usize), Template>,
}

thread_local! { static CACHE: RefCell<Cache> = RefCell::new(Cache::default()); }

/// Search within normalized full-frame bounds for a template authored at 1080p.
pub fn find(frame: &Frame, png: &'static [u8], roi: [f64; 4], threshold: f64) -> Option<Hit> {
    if !roi.iter().all(|v| v.is_finite()) || !(0.0..=1.0).contains(&threshold) {
        return None;
    }
    let [l, t, r, b] = roi.map(|v| v.clamp(0., 1.));
    if l >= r || t >= b {
        return None;
    }
    let bounds = [
        (l * frame.width as f64).floor() as usize,
        (t * frame.height as f64).floor() as usize,
        (r * frame.width as f64).ceil() as usize,
        (b * frame.height as f64).ceil() as usize,
    ];
    CACHE.with_borrow_mut(|cache| {
        let frame_size = [frame.width, frame.height];
        if cache.frame_size != frame_size {
            cache.templates.clear();
            cache.frame_size = frame_size;
        }
        let key = (png.as_ptr() as usize, png.len());
        let template = match cache.templates.entry(key) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => e.insert(Template {
                original: image::load_from_memory(png).ok()?.into_rgba8(),
                sizes: HashMap::new(),
            }),
        };
        let scale = (frame.height as f64 / 1080.).min(frame.width as f64 / 1920.);
        let mut best = None;
        let mut score_needed = threshold;
        for factor in [1., 1.08, 0.96, 1.04, 0.92, 1.12, 0.98, 1.02, 0.94, 1.06] {
            let w = (f64::from(template.original.width()) * scale * factor).round() as usize;
            let h = (f64::from(template.original.height()) * scale * factor).round() as usize;
            if w > bounds[2] - bounds[0] || h > bounds[3] - bounds[1] {
                continue;
            }
            let pattern = template
                .sizes
                .entry((w, h))
                .or_insert_with(|| Pattern::new(&template.original, w, h, frame.width));
            if let Some((score, hit)) = pattern
                .as_ref()
                .and_then(|p| p.locate(frame, bounds, score_needed))
            {
                best = Some(hit);
                score_needed = score;
                if score >= 0.96 {
                    break;
                }
            }
        }
        best
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imaging::resize_area;
    use std::path::Path;

    const NEXT: &[u8] = include_bytes!("../../assets/home/attack/next.png");

    #[test]
    fn locates_next_in_an_emulator_capture_before_and_after_resizing() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/screenshots/Screenshot 2026-11-14 082937.png");
        let original = Frame::load(&path).unwrap();
        let smaller = resize_area(&original, 960, 540);
        let corner = [0.85, 0.67, 0.99, 0.85];
        for frame in [&original, &smaller] {
            let hit = find(frame, NEXT, corner, 0.84).unwrap();
            assert!((hit.center[0] - 0.945).abs() < 0.004, "{hit:?}");
            assert!((hit.center[1] - 0.748).abs() < 0.004, "{hit:?}");
            assert!((hit.size[0] - 0.056).abs() < 0.005, "{hit:?}");
            assert!(find(frame, NEXT, [0.0, 0.67, 0.13, 0.85], 0.84).is_none());
        }
    }

    #[test]
    fn rejects_flat_captures_and_invalid_search_bounds() {
        let frame = Frame::solid(960, 540, [52, 52, 52]);
        assert!(find(&frame, NEXT, [0.8, 0.67, 1., 0.85], 0.84).is_none());
        assert!(find(&frame, NEXT, [0.9, 0., 0.8, 1.], 0.84).is_none());
        assert!(find(&frame, NEXT, [0., f64::NAN, 1., 1.], 0.84).is_none());
    }
}
