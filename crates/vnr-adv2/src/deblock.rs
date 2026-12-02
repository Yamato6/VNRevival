//! Block-edge smoothing for the movies (the "Smooth movie blocks"
//! setting).
//!
//! Pure Mail's movies are Indeo 5: luma in 8 × 8 blocks inside 16 × 16
//! macroblocks, chroma at a quarter of the width and height in 4 × 4
//! blocks, every frame intra (see `FORMATS.md` in the `indeo` crate).
//! The coarse quantisation leaves small steps along the block edges,
//! seen in flat areas and gradients (skin, sky, walls).
//!
//! The filter follows the idea of H.264's in-loop filter, but only on
//! the picture shown: the decoder's own frames are left as they are. At
//! each block edge, a step small enough to be an artefact (and with flat
//! samples on both sides) is spread over the samples next to it; larger
//! steps are taken as real edges and kept. Macroblock edges, where the
//! steps are largest, get the stronger smoothing in flat areas.

use indeo::Frame;

/// Limits of one plane's filter.
#[derive(Debug, Clone, Copy)]
struct Strength {
    /// Largest step across the edge that is smoothed.
    alpha: i32,
    /// Largest step between neighbours on one side (flatness).
    beta: i32,
    /// Largest change to a sample.
    tc: i32,
}

const LUMA: Strength = Strength {
    alpha: 24,
    beta: 6,
    tc: 4,
};

const CHROMA: Strength = Strength {
    alpha: 12,
    beta: 4,
    tc: 2,
};

/// Smooths the block edges of `frame` in place.
pub fn deblock(frame: &mut Frame) {
    let (w, h) = (frame.width, frame.height);
    let (cw, ch) = (frame.chroma_width(), frame.chroma_height());
    plane(&mut frame.y, w, h, 8, 16, LUMA, true);
    plane(&mut frame.u, cw, ch, 4, 4, CHROMA, false);
    plane(&mut frame.v, cw, ch, 4, 4, CHROMA, false);
}

/// Filters the vertical edges, then the horizontal ones, every `block`
/// samples; edges every `macroblock` samples are filtered strongly.
fn plane(
    px: &mut [u8],
    width: usize,
    height: usize,
    block: usize,
    macroblock: usize,
    strength: Strength,
    luma: bool,
) {
    if px.len() < width * height {
        return;
    }
    for x in (block..width.saturating_sub(2)).step_by(block) {
        let strong = luma && x % macroblock == 0;
        for y in 0..height {
            edge(px, y * width + x, 1, strength, strong, luma);
        }
    }
    for y in (block..height.saturating_sub(2)).step_by(block) {
        let strong = luma && y % macroblock == 0;
        for x in 0..width {
            edge(px, y * width + x, width, strength, strong, luma);
        }
    }
}

/// One position of an edge: `q0` is `px[at]`, `p0` the sample before it
/// (`step` apart), three samples on each side.
fn edge(px: &mut [u8], at: usize, step: usize, s: Strength, strong: bool, luma: bool) {
    let get = |k: isize| i32::from(px[(at as isize + k * step as isize) as usize]);
    let (p2, p1, p0) = (get(-3), get(-2), get(-1));
    let (q0, q1, q2) = (get(0), get(1), get(2));
    if (p0 - q0).abs() >= s.alpha || (p1 - p0).abs() >= s.beta || (q1 - q0).abs() >= s.beta {
        return;
    }
    let mut set = |k: isize, v: i32| {
        px[(at as isize + k * step as isize) as usize] = v.clamp(0, 255) as u8;
    };
    let flat_p = (p2 - p0).abs() < s.beta;
    let flat_q = (q2 - q0).abs() < s.beta;
    if strong && (p0 - q0).abs() < (s.alpha >> 2) + 2 {
        if flat_p {
            set(-1, (p2 + 2 * p1 + 2 * p0 + 2 * q0 + q1 + 4) >> 3);
            set(-2, (p2 + p1 + p0 + q0 + 2) >> 2);
        } else {
            set(-1, (2 * p1 + p0 + q1 + 2) >> 2);
        }
        if flat_q {
            set(0, (p1 + 2 * p0 + 2 * q0 + 2 * q1 + q2 + 4) >> 3);
            set(1, (p0 + q0 + q1 + q2 + 2) >> 2);
        } else {
            set(0, (2 * q1 + q0 + p1 + 2) >> 2);
        }
        return;
    }
    let delta = ((4 * (q0 - p0) + (p1 - q1) + 4) >> 3).clamp(-s.tc, s.tc);
    set(-1, p0 + delta);
    set(0, q0 - delta);
    if luma {
        let tc1 = s.tc / 2;
        let average = (p0 + q0 + 1) >> 1;
        if flat_p {
            set(-2, p1 + ((p2 + average - 2 * p1) >> 1).clamp(-tc1, tc1));
        }
        if flat_q {
            set(1, q1 + ((q2 + average - 2 * q1) >> 1).clamp(-tc1, tc1));
        }
    }
}

/// Mean step across the edges of a plane over the mean step between
/// neighbours elsewhere: about 1 without block edges.
#[cfg(test)]
pub(crate) fn blockiness(px: &[u8], width: usize, height: usize, block: usize) -> f64 {
    let (mut edge, mut edges, mut inner, mut inners) = (0u64, 0u64, 0u64, 0u64);
    for y in 0..height {
        for x in 1..width {
            let d = u64::from(px[y * width + x].abs_diff(px[y * width + x - 1]));
            if x % block == 0 {
                edge += d;
                edges += 1;
            } else {
                inner += d;
                inners += 1;
            }
        }
    }
    (edge as f64 / edges as f64) / (inner as f64 / inners as f64).max(1e-9)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame_from(width: usize, height: usize, luma: impl Fn(usize, usize) -> u8) -> Frame {
        let mut frame = Frame {
            width,
            height,
            y: vec![0; width * height],
            u: Vec::new(),
            v: Vec::new(),
        };
        let chroma = frame.chroma_width() * frame.chroma_height();
        frame.u = vec![128; chroma];
        frame.v = vec![128; chroma];
        for y in 0..height {
            for x in 0..width {
                frame.y[y * width + x] = luma(x, y);
            }
        }
        frame
    }

    #[test]
    fn smooths_small_steps_at_block_edges() {
        // A gradient coded as flat 8 × 8 blocks: steps of 4 every 8.
        let mut frame = frame_from(64, 32, |x, _| 100 + (x / 8 * 4) as u8);
        let before = blockiness(&frame.y, 64, 32, 8);
        deblock(&mut frame);
        let after = blockiness(&frame.y, 64, 32, 8);
        assert!(after < before / 2.0, "{before} -> {after}");
        // Still a gradient, from left to right.
        let row = &frame.y[..64];
        assert!(row.windows(2).all(|w| w[1] >= w[0]), "{row:?}");
    }

    #[test]
    fn keeps_real_edges_and_detail() {
        // A sharp edge on a block edge.
        let mut frame = frame_from(32, 16, |x, _| if x < 16 { 30 } else { 220 });
        let original = frame.clone();
        deblock(&mut frame);
        assert_eq!(frame, original);
        // Texture (steps larger than the flatness limit) is left alone.
        let mut frame = frame_from(32, 16, |x, y| if (x + y) % 2 == 0 { 90 } else { 120 });
        let original = frame.clone();
        deblock(&mut frame);
        assert_eq!(frame, original);
    }
}
