//! Pinterest-like layout: every card goes to the shortest column.

pub const GAP: f32 = 14.0;
/// Title and source under each image.
pub const CAPTION: f32 = 46.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    /// Height of the image, without the caption.
    pub image_h: f32,
}

impl Place {
    pub fn bottom(&self) -> f32 {
        self.y + self.image_h + CAPTION
    }
}

/// `ratios` are height / width. Returns where each card goes and the total height.
pub fn layout(ratios: impl Iterator<Item = f32>, width: f32, card: f32) -> (Vec<Place>, f32) {
    let cols = (((width + GAP) / (card + GAP)).round() as usize).max(1);
    let w = ((width - GAP * (cols - 1) as f32) / cols as f32).max(40.0);
    let mut heights = vec![0.0f32; cols];
    let places = ratios
        .map(|r| {
            let (c, y) = heights
                .iter()
                .copied()
                .enumerate()
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap_or((0, 0.0));
            let p = Place {
                x: c as f32 * (w + GAP),
                y,
                w,
                image_h: (w * r).round(),
            };
            heights[c] = p.bottom() + GAP;
            p
        })
        .collect();
    let total = heights.iter().copied().fold(0.0, f32::max) - GAP;
    (places, total.max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_fill_the_width_without_overlapping() {
        let ratios = [0.6, 1.5, 0.75, 1.0, 0.6, 0.3, 1.2];
        let (p, total) = layout(ratios.into_iter(), 1000.0, 260.0);
        assert_eq!(p[0].y, 0.0);
        for (i, a) in p.iter().enumerate() {
            assert!(a.x + a.w <= 1000.1 && a.bottom() <= total + 0.1);
            for b in &p[i + 1..] {
                let apart = a.x + a.w <= b.x + 0.1
                    || b.x + b.w <= a.x + 0.1
                    || a.bottom() <= b.y
                    || b.bottom() <= a.y;
                assert!(apart, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn narrow_and_empty() {
        assert_eq!(layout([1.0, 1.0].into_iter(), 200.0, 260.0).0[1].x, 0.0);
        assert_eq!(layout(std::iter::empty(), 800.0, 260.0).1, 0.0);
    }
}
