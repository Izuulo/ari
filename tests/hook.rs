use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, SystemTime};

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ari-hook-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Keep `cargo test` from popping real desktop notifications.
fn quiet_config(state: &Path) {
    let d = state.join("config/ari");
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("config.toml");
    let mut cfg = std::fs::read_to_string(&f).unwrap_or_default();
    if !cfg.contains("[notify]") {
        cfg += "\n[notify]\ndesktop = false\n";
        std::fs::write(&f, cfg).unwrap();
    }
}

fn hook(state: &Path, stdin: &[u8]) -> Output {
    quiet_config(state);
    let mut child = Command::new(env!("CARGO_BIN_EXE_ari"))
        .arg("hook")
        .env("XDG_STATE_HOME", state)
        .env("XDG_CONFIG_HOME", state.join("config"))
        .env_remove("ARI_RAW_LOG")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    child.wait_with_output().unwrap()
}

fn assert_silent(out: &Output) {
    assert!(out.status.success(), "{:?}", out.status);
    assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{out:?}");
}

fn log(state: &Path, sid: &str) -> Vec<String> {
    let p = state.join("ari/sessions").join(sid).join("events.jsonl");
    std::fs::read_to_string(p)
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect()
}

fn pre_tool(sid: &str, cmd: &str) -> Vec<u8> {
    serde_json::json!({"session_id": sid, "hook_event_name": "PreToolUse", "cwd": "/p",
        "tool_name": "Bash", "tool_input": {"command": cmd}, "tool_use_id": "toolu_1"})
    .to_string()
    .into_bytes()
}

#[test]
fn appends_one_line_silently() {
    let s = tmp("one");
    let out = hook(&s, &pre_tool("s1", "cargo build"));
    assert_silent(&out);
    let lines = log(&s, "s1");
    assert_eq!(lines.len(), 1);
    assert!(
        lines[0].contains(r#""act":"$ cargo build""#),
        "{}",
        lines[0]
    );
}

#[test]
fn garbage_input_is_ignored() {
    let s = tmp("garbage");
    for input in [&b""[..], b"not json", b"[1,2]", br#"{"session_id":"s1"}"#] {
        assert_silent(&hook(&s, input));
    }
    for sid in ["../../escape", "a/b", ""] {
        assert_silent(&hook(&s, &pre_tool(sid, "ls")));
    }
    assert!(!s.join("escape").exists());
    let sessions = s.join("ari/sessions");
    assert!(!sessions.exists() || std::fs::read_dir(&sessions).unwrap().next().is_none());
}

#[test]
fn huge_payload_stays_under_4k() {
    let s = tmp("huge");
    let raw = serde_json::json!({"session_id": "s1", "hook_event_name": "PreToolUse",
        "tool_name": "Write", "tool_input": {"file_path": "/p/a", "content": "x".repeat(5_000_000)}});
    assert_silent(&hook(&s, raw.to_string().as_bytes()));
    let lines = log(&s, "s1");
    assert_eq!(lines.len(), 1);
    assert!(lines[0].len() < 4096);
}

#[test]
fn concurrent_writers_do_not_interleave() {
    let s = tmp("concurrent");
    let handles: Vec<_> = (0..50)
        .map(|i| {
            let s = s.clone();
            std::thread::spawn(move || {
                hook(&s, &pre_tool("s1", &format!("echo {i} {}", "y".repeat(60))))
            })
        })
        .collect();
    for h in handles {
        assert_silent(&h.join().unwrap());
    }
    let lines = log(&s, "s1");
    assert_eq!(lines.len(), 50);
    for l in lines {
        serde_json::from_str::<serde_json::Value>(&l).unwrap();
    }
}

#[test]
fn session_start_writes_meta_and_prunes() {
    let s = tmp("prune");
    let old = s.join("ari/sessions/old");
    std::fs::create_dir_all(&old).unwrap();
    let f = std::fs::File::create(old.join("events.jsonl")).unwrap();
    f.set_modified(SystemTime::now() - Duration::from_secs(8 * 86_400))
        .unwrap();
    let fresh = s.join("ari/sessions/fresh");
    std::fs::create_dir_all(&fresh).unwrap();
    std::fs::write(fresh.join("events.jsonl"), "").unwrap();

    let start = serde_json::json!({"session_id": "s1", "hook_event_name": "SessionStart",
        "cwd": "/p", "source": "startup", "transcript_path": "/t.jsonl"});
    assert_silent(&hook(&s, start.to_string().as_bytes()));
    let meta: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(s.join("ari/sessions/s1/meta.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(meta["cwd"], "/p");
    assert_eq!(meta["transcript"], "/t.jsonl");
    assert!(!old.exists(), "old session should be pruned");
    assert!(fresh.exists(), "fresh session must survive");
}

#[test]
fn zero_retention_keeps_live_sessions() {
    let s = tmp("zero");
    std::fs::create_dir_all(s.join("config/ari")).unwrap();
    std::fs::write(s.join("config/ari/config.toml"), "retention_days = 0\n").unwrap();
    let live = s.join("ari/sessions/live");
    std::fs::create_dir_all(&live).unwrap();
    std::fs::write(live.join("events.jsonl"), "").unwrap();
    std::thread::sleep(Duration::from_millis(20)); // age > 0
    let start = serde_json::json!({"session_id": "s1", "hook_event_name": "SessionStart"});
    assert_silent(&hook(&s, start.to_string().as_bytes()));
    assert!(live.exists(), "a session active seconds ago must survive");
}

#[test]
fn unwritable_state_dir_is_silent() {
    let s = tmp("ro");
    std::fs::write(s.join("ari"), "a file, not a dir").unwrap();
    assert_silent(&hook(&s, &pre_tool("s1", "ls")));
}

#[test]
fn first_event_writes_meta_once() {
    let s = tmp("meta-first");
    assert_silent(&hook(&s, &pre_tool("s1", "ls")));
    let meta = s.join("ari/sessions/s1/meta.json");
    let first = std::fs::read_to_string(&meta).unwrap();
    assert!(first.contains(r#""cwd":"/p""#), "{first}");
    let start =
        serde_json::json!({"session_id": "s1", "hook_event_name": "SessionStart", "cwd": "/other"});
    assert_silent(&hook(&s, start.to_string().as_bytes()));
    assert_eq!(std::fs::read_to_string(&meta).unwrap(), first);
}

fn hook_args(state: &Path, args: &[&str], stdin: &[u8]) -> Output {
    quiet_config(state);
    let mut child = Command::new(env!("CARGO_BIN_EXE_ari"))
        .arg("hook")
        .args(args)
        .env("XDG_STATE_HOME", state)
        .env("XDG_CONFIG_HOME", state.join("config"))
        .env_remove("ARI_RAW_LOG")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    child.wait_with_output().unwrap()
}

fn start(sid: &str) -> Vec<u8> {
    serde_json::json!({"session_id": sid, "hook_event_name": "SessionStart", "cwd": "/p"})
        .to_string()
        .into_bytes()
}

#[test]
fn agent_flag_lands_in_meta() {
    let s = tmp("agent");
    assert_silent(&hook_args(&s, &["--agent", "codex"], &start("s1")));
    let dir = s.join("ari/sessions/s1");
    let meta: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("meta.json")).unwrap()).unwrap();
    assert_eq!(meta["agent"], "codex");
    assert_eq!(ari_cli::app::of(&dir), ari_cli::app::App::Codex);
}

#[test]
fn no_flag_and_unknown_flag_mean_claude() {
    let s = tmp("noagent");
    for (sid, args) in [("a", &[][..]), ("b", &["--agent", "nope"][..])] {
        assert_silent(&hook_args(&s, args, &start(sid)));
        assert_eq!(log(&s, sid).len(), 1);
        assert_eq!(
            ari_cli::app::of(&s.join("ari/sessions").join(sid)),
            ari_cli::app::App::Claude
        );
    }
    let dir = s.join("ari/sessions/old");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("meta.json"), r#"{"cwd":"/p"}"#).unwrap();
    assert_eq!(ari_cli::app::of(&dir), ari_cli::app::App::Claude);
}

#[test]
fn notifications_on_with_no_notifier_stay_silent() {
    let s = tmp("notify-on");
    let empty = s.join("emptybin");
    std::fs::create_dir_all(&empty).unwrap();
    let run = |stdin: &[u8]| {
        // Not through quiet_config: notifications stay on, but no notifier is on PATH.
        let mut child = Command::new(env!("CARGO_BIN_EXE_ari"))
            .arg("hook")
            .env("XDG_STATE_HOME", &s)
            .env("XDG_CONFIG_HOME", s.join("config"))
            .env("PATH", &empty)
            .env_remove("ARI_RAW_LOG")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin).unwrap();
        child.wait_with_output().unwrap()
    };
    let prompt = serde_json::json!({"session_id": "s1", "hook_event_name": "UserPromptSubmit",
        "cwd": "/p", "prompt": "go"});
    assert_silent(&run(prompt.to_string().as_bytes()));
    let fail = serde_json::json!({"session_id": "s1", "hook_event_name": "PostToolUseFailure",
        "cwd": "/p", "tool_name": "Bash", "tool_input": {"command": "cargo build"},
        "tool_use_id": "toolu_1", "error": "boom"});
    for _ in 0..3 {
        assert_silent(&run(fail.to_string().as_bytes()));
    }
    let seen = std::fs::read_to_string(s.join("ari/sessions/s1/notify.json")).unwrap();
    assert!(seen.contains(r#""fired":"stuck""#), "{seen}");
}

fn quality_lines(state: &Path) -> Vec<String> {
    std::fs::read_to_string(state.join("ari/quality.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect()
}

fn ev_bytes(v: serde_json::Value) -> Vec<u8> {
    v.to_string().into_bytes()
}

#[test]
fn stop_records_a_quality_summary() {
    let s = tmp("quality-stop");
    let base = serde_json::json!({"session_id": "s1", "cwd": "/p"});
    let with = |extra: serde_json::Value| {
        let mut v = base.clone();
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        ev_bytes(v)
    };
    for p in [
        with(serde_json::json!({"hook_event_name": "UserPromptSubmit", "prompt": "fix it"})),
        with(
            serde_json::json!({"hook_event_name": "PostToolUse", "tool_name": "Read",
            "tool_input": {"file_path": "/p/a.rs"}, "tool_use_id": "toolu_1"}),
        ),
        with(
            serde_json::json!({"hook_event_name": "PostToolUse", "tool_name": "Edit",
            "tool_input": {"file_path": "/p/a.rs", "old_string": "a", "new_string": "b"},
            "tool_use_id": "toolu_2"}),
        ),
        with(serde_json::json!({"hook_event_name": "Stop"})),
    ] {
        assert_silent(&hook(&s, &p));
    }
    let lines = quality_lines(&s);
    assert_eq!(lines.len(), 1, "{lines:?}");
    let v: serde_json::Value = serde_json::from_str(&lines[0]).unwrap();
    assert_eq!(
        (&v["id"], &v["turns"], &v["reads"], &v["edits"], &v["model"]),
        (
            &serde_json::json!("s1"),
            &serde_json::json!(1),
            &serde_json::json!(1),
            &serde_json::json!(1),
            &serde_json::json!("claude")
        )
    );
    assert!(!lines[0].contains("fix it") && !lines[0].contains("a.rs"));
    let sub = with(serde_json::json!({"hook_event_name": "Stop", "agent_id": "ab1"}));
    assert_silent(&hook(&s, &sub));
    assert_eq!(quality_lines(&s).len(), 1);
    assert_silent(&hook(
        &s,
        &with(serde_json::json!({"hook_event_name": "SessionEnd"})),
    ));
    assert_eq!(quality_lines(&s).len(), 2);
}

#[test]
fn session_start_compacts_quality_history() {
    let s = tmp("quality-compact");
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    std::fs::create_dir_all(s.join("ari")).unwrap();
    let text = format!(
        "{{\"id\":\"old\",\"t\":1}}\n{{\"id\":\"s9\",\"t\":{}}}\n{{\"id\":\"s9\",\"t\":{now}}}\n",
        now - 1000
    );
    std::fs::write(s.join("ari/quality.jsonl"), text).unwrap();
    let start = ev_bytes(
        serde_json::json!({"session_id": "s2", "hook_event_name": "SessionStart", "cwd": "/p"}),
    );
    assert_silent(&hook(&s, &start));
    let lines = quality_lines(&s);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("\"s9\""));
}

/// An older Claude Code (2.1.100 and 2.1.250 do, 2.1.354 doesn't) refuses a whole hooks file over
/// one event it doesn't know (DECISIONS D35), so newer events have files of their own, named after the version adding them.
#[test]
fn newer_events_stay_out_of_the_main_hooks_file() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |p: &str| -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(root.join(p)).unwrap()).unwrap()
    };
    let events = |p: &str| -> Vec<String> {
        let v = read(p);
        let map = v["hooks"].as_object().unwrap();
        for (e, groups) in map {
            let cmd = &groups[0]["hooks"][0]["command"];
            assert_eq!(
                cmd, "command -v ari >/dev/null 2>&1 && ari hook || true",
                "{e}"
            );
        }
        map.keys().cloned().collect()
    };
    let main = events("hooks/hooks.json");
    assert_eq!(main.len(), 17);
    let newer = [
        ("2.1.89", "PermissionDenied"),
        ("2.1.251", "PostModelSwitch"),
        ("2.1.335", "Interrupt"),
    ];
    let listed: Vec<String> = newer
        .iter()
        .map(|(v, _)| format!("./hooks/since-{v}.json"))
        .collect();
    assert_eq!(
        read(".claude-plugin/plugin.json")["hooks"],
        serde_json::json!(listed)
    );
    for ((v, e), path) in newer.iter().zip(&listed) {
        assert_eq!(events(path), [*e], "{v}");
        assert!(!main.contains(&e.to_string()), "{e}");
    }
    let files = std::fs::read_dir(root.join("hooks")).unwrap().count();
    assert_eq!(files, 1 + newer.len(), "every file is listed");
}
