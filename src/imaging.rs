use anyhow::{Context, Result, ensure};
use image::{Rgb, RgbImage};
use serde::Serialize;
use std::collections::VecDeque;
use std::path::Path;

pub type Box4 = [i32; 4];
#[derive(Clone, Debug)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub bgr: Vec<u8>,
}
impl Frame {
    pub fn new(width: usize, height: usize, bgr: Vec<u8>) -> Result<Self> {
        ensure!(
            width > 0 && height > 0 && bgr.len() == width * height * 3,
            "Invalid BGR image dimensions"
        );
        Ok(Self { width, height, bgr })
    }
    pub fn solid(width: usize, height: usize, bgr: [u8; 3]) -> Self {
        Self {
            width,
            height,
            bgr: bgr.repeat(width * height),
        }
    }
    pub fn load(path: &Path) -> Result<Self> {
        let rgb = image::open(path)
            .with_context(|| format!("Read image {}", path.display()))?
            .to_rgb8();
        let (w, h) = rgb.dimensions();
        let mut bgr = rgb.into_raw();
        for px in bgr.as_chunks_mut::<3>().0 {
            px.swap(0, 2);
        }
        Self::new(w as usize, h as usize, bgr)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        let mut rgb = RgbImage::new(self.width as u32, self.height as u32);
        for (i, p) in self.bgr.as_chunks::<3>().0.iter().enumerate() {
            rgb.put_pixel(
                (i % self.width) as u32,
                (i / self.width) as u32,
                Rgb([p[2], p[1], p[0]]),
            );
        }
        rgb.save(path)?;
        Ok(())
    }
    pub fn crop(&self, b: Box4) -> Result<Self> {
        fn index(n: i32, len: usize) -> usize {
            if n < 0 {
                (len as i64 + n as i64).max(0) as usize
            } else {
                (n as usize).min(len)
            }
        }
        let (x0, y0, x1, y1) = (
            index(b[0], self.width),
            index(b[1], self.height),
            index(b[2], self.width),
            index(b[3], self.height),
        );
        ensure!(x1 > x0 && y1 > y0, "Empty image crop {b:?}");
        let mut data = Vec::with_capacity((x1 - x0) * (y1 - y0) * 3);
        for y in y0..y1 {
            data.extend_from_slice(&self.bgr[(y * self.width + x0) * 3..(y * self.width + x1) * 3]);
        }
        Self::new(x1 - x0, y1 - y0, data)
    }
    pub fn normalize(&self) -> Self {
        if self.height == 1080 {
            self.clone()
        } else {
            resize_area(self, self.width * 1080 / self.height, 1080)
        }
    }
}

// OpenCV's 8-bit HSV converter uses fixed-point division tables at 12 bits.
pub fn hsv(bgr: [u8; 3]) -> [u8; 3] {
    let (b, g, r) = (bgr[0] as i32, bgr[1] as i32, bgr[2] as i32);
    let v = r.max(g).max(b);
    let low = r.min(g).min(b);
    let d = v - low;
    let sd = if v == 0 {
        0
    } else {
        ((255 << 12) as f64 / v as f64).round_ties_even() as i32
    };
    let hd = if d == 0 {
        0
    } else {
        ((180 << 12) as f64 / (6 * d) as f64).round_ties_even() as i32
    };
    let s = (d * sd + (1 << 11)) >> 12;
    let base = if v == r {
        g - b
    } else if v == g {
        b - r + 2 * d
    } else {
        r - g + 4 * d
    };
    let mut h = (base * hd + (1 << 11)) >> 12;
    if h < 0 {
        h += 180;
    }
    [h as u8, s as u8, v as u8]
}

#[derive(Clone, Debug, Serialize)]
pub struct Component {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
    pub area: usize,
    pub center: [f64; 2],
}
pub fn components(mask: &[u8], w: usize, h: usize) -> Vec<Component> {
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    let mut queue = VecDeque::new();
    for start in 0..w * h {
        if seen[start] || mask[start] == 0 {
            continue;
        }
        seen[start] = true;
        queue.push_back(start);
        let (mut x0, mut y0, mut x1, mut y1) = (start % w, start / w, start % w, start / w);
        let (mut area, mut sx, mut sy) = (0, 0usize, 0usize);
        while let Some(i) = queue.pop_front() {
            let (x, y) = (i % w, i / w);
            area += 1;
            sx += x;
            sy += y;
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
            for yy in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for xx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let j = yy * w + xx;
                    if !seen[j] && mask[j] != 0 {
                        seen[j] = true;
                        queue.push_back(j);
                    }
                }
            }
        }
        out.push(Component {
            x: x0,
            y: y0,
            width: x1 - x0 + 1,
            height: y1 - y0 + 1,
            area,
            center: [sx as f64 / area as f64, sy as f64 / area as f64],
        });
    }
    out
}

pub fn loot_boxes(frame: &Frame) -> Option<[Box4; 2]> {
    let (w, h) = (frame.width / 10, (frame.height as f64 * 0.35) as usize);
    let mut gold = vec![0; w * h];
    let mut elixir = vec![0; w * h];
    for y in 0..h {
        for x in 0..w {
            let i = (y * frame.width + x) * 3;
            let [hue, saturation, value] = hsv([frame.bgr[i], frame.bgr[i + 1], frame.bgr[i + 2]]);
            if value > 120 {
                gold[y * w + x] = u8::from((15..=35).contains(&hue) && saturation > 120);
                elixir[y * w + x] = u8::from((140..=170).contains(&hue) && saturation > 80);
            }
        }
    }
    let candidates = |mask: &[u8]| {
        let mut icons = components(mask, w, h);
        icons.retain(|c| {
            let ratio = c.width as f64 / c.height as f64;
            let height = c.height as f64 / frame.height as f64;
            (0.7..=1.4).contains(&ratio) && (0.015..=0.06).contains(&height)
        });
        icons.sort_unstable_by_key(|c| (std::cmp::Reverse(c.area), c.y, c.x));
        icons
    };
    let drops = candidates(&elixir);
    if drops.is_empty() {
        return None;
    }
    let coins = candidates(&gold);
    // A piece of scenery (or an animated yellow+purple scenery pair below the HUD)
    // can be larger than the elixir icon. Score every aligned (coin, drop) pair and
    // prefer the tightly column-aligned pair in the Available Loot HUD band.
    let pair = drops
        .iter()
        .flat_map(|drop| {
            let height = drop.height as f64;
            coins.iter().filter_map(move |coin| {
                let spacing = drop.y as f64 - coin.y as f64;
                let dx = coin.x.abs_diff(drop.x) as f64;
                if dx <= 0.6 * height && (0.4 * height..=2.5 * height).contains(&spacing) {
                    let in_hud = (coin.x as f64) <= frame.width as f64 * 0.06
                        && (frame.height as f64 * 0.06..=frame.height as f64 * 0.16)
                            .contains(&(coin.y as f64));
                    let tight_align = dx <= 0.25 * height;
                    let score = (
                        in_hud,
                        tight_align,
                        coin.area + drop.area,
                        std::cmp::Reverse(coin.y),
                        std::cmp::Reverse(coin.x),
                    );
                    Some((score, [coin, drop]))
                } else {
                    None
                }
            })
        })
        .max_by_key(|(score, _)| *score)
        .map(|(_, pair)| pair)?;
    let boxes = pair.map(|c| {
        let x = ((c.x + c.width + 2) as i32).min(frame.width as i32);
        let y0 = c.y.saturating_sub(4) as i32;
        let x1 = (x + (c.height as f64 * 4.4) as i32).min(frame.width as i32);
        let y1 = (c.y + c.height + 4).min(frame.height) as i32;
        [x, y0, x1, y1]
    });
    if boxes.iter().any(|b| b[2] <= b[0] || b[3] <= b[1]) {
        return None;
    }
    Some(boxes)
}
pub fn loot_crops(frame: &Frame) -> Result<Option<([Frame; 2], [Frame; 2])>> {
    let Some(b) = loot_boxes(frame) else {
        return Ok(None);
    };
    let narrow_boxes = b.map(|mut b| {
        b[2] = (b[0] + ((b[2] - b[0]) as f64 * 3.6 / 4.4) as i32).min(frame.width as i32);
        b
    });
    if narrow_boxes.iter().any(|b| b[2] <= b[0] || b[3] <= b[1]) {
        return Ok(None);
    }
    let wide = [frame.crop(b[0])?, frame.crop(b[1])?];
    Ok(Some((
        wide,
        [frame.crop(narrow_boxes[0])?, frame.crop(narrow_boxes[1])?],
    )))
}

pub fn color_mask(crop: &Frame, kind: &str) -> Frame {
    let target = if kind == "gold" {
        [204i32, 251, 255]
    } else {
        [253, 232, 255]
    };
    let (w, h) = (crop.width, crop.height);
    let mask: Vec<u8> = crop
        .bgr
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| {
            let d = (0..3)
                .map(|i| (p[i] as i32 - target[i]).pow(2))
                .sum::<i32>();
            if d < 900 { 255 } else { 0 }
        })
        .collect();
    let mut dil = vec![0; w * h];
    let mut close = vec![0; w * h];
    for y in 0..h {
        for x in 0..w {
            for yy in y.saturating_sub(1)..=y {
                for xx in x.saturating_sub(1)..=x {
                    dil[y * w + x] = dil[y * w + x].max(mask[yy * w + xx]);
                }
            }
        }
    }
    for y in 0..h {
        for x in 0..w {
            let mut v = 255;
            for yy in y.saturating_sub(1)..=y {
                for xx in x.saturating_sub(1)..=x {
                    v = v.min(dil[yy * w + xx]);
                }
            }
            close[y * w + x] = v;
        }
    }
    Frame {
        width: w,
        height: h,
        bgr: close.into_iter().flat_map(|v| [255 - v; 3]).collect(),
    }
}
fn grayscale(f: &Frame) -> Vec<u8> {
    f.bgr
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| {
            ((p[0] as u32 * 3735 + p[1] as u32 * 19235 + p[2] as u32 * 9798 + 16384) >> 15) as u8
        })
        .collect()
}
pub fn otsu(frame: &Frame) -> Frame {
    let g = grayscale(frame);
    let mut hist = [0usize; 256];
    for &v in &g {
        hist[v as usize] += 1;
    }
    let total = g.len() as f64;
    let sum: f64 = hist
        .iter()
        .enumerate()
        .map(|(i, &n)| i as f64 * n as f64)
        .sum();
    let (mut wb, mut sb, mut best, mut threshold) = (0.0, 0.0, 0.0, 0u8);
    for (t, &n) in hist.iter().enumerate() {
        wb += n as f64;
        sb += t as f64 * n as f64;
        let wf = total - wb;
        if wb == 0.0 || wf == 0.0 {
            continue;
        }
        let d = sb / wb - (sum - sb) / wf;
        let var = wb * wf * d * d;
        if var > best {
            best = var;
            threshold = t as u8;
        }
    }
    Frame {
        width: frame.width,
        height: frame.height,
        bgr: g
            .into_iter()
            .flat_map(|v| [if v > threshold { 255 } else { 0 }; 3])
            .collect(),
    }
}

pub fn resize_area(f: &Frame, w: usize, h: usize) -> Frame {
    if w == f.width && h == f.height {
        return f.clone();
    }
    if f.width == w * 2 && f.height == h * 2 {
        let mut out = Frame::solid(w, h, [0; 3]);
        for y in 0..h {
            for x in 0..w {
                for c in 0..3 {
                    let a = f.bgr[((y * 2) * f.width + x * 2) * 3 + c] as u16;
                    let b = f.bgr[((y * 2) * f.width + x * 2 + 1) * 3 + c] as u16;
                    let d = f.bgr[((y * 2 + 1) * f.width + x * 2) * 3 + c] as u16;
                    let e = f.bgr[((y * 2 + 1) * f.width + x * 2 + 1) * 3 + c] as u16;
                    out.bgr[(y * w + x) * 3 + c] = ((a + b + d + e + 2) >> 2) as u8;
                }
            }
        }
        return out;
    }
    let mut out = Frame::solid(w, h, [0; 3]);
    let pixels = f.bgr.as_chunks::<3>().0;
    if w > f.width || h > f.height {
        // OpenCV's area mode expands with a two-tap Q11 interpolator. Its vertical
        // pass drops low bits of each product separately before rounding to bytes.
        let xs = area_linear_axis(f.width, w);
        let ys = area_linear_axis(f.height, h);
        for (dest, &(y, [v0, v1])) in out.bgr.chunks_exact_mut(w * 3).zip(&ys) {
            let top = &pixels[y * f.width..][..f.width];
            let below = (y + 1).min(f.height - 1);
            let bottom = &pixels[below * f.width..][..f.width];
            for (pixel, &(x, [u0, u1])) in dest.as_chunks_mut::<3>().0.iter_mut().zip(&xs) {
                let next = (x + 1).min(f.width - 1);
                *pixel = std::array::from_fn(|c| {
                    let a = (u32::from(top[x][c]) * u0 + u32::from(top[next][c]) * u1) >> 4;
                    let b = (u32::from(bottom[x][c]) * u0 + u32::from(bottom[next][c]) * u1) >> 4;
                    ((((a * v0) >> 16) + ((b * v1) >> 16) + 2) >> 2) as u8
                });
            }
        }
    } else if f.width.is_multiple_of(w) && f.height.is_multiple_of(h) {
        let (sx, sy) = (f.width / w, f.height / h);
        let weight = 1.0 / (sx * sy) as f32;
        for (y, dest) in out.bgr.chunks_exact_mut(w * 3).enumerate() {
            for (x, pixel) in dest.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let mut sum = [0_u64; 3];
                for yy in y * sy..(y + 1) * sy {
                    let start = yy * f.width + x * sx;
                    for p in &pixels[start..start + sx] {
                        for c in 0..3 {
                            sum[c] += u64::from(p[c]);
                        }
                    }
                }
                *pixel = sum.map(|v| (v as f32 * weight).round_ties_even() as u8);
            }
        }
    } else {
        // Fractional reductions average horizontal coverage into float32 rows,
        // then average those rows vertically. Rounding earlier changes color masks.
        let xs = area_coverage(f.width, w);
        let ys = area_coverage(f.height, h);
        let mut horizontal = vec![[0.0_f32; 3]; f.height * w];
        for (src, dest) in pixels
            .chunks_exact(f.width)
            .zip(horizontal.chunks_exact_mut(w))
        {
            for (pixel, taps) in dest.iter_mut().zip(&xs) {
                for &(x, weight) in taps {
                    for c in 0..3 {
                        pixel[c] += f32::from(src[x][c]) * weight;
                    }
                }
            }
        }
        for (dest, taps) in out.bgr.chunks_exact_mut(w * 3).zip(&ys) {
            for (x, pixel) in dest.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let mut sum = [0.0_f32; 3];
                for &(y, weight) in taps {
                    let p = horizontal[y * w + x];
                    for c in 0..3 {
                        sum[c] += p[c] * weight;
                    }
                }
                *pixel = sum.map(|v| v.round_ties_even() as u8);
            }
        }
    }
    out
}

fn area_linear_axis(src: usize, dst: usize) -> Vec<(usize, [u32; 2])> {
    let expansion = dst as f64 / src as f64;
    let step = 1.0 / expansion;
    (0..dst)
        .map(|d| {
            let i = (d as f64 * step).floor() as usize;
            let distance = ((d + 1) as f64 - (i + 1) as f64 * expansion) as f32;
            let fraction = distance.max(0.0).fract();
            (
                i.min(src - 1),
                [1.0 - fraction, fraction].map(|v| (2048.0 * v).round_ties_even() as u32),
            )
        })
        .collect()
}

fn area_coverage(src: usize, dst: usize) -> Vec<Vec<(usize, f32)>> {
    let step = 1.0 / (dst as f64 / src as f64);
    (0..dst)
        .map(|d| {
            let start = d as f64 * step;
            let end = start + step;
            let width = step.min(src as f64 - start);
            (start.floor() as usize..(end.ceil() as usize).min(src))
                .filter_map(|i| {
                    let overlap = end.min((i + 1) as f64) - start.max(i as f64);
                    (overlap > 1.0e-3).then_some((i, (overlap / width) as f32))
                })
                .collect()
        })
        .collect()
}
fn cubic_weights(t: f32) -> [f32; 4] {
    let a = -0.75;
    let c0 = ((a * (t + 1.0) - 5.0 * a) * (t + 1.0) + 8.0 * a) * (t + 1.0) - 4.0 * a;
    let c1 = ((a + 2.0) * t - (a + 3.0)) * t * t + 1.0;
    let u = 1.0 - t;
    let c2 = ((a + 2.0) * u - (a + 3.0)) * u * u + 1.0;
    [c0, c1, c2, 1.0 - c0 - c1 - c2]
}
pub fn resize_cubic(f: &Frame, w: usize, h: usize) -> Frame {
    if f.width >= 4 && f.height >= 4 {
        return resize_cubic_float(f, w, h);
    }
    resize_cubic_fixed(f, w, h)
}
struct CubicTaps {
    indices: [usize; 4],
    weights: [f32; 4],
    interior: bool,
}

fn cubic_axis(src: usize, dst: usize) -> Vec<CubicTaps> {
    (0..dst)
        .map(|d| {
            let position = (d as f64 + 0.5) * src as f64 / dst as f64 - 0.5;
            let base = position.floor();
            // The reference evaluates the kernel at a float32 distance from the first tap.
            let distance = (position - base) as f32 + 1.0;
            let t = f64::from(distance) - 1.0;
            let u = 1.0 - t;
            let indices = [-1, 0, 1, 2].map(|i| base as i32 + i);
            CubicTaps {
                indices: indices.map(|i| i.clamp(0, src as i32 - 1) as usize),
                weights: [
                    -0.75 * t * u * u,
                    1.0 + t * t * (1.25 * t - 2.25),
                    1.0 + u * u * (1.25 * u - 2.25),
                    -0.75 * t * t * u,
                ]
                .map(|weight| weight as f32),
                interior: indices[0] >= 0 && indices[3] < src as i32,
            }
        })
        .collect()
}

// The optimized OpenCV reference uses distinct float32 reductions for complete
// 4x4 neighborhoods and replicated borders. The order matters at half-integer bytes.
fn resize_cubic_float(f: &Frame, w: usize, h: usize) -> Frame {
    #[cfg(target_arch = "x86_64")]
    if std::arch::is_x86_feature_detected!("fma") {
        #[target_feature(enable = "fma")]
        unsafe fn with_fma(f: &Frame, w: usize, h: usize) -> Frame {
            resize_cubic_float_impl(f, w, h)
        }
        // SAFETY: FMA support was checked above. The baseline also rounds each FMA once.
        return unsafe { with_fma(f, w, h) };
    }
    resize_cubic_float_impl(f, w, h)
}

#[inline(always)]
fn resize_cubic_float_impl(f: &Frame, w: usize, h: usize) -> Frame {
    let xs = cubic_axis(f.width, w);
    let ys = cubic_axis(f.height, h);
    let pixels = f.bgr.as_chunks::<3>().0;
    let mut horizontal = vec![[0.0_f32; 3]; f.height * w];
    for (row, dest) in pixels
        .chunks_exact(f.width)
        .zip(horizontal.chunks_exact_mut(w))
    {
        for (x, tap) in xs.iter().enumerate() {
            if tap.interior {
                let [p0, p1, p2, p3] = tap.indices.map(|i| row[i]);
                let [a, b, c, d] = tap.weights;
                dest[x] = std::array::from_fn(|ch| {
                    (p0[ch] as f32).mul_add(a, p3[ch] as f32 * d)
                        + (p1[ch] as f32).mul_add(b, p2[ch] as f32 * c)
                });
            }
        }
    }

    let mut out = Frame::solid(w, h, [0; 3]);
    for (row, yt) in out.bgr.chunks_exact_mut(w * 3).zip(&ys) {
        for (x, (dest, xt)) in row.as_chunks_mut::<3>().0.iter_mut().zip(&xs).enumerate() {
            let [a, b, c, d] = yt.weights;
            let value: [f32; 3] = if yt.interior && xt.interior {
                let [p0, p1, p2, p3] = yt.indices.map(|y| horizontal[y * w + x]);
                std::array::from_fn(|ch| {
                    p0[ch].mul_add(a, p1[ch] * b) + p2[ch].mul_add(c, p3[ch] * d)
                })
            } else {
                let [wx0, wx1, wx2, wx3] = xt.weights;
                let [p0, p1, p2, p3] = std::array::from_fn::<_, 4, _>(|j| {
                    let start = yt.indices[j] * f.width;
                    let [v0, v1, v2, v3] = xt.indices.map(|i| pixels[start + i]);
                    std::array::from_fn::<_, 3, _>(|ch| {
                        let left = if j == 0 || j == 3 {
                            (v1[ch] as f32).mul_add(wx1, v0[ch] as f32 * wx0)
                        } else {
                            (v0[ch] as f32).mul_add(wx0, v1[ch] as f32 * wx1)
                        };
                        (v3[ch] as f32).mul_add(wx3, (v2[ch] as f32).mul_add(wx2, left))
                    })
                });
                std::array::from_fn(|ch| (p0[ch] * a + p2[ch] * c) + (p1[ch] * b + p3[ch] * d))
            };
            *dest = value.map(|v| v.round_ties_even().clamp(0.0, 255.0) as u8);
        }
    }
    out
}
fn resize_cubic_fixed(f: &Frame, w: usize, h: usize) -> Frame {
    let mut out = Frame::solid(w, h, [0; 3]);
    let axis = |src: usize, dst: usize| -> Vec<(i32, [i32; 4])> {
        (0..dst)
            .map(|d| {
                let pos = ((d as f64 + 0.5) * src as f64 / dst as f64 - 0.5) as f32;
                let p = pos.floor();
                (
                    p as i32,
                    cubic_weights(pos - p).map(|v| (v * 2048.0).round_ties_even() as i32),
                )
            })
            .collect()
    };
    let xs = axis(f.width, w);
    let ys = axis(f.height, h);
    for (y, (iy, wy)) in ys.iter().enumerate() {
        for (x, (ix, wx)) in xs.iter().enumerate() {
            for c in 0..3 {
                let mut rows = [0i32; 4];
                for (j, row) in rows.iter_mut().enumerate() {
                    let yy = (iy + j as i32 - 1).clamp(0, f.height as i32 - 1) as usize;
                    for (i, &wi) in wx.iter().enumerate() {
                        let xx = (ix + i as i32 - 1).clamp(0, f.width as i32 - 1) as usize;
                        *row += f.bgr[(yy * f.width + xx) * 3 + c] as i32 * wi;
                    }
                }
                let value = if x * 3 + c < (w * 3 / 16) * 16 {
                    // The 16-channel vector blocks round float vertical products; the scalar tail uses Q22.
                    let p = std::array::from_fn::<_, 4, _>(|j| {
                        rows[j] as f32 * (wy[j] as f32 / 4_194_304.0)
                    });
                    (p[0] + (p[1] + (p[2] + p[3])))
                        .round_ties_even()
                        .clamp(0.0, 255.0) as u8
                } else {
                    let sum: i64 = rows
                        .iter()
                        .zip(wy)
                        .map(|(&row, &weight)| row as i64 * weight as i64)
                        .sum();
                    ((sum + (1 << 21)) >> 22).clamp(0, 255) as u8
                };
                out.bgr[(y * w + x) * 3 + c] = value;
            }
        }
    }
    out
}
pub fn prep(crop: &Frame, binarize: bool) -> Vec<f32> {
    let f = if binarize { otsu(crop) } else { crop.clone() };
    let rw = (48.0 * f.width as f64 / f.height as f64)
        .ceil()
        .clamp(8.0, 320.0) as usize;
    let r = resize_cubic(&f, rw, 48);
    let mut tensor = vec![0.0; 3 * 48 * 320];
    for y in 0..48 {
        for x in 0..rw {
            for c in 0..3 {
                tensor[c * 48 * 320 + y * 320 + x] =
                    (r.bgr[(y * rw + x) * 3 + c] as f32 / 255.0 - 0.5) / 0.5;
            }
        }
    }
    tensor
}

mod wall_grid;

#[derive(Clone, Debug, Serialize)]
pub struct ProgressScores {
    pub cluster: f64,
    pub blobs: usize,
    pub group: usize,
    pub aligned: usize,
    pub wall_grid: Option<(usize, [usize; 2])>,
}
impl ProgressScores {
    pub fn hit(&self) -> bool {
        self.wall_grid.is_some() || self.collector_layout()
    }
    fn collector_layout(&self) -> bool {
        self.aligned >= 5 && self.aligned * 5 >= self.group * 4 && self.cluster >= 0.75
    }
    pub fn consistent_with(&self, other: &Self) -> bool {
        if let (Some((_, a)), Some((_, b))) = (self.wall_grid, other.wall_grid)
            && (0..2).all(|i| a[i].abs_diff(b[i]) <= 65)
        {
            return true;
        }
        self.collector_layout()
            && other.collector_layout()
            && self.aligned.abs_diff(other.aligned) <= 1
    }
    pub fn reason(&self) -> String {
        if self.wall_grid.is_some() {
            "densely packed walls repeating in both directions".into()
        } else if self.collector_layout() {
            format!(
                "{} of {} similar domes in a repeating layout",
                self.aligned, self.blobs
            )
        } else {
            format!(
                "cluster={:.2} group={}/{}",
                self.cluster, self.group, self.blobs
            )
        }
    }
}
pub fn progress_scores(frame: &Frame) -> ProgressScores {
    let f = resize_area(frame, 960, 540);
    let mut mask = vec![0; 960 * 540];
    for y in 0..540 {
        for x in 0..960 {
            if y < 165 && x < 170 || y < 180 && x >= 750 || y >= 450 || y >= 370 && x >= 800 {
                continue;
            }
            let i = (y * 960 + x) * 3;
            let [h, s, v] = hsv([f.bgr[i], f.bgr[i + 1], f.bgr[i + 2]]);
            if (140..=170).contains(&h) && s > 80 && v > 120 {
                mask[y * 960 + x] = 255;
            }
        }
    }
    let domes: Vec<_> = components(&mask, 960, 540)
        .into_iter()
        .filter(|c| {
            (50..=1000).contains(&c.area)
                && (0.65..=1.9).contains(&(c.width as f64 / c.height as f64))
                && c.area * 100 >= c.width * c.height * 44
        })
        .collect();
    let mut best = ProgressScores {
        cluster: 0.,
        blobs: domes.len(),
        group: 0,
        aligned: 0,
        wall_grid: None,
    };
    for center in &domes {
        let nearby: Vec<_> = domes
            .iter()
            .filter(|b| {
                let d = [
                    b.center[0] - center.center[0],
                    b.center[1] - center.center[1],
                ];
                let ratio = |a: usize, b: usize| a.min(b) as f64 / a.max(b) as f64;
                d[0] * d[0] + d[1] * d[1] < 90. * 90.
                    && ratio(center.area, b.area) >= 0.65
                    && ratio(center.width, b.width) >= 0.72
                    && ratio(center.height, b.height) >= 0.72
            })
            .collect();
        let share = nearby.len() as f64 / domes.len() as f64;
        let mut aligned = 0;
        if nearby.len() >= 5 && share >= 0.75 {
            for other in &nearby {
                let dx = other.center[0] - center.center[0];
                let dy = other.center[1] - center.center[1];
                let spacing = dx.hypot(dy);
                if !(center.width.max(center.height) as f64..=58.).contains(&spacing) {
                    continue;
                }
                // A row or grid repeats one displacement across several distinct buildings.
                let tolerance = (spacing * 0.13).clamp(1.8, 4.5);
                let mut support = vec![false; nearby.len()];
                let mut pairs = 0;
                for (i, a) in nearby.iter().enumerate() {
                    if let Some(j) = nearby.iter().position(|b| {
                        (b.center[0] - a.center[0] - dx).hypot(b.center[1] - a.center[1] - dy)
                            <= tolerance
                    }) {
                        support[i] = true;
                        support[j] = true;
                        pairs += 1;
                    }
                }
                if pairs >= 3 {
                    aligned = aligned.max(support.into_iter().filter(|&v| v).count());
                }
            }
        }
        if (aligned, nearby.len()) > (best.aligned, best.group) {
            best.group = nearby.len();
            best.cluster = share;
            best.aligned = aligned;
        }
    }
    if !best.collector_layout() {
        best.wall_grid = wall_grid::largest(&f);
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hue_primaries() {
        assert_eq!(hsv([0, 0, 255]), [0, 255, 255]);
        assert_eq!(hsv([0, 255, 0]), [60, 255, 255]);
        assert_eq!(hsv([255, 0, 0]), [120, 255, 255]);
    }
    #[test]
    fn empty_panel() {
        assert!(loot_boxes(&Frame::solid(1920, 1080, [0; 3])).is_none());
    }
    #[test]
    fn pairs_the_loot_icons_over_larger_purple_stadium_scenery() {
        let crop = Frame::load(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/home/attack/stadium-loot.png"),
        )
        .unwrap();
        let mut frame = Frame::solid(1920, 1080, [0; 3]);
        for (y, row) in crop.bgr.chunks_exact(crop.width * 3).enumerate() {
            let i = ((105 + y) * frame.width + 32) * 3;
            frame.bgr[i..i + row.len()].copy_from_slice(row);
        }
        assert_eq!(
            loot_boxes(&frame),
            Some([[78, 109, 245, 155], [76, 158, 247, 205]])
        );
        for y in 110..153 {
            frame.bgr[(y * frame.width + 36) * 3..(y * frame.width + 80) * 3].fill(0);
        }
        assert!(loot_boxes(&frame).is_none());
    }
    #[test]
    fn prefers_hud_loot_pair_over_larger_scenery_pair_below() {
        let mut frame = Frame::solid(1920, 1080, [0; 3]);
        // Real HUD gold+elixir icons at (40, 113) and (41, 162)
        for y in 113..149 {
            for x in 40..74 {
                let i = (y * frame.width + x) * 3;
                frame.bgr[i..i + 3].copy_from_slice(&[30, 210, 250]);
            }
        }
        for y in 162..196 {
            for x in 41..73 {
                let i = (y * frame.width + x) * 3;
                frame.bgr[i..i + 3].copy_from_slice(&[230, 40, 230]);
            }
        }
        // Larger distracting yellow+purple scenery pair lower down at y=200..290
        for y in 200..236 {
            for x in 75..111 {
                let i = (y * frame.width + x) * 3;
                frame.bgr[i..i + 3].copy_from_slice(&[30, 210, 250]);
            }
        }
        for y in 250..290 {
            for x in 62..104 {
                let i = (y * frame.width + x) * 3;
                frame.bgr[i..i + 3].copy_from_slice(&[230, 40, 230]);
            }
        }
        let boxes = loot_boxes(&frame).unwrap();
        assert_eq!(boxes[0][1], 109);
        assert_eq!(boxes[1][1], 158);
    }
    #[test]
    fn tensor_padding() {
        let t = prep(&Frame::solid(60, 30, [255; 3]), false);
        assert_eq!(t.len(), 46080);
        assert_eq!(t[95], 1.);
        assert_eq!(t[96], 0.);
    }
    #[test]
    fn area_resize_matches_opencv_at_fractional_scales() {
        let values = [
            15, 22, 123, 231, 64, 86, 9, 180, 34, 30, 77, 61, 135, 205, 199, 208,
        ];
        let frame = Frame::new(4, 4, values.into_iter().flat_map(|p| [p; 3]).collect()).unwrap();
        let cases: &[(usize, usize, &[u8])] = &[
            (3, 3, &[30, 66, 187, 51, 50, 101, 123, 165, 171]),
            (
                6,
                5,
                &[
                    15, 19, 22, 123, 177, 231, 52, 61, 70, 38, 115, 193, 49, 54, 58, 43, 82, 121,
                    59, 67, 74, 108, 103, 98, 135, 170, 205, 199, 204, 208,
                ],
            ),
        ];
        for &(w, h, expected) in cases {
            let actual = resize_area(&frame, w, h);
            assert!(
                actual
                    .bgr
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .zip(expected)
                    .all(|(p, &v)| *p == [v; 3])
            );
        }
    }
    #[test]
    fn cubic_checkerboard_half_integer_rounding() {
        let pixels = (0..20)
            .flat_map(|i| [if (i / 4 + i % 4) % 2 == 0 { 0 } else { 255 }; 3])
            .collect();
        let checker = Frame::new(4, 5, pixels).unwrap();
        let resized = resize_cubic(&checker, 39, 48);
        // OpenCV's optimized cubic filter puts this column on both sides of 127.5.
        for (y, row) in resized.bgr.as_chunks::<{ 39 * 3 }>().0.iter().enumerate() {
            let expected = if [8, 16, 18, 23, 28, 47].contains(&y) {
                127
            } else {
                128
            };
            assert_eq!(&row[19 * 3..20 * 3], &[expected; 3], "row {y}");
        }
    }
    #[test]
    fn nearby_magenta_buildings_without_a_repeated_layout_are_rejected() {
        let mut f = Frame::solid(960, 540, [0; 3]);
        for (cx, cy) in [
            (300, 230),
            (312, 251),
            (340, 237),
            (353, 261),
            (329, 282),
            (285, 267),
        ] {
            for y in cy..cy + 10 {
                for x in cx..cx + 10 {
                    let i = (y * f.width + x) * 3;
                    f.bgr[i..i + 3].copy_from_slice(&[255, 0, 255]);
                }
            }
        }
        let score = progress_scores(&f);
        assert!(score.group >= 5 && !score.hit(), "{score:?}");
    }

    #[test]
    fn packed_wall_layouts_include_mixed_wall_levels_and_overlays() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/progress");
        for i in 1..=3 {
            let frame = Frame::load(&dir.join(format!("wall-grid-{i}.png"))).unwrap();
            let score = progress_scores(&frame);
            assert!(
                score.wall_grid.is_some() && score.consistent_with(&score),
                "layout {i}: {score:?}"
            );
        }
    }

    #[test]
    fn positive_progress() {
        let mut f = Frame::solid(960, 540, [0; 3]);
        for i in 0..6 {
            for y in 230 + (i / 3) * 22..240 + (i / 3) * 22 {
                for x in 300 + (i % 3) * 22..310 + (i % 3) * 22 {
                    let p = (y * 960 + x) * 3;
                    f.bgr[p..p + 3].copy_from_slice(&[255, 0, 255]);
                }
            }
        }
        let s = progress_scores(&f);
        assert!(s.hit());
        assert_eq!(s.group, 6);
    }
}
