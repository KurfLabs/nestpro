//! The command line: `nestpro <operation> [job.snjob] [--arg=value …]`, and
//! `nestpro mcp` for the MCP server. Plain `nestpro` (or a file to open) still
//! starts the window. Answers are JSON on stdout (`--text` for plain lines);
//! exit code 0 = done, 1 = the operation refused or failed, 2 = bad command.

use crate::engine::help::{op_help, op_list};
use crate::engine::ops::{self, refuse_if, Kind};
use crate::engine::session::Session;
use crate::engine::Ctx;
use serde_json::{json, Map, Value};

/// Print a line; a reader that stopped listening (`… | head`) is not an error.
macro_rules! say {
    ($($t:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stdout(), $($t)*);
    }};
}

/// Words that start the command line instead of the window.
pub fn is_cli(args: &[String]) -> bool {
    match args.get(1).map(String::as_str) {
        Some("help" | "--help" | "-h" | "/?" | "ops" | "mcp" | "version" | "--version") => true,
        Some(w) => !w.starts_with('-') && !w.contains('.') && !w.contains(['/', '\\']) && ops::find(w).is_some(),
        None => false,
    }
}

/// The window app is a Windows GUI program (no console of its own); when run
/// from a console, write to that console. Pipes (MCP clients, scripts) are
/// left as they are.
#[cfg(windows)]
fn attach_console() {
    unsafe extern "system" {
        fn AttachConsole(pid: u32) -> i32;
        fn GetStdHandle(n: u32) -> isize;
    }
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    // SAFETY: plain Win32 calls with constant arguments.
    unsafe {
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        if h == 0 || h == -1 {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

pub fn main(args: Vec<String>) -> i32 {
    #[cfg(windows)]
    attach_console();
    let rest = &args[2..];
    match args[1].as_str() {
        "help" | "--help" | "-h" | "/?" => match rest.first() {
            None => {
                say!("{}", usage());
                0
            }
            Some(n) if !n.starts_with("--") => match ops::find(n) {
                Some(op) => {
                    say!("{}", op_help(op));
                    0
                }
                // AG21: `nestpro help rules` is the topic.
                None => run_op("help", &[format!("--topic={n}"), "--text".into()]),
            },
            // `nestpro help --topic=…` / `--operation=…`, as an agent calls it.
            Some(_) => run_op("help", rest),
        },
        "version" | "--version" => {
            say!("nestpro {}", env!("CARGO_PKG_VERSION"));
            0
        }
        "ops" => {
            if rest.iter().any(|a| a == "--gui") {
                // Which GUI ribbon command each operation stands for.
                for (k, v) in ops::GUI_MAP {
                    say!("{:<44} {v}", k.replace('\n', " "));
                }
            } else if rest.iter().any(|a| a == "--json") {
                let list: Vec<Value> = ops::OPS.iter().map(|o| json!({"name": o.name, "group": o.group, "kind": format!("{:?}", o.kind).to_lowercase(), "help": o.help, "args": o.schema()})).collect();
                say!("{}", serde_json::to_string_pretty(&list).unwrap_or_default());
            } else {
                say!("{}", op_list());
            }
            0
        }
        "mcp" => crate::mcp::serve(),
        name => run_op(name, rest),
    }
}

fn run_op(name: &str, rest: &[String]) -> i32 {
    let Some(op) = ops::find(name) else {
        eprintln!("unknown command '{name}'\n\n{}", usage());
        return 2;
    };
    // `nestpro nest --help` is that operation's help, not an option without a value.
    if rest.iter().any(|a| a == "--help" || a == "-h") {
        say!("{}", op_help(op));
        return 0;
    }
    let (job, args, text) = match parse(op, rest) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("{e}\n\n{}", op_help(op));
            return 2;
        }
    };
    let mut s = Session::new(Ctx::load());
    // The command line shows no picture: a drawing written as SVG isn't
    // turned into a PNG as well.
    s.image = false;
    match s.call(name, job.as_deref(), &args) {
        Ok(r) => {
            if text {
                for line in text_lines(&r.json) {
                    say!("{line}");
                }
            } else {
                say!("{}", serde_json::to_string_pretty(&r.json).unwrap_or_default());
            }
            0
        }
        Err(e) => {
            if text {
                eprintln!("{e}");
            } else {
                say!("{}", serde_json::to_string_pretty(&json!({"ok": false, "error": e})).unwrap_or_default());
            }
            1
        }
    }
}

/// What `--text` prints for an answer: its message, what joining the
/// Library's material list did or why it couldn't (SH10, MA28), its data,
/// and the files it wrote.
pub fn text_lines(json: &Value) -> Vec<String> {
    let mut out = vec![json["message"].as_str().unwrap_or("").to_string()];
    for k in ["materials_joined", "materials_not_joined"] {
        if let Some(t) = json[k].as_str() {
            out.push(t.to_string());
        }
    }
    match &json["data"] {
        Value::Null => {}
        Value::String(t) => out.push(t.clone()),
        d => out.push(serde_json::to_string_pretty(d).unwrap_or_default()),
    }
    if let Some(f) = json["files"].as_array() {
        out.extend(f.iter().map(|f| format!("  {}", f.as_str().unwrap_or(""))));
    }
    out
}

/// `[job] --a=1 --b 2 --flag --args '{json}' --text` → (job, args, text).
fn parse(op: &ops::Op, rest: &[String]) -> Result<(Option<String>, Value, bool), String> {
    let mut job = None;
    let mut m = Map::new();
    let mut text = false;
    let mut i = 0;
    while i < rest.len() {
        let w = &rest[i];
        i += 1;
        if let Some(k) = w.strip_prefix("--") {
            let (k, v) = match k.split_once('=') {
                Some((k, v)) => (k.to_string(), Some(v.to_string())),
                None => (k.to_string(), None),
            };
            let k = k.replace('-', "_");
            let takes = |name: &str| op.args.iter().find(|a| a.name == name);
            // `--text` alone is plain output. With a value (`--text=…`, or a
            // next word that isn't an option) it is the text of an operation
            // that takes one (`feedback`, `text`).
            let valued = v.is_some() || rest.get(i).is_some_and(|n| !n.starts_with("--"));
            if k == "text" && !(valued && takes("text").is_some()) {
                text = true;
                continue;
            }
            let v = match v {
                Some(v) => v,
                // A true/false option alone means true.
                None if takes(&k).is_some_and(|a| a.ty == ops::Ty::Bool) => "true".into(),
                None if i < rest.len() => {
                    i += 1;
                    rest[i - 1].clone()
                }
                None => return Err(format!("--{k} needs a value")),
            };
            match k.as_str() {
                "job" => job = Some(v),
                "args" => {
                    let extra: Value = serde_json::from_str(&v).map_err(|e| format!("--args is not JSON: {e}"))?;
                    let Value::Object(o) = extra else { return Err("--args must be a JSON object".into()) };
                    m.extend(o);
                }
                _ => {
                    m.insert(k, Value::String(v));
                }
            }
        } else if job.is_none() && op.kind != Kind::Global {
            job = Some(w.clone());
        } else if let Some(p) = op.args.iter().find(|a| op.kind == Kind::Global && a.required && a.ty == ops::Ty::Path && !m.contains_key(a.name)) {
            // An operation without a job takes its file or folder first:
            // `nestpro library-check D:\check`.
            m.insert(p.name.into(), Value::String(w.clone()));
        } else {
            return Err(format!("unexpected '{w}'"));
        }
    }
    if job.is_none() && op.kind != Kind::Global {
        job = std::env::var("NESTPRO_JOB").ok().filter(|s| !s.is_empty());
    }
    refuse_if!(job.is_none() && op.kind != Kind::Global && !op.job_optional(), "give the job file first, e.g. `nestpro info jobs/frames.snjob` (or set NESTPRO_JOB)");
    Ok((job, Value::Object(m), text))
}

fn usage() -> String {
    format!(
        "Sheet Nesting (nestpro) — window app, command line and MCP server.\n\n\
         USAGE\n  nestpro                         open the window\n  nestpro <file.snjob>            open a job in the window\n  \
         nestpro <operation> <job.snjob> [--arg=value …] [--text]\n  nestpro mcp                     MCP server on stdin/stdout (for AI agents)\n  \
         nestpro ops [--json|--gui]      list every operation (--gui: the GUI command each stands for)\n  nestpro help <operation>        one operation's arguments\n  \
         nestpro help <topic>            how to work, step by step: rules, sheet-job, work-order, marks, tube, set-up\n  \
         nestpro ready [job.snjob]       is this PC, and the job, ready for its programs? what is left and who fixes it\n  \
         nestpro library-check <folder> --minutes 10 --text   the two-PC Library check (start it on two PCs at once)\n  \
         nestpro setup --join <folder> [--leave]              join the shop in that folder: prints each check (`nestpro shop` shows it)\n  \
         nestpro setup --start <folder> --name <name>         start a shop in that Library folder\n\n\
         A typical job:\n  nestpro new jobs/frames.snjob --w=3000 --h=1500 --material=steel --thickness=5\n  \
         nestpro import-dxf jobs/frames.snjob --path=\"bracket.dxf\" --qty=20\n  nestpro add-shape jobs/frames.snjob --shape=disc --w=300 --qty=8\n  \
         nestpro nest jobs/frames.snjob\n  nestpro leads jobs/frames.snjob --mode=machine\n  nestpro remnant jobs/frames.snjob --mode=auto --sheet=1\n  \
         nestpro verify jobs/frames.snjob\n  nestpro render jobs/frames.snjob --sheet=1\n  nestpro ready jobs/frames.snjob --text\n  nestpro export jobs/frames.snjob\n\n\
         Answers are JSON on stdout; --text prints plain lines. Every change is saved to the job file (the previous version as <job>.snjob~; `undo` goes back).\n\n{}",
        op_list()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(w: &[&str]) -> Vec<String> {
        w.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn text_with_a_value_reaches_an_operation_that_takes_text() {
        // `--text "…"` and `--text=…` are the text for `feedback` and `text`;
        // a bare `--text` still means plain output, there and everywhere else.
        let fb = ops::find("feedback").unwrap();
        let (_, a, plain) = parse(fb, &words(&["--mode=send", "--kind=problem", "--text", "the nest is wrong"])).unwrap();
        assert_eq!((a["text"].as_str(), plain), (Some("the nest is wrong"), false));
        let (_, a, plain) = parse(fb, &words(&["--mode=send", "--text=the nest is wrong", "--text"])).unwrap();
        assert_eq!((a["text"].as_str(), plain), (Some("the nest is wrong"), true));
        let (_, a, plain) = parse(fb, &words(&["--mode=list", "--text"])).unwrap();
        assert_eq!((a.get("text"), plain), (None, true));
        let tx = ops::find("text").unwrap();
        let (job, a, plain) = parse(tx, &words(&["t.snjob", "--mode=add", "--parts=1", "--text", "ABC", "--kind=mark"])).unwrap();
        assert_eq!((job.as_deref(), a["text"].as_str(), plain), (Some("t.snjob"), Some("ABC"), false));
        let info = ops::find("info").unwrap();
        let (_, a, plain) = parse(info, &words(&["t.snjob", "--text"])).unwrap();
        assert_eq!((a.get("text"), plain), (None, true));
    }

    #[test]
    fn ready_takes_a_job_or_none() {
        // AG18: `nestpro ready` looks at this PC alone; any other job
        // operation still asks for its job file.
        let ready = ops::find("ready").unwrap();
        let (job, a, _) = parse(ready, &words(&["--text"])).unwrap();
        assert_eq!((job, a), (None, json!({})));
        let (job, a, _) = parse(ready, &words(&["t.snjob", "--machine=2"])).unwrap();
        assert_eq!((job.as_deref(), a["machine"].as_str()), (Some("t.snjob"), Some("2")));
        if std::env::var_os("NESTPRO_JOB").is_none() {
            assert!(parse(ops::find("verify").unwrap(), &words(&[])).unwrap_err().contains("give the job file first"));
        }
        assert!(op_help(ready).starts_with("nestpro ready [job.snjob]"));
    }
}
