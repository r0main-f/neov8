//! Images and a resampler that puts one image pixel on one screen pixel. Cutting a piece out of a picture and
//! resampling it gives exactly the pixels the whole picture has there, so pieces can be laid over it without a seam.

use std::sync::atomic::{AtomicBool, Ordering};

/// RGBA, colour multiplied with alpha.
#[derive(Clone, PartialEq, Debug)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[u8; 4]>,
}

/// From output to input: output pixel (x, y) covers the input from `at + (x, y) * step`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Map {
    pub at: (f64, f64),
    pub step: (f64, f64),
}

/// Half the width of the filter, in input pixels when enlarging.
const LOBES: f64 = 3.0;

fn lanczos(x: f64) -> f64 {
    if x.abs() < 1e-9 { return 1.0; }
    if x.abs() >= LOBES { return 0.0; }
    let p = std::f64::consts::PI * x;
    LOBES * p.sin() * (p / LOBES).sin() / (p * p)
}

/// Reach of the filter in input pixels.
pub fn reach(step: f64) -> f64 { LOBES * step.max(1.0) }

/// For every output pixel: the first input pixel and the weights from there on. Input pixels outside `from..to` count
/// as the nearest one inside.
fn weights(at: f64, step: f64, n: usize, from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    let (scale, reach) = (step.max(1.0), reach(step));
    (0..n).map(|i| {
        let c = at + (i as f64 + 0.5) * step;
        let (a, b) = ((c - reach - 0.5).ceil() as i64, (c + reach - 0.5).floor() as i64);
        let inside = |k: i64| k.clamp(from as i64, to as i64 - 1) as usize;
        let first = inside(a);
        let mut w = vec![0.0f64; inside(b) - first + 1];
        for k in a..=b { w[inside(k) - first] += lanczos((k as f64 + 0.5 - c) / scale); }
        let sum: f64 = w.iter().sum();
        (first, w.iter().map(|v| (v / sum) as f32).collect())
    }).collect()
}

/// A piece of `src` at another scale; only pixels inside `clip` (x, y, w, h) are used. `None` when stopped.
pub fn resample(src: &Image, clip: [usize; 4], map: Map, (w, h): (usize, usize), stop: &AtomicBool) -> Option<Image> {
    let xs = weights(map.at.0, map.step.0, w, clip[0], clip[0] + clip[2]);
    let ys = weights(map.at.1, map.step.1, h, clip[1], clip[1] + clip[3]);
    let mut px = vec![[0u8; 4]; w * h];
    if w == 0 || h == 0 { return Some(Image { w, h, px }); }
    // rows narrowed to the output width, kept while the rows below still need them
    let threads = if w * h < 1 << 18 { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get().min(4)) };
    let band = h.div_ceil(threads);
    std::thread::scope(|s| {
        for (out, ys) in px.chunks_mut(band * w).zip(ys.chunks(band)) {
            let xs = &xs;
            let mut work = move || {
                let mut rows: std::collections::VecDeque<(usize, Vec<[f32; 4]>)> = Default::default();
                let mut sum = vec![[0f32; 4]; w];
                for (line, (first, wy)) in out.chunks_mut(w).zip(ys) {
                    if stop.load(Ordering::Relaxed) { return; }
                    while rows.front().is_some_and(|r| r.0 < *first) { rows.pop_front(); }
                    for y in rows.back().map_or(*first, |r| r.0 + 1)..first + wy.len() {
                        let row = &src.px[y * src.w..(y + 1) * src.w];
                        rows.push_back((y, xs.iter().map(|(x0, wx)| {
                            let mut a = [0f32; 4];
                            for (p, k) in row[*x0..x0 + wx.len()].iter().zip(wx) {
                                for c in 0..4 { a[c] += p[c] as f32 * k; }
                            }
                            a
                        }).collect()));
                    }
                    sum.fill([0.0; 4]);
                    for ((_, row), k) in rows.iter().zip(wy) {
                        for (s, p) in sum.iter_mut().zip(row) { for c in 0..4 { s[c] += p[c] * k; } }
                    }
                    for (o, s) in line.iter_mut().zip(&sum) {
                        // the filter overshoots at edges: colour must not exceed alpha
                        let a = (s[3] + 0.5).clamp(0.0, 255.0);
                        *o = [(s[0] + 0.5).clamp(0.0, a) as u8, (s[1] + 0.5).clamp(0.0, a) as u8, (s[2] + 0.5).clamp(0.0, a) as u8, a as u8];
                    }
                }
            };
            if threads == 1 { work() } else { s.spawn(work); }
        }
    });
    (!stop.load(Ordering::Relaxed)).then_some(Image { w, h, px })
}

/// Decode a WebP file.
pub fn decode(data: &[u8]) -> Result<Image, image_webp::DecodingError> {
    let mut d = image_webp::WebPDecoder::new(std::io::Cursor::new(data))?;
    let (w, h) = d.dimensions();
    let (w, h) = (w as usize, h as usize);
    let mut buf = vec![0; d.output_buffer_size().ok_or(image_webp::DecodingError::ImageTooLarge)?];
    d.read_image(&mut buf)?;
    let px = if d.has_alpha() {
        buf.as_chunks::<4>().0.iter().map(|p| {
            let m = |c: u8| ((c as u32 * p[3] as u32 + 127) / 255) as u8;
            [m(p[0]), m(p[1]), m(p[2]), p[3]]
        }).collect()
    } else {
        buf.as_chunks::<3>().0.iter().map(|p| [p[0], p[1], p[2], 255]).collect()
    };
    Ok(Image { w, h, px })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(w: usize, h: usize) -> Image {
        let mut s = 1u32;
        let mut next = || { s = s.wrapping_mul(1664525).wrapping_add(1013904223); (s >> 24) as u8 };
        Image { w, h, px: (0..w * h).map(|_| [next(), next(), next(), 255]).collect() }
    }

    fn all(i: &Image) -> [usize; 4] { [0, 0, i.w, i.h] }
    fn run(src: &Image, clip: [usize; 4], map: Map, out: (usize, usize)) -> Image { resample(src, clip, map, out, &AtomicBool::new(false)).unwrap() }

    #[test]
    fn same_size_is_untouched() {
        let i = noise(40, 30);
        assert_eq!(run(&i, all(&i), Map { at: (0.0, 0.0), step: (1.0, 1.0) }, (40, 30)), i);
    }

    #[test]
    fn a_plain_area_stays_plain() {
        let i = Image { w: 64, h: 48, px: vec![[200, 90, 10, 255]; 64 * 48] };
        for (w, h) in [(64, 48), (50, 37), (17, 13), (90, 70)] {
            let map = Map { at: (0.0, 0.0), step: (64.0 / w as f64, 48.0 / h as f64) };
            assert!(run(&i, all(&i), map, (w, h)).px.iter().all(|p| *p == [200, 90, 10, 255]), "{w} x {h}");
        }
    }

    #[test]
    fn a_piece_has_the_pixels_of_the_whole() {
        let i = noise(300, 200);
        let (w, h) = (241, 161);
        let step = (300.0 / w as f64, 200.0 / h as f64);
        let whole = run(&i, all(&i), Map { at: (0.0, 0.0), step }, (w, h));
        // a cut-out of the input, far enough around the piece for the filter
        let cut = [80, 60, 100, 90];
        let (x, y, pw, ph) = (69, 53, 70, 62);
        let at = (x as f64 * step.0 - 80.0, y as f64 * step.1 - 60.0);
        let small = Image { w: 100, h: 90, px: (0..90).flat_map(|r| i.px[(cut[1] + r) * 300 + cut[0]..][..100].to_vec()).collect() };
        let piece = run(&small, all(&small), Map { at, step }, (pw, ph));
        for r in 0..ph { assert_eq!(piece.px[r * pw..][..pw], whole.px[(y + r) * w + x..][..pw], "row {r}"); }
    }

    #[test]
    fn neighbours_in_an_atlas_do_not_bleed() {
        let mut i = Image { w: 40, h: 20, px: vec![[255, 0, 0, 255]; 800] };
        for y in 0..20 { for x in 20..40 { i.px[y * 40 + x] = [0, 255, 0, 255]; } }
        let o = run(&i, [20, 0, 20, 20], Map { at: (20.0, 0.0), step: (1.7, 1.7) }, (11, 11));
        assert!(o.px.iter().all(|p| *p == [0, 255, 0, 255]));
    }

    #[test]
    fn colour_never_exceeds_alpha() {
        let mut i = noise(60, 60);
        for (k, p) in i.px.iter_mut().enumerate() { if k % 7 < 3 { *p = [0; 4]; } }
        let o = run(&i, all(&i), Map { at: (0.0, 0.0), step: (1.3, 1.3) }, (46, 46));
        assert!(o.px.iter().all(|p| p[..3].iter().all(|c| *c <= p[3])));
    }

    #[test]
    fn stops_when_asked() {
        let i = noise(40, 30);
        assert!(resample(&i, all(&i), Map { at: (0.0, 0.0), step: (1.0, 1.0) }, (40, 30), &AtomicBool::new(true)).is_none());
    }
}
