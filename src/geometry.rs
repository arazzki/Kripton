//! Notch silhouette geometry. `radii` is the single source of the corner
//! formula that `ui/appwindow.slint` mirrors; `outline` is kept for a future
//! blur source that must be clipped to the silhouette (native DWM backdrops
//! cannot be: see docs/superpowers/plans/2026-12-04-liquid-glass-redesign.md).

// Not called from the app yet: the Slint side carries the same formula.
#![allow(dead_code)]

use std::f32::consts::FRAC_PI_2;

/// Corner radii of the notch silhouette, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Radii {
    /// Concave "ear" joining the notch to the screen's top edge.
    pub ear: f32,
    /// Convex bottom corners.
    pub bottom: f32,
}

/// Radii for a notch of the given logical height.
pub fn radii(notch_height: f32) -> Radii {
    let h = notch_height;
    let wake = ((h - 4.0) / 20.0).clamp(0.0, 1.0);
    let expand = ((h - 36.0) / 96.0).clamp(0.0, 1.0);
    let ear = 0.5 + 7.5 * wake + 8.0 * expand;
    let bottom = (2.0 + 13.0 * wake + 15.0 * expand).min(((h - ear) * 0.94).max(0.5));
    Radii { ear, bottom }
}

/// Closed silhouette polygon in physical pixels, window coordinates.
///
/// Starts at the left ear's top point and walks down the left side, along the
/// bottom and up the right side. `bleed` (logical px) grows the shape outward
/// on the sides and bottom; the top edge stays at `y = 0`.
pub fn outline(
    window_width: f32,
    notch_width: f32,
    notch_height: f32,
    scale: f32,
    arc_steps: usize,
    bleed: f32,
) -> Vec<(i32, i32)> {
    let Radii { ear, bottom } = radii(notch_height);
    let x0 = (window_width - notch_width) * 0.5 - bleed;
    let x1 = (window_width + notch_width) * 0.5 + bleed;
    let h = notch_height + bleed;
    let steps = arc_steps.max(1);

    let mut points: Vec<(f32, f32)> = Vec::with_capacity(steps * 4 + 4);
    let mut arc = |cx: f32, cy: f32, r: f32, from: f32, to: f32| {
        for i in 0..=steps {
            let t = from + (to - from) * (i as f32 / steps as f32);
            points.push((cx + r * t.cos(), cy + r * t.sin()));
        }
    };

    // Left ear: concave quarter from the screen edge into the left side.
    arc(x0 - ear, ear, ear, -FRAC_PI_2, 0.0);
    // Bottom-left and bottom-right convex corners.
    arc(x0 + bottom, h - bottom, bottom, 2.0 * FRAC_PI_2, FRAC_PI_2);
    arc(x1 - bottom, h - bottom, bottom, FRAC_PI_2, 0.0);
    // Right ear back up to the screen edge.
    arc(x1 + ear, ear, ear, 2.0 * FRAC_PI_2, 3.0 * FRAC_PI_2);

    points
        .into_iter()
        .map(|(x, y)| {
            (
                (x * scale).round() as i32,
                (y * scale).round().max(0.0) as i32,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn radii_stealth() {
        let r = radii(4.0);
        assert!(close(r.ear, 0.5), "ear {}", r.ear);
        assert!(close(r.bottom, 2.0), "bottom {}", r.bottom);
    }

    #[test]
    fn radii_compact() {
        let r = radii(28.0);
        assert!(close(r.ear, 8.0), "ear {}", r.ear);
        assert!(close(r.bottom, 15.0), "bottom {}", r.bottom);
    }

    #[test]
    fn radii_expanded() {
        let r = radii(172.0);
        assert!(close(r.ear, 16.0), "ear {}", r.ear);
        assert!(close(r.bottom, 30.0), "bottom {}", r.bottom);
    }

    fn bounds(points: &[(i32, i32)]) -> (i32, i32, i32, i32) {
        let min_x = points.iter().map(|p| p.0).min().unwrap();
        let max_x = points.iter().map(|p| p.0).max().unwrap();
        let min_y = points.iter().map(|p| p.1).min().unwrap();
        let max_y = points.iter().map(|p| p.1).max().unwrap();
        (min_x, max_x, min_y, max_y)
    }

    #[test]
    fn outline_is_symmetric() {
        let points = outline(540.0, 476.0, 172.0, 1.0, 8, 0.0);
        for &(x, y) in &points {
            let mirrored = points
                .iter()
                .any(|&(mx, my)| (mx - (540 - x)).abs() <= 1 && (my - y).abs() <= 1);
            assert!(mirrored, "no mirror for ({x}, {y})");
        }
    }

    #[test]
    fn outline_bounds() {
        let (min_x, max_x, min_y, max_y) = bounds(&outline(540.0, 476.0, 172.0, 1.0, 8, 0.0));
        assert!((min_x - 16).abs() <= 1, "min_x {min_x}");
        assert!((max_x - 524).abs() <= 1, "max_x {max_x}");
        assert_eq!(min_y, 0);
        assert!((max_y - 172).abs() <= 1, "max_y {max_y}");
    }

    #[test]
    fn outline_scales() {
        let (_, _, _, max_y) = bounds(&outline(540.0, 476.0, 172.0, 1.5, 8, 0.0));
        assert!((max_y - 258).abs() <= 1, "max_y {max_y}");
    }

    #[test]
    fn outline_bleed() {
        let (_, _, min_y, max_y) = bounds(&outline(540.0, 476.0, 172.0, 1.0, 8, 1.0));
        assert_eq!(min_y, 0);
        assert!((max_y - 173).abs() <= 1, "max_y {max_y}");
    }
}
