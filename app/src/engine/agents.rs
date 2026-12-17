//! Connecting an AI agent to this PC's nestpro (Settings → Agents, AG5–AG8):
//! what to type or paste into each agent, adding nestpro to Claude Desktop's
//! own list of servers, and a check that the MCP server answers.
//!
//! An agent starts `nestpro mcp` itself and talks to it over stdin/stdout,
//! so nothing here listens on the network or changes nestpro's settings.

use serde_json::{json, Map, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// The name nestpro goes by in an agent's list of MCP servers.
pub const SERVER_NAME: &str = "nestpro";

/// The file name of Claude Desktop's settings.
const DESKTOP_FILE: &str = "claude_desktop_config.json";

/// AG5: the command an agent starts: this program with `mcp`.
pub fn server_line(exe: &Path) -> String {
    format!("\"{}\" mcp", exe.display())
}

/// AG5: Claude Code's command to add nestpro for every project of this user.
pub fn claude_code_command(exe: &Path) -> String {
    format!("claude mcp add --scope user {SERVER_NAME} -- \"{}\" mcp", exe.display())
}

/// AG5: Codex's settings (`~/.codex/config.toml`).
pub fn codex_toml(exe: &Path) -> String {
    // A TOML literal string ('…') keeps a Windows path's backslashes as they are.
    format!("[mcp_servers.{SERVER_NAME}]\ncommand = '{}'\nargs = [\"mcp\"]\n", exe.display())
}

/// AG5: the `mcpServers` block most agents read (Claude Desktop, Cursor,
/// Windsurf…).
pub fn mcp_servers_json(exe: &Path) -> String {
    let v = json!({ "mcpServers": { SERVER_NAME: server_entry(exe) } });
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

/// AG5: a VS Code workspace file uses a top-level servers object.
pub fn vscode_json(exe: &Path) -> String {
    let mut entry = server_entry(exe);
    entry["type"] = json!("stdio");
    serde_json::to_string_pretty(&json!({"servers": {SERVER_NAME: entry}})).unwrap_or_default()
}

fn server_entry(exe: &Path) -> Value {
    json!({ "command": exe.display().to_string(), "args": ["mcp"] })
}

/// AG6: where Claude Desktop keeps its settings on this PC: the first of
/// its settings files that is there, else the first Claude folder that is
/// there (it hasn't saved settings yet). None: Claude Desktop has never
/// run here.
pub fn desktop_config() -> Option<PathBuf> {
    pick_desktop_config(&desktop_config_candidates())
}

/// The places to look, in order. On Windows the Microsoft Store install
/// keeps its own copy of the roaming folder, and is looked at first.
fn desktop_config_candidates() -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let mut out = vec![];
    if cfg!(windows) {
        if let Some(local) = env("LOCALAPPDATA") {
            if let Ok(rd) = std::fs::read_dir(local.join("Packages")) {
                let mut pk: Vec<PathBuf> = rd
                    .flatten()
                    .filter(|e| e.file_name().to_string_lossy().starts_with("Claude_"))
                    .map(|e| e.path().join("LocalCache").join("Roaming").join("Claude").join(DESKTOP_FILE))
                    .collect();
                pk.sort();
                out.extend(pk);
            }
        }
        if let Some(a) = env("APPDATA") {
            out.push(a.join("Claude").join(DESKTOP_FILE));
        }
    } else if cfg!(target_os = "macos") {
        if let Some(h) = env("HOME") {
            out.push(h.join("Library").join("Application Support").join("Claude").join(DESKTOP_FILE));
        }
    } else if let Some(c) = env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config"))) {
        out.push(c.join("Claude").join(DESKTOP_FILE));
    }
    out
}

fn pick_desktop_config(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates
        .iter()
        .find(|p| p.is_file())
        .or_else(|| candidates.iter().find(|p| p.parent().is_some_and(Path::is_dir)))
        .cloned()
}

/// AG6: whether Claude Desktop starts nestpro.
#[derive(Clone, Debug, PartialEq)]
pub enum Desktop {
    /// Claude Desktop's folder isn't on this PC.
    NotInstalled,
    /// Its settings don't name nestpro.
    NotAdded(PathBuf),
    /// They do; `this` is false when they start another copy of nestpro
    /// (an older install, another folder) than this one.
    Added { file: PathBuf, command: String, this: bool },
    /// The file is there but isn't settings this program can read; it is
    /// never written over.
    Unreadable(PathBuf, String),
}

pub fn desktop_status(file: Option<&Path>, exe: &Path) -> Desktop {
    let Some(file) = file else { return Desktop::NotInstalled };
    match read_desktop(file) {
        Err(e) => Desktop::Unreadable(file.to_path_buf(), e),
        Ok(v) => match v.get("mcpServers").and_then(|s| s.get(SERVER_NAME)) {
            None => Desktop::NotAdded(file.to_path_buf()),
            Some(entry) => {
                let command = entry.get("command").and_then(Value::as_str).unwrap_or("").to_string();
                let args_mcp = entry.get("args").and_then(Value::as_array).is_some_and(|a| a.len() == 1 && a[0] == "mcp");
                let this = args_mcp && same_path(Path::new(&command), exe);
                Desktop::Added { file: file.to_path_buf(), command, this }
            }
        },
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
    } else {
        a == b
    }
}

/// The settings as an object; a missing or empty file is no settings yet.
fn read_desktop(file: &Path) -> Result<Map<String, Value>, String> {
    let text = match std::fs::read(file) {
        Ok(b) => String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').to_string(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("can't read it: {e}")),
    };
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(m)) => match m.get("mcpServers") {
            None | Some(Value::Object(_)) => Ok(m),
            Some(_) => Err("its \"mcpServers\" isn't a list of servers".into()),
        },
        Ok(_) => Err("it isn't a JSON object".into()),
        Err(e) => Err(format!("it isn't valid JSON ({e})")),
    }
}

/// AG6: add nestpro to Claude Desktop's servers (or point it at this copy).
/// Everything else in the file is kept; the file as it was is kept beside it
/// as `.bak`. A file that can't be read is refused, never written over.
pub fn desktop_add(file: &Path, exe: &Path) -> Result<String, String> {
    let mut m = read_desktop(file).map_err(|e| format!("Claude Desktop's settings ({}) weren't changed: {e}. Fix or remove that file, or paste the block below into it by hand.", file.display()))?;
    let servers = m.entry("mcpServers").or_insert_with(|| json!({}));
    let had = servers.get(SERVER_NAME).is_some();
    servers[SERVER_NAME] = server_entry(exe);
    write_desktop(file, &m)?;
    Ok(format!(
        "{} Claude Desktop's settings. Quit Claude Desktop (from the tray icon too) and open it again: nestpro's tools are then in its tools menu.",
        if had { "nestpro now starts from this program in" } else { "nestpro added to" }
    ))
}

/// AG6: take nestpro out of Claude Desktop's servers, keeping the rest.
pub fn desktop_remove(file: &Path) -> Result<String, String> {
    let mut m = read_desktop(file).map_err(|e| format!("Claude Desktop's settings ({}) weren't changed: {e}.", file.display()))?;
    let removed = m.get_mut("mcpServers").and_then(Value::as_object_mut).is_some_and(|s| s.remove(SERVER_NAME).is_some());
    if !removed {
        return Ok("nestpro wasn't in Claude Desktop's settings.".into());
    }
    write_desktop(file, &m)?;
    Ok("nestpro taken out of Claude Desktop's settings. Restart Claude Desktop to drop its tools.".into())
}

fn write_desktop(file: &Path, m: &Map<String, Value>) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("Couldn't write Claude Desktop's settings ({}): {e}", file.display());
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    if file.is_file() {
        let mut bak = file.as_os_str().to_owned();
        bak.push(".bak");
        std::fs::copy(file, PathBuf::from(bak)).map_err(fail)?;
    }
    let text = serde_json::to_string_pretty(m).unwrap_or_default() + "\n";
    // Written beside it and renamed over it, so it's never half written.
    let mut tmp = file.as_os_str().to_owned();
    tmp.push(".nestpro-tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, text).map_err(fail)?;
    std::fs::rename(&tmp, file).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        fail(e)
    })
}

/// AG7: what the check of the MCP server found.
#[derive(Clone, Debug, PartialEq)]
pub struct Checked {
    pub version: String,
    pub tools: usize,
}

/// AG7: start `exe mcp` as an agent would, ask for its tools and stop it.
pub fn check_server(exe: &Path, wait: Duration) -> Result<Checked, String> {
    let mut cmd = Command::new(exe);
    cmd.arg("mcp");
    check_command(cmd, wait).map_err(|e| format!("{e} ({})", server_line(exe)))
}

/// AG7: the check, on any command that serves MCP over stdin/stdout.
pub fn check_command(mut cmd: Command, wait: Duration) -> Result<Checked, String> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("The server didn't start: {e}"))?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let out = child.stdout.take();
    std::thread::spawn(move || {
        if let Some(out) = out {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        }
    });
    let ask = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "nestpro-settings", "version": env!("CARGO_PKG_VERSION")}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    ];
    let sent = child.stdin.as_mut().map(|i| ask.iter().try_for_each(|m| writeln!(i, "{m}")).and_then(|_| i.flush()));
    let got = match sent {
        Some(Ok(())) => read_answers(&rx, wait),
        _ => Err("The server closed before it was asked anything.".into()),
    };
    drop(child.stdin.take());
    let _ = child.kill();
    let _ = child.wait();
    got
}

fn read_answers(rx: &std::sync::mpsc::Receiver<String>, wait: Duration) -> Result<Checked, String> {
    let until = std::time::Instant::now() + wait;
    let mut version = None;
    loop {
        let left = until.saturating_duration_since(std::time::Instant::now());
        let line = match rx.recv_timeout(left) {
            Ok(l) => l,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return Err(format!("The server didn't answer within {} seconds.", wait.as_secs())),
            Err(_) => return Err("The server stopped without answering.".into()),
        };
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            return Err(format!("The server wrote something that isn't MCP: {}", line.chars().take(80).collect::<String>()));
        };
        if let Some(e) = v.get("error") {
            return Err(format!("The server refused: {}", e.get("message").and_then(Value::as_str).unwrap_or("no reason given")));
        }
        match v.get("id").and_then(Value::as_i64) {
            Some(1) => version = Some(v["result"]["serverInfo"]["version"].as_str().unwrap_or("?").to_string()),
            Some(2) => {
                let tools = v["result"]["tools"].as_array().map_or(0, Vec::len);
                return match version {
                    Some(version) if tools > 0 => Ok(Checked { version, tools }),
                    Some(_) => Err("The server answered but gave no tools.".into()),
                    None => Err("The server listed its tools before it said who it is.".into()),
                };
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> crate::testdir::TestDir {
        crate::testdir::TestDir::made(&format!("agents_{name}"))
    }

    #[test]
    fn snippets_name_this_program_with_mcp() {
        let exe = Path::new(r"C:\Program Files\Sheet Nesting\nestpro.exe");
        assert_eq!(server_line(exe), r#""C:\Program Files\Sheet Nesting\nestpro.exe" mcp"#);
        assert_eq!(claude_code_command(exe), r#"claude mcp add --scope user nestpro -- "C:\Program Files\Sheet Nesting\nestpro.exe" mcp"#);
        // The path survives JSON and TOML as it is.
        let j: Value = serde_json::from_str(&mcp_servers_json(exe)).unwrap();
        assert_eq!(j["mcpServers"]["nestpro"]["command"], r"C:\Program Files\Sheet Nesting\nestpro.exe");
        assert_eq!(j["mcpServers"]["nestpro"]["args"], json!(["mcp"]));
        let vs: Value = serde_json::from_str(&vscode_json(exe)).unwrap();
        assert_eq!(vs, json!({"servers": {"nestpro": {"type":"stdio","command":exe,"args":["mcp"]}}}));
        assert!(codex_toml(exe).contains(r"command = 'C:\Program Files\Sheet Nesting\nestpro.exe'"));
    }

    #[test]
    fn claude_desktop_settings_keep_everything_else() {
        let d = tmp("desktop_keep");
        let f = d.join("Claude").join(DESKTOP_FILE);
        let exe = Path::new("/opt/nestpro/nestpro");
        // No file yet: added, folder made.
        assert_eq!(desktop_status(Some(&f), exe), Desktop::NotAdded(f.clone()));
        desktop_add(&f, exe).unwrap();
        assert_eq!(desktop_status(Some(&f), exe), Desktop::Added { file: f.clone(), command: exe.display().to_string(), this: true });
        // Another server and another setting are kept, and the old file is kept as .bak.
        std::fs::write(&f, r#"{"theme":"dark","mcpServers":{"files":{"command":"fs"},"nestpro":{"command":"/old/nestpro","args":["mcp"]}}}"#).unwrap();
        assert!(matches!(desktop_status(Some(&f), exe), Desktop::Added { this: false, .. }));
        assert!(desktop_add(&f, exe).unwrap().contains("now starts from this program"));
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!(v["theme"], "dark");
        assert_eq!(v["mcpServers"]["files"]["command"], "fs");
        assert_eq!(v["mcpServers"]["nestpro"]["command"], "/opt/nestpro/nestpro");
        assert!(std::fs::read_to_string(d.join("Claude").join("claude_desktop_config.json.bak")).unwrap().contains("/old/nestpro"));
        // Removed: only nestpro goes.
        desktop_remove(&f).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        assert!(v["mcpServers"].get("nestpro").is_none());
        assert_eq!(v["mcpServers"]["files"]["command"], "fs");
        assert!(desktop_remove(&f).unwrap().contains("wasn't"));
    }

    #[test]
    fn claude_desktop_settings_that_cant_be_read_are_never_written_over() {
        let d = tmp("desktop_bad");
        let f = d.join(DESKTOP_FILE);
        std::fs::write(&f, "{ not json").unwrap();
        assert!(matches!(desktop_status(Some(&f), Path::new("x")), Desktop::Unreadable(..)));
        assert!(desktop_add(&f, Path::new("x")).unwrap_err().contains("weren't changed"));
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "{ not json");
        std::fs::write(&f, r#"{"mcpServers":[]}"#).unwrap();
        assert!(desktop_add(&f, Path::new("x")).is_err());
        assert_eq!(desktop_status(None, Path::new("x")), Desktop::NotInstalled);
    }

    #[test]
    fn claude_desktop_is_found_by_its_file_then_its_folder() {
        let d = tmp("desktop_pick");
        let store = d.join("store").join(DESKTOP_FILE);
        let plain = d.join("plain").join(DESKTOP_FILE);
        let both = [store.clone(), plain.clone()];
        assert_eq!(pick_desktop_config(&both), None);
        std::fs::create_dir_all(plain.parent().unwrap()).unwrap();
        assert_eq!(pick_desktop_config(&both), Some(plain.clone()));
        std::fs::create_dir_all(store.parent().unwrap()).unwrap();
        assert_eq!(pick_desktop_config(&both), Some(store.clone()));
        std::fs::write(&plain, "{}").unwrap();
        assert_eq!(pick_desktop_config(&both), Some(plain));
    }

    #[test]
    fn the_check_talks_to_the_server_as_an_agent_does() {
        // This program's own answers, as `nestpro mcp` gives them.
        let mut s = crate::engine::session::Session::new(crate::engine::Ctx::builtin());
        let init = crate::mcp::handle(&mut s, &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}})).unwrap();
        let list = crate::mcp::handle(&mut s, &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(init.to_string()).unwrap();
        tx.send(list.to_string()).unwrap();
        let c = read_answers(&rx, Duration::from_secs(1)).unwrap();
        assert_eq!(c.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(c.tools, crate::engine::ops::OPS.len());
        // Something that isn't MCP, silence and a server that stops are said plainly.
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send("Usage: nestpro …".into()).unwrap();
        assert!(read_answers(&rx, Duration::from_secs(1)).unwrap_err().contains("isn't MCP"));
        let (_tx, rx) = std::sync::mpsc::channel::<String>();
        assert!(read_answers(&rx, Duration::from_millis(50)).unwrap_err().contains("didn't answer"));
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        drop(tx);
        assert!(read_answers(&rx, Duration::from_secs(1)).unwrap_err().contains("stopped"));
        // A program that isn't there.
        assert!(check_server(Path::new("/no/such/nestpro"), Duration::from_secs(1)).unwrap_err().contains("didn't start"));
    }
}
