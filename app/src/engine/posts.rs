//! The posts the program ships (PO1–PO5): each is one way of writing a
//! machine's programs. Settings → Posts turns them on or off; a machine
//! picks one that is on (Settings → Machines). A new post comes with a new
//! version of the program, never as a file of its own.

use super::ops::refuse_if;
use crate::settings::{AppSettings, Output};
use serde_json::{json, Value};

/// One post of the list (PO1).
pub struct Post {
    /// The key a machine is saved with (`output = …`) and agents name it by.
    pub id: &'static str,
    pub output: Output,
    pub name: &'static str,
    /// What it writes for a sheet.
    pub writes: &'static str,
    /// The files the shop gives it.
    pub files: &'static str,
    /// The version it first shipped in.
    pub since: &'static str,
    /// On before anyone turns it on or off (PO2). The first version's posts
    /// are; one a later version brings starts off.
    pub on_by_default: bool,
}

/// PO1: every post this version has, in the order they are listed.
pub static POSTS: [Post; 4] = [
    Post { id: "iso", output: Output::Iso, name: "G-code (ISO)", writes: "a .CNC G-code file", files: "a post library (.CFF / .CF1), or none for the built-in values", since: "0.1.0", on_by_default: true },
    Post { id: "blm", output: Output::BlmSiemens, name: "BLM LC5", writes: "a zipped Siemens 840D .SPF set and an .XML job sheet", files: "the post's .PS1 and .CF1, or none for the built-in values", since: "0.1.0", on_by_default: true },
    Post { id: "omax", output: Output::Omax, name: "OMAX waterjet", writes: "an .omx path file", files: "none", since: "0.1.0", on_by_default: true },
    // PO2, PO4: a post a later version brings starts off.
    Post { id: "bystar", output: Output::ByStar, name: "ByStar Fiber laser", writes: "a .bvc job (a cut program per nest and the job file, zipped)", files: "the post's .ps1 and .CF1, or none for the built-in values", since: "0.5.0", on_by_default: false },
];

/// The post named `id` (any case).
pub fn find(id: &str) -> Option<&'static Post> {
    POSTS.iter().find(|p| p.id.eq_ignore_ascii_case(id.trim()))
}

/// The post that writes `o`.
pub fn of(o: Output) -> &'static Post {
    POSTS.iter().find(|p| p.output == o).expect("every program format is a post")
}

/// The machines (by index) that use `p`. One saved with a post this version
/// doesn't have uses none of these (PO5).
pub fn users(cfg: &AppSettings, p: &Post) -> Vec<usize> {
    cfg.machines.iter().enumerate().filter(|(_, m)| m.unknown_post.is_empty() && m.output == p.output).map(|(i, _)| i).collect()
}

/// PO2: whether `p` is on: as someone set it, else as it ships; a post a
/// machine uses always is.
pub fn is_on(cfg: &AppSettings, p: &Post) -> bool {
    !users(cfg, p).is_empty() || cfg.posts.get(p.id).copied().unwrap_or(p.on_by_default)
}

/// PO3: the post a new machine starts on: the first one that is on, else
/// G-code (settings a newer version saved with only its own posts on).
pub fn first_on(cfg: &AppSettings) -> Output {
    POSTS.iter().find(|p| is_on(cfg, p)).map_or(Output::Iso, |p| p.output)
}

/// PO2, PO3: turn post `id` on or off. One a machine uses, or the last one
/// that is on, isn't turned off.
pub fn set_on(cfg: &mut AppSettings, id: &str, on: bool) -> Result<(), String> {
    let p = find(id).ok_or_else(|| format!("There's no post \"{id}\". The posts are {}.", POSTS.iter().map(|p| p.id).collect::<Vec<_>>().join(", ")))?;
    if !on {
        let used: Vec<String> = users(cfg, p).into_iter().map(|i| cfg.machines[i].name.clone()).collect();
        if !used.is_empty() {
            let (verb, them) = if used.len() == 1 { ("uses", "it") } else { ("use", "them") };
            return Err(format!("{} can't be turned off: {} {verb} it. Pick another post for {them} in Settings → Machines first.", p.name, used.join(", ")));
        }
        // PO3: a new machine needs a post that is on.
        refuse_if!(!POSTS.iter().any(|q| q.id != p.id && is_on(cfg, q)), format!("{} can't be turned off: it is the only post that is on. Turn another post on first.", p.name));
    }
    cfg.posts.insert(p.id.to_string(), on);
    Ok(())
}

/// PO4: `p` first shipped in the version running (`version`, same major
/// and minor number).
pub fn is_new(p: &Post, version: &str) -> bool {
    let minor = |v: &str| {
        let mut n = v.trim_start_matches('v').split('.').map(|x| x.parse::<u32>().ok());
        (n.next().flatten(), n.next().flatten())
    };
    let (a, b) = (minor(p.since), minor(version));
    a.0.is_some() && a == b
}

/// PO5: the posts machines are saved with that this version doesn't have,
/// each with the machines (by index) saved with it.
pub fn unknown(cfg: &AppSettings) -> Vec<(String, Vec<usize>)> {
    let mut out: Vec<(String, Vec<usize>)> = vec![];
    for (i, m) in cfg.machines.iter().enumerate().filter(|(_, m)| !m.unknown_post.is_empty()) {
        match out.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(&m.unknown_post)) {
            Some((_, v)) => v.push(i),
            None => out.push((m.unknown_post.clone(), vec![i])),
        }
    }
    out
}

/// The `posts` operation: the list as text (a line per post) and as data.
pub fn report(cfg: &AppSettings, version: &str) -> (String, Value) {
    let names = |ix: &[usize]| ix.iter().map(|&i| cfg.machines[i].name.clone()).collect::<Vec<_>>();
    let mut rows = vec![("POST".to_string(), "NAME".to_string(), "STATE".to_string(), "MACHINES".to_string())];
    let mut list = vec![];
    for p in &POSTS {
        let (on, new, used) = (is_on(cfg, p), is_new(p, version), names(&users(cfg, p)));
        let state = format!("{}{}", if on { "on" } else { "off" }, if new { format!(", new in {}", p.since) } else { String::new() });
        rows.push((p.id.into(), p.name.into(), state, used.join(", ")));
        list.push(json!({"post": p.id, "name": p.name, "on": on, "new": new, "since": p.since, "machines": used, "writes": p.writes, "files": p.files}));
    }
    let unknown: Vec<Value> = unknown(cfg)
        .into_iter()
        .map(|(k, ix)| {
            rows.push((k.clone(), "—".into(), "not in this version".into(), names(&ix).join(", ")));
            json!({"post": k, "machines": names(&ix)})
        })
        .collect();
    let w = |f: fn(&(String, String, String, String)) -> &String| rows.iter().map(|r| f(r).chars().count()).max().unwrap_or(0);
    let (w0, w1, w2) = (w(|r| &r.0), w(|r| &r.1), w(|r| &r.2));
    let text = rows.iter().map(|r| format!("{:w0$}  {:w1$}  {:w2$}  {}", r.0, r.1, r.2, r.3).trim_end().to_string()).collect::<Vec<_>>().join("\n");
    let mut data = json!({
        "posts": list,
        "note": "Posts are turned on or off in Settings → Posts, and a machine picks one that is on in Settings → Machines; agents read them only.",
    });
    if !unknown.is_empty() {
        data["unknown_posts"] = json!(unknown);
        data["unknown_note"] = json!("These machines were saved with a post this version doesn't have: their programs are refused until this PC is updated or another post is picked for them.");
    }
    (text, data)
}

#[cfg(test)]
mod post_tests {
    use super::*;
    use crate::settings::Machine;

    fn cfg(machines: Vec<Machine>) -> AppSettings {
        AppSettings { machines, ..Default::default() }
    }

    fn on(name: &str, o: Output) -> Machine {
        Machine { name: name.into(), output: o, ..Default::default() }
    }

    #[test]
    fn every_program_format_is_one_post_saved_by_its_key() {
        // PO1: a machine's saved `output` is its post's id.
        for p in &POSTS {
            assert_eq!(p.output.key(), p.id);
            assert_eq!(of(p.output).id, p.id);
            assert_eq!(find(&p.id.to_uppercase()).map(|f| f.id), Some(p.id));
        }
        assert!(find("newjet").is_none());
    }

    #[test]
    fn the_first_versions_posts_start_on_and_a_choice_sticks() {
        // PO2: nobody chose yet: as shipped. A choice is kept by id.
        let mut c = cfg(vec![on("Demo laser", Output::Iso)]);
        assert!(POSTS.iter().filter(|p| p.since == "0.1.0").all(|p| is_on(&c, p)));
        // PO4: one a later version brings starts off, until a machine uses it.
        assert!(!is_on(&c, find("bystar").unwrap()));
        c.machines.push(on("Demo fiber", Output::ByStar));
        assert!(is_on(&c, find("bystar").unwrap()));
        set_on(&mut c, "omax", false).unwrap();
        assert!(!is_on(&c, find("omax").unwrap()));
        assert_eq!(c.posts.get("omax"), Some(&false));
        set_on(&mut c, "OMAX", true).unwrap();
        assert!(is_on(&c, find("omax").unwrap()));
        // A post nobody has is refused, naming the ones there are.
        let e = set_on(&mut c, "newjet", true).unwrap_err();
        assert!(e.contains("\"newjet\"") && e.contains("iso, blm, omax, bystar"), "{e}");
    }

    #[test]
    fn a_post_a_machine_uses_stays_on() {
        // PO2, PO3: it can't be turned off, and counts as on whatever the
        // saved choice says; a new machine starts on the first post that's on.
        let mut c = cfg(vec![on("Demo LC5", Output::BlmSiemens), on("Demo LC5 2", Output::BlmSiemens)]);
        let e = set_on(&mut c, "blm", false).unwrap_err();
        assert!(e.contains("Demo LC5, Demo LC5 2 use it") && e.contains("for them"), "{e}");
        assert!(!c.posts.contains_key("blm"));
        c.posts.insert("blm".into(), false);
        assert!(is_on(&c, find("blm").unwrap()));
        set_on(&mut c, "iso", false).unwrap();
        assert_eq!(first_on(&c), Output::BlmSiemens);
    }

    #[test]
    fn a_post_is_new_in_the_version_it_shipped_in() {
        // PO4: same major and minor number as the version running.
        let p = Post { id: "demo", output: Output::Iso, name: "Demo", writes: "", files: "", since: "0.5.0", on_by_default: false };
        assert!(is_new(&p, "0.5.0") && is_new(&p, "0.5.3") && is_new(&p, "v0.5.1"));
        assert!(!is_new(&p, "0.4.0") && !is_new(&p, "0.6.0") && !is_new(&p, "1.5.0"));
        assert!(!is_new(&POSTS[0], "0.4.0"));
    }

    #[test]
    fn a_machine_on_a_post_this_version_lacks_uses_none_of_its_posts() {
        // PO5: listed apart, by the key it was saved with.
        let lost = Machine { name: "Demo laser 2".into(), unknown_post: "newjet".into(), ..Default::default() };
        let c = cfg(vec![on("Demo laser", Output::Iso), lost]);
        assert_eq!(users(&c, find("iso").unwrap()), vec![0]);
        assert_eq!(unknown(&c), vec![("newjet".to_string(), vec![1])]);
        // PO3: with no machine on a post of this version, the last post that
        // is on stays on, so a new machine always starts on one.
        let mut alone = cfg(vec![Machine { unknown_post: "newjet".into(), ..Default::default() }]);
        set_on(&mut alone, "iso", false).unwrap();
        set_on(&mut alone, "blm", false).unwrap();
        let e = set_on(&mut alone, "omax", false).unwrap_err();
        assert!(e.contains("only post that is on"), "{e}");
        assert_eq!(first_on(&alone), Output::Omax);
        let (text, data) = report(&c, "0.4.0");
        assert!(text.lines().any(|l| l.starts_with("newjet") && l.contains("not in this version") && l.ends_with("Demo laser 2")), "{text}");
        assert_eq!(data["unknown_posts"][0]["machines"][0], "Demo laser 2");
    }
}
