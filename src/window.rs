//! The context window a session really has: Claude Code compacts well before a 1M model is full,
//! and since 2.1.336 its percentage is of that auto-compact window (DECISIONS D33).

use crate::app::App;
use crate::bar::fmt_tokens;
use crate::config::{CompactAt, Config};
use crate::tokens::{Ledger, TokenCache};
use crate::usage::Usage;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Claude Code compacts this far below the window: 367k of 400k, 967k of 1M.
const RESERVE: u64 = 33_000;
/// Where models with a native 1M window compact unless told otherwise.
const TUNED: u64 = 400_000;
const SMALL: u64 = 200_000;
const LARGE: u64 = 1_000_000;
/// Codex leaves this much prompt and tools out of its percentages (`BASELINE_TOKENS`).
const CODEX_BASELINE: u64 = 12_000;
/// Under this, a whole-number percentage fits too many windows.
const MIN_PCT: f64 = 5.0;

/// One session's or agent's window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Window {
    pub size: u64,
    /// Auto-compaction is switched off.
    pub off: bool,
    pub app: App,
}

impl Window {
    /// The main conversation's window.
    pub fn of_session(u: &Usage, app: App, tokens: Option<&TokenCache>) -> Window {
        let main = tokens.map(|t| &t.main);
        let used = u.ctx_used.unwrap_or(0).max(main.map_or(0, |l| l.ctx));
        Window {
            size: u
                .window
                .unwrap_or_else(|| guess(session_model(u, main), u.ctx_size, used)),
            off: u.compact_off,
            app,
        }
    }

    /// A subagent's: the session's, unless its model has another window or it outgrew that.
    pub fn of_agent(self, session_model: Option<&str>, l: Option<&Ledger>) -> Window {
        let Some(l) = l else { return self };
        let model = l.last_model.as_deref();
        let same = match (model, session_model) {
            (Some(a), Some(s)) => tuned(a) == tuned(s),
            _ => true,
        };
        if same && l.ctx <= self.size {
            return self;
        }
        Window {
            size: guess(model, None, l.ctx),
            ..self
        }
    }

    /// Percent of the window in use, 100 at most.
    pub fn pct(self, used: u64) -> f64 {
        let base = baseline(self.app);
        let size = self.size.saturating_sub(base).max(1);
        (used.saturating_sub(base) as f64 * 100.0 / size as f64).min(100.0)
    }

    /// Tokens in use when it compacts; `None` when it never does.
    pub fn compacts_at(self, cfg: &Config) -> Option<u64> {
        (!self.off).then(|| trigger(cfg.thresholds.compact_at, self.app, self.size))
    }

    /// `compacts_at` as a percent of the window.
    pub fn compacts_pct(self, cfg: &Config) -> Option<f64> {
        self.compacts_at(cfg).map(|t| self.pct(t))
    }

    /// `at ~367k (92%)`.
    pub fn at(self, cfg: &Config) -> Option<String> {
        self.compacts_at(cfg)
            .map(|t| format!("at ~{} ({:.0}%)", fmt_tokens(t), self.pct(t)))
    }

    /// `compacts at ~367k (92%)`, or that it doesn't.
    pub fn note(self, cfg: &Config) -> String {
        self.at(cfg)
            .map_or("auto-compact off".into(), |at| format!("compacts {at}"))
    }
}

/// Tokens the app doesn't count as used.
fn baseline(app: App) -> u64 {
    if app == App::Codex { CODEX_BASELINE } else { 0 }
}

/// The main conversation's model: the transcript's id, else the payload's name.
pub fn session_model<'a>(u: &'a Usage, main: Option<&'a Ledger>) -> Option<&'a str> {
    main.and_then(|l| l.last_model.as_deref())
        .or(u.model.as_deref())
}

/// The window `pct` was measured against: the model's full size when that fits the reading
/// (auto-compact off, a 1M window, or Claude Code before 2.1.336), else the roundest that does.
pub fn from_reading(used: u64, pct: f64, full: Option<u64>) -> Option<u64> {
    if used == 0 || pct < MIN_PCT {
        return None;
    }
    let used = used as f64 * 100.0;
    let (lo, hi) = (used / (pct + 0.5), used / (pct - 0.5));
    let fits = |w: u64| (lo..=hi).contains(&(w as f64));
    full.filter(|f| fits(*f)).or_else(|| {
        [100_000, 50_000, 25_000, 10_000, 5_000, 1_000]
            .into_iter()
            .map(|step| (used / pct / step as f64).round() as u64 * step)
            .find(|w| *w > 0 && fits(*w))
            .or(Some((used / pct) as u64))
    })
}

/// Does this model (id or display name) have a native 1M window, tuned to compact near 400k?
fn tuned(model: &str) -> bool {
    let m = model.to_lowercase();
    let mut words = m.split(|c: char| !c.is_ascii_alphanumeric());
    let Some(family) = words.find(|w| ["fable", "opus", "sonnet", "haiku"].contains(w)) else {
        return false;
    };
    // A date (`-20251001`) is not a version.
    let mut n = words.map_while(|w| w.parse::<u32>().ok().filter(|_| w.len() <= 2));
    let version = (n.next().unwrap_or(0), n.next().unwrap_or(0));
    match family {
        "fable" => true,
        "opus" => version >= (4, 7),
        "sonnet" => version >= (5, 0),
        _ => version >= (5, 5),
    }
}

/// The window when no reading says: by model, never above the full size, and never smaller than
/// what is already in use.
pub fn guess(model: Option<&str>, full: Option<u64>, used: u64) -> u64 {
    let full = full.filter(|f| *f > 0);
    let by_model = if model.is_some_and(tuned) || full.is_some_and(|f| f >= LARGE) {
        TUNED
    } else {
        SMALL
    };
    let top = full.unwrap_or(LARGE);
    [by_model, TUNED, top]
        .into_iter()
        .map(|w| w.min(top))
        .find(|w| *w >= used)
        .unwrap_or(top)
}

/// Tokens in use when auto-compaction starts.
pub fn trigger(at: CompactAt, app: App, window: u64) -> u64 {
    match at {
        CompactAt::Pct(p) => {
            let base = baseline(app).min(window);
            base + (window - base) * u64::from(p) / 100
        }
        // Codex compacts at 90% of the model's window and reports 95% of it as the window.
        CompactAt::Auto if app == App::Codex => window * 90 / 95,
        CompactAt::Auto => window.saturating_sub(RESERVE).max(window / 2),
    }
}

/// Whether auto-compaction is switched off, by environment or by Claude Code's settings.
pub fn auto_compact_off(project: Option<&Path>) -> bool {
    let truthy = |k: &str| std::env::var(k).is_ok_and(|v| yes(&v));
    if truthy("DISABLE_AUTO_COMPACT") || truthy("DISABLE_COMPACT") {
        return true;
    }
    let mut files: Vec<PathBuf> = project
        .into_iter()
        .flat_map(|p| ["settings.local.json", "settings.json"].map(|f| p.join(".claude").join(f)))
        .collect();
    files.extend(crate::setup::settings_path());
    off_in(&files)
}

fn yes(v: &str) -> bool {
    ["1", "true", "yes", "on"].contains(&v.to_lowercase().as_str())
}

/// The first file with an opinion decides; none means on.
fn off_in(files: &[PathBuf]) -> bool {
    let opinion = |p: &PathBuf| {
        let v: Value = serde_json::from_slice(&std::fs::read(p).ok()?).ok()?;
        let disabled = |k: &str| match v.get("env")?.get(k)? {
            Value::String(s) => Some(yes(s)),
            other => Some(other == &Value::Bool(true) || other.as_u64() == Some(1)),
        };
        if disabled("DISABLE_AUTO_COMPACT") == Some(true)
            || disabled("DISABLE_COMPACT") == Some(true)
        {
            return Some(true);
        }
        v.get("autoCompactEnabled")?.as_bool().map(|on| !on)
    };
    files.iter().find_map(opinion).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: u64 = 1_000_000;

    #[test]
    fn codex_percentages_leave_out_the_baseline() {
        let w = Window {
            size: 272_000,
            app: App::Codex,
            ..Default::default()
        };
        assert_eq!(w.pct(9_000), 0.0);
        assert_eq!(w.pct(12_000 + 130_000), 50.0);
        assert_eq!(w.pct(300_000), 100.0);
        let mut cfg = Config::default();
        assert_eq!(w.at(&cfg).unwrap(), "at ~257k (94%)");
        cfg.thresholds.compact_at = CompactAt::Pct(80);
        assert_eq!(w.at(&cfg).unwrap(), "at ~220k (80%)");
    }

    #[test]
    fn window_from_a_reading() {
        for (used, pct, full, want) in [
            // Real payloads, Claude Code 2.1.352 to 2.1.354.
            (159_950, 40.0, M, 400_000),
            (330_235, 83.0, M, 400_000),
            (49_738, 12.0, M, 400_000),
            (273_393, 27.0, M, M),
            (93_128, 9.0, M, M),
            // Before 2.1.336, or a 200k model: the full size fits.
            (142_000, 71.0, 200_000, 200_000),
            // Windows set by hand.
            (152_000, 40.0, M, 380_000),
            (63_000, 9.0, M, 700_000),
        ] {
            assert_eq!(from_reading(used, pct, Some(full)), Some(want), "{used}");
        }
        assert_eq!(from_reading(159_950, 40.0, None), Some(400_000));
        for (used, pct) in [(0, 0.0), (0, 40.0), (12_000, 3.0)] {
            assert_eq!(from_reading(used, pct, Some(M)), None, "{used} {pct}");
        }
    }

    #[test]
    fn window_by_model() {
        for m in [
            "claude-opus-5-6",
            "Opus 5.6",
            "claude-opus-4-7",
            "claude-sonnet-5-5-20260901",
            "claude-sonnet-5",
            "claude-haiku-5-5",
            "claude-fable-5-2",
            "us.anthropic.claude-opus-5-5-v1:0",
        ] {
            assert_eq!(guess(Some(m), None, 0), 400_000, "{m}");
        }
        for m in [
            "claude-haiku-4-5-20251001",
            "claude-sonnet-4-6",
            "claude-opus-4-6",
            "claude-3-5-sonnet-20241022",
            "gpt-5.5-codex",
        ] {
            assert_eq!(guess(Some(m), None, 0), 200_000, "{m}");
        }
        assert_eq!(guess(Some("claude-opus-5-6"), Some(200_000), 0), 200_000);
        assert_eq!(guess(None, Some(M), 0), 400_000);
    }

    #[test]
    fn a_guess_is_never_smaller_than_what_is_in_use() {
        assert_eq!(guess(None, None, 246_448), 400_000);
        assert_eq!(guess(None, None, 450_000), M);
        assert_eq!(guess(Some("claude-opus-5-6"), Some(M), 450_000), M);
        assert_eq!(guess(None, Some(200_000), 250_000), 200_000);
        assert_eq!(guess(None, Some(0), 0), 200_000);
    }

    #[test]
    fn where_it_compacts() {
        let auto = |app, w| trigger(CompactAt::Auto, app, w);
        assert_eq!(auto(App::Claude, 400_000), 367_000);
        assert_eq!(auto(App::Claude, M), 967_000);
        assert_eq!(auto(App::Claude, 200_000), 167_000);
        // 272k model, reported as 95% of that.
        assert_eq!(auto(App::Codex, 258_400), 244_800);
        assert_eq!(trigger(CompactAt::Pct(80), App::Claude, 400_000), 320_000);
    }

    #[test]
    fn agents_share_the_sessions_window_unless_their_model_differs() {
        let l = |model: &str, ctx| Ledger {
            last_model: Some(model.into()),
            ctx,
            ..Default::default()
        };
        let s = Window {
            size: 700_000,
            ..Default::default()
        };
        let opus = Some("claude-opus-5-6");
        let size = |l: &Ledger| s.of_agent(opus, Some(l)).size;
        assert_eq!(size(&l("claude-sonnet-5-5", 90_000)), 700_000);
        assert_eq!(size(&l("claude-haiku-4-5-20251001", 90_000)), 200_000);
        assert_eq!(s.of_agent(opus, None), s);
        assert_eq!(s.of_agent(None, Some(&l("claude-haiku-4-5", 1))), s);
        let small = Window { size: 200_000, ..s };
        let big = small.of_agent(None, Some(&l("claude-opus-5-6", 371_414)));
        assert_eq!(big.size, 400_000, "outgrew it");
    }

    #[test]
    fn a_session_without_a_payload_reads_under_100() {
        let t = TokenCache {
            main: Ledger {
                ctx: 246_448,
                ..Default::default()
            },
            ..Default::default()
        };
        let w = Window::of_session(&Usage::default(), App::Claude, Some(&t));
        assert_eq!((w.size, w.pct(246_448).round()), (400_000, 62.0));
        assert_eq!(w.pct(500_000), 100.0);
    }

    #[test]
    fn note_copy() {
        let cfg = Config::default();
        let w = Window {
            size: 400_000,
            ..Default::default()
        };
        assert_eq!(w.note(&cfg), "compacts at ~367k (92%)");
        let off = Window { off: true, ..w };
        assert_eq!(off.note(&cfg), "auto-compact off");
        assert_eq!(off.compacts_pct(&cfg), None);
        assert_eq!(w.compacts_pct(&cfg), Some(91.75));
    }

    #[test]
    fn off_is_read_from_the_first_file_that_says() {
        let d = std::env::temp_dir().join(format!("ari-window-off-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = |n: &str, body: &str| {
            let p = d.join(n);
            std::fs::write(&p, body).unwrap();
            p
        };
        let off = f("off.json", r#"{"autoCompactEnabled": false}"#);
        let on = f("on.json", r#"{"autoCompactEnabled": true}"#);
        let env = f("env.json", r#"{"env": {"DISABLE_AUTO_COMPACT": "1"}}"#);
        let env0 = f("env0.json", r#"{"env": {"DISABLE_AUTO_COMPACT": "0"}}"#);
        let quiet = f("quiet.json", r#"{"model": "opus"}"#);
        let broken = f("broken.json", "{");
        assert!(off_in(&[quiet.clone(), broken, off.clone(), on.clone()]));
        assert!(!off_in(&[on, off.clone()]));
        assert!(off_in(&[env]));
        assert!(off_in(&[env0, off]));
        assert!(!off_in(&[quiet, d.join("missing.json")]));
        let _ = std::fs::remove_dir_all(&d);
    }
}
