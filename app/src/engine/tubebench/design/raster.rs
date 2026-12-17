//! TU266. Render the supplied triangles with a depth buffer. The walls
//! and the openings need to stay distinguishable through both ends.
use super::{Preview, Report, Result};
use crate::engine::tube::{Camera, V3};

impl Report {
    pub fn camera(&self, view: &str) -> Result<Camera> {
        Ok(match view {
            "front" => Camera::for_section(self.section.shape),
            "back" => {
                let mut c = Camera::for_section(self.section.shape);
                c.yaw += 180.;
                c.pitch = -c.pitch;
                c
            }
            "end" => Camera { yaw: -90., pitch: 0., ..Default::default() },
            _ => return Err("Choose a front, back or end view of the design.".into()),
        })
    }
}

fn shade(a: V3, b: V3, c: V3) -> [u8; 4] {
    let [x, y, z] = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let [u, v, w] = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let [i, j, k] = [y * w - z * v, z * u - x * w, x * v - y * u];
    let len = (i * i + j * j + k * k).sqrt().max(1e-16);
    // Image Y points down. Shade both windings from the upper left.
    let light = ((k.signum() * (-0.35 * i - 0.81 * j + 0.46 * k)) / len).clamp(-0.3, 1.);
    let l = (light + 0.3) / 1.3;
    [(55. + 126. * l) as u8, (72. + 126. * l) as u8, (94. + 119. * l) as u8, 255]
}

fn along(a: V3, b: V3, y: f64) -> [f64; 2] {
    let t = ((y - a[1]) / (b[1] - a[1])).clamp(0., 1.);
    [a[0] + (b[0] - a[0]) * t, a[2] + (b[2] - a[2]) * t]
}

impl Preview {
    /// Transparent RGBA. Use the same projection and occlusion for
    /// interactive review and an agent's PNG. Limit overdraw as well as size.
    pub fn raster(&self, cam: Camera, [w, h]: [usize; 2]) -> Result<Vec<u8>> {
        if !(16..=2048).contains(&w) || !(16..=1536).contains(&h) {
            return Err("Choose a preview from 16 × 16 to 2048 × 1536.".into());
        }
        let mut points: Vec<_> = self.points.iter().map(|&p| cam.project(p)).collect();
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for p in &points {
            for i in 0..2 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        let scale = 0.9 * (w as f64 / (hi[0] - lo[0])).min(h as f64 / (hi[1] - lo[1]));
        if !scale.is_finite() || scale <= 0. {
            return Err("Choose another view of the part.".into());
        }
        for p in &mut points {
            p[0] = (p[0] - 0.5 * (hi[0] + lo[0])) * scale + 0.5 * w as f64;
            p[1] = (0.5 * (hi[1] + lo[1]) - p[1]) * scale + 0.5 * h as f64;
            p[2] *= scale;
        }
        let mut pixels = vec![0; w * h * 4];
        let mut depths = vec![f64::NEG_INFINITY; w * h];
        let mut work = 32_000_000usize;
        let edge = |v: f64, limit: usize| ((v - 0.5).ceil() as usize).min(limit);
        let too_much = "The preview is too complex to display at this size. Choose a smaller view.";
        for &f in &self.faces {
            let mut tri = f.map(|i| points[i]);
            tri.sort_unstable_by(|a, b| a[1].total_cmp(&b[1]));
            let [a, b, c] = tri;
            let tint = shade(a, b, c);
            for row in edge(a[1], h)..edge(c[1], h) {
                let y = row as f64 + 0.5;
                let mut left = along(a, c, y);
                let mut right = if y < b[1] { along(a, b, y) } else { along(b, c, y) };
                if right[0] < left[0] {
                    std::mem::swap(&mut left, &mut right)
                }
                let cols = edge(left[0], w)..edge(right[0], w);
                work = work.checked_sub(1 + cols.len()).ok_or(too_much)?;
                for col in cols {
                    let k = row * w + col;
                    let t = (col as f64 + 0.5 - left[0]) / (right[0] - left[0]);
                    let z = left[1] + (right[1] - left[1]) * t;
                    if z > depths[k] {
                        depths[k] = z;
                        pixels[k * 4..k * 4 + 4].copy_from_slice(&tint);
                    }
                }
            }
        }
        if depths.iter().all(|v| !v.is_finite()) {
            return Err("The part has no visible surface at this size. Choose another view.".into());
        }
        Ok(pixels)
    }
}
