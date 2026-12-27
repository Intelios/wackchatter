//! Making the user's picture ready to be behind the chat: scaled to cover the window, and blurred as
//! a browser would.

use std::ops::Range;

use rune::Pixels;

/// What a softened picture is made from.
#[derive(Clone, Debug)]
pub struct Wanted {
    /// In points.
    pub window: (f32, f32),
    /// Pixels a point.
    pub scale: f32,
    pub picture: Option<Pixels>,
    /// How soft it is, in points.
    pub blur: f32,
}

impl PartialEq for Wanted {
    fn eq(&self, other: &Self) -> bool {
        let picture = |of: &Self| of.picture.as_ref().map(Pixels::signature);
        (self.window, self.scale, self.blur) == (other.window, other.scale, other.blur)
            && picture(self) == picture(other)
    }
}

/// A picture to be stretched over the window, with nothing in it when there is none.
#[derive(Debug, Default)]
pub struct Softened {
    /// Which picture it was made from. The same one is only made anew for another window or another blur.
    pub of: Option<(u64, u64)>,
    pub size: (u32, u32),
    /// Red, green, blue and how solid it is, the first three already less by the last.
    pub pixels: Vec<u8>,
}

/// The picture covers the window and this much more on every side, in points, and is then enlarged a
/// little, blur and all. A blur is thinner at its edges, and this puts them out of sight.
const MARGIN: f32 = 24.0;
const ENLARGED: f32 = 1.06;
/// Blurred over this many pixels, a picture can be stretched to fit without anybody seeing it.
const SOFT: f32 = 4.0;
/// The fewest pixels a point.
const COARSEST: f32 = 0.35;

/// Red, green and blue as they are stored, 0 to 1.
type Ink = [f32; 3];

impl Wanted {
    pub fn soften(&self) -> Softened {
        let softened =
            self.picture.as_ref().and_then(|picture| picture.with_rgba(|w, h, pixels| self.cover(w, h, pixels)));
        softened.unwrap_or_default()
    }

    /// Pixels a point worth making. A soft picture needs few, and a sharp one all the window has.
    fn detail(&self) -> f32 {
        let whole = self.scale.max(0.1);
        let finest = if self.blur <= 0.0 { whole } else { SOFT / self.blur };
        finest.clamp(COARSEST.min(whole), whole)
    }

    /// Fitted as 3.3 fits it, and blurred with nothing beyond its edges.
    fn cover(&self, w: u32, h: u32, pixels: &[u8]) -> Softened {
        let (width, height) = (self.window.0.max(1.0), self.window.1.max(1.0));
        let detail = self.detail();
        let across = ((width * detail).round() as usize).max(1);
        let down = ((height * detail).round() as usize).max(1);
        // Pixels a point, now that both are whole.
        let step = [across as f32 / width, down as f32 / height];
        let past = [width, height].map(|side| ((side + 2.0 * MARGIN) * ENLARGED - side) / 2.0);
        let past = [past[0] * step[0], past[1] * step[1]];
        let (reach_x, reach_y) = (across as f32 + 2.0 * past[0], down as f32 + 2.0 * past[1]);
        // Pixels of the picture to one of the window.
        let shrink = f32::min(w as f32 / reach_x, h as f32 / reach_y);
        let from = |size: u32, reach: f32, past: f32| (size as f32 - reach * shrink) / 2.0 + past * shrink;
        // The window is blurred with this much of what is around it.
        let sigma = step.map(|step| self.blur * ENLARGED * step);
        let margin = |sigma: f32, past: f32| (3.0 * sigma).ceil().min(past.floor()).max(0.0) as usize;
        let (mx, my) = (margin(sigma[0], past[0]), margin(sigma[1], past[1]));

        let columns = samples(across + 2 * mx, from(w, reach_x, past[0]) - mx as f32 * shrink, shrink, w as usize);
        let lines = samples(down + 2 * my, from(h, reach_y, past[1]) - my as f32 * shrink, shrink, h as usize);
        let mut soft = resample(pixels, w as usize, &columns, &lines);
        // Past the margin there is nothing, so the blur is see-through near the edges.
        let cover_x = blur_lines(&mut soft, columns.len(), sigma[0]);
        let mut turned = turn(&soft, columns.len());
        let cover_y = blur_lines(&mut turned, lines.len(), sigma[1]);
        let mut out = Vec::with_capacity(across * down * 4);
        for y in my..my + down {
            for x in mx..mx + across {
                let [r, g, b] = turned[x * lines.len() + y];
                out.extend([r, g, b, cover_x[x] * cover_y[y]].map(|channel| (channel * 255.0 + 0.5) as u8));
            }
        }
        let of = self.picture.as_ref().map(Pixels::signature);
        Softened { of, size: (across as u32, down as u32), pixels: out }
    }
}

/// For each pixel wanted: which of the picture's it is made of, and how much each counts for.
struct Samples {
    ranges: Vec<Range<usize>>,
    weights: Vec<f32>,
}

impl Samples {
    fn len(&self) -> usize {
        self.ranges.len()
    }

    fn iter(&self) -> impl Iterator<Item = (Range<usize>, &[f32])> {
        let mut at = 0;
        self.ranges.iter().map(move |range| {
            let weights = &self.weights[at..at + range.len()];
            at += range.len();
            (range.clone(), weights)
        })
    }
}

/// Near pixels count for more, over as many as are squeezed into one, or the two around the spot
/// where the picture is stretched.
fn samples(count: usize, from: f32, step: f32, size: usize) -> Samples {
    let reach = step.max(1.0);
    let (mut ranges, mut weights) = (Vec::with_capacity(count), Vec::new());
    for n in 0..count {
        let center = (from + (n as f32 + 0.5) * step).clamp(0.5, size as f32 - 0.5);
        let first = (center - reach).floor().max(0.0) as usize;
        let last = ((center + reach).ceil() as usize).min(size);
        let start = weights.len();
        weights.extend((first..last).map(|at| (1.0 - (at as f32 + 0.5 - center).abs() / reach).max(0.0)));
        let sum: f32 = weights[start..].iter().sum();
        weights[start..].iter_mut().for_each(|weight| *weight /= sum);
        ranges.push(first..last);
    }
    Samples { ranges, weights }
}

fn resample(pixels: &[u8], width: usize, columns: &Samples, lines: &Samples) -> Vec<Ink> {
    // Across first, and only the lines that are used.
    let used = lines.ranges.first().map_or(0, |range| range.start)..lines.ranges.last().map_or(0, |range| range.end);
    let mut narrow = Vec::with_capacity(used.len() * columns.len());
    for line in used.clone() {
        let line = &pixels[line * width * 4..][..width * 4];
        narrow.extend(columns.iter().map(|(range, weights)| {
            let mut ink = [0.0; 3];
            for (pixel, weight) in line[range.start * 4..range.end * 4].as_chunks::<4>().0.iter().zip(weights) {
                for (channel, value) in ink.iter_mut().zip(pixel) {
                    *channel += f32::from(*value) * weight;
                }
            }
            ink.map(|channel| channel / 255.0)
        }));
    }
    let mut out = vec![[0.0; 3]; lines.len() * columns.len()];
    for (to, (range, weights)) in out.chunks_exact_mut(columns.len()).zip(lines.iter()) {
        for (line, weight) in range.zip(weights) {
            let from = &narrow[(line - used.start) * columns.len()..][..columns.len()];
            for (to, from) in to.iter_mut().zip(from) {
                for (to, from) in to.iter_mut().zip(from) {
                    *to += from * weight;
                }
            }
        }
    }
    out
}

/// Blurs along each line, with nothing past either end, and says how much of each pixel in a line
/// is picture afterwards.
fn blur_lines(page: &mut [Ink], width: usize, sigma: f32) -> Vec<f32> {
    if sigma <= 0.0 {
        return vec![1.0; width];
    }
    let radius = (3.0 * sigma).ceil() as usize;
    let mut kernel: Vec<f32> =
        (0..=2 * radius).map(|n| (-(n as f32 - radius as f32).powi(2) / (2.0 * sigma * sigma)).exp()).collect();
    let sum: f32 = kernel.iter().sum();
    kernel.iter_mut().for_each(|weight| *weight /= sum);
    let reach = |x: usize| x.saturating_sub(radius)..(x + radius + 1).min(width);
    let weights = |x: usize, near: &Range<usize>| &kernel[near.start + radius - x..near.end + radius - x];
    let mut line = vec![[0.0; 3]; width];
    for out in page.chunks_exact_mut(width) {
        line.copy_from_slice(out);
        for (x, out) in out.iter_mut().enumerate() {
            let near = reach(x);
            let mut ink = [0.0; 3];
            for (from, weight) in line[near.clone()].iter().zip(weights(x, &near)) {
                for (channel, value) in ink.iter_mut().zip(from) {
                    *channel += value * weight;
                }
            }
            *out = ink;
        }
    }
    (0..width).map(|x| weights(x, &reach(x)).iter().sum()).collect()
}

/// Lines become columns, so that a blur along lines does both ways.
fn turn(page: &[Ink], width: usize) -> Vec<Ink> {
    let height = page.len() / width;
    let mut out = vec![[0.0; 3]; page.len()];
    for (y, line) in page.chunks_exact(width).enumerate() {
        for (x, ink) in line.iter().enumerate() {
            out[x * height + y] = *ink;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(width: u32, height: u32, color: [u8; 3]) -> Pixels {
        let [r, g, b] = color;
        Pixels::from_rgba(width, height, [r, g, b, 255].repeat((width * height) as usize))
    }

    fn sharp(window: (f32, f32), picture: Pixels) -> Wanted {
        Wanted { window, scale: 2.0, picture: Some(picture), blur: 0.0 }
    }

    fn at(softened: &Softened, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * softened.size.0 + x) * 4) as usize;
        softened.pixels[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn with_no_picture_there_is_nothing_to_draw() {
        let none = Wanted { picture: None, ..sharp((200.0, 100.0), Pixels::new()) };
        assert!(none.soften().pixels.is_empty());
    }

    #[test]
    fn a_sharp_picture_covers_the_window_from_its_middle() {
        // Red to the left, blue to the right, and twice as wide as the window needs.
        let half: Vec<u8> = [[255, 0, 0, 255], [0, 0, 255, 255]].iter().flat_map(|half| half.repeat(400)).collect();
        let picture = Pixels::from_rgba(800, 200, half.repeat(200));
        let softened = sharp((100.0, 100.0), picture).soften();
        assert_eq!(softened.size, (200, 200));
        assert_eq!((at(&softened, 0, 100), at(&softened, 90, 0)), ([255, 0, 0, 255], [255, 0, 0, 255]));
        assert_eq!((at(&softened, 110, 199), at(&softened, 199, 100)), ([0, 0, 255, 255], [0, 0, 255, 255]));
    }

    #[test]
    fn a_blur_is_see_through_at_the_edges_only_when_it_is_wide() {
        let white = plain(64, 64, [255; 3]);
        let soft = Wanted { blur: 8.0, ..sharp((400.0, 400.0), white.clone()) }.soften();
        // Half the pixels a point: a soft picture needs no more.
        assert_eq!(soft.size, (200, 200));
        assert!(at(&soft, 0, 100)[3] >= 254 && at(&soft, 100, 100) == [255; 4]);
        let softer = Wanted { blur: 40.0, ..sharp((400.0, 400.0), white) }.soften();
        let middle = softer.size.0 / 2;
        let edge = at(&softer, 0, middle);
        assert!((150..250).contains(&edge[3]) && edge[0].abs_diff(edge[3]) <= 1, "{edge:?}");
        assert_eq!(at(&softer, middle, middle), [255; 4]);
    }

    #[test]
    fn it_is_made_again_only_for_something_else() {
        let one = sharp((400.0, 400.0), plain(4, 4, [9; 3]));
        assert!(one == one.clone());
        assert!(one != Wanted { window: (500.0, 400.0), ..one.clone() });
        assert!(one != Wanted { blur: 1.0, ..one.clone() });
        assert!(one != Wanted { picture: Some(plain(4, 4, [9; 3])), ..one.clone() });
    }
}
