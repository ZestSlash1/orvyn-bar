//! Which Claude Code sessions are at work. Reads only each session's title and whether its last turn has ended;
//! nothing anyone wrote leaves this file. Set `"claude": false` in the settings to turn it off.
use crate::state::{self, Agent, Topic};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const TAIL: u64 = 160 * 1024;
const RECENT: Duration = Duration::from_secs(30 * 60);
/// A tool may run quietly for minutes. After this long without a word, the session has stopped.
const QUIET: Duration = Duration::from_secs(5 * 60);

/// The title, and whether the last turn has ended.
fn parse(text: &str) -> Option<(String, bool)> {
    let (mut title, mut folder, mut ended) = (None::<String>, None::<String>, None::<bool>);
    for line in text.lines().rev() {
        let Ok(entry) = serde_json::from_str::<Value>(line) else { continue };
        if entry["isSidechain"] == true {
            continue;
        }
        if folder.is_none() {
            folder = entry["cwd"].as_str().and_then(|c| c.rsplit(['\\', '/']).next()).map(String::from);
        }
        match entry["type"].as_str().unwrap_or("") {
            "custom-title" if title.is_none() => title = entry["customTitle"].as_str().map(String::from),
            "ai-title" if title.is_none() => title = entry["aiTitle"].as_str().map(String::from),
            "assistant" if ended.is_none() => {
                ended = Some(matches!(entry["message"]["stop_reason"].as_str(), Some("end_turn" | "stop_sequence" | "refusal")));
            }
            "user" if ended.is_none() && entry["isMeta"] != true => {
                ended = Some(entry["message"]["content"].to_string().contains("[Request interrupted by user"));
            }
            _ => {}
        }
        if title.is_some() && folder.is_some() && ended.is_some() {
            break;
        }
    }
    Some((title.or(folder)?, ended.unwrap_or(true)))
}

fn tail(path: &Path) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(TAIL))).ok()?;
    let mut raw = Vec::new();
    file.read_to_end(&mut raw).ok()?;
    Some(String::from_utf8_lossy(&raw).into_owned())
}

type Seen = HashMap<PathBuf, (SystemTime, Option<(String, bool)>)>;

fn sessions(root: &Path, seen: &mut Seen) -> Vec<Agent> {
    let now = SystemTime::now();
    let mut found = Vec::new();
    let mut still = Seen::new();
    for file in fs::read_dir(root).into_iter().flatten().flatten().filter_map(|p| fs::read_dir(p.path()).ok()).flatten().flatten() {
        let path = file.path();
        let Some(changed) = file.metadata().ok().and_then(|m| m.modified().ok()) else { continue };
        let age = now.duration_since(changed).unwrap_or_default();
        if path.extension().is_none_or(|e| e != "jsonl") || age > RECENT {
            continue;
        }
        // Only files that changed are read again.
        let session = match seen.remove(&path) {
            Some((at, session)) if at == changed => session,
            _ => tail(&path).and_then(|t| parse(&t)),
        };
        if let Some((title, ended)) = &session {
            found.push((age, Agent { title: title.clone(), working: !ended && age < QUIET, age: age.as_secs() / 60 }));
        }
        still.insert(path, (changed, session));
    }
    *seen = still;
    found.sort_by_key(|(age, a)| (!a.working, *age));
    found.into_iter().take(6).map(|(_, a)| a).collect()
}

pub fn watch() {
    let root = PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(".claude\\projects");
    super::spawn("claude", move || {
        let mut seen = Seen::new();
        loop {
            let wanted = root.is_dir() && crate::config::get().claude;
            let list = if wanted { sessions(&root, &mut seen) } else { vec![] };
            state::put(Topic::Agents, list, |s| &mut s.agents);
            std::thread::sleep(Duration::from_secs(if wanted { 3 } else { 30 }));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_works_until_its_turn_ends() {
        let title = r#"{"type":"ai-title","aiTitle":"Fix login"}"#;
        let ask = r#"{"type":"user","cwd":"C:\\code\\shop","message":{"content":"hi"}}"#;
        let tool = r#"{"type":"assistant","message":{"stop_reason":"tool_use"}}"#;
        let end = r#"{"type":"assistant","message":{"stop_reason":"end_turn"}}"#;
        let stop = r#"{"type":"user","message":{"content":"[Request interrupted by user]"}}"#;
        let side = r#"{"type":"assistant","isSidechain":true,"message":{"stop_reason":"end_turn"}}"#;
        let of = |lines: &[&str]| parse(&lines.join("\n"));
        assert_eq!(of(&[title, ask]), Some(("Fix login".into(), false)));
        assert_eq!(of(&[title, ask, tool]), Some(("Fix login".into(), false)));
        assert_eq!(of(&[title, ask, tool, side]), Some(("Fix login".into(), false)));
        assert_eq!(of(&[ask, end]), Some(("shop".into(), true)));
        assert_eq!(of(&[ask, tool, stop]), Some(("shop".into(), true)));
        assert_eq!(of(&["not json"]), None);
    }
}
