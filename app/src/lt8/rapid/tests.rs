use super::*;
use crate::engine::tubecam::{CamContour, CamFace, CamRapid};
use Mode::*;

/// Synthetic dimensions and option list for these examples only.
pub(crate) const TARGET: &str = "[Parameters]
FamilyName=LT8
sHWCam=01.01.00
bRc=1
dDiagonaleSezioneMassima=250
dTolleranzaAngolareTilt=0.5
dAng_B3_max=45
dAng_SR_Max=45
dMaggiorazioneIngombroGeo=4
dMaxDzPtTorsioneEllisse=2
dOffsetPtMisuraTwistCent=4
dSoglia_A_OUT_5=1
dSoglia_SETPAR_6=3
dRaggiatura_definizione_faccia_piana=10000
dClcMinValue=0.1
dClcMaxValue=6
dNegativeRadiusCoefficientMinValue=0
dNegativeRadiusCoefficientMaxValue=1
dMaxFaceRadiusValue=20000
dScrapRedMinDisengaged=4
dTRCoffset=0.25
sWeldPreCleanCicleNumRep=DemoCycle
sWeldPreCleanCicleIndexRep=DemoPass
sWeldPreCleanCicleDXRep=DemoStep
[hardware]
b2D3DValue=1
dDist_testa_lunetta=80
dFinecorsaSwPositivoX1=310
dOffsetSpostLunetta=6
dOffsetTestaLunetta=55
dLarghezza_griffe_lunetta=9
iNumScarichi=0
dMKSminZ=-90
dMKSmaxZ=205
iNumNodi=1
dLunghezza=224
iNumNodiSpalla=0
iNumNodiLunetta=0
iNumUgelli=1
iCodiceUgello(0)=1
dLunghUgello(0)=21
iNumProlungheFocale=1
iCodiceProlungaFocale(0)=2
dLunghezzaProlungaFocale(0)=0
dPosizioneZattaccoFocale=0
dLaserHeadJointOffset=224
[CAMPartOptions]
iOptNumber=-999
[CAMGeoOptions]
iOptNumber=-999
[CAMFaceOptions]
iOptNumber=-999
";

fn point(x: f64) -> CamPoint {
    CamPoint { p: [x, 0., 25.], v: [0., 0., 1.], n: [0., 0., 1.], z2d: 25., ..Default::default() }
}

fn work(kind: u16, x: &[f64]) -> CamContour {
    let face = CamFace {
        start: point(x[0]),
        points: x[1..].iter().copied().map(point).collect(),
        kind: 10,
        ..Default::default()
    };
    CamContour { kind, faces: vec![face], ..Default::default() }
}

fn source(contours: Vec<CamContour>) -> TubeCam {
    TubeCam {
        machine_family: "LT8".into(),
        machine_version: "02.01.00".into(),
        section: 2,
        material: "FE".into(),
        dim_x: 50.,
        dim_y: 50.,
        wall: 3.,
        length: 300.,
        rapids: vec![CamRapid::default(); contours.len() + 1],
        contours,
        ..Default::default()
    }
}

fn run(cam: &TubeCam, ini: &str) -> Result<(TubeCam, Report), String> {
    let m = Machine::for_review(ini)?;
    let mut t = m.target(cam)?;
    let out = prepare(cam, &m, &mut t)?.into_owned();
    Ok((out, t.rapid))
}

#[test]
fn exact_rapid_cut_thresholds_include_thin_and_exclude_maximum() {
    for (mode, wall, expected) in [
        (Auto, 6., Both),
        (Auto, 6.00001, Mark),
        (Auto, 15., Mark),
        (Both, 14.9999, Both),
        (Both, 15., Mark),
        (Cut, 14.9999, Cut),
        (Cut, 15., Off),
        (Mark, 16., Mark),
        (Off, 1., Off),
    ] {
        assert_eq!(select(mode, wall, 15., 6.), expected);
    }
    // The explicit downgrade runs before an unset choice is filled.
    assert_eq!(select(Auto, 8., 7., 9.), Both);
    let mut c = source(vec![work(geo::CLOSED, &[70., 75., 70.])]);
    for (code, mode) in [(0, Both), (5, Both), (1, Off), (2, Mark), (3, Cut), (4, Both)] {
        c.part_options = vec![(56, code.to_string())];
        let (_, report) = run(&c, TARGET).unwrap();
        assert_eq!(report.selected, mode);
        assert_eq!(report.effective, if mode == Both || mode == Cut { Cut } else { Off });
    }
    c.part_options = vec![(56, "6".into())];
    assert!(run(&c, TARGET).is_err());
}

#[test]
fn rapid_cut_leans_toward_the_midpoint_and_updates_travel_but_never_moves_the_drawing() {
    let mut cam = source(vec![work(geo::CLOSED, &[72., 67., 75., 72.])]);
    cam.rapids[0].sampling.push(point(73.));
    let (out, r) = run(&cam, TARGET).unwrap();
    assert_eq!((r.requested, r.selected, r.effective), (Auto, Both, Cut));
    assert_eq!((r.changed_groups, r.moved_points), (1, 4));
    assert_eq!(r.changed_cuts, [1]);
    let f = &out.contours[0].faces[0];
    for (q, x) in std::iter::once(&f.start).chain(&f.points).zip([72., 67., 75., 72.]) {
        assert_eq!(q.p, [x, 0., 25.]);
        assert!((q.p[0] + q.v[0] * 246. - 71.).abs() < 1e-9);
        assert_eq!(q.n, [0., 0., 1.]);
    }
    assert_eq!(out.rapids[0].end.as_ref(), Some(&f.start));
    assert_eq!(out.rapids[1].start.as_ref(), f.points.last());
    assert_eq!(out.rapids[0].sampling, cam.rapids[0].sampling);
    assert!(cam.rapids[0].end.is_none());
    assert_eq!(cam.contours[0].faces[0].start, point(72.));
    assert_eq!(out.xz_max, 0.);
}

#[test]
fn rapid_cut_keeps_disabled_work_and_authored_bevels_separate() {
    let mut c = source(vec![
        work(geo::CLOSED, &[20., 25., 20.]),
        work(geo::MARK, &[50., 60., 50.]),
        work(geo::CLOSED, &[120., 114., 120.]),
    ]);
    c.part_options = vec![(56, "2".into())];
    let (out, r) = run(&c, TARGET).unwrap();
    assert_eq!(r.excluded_cuts, [1, 3]);
    assert_eq!(r.changed_cuts, [2]);
    assert_eq!(r.effective, Mark);
    assert_eq!(out.contours[0].faces[0].points, c.contours[0].faces[0].points);
    assert_eq!(out.contours[2].faces[0].start, c.contours[2].faces[0].start);
    c.part_options.clear();
    c.xz_max = 2.;
    c.contours[1].xz_max = 2.;
    let b = 2f64.to_radians();
    c.contours[1].faces[0].start.v = [b.sin(), 0., b.cos()];
    let (out, r) = run(&c, TARGET).unwrap();
    assert_eq!(r.excluded_cuts, [2]);
    assert_eq!(out.contours[1].faces[0].start, c.contours[1].faces[0].start);
    assert_eq!(r.effective, Cut);
    c.xz_max = 0.;
    assert!(run(&c, TARGET).unwrap_err().contains("before rapid cutting"));
}

#[test]
fn rapid_cut_obeys_the_selected_part_and_machine_switches() {
    let mut c = source(vec![work(geo::CLOSED, &[45., 50., 45.])]);
    for alt in [
        TARGET.replace("bRc=1", "bRc=0"),
        TARGET.replace("b2D3DValue=1", "b2D3DValue=0"),
        TARGET.replacen("iOptNumber=-999", "iOptNumber=1\nOpt(0)=10", 1),
    ] {
        let (_, r) = run(&c, &alt).unwrap();
        assert_eq!((r.available, r.effective), (false, Off));
    }
    for key in ["rRcTol=-1", "rRcMaxGain=0", "rRcMaxAngle=90", "rRcThreDepth=nan", "rRcMaxDepth=oops", "NoTilt=true"] {
        let alt = TARGET.replace("bRc=1", &format!("bRc=1\n{key}"));
        assert!(run(&c, &alt).is_err(), "{key}");
    }
    for part in [100, 101] {
        c.part_kind = part;
        let (_, r) = run(&c, TARGET).unwrap();
        assert_eq!(r.selected, Off);
    }
}

#[test]
fn rapid_cut_keeps_a_zero_x_bridge_and_a_jump_between_cuts_out_of_interpolation() {
    let mut cam = source(vec![work(geo::CLOSED, &[10., 16., 10.]), work(geo::MARK, &[100., 102., 100.])]);
    let (changed, r) = run(&cam, TARGET).unwrap();
    assert_eq!(r.effective, Both);
    assert_eq!(r.changed_cuts, [1, 2]);
    assert_eq!(r.transitions, 0);
    assert!((changed.contours[0].faces[0].start.v[0] - 3. / 246.).abs() < 1e-12);
    assert!((changed.contours[1].faces[0].start.v[0] - 1. / 246.).abs() < 1e-12);
    cam.contours = vec![work(geo::CLOSED, &[20., 20., 20.])];
    let (_, r) = run(&cam, TARGET).unwrap();
    assert_eq!(r.effective, Off);
    assert!(r.changed_cuts.is_empty());
}

#[test]
fn a_subthreshold_adjustment_does_not_activate_the_saved_rapid_cut_mode() {
    let cam = source(vec![work(geo::CLOSED, &[42., 42.06, 42.])]);
    let (out, r) = run(&cam, TARGET).unwrap();
    assert_ne!(cam.contours[0].faces[0].start.v, out.contours[0].faces[0].start.v);
    assert!(r.max_lean_deg > 0. && r.max_lean_deg < 0.01);
    assert_eq!((r.effective, r.transitions), (Off, 0));
    assert!(out.rapids[0].end.is_none());
}

#[test]
fn a_transition_interpolates_lean_in_x_and_stays_within_the_target() {
    let cam = source(vec![work(geo::CLOSED, &[100., 102., 100., 110., 120., 130., 128., 130.])]);
    let (out, r) = run(&cam, TARGET).unwrap();
    let face = &out.contours[0].faces[0];
    let b = |i: usize| motion::lean(&face.points[i]);
    assert_eq!(r.transitions, 1);
    let delta = b(4) - b(1);
    assert!(delta.abs() > 1e-4);
    assert!((b(2) - b(1) - delta / 3.).abs() < 1e-9);
    assert!((b(3) - b(1) - 2. * delta / 3.).abs() < 1e-9);
    let alt = TARGET.replace("bRc=1", "bRc=1\nrRcMaxGain=0.5");
    let (_, half) = run(&cam, &alt).unwrap();
    assert!((half.cutting_span_mm - 2. * r.cutting_span_mm).abs() < 1e-9);
    let constrained = TARGET.replace("dAng_B3_max=45", "dAng_B3_max=0.1");
    assert!(run(&cam, &constrained).is_err());
}
