//! `ari demo`: replay a bundled real session in the panel. No Claude, no state dir, no network.

use crate::app::App;
use crate::bar::Extras;
use crate::config::{Config, Look, Surface};
use crate::event::Event;
use crate::panel::{self, View};
use crate::state::{State, Verdict};
use crate::tokens::{self, Ledger, TokenCache};
use crate::usage::{Limit, Usage};
use crate::{config, hub, replay, simple, theme, watch};
use ratatui::layout::Alignment;
use std::time::Instant;

/// One bundled session: its hook events, transcripts and the label shown for its prompt.
pub struct Rec {
    raw: &'static str,
    main: &'static str,
    agents: &'static [(&'static str, &'static str)],
    label: &'static str,
}

pub const STUCK: Rec = Rec {
    raw: include_str!("../fixtures/stuck/raw.jsonl"),
    main: include_str!("../fixtures/stuck/transcript.jsonl"),
    agents: &[
        (
            "ab57dcf04590c7026",
            include_str!("../fixtures/stuck/subagents/agent-ab57dcf04590c7026.jsonl"),
        ),
        (
            "abb5727de68e884cc",
            include_str!("../fixtures/stuck/subagents/agent-abb5727de68e884cc.jsonl"),
        ),
    ],
    // Shown instead of the fixture's long scripted prompt.
    label: "calculator fix",
};

const TEAM: Rec = Rec {
    raw: include_str!("../fixtures/team/raw.jsonl"),
    main: include_str!("../fixtures/team/transcript.jsonl"),
    agents: &[
        (
            "a824e787b00414e69",
            include_str!("../fixtures/team/subagents/agent-a824e787b00414e69.jsonl"),
        ),
        (
            "aef0690b3f85a62dc",
            include_str!("../fixtures/team/subagents/agent-aef0690b3f85a62dc.jsonl"),
        ),
    ],
    label: "team",
};

pub fn events(rec: &Rec) -> Vec<Event> {
    replay::parse(rec.raw)
}

/// The bundled session as `app` would report it: only the hook events it sends, and no
/// Claude-only tools (task list, tool search).
pub fn events_for(rec: &Rec, app: App) -> Vec<Event> {
    let sent: &[&str] = match app {
        App::Claude => return events(rec),
        App::Codex => &[
            "SessionStart",
            "SessionEnd",
            "UserPromptSubmit",
            "PreToolUse",
            "PostToolUse",
            "PostToolUseFailure",
            "PermissionRequest",
            "Stop",
            "SubagentStart",
            "SubagentStop",
        ],
        // dsh's Claude Code hook bridge: seven events; failures arrive as PostToolUse.
        App::Dsh => &[
            "SessionStart",
            "UserPromptSubmit",
            "PreToolUse",
            "PostToolUse",
            "PostToolUseFailure",
            "Stop",
            "SubagentStart",
            "SubagentStop",
        ],
    };
    let claude_only = ["TaskCreate", "TaskUpdate", "ToolSearch"];
    events(rec)
        .into_iter()
        .filter(|e| sent.contains(&e.e.as_str()))
        .filter(|e| !e.tool.as_deref().is_some_and(|t| claude_only.contains(&t)))
        .collect()
}

fn scaled(l: &Ledger, f: f64) -> Ledger {
    let s = |n: u64| (n as f64 * f) as u64;
    Ledger {
        input: s(l.input),
        cache_write: s(l.cache_write),
        cache_read: s(l.cache_read),
        output: s(l.output),
        requests: (l.requests as f64 * f).ceil() as u32,
        by_model: l.by_model.clone(),
        ..Default::default()
    }
}

/// State, usage and extras `progress_ms` into the bundled session, and the virtual clock.
/// Usage, tokens and rate limits are synthetic here: the fixture was recorded with `claude -p`,
/// which runs no statusline. The 5h window barely moves for a 40-second Haiku session, so there
/// is no pace warning to show.
pub fn frame_at(rec: &Rec, events: &[Event], progress_ms: u64) -> (State, Usage, Extras, u64) {
    frame_for(rec, App::Claude, events, progress_ms)
}

/// `frame_at` with only the numbers `app` gives ARI: Codex has context, tokens and limits but
/// no cost (and no per-subagent tokens); dsh has none.
pub fn frame_for(
    rec: &Rec,
    app: App,
    events: &[Event],
    progress_ms: u64,
) -> (State, Usage, Extras, u64) {
    let (st, u, mut x, now) = claude_frame(rec, events, progress_ms);
    x.app = app;
    match app {
        App::Claude => (st, u, x, now),
        App::Codex => {
            let model = "gpt-5.5-codex";
            let u = Usage {
                model: Some(model.into()),
                ctx_size: Some(272_000),
                window: Some(272_000),
                ctx_used: u.ctx_pct.map(|p| (p * 2720.0) as u64),
                cost_usd: None,
                api_duration_ms: None,
                ..u
            };
            let main = x.tokens.take().map(|c| c.main).unwrap_or_default();
            let mut main = Ledger {
                input: main.input + main.cache_write,
                cache_write: 0,
                last_model: Some(model.into()),
                ..main
            };
            let per_model = tokens::ModelTokens {
                input: main.input,
                cache_write: 0,
                cache_read: main.cache_read,
                output: main.output,
            };
            main.by_model = [(model.to_string(), per_model)].into();
            x.tokens = Some(TokenCache {
                main,
                ..Default::default()
            });
            (st, u, x, now)
        }
        App::Dsh => {
            x.tokens = None;
            (st, Usage::default(), x, now)
        }
    }
}

fn claude_frame(rec: &Rec, events: &[Event], progress_ms: u64) -> (State, Usage, Extras, u64) {
    let t0 = events.first().map_or(0, |e| e.t);
    let span = events.last().map_or(1, |e| e.t - t0).max(1);
    let progress = progress_ms.min(span);
    let now = t0 + progress;
    let f = progress as f64 / span as f64;

    let mut st = State::default();
    for ev in events.iter().take_while(|e| e.t <= now) {
        st.apply(ev);
    }
    st.label = Some(rec.label.into());

    let u = Usage {
        ctx_pct: Some(8.0 + 26.0 * f),
        ctx_size: Some(200_000),
        window: Some(200_000),
        ctx_used: Some(((8.0 + 26.0 * f) * 2000.0) as u64),
        five_h: Some(Limit {
            pct: 22.0 + f,
            resets_at: (t0 + 2 * 3_600_000 + 10 * 60_000) / 1000,
        }),
        seven_d: Some(Limit {
            pct: 18.0,
            resets_at: (t0 + 4 * 86_400_000) / 1000,
        }),
        cost_usd: Some(0.12 * f),
        duration_ms: Some(progress),
        api_duration_ms: Some(progress * 3 / 4),
        ..Default::default()
    };
    let mut cache = TokenCache {
        main: scaled(&tokens::ledger_from(rec.main), f),
        ..Default::default()
    };
    for (id, text) in rec.agents {
        if let Some(a) = st.agents.iter().find(|a| a.id == *id) {
            let share = if a.done { 1.0 } else { 0.5 };
            cache
                .agents
                .insert((*id).into(), scaled(&tokens::ledger_from(text), share));
        }
    }
    let x = Extras {
        tokens: Some(cache),
        ..Default::default()
    };
    (st, u, x, now)
}

fn span(events: &[Event]) -> u64 {
    match (events.first(), events.last()) {
        (Some(a), Some(b)) => b.t - a.t,
        _ => 0,
    }
}

pub fn run(args: &[String]) -> ! {
    let mut cfg = config::load();
    let mut speed = 1.5_f64;
    let mut once = false;
    let mut app = App::Claude;
    let mut team = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--ascii" => cfg.ascii = true,
            "--codex" => app = App::Codex,
            "--deepseek" => app = App::Dsh,
            "--team" => team = true,
            "--once" => once = true,
            "--speed" => match it
                .next()
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|s| *s > 0.0)
            {
                Some(s) => speed = s,
                None => fail("--speed needs a positive number"),
            },
            other => fail(&format!(
                "unknown option {other} (try --team, --codex, --deepseek, --speed <x>, --ascii, --once)"
            )),
        }
    }
    if team && app != App::Claude {
        fail("--team replays a Claude Code session; drop --codex/--deepseek");
    }
    let rec = if team { &TEAM } else { &STUCK };
    cfg.bell = false;
    // Another app's demo shows that app's colours unless a theme was picked.
    if app != App::Claude && cfg.theme == "default" {
        cfg.theme = "auto".into();
    }
    let pal = (app != App::Claude).then(|| theme::Palette::for_app(&cfg, app));
    let paint = |lines| match &pal {
        Some(p) => theme::lines(lines, p),
        None => lines,
    };
    let events = events_for(rec, app);
    let total = span(&events);
    if once || !std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        // Scripts and pipes always get the full view.
        cfg.view = config::Views::default();
        let (st, u, x, now) = frame_for(rec, app, &events, total);
        let width = std::env::var("COLUMNS")
            .ok()
            .and_then(|c| c.parse().ok())
            .unwrap_or(80);
        let lines = panel::lines(
            &st,
            &u,
            &x,
            &cfg,
            View::default(),
            now,
            &panel::local_hhmm(now),
            width,
            u16::MAX,
            false,
        );
        println!("{}", panel::to_plain(&lines));
        std::process::exit(0)
    }
    start_look(&mut cfg);
    let mut progress = 0.0_f64;
    let mut last = Instant::now();
    let color = std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty());
    let first = View {
        keys: true,
        ..Default::default()
    };
    let result = watch::run_tui(first, |view, _tab, w, h| {
        // The demo replays with defaults; it has no settings screen.
        view.settings = None;
        take_look(view, &mut cfg);
        if let Some(id) = view.toggle.take().and_then(|k| config::BOX_KEYS.get(k)) {
            cfg.set_panel(id, !cfg.panel_on(id));
        }
        view.look = look_of(view, &cfg);
        let (st, u, x, now) = frame_for(rec, app, &events, progress as u64);
        progress += last.elapsed().as_secs_f64()
            * 1000.0
            * pace(st.verdict_with(cfg.thresholds.stuck_repeats), speed);
        last = Instant::now();
        let progress = progress as u64;
        let clock = panel::local_hhmm(now);
        let animating = progress < total || st.turn_active || simple::moving(view.look, &st, now);
        if let Some(hv) = view.hub.filter(|_| hub::fit(w, h) != hub::Fit::TooSmall) {
            let i = hub::Input {
                st: &st,
                u: &u,
                x: &x,
                cfg: &cfg,
                now,
                clock: &clock,
            };
            let lines = hub::lines(&i, &hv, w, h, color);
            let lines = if cfg.ascii {
                crate::ascii::map_lines(lines)
            } else {
                lines
            };
            return (
                paint(lines),
                animating,
                Alignment::Left,
                None,
                Some(st.agents.len().max(1)),
            );
        }
        // The simple views name their own keys.
        let footer = (view.recap || cfg.view.watch == Look::Full)
            .then(|| panel::footer(view, &cfg, None, None, w, color));
        let room = h.saturating_sub(footer.is_some() as u16);
        let mut lines = panel::lines(&st, &u, &x, &cfg, *view, now, &clock, w, room, color);
        lines.extend(footer);
        (paint(lines), animating, Alignment::Left, None, None)
    });
    if let Err(e) = result {
        fail(&e.to_string());
    }
    std::process::exit(0)
}

/// The demo has no `hub --all`, so that screen shares the hub's view (and `a` does nothing).
fn surface(view: &View) -> Option<Surface> {
    watch::surface(view, false).map(|s| {
        if s == Surface::HubAll {
            Surface::Hub
        } else {
            s
        }
    })
}

fn look_of(view: &View, cfg: &Config) -> Look {
    surface(view).map_or(Look::Full, |s| cfg.view.get(s))
}

/// The demo opens on the sky; in memory only, never saved.
fn start_look(cfg: &mut Config) {
    cfg.view = config::Views {
        watch: Look::Constellation,
        hub: Look::Constellation,
        hub_all: Look::Constellation,
    };
}

/// `v`: advance the screen's view in memory. The demo never touches `config.toml`.
fn take_look(view: &mut View, cfg: &mut Config) {
    if std::mem::take(&mut view.next_look)
        && let Some(s) = surface(view)
    {
        cfg.view.bump(s);
    }
}

/// Replay speed for a frame showing `v`: trouble plays at most at real time, STUCK slower
/// still, so a viewer can read what went wrong before the replay moves on.
fn pace(v: Verdict, speed: f64) -> f64 {
    match v {
        Verdict::Stuck => speed.min(0.4),
        Verdict::Retrying | Verdict::NeedsYou => speed.min(1.0),
        _ => speed,
    }
}

fn fail(msg: &str) -> ! {
    eprintln!("ari demo: {msg}");
    std::process::exit(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dwells_on_trouble() {
        assert_eq!(pace(Verdict::OnTrack, 2.5), 2.5);
        assert_eq!(pace(Verdict::Retrying, 2.5), 1.0);
        assert_eq!(pace(Verdict::Stuck, 2.5), 0.4);
        assert_eq!(pace(Verdict::Stuck, 0.2), 0.2, "never faster than asked");
    }

    #[test]
    fn replays_the_story() {
        let evs = events(&STUCK);
        let (st, ..) = frame_at(&STUCK, &evs, 0);
        assert_eq!(st.verdict(), Verdict::Idle);
        let at = |p: fn(&Event) -> bool| evs.iter().filter(move |e| p(e)).map(|e| e.t - evs[0].t);
        let fails: Vec<u64> = at(|e| e.ok == Some(false)).collect();
        assert_eq!(fails.len(), 3, "the same test fails three times");
        let verdict = |ms| {
            let (st, ..) = frame_at(&STUCK, &evs, ms);
            st.verdict()
        };
        assert_eq!(verdict(fails[0]), Verdict::Retrying);
        assert_eq!(verdict(fails[2]), Verdict::Stuck);
        let asked = at(|e| e.e == "PermissionRequest").next().unwrap();
        assert_eq!(verdict(asked + 1000), Verdict::NeedsYou);
        let mut passed = at(|e| e.ok == Some(true) && e.tool.as_deref() == Some("Bash"));
        assert_eq!(verdict(passed.next_back().unwrap()), Verdict::OnTrack);
        let (st, u, x, _) = frame_at(&STUCK, &evs, u64::MAX);
        assert_eq!(st.verdict(), Verdict::Done);
        assert_eq!(st.tasks_done(), (4, 4));
        assert_eq!(st.agents.iter().filter(|a| a.done).count(), 2);
        assert!(u.cost_usd.unwrap() > 0.11 && x.tokens.unwrap().total().total() > 400_000);
        assert!(x.burn_eta.is_none(), "no pace warning for a short session");
    }

    /// The third failure of the same test turns the verdict to STUCK.
    fn reaches_stuck(evs: &[Event], app: App) -> bool {
        let t0 = evs[0].t;
        evs.iter()
            .filter(|e| e.ok == Some(false))
            .nth(2)
            .is_some_and(|e| frame_for(&STUCK, app, evs, e.t - t0).0.verdict() == Verdict::Stuck)
    }

    #[test]
    fn codex_demo_shows_what_codex_gives() {
        let evs = events_for(&STUCK, App::Codex);
        assert!(
            evs.iter()
                .all(|e| e.e != "TaskCreated" && e.tool.as_deref() != Some("TaskCreate"))
        );
        let (st, u, x, now) = frame_for(&STUCK, App::Codex, &evs, u64::MAX);
        assert_eq!(
            st.verdict(),
            Verdict::Done,
            "no task list, and the turn ended cleanly"
        );
        assert!(reaches_stuck(&evs, App::Codex));
        assert_eq!(x.app, App::Codex);
        assert!(u.ctx_pct.is_some() && u.five_h.is_some());
        assert_eq!(u.cost_usd, None, "no dollars for Codex");
        let t = x.tokens.as_ref().unwrap();
        assert!(t.main.total() > 0 && t.agents.is_empty());
        assert_eq!(
            t.main.by_model.keys().collect::<Vec<_>>(),
            ["gpt-5.5-codex"]
        );
        let out = panel::to_plain(&panel::lines(
            &st,
            &u,
            &x,
            &config::Config::default(),
            View::default(),
            now,
            "12:00",
            100,
            60,
            false,
        ));
        assert!(out.contains("Codex"), "{out}");
        assert!(!out.contains("claude-haiku"), "{out}");
    }

    #[test]
    fn deepseek_demo_has_no_numbers_or_permission_prompts() {
        let evs = events_for(&STUCK, App::Dsh);
        assert!(evs.iter().all(|e| e.e != "PermissionRequest"));
        assert!(
            evs.iter().any(|e| e.ok == Some(false)),
            "failures still show"
        );
        let (st, u, x, now) = frame_for(&STUCK, App::Dsh, &evs, u64::MAX);
        assert_eq!(st.verdict(), Verdict::Done);
        assert!(reaches_stuck(&evs, App::Dsh));
        assert_eq!(u, Usage::default());
        assert!(x.tokens.is_none());
        let out = panel::to_plain(&panel::lines(
            &st,
            &u,
            &x,
            &config::Config::default(),
            View::default(),
            now,
            "12:00",
            100,
            60,
            false,
        ));
        // `$ ` is a shell command in the commands section; a price is `$` then a digit.
        let priced = out
            .split('$')
            .skip(1)
            .any(|s| s.starts_with(|c: char| c.is_ascii_digit()));
        assert!(out.contains("DeepSeek") && !priced, "{out}");
    }

    #[test]
    fn team_replay_has_messages_and_helpers() {
        let evs = replay::parse(TEAM.raw);
        let (st, ..) = frame_at(&TEAM, &evs, u64::MAX);
        assert!(
            st.messages.len() >= 2,
            "the fixture holds two SendMessage calls with a recipient"
        );
        assert!(st.agents.iter().filter(|a| a.id != "main").count() >= 2);
        assert_eq!(st.verdict(), Verdict::Done, "the replay reaches its end");
    }

    #[test]
    fn demo_look_starts_in_the_sky_and_cycles_in_memory() {
        let mut cfg = Config::default();
        start_look(&mut cfg);
        assert_eq!(cfg.view.watch, Look::Constellation);
        let mut v = View {
            next_look: true,
            ..Default::default()
        };
        take_look(&mut v, &mut cfg);
        assert_eq!(cfg.view.watch, Look::Full);
        assert!(!v.next_look);
    }

    #[test]
    fn tiny_terminal() {
        let evs = events(&STUCK);
        let (st, u, x, now) = frame_at(&STUCK, &evs, 20_000);
        for (w, h) in [(30, 10), (12, 4), (5, 2)] {
            let lines = panel::lines(
                &st,
                &u,
                &x,
                &config::Config::default(),
                View::default(),
                now,
                "12:00",
                w,
                h,
                false,
            );
            assert!(lines.iter().all(|l| l.width() <= w as usize));
        }
    }
}
