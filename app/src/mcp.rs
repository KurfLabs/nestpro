//! MCP server (Model Context Protocol, JSON-RPC 2.0, one message per line on
//! stdin/stdout) so an AI agent can program jobs like a CAM programmer: every
//! operation in `engine::ops` is a tool, `render` also returns the picture.
//! The tool list carries each operation's short description; `help` has the
//! whole text and the step-by-step topics (AG21).
//! Nothing but protocol messages goes to stdout; notes go to stderr.

use crate::engine::ops::{self, Kind};
use crate::engine::session::Session;
use crate::engine::Ctx;
use serde_json::{json, Value};
use std::io::{BufRead, Write};

const PROTOCOLS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// How an agent should work with the tools (sent at initialize). AG21: at
/// most 2 000 characters (a test holds it there), the rules first: an agent's client
/// may load only this and the tools' names before it starts, and may cut
/// what runs past its own limit. The step-by-step text is in `help`.
pub const INSTRUCTIONS: &str = "Sheet Nesting (nestpro): CAM for sheet cutting machines (laser, plasma, oxyfuel, waterjet) and tube lasers. Use these tools to program cutting jobs: parts from drawings, nesting on sheets and remnants, lead-ins and micro-joints, cut or mark (etch) per contour, machine programs, the sheet stock, and a planner's work orders.\n\
Rules:\n\
- Every job tool takes `job` (the .snjob file's path); after the first call it may be left out. Every change is saved at once; `undo` steps back.\n\
- Numbers are from 1 (parts, sheets, placed parts, contours, elements). Lengths are mm, X along the sheet, Y up.\n\
- A refusal changes nothing and says what to do. When it names a place in the window (Settings → …, Mark as reviewed) or the network, only a person can fix it: stop and tell them; don't work around it.\n\
- Before `export`, call `ready`: it lists what is left on this PC and in the job, and who fixes each. `verify` alone doesn't know what was ordered.\n\
- Never guess whether a line is cut or marked: the print decides. What you can't prove, leave as it is and record with `work_order` mode=ask.\n\
- Nothing is sent to a machine. Settings are changed by a person, in the window.\n\
A sheet job: `new`, `import_drawing` or `add_shape`, `nest`, `info` and `render`, `leads`, `joints`, `contour_tech`, `text`, `verify`, `ready`, `export`, `stock_book`. Answers carry `next`: what is left.\n\
A work order: `work_orders`, `work_order_open`, program each job, `mark_check`, `ready`; stop at ready for review: a programmer releases it.\n\
For tube, angle and channel use `tube_add`, `tube_feature`, `tube_info`, `tube_nest` and `tube_bars`. Tube programs are for offline review only. See `help` topic=tube.\n\
Tool descriptions are short. `help` gives the steps (topic=rules, sheet-job, work-order, marks, tube, set-up) and a tool's whole text (operation=<name>): read it before a tool you haven't used.";

pub fn tools() -> Vec<Value> {
    ops::OPS
        .iter()
        .map(|o| {
            let mut schema = o.schema();
            // AG21. Keep all names, types, choices and required descriptions.
            // Detailed optional drawing instructions live in operation help.
            if o.group == "Tube" {
                for a in o.args.iter().filter(|a| !a.required && a.help.len() > 90) {
                    schema["properties"][a.name].as_object_mut().unwrap().remove("description");
                }
            }
            if o.kind != Kind::Global {
                let what = if o.job_optional() { "The job file (.snjob) to check; left out: the open job, or this PC alone." } else { "Job file (.snjob). Omit to use the open job." };
                schema["properties"]["job"] = json!({"type": "string", "description": what});
                if o.kind == Kind::Create {
                    schema["required"].as_array_mut().map(|r| r.push(json!("job")));
                }
            }
            let ro = !o.writes();
            json!({
                "name": o.tool_name(),
                "title": format!("{} · {}", o.group, o.name),
                "description": crate::engine::help::tool_description(o),
                "inputSchema": schema,
                "annotations": { "readOnlyHint": ro, "destructiveHint": false, "idempotentHint": ro, "openWorldHint": false },
            })
        })
        .collect()
}

pub fn serve() -> i32 {
    let mut session = Session::new(Ctx::load());
    // S10: the window may switch this PC's Library while the server runs.
    session.follow = true;
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    eprintln!("nestpro MCP server {} ready", env!("CARGO_PKG_VERSION"));
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Array(batch)) => {
                let r: Vec<Value> = batch.iter().filter_map(|m| handle(&mut session, m)).collect();
                if r.is_empty() { None } else { Some(Value::Array(r)) }
            }
            Ok(m) => handle(&mut session, &m),
            Err(e) => Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("parse error: {e}")}})),
        };
        if let Some(r) = reply {
            if writeln!(out, "{}", r).and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
    0
}

/// Answer one message (None for notifications).
pub fn handle(s: &mut Session, m: &Value) -> Option<Value> {
    let id = m.get("id").cloned();
    let method = m.get("method").and_then(Value::as_str).unwrap_or("");
    let params = m.get("params").cloned().unwrap_or(Value::Null);
    let id = id?; // notifications get no answer
    let ok = |result: Value| Some(json!({"jsonrpc": "2.0", "id": id.clone(), "result": result}));
    match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
            let v = if PROTOCOLS.contains(&asked) { asked } else { PROTOCOLS[0] };
            ok(json!({
                "protocolVersion": v,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "nestpro", "title": "Sheet Nesting", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INSTRUCTIONS,
            }))
        }
        "ping" => ok(json!({})),
        "tools/list" => ok(json!({ "tools": tools() })),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let mut args = params.get("arguments").cloned().unwrap_or(json!({}));
            // A job given as something other than its file's path is refused,
            // not dropped (or the call would land on the job already open).
            let job = match args.as_object_mut().and_then(|o| o.remove("job")) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(p)) => Ok(Some(p)),
                Some(_) => Err("job must be the job file's path, as text".to_string()),
            };
            ok(match job.and_then(|job| s.call(name, job.as_deref(), &args)) {
                Ok(r) => {
                    let mut content = vec![json!({"type": "text", "text": serde_json::to_string_pretty(&r.json).unwrap_or_default()})];
                    if let Some(png) = r.image {
                        content.push(json!({"type": "image", "data": base64(&png), "mimeType": "image/png"}));
                    }
                    json!({ "content": content, "isError": false })
                }
                Err(e) => json!({ "content": [{"type": "text", "text": e}], "isError": true }),
            })
        }
        _ => Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("method not found: {method}")}})),
    }
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::help;

    /// AG21: what an agent loads before it starts stays small.
    #[test]
    fn the_guidance_and_the_tool_list_stay_small() {
        let n = INSTRUCTIONS.chars().count();
        assert!(n <= 2000, "the guidance sent at connect is {n} characters; keep it to 2 000 and put the rest in a help topic");
        let list = tools();
        for t in &list {
            let d = t["description"].as_str().unwrap();
            assert!(d.chars().count() <= help::BRIEF_MAX + 60, "{}'s description is {} characters: give it a short form in engine::help::BRIEFS", t["name"], d.chars().count());
        }
        let size = serde_json::to_string(&list).unwrap().len();
        assert!(size <= list.len() * 1300, "the tool list is {size} bytes for {} tools: more than 1 300 a tool. Shorten the newest descriptions and options; help carries the whole text", list.len());
    }

    /// AG21: every operation has a short description that is whole sentences.
    #[test]
    fn every_operation_has_a_short_description() {
        for o in ops::OPS {
            let b = help::brief_of(o).unwrap_or_else(|| panic!("{}'s help is long and doesn't start with a sentence under {} characters: give it a short form in engine::help::BRIEFS", o.name, help::BRIEF_MAX));
            assert!(b.chars().count() <= help::BRIEF_MAX, "{}'s short description is {} characters (at most {})", o.name, b.chars().count(), help::BRIEF_MAX);
            assert!(b.ends_with('.') || b.ends_with(')') || b.chars().count() == o.help.chars().count(), "{}'s short description stops mid-sentence: {b}", o.name);
            let d = help::tool_description(o);
            assert!(b.len() == o.help.len() || d.ends_with(&format!("More: help operation={}.", o.name)), "{d}");
        }
        for (name, _) in help::BRIEFS {
            let o = ops::find(name).unwrap_or_else(|| panic!("BRIEFS names '{name}', which is no operation"));
            assert!(o.help.chars().count() > help::BRIEF_MAX, "{name}'s help is short enough as it is: take it out of BRIEFS");
        }
    }

    /// The guidance names tools as the tool list names them, the rules first.
    #[test]
    fn the_guidance_names_only_tools_that_exist() {
        let names: Vec<String> = tools().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
        let quoted: Vec<&str> = INSTRUCTIONS.split('`').skip(1).step_by(2).collect();
        assert!(quoted.len() > 20, "{quoted:?}");
        for q in quoted {
            assert!(names.iter().any(|n| n == q) || ["job", "next"].contains(&q), "the guidance names `{q}`, which is no tool");
        }
        let at = |w: &str| INSTRUCTIONS.find(w).unwrap_or_else(|| panic!("the guidance doesn't say: {w}"));
        assert!(at("Numbers are from 1") < at("A sheet job:") && at("only a person can fix it") < at("A sheet job:") && at("Nothing is sent to a machine") < at("A sheet job:"));
        // Both spellings go through the same refusal, even with no open job.
        for name in ["tube_lt8", "tube_import_bpf"] {
            let mut session = Session::new(Ctx::builtin());
            let reply = handle(&mut session, &json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": name}})).unwrap();
            assert_eq!(reply["result"]["isError"], true);
            assert!(reply["result"]["content"][0]["text"].as_str().unwrap().contains("mirror"));
        }
        // The server sends it at initialize, with its tools' short descriptions.
        let mut s = Session::new(Ctx::builtin());
        let init = handle(&mut s, &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}})).unwrap();
        assert_eq!(init["result"]["instructions"], INSTRUCTIONS);
        let list = handle(&mut s, &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap();
        let nest = list["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "nest").unwrap().clone();
        assert!(nest["description"].as_str().unwrap().ends_with("More: help operation=nest."), "{nest}");
        // `ready` takes a job or none; it is announced as read-only.
        let ready = list["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "ready").unwrap().clone();
        assert!(ready["inputSchema"]["properties"]["job"].is_object() && ready["annotations"]["readOnlyHint"] == true && ready["inputSchema"]["required"].as_array().unwrap().is_empty(), "{ready}");
    }
}
