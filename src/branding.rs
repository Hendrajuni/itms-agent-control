//! Official Naficore branding constants and procedural vector-to-RGBA logo renderer.
//! Matches `D:\webdev\naficore-web\public\favicon.svg`:
//! - Rounded square 64x64, rx=14, fill `#0F172A`
//! - Letter "N" path, fill `#F8FAFC`
//! - Accent green dot cx=48, cy=16, r=4.5, fill `#10B981`

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const NAFISTACK_URL: &str = "https://www.naficore.web.id/produk/nafistack/";

pub fn window_title() -> String {
    format!("Nafistack Agent Control v{}", APP_VERSION)
}

pub const COLOR_SLATE_900: [u8; 3] = [0x0F, 0x17, 0x2A]; // #0F172A
pub const COLOR_SLATE_50: [u8; 3] = [0xF8, 0xFA, 0xFC]; // #F8FAFC
pub const COLOR_EMERALD_500: [u8; 3] = [0x10, 0xB9, 0x81]; // #10B981

/// Polygon vertices for the letter "N" in 64x64 SVG coordinates:
/// `M18 46 V18 H25.2 L38.8 36.2 V18 H46 V46 H38.8 L25.2 27.8 V46 H18 Z`
const N_POLY: [(f32, f32); 10] = [
    (18.0, 46.0),
    (18.0, 18.0),
    (25.2, 18.0),
    (38.8, 36.2),
    (38.8, 18.0),
    (46.0, 18.0),
    (46.0, 46.0),
    (38.8, 46.0),
    (25.2, 27.8),
    (25.2, 46.0),
];

fn point_in_rounded_rect(x: f32, y: f32) -> bool {
    let rx = 14.0_f32;
    if !(0.0..=64.0).contains(&x) || !(0.0..=64.0).contains(&y) {
        return false;
    }
    let dx = if x < rx {
        rx - x
    } else if x > 64.0 - rx {
        x - (64.0 - rx)
    } else {
        0.0
    };
    let dy = if y < rx {
        rx - y
    } else if y > 64.0 - rx {
        y - (64.0 - rx)
    } else {
        0.0
    };
    dx * dx + dy * dy <= rx * rx
}

fn point_in_polygon(x: f32, y: f32, poly: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        let intersects = ((yi > y) != (yj > y))
            && (x < (xj - xi) * (y - yi) / ((yj - yi) + f32::EPSILON) + xi);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn point_in_dot(x: f32, y: f32) -> bool {
    let dx = x - 48.0;
    let dy = y - 16.0;
    dx * dx + dy * dy <= 4.5 * 4.5
}

/// Renders the official Naficore logo to a `size x size` RGBA8 buffer with 4x4 supersampling.
pub fn render_naficore_logo_rgba(size: u32) -> Vec<u8> {
    let size = size.max(1);
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let ss: u32 = 4;
    let inv_ss = 1.0 / (ss as f32);
    let total_samples = (ss * ss) as f32;
    let scale = 64.0 / (size as f32);

    for py in 0..size {
        for px in 0..size {
            let mut r_acc = 0.0_f32;
            let mut g_acc = 0.0_f32;
            let mut b_acc = 0.0_f32;
            let mut a_acc = 0.0_f32;

            for sy in 0..ss {
                for sx in 0..ss {
                    let vx = (px as f32 + (sx as f32 + 0.5) * inv_ss) * scale;
                    let vy = (py as f32 + (sy as f32 + 0.5) * inv_ss) * scale;

                    if point_in_rounded_rect(vx, vy) {
                        let c = if point_in_dot(vx, vy) {
                            COLOR_EMERALD_500
                        } else if point_in_polygon(vx, vy, &N_POLY) {
                            COLOR_SLATE_50
                        } else {
                            COLOR_SLATE_900
                        };
                        r_acc += c[0] as f32;
                        g_acc += c[1] as f32;
                        b_acc += c[2] as f32;
                        a_acc += 255.0;
                    }
                }
            }

            let idx = ((py * size + px) * 4) as usize;
            if a_acc > 0.0 {
                let coverage = a_acc / (255.0 * total_samples);
                let samples_hit = a_acc / 255.0;
                rgba[idx] = (r_acc / samples_hit).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 1] = (g_acc / samples_hit).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 2] = (b_acc / samples_hit).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 3] = (coverage * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_naficore_logo_rgba_dimensions_and_colors() {
        let rgba = render_naficore_logo_rgba(32);
        assert_eq!(rgba.len(), 32 * 32 * 4);
        assert_eq!(rgba[3], 0);
        let center_idx = (16 * 32 + 16) * 4;
        assert_eq!(rgba[center_idx + 3], 255);
    }
}
