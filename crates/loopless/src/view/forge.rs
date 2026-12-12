// Adapted from forgeronsh/minifactory, crates/minifactory-cli/src/view/forge.rs (Apache-2.0, same
// organisation): the colours and their behaviour are kept, the names of the product are not.
//! The home page's name and the forge behind it: pure functions of a size and a moment, so
//! they are tested without a terminal.

use std::sync::OnceLock;

/// One cell of the forge: the character of the ramp and the step of the theme's gradient.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForgeCell {
    pub ch: char,
    /// 0 to 9, the theme's gradient from dark to hot.
    pub step: u8,
    /// The faintest ramp character, drawn in the faint colour instead of the gradient.
    pub faint: bool,
}

/// The ramp from the hottest to the faintest.
const RAMP: [char; 5] = ['█', '▓', '▒', '░', '·'];
const RAMP_ASCII: [char; 5] = ['#', '%', '+', ':', '.'];

/// The 4x4 Bayer matrix.
const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// The lattice of the noise is 64 by 64.
const LATTICE: usize = 64;
/// The seed of the lattice. The generator is our own so no dependency is needed.
const SEED: u64 = 7;

/// The lattice of value noise, made once.
fn lattice() -> &'static [f64] {
    static CELLS: OnceLock<Vec<f64>> = OnceLock::new();
    CELLS.get_or_init(|| {
        // SplitMix64: small, and good enough for a lattice that only has to look random.
        let mut state = SEED;
        (0..LATTICE * LATTICE)
            .map(|_| {
                state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
                let mut z = state;
                z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                z ^= z >> 31;
                // The top 53 bits make a float in [0, 1).
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "53 bits fit a f64's mantissa exactly"
                )]
                let unit = (z >> 11) as f64 / (1_u64 << 53) as f64;
                unit
            })
            .collect()
    })
}

/// Smooth value noise on the wrapping lattice.
fn noise(lattice: &[f64], x: f64, y: f64) -> f64 {
    let (fx, fy) = (x.floor(), y.floor());
    // The lattice wraps: the integer part only matters modulo 64.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the coordinates are small and only their value modulo 64 is used"
    )]
    let (ix, iy) = (fx as i64, fy as i64);
    let wrap = |v: i64| usize::try_from(v.rem_euclid(LATTICE as i64)).unwrap_or(0);
    let (xi, yi) = (wrap(ix), wrap(iy));
    let (xj, yj) = (wrap(ix + 1), wrap(iy + 1));
    let (xf, yf) = (x - fx, y - fy);
    let (u, v) = (xf * xf * (3.0 - 2.0 * xf), yf * yf * (3.0 - 2.0 * yf));
    let at = |row: usize, col: usize| lattice.get(row * LATTICE + col).copied().unwrap_or(0.0);
    let top = at(yi, xi) + (at(yi, xj) - at(yi, xi)) * u;
    let bottom = at(yj, xi) + (at(yj, xj) - at(yj, xi)) * u;
    top + (bottom - top) * v
}

/// Three octaves of noise.
fn fbm(lattice: &[f64], x: f64, y: f64) -> f64 {
    noise(lattice, x, y) * 0.55
        + noise(lattice, x * 2.1 + 17.0, y * 2.1 + 9.0) * 0.3
        + noise(lattice, x * 4.3 + 31.0, y * 4.3 + 5.0) * 0.15
}

/// The gradient step of a level between 0 and 1.
fn heat(level: f64) -> u8 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0..=9 first"
    )]
    let step = (level * 10.0).clamp(0.0, 9.0) as u8;
    step
}

/// The forge for a `width` by `height` area at `moment` seconds, row by row, `None` where
/// nothing is drawn: heat pouring from the top, hottest in the two upper corners, its flow
/// turning slowly, with a faint haze below, drawn with an ordered dither.
pub fn forge(width: u16, height: u16, moment: f64, ascii: bool) -> Vec<Option<ForgeCell>> {
    let (w, h) = (usize::from(width), usize::from(height));
    let mut cells = vec![None; w * h];
    if w == 0 || h == 0 {
        return cells;
    }
    let lattice = lattice();
    let ramp = if ascii { RAMP_ASCII } else { RAMP };
    let t = moment;
    let fx = (t * 0.11).sin() * 1.8 + (t * 0.037).sin() * 3.0;
    let fy = t * 0.22 + (t * 0.093).cos() * 1.5;
    let (ax, bx) = (fx * 0.5, fy * 0.4);
    let depth = f64::from(height) * 0.62;
    let half = f64::from(width) / 2.0;
    let corners: Vec<f64> = (0..w)
        .map(|x| {
            let edge = x.min(w - 1 - x);
            0.5 + 0.8 * (1.0 - edge as f64 / half).powi(2)
        })
        .collect();
    for (y, row) in cells.chunks_mut(w).enumerate() {
        let yf = y as f64;
        let fall = (-(yf / depth).powf(1.5) * 3.0).exp();
        let (wy, ny) = (yf * 0.08 - bx, yf * 0.12 - fy);
        // The warp is low-frequency: sampled every other column and interpolated.
        let warp: Vec<f64> = (0..=w / 2 + 1)
            .map(|k| fbm(lattice, (2 * k) as f64 * 0.04 + ax, wy) * 3.2)
            .collect();
        let thresholds = BAYER.get(y & 3).copied().unwrap_or_default();
        for (x, cell) in row.iter_mut().enumerate() {
            let at = |k: usize| warp.get(k).copied().unwrap_or(0.0);
            let wx = if x & 1 == 0 {
                at(x >> 1)
            } else {
                (at(x >> 1) + at((x >> 1) + 1)) * 0.5
            };
            let n = fbm(lattice, x as f64 * 0.055 + wx + fx, ny + wx * 0.5);
            let pour = fall * corners.get(x).copied().unwrap_or(0.5) * (0.3 + 1.15 * n) - 0.17;
            let haze = 0.2 * n * n - 0.06;
            let level = pour.max(haze);
            let threshold = f64::from(thresholds.get(x & 3).copied().unwrap_or(0)) + 0.5;
            if level <= 0.0 || level < threshold / 16.0 * 0.6 {
                continue;
            }
            let index = if level > 0.92 {
                0
            } else if level > 0.72 {
                1
            } else if level > 0.5 {
                2
            } else if level > 0.3 {
                3
            } else {
                4
            };
            *cell = Some(ForgeCell {
                ch: ramp.get(index).copied().unwrap_or(' '),
                step: heat(level * 0.55),
                faint: index == 4,
            });
        }
    }
    cells
}

/// The letters of the name, five rows each, `#` for a block.
const GEO5: [(char, [&str; 5]); 5] = [
    ('L', ["#   ", "#   ", "#   ", "#   ", "####"]),
    ('O', [" ## ", "#  #", "#  #", "#  #", " ## "]),
    ('P', ["### ", "#  #", "### ", "#   ", "#   "]),
    ('E', ["####", "#   ", "### ", "#   ", "####"]),
    ('S', [" ###", "#   ", " ## ", "   #", "### "]),
];

/// The same letters in three rows of half blocks.
const HALF: [(char, [&str; 3]); 5] = [
    ('L', ["█  ", "█  ", "▀▀▀"]),
    ('O', ["▄▀▀▄", "█  █", " ▀▀ "]),
    ('P', ["█▀▀▄", "█▀▀ ", "▀   "]),
    ('E', ["█▀▀▀", "█▀▀ ", "▀▀▀▀"]),
    ('S', ["▄▀▀▀", " ▀▀▄", "▀▀▀ "]),
];

const NAME: &str = "LOOPLESS";

/// The rows of the name for a content `width`: the five-row geometric face when it fits,
/// the three-row half-block face under, the spaced letters in ASCII.
pub fn banner(width: u16, ascii: bool) -> Vec<String> {
    if ascii {
        return vec!["L O O P L E S S".to_owned()];
    }
    let large: Vec<String> = (0..5)
        .map(|row| {
            NAME.chars()
                .map(|letter| {
                    GEO5.iter()
                        .find(|(l, _)| *l == letter)
                        .and_then(|(_, rows)| rows.get(row))
                        .map(|pixels| {
                            pixels
                                .chars()
                                .map(|p| if p == '#' { "██" } else { "  " })
                                .collect::<String>()
                        })
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>()
                .join("  ")
        })
        .collect();
    if large
        .first()
        .is_some_and(|row| row.chars().count() <= usize::from(width))
    {
        return large;
    }
    (0..3)
        .map(|row| {
            NAME.chars()
                .map(|letter| {
                    HALF.iter()
                        .find(|(l, _)| *l == letter)
                        .and_then(|(_, rows)| rows.get(row))
                        .copied()
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

/// The gradient step (0 to 9) of each character of `lines` at `moment` seconds, with the
/// band of heat sweeping across from left to right once every five seconds; `None` for a
/// space.
pub fn banner_steps(lines: &[String], moment: f64) -> Vec<Vec<Option<u8>>> {
    let rows = lines.len().max(1) as f64;
    let centre = (moment * 0.3).rem_euclid(1.5) - 0.25;
    lines
        .iter()
        .enumerate()
        .map(|(r, line)| {
            let len = line.chars().count().max(1) as f64;
            line.chars()
                .enumerate()
                .map(|(i, ch)| {
                    if ch == ' ' {
                        return None;
                    }
                    let band = (-((i as f64 / len - centre) * 6.0).powi(2)).exp();
                    Some(heat(0.62 - r as f64 / rows * 0.22 + band * 0.45))
                })
                .collect()
        })
        .collect()
}
