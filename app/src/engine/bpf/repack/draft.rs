//! TL288–291, TU272. The forward cutting data of one new drawing.
//! The comparison is internal. No file header, machine identity,
//! document history, production settings or completed job is invented.

use super::{Packed, Result};
use crate::engine::tubecam::{CamContour, CamFace, CamPoint, TubeCam, face, geo};
use std::fmt::Display;

pub(in crate::engine) const VERSION: &str = "24.1";
pub(in crate::engine) const SLOT: &str = "1";

pub(in crate::engine) struct Record {
    pub bytes: Vec<u8>,
    pub source_len: usize,
    pub streams: usize,
}

pub(in crate::engine) struct Doc(Packed);

impl Doc {
    pub(in crate::engine) fn nesting() -> Result<Self> {
        let mut packed = Packed::new(false);
        packed.text(br#"<?xml version="1.0" encoding="ISO-8859-1"?>"#, true)?;
        Ok(Self(packed))
    }

    pub(in crate::engine) fn finish(self) -> Result<Record> {
        let (bytes, source_len, streams) = self.0.finish()?;
        Ok(Record { bytes, source_len, streams })
    }

    pub(in crate::engine) fn open(&mut self, name: &str) -> Result<()> {
        self.0.open(name.as_bytes(), false)
    }
    pub(in crate::engine) fn end(&mut self) -> Result<()> {
        self.0.end()
    }
    pub(in crate::engine) fn attr(&mut self, name: &str, value: impl Display) -> Result<()> {
        self.0.open(name.as_bytes(), true)?;
        self.text(value)
    }
    pub(in crate::engine) fn text(&mut self, value: impl Display) -> Result<()> {
        let value = value.to_string();
        if !value.is_ascii() || value.bytes().any(|x| x.is_ascii_control()) {
            return Err("Use plain ASCII identifiers for the CAM and nesting checks.".into());
        }
        self.0.text(value.as_bytes(), false)?;
        self.end()
    }
    pub(in crate::engine) fn field(&mut self, name: &str, value: impl Display) -> Result<()> {
        self.open(name)?;
        self.text(value)
    }
    fn numbered(&mut self, tag: &str, id: impl Display) -> Result<()> {
        self.open(tag)?;
        self.attr("id", id)
    }
    pub(in crate::engine) fn list(&mut self, tag: &str, n: usize) -> Result<()> {
        self.open(tag)?;
        self.attr("n", n)
    }
    fn xyz(&mut self, s: &str, [x, y, z]: [f64; 3]) -> Result<()> {
        self.open(s)?;
        self.attr("x", x)?;
        self.attr("y", y)?;
        self.attr("z", z)?;
        self.end()
    }
    fn point(&mut self, tag: &str, id: Option<usize>, p: &CamPoint) -> Result<()> {
        self.open(tag)?;
        if let Some(i) = id {
            self.attr("id", i)?;
        }
        self.xyz("pt_3d", p.p)?;
        self.xyz("versore", p.v)?;
        self.xyz("normale", p.n)?;
        self.field("ang_vers_norm", p.tilt)?;
        self.field("ang_vers_norm_SR", p.tilt_sr)?;
        self.field("ang_xz", p.ang_xz)?;
        self.field("ang_yz", p.ang_yz)?;
        if let Some(front) = p.front {
            self.field("ang_fronte", front)?;
        }
        self.field("raggiatura", p.radius)?;
        self.open("pt_2d")?;
        self.field("a", p.a)?;
        self.field("y_disass", p.y2d)?;
        self.field("z", p.z2d)?;
        self.end()?;
        self.field("accensione", p.laser)?;
        self.field("spessore", p.wall)?;
        self.end()
    }
    fn angles(&mut self, [surface, reference, x0, x1, y0, y1]: [f64; 6], next: Option<f64>) -> Result<()> {
        self.open("angoli")?;
        self.field("ang_conico_max", surface)?;
        self.field("ang_conico_SR_max", reference)?;
        self.field("ang_xz_min", x0)?;
        self.field("ang_xz_max", x1)?;
        self.field("ang_yz_min", y0)?;
        self.field("ang_yz_max", y1)?;
        if let Some(a) = next {
            self.field("ang3d_faccia_succ", a)?;
        }
        self.end()
    }
    fn bounds(&mut self, len: f64, lo: f64, hi: f64, geo: Option<[f64; 2]>) -> Result<()> {
        self.open("dimensioni")?;
        self.field("l", len)?;
        self.field("xmin", lo)?;
        self.field("xmax", hi)?;
        if let Some([a, b]) = geo {
            self.field("xmingeo", a)?;
            self.field("xmaxgeo", b)?;
        }
        self.end()
    }
    fn settings(&mut self, tag: &str, options: &[(u32, String)]) -> Result<()> {
        for (id, val) in options {
            self.numbered(tag, id)?;
            self.field("valore", val)?;
            self.end()?;
        }
        Ok(())
    }
    fn target(&mut self, tag: &str, version: &str) -> Result<()> {
        self.list(tag, 1)?;
        self.numbered("macchina_valida", SLOT)?;
        self.field("versione", version)
    }
    fn options(&mut self, group: &str, item: &str, options: &[(u32, String)], version: &str) -> Result<()> {
        if options.is_empty() {
            return Ok(());
        }
        self.target(group, version)?;
        self.settings(item, options)?;
        self.end()?;
        self.end()
    }
    // TL303–305, TU301. The cutting record carries the full stock
    // boundary. An open strip has one loop, including roots and toes.
    fn outline(&mut self, outline: &crate::engine::tube::stock::Outline) -> Result<()> {
        self.open("profili")?;
        for (tag, edges) in [("profilo_esterno", &outline.outside), ("profilo_interno", &outline.inside)] {
            self.open(tag)?;
            self.list("topologie", edges.len())?;
            for (i, e) in edges.iter().enumerate() {
                self.numbered("top", i + 1)?;
                let [y, z] = e.from_yz_mm;
                if let Some(a) = e.arc {
                    let [u, v] = a.centre_yz_mm;
                    let full = a.sweep_deg.abs() == 360.;
                    self.field("tipot", if full { 2 } else { 4 })?;
                    self.xyz("normale", [a.sweep_deg.signum(), 0., 0.])?;
                    self.xyz("centro", [0., u, v])?;
                    if !full {
                        // TL304. The reference vector is in metres.
                        self.xyz("asse_rif", [0., (y - u) / 1000., (z - v) / 1000.])?;
                    }
                    self.field("raggio", a.radius_mm)?;
                    if !full {
                        self.field("angolo", a.sweep_deg.abs())?;
                    }
                } else {
                    let [u, v] = e.to_yz_mm;
                    self.field("tipot", 1)?;
                    self.xyz("p_ini", [0., y, z])?;
                    self.xyz("p_fin", [0., u, v])?;
                }
                self.end()?;
            }
            self.end()?;
            self.end()?;
        }
        self.end()
    }
    fn planes(&mut self, planes: &[crate::engine::tube::stock::Plane]) -> Result<()> {
        self.list("piani_equilibrio", planes.len())?;
        for (i, p) in planes.iter().enumerate() {
            self.numbered("piano_equilibrio", i + 1)?;
            for (key, [y, z]) in ["p_ini", "p_fin"].into_iter().zip(p.contacts_yz_mm) {
                self.xyz(key, [0., y, z])?;
            }
            self.field("angolo", p.angle_deg)?;
            self.field("angolo_loc_neg", p.local_deg[0])?;
            self.field("angolo_loc_pos", p.local_deg[1])?;
            self.field("angolo_glob_neg", p.global_deg[0])?;
            self.field("angolo_glob_pos", p.global_deg[1])?;
            self.end()?;
        }
        self.end()
    }
    fn stock(&mut self, c: &TubeCam) -> Result<()> {
        if c.envelope.len() != 360 {
            return Err("The CAM check needs all 360 support heights.".into());
        }
        let drawing = crate::engine::tubelt8::section(c)?;
        let properties = drawing.stock_properties();
        self.open("info_tubo")?;
        self.open("sezione")?;
        self.outline(&drawing.stock_outline())?;
        self.planes(&drawing.resting_planes())?;
        self.field("tipo", c.section)?;
        self.field("dim_x", c.dim_x)?;
        self.field("dim_y", c.dim_y)?;
        self.field("spessore", c.wall)?;
        self.field("spessore1", c.second_wall)?;
        self.field("raggiatura", c.corner_r)?;
        self.field("raggiatura1", c.corner_r1)?;
        self.field("raggiatura2", c.corner_r2)?;
        self.field("superficie", properties.area_mm2)?;
        let [y, z] = properties.centre_yz_mm;
        self.xyz("baricentro", [0., y, z])?;
        self.end()?;
        self.field("raggio_svincolo", c.clear_radius)?;
        self.field("raggio_ingombro", c.envelope.iter().copied().fold(0., f64::max))?;
        self.field("materiale", &c.material)?;
        self.list("ingombri", c.envelope.len())?;
        for (i, h) in c.envelope.iter().enumerate() {
            self.numbered("ingombro", i + 1)?;
            self.field("w", h)?;
            self.field("w1", crate::engine::tube::stock::across(&c.envelope, i))?;
            self.end()?;
        }
        self.end()?;
        self.end()
    }
    fn part(&mut self, c: &TubeCam) -> Result<()> {
        self.open("info_pezzo")?;
        self.field("lunghezza", c.length)?;
        // TU594. A new straight drawing has one stock group. Shared
        // placement is explicit on the bar. Neither end is being
        // advertised to a second nesting engine for more sharing.
        self.list("tratti_tubo", 1)?;
        self.numbered("tratto_tubo", 0)?;
        self.attr("tipo", 0)?;
        self.attr("x_inizio", 0)?;
        self.attr("delta_x", 0)?;
        self.end()?;
        self.end()?;
        for name in ["irc_dx", "irc_sx"] {
            self.open(name)?;
            self.field("irc_flag", 0)?;
            self.end()?;
        }
        self.field("x_min_iso", c.x_min_iso)?;
        self.field("x_max_iso", c.x_max_iso)?;
        self.field("x_min_geo", c.x_min_geo)?;
        self.field("x_max_geo", c.x_max_geo)?;
        self.field("tipo_pezzo", c.part_kind)?;
        self.field("tipo_intestatura_dx", c.end_right)?;
        self.field("tipo_intestatura_sx", c.end_left)?;
        self.field("microgiunzioni", c.joint_counts().iter().sum::<usize>())?;
        self.angles([c.cone_max, c.cone_sr_max, c.xz_min, c.xz_max, c.yz_min, c.yz_max], None)?;
        self.open("tolleranze")?;
        self.field("toll_lin", c.tol_lin)?;
        self.field("toll_ang", c.tol_ang)?;
        self.field("toll_prec", c.tol_prec)?;
        self.end()?;
        self.target("macchine", &c.machine_version)?;
        self.field("famiglia", &c.machine_family)?;
        self.list("info_macchina", c.part_options.len())?;
        self.settings("opzione_cam", &c.part_options)?;
        self.end()?;
        self.end()?;
        self.end()?;
        self.end()
    }
    fn joints(&mut self, g: &CamContour) -> Result<()> {
        let n = g.joints.iter().sum();
        self.list("microgiunzioni", n)?;
        let (mut i, mut count) = (0, 0);
        while i < g.faces.len() {
            if g.faces[i].kind != face::JOINT {
                i += 1;
                continue;
            }
            let start = i;
            let optional = g.faces[i].optional_joint;
            while i < g.faces.len() && g.faces[i].kind == face::JOINT {
                if optional != g.faces[i].optional_joint {
                    return Err("A continuous tab changes mode.".into());
                }
                i += 1;
            }
            count += 1;
            self.numbered("microgiunzione", count)?;
            self.field("modalita", if optional { 2 } else { 1 })?;
            self.field("lunghezza", g.faces[start..i].iter().map(|f| f.len).sum::<f64>())?;
            self.list("facce", i - start)?;
            for j in start..i {
                self.numbered("faccia", j + 1)?;
                self.end()?;
            }
            self.end()?;
            self.end()?;
        }
        if n != count {
            return Err("The tab list and interruptions disagree.".into());
        }
        self.end()
    }
    fn face(&mut self, i: usize, f: &CamFace, version: &str) -> Result<()> {
        self.numbered("info_faccia", i + 1)?;
        self.field("tipo_faccia", f.kind)?;
        self.field("tipo_faccia_tubo", u8::from(f.flat))?;
        self.field("b3_costante", u8::from(f.b3_const))?;
        self.field("raggiatura_min_faccia_tubo", f.r_min)?;
        self.field("raggiatura_max_faccia_tubo", f.r_max)?;
        self.field("raggiatura_pt_medio_faccia_tubo", f.r_mid)?;
        self.field("velocita", f.speed)?;
        self.field("sensore_capacitivo", u8::from(f.sensor))?;
        self.angles([f.cone_max, f.cone_sr_max, f.xz_min, f.xz_max, f.yz_min, f.yz_max], Some(f.turn_to_next))?;
        self.bounds(f.len, f.xmin, f.xmax, None)?;
        self.options("opzioni_faccia", "opzione_faccia", &f.options, version)?;
        self.point("pt_inizio", None, &f.start)?;
        self.list("punti", f.points.len())?;
        for (j, q) in f.points.iter().enumerate() {
            self.point("punto", Some(j + 1), q)?;
        }
        self.end()?;
        self.end()
    }
    fn contour(&mut self, i: usize, g: &CamContour, c: &TubeCam) -> Result<()> {
        let version = &c.machine_version;
        self.numbered("info_geo", i + 1)?;
        self.field("tipogeo", g.kind)?;
        self.field("richiesto_offset_da_cam", u8::from(g.cam_kerf_requested))?;
        self.field("offset_da_cam", u8::from(g.cam_kerf_applied))?;
        self.field("b3_costante", u8::from(g.b3_const))?;
        self.field("id_tratto", g.segment)?;
        self.open("rifilo")?;
        self.field("tipo_rifilo", g.trim_kind)?;
        self.field("id_rifilo", g.trim_id)?;
        self.field("n_geo_mancanti", g.trims_missing)?;
        self.end()?;
        // TL299. Carry both requests before the post makes a lift decision.
        self.field("tb_in", u8::from(c.rapids[i].kind == 10))?;
        self.field("tb_out", u8::from(c.rapids[i + 1].kind == 10))?;
        self.field("velo", g.velo)?;
        self.xyz("pt_baricentro", g.barycentre)?;
        self.xyz("pt_baricentroEst", g.bary_out)?;
        self.xyz("pt_baricentroEst_SE", g.bary_out_se)?;
        self.xyz("norm_baricentroEst_SE", g.norm_bary_out_se)?;
        self.bounds(g.len, g.xmin, g.xmax, Some([g.xmin_geo, g.xmax_geo]))?;
        self.angles([g.cone_max, g.cone_sr_max, g.xz_min, g.xz_max, g.yz_min, g.yz_max], None)?;
        self.joints(g)?;
        self.field("semicianfrino", u8::from(g.half_bevel))?;
        self.options("opzioni_geo", "opzione_geo", &g.options, version)?;
        self.list("facce", g.faces.len())?;
        for (j, f) in g.faces.iter().enumerate() {
            self.face(j, f, version)?;
        }
        self.end()?;
        self.end()
    }
    // TU308. Reverse visits to groups, leaving each waste split
    // immediately before its own cut. No cutting stroke is reversed.
    fn travel(&mut self, c: &TubeCam, reverse: bool) -> Result<()> {
        let n = c.contours.len();
        let mut order: Vec<_> = (1..=n).collect();
        if reverse {
            for (k, g) in c.contours.iter().enumerate() {
                if g.kind == geo::OPEN {
                    if g.faces.is_empty()
                        || g.faces.iter().any(|f| f.kind != face::SCRAP_SPLIT)
                        || !c.contours.get(k + 1).is_some_and(|h| h.kind == geo::CLOSED)
                    {
                        return Err(format!(
                            "Check cut {}. Keep the scrap split immediately before its opening.",
                            k + 1
                        ));
                    }
                    order.swap(k, k + 1);
                }
            }
            order.reverse();
        }
        self.list(if reverse { "rapidi_invertiti" } else { "rapidi" }, n + 1)?;
        let mut from = 0;
        for (i, to) in order.into_iter().chain([0]).enumerate() {
            self.movement(c, i, from, to, reverse)?;
            from = to;
        }
        self.end()
    }

    fn movement(&mut self, c: &TubeCam, i: usize, from: usize, to: usize, reverse: bool) -> Result<()> {
        let previous = from.checked_sub(1).and_then(|j| c.contours[j].faces.last()).and_then(|f| f.points.last());
        let next = to.checked_sub(1).and_then(|j| c.contours[j].faces.first()).map(|f| &f.start);
        // TL308. The incoming sample belongs to the destination.
        let r = &c.rapids[to.checked_sub(1).unwrap_or(c.contours.len())];
        if previous.is_some() != (from != 0)
            || next.is_some() != (to != 0)
            || !reverse && (r.start.as_ref() != previous || r.end.as_ref() != next)
        {
            return Err(format!("Move {} does not connect the adjacent cuts.", i + 1));
        }
        // TU309. The alternate list is a data check only. Estimate
        // lifted transfers independently of forward requests.
        let kind = if !reverse {
            r.kind
        } else if from == 0 {
            0
        } else if to == 0 {
            99
        } else {
            20
        };
        self.numbered("info_rapido", i + 1)?;
        self.field("tipo", kind)?;
        if let Some(q) = previous {
            self.point("pt_inizio", None, q)?;
        }
        if let Some(q) = next {
            self.point("pt_fine", None, q)?;
        }
        self.field("geo_iniziale", from)?;
        self.field("geo_finale", to)?;
        if to == 0 && !r.sampling.is_empty() {
            return Err("The last move has no cut for a height sample.".into());
        }
        if r.sampling.len() > 1 {
            return Err("The CAM check supports one height sample per move.".into());
        }
        if let Some(p) = r.sampling.first() {
            self.target("funzioni", &c.machine_version)?;
            self.numbered("funzione", 5)?;
            self.list("parametri", 1)?;
            self.numbered("parametro", 0)?;
            self.field("tipo_parametro", 5)?;
            self.point("punto", Some(1), p)?;
            self.end()?;
            self.end()?;
            self.end()?;
            self.end()?;
            self.end()?;
        }
        self.end()
    }
}

pub(in crate::engine) fn encode(cam: &TubeCam) -> Result<Record> {
    if cam.rapids.len() != cam.contours.len() + 1 {
        return Err("Each cut needs an incoming and an outgoing move.".into());
    }
    let mut doc = Doc(Packed::new(true));
    doc.open("Progetto")?;
    doc.attr("prj", "CAM")?;
    doc.field("versione_output_xml", VERSION)?;
    doc.field("sw", "nestpro")?;
    doc.field("versione_sw", env!("CARGO_PKG_VERSION"))?;
    doc.field("control_mode", 0)?;
    doc.field("unita_di_misura", "mm")?;
    doc.field("unita_di_misura_cad", if cam.cad_inch { "in" } else { "mm" })?;
    doc.stock(cam)?;
    doc.part(cam)?;
    doc.list("geometrie", cam.contours.len())?;
    for (i, g) in cam.contours.iter().enumerate() {
        doc.contour(i, g, cam)?;
    }
    doc.end()?;
    doc.travel(cam, false)?;
    // TL307. Always last. The forward reader stops at this list.
    doc.travel(cam, true)?;
    doc.end()?;
    doc.finish()
}
