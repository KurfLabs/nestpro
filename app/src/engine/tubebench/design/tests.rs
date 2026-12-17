use super::*;
use crate::engine::tubebench::{fixture, review};
use miniz_oxide::deflate::compress_to_vec_zlib;
use serde_json::{Value, json};

const DOC: &str = "bacc0000-0000-4000-8000-000000000001";
const CAM: &str = "cace0000-0001-4000-8000-000000000002";
const OTHER: &str = "beef0000-0000-4000-8000-000000000003";

pub(crate) fn bpf_file() -> Vec<u8> {
    let base = fixture::angle(|xml, _| {
        *xml = xml.replace("<info_tubo>", &format!("<guid_doc>{DOC}</guid_doc><guid_cam>{CAM}</guid_cam><info_tubo>"));
    });
    fixture::with_outputs(base, |_| {})
}

fn push(data: &mut Vec<u8>, name: &str, kind: u8, bytes: &[u8]) {
    let mut entry = [0; 512];
    entry[..name.len()].copy_from_slice(name.as_bytes());
    entry[124..135].copy_from_slice(format!("{:011o}", bytes.len()).as_bytes());
    entry[148..156].fill(b' ');
    entry[156] = kind;
    let sum: usize = entry.iter().map(|&v| v as usize).sum();
    entry[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    data.extend(entry);
    data.extend(bytes);
    data.resize(data.len().next_multiple_of(512), 0);
}

// Deliberately simple sharp L. The preview can establish overall dimensions,
// never the CAM radii or individual holes.
fn mesh(length: f64) -> String {
    use std::fmt::Write;
    let mut out = String::from("# DEMO\n");
    for x in [0., length] {
        for (y, z) in [(-40., 25.), (-40., -25.), (40., -25.), (40., -22.), (-37., -22.), (-37., 25.)] {
            writeln!(&mut out, "v {} {} {}", x / 1000., y / 1000., z / 1000.).unwrap();
        }
    }
    out.push_str("vn 0 0 1\n");
    let mut tri =
        |i: usize, j: usize, k: usize| writeln!(&mut out, "f {}//1 {}//1 {}//1", i + 1, j + 1, k + 1).unwrap();
    for i in 0..6 {
        let j = (i + 1) % 6;
        tri(i, j, j + 6);
        tri(i, j + 6, i + 6);
    }
    for [a, b, c] in [[0, 1, 4], [0, 4, 5], [1, 2, 3], [1, 3, 4]] {
        tri(c, b, a);
        tri(a + 6, b + 6, c + 6);
    }
    out
}

fn record(length: f64) -> Value {
    let machine = json!({"id":1,"family":"LT8","version":"02.01.00","partProgram":"Z:\\Demo\\PrivatePath"});
    let project = json!({"guidCam":CAM,"sectionType":9,"machines":[{"machine":machine}]});
    let part = json!({"key":7,"length":length/1000.,"workable":true,"material":1,"extendedMaterial":"",
                    "section":{"type":9,"width":0.08,"height":0.05,"thickness":0.003,"thickness1":0.0,
                               "edgesRadius":0.0,"edgesRadius1":0.001,"edgesRadius2":0.004},
                    "projects":[{"project":project}]});
    json!({"artubeMetadata":{"version":3,"document":{"currentVersion":"24.1","guidDoc":format!("{{{}}}",DOC.to_ascii_uppercase()),
            "assembly":{"machinableParts":1,"parts":[{"part":part}]}}}})
}
fn part(v: &mut Value) -> &mut Value {
    &mut v["artubeMetadata"]["document"]["assembly"]["parts"][0]["part"]
}
fn file(metadata: &Value, preview: &str) -> Vec<u8> {
    let mut data = Vec::new();
    push(&mut data, "__ACF_FILE_SIGNATURE__", b'0', b"1");
    push(&mut data, "_files/metadata", b'0', &compress_to_vec_zlib(metadata.to_string().as_bytes(), 6));
    push(&mut data, "_files/obj/parts/7.obj", b'0', &compress_to_vec_zlib(preview.as_bytes(), 6));
    push(&mut data, "_files/artube", b'0', b"DEMO");
    data.resize(data.len() + 1024, 0);
    data
}
pub(crate) fn sample(length: f64) -> Vec<u8> {
    file(&record(length), &mesh(length))
}

fn read(bytes: &[u8]) -> Result<Report> {
    Report::parse("DEMO.artube".into(), bytes)
}

#[test]
fn design_dimensions_and_link_are_separate_from_cam_replay() {
    let b = review(&bpf_file(), None).unwrap();
    let c = &b.verification;
    assert!(c.verified());
    let mut design = read(&sample(300.)).unwrap();
    assert_eq!(design.preview.size_mm, [300., 80., 50.]);
    assert_eq!((design.preview.vertices, design.preview.triangles), (12, 20));
    assert_eq!(design.section.shape, tube::Shape::Angle);
    let same = design.compare(c).unwrap();
    assert!(same.matches(), "{same:?}");
    assert_eq!(same.material_hint_matches, Some(true));
    assert_eq!(same.project, Some(1));
    assert!(same.saved_cam_matches);
    assert!(read(&sample(300.004)).unwrap().compare(c).unwrap().matches());
    let changed = read(&sample(306.35)).unwrap().compare(c).unwrap();
    assert!(changed.saved_cam_matches && changed.stock_matches && !changed.matches());
    assert_eq!(changed.differences, ["drawing length"]);
    assert!((changed.design_minus_drawing_mm - 6.35).abs() < 1e-8);
    assert!(changed.summary().contains("+6.350"));
    design.comparison = Some(same);
    let public = serde_json::to_string(&design).unwrap().to_ascii_lowercase();
    for hidden in [DOC, CAM, "privatepath", "points", "faces", "guid", "obj/"] {
        assert!(!public.contains(hidden), "{hidden}");
    }
}

#[test]
fn preview_does_not_replace_the_drawing() {
    let b = review(&bpf_file(), None).unwrap();
    let design = read(&file(&record(300.), &mesh(297.))).unwrap();
    let check = design.compare(&b.verification).unwrap();
    assert_eq!(check.differences, ["preview dimensions"]);
    assert!(check.length_matches && check.stock_matches && check.target_matches);
    let mut v = record(300.);
    part(&mut v)["projects"] = json!([]);
    let design = read(&file(&v, &mesh(300.))).unwrap();
    assert!(design.projects.is_empty());
    assert_eq!(design.compare(&b.verification).unwrap().status, "unlinked");
}

#[test]
fn require_both_identifiers_target_software_and_stock() {
    let b = review(&bpf_file(), None).unwrap();
    let cmp = |v: &Value| read(&file(v, &mesh(300.))).unwrap().compare(&b.verification).unwrap();
    let mut v = record(300.);
    v["artubeMetadata"]["document"]["guidDoc"] = json!(OTHER);
    assert!(!cmp(&v).document_matches);
    let mut v = record(300.);
    let p = &mut part(&mut v)["projects"];
    let second = p[0].clone();
    p[0]["project"]["guidCam"] = json!(OTHER);
    assert_eq!(cmp(&v).status, "unlinked");
    part(&mut v)["projects"].as_array_mut().unwrap().push(second);
    assert_eq!(cmp(&v).project, Some(2));
    for (name, value) in [("id", json!(9)), ("version", json!("03.00.00")), ("family", json!("DEMO"))] {
        let mut v = record(300.);
        part(&mut v)["projects"][0]["project"]["machines"][0]["machine"][name] = value;
        assert_eq!(cmp(&v).status, "wrong-target");
    }
    let mut v = record(300.);
    part(&mut v)["section"]["edgesRadius2"] = json!(0.003);
    assert_eq!(cmp(&v).differences, ["root radius"]);
    let mut v = record(300.);
    part(&mut v)["projects"][0]["project"]["sectionType"] = json!(10);
    assert_eq!(cmp(&v).differences, ["section"]);
    let mut v = record(300.);
    part(&mut v)["material"] = json!(3);
    assert_eq!(cmp(&v).differences, ["material hint"]);
    part(&mut v)["extendedMaterial"] = json!("DEMO");
    assert_eq!(cmp(&v).material_hint_matches, None);
}

#[test]
fn reject_malformed_design_records_and_repeated_references() {
    let invalid = |v: &Value| assert!(read(&file(v, &mesh(300.))).is_err());
    for (path, val) in [
        ("/version", json!(4)),
        ("/document/guidDoc", json!("")),
        ("/document/currentVersion", json!("23.1")),
        ("/document/assembly/machinableParts", json!(2)),
        ("/document/assembly/parts/0/part/workable", json!(false)),
        ("/document/assembly/parts/0/part/key", json!(6)),
        ("/document/assembly/parts/0/part/section/thickness1", json!(0.001)),
        ("/document/assembly/parts/0/part/length", json!(0)),
        ("/document/assembly/parts/0/part/projects/0/project/guidCam", json!("00000000-0000-0000-0000-000000000000")),
    ] {
        let mut v = record(300.);
        *v["artubeMetadata"].pointer_mut(path).unwrap() = val;
        invalid(&v);
    }
    for key in ["/projects", "/projects/0/project/machines"] {
        let mut v = record(300.);
        let a = part(&mut v).pointer_mut(key).unwrap().as_array_mut().unwrap();
        a.push(a[0].clone());
        invalid(&v);
    }
}

#[test]
fn require_bounded_regular_entries_and_one_complete_part_mesh() {
    let sample = sample(300.);
    for end in [0, 1, 512, 1024, sample.len() - 512, sample.len() - 1] {
        assert!(read(&sample[..end]).is_err());
    }
    for i in [0, 512, 513, 1536, sample.len() - 1] {
        let mut data = sample.clone();
        data[i] ^= 1;
        assert!(read(&data).is_err());
    }
    for (key, kind) in
        [("_files/../bad", b'0'), ("_files/link", b'2'), ("_files/obj/parts/8.obj", b'0'), ("_files/metadata", b'0')]
    {
        let mut data = sample[..sample.len() - 1024].to_vec();
        push(&mut data, key, kind, b"DEMO");
        data.resize(data.len() + 1024, 0);
        assert!(read(&data).is_err());
    }
    let m = mesh(300.);
    for bad in [
        m.replacen("v 0 ", "v NaN ", 1),
        m.replacen("1//1", "0//1", 1),
        m.replacen("1//1", "1//2", 1),
        m.replacen("1//1", "2//1", 1),
        format!("{m}v 0 2 3\n"),
        format!("{m}mtllib bad\n"),
    ] {
        assert!(read(&file(&record(300.), &bad)).is_err());
    }
}
