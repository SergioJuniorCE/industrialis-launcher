//! Operation, breach and spread energy functions from the ff.bio Hex Field.
use gpui::Point;
use industrialis_core::launcher_settings::{HexSettings, SpreadCurve};

/// Seconds the covered field holds before a looping spread restarts.
const SPREAD_HOLD: f32 = 1.6;

/// Covered share of the field after the curve, from 0 to 1.
pub(super) fn spread_progress(seconds: f32, settings: &HexSettings) -> f32 {
    // Reduced motion holds a half-spread frame so the workspace stays readable.
    if settings.reduce_motion {
        return 0.5;
    }
    let duration = f32::from(settings.spread_seconds.max(1));
    let elapsed = if settings.spread_loop {
        seconds % (duration + SPREAD_HOLD)
    } else {
        seconds
    };
    let t = (elapsed / duration).min(1.);
    match settings.spread_curve {
        SpreadCurve::Linear => t,
        SpreadCurve::Exponential => (2f32.powf(6. * t) - 1.) / 63.,
        SpreadCurve::Logistic => {
            let s = |t: f32| 1. / (1. + (-10. * (t - 0.5)).exp());
            (s(t) - s(0.)) / (s(1.) - s(0.))
        }
        SpreadCurve::EaseOut => 1. - (1. - t).powi(3),
    }
}

pub(super) fn breach(cell: Point<f32>, time: f32, strength: f32) -> f32 {
    let (x, y) = (cell.x, cell.y);
    let sway = 0.018 * (time * 1.4).sin();
    let warp = 0.032 * (x * 14. + time * 1.8).sin() * (y * 12. - time * 1.3).cos();
    let scale = 0.68 + strength * 0.56;
    let lobe = |cx, cy, sx, sy, radius| {
        let dx: f32 = (x - cx) * sx;
        1. - (dx.hypot((y - cy) * sy) + warp) / (radius * scale)
    };
    let main = lobe(
        0.43 + sway,
        0.48 + 0.015 * (time * 1.1).cos(),
        1.15,
        0.92,
        0.29,
    )
    .max(lobe(0.37 - sway * 0.6, 0.30, 1.35, 1.15, 0.22))
    .max(lobe(0.55 + sway * 0.5, 0.56, 1.15, 1.2, 0.22));
    let satellite = 1. - (x - 0.77).hypot(y - 0.73) * 1.25 / (0.125 * scale);
    let scatter = 1. - ((x - 0.16) * 1.5).hypot((y - 0.36) * 1.1) / (0.12 * scale);
    main.max(satellite * 0.94).max(scatter * 0.38)
}

fn hash(x: i32, y: i32) -> f32 {
    let h = (x as u32)
        .wrapping_mul(374761393)
        .wrapping_add((y as u32).wrapping_mul(668265263));
    let h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    (h ^ (h >> 16)) as f32 / u32::MAX as f32
}

fn noise(x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let smooth = |t: f32| t * t * (3. - 2. * t);
    let (u, v) = (smooth(x - x.floor()), smooth(y - y.floor()));
    let row = |j| hash(i, j) * (1. - u) + hash(i + 1, j) * u;
    row(j) * (1. - v) + row(j + 1) * v
}

// The front advances by number of cells covered, not distance travelled.
// Cache the spatial noise and sorted thresholds until the aspect ratio changes.
#[derive(Default)]
pub(super) struct Spread {
    shape: (usize, usize, f32),
    thresholds: Vec<f32>,
    sorted: Vec<f32>,
    reach: f32,
}

impl Spread {
    pub(super) fn prepare(&mut self, cols: usize, rows: usize, dy: f32, progress: f32) {
        if self.shape != (cols, rows, dy) {
            self.shape = (cols, rows, dy);
            self.thresholds.clear();
            self.sorted.clear();
            for row in 0..rows {
                for col in -1..=cols as i32 {
                    let x = (col as f32 + (row % 2) as f32 * 0.5) / cols as f32;
                    let y = row as f32 * dy;
                    let distance = ((x - 0.62) * 1.2).hypot((y - 0.34) * 0.9);
                    let (u, v) = (x * 5., y * 4.);
                    let n = 0.55 * noise(u, v)
                        + 0.3 * noise(u * 2.1 + 7.3, v * 2.1 - 3.1)
                        + 0.15 * noise(u * 4.3 - 1.7, v * 4.3 + 5.9);
                    let threshold = distance * 1.35 - (n - 0.5) * 0.9;
                    self.thresholds.push(threshold);
                    if (0.0..=1.0).contains(&x) && y <= 1.0 {
                        self.sorted.push(threshold);
                    }
                }
            }
            self.sorted.sort_unstable_by(f32::total_cmp);
        }
        let index = ((0.006 + 0.994 * progress) * (self.sorted.len() - 1) as f32) as usize;
        self.reach = self.sorted[index] + 0.0001 + 0.3 * progress.powi(4);
    }

    pub(super) fn level(&self, row: usize, col: i32, time: f32, intensity: u8) -> Option<usize> {
        let threshold = self.thresholds[row * (self.shape.0 + 2) + (col + 1) as usize];
        let energy = (self.reach - threshold) * intensity as f32 / 74.;
        let flicker = (time * 9. + hash(col + 99, row as i32 + 7) * 5.) as u32 % 7 == 0;
        if energy > 0.22 && !flicker {
            Some(0)
        } else if energy > 0.08 {
            Some(1)
        } else if energy > 0. {
            Some(2)
        } else {
            None
        }
    }
}
