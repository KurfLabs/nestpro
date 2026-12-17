//! TU38. Check the exchange record before a missing or malformed field
//! can be mistaken for a zero, a missing cut or the wrong machine.

use super::Node;

pub(super) fn count(n: &Node, len: usize) -> Result<(), String> {
    if let Some(raw) = n.attr("n") {
        if raw.trim().parse::<usize>() != Ok(len) {
            return Err(format!(
                "The CAM list <{}> declares {raw} entries but contains {len}. Export it again.",
                n.tag
            ));
        }
    }
    Ok(())
}

pub(super) fn check(n: &Node) -> Result<(), String> {
    let record = match n.tag.as_str() {
        "ingombri" => "ingombro",
        "geometrie" => "info_geo",
        "facce" => "info_faccia",
        "punti" => "punto",
        "rapidi" => "info_rapido",
        "macchine" => "macchina_valida",
        _ => "",
    };
    if !record.is_empty() {
        count(n, n.kids.len())?;
        let indexed = record != "macchina_valida" && n.kids.iter().any(|x| x.attr("id").is_some());
        let base = if record == "ingombro" && n.kids.first().and_then(|x| x.attr("id")) == Some("0") {
            0
        } else {
            1
        };
        for (i, child) in n.kids.iter().enumerate() {
            if child.tag != record {
                return Err(format!(
                    "Unexpected CAM record <{}> in <{}>. Check the export.",
                    child.tag, n.tag
                ));
            }
            if indexed && child.attr("id").and_then(|v| v.trim().parse::<usize>().ok()) != Some(i + base) {
                return Err(format!(
                    "The CAM records in <{}> are missing or out of order at entry {}.",
                    n.tag,
                    i + 1
                ));
            }
        }
    }
    match n.tag.as_str() {
        "marcature_param" | "marcature_param_man" | "marcature_param_auto" | "info_marc_param" => {
            if n.tag == "info_marc_param" || n.attr("n").is_some_and(|v| v.trim() != "0") {
                return Err("The part has parametric labels. Export them as ordinary marking paths for this LT8 review (FEATURES TUB-32).".into());
            }
        }
        // TL188. Face references inside a joint are one-based references
        // into the parent cut. Check them when all that cut's faces exist.
        "microgiunzioni" => return Ok(()),
        "w"
        | "dim_x"
        | "dim_y"
        | "spessore"
        | "spessore1"
        | "raggiatura"
        | "raggiatura1"
        | "raggiatura2"
        | "raggio_svincolo"
        | "lunghezza"
        | "x_min_iso"
        | "x_max_iso"
        | "x_min_geo"
        | "x_max_geo"
        | "xmin"
        | "xmax"
        | "xmingeo"
        | "xmaxgeo"
        | "l"
        | "toll_ang"
        | "toll_lin"
        | "toll_prec"
        | "ang_xz"
        | "ang_yz"
        | "ang_vers_norm"
        | "ang_vers_norm_SR"
        | "ang_conico_max"
        | "ang_conico_SR_max"
        | "ang_xz_min"
        | "ang_xz_max"
        | "ang_yz_min"
        | "ang_yz_max"
        | "ang3d_faccia_succ"
        | "raggiatura_min_faccia_tubo"
        | "raggiatura_max_faccia_tubo"
        | "raggiatura_pt_medio_faccia_tubo" => {
            if n.kids.is_empty() && !finite(&n.text) {
                return Err(format!(
                    "Invalid CAM number in <{}>. Check the part and export it again.",
                    n.tag
                ));
            }
        }
        "punto" | "pt_inizio" | "pt_fine" if n.child("pt_3d").is_some() => {
            for field in ["pt_2d/a", "pt_2d/y_disass", "pt_2d/z"] {
                if !n.at(field).is_some_and(|q| finite(&q.text)) {
                    return Err(format!("A path point is missing a valid turned coordinate ({field})."));
                }
            }
            if !matches!(n.text_at("accensione").as_str(), "0" | "1" | "2") {
                return Err("A path point has an invalid laser switch. Check the CAM export.".into());
            }
        }
        _ => (),
    }
    for kid in &n.kids {
        check(kid)?;
    }
    Ok(())
}

pub(super) fn finite(t: &str) -> bool {
    t.trim().parse::<f64>().is_ok_and(f64::is_finite)
}

pub(super) fn boolean(n: &Node, key: &str) -> Result<bool, String> {
    let Some(v) = n.child(key) else { return Ok(false) };
    let text = v.text.trim();
    if text.eq_ignore_ascii_case("true") {
        return Ok(true);
    }
    if text.eq_ignore_ascii_case("false") {
        return Ok(false);
    }
    text.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .map(|v| v != 0.0)
        .ok_or_else(|| format!("Invalid CAM switch <{key}>. Use Yes or No in the source part and export it again."))
}

/// TL169. Prefer the actual machine id, taking a base-machine id only
/// if it differs and there is no exact match. Never use a neighbouring
/// machine's options or functions.
pub(super) fn machine<'a>(group: Option<&'a Node>, id: &str, base: &str) -> Result<Option<&'a Node>, String> {
    let Some(group) = group else { return Ok(None) };
    let mut found = None;
    for wanted in [id, base] {
        if wanted.is_empty() {
            continue;
        }
        for child in group.children("macchina_valida") {
            if child
                .attr("id")
                .is_some_and(|key| key.trim().eq_ignore_ascii_case(wanted))
                && found.replace(child).is_some()
            {
                return Err(format!(
                    "More than one matching machine entry in <{}>. Choose one target and export again.",
                    group.tag
                ));
            }
        }
        if found.is_some() {
            break;
        }
    }
    Ok(found)
}
