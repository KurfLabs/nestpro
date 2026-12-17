//! TL278, TU262. Local preview in mm. Only indexed triangles from the
//! supported design version, no materials, external paths or scene data.
use crate::engine::tube::V3;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Preview {
    pub vertices: usize,
    pub triangles: usize,
    pub min_mm: V3,
    pub max_mm: V3,
    pub size_mm: V3,
    pub matches_drawing: bool,
    #[serde(skip)]
    pub points: Vec<V3>,
    #[serde(skip)]
    pub faces: Vec<[usize; 3]>,
}

type Result<T> = std::result::Result<T, String>;
const BAD: &str = "Cannot read the design preview. Check the part and design version.";
const LARGE: &str = "The preview is too large. Choose a single part with a coarser preview.";
const LIMIT: usize = 200_000;

fn vector<'a>(items: &mut impl Iterator<Item = &'a str>) -> Result<V3> {
    let mut p = [0.; 3];
    for v in &mut p {
        *v = items.next().and_then(|s| s.parse::<f64>().ok()).filter(|a| a.is_finite() && a.abs() <= 1e4).ok_or(BAD)?;
    }
    if items.next().is_some() {
        return Err(BAD.into());
    }
    Ok(p)
}

impl Preview {
    pub(super) fn parse(data: &[u8], drawing: V3) -> Result<Self> {
        let mut points = Vec::new();
        let mut normals = 0usize;
        let mut faces = Vec::new();
        let mut hi = [f64::NEG_INFINITY; 3];
        let mut lo = [f64::INFINITY; 3];
        let mut used = Vec::new();
        for raw in data.split(|&b| b == b'\n') {
            let line = raw.trim_ascii();
            if line.is_empty() || line.starts_with(b"#") {
                continue;
            }
            if line.len() > 512 {
                return Err(BAD.into());
            }
            let mut it = std::str::from_utf8(line).map_err(|_| BAD)?.split_ascii_whitespace();
            match it.next() {
                Some("v") => {
                    if points.len() >= LIMIT {
                        return Err(LARGE.into());
                    }
                    let p = vector(&mut it)?.map(|x| 1000. * x);
                    for i in 0..3 {
                        lo[i] = lo[i].min(p[i]);
                        hi[i] = hi[i].max(p[i]);
                    }
                    points.push(p);
                    used.push(false);
                }
                Some("vn") => {
                    if normals >= 3 * LIMIT {
                        return Err(LARGE.into());
                    }
                    vector(&mut it)?;
                    normals += 1;
                }
                Some("f") => {
                    if faces.len() >= LIMIT {
                        return Err(LARGE.into());
                    }
                    let mut f = [0; 3];
                    for idx in &mut f {
                        let (p, n) = it.next().and_then(|x| x.split_once("//")).ok_or(BAD)?;
                        let index = |s: &str, total| {
                            s.parse::<usize>().ok().and_then(|i| i.checked_sub(1)).filter(|&i| i < total).ok_or(BAD)
                        };
                        *idx = index(p, points.len())?;
                        index(n, normals)?;
                        used[*idx] = true;
                    }
                    if it.next().is_some() || f[0] == f[1] || f[1] == f[2] || f[0] == f[2] {
                        return Err(BAD.into());
                    }
                    faces.push(f);
                }
                _ => return Err(BAD.into()),
            }
        }
        if faces.len() < 4 || used.contains(&false) {
            return Err(BAD.into());
        }
        let size_mm = std::array::from_fn(|i| hi[i] - lo[i]);
        if size_mm.iter().any(|&v| v <= 0.) {
            return Err(BAD.into());
        }
        let matches_drawing = (0..3).all(|i| (size_mm[i] - drawing[i]).abs() <= super::WINDOW);
        Ok(Self {
            vertices: points.len(),
            triangles: faces.len(),
            points,
            faces,
            min_mm: lo,
            max_mm: hi,
            size_mm,
            matches_drawing,
        })
    }
}
