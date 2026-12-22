//! The compact statusline row. Pure: state + usage + config + clock → one string.

use crate::config::Config;
use crate::state::{State, Verdict};
use crate::tokens::TokenCache;
use crate::usage::{Limit, Usage};

pub const SPINNER: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
const DEFAULT_WIDTH: usize = 120;

/// What the transcripts and rate-limit history add on top of state + usage (M3).
#[derive(Clone, Debug, Default)]
pub struct Extras {
    pub tokens: Option<TokenCache>,
    /// ms until the 5h limit at the current pace, only when that's before it resets.
    pub burn_eta: Option<u64>,
    /// ms until the 7d limit at the current pace, only when that's before it resets.
    pub week_eta: Option<u64>,
    /// How long ago the session's transcript last changed: a sign of life without hooks.
    pub transcript_age_ms: Option<u64>,
    /// Turns until context auto-compacts at the current growth.
    pub compacts_in: Option<u32>,
    /// Files another live session is editing too.
    pub conflicts: Vec<crate::conflicts::Conflict>,
    /// `ari recap --since prompt`, built only while the panel shows it.
    pub recap: Option<crate::recap::Recap>,
    /// A Markdown plan's checkboxes, when there's no task list.
    pub plan: Option<crate::state::PlanFile>,
    /// The session's recent limit/context/cost samples, oldest first (panel only).
    pub samples: Vec<crate::burn::Sample>,
    /// The session's app; a label shows for any but Claude Code.
    pub app: crate::app::App,
    /// The branch the session's folder is on (statusline only, when shown).
    pub branch: Option<String>,
    /// The session repo's branch, commits and PRs (panel only, fetched in the background).
    pub git: Option<crate::git::Git>,
    /// `ari hub --all`: each live session's repo, in place of `git`.
    pub repos: Vec<crate::git::Repo>,
    /// `ari hub --all`: each session's checkbox plan file, by session key, in place of `plan`.
    pub plans: Vec<(String, crate::state::PlanFile)>,
    /// Rates worse than the user's usual on this model (panel only).
    pub quality: Vec<crate::quality::Deviation>,
}

/// Forecasts are only worth showing this close.
pub const COMPACT_SOON: u32 = 10;

/// A session without hook events whose transcript moved this recently is working.
pub const ACTIVE_MS: u64 = 20_000;

impl Extras {
    pub fn looks_active(&self) -> bool {
        self.transcript_age_ms.is_some_and(|a| a < ACTIVE_MS)
    }
}

/// `950`, `12.4k`, `142k`, `6.2M`.
pub fn fmt_tokens(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..10_000 => format!("{:.1}k", n as f64 / 1e3),
        10_000..1_000_000 => format!("{}k", n / 1000),
        _ => format!("{:.1}M", n as f64 / 1e6),
    }
}

pub fn spinner(now_ms: u64) -> char {
    SPINNER[(now_ms / 100 % 10) as usize]
}

/// `n` cells, `frac` of them filled, rounded.
pub fn cells(frac: f64, n: usize, full: char, empty: char) -> String {
    let filled = ((frac.clamp(0.0, 1.0) * n as f64).round() as usize).min(n);
    std::iter::repeat_n(full, filled)
        .chain(std::iter::repeat_n(empty, n - filled))
        .collect()
}

/// `↺1h40m`, `↺4d`, `↺12m`.
pub fn countdown(resets_at_s: u64, now_ms: u64) -> String {
    let secs = resets_at_s.saturating_sub(now_ms / 1000);
    let (d, h, m) = (secs / 86_400, secs / 3600 % 24, secs / 60 % 60);
    if d > 0 {
        format!("↺{d}d")
    } else if h > 0 {
        format!("↺{h}h{m:02}m")
    } else {
        format!("↺{m}m")
    }
}

/// ANSI SGR code per verdict. NEEDS YOU flips to reverse video: the loudest state.
pub fn verdict_color(v: Verdict) -> &'static str {
    match v {
        Verdict::NeedsYou => "1;7;35",
        Verdict::Blocked => "1;31",
        Verdict::Stuck | Verdict::Retrying => "1;33",
        Verdict::OnTrack => "1;32",
        Verdict::Done => "1;36",
        Verdict::Idle => "2",
    }
}

pub fn level_color(pct: f64, cfg: &Config) -> &'static str {
    if pct >= cfg.thresholds.ctx_crit as f64 {
        "31"
    } else if pct >= cfg.thresholds.ctx_warn as f64 {
        "33"
    } else {
        "32"
    }
}

pub fn paint(color: bool, code: &str, s: &str) -> String {
    if color {
        format!("\x1b[{code}m{s}\x1b[0m")
    } else {
        s.to_string()
    }
}

pub fn visible_width(s: &str) -> usize {
    let mut n = 0;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            // CSI: ESC [ params... final byte in @..~
            if chars.next() == Some('[') {
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
        } else {
            n += 1;
        }
    }
    n
}

/// Sparkline of `values`, min..max mapped onto `▁`..`█`; flat series are all `▇`.
pub fn spark(values: &[f64]) -> String {
    let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    values
        .iter()
        .map(|v| {
            if hi > lo {
                let i = ((v - lo) / (hi - lo) * 7.0) as usize;
                "▁▂▃▄▅▆▇█".chars().nth(i.min(7)).unwrap_or('█')
            } else {
                '▇'
            }
        })
        .collect()
}

/// Accounts differ per app: "Claude 5h 40% · Codex 5h 12%". Apps with no shown limit are left out.
pub fn app_limits(
    limits: &[(String, Option<Limit>, Option<Limit>)],
    now_ms: u64,
    cfg: &Config,
    color: bool,
) -> Option<String> {
    let apps: Vec<String> = limits
        .iter()
        .filter_map(|(app, five, seven)| {
            let parts: Vec<String> = [("5h", five), ("7d", seven)]
                .into_iter()
                .filter(|(n, l)| l.is_some() && cfg.shows(n))
                .map(|(n, l)| limit(n, *l, now_ms, cfg, color))
                .collect();
            let name = app.split(' ').next().unwrap_or(app);
            (!parts.is_empty()).then(|| format!("{name} {}", parts.join(" ")))
        })
        .collect();
    (!apps.is_empty()).then(|| apps.join(" · "))
}

fn limit(name: &str, l: Option<Limit>, now_ms: u64, cfg: &Config, color: bool) -> String {
    match l {
        Some(l) => {
            let pct = paint(color, level_color(l.pct, cfg), &format!("{:.0}%", l.pct));
            if l.resets_at > 0 && cfg.shows("resets") {
                format!("{name} {pct} {}", countdown(l.resets_at, now_ms))
            } else {
                format!("{name} {pct}")
            }
        }
        None => format!("{name} —"),
    }
}

/// What the main agent is doing this second: the running command and how long it's taken,
/// background work, or thinking between tools. `None` when the turn is over.
pub fn now_doing(st: &State, now_ms: u64) -> Option<String> {
    let main = st.agents.first()?;
    if !st.turn_active {
        return None;
    }
    let spin = spinner(now_ms);
    if let Some(ms) = st.tool_running(main, now_ms) {
        let act = crate::event::truncate(main.act.as_deref().unwrap_or("working"), 32);
        return Some(format!("{spin} {act} {}", short_dur(ms)));
    }
    if st.background > 0 {
        return Some(format!("{spin} {} in background", st.background));
    }
    Some(format!("{spin} thinking"))
}

fn short_dur(ms: u64) -> String {
    match ms / 1000 {
        s @ 0..60 => format!("{s}s"),
        s => format!("{}m{:02}s", s / 60, s % 60),
    }
}

/// `2026-11-05-m6-richness` → `m6-richness`: dated plan names waste the row.
fn undated(name: &str) -> &str {
    let b = name.as_bytes();
    let dated = b.len() > 11
        && [4, 7, 10].iter().all(|&i| b[i] == b'-')
        && [0, 1, 2, 3, 5, 6, 8, 9]
            .iter()
            .all(|&i| b[i].is_ascii_digit());
    if dated { &name[11..] } else { name }
}

/// Tokens spent since the session got stuck, when samples carry totals. Callers check the verdict is STUCK.
pub fn stuck_tokens(st: &State, x: &Extras, repeats: u8) -> Option<u64> {
    let s = st.stuck(repeats)?;
    crate::burn::tokens_since(&x.samples, s.since).filter(|&n| n > 0)
}

/// The items that are off by default, in row order.
fn extras(
    st: &State,
    u: &Usage,
    x: &Extras,
    cfg: &Config,
    now_ms: u64,
    color: bool,
) -> Vec<String> {
    let known = |s: &Option<String>| s.clone().filter(|s| !s.is_empty());
    let on = |b: bool, s: &str| b.then(|| s.to_string());
    let text = |id: &str| -> Option<String> {
        match id {
            "model" => known(&u.model),
            "effort" => known(&u.effort),
            "fast" => on(u.fast, "fast"),
            // `now` already says `thinking` between tools.
            "thinking" => on(u.thinking, "thinking on"),
            "mode" => crate::panel::mode_label(st).map(|m| {
                let code = if m == crate::panel::BYPASS {
                    "1;31"
                } else {
                    "0"
                };
                paint(color && code != "0", code, &m)
            }),
            "folder" => known(&u.cwd).map(|d| crate::panel::tilde(&d)),
            // The settings preview has the panel's git section instead.
            "branch" => known(&x.branch)
                .or_else(|| known(&x.git.as_ref().map(|g| g.branch.clone())))
                .map(|b| format!("⎇ {}", crate::event::truncate(&b, 32))),
            "pr" => u.pr.as_ref().map(|pr| {
                let code = match pr.review_state.as_deref() {
                    Some("approved") => "32",
                    Some("changes_requested") => "1;31",
                    _ => return crate::panel::pr_label(pr),
                };
                paint(color, code, &crate::panel::pr_label(pr))
            }),
            "lines" => u
                .lines_added
                .zip(u.lines_removed)
                .filter(|(a, r)| a + r > 0)
                .map(|(a, r)| format!("+{a} −{r}")),
            "time" => u.duration_ms.map(crate::panel::dur),
            "cache" => u
                .cache
                .as_ref()
                .and_then(|c| c.hit)
                .map(|h| format!("cache {:.0}%", h * 100.0)),
            "spend" => u.spend.as_ref().map(|s| {
                let dollars = s.dollars().map(|d| format!(" {d}")).unwrap_or_default();
                limit("spend", Some(s.limit), now_ms, cfg, color) + &dollars
            }),
            _ => None,
        }
    };
    crate::config::SEGMENTS
        .iter()
        .filter(|s| !s.on && cfg.shows(s.id))
        .filter_map(|s| text(s.id))
        .collect()
}

pub fn render(
    st: &State,
    u: &Usage,
    x: &Extras,
    cfg: &Config,
    now_ms: u64,
    width: usize,
    color: bool,
) -> String {
    let v = st.verdict_with(cfg.thresholds.stuck_repeats);
    // No hook events at all (plugin missing, or installed after this session began):
    // ARI can't judge the session, so it says so instead of claiming IDLE.
    let hooked = st.first_t > 0;
    let note = st.verdict_note(v).filter(|_| hooked);
    let shown = |id: &str| cfg.shows(id);
    let verdict = if let Some(note) = note {
        paint(
            color,
            "1;33",
            &format!("{} {} · {note}", v.glyph(), v.label()),
        )
    } else if hooked {
        let burned = Some(v)
            .filter(|v| *v == Verdict::Stuck && shown("stuck_tokens"))
            .and_then(|_| stuck_tokens(st, x, cfg.thresholds.stuck_repeats))
            .map(|n| format!(" · {} tok", fmt_tokens(n)))
            .unwrap_or_default();
        paint(
            color,
            verdict_color(v),
            &format!("{} {}{burned}", v.glyph(), v.label()),
        )
    } else {
        // No hooks to judge by, but a growing transcript means Claude is working.
        if x.looks_active() {
            paint(color, "1;36", &format!("{} WORKING", spinner(now_ms)))
        } else {
            paint(color, "2", "– not tracked")
        }
    };
    let mut segs: Vec<String> = Vec::new();
    if shown("verdict") {
        segs.push(verdict);
    }
    if shown("redo")
        && let Some(r) = st.redoing()
    {
        segs.push(paint(color, "33", &format!("⟲ redo ×{}", r.n)));
    }
    let from_hooks = |id: &str| hooked && shown(id);
    let flags = st.turn_flags().len();
    if from_hooks("test_changes") && flags > 0 {
        let s = if flags == 1 { "" } else { "s" };
        segs.push(paint(color, "1;33", &format!("⚠ {flags} test change{s}")));
    }
    if shown("conflicts")
        && let Some(c) = crate::conflicts::summary(&x.conflicts)
    {
        segs.push(paint(color, "1;33", &c));
    }
    if from_hooks("now")
        && let Some(now) = now_doing(st, now_ms)
    {
        segs.push(now);
    }

    let (done, total) = st.tasks_done();
    // No task list: say nothing rather than spend the row on "no plan yet".
    if from_hooks("tasks") && total > 0 {
        segs.push(format!(
            "{} {done}/{total}",
            cells(done as f64 / total as f64, 10, '▰', '▱')
        ));
    } else if from_hooks("tasks")
        && let Some(p) = &x.plan
    {
        segs.push(format!(
            "{} {} {}/{}",
            crate::event::truncate(undated(p.name.trim_end_matches(".md")), 24),
            cells(p.done as f64 / p.total as f64, 10, '▰', '▱'),
            p.done,
            p.total
        ));
    }
    let agents = st.running_agents(now_ms);
    if from_hooks("agents") && agents > 0 {
        let s = if agents == 1 { "" } else { "s" };
        segs.push(format!("{} {agents} agent{s}", spinner(now_ms)));
    }
    if from_hooks("errors") {
        let n = st.open_errors();
        segs.push(paint(
            color,
            if n > 0 { "31" } else { "2" },
            &format!("✗ {n}"),
        ));
    }
    if from_hooks("tests")
        && let Some(r) = st.headline_run()
    {
        segs.push(if r.fail > 0 {
            paint(
                color,
                "31",
                &format!("✗ {}/{} tests", r.fail, r.pass + r.fail),
            )
        } else {
            paint(color, "32", &format!("✓ {} tests", r.pass))
        });
    }
    if shown("ctx") {
        let compacting = st.agents.first().is_some_and(|a| st.compacting(a, now_ms));
        segs.push(match u.ctx_pct {
            _ if compacting => format!("ctx {}", paint(color, "33", "⟲ compacting")),
            Some(p) => format!(
                "ctx {}",
                paint(
                    color,
                    level_color(p, cfg),
                    &format!("{} {:.0}%", cells(p / 100.0, 5, '▰', '▱'), p)
                ) + &x
                    .compacts_in
                    .filter(|n| *n <= COMPACT_SOON && shown("compact_forecast"))
                    .map(|n| format!(" ~{n}t"))
                    .unwrap_or_default()
            ),
            None => "ctx —".into(),
        });
    }
    if !u.app_limits.is_empty() {
        segs.extend(app_limits(&u.app_limits, now_ms, cfg, color));
    } else {
        if shown("5h") {
            segs.push(limit("5h", u.five_h, now_ms, cfg, color));
        }
        if shown("7d") {
            let mut seg = limit("7d", u.seven_d, now_ms, cfg, color);
            if let Some(eta) = x.week_eta.filter(|_| shown("week_warning")) {
                let at = now_ms + eta;
                let tag = format!(
                    "▲{} {}",
                    crate::panel::local_weekday(at),
                    crate::panel::local_hhmm(at)
                );
                seg = format!("{seg} {}", paint(color, "1;33", &tag));
            }
            segs.push(seg);
        }
    }
    if shown("cost")
        && let Some(c) = u.cost_usd
    {
        segs.push(format!("${c:.2}"));
    }
    if shown("tokens")
        && let Some(total) = x
            .tokens
            .as_ref()
            .map(|t| t.total().total())
            .filter(|n| *n > 0)
    {
        segs.push(format!("{} tok", fmt_tokens(total)));
    }
    segs.extend(extras(st, u, x, cfg, now_ms, color));

    let sep = paint(color, "2", " │ ");
    let width = match (cfg.max_width, width) {
        (m, _) if m > 0 => m,
        (_, 0) => DEFAULT_WIDTH,
        (_, w) => w,
    };
    loop {
        let line = segs.join(&sep);
        if segs.len() <= 1 || visible_width(&line) <= width {
            return if cfg.ascii {
                crate::ascii::map(&line)
            } else {
                line
            };
        }
        segs.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Agent, ErrorRec, Task, TestRun};

    const NOW: u64 = 1_738_419_600_000; // 1h40m before the 5h reset below

    #[test]
    fn unverified_and_test_changes() {
        let flag = |p: &str| crate::state::TestFlag {
            t: 30,
            path: p.into(),
            kind: "skip added".into(),
        };
        let mut st = State {
            first_t: 1,
            test_runs: [TestRun {
                t: 10,
                pass: 3,
                ..Default::default()
            }]
            .into(),
            edits: [("/r/a.rs".to_string(), 20)].into(),
            ..Default::default()
        };
        let row = |st: &State| {
            render(
                st,
                &Usage::default(),
                &Extras::default(),
                &Config::default(),
                NOW,
                200,
                false,
            )
        };
        assert_eq!(st.verdict(), Verdict::Idle);
        assert!(row(&st).starts_with("◌ IDLE · unverified"), "{}", row(&st));
        st.test_flags.push_back(flag("/r/a.rs"));
        assert!(
            row(&st).starts_with("◌ IDLE · unverified │ ⚠ 1 test change"),
            "{}",
            row(&st)
        );
        st.test_flags.push_back(flag("/r/b.rs"));
        assert!(row(&st).contains("│ ⚠ 2 test changes"), "{}", row(&st));
    }

    fn sample() -> (State, Usage) {
        let mut st = State {
            turn_active: true,
            turns: 1,
            first_t: NOW - 60_000,
            ..Default::default()
        };
        st.agents.push(Agent {
            id: "main".into(),
            kind: "main".into(),
            last_t: NOW,
            ..Default::default()
        });
        for id in ["a", "b"] {
            st.agents.push(Agent {
                id: id.into(),
                kind: "Explore".into(),
                last_t: NOW,
                ..Default::default()
            });
        }
        for (i, s) in [
            "completed",
            "completed",
            "completed",
            "completed",
            "in_progress",
            "pending",
            "pending",
        ]
        .iter()
        .enumerate()
        {
            st.tasks.push(Task {
                id: i.to_string(),
                subject: format!("t{i}"),
                status: s.to_string(),
                ..Default::default()
            });
        }
        st.errors.push(ErrorRec {
            sig: "Bash:cargo build".into(),
            turn: 1,
            ..Default::default()
        });
        let u = Usage {
            ctx_pct: Some(71.0),
            five_h: Some(Limit {
                pct: 62.0,
                resets_at: NOW / 1000 + 6000,
            }),
            seven_d: Some(Limit {
                pct: 34.0,
                resets_at: NOW / 1000 + 4 * 86_400 + 60,
            }),
            cost_usd: Some(2.69),
            ..Default::default()
        };
        (st, u)
    }

    fn tok_samples() -> Vec<crate::burn::Sample> {
        [(10, 100), (20, 150), (30, 400)]
            .iter()
            .map(|&(t, tok)| crate::burn::Sample {
                t,
                tok: Some(tok),
                ..Default::default()
            })
            .collect()
    }

    #[test]
    fn stuck_shows_tokens_burned() {
        let (mut st, u) = sample();
        st.errors[0].retries = 3;
        st.errors[0].first_t = 20;
        st.recent.push_back((false, "Bash:cargo build".into()));
        let cfg = &Config::default();
        let x = Extras {
            samples: tok_samples(),
            ..Default::default()
        };
        let row = render(&st, &u, &x, cfg, NOW, 200, false);
        assert!(row.starts_with("↻ STUCK · 250 tok │"), "{row}");
        let row = render(&st, &u, &Extras::default(), cfg, NOW, 200, false);
        assert!(row.starts_with("↻ STUCK │"), "{row}");
    }

    #[test]
    fn every_switch_removes_its_own_text_and_nothing_else() {
        let (mut st, u) = sample();
        st.errors[0].retries = 3;
        st.errors[0].first_t = 20;
        st.recent.push_back((false, "Bash:cargo build".into()));
        st.redo = Some(crate::state::Redo {
            n: 3,
            ..Default::default()
        });
        st.test_flags.push_back(crate::state::TestFlag {
            t: NOW,
            path: "/r/a.rs".into(),
            kind: "skip added".into(),
        });
        st.test_runs.push_back(TestRun {
            t: NOW,
            pass: 70,
            ..Default::default()
        });
        let x = Extras {
            samples: tok_samples(),
            compacts_in: Some(4),
            week_eta: Some(3_600_000),
            conflicts: vec![crate::conflicts::Conflict {
                path: "/x/a.rs".into(),
                other: "tankobon #bbbb".into(),
            }],
            tokens: Some(TokenCache {
                main: crate::tokens::Ledger {
                    input: 6_200_000,
                    ..Default::default()
                },
                ..Default::default()
            }),
            ..Default::default()
        };
        let marks = [
            ("verdict", "↻ STUCK"),
            ("redo", "⟲ redo ×3"),
            ("test_changes", "⚠ 1 test change"),
            ("conflicts", "⚠ a.rs also in"),
            ("now", " thinking"),
            ("tasks", "4/7"),
            ("agents", "2 agents"),
            ("errors", "✗ 1"),
            ("tests", "✓ 70 tests"),
            ("ctx", "ctx "),
            ("5h", "5h "),
            ("7d", "7d "),
            ("cost", "$2.69"),
            ("tokens", "6.2M tok"),
            ("stuck_tokens", " · 250 tok"),
            ("compact_forecast", " ~4t"),
            ("resets", "↺"),
            ("week_warning", "▲"),
        ];
        let row = |hide: &[&str]| {
            let cfg = Config {
                hide: hide.iter().map(|s| s.to_string()).collect(),
                ..Config::default()
            };
            render(&st, &u, &x, &cfg, NOW, 1_000, false)
        };
        let all = row(&[]);
        let on = || crate::config::SEGMENTS.iter().filter(|s| s.on);
        assert_eq!(marks.len(), on().count());
        for seg in on() {
            let out = row(&[seg.id]);
            for (id, mark) in marks {
                assert!(all.contains(mark), "{mark} in {all}");
                let child = crate::config::SEGMENTS.iter().find(|s| s.id == id).unwrap();
                let gone = id == seg.id || child.of == [seg.id];
                assert_eq!(!out.contains(mark), gone, "{id} without {}: {out}", seg.id);
            }
        }
        let every: Vec<&str> = marks.iter().map(|m| m.0).collect();
        assert_eq!(row(&every), "");
        assert_eq!(row(&["verdict"]).split(" │ ").next(), Some("⟲ redo ×3"));
    }

    #[test]
    fn show_adds_items_at_the_end() {
        let (mut st, mut u) = sample();
        st.permission_mode = Some("auto".into());
        u.model = Some("Opus 5.6".into());
        u.effort = Some("xhigh".into());
        u.fast = true;
        u.thinking = true;
        u.cwd = Some("/srv/ari/src".into());
        u.pr = Some(crate::usage::Pr {
            number: 64,
            review_state: Some("approved".into()),
            mr: false,
        });
        (u.lines_added, u.lines_removed) = (Some(156), Some(23));
        u.duration_ms = Some(5_520_000);
        u.cache = Some(crate::usage::CacheState {
            hit: Some(0.973),
            ..Default::default()
        });
        u.spend = Some(crate::usage::Spend {
            limit: Limit {
                pct: 62.8,
                resets_at: NOW / 1000 + 9 * 86_400 + 60,
            },
            used_usd: Some(314.12),
            limit_usd: Some(500.0),
            period: Some("monthly".into()),
        });
        let x = Extras {
            branch: Some("main".into()),
            ..Default::default()
        };
        let row = |u: &Usage, show: &[&str], hide: &[&str]| {
            let ids = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
            let cfg = Config {
                show: ids(show),
                hide: ids(hide),
                ..Config::default()
            };
            render(&st, u, &x, &cfg, NOW, 1_000, false)
        };
        let marks = [
            ("model", "Opus 5.6"),
            ("effort", "xhigh"),
            ("fast", "fast"),
            ("thinking", "thinking on"),
            ("mode", "auto mode"),
            ("folder", "/srv/ari/src"),
            ("branch", "⎇ main"),
            ("pr", "PR #64 approved"),
            ("lines", "+156 −23"),
            ("time", "1h32m"),
            ("cache", "cache 97%"),
            ("spend", "spend 63% ↺9d $314/$500"),
        ];
        let off = || crate::config::SEGMENTS.iter().filter(|s| !s.on);
        assert!(off().map(|s| s.id).eq(marks.iter().map(|m| m.0)));
        let base = row(&u, &[], &[]);
        for (id, mark) in marks {
            assert_eq!(row(&u, &[id], &[]), format!("{base} │ {mark}"));
            assert_eq!(row(&u, &[id], &[id]), base, "hide wins over show");
            if !["mode", "branch"].contains(&id) {
                assert_eq!(row(&sample().1, &[id], &[]), base, "{id} unknown");
            }
        }
        let all: Vec<&str> = marks.iter().map(|m| m.0).collect();
        let texts: Vec<&str> = marks.iter().map(|m| m.1).collect();
        assert_eq!(
            row(&u, &all, &[]),
            format!("{base} │ {}", texts.join(" │ "))
        );
        assert!(row(&u, &["spend"], &["resets"]).ends_with("spend 63% $314/$500"));
    }

    #[test]
    fn redo_segment() {
        let (mut st, u) = sample();
        let cfg = &Config::default();
        let x = &Extras::default();
        st.redo = Some(crate::state::Redo {
            since: 1,
            n: 3,
            last: "editing a.rs".into(),
            ..Default::default()
        });
        let v = st.verdict();
        let row = render(&st, &u, x, cfg, NOW, 200, false);
        let head = format!("{} {} │ ⟲ redo ×3 │", v.glyph(), v.label());
        assert!(row.starts_with(&head), "{row}");
        let row = render(&st, &u, x, cfg, NOW, 200, true);
        assert!(row.contains("\x1b[33m⟲ redo ×3"), "{row}");
        st.redo.as_mut().unwrap().n = 2;
        let row = render(&st, &u, x, cfg, NOW, 200, false);
        assert!(!row.contains('⟲'), "{row}");
    }

    #[test]
    fn week_forecast_on_the_7d_segment() {
        let (st, u) = sample();
        let eta = 30 * 3_600_000;
        let go = |week_eta, cfg: &Config| {
            let x = Extras {
                week_eta,
                ..Default::default()
            };
            render(&st, &u, &x, cfg, NOW, 200, false)
        };
        let at = NOW + eta;
        let tag = format!(
            "7d 34% ↺4d ▲{} {}",
            crate::panel::local_weekday(at),
            crate::panel::local_hhmm(at)
        );
        let cfg = Config::default();
        assert!(go(Some(eta), &cfg).contains(&tag));
        assert!(go(None, &cfg).ends_with("7d 34% ↺4d │ $2.69"));
        assert!(!go(None, &cfg).contains('▲'));
        let hidden = Config {
            hide: vec!["7d".into()],
            ..Default::default()
        };
        assert!(!go(Some(eta), &hidden).contains('▲'));
        let ascii = Config {
            ascii: true,
            ..Default::default()
        };
        let row = go(Some(eta), &ascii);
        assert!(row.contains('^') && !row.contains('▲'), "{row}");
    }

    #[test]
    fn full_row() {
        let (st, u) = sample();
        assert_eq!(
            render(
                &st,
                &u,
                &Extras::default(),
                &Config::default(),
                NOW,
                200,
                false
            ),
            "● ON TRACK │ ⠋ thinking │ ▰▰▰▰▰▰▱▱▱▱ 4/7 │ ⠋ 2 agents │ ✗ 1 │ ctx ▰▰▰▰▱ 71% │ 5h 62% ↺1h40m │ 7d 34% ↺4d │ $2.69"
        );
    }

    #[test]
    fn empty_session() {
        let row = render(
            &State::default(),
            &Usage::default(),
            &Extras::default(),
            &Config::default(),
            NOW,
            200,
            false,
        );
        assert_eq!(row, "– not tracked │ ctx — │ 5h — │ 7d —");
    }

    #[test]
    fn drops_from_the_end_to_fit() {
        let (st, u) = sample();
        let cfg = Config {
            hide: vec!["now".into()],
            ..Config::default()
        };
        for w in [10, 30, 50, 70] {
            let row = render(&st, &u, &Extras::default(), &cfg, NOW, w, false);
            assert!(row.starts_with("● ON TRACK"));
            assert!(
                visible_width(&row) <= w || row == "● ON TRACK",
                "{w}: {row}"
            );
        }
        assert_eq!(
            render(&st, &u, &Extras::default(), &cfg, NOW, 31, false),
            "● ON TRACK │ ▰▰▰▰▰▰▱▱▱▱ 4/7"
        );
        let capped = Config {
            max_width: 31,
            hide: vec!["now".into()],
            ..Config::default()
        };
        assert_eq!(
            render(&st, &u, &Extras::default(), &capped, NOW, 500, false),
            "● ON TRACK │ ▰▰▰▰▰▰▱▱▱▱ 4/7"
        );
    }

    #[test]
    fn shows_running_command_and_working_without_hooks() {
        let (mut st, u) = sample();
        st.agents[0].act = Some("$ cargo test --workspace".into());
        st.agents[0].running_since = Some(NOW - 75_000);
        let row = render(
            &st,
            &u,
            &Extras::default(),
            &Config::default(),
            NOW,
            200,
            false,
        );
        assert!(
            row.contains("│ ⠋ $ cargo test --workspace 1m15s │"),
            "{row}"
        );
        let row_now = |st: &State| {
            render(
                st,
                &u,
                &Extras::default(),
                &Config::default(),
                NOW,
                200,
                false,
            )
        };
        st.test_runs.push_back(TestRun {
            t: NOW,
            pass: 70,
            fail: 0,
            ..Default::default()
        });
        let row = row_now(&st);
        assert!(row.contains("│ ✗ 1 │ ✓ 70 tests │ ctx"), "{row}");
        st.test_runs.push_back(TestRun {
            t: NOW,
            pass: 67,
            fail: 2,
            ..Default::default()
        });
        let row = row_now(&st);
        assert!(row.contains("│ ✗ 1 │ ✗ 2/69 tests │ ctx"), "{row}");
        st.test_runs.pop_back();
        st.test_runs.push_back(TestRun {
            t: NOW,
            pass: 1,
            partial: true,
            ..Default::default()
        });
        let row = row_now(&st);
        assert!(
            row.contains("✓ 70 tests"),
            "partial run keeps the full headline: {row}"
        );
        st.test_runs.push_back(TestRun {
            t: NOW,
            pass: 2,
            fail: 1,
            partial: true,
        });
        let row = row_now(&st);
        assert!(row.contains("✗ 1/3 tests"), "{row}");
        assert_eq!(spark(&[1., 2., 3.]), "▁▄█");
        assert_eq!(spark(&[5., 5.]), "▇▇");
        let soon = Extras {
            compacts_in: Some(4),
            ..Default::default()
        };
        let row = render(&st, &u, &soon, &Config::default(), NOW, 200, false);
        assert!(row.contains("ctx ▰▰▰▰▱ 71% ~4t"), "{row}");
        let later = Extras {
            compacts_in: Some(11),
            ..Default::default()
        };
        let row = render(&st, &u, &later, &Config::default(), NOW, 200, false);
        assert!(!row.contains("~11t"), "{row}");
        let mut busy = st.clone();
        busy.agents[0].compacting = Some(NOW - 5_000);
        let row = render(&busy, &u, &soon, &Config::default(), NOW, 200, false);
        assert!(row.contains("│ ctx ⟲ compacting │"), "{row}");
        let clash = Extras {
            conflicts: vec![crate::conflicts::Conflict {
                path: "/x/a.rs".into(),
                other: "tankobon #bbbb".into(),
            }],
            ..Default::default()
        };
        let row = render(&st, &u, &clash, &Config::default(), NOW, 200, false);
        assert!(
            row.starts_with("● ON TRACK │ ⚠ a.rs also in tankobon #bbbb │"),
            "{row}"
        );
        let mut done = st.clone();
        done.turn_active = false;
        done.background = 0;
        done.errors.clear();
        done.recent.clear();
        done.last_main_result = None;
        done.tasks
            .iter_mut()
            .for_each(|t| t.status = "completed".into());
        assert_eq!(done.verdict(), Verdict::Done);
        assert!(
            row_now(&done).starts_with("✓ DONE · tests failing │"),
            "{}",
            row_now(&done)
        );
        st.agents[0].running_since = None;
        st.turn_active = false;
        st.background = 0;
        assert!(
            !render(
                &st,
                &u,
                &Extras::default(),
                &Config::default(),
                NOW,
                200,
                false
            )
            .contains("thinking")
        );
        let fresh = Extras {
            transcript_age_ms: Some(3_000),
            ..Default::default()
        };
        let stale = Extras {
            transcript_age_ms: Some(60_000),
            ..Default::default()
        };
        let empty = State::default();
        assert!(
            render(&empty, &u, &fresh, &Config::default(), NOW, 200, false)
                .starts_with("⠋ WORKING")
        );
        assert!(
            render(&empty, &u, &stale, &Config::default(), NOW, 200, false)
                .starts_with("– not tracked")
        );
    }

    #[test]
    fn hide_segments() {
        let (st, u) = sample();
        let cfg = Config {
            hide: vec!["cost".into(), "7d".into(), "agents".into()],
            ..Config::default()
        };
        let row = render(&st, &u, &Extras::default(), &cfg, NOW, 200, false);
        assert!(
            !row.contains('$') && !row.contains("7d") && !row.contains("agents"),
            "{row}"
        );
    }

    #[test]
    fn no_task_list_takes_no_room() {
        let (mut st, u) = sample();
        let with = render(
            &st,
            &u,
            &Extras::default(),
            &Config::default(),
            NOW,
            200,
            false,
        );
        assert!(with.contains("4/7"), "{with}");
        st.tasks.clear();
        let row = render(
            &st,
            &u,
            &Extras::default(),
            &Config::default(),
            NOW,
            200,
            false,
        );
        assert!(
            !row.contains("plan") && !row.contains("thinking │ ▰"),
            "{row}"
        );
        let x = Extras {
            plan: Some(crate::state::PlanFile {
                name: "2026-11-05-m6-richness.md".into(),
                done: 3,
                total: 15,
            }),
            ..Default::default()
        };
        let row = render(&st, &u, &x, &Config::default(), NOW, 200, false);
        assert!(row.contains("m6-richness ▰▰▱▱▱▱▱▱▱▱ 3/15"), "{row}");
    }

    #[test]
    fn color_does_not_change_width() {
        let (st, u) = sample();
        let plain = render(
            &st,
            &u,
            &Extras::default(),
            &Config::default(),
            NOW,
            200,
            false,
        );
        let colored = render(
            &st,
            &u,
            &Extras::default(),
            &Config::default(),
            NOW,
            200,
            true,
        );
        assert!(colored.contains("\x1b["));
        assert_eq!(visible_width(&colored), plain.chars().count());
    }

    #[test]
    fn app_limits_are_labelled_and_skip_hidden() {
        let l = |pct| Some(Limit { pct, resets_at: 0 });
        let limits = vec![
            ("Claude Code".to_string(), l(40.0), l(10.0)),
            ("Codex".to_string(), l(12.0), None),
        ];
        let mut cfg = Config::default();
        let got = app_limits(&limits, NOW, &cfg, false).unwrap();
        assert_eq!(got, "Claude 5h 40% 7d 10% · Codex 5h 12%");
        cfg.hide = vec!["7d".into()];
        let got = app_limits(&limits, NOW, &cfg, false).unwrap();
        assert_eq!(got, "Claude 5h 40% · Codex 5h 12%");
        cfg.hide = vec!["5h".into(), "7d".into()];
        assert_eq!(app_limits(&limits, NOW, &cfg, false), None);
        let (st, mut u) = sample();
        u.app_limits = limits;
        let text = render(&st, &u, &Extras::default(), &cfg, NOW, 300, false);
        assert!(
            !text.contains("Claude") && !text.contains("Codex"),
            "{text}"
        );
    }

    #[test]
    fn ascii_bar() {
        let (st, u) = sample();
        let cfg = Config {
            ascii: true,
            ..Config::default()
        };
        let row = render(&st, &u, &Extras::default(), &cfg, NOW, 200, false);
        assert!(row.is_ascii(), "{row}");
        assert!(
            row.starts_with("* ON TRACK | | thinking | ######---- 4/7 | | 2 agents"),
            "{row}"
        );
    }

    #[test]
    fn helpers() {
        assert_eq!(cells(0.71, 5, '▰', '▱'), "▰▰▰▰▱");
        assert_eq!(cells(1.5, 3, '#', '-'), "###");
        assert_eq!(countdown(100, 200_000), "↺0m");
        assert_eq!(countdown(NOW / 1000 + 720, NOW), "↺12m");
    }
}
