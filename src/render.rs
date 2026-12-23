#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CornerPosition {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl CornerPosition {
    pub const ALL: [CornerPosition; 4] = [
        CornerPosition::TopLeft,
        CornerPosition::TopRight,
        CornerPosition::BottomLeft,
        CornerPosition::BottomRight,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurveShape {
    Circle,
    /// Superellipse continuous corner (n = 4).
    Squircle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CornerMask {
    pub top_left: bool,
    pub top_right: bool,
    pub bottom_left: bool,
    pub bottom_right: bool,
}

impl Default for CornerMask {
    fn default() -> Self {
        Self {
            top_left: true,
            top_right: true,
            bottom_left: true,
            bottom_right: true,
        }
    }
}

impl CornerMask {
    pub fn is_enabled(self, corner: CornerPosition) -> bool {
        match corner {
            CornerPosition::TopLeft => self.top_left,
            CornerPosition::TopRight => self.top_right,
            CornerPosition::BottomLeft => self.bottom_left,
            CornerPosition::BottomRight => self.bottom_right,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayStyle {
    pub logical_radius: i32,
    pub shape: CurveShape,
    pub color: (u8, u8, u8),
    pub opacity: u8,
    pub enabled_corners: CornerMask,
}

impl Default for OverlayStyle {
    fn default() -> Self {
        Self {
            logical_radius: 24,
            shape: CurveShape::Circle,
            color: (0, 0, 0),
            opacity: 255,
            enabled_corners: CornerMask::default(),
        }
    }
}

const SUPERSAMPLE_GRID: usize = 8;
const SUPERSAMPLE_TOTAL: f64 = (SUPERSAMPLE_GRID * SUPERSAMPLE_GRID) as f64;

/// Returns the implicit curve value for a normalized point `(nx, ny)` in `[0, 1]^2`
/// measured outward from the curve's inner corner origin.
/// Values >= 1.0 are inside the filled screen-corner wedge; < 1.0 are transparent.
#[inline]
fn curve_value(nx: f64, ny: f64, shape: CurveShape) -> f64 {
    match shape {
        CurveShape::Circle => nx * nx + ny * ny,
        CurveShape::Squircle => {
            let x2 = nx * nx;
            let y2 = ny * ny;
            x2 * x2 + y2 * y2
        }
    }
}

/// Computes exact anti-aliased corner coverage for pixel `(x, y)` in `[0, size)^2`.
/// Uses monotonic corner bounds to fast-path fully solid and fully transparent pixels,
/// and 8x8 supersampling only along the curve boundary.
fn pixel_coverage(
    x: usize,
    y: usize,
    size: f64,
    corner: CornerPosition,
    shape: CurveShape,
) -> f64 {
    let x0 = x as f64;
    let x1 = x0 + 1.0;
    let y0 = y as f64;
    let y1 = y0 + 1.0;

    // Map pixel x/y intervals to outward normalized distances [near, far] from curve origin.
    let (nx_near, nx_far, x_flips) = match corner {
        CornerPosition::TopLeft | CornerPosition::BottomLeft => {
            ((size - x1) / size, (size - x0) / size, true)
        }
        CornerPosition::TopRight | CornerPosition::BottomRight => (x0 / size, x1 / size, false),
    };

    let (ny_near, ny_far, y_flips) = match corner {
        CornerPosition::TopLeft | CornerPosition::TopRight => {
            ((size - y1) / size, (size - y0) / size, true)
        }
        CornerPosition::BottomLeft | CornerPosition::BottomRight => (y0 / size, y1 / size, false),
    };

    if curve_value(nx_near, ny_near, shape) >= 1.0 {
        return 1.0;
    }
    if curve_value(nx_far, ny_far, shape) <= 1.0 {
        return 0.0;
    }

    let inv_grid = 1.0 / SUPERSAMPLE_GRID as f64;
    let mut hits = 0u32;

    for sy in 0..SUPERSAMPLE_GRID {
        let fy = (sy as f64 + 0.5) * inv_grid;
        let ny = if y_flips {
            ny_far - fy / size
        } else {
            ny_near + fy / size
        };

        for sx in 0..SUPERSAMPLE_GRID {
            let fx = (sx as f64 + 0.5) * inv_grid;
            let nx = if x_flips {
                nx_far - fx / size
            } else {
                nx_near + fx / size
            };

            if curve_value(nx, ny, shape) >= 1.0 {
                hits += 1;
            }
        }
    }

    hits as f64 / SUPERSAMPLE_TOTAL
}

/// Renders a top-down premultiplied BGRA bitmap of size `size x size` for a single corner.
/// The outer corner is filled with `(style.color, style.opacity)` and the inner region is
/// transparent, using 8x8 supersampled anti-aliasing along the curve boundary.
pub fn render_corner_bgra(corner: CornerPosition, size: i32, style: &OverlayStyle) -> Vec<u8> {
    let s = size.max(1) as usize;
    let mut pixels = vec![0u8; s * s * 4];
    let size_f = size.max(1) as f64;
    let opacity_f = style.opacity as f64 / 255.0;
    let (red_in, green_in, blue_in) = style.color;

    for y in 0..s {
        for x in 0..s {
            let coverage = pixel_coverage(x, y, size_f, corner, style.shape);
            if coverage <= 0.0 {
                continue;
            }

            let alpha_f = coverage * opacity_f;
            let alpha = (alpha_f * 255.0).round().clamp(0.0, 255.0) as u8;
            let b = (blue_in as f64 * alpha_f).round().clamp(0.0, 255.0) as u8;
            let g = (green_in as f64 * alpha_f).round().clamp(0.0, 255.0) as u8;
            let r = (red_in as f64 * alpha_f).round().clamp(0.0, 255.0) as u8;

            let idx = (y * s + x) * 4;
            pixels[idx] = b;
            pixels[idx + 1] = g;
            pixels[idx + 2] = r;
            pixels[idx + 3] = alpha;
        }
    }

    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha_at(pixels: &[u8], size: usize, x: usize, y: usize) -> u8 {
        pixels[(y * size + x) * 4 + 3]
    }

    #[test]
    fn outer_and_inner_corners_match_orientation() {
        let size = 32usize;
        for shape in [CurveShape::Circle, CurveShape::Squircle] {
            let style = OverlayStyle {
                logical_radius: size as i32,
                shape,
                color: (20, 40, 80),
                opacity: 255,
                enabled_corners: CornerMask::default(),
            };

            let tl = render_corner_bgra(CornerPosition::TopLeft, size as i32, &style);
            assert_eq!(alpha_at(&tl, size, 0, 0), 255);
            assert_eq!(alpha_at(&tl, size, size - 1, size - 1), 0);

            let tr = render_corner_bgra(CornerPosition::TopRight, size as i32, &style);
            assert_eq!(alpha_at(&tr, size, size - 1, 0), 255);
            assert_eq!(alpha_at(&tr, size, 0, size - 1), 0);

            let bl = render_corner_bgra(CornerPosition::BottomLeft, size as i32, &style);
            assert_eq!(alpha_at(&bl, size, 0, size - 1), 255);
            assert_eq!(alpha_at(&bl, size, size - 1, 0), 0);

            let br = render_corner_bgra(CornerPosition::BottomRight, size as i32, &style);
            assert_eq!(alpha_at(&br, size, size - 1, size - 1), 255);
            assert_eq!(alpha_at(&br, size, 0, 0), 0);
        }
    }

    #[test]
    fn squircle_fills_more_corner_area_than_circle() {
        let size = 48i32;
        let circle = OverlayStyle {
            logical_radius: size,
            shape: CurveShape::Circle,
            ..Default::default()
        };
        let squircle = OverlayStyle {
            logical_radius: size,
            shape: CurveShape::Squircle,
            ..Default::default()
        };

        let c_sum: u64 = render_corner_bgra(CornerPosition::TopLeft, size, &circle)
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| px[3] as u64)
            .sum();
        let s_sum: u64 = render_corner_bgra(CornerPosition::TopLeft, size, &squircle)
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| px[3] as u64)
            .sum();

        // A circle leaves more area outside the arc than an n=4 superellipse does.
        assert!(
            c_sum > s_sum,
            "expected circle corner mask ({c_sum}) > squircle corner mask ({s_sum})"
        );
    }

    #[test]
    fn premultiplied_channels_never_exceed_alpha_and_edge_is_antialiased() {
        let size = 32i32;
        let style = OverlayStyle {
            logical_radius: size,
            shape: CurveShape::Squircle,
            color: (255, 128, 64),
            opacity: 200,
            enabled_corners: CornerMask::default(),
        };

        let pixels = render_corner_bgra(CornerPosition::TopLeft, size, &style);
        let mut saw_partial = false;

        for px in pixels.as_chunks::<4>().0 {
            let (b, g, r, a) = (px[0], px[1], px[2], px[3]);
            assert!(b <= a && g <= a && r <= a);
            if a > 0 && a < 200 {
                saw_partial = true;
            }
        }

        assert!(saw_partial, "expected anti-aliased edge pixels");
    }
}
