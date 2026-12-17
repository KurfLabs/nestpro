//! TL190–192. The selected part options are inputs. The post's final
//! option list is an output, including the defaults the part never set.
use super::{Machine, Target};
use crate::engine::tubecam::TubeCam;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Value {
    Number(f64),
    Text(String),
}
use Value::{Number, Text};

/// Switches also occur as XML booleans.
fn number(raw: &str) -> Option<f64> {
    match raw.trim() {
        s if s.eq_ignore_ascii_case("true") => Some(1.0),
        s if s.eq_ignore_ascii_case("false") => Some(0.0),
        s => s.parse().ok().filter(|v: &f64| v.is_finite()),
    }
}

pub(crate) fn on(cam: &TubeCam, key: u32) -> bool {
    cam.option(key).and_then(number).is_some_and(|n| n != 0.0)
}

fn allowed_code(n: f64, min: i32, max: i32) -> bool {
    n.fract() == 0.0 && (min as f64..=max as f64).contains(&n)
}

fn setting(raw: &str, switch: bool) -> Option<f64> {
    if switch {
        number(raw).filter(|n| matches!(*n, -1.0 | 0.0 | 1.0))
    } else {
        raw.trim().parse().ok().filter(|n: &f64| n.is_finite())
    }
}

/// TU61. Reject ambiguous settings before a permissive missing-value
/// fallback can turn a requested operation off.
pub(super) fn validate(cam: &TubeCam) -> Result<(), String> {
    for (id, raw) in &cam.part_options {
        if !matches!(*id,1..=56|1000..=1100) {
            return Err(format!("Unknown part option {id}. Check the LT8 version and selected machine."));
        }
        if matches!(*id, 14 | 55 | 1000..=1099) {
            if raw.contains(['\r', '\n', '\0']) {
                return Err(format!("Part option {id} needs one line of text."));
            }
            continue;
        }
        let switch = matches!(*id, 1|3|5|6|8|9|11..=13|16..=21|23|27..=29|33|34|36|37|41..=43|45|46|51|52|54);
        let n = setting(raw, switch)
            .ok_or_else(|| format!("Invalid value for part option {id}. Check its value for the selected machine."))?;
        let ok = match *id {
            10 | 31 | 49 | 50 => n == -999.0 || allowed_code(n, 0, i32::MAX),
            24 | 25 | 30 | 32 | 39 | 40 => allowed_code(n, i32::MIN, i32::MAX),
            47 => allowed_code(n, 1, 3),
            48 => allowed_code(n, 1, 2),
            56 => allowed_code(n, 0, 5),
            _ => true,
        };
        if !ok {
            return Err(format!("Invalid code for part option {id}. Check the selected machine."));
        }
    }
    for (i, g) in cam.contours.iter().enumerate() {
        let cut = i + 1;
        for (id, raw) in &g.options {
            if !matches!(*id, 1..=60) {
                return Err(format!("Cut {cut} has unknown contour option {id}. Check the LT8 version."));
            }
            if matches!(*id, 42 | 43 | 54 | 57..=60) {
                if raw.contains(['\r', '\n', '\0']) || (*id == 54 && raw.contains('"')) {
                    return Err(format!("Cut {cut} needs a single plain name for contour option {id}."));
                }
                continue;
            }
            let invalid = || {
                format!("Cut {cut} has an invalid value for contour option {id}. Check the CAM and selected machine.")
            };
            let switch = matches!(*id, 2|4..=8|12|16|18|19|22|23|24|26|28|30..=34|44|46|47|53);
            let n = setting(raw, switch).ok_or_else(invalid)?;
            let ok = match *id {
                3 | 10 | 15 => allowed_code(n, 0, 2),
                45 | 55 => allowed_code(n, 1, 3),
                1 | 11 | 13 | 14 | 20 | 21 | 25 | 35..=41 | 50..=52 | 56 => allowed_code(n, i32::MIN, i32::MAX),
                _ => true,
            };
            if !ok {
                return Err(invalid());
            }
        }
        for (j, f) in g.faces.iter().enumerate() {
            for (id, raw) in &f.options {
                let n = setting(raw, matches!(*id, 3 | 6));
                if !matches!(*id, 3..=7 | 9) || !n.is_some_and(|v| *id != 9 || allowed_code(v, i32::MIN, i32::MAX)) {
                    return Err(format!(
                        "Cut {cut}, face {} has an unknown or invalid face option {id}. Check the CAM.",
                        j + 1
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Final values for an ordinary part. Special-purpose auxiliary cuts do
/// not replace the main part's metadata in the review.
pub(super) fn effective(cam: &TubeCam, m: &Machine, t: &Target, reduction: bool) -> BTreeMap<u32, Value> {
    let mut values = BTreeMap::new();
    for k in (1..=54).chain([56, 1100]) {
        let default = match k {
            10 | 31 | 49 | 50 => -999.0,
            24 | 25 | 39 | 40 | 47 | 48 => 1.0,
            32 => 2.0,
            1100 => -1.0,
            _ => 0.0,
        };
        let n = cam.option(k).and_then(number).unwrap_or(default);
        let effective = match k {
            10 => t.legacy_nozzle.unwrap_or(-999) as f64,
            14 => {
                // TL190. Fixed exchange marker in place of the drawing comment.
                values.insert(14, Text("Dati Settings P.P.".into()));
                continue;
            }
            18 => f64::from(reduction),
            27 => f64::from(t.part.has(27) && n != 0.0),
            31 => t.legacy_extension.unwrap_or(-999) as f64,
            47 | 48 if !t.part.has(k) => 1.0,
            49 => t.nozzle_code.unwrap_or(-999) as f64,
            50 => t.extension_code.unwrap_or(-999) as f64,
            // TL256. The saved mode identifies which groups actually changed.
            56 if !matches!(cam.part_kind, 100 | 101) => f64::from(t.rapid.effective.code()),
            1100 if n < 0.0 => m.num("hardware", "dDist_testa_lunetta", 83.1),
            _ => n,
        };
        values.insert(k, Number(effective));
    }
    for (k, v) in &cam.part_options {
        if matches!(*k, 55 | 1000..=1099) && !v.is_empty() {
            values.insert(*k, Text(v.clone()));
        }
    }
    values
}
