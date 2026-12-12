//! Local measurement only. A centreline projection cannot prove drivable space.
use mapkit_core::{Point, Vertex};

/// Horizontal proximity is intentional for terrain-following roads. The caller
/// must identify the road first, e.g. with a generated surface probe at height.
pub(super) fn nearest(points: &[Vertex], widths: &[u32], point: Point) -> Option<usize> {
    points
        .windows(2)
        .zip(widths)
        .enumerate()
        .filter_map(|(i, (pair, &width))| {
            let x = pair[1][0] as f64 - pair[0][0] as f64;
            let y = pair[1][2] as f64 - pair[0][2] as f64;
            let length_sq = x * x + y * y;
            if length_sq == 0.0 {
                return None;
            }
            let dx = point[0] as f64 - pair[0][0] as f64;
            let dy = point[1] as f64 - pair[0][2] as f64;
            let t = ((dx * x + dy * y) / length_sq).clamp(0.0, 1.0);
            let distance_sq = (dx - t * x).powi(2) + (dy - t * y).powi(2);
            Some((distance_sq, width, i))
        })
        .min_by(|a, b| a.partial_cmp(b).unwrap())
        .map(|(_, _, index)| index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn road_section_uses_segment_width_and_conservative_joint() {
        let path = [
            [0, 300, 0],
            [1000, -200, 0],
            [1000, -200, 900],
            [1000, -199, 900],
        ];
        let widths = [800, 245, 120];
        assert_eq!(nearest(&path, &widths, [400, 12]), Some(0));
        assert_eq!(nearest(&path, &widths, [1050, 390]), Some(1));
        assert_eq!(nearest(&path, &widths, [1000, 0]), Some(1));
        assert_eq!(nearest(&path, &widths, [1000, 1000]), Some(1));
        assert_eq!(nearest(&path[2..], &widths[2..], [1000, 900]), None);
    }
}
