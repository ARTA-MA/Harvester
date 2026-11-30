// Dense wall stacks repeat one tile along both isometric axes. Test neighboring
// patches in both directions, then require many adjacent patches at the same scale.
use super::{Frame, components};

const STEP: usize = 10;
const MIN_CELLS: usize = 48;

#[derive(Default)]
struct Signals {
    sums: [i32; 3],
    squares: [i32; 3],
    products: [i32; 2],
}

impl Signals {
    fn sample(&mut self, values: [u8; 3]) {
        let values = values.map(i32::from);
        for (i, v) in values.into_iter().enumerate() {
            self.sums[i] += v;
            self.squares[i] += v * v;
        }
        self.products[0] += values[0] * values[1];
        self.products[1] += values[0] * values[2];
    }

    fn repeats(&self, n: f64) -> bool {
        let sums = self.sums.map(f64::from);
        let variance: [f64; 3] =
            std::array::from_fn(|i| n * f64::from(self.squares[i]) - sums[i] * sums[i]);
        if variance.iter().any(|v| *v < n * n * 13.0 * 13.0) {
            return false;
        }
        (0..2).all(|i| {
            let covariance = n * f64::from(self.products[i]) - sums[0] * sums[i + 1];
            covariance > 0. && covariance * covariance > 0.40 * variance[0] * variance[i + 1]
        })
    }
}

fn repeats(image: &[[u8; 2]], width: usize, x: usize, y: usize, dx: usize, dy: usize) -> bool {
    let mut signals = [Signals::default(), Signals::default()];
    // 9 x 9 samples spread over more than one tile in each direction.
    for row in (y - 12..=y + 12).step_by(3) {
        for col in (x - 12..=x + 12).step_by(3) {
            let i = row * width + col;
            let j = i + dy * width;
            let (a, b, c) = (image[i], image[j - dx], image[j + dx]);
            for k in 0..2 {
                signals[k].sample([a[k], b[k], c[k]]);
            }
        }
    }
    signals.iter().any(|s| s.repeats(81.))
}

pub(super) fn largest(f: &Frame) -> Option<(usize, [usize; 2])> {
    // The caller normalizes to 960 x 540. Exclude the HUD and scenery margins.
    let w = f.width;
    let features: Vec<_> = f
        .bgr
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[b, g, r]| {
            let luma = (u16::from(b) + 2 * u16::from(g) + u16::from(r)) / 4;
            [luma as u8, b.max(g).max(r) - b.min(g).min(r)]
        })
        .collect();
    let (cols, rows) = (81, 40);
    let mut best = None;
    for (dx, dy) in [(8, 6), (7, 5), (9, 7), (6, 4), (10, 7), (11, 8), (13, 10)] {
        let mut mask = vec![0; cols * rows];
        for row in 0..rows {
            let y = 42 + STEP * row;
            for col in 0..cols {
                let x = 80 + STEP * col;
                if !(165..=770).contains(&x) && y < 155 || x > 795 && y > 360 {
                    continue;
                }
                mask[row * cols + col] = u8::from(repeats(&features, w, x, y, dx, dy));
            }
        }
        for c in components(&mask, cols, rows) {
            if c.area >= MIN_CELLS
                && c.width >= 7
                && c.height >= 5
                && c.area * 7 >= c.width * c.height
                && best.is_none_or(|(area, _)| c.area > area)
            {
                best = Some((
                    c.area,
                    [
                        80 + STEP * c.center[0] as usize,
                        42 + STEP * c.center[1] as usize,
                    ],
                ));
            }
        }
    }
    best
}
