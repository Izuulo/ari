//! The statusline payload, reduced to the fields ARI shows. Everything optional.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Usage {
    pub session_id: Option<String>,
    pub transcript_path: Option<String>,
    pub model: Option<String>,
    /// Repo name, else the project folder's name.
    pub project: Option<String>,
    /// The project folder's full path.
    pub dir: Option<String>,
    /// Where the session's shell is now; `cd` moves it.
    pub cwd: Option<String>,
    /// Claude Code's title for the session ("next milestone").
    pub session_name: Option<String>,
    /// Percent of the auto-compact window in use, 100 at most.
    pub ctx_pct: Option<f64>,
    /// The model's full window; the session may compact well before it.
    pub ctx_size: Option<u64>,
    pub ctx_used: Option<u64>,
    /// The auto-compact window, when the payload says enough to tell.
    pub window: Option<u64>,
    /// Auto-compaction is switched off.
    pub compact_off: bool,
    pub five_h: Option<Limit>,
    pub seven_d: Option<Limit>,
    /// Only behind a Claude apps gateway with spend limits.
    pub spend: Option<Spend>,
    pub cost_usd: Option<f64>,
    pub duration_ms: Option<u64>,
    pub api_duration_ms: Option<u64>,
    pub lines_added: Option<u64>,
    pub lines_removed: Option<u64>,
    /// Open pull request (or GitLab merge request) for the current branch.
    pub pr: Option<Pr>,
    pub effort: Option<String>,
    pub fast: bool,
    pub thinking: bool,
    pub worktree: Option<String>,
    /// Prompt-cache state; absent on older Claude Code.
    pub cache: Option<CacheState>,
    /// Hub `--all` only: (app label, 5h, 7d) per app, when apps' accounts mix.
    #[serde(skip)]
    pub app_limits: Vec<(String, Option<Limit>, Option<Limit>)>,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct CacheState {
    pub warm: bool,
    /// Share of the main conversation's input read from the cache, 0 to 1.
    pub hit: Option<f64>,
    /// Claude Code has seen caching happen (`caching_observed`).
    pub observed: bool,
    /// Unix epoch seconds.
    pub expires_at: Option<u64>,
    /// Unix epoch seconds.
    pub last_miss_at: Option<u64>,
    pub last_miss: Option<String>,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Pr {
    pub number: u64,
    /// `approved`, `pending`, `changes_requested` or `draft`, as Claude Code sends it.
    pub review_state: Option<String>,
    /// A GitLab merge request rather than a GitHub PR.
    pub mr: bool,
}

#[derive(Serialize, Deserialize, Default, Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    pub pct: f64,
    /// Unix epoch seconds.
    pub resets_at: u64,
}

/// The organization's spend limit. The dollars and period may be missing.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Spend {
    /// Can pass 100.
    pub limit: Limit,
    pub used_usd: Option<f64>,
    pub limit_usd: Option<f64>,
    /// `daily`, `weekly` or `monthly`.
    pub period: Option<String>,
}

impl Spend {
    /// `$314/$500`, when both are known.
    pub fn dollars(&self) -> Option<String> {
        let (used, limit) = self.used_usd.zip(self.limit_usd)?;
        Some(format!("${used:.0}/${limit:.0}"))
    }
}

/// What is known of a session's usage. Its folder comes from the hooks when there is no
/// statusline to name it, as in the desktop app.
pub fn load(dir: &std::path::Path) -> Usage {
    let mut u = stored(dir);
    if u.dir.is_none() {
        u.dir = crate::sessions::cwd_of(dir);
    }
    u
}

/// A session dir's `usage.json` (the last statusline payload); defaults when missing or broken.
fn stored(dir: &std::path::Path) -> Usage {
    let Ok(b) = std::fs::read(dir.join("usage.json")) else {
        // Codex has no statusline: its numbers come from the rollout log.
        return match crate::app::of(dir) {
            crate::app::App::Codex => crate::tokens::transcript_for(dir, &Usage::default())
                .map(|t| crate::codex::usage(std::path::Path::new(&t)))
                .unwrap_or_default(),
            _ => Usage::default(),
        };
    };
    serde_json::from_slice(&b)
        .ok()
        .map(|v| read(&v))
        .unwrap_or_default()
}

/// `from_value`, plus the one thing about the window the payload leaves out: whether
/// auto-compaction is off.
pub fn read(v: &Value) -> Usage {
    parse(v, crate::window::auto_compact_off)
}

/// Claude Code 2.1.336 made `used_percentage` a share of the auto-compact window.
fn pct_of_auto_window(version: &str) -> bool {
    let mut n = version.split('.').map_while(|p| p.parse::<u32>().ok());
    (n.next(), n.next(), n.next()) >= (Some(2), Some(1), Some(336))
}

pub fn from_value(v: &Value) -> Usage {
    parse(v, |_| false)
}

/// `off`: is auto-compaction switched off for this project? Asked only when the numbers don't say.
fn parse(v: &Value, off: impl Fn(Option<&std::path::Path>) -> bool) -> Usage {
    let s = |p: &str| v.pointer(p).and_then(Value::as_str).map(String::from);
    let f = |p: &str| v.pointer(p).and_then(Value::as_f64);
    let u = |p: &str| v.pointer(p).and_then(Value::as_u64);
    let limit = |name: &str| {
        Some(Limit {
            pct: f(&format!("/rate_limits/{name}/used_percentage"))?,
            resets_at: u(&format!("/rate_limits/{name}/resets_at")).unwrap_or(0),
        })
    };
    let mut ctx_pct = f("/context_window/used_percentage");
    let ctx_size = u("/context_window/context_window_size");
    let ctx_used = u("/context_window/total_input_tokens");
    let mut window = ctx_used
        .zip(ctx_pct)
        .and_then(|(n, pct)| crate::window::from_reading(n, pct, ctx_size));
    let dir = s("/workspace/project_dir")
        .or_else(|| s("/workspace/current_dir"))
        .or_else(|| s("/cwd"));
    // A window smaller than the model's is proof that auto-compaction is on.
    let proven = window.is_some() && window != ctx_size;
    let compact_off =
        !proven && ctx_size.is_some() && off(dir.as_deref().map(std::path::Path::new));
    if compact_off {
        window = ctx_size;
    } else if !proven
        // A resumed or forked session reports a percent of the full window until its first
        // reply, which is also when `prompt_cache` appears.
        && v.get("prompt_cache").is_none()
        && s("/version").is_some_and(|v| pct_of_auto_window(&v))
        && let Some((n, full)) = ctx_used.filter(|n| *n > 0).zip(ctx_size)
    {
        let w = crate::window::guess(s("/model/id").as_deref(), Some(full), n);
        window = Some(w);
        ctx_pct = Some(n as f64 * 100.0 / w as f64);
    }
    Usage {
        app_limits: Vec::new(),
        session_id: s("/session_id"),
        transcript_path: s("/transcript_path"),
        model: s("/model/display_name").or_else(|| s("/model/id")),
        project: s("/workspace/repo/name").or_else(|| {
            dir.as_deref()?
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .filter(|n| !n.is_empty())
                .map(String::from)
        }),
        dir,
        cwd: s("/workspace/current_dir").or_else(|| s("/cwd")),
        session_name: s("/session_name"),
        window,
        compact_off,
        ctx_pct: ctx_pct.map(|p| p.min(100.0)),
        ctx_size,
        ctx_used,
        five_h: limit("five_hour"),
        seven_d: limit("seven_day"),
        spend: limit("spend_limit").map(|limit| Spend {
            limit,
            used_usd: f("/rate_limits/spend_limit/used_usd"),
            limit_usd: f("/rate_limits/spend_limit/limit_usd"),
            period: s("/rate_limits/spend_limit/period"),
        }),
        cost_usd: f("/cost/total_cost_usd"),
        duration_ms: u("/cost/total_duration_ms"),
        api_duration_ms: u("/cost/total_api_duration_ms"),
        lines_added: u("/cost/total_lines_added"),
        lines_removed: u("/cost/total_lines_removed"),
        effort: s("/effort/level"),
        fast: v.pointer("/fast_mode").and_then(Value::as_bool) == Some(true),
        thinking: v.pointer("/thinking/enabled").and_then(Value::as_bool) == Some(true),
        worktree: s("/workspace/git_worktree").or_else(|| s("/worktree/name")),
        cache: v
            .pointer("/prompt_cache")
            .filter(|c| c.is_object())
            .map(|_| CacheState {
                warm: v.pointer("/prompt_cache/warm").and_then(Value::as_bool) == Some(true),
                observed: v
                    .pointer("/prompt_cache/caching_observed")
                    .and_then(Value::as_bool)
                    == Some(true),
                hit: f("/prompt_cache/hit_ratio"),
                expires_at: u("/prompt_cache/expires_at"),
                last_miss_at: u("/prompt_cache/last_miss_at"),
                last_miss: s("/prompt_cache/last_miss_cause/causes/0"),
            }),
        pr: u("/pr/number").map(|number| Pr {
            number,
            review_state: s("/pr/review_state"),
            mr: s("/pr/kind").as_deref() == Some("mr"),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn load_reads_usage_json_or_defaults() {
        let d = std::env::temp_dir().join(format!("ari-usage-load-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(load(&d), Usage::default());
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("meta.json"), r#"{"cwd":"/x/proj"}"#).unwrap();
        assert_eq!(load(&d).dir.as_deref(), Some("/x/proj"), "no statusline");
        std::fs::write(d.join("usage.json"), r#"{"session_id":"s1"}"#).unwrap();
        assert_eq!(load(&d).session_id.as_deref(), Some("s1"));
        assert_eq!(load(&d).dir.as_deref(), Some("/x/proj"));
        std::fs::write(d.join("usage.json"), "not json").unwrap();
        let named = Usage {
            dir: Some("/x/proj".into()),
            ..Default::default()
        };
        assert_eq!(load(&d), named);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn full_payload() {
        let u = from_value(&json!({
            "session_id": "abc", "transcript_path": "/t.jsonl", "workspace": {"project_dir": "/home/u/ari/"},
            "model": {"id": "claude-opus-5-5", "display_name": "Opus"},
            "cost": {"total_cost_usd": 2.69, "total_duration_ms": 840000, "total_api_duration_ms": 594000,
                     "total_lines_added": 156, "total_lines_removed": 23},
            "context_window": {"total_input_tokens": 142000, "context_window_size": 200000, "used_percentage": 71,
                               "current_usage": null},
            "rate_limits": {"five_hour": {"used_percentage": 62.0, "resets_at": 1738425600},
                            "seven_day": {"used_percentage": 34.5, "resets_at": 1738857600}}
        }));
        assert_eq!(
            (u.effort.clone(), u.fast, u.worktree.clone()),
            (None, false, None)
        );
        let u2 = from_value(
            &json!({"effort": {"level": "high"}, "fast_mode": true, "worktree": {"name": "w"}}),
        );
        assert_eq!(
            (u2.effort.as_deref(), u2.fast, u2.worktree.as_deref()),
            (Some("high"), true, Some("w"))
        );
        let u3 =
            from_value(&json!({"workspace": {"git_worktree": "g"}, "worktree": {"name": "w"}}));
        assert_eq!(u3.worktree.as_deref(), Some("g"));
        assert_eq!(u.model.as_deref(), Some("Opus"));
        assert_eq!(
            u.project.as_deref(),
            Some("ari"),
            "folder name without a repo"
        );
        assert_eq!(u.dir.as_deref(), Some("/home/u/ari/"));
        assert_eq!(
            (u.ctx_pct, u.ctx_used, u.ctx_size),
            (Some(71.0), Some(142000), Some(200000))
        );
        assert_eq!(
            u.five_h,
            Some(Limit {
                pct: 62.0,
                resets_at: 1738425600
            })
        );
        assert_eq!(u.seven_d.unwrap().pct, 34.5);
        assert_eq!((u.cost_usd, u.api_duration_ms), (Some(2.69), Some(594000)));
    }

    #[test]
    fn the_window_is_where_it_compacts() {
        // Claude Code 2.1.354 on a 1M model.
        let at = |used: u64, pct: Value| {
            from_value(&json!({"context_window": {"total_input_tokens": used,
                "context_window_size": 1_000_000, "used_percentage": pct}}))
        };
        let u = at(159_950, json!(40));
        assert_eq!((u.window, u.ctx_size), (Some(400_000), Some(1_000_000)));
        assert_eq!(at(273_393, json!(27)).window, Some(1_000_000));
        assert_eq!(at(0, Value::Null).window, None, "no reply yet");
        assert_eq!(at(500_000, json!(125)).ctx_pct, Some(100.0));
    }

    #[test]
    fn a_resumed_session_reads_the_same_before_its_first_reply() {
        // A real resume: 23% before, 9% of the full window until the next reply.
        let at = |version: &str, extra: Value| {
            let mut v = json!({"version": version, "model": {"id": "claude-opus-5-5"},
                "context_window": {"total_input_tokens": 93_128,
                    "context_window_size": 1_000_000, "used_percentage": 9}});
            v.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            let u = from_value(&v);
            (u.window, u.ctx_pct.map(f64::round))
        };
        let full = (Some(1_000_000), Some(9.0));
        assert_eq!(at("2.1.352", json!({})), (Some(400_000), Some(23.0)));
        assert_eq!(at("2.1.352", json!({"prompt_cache": {"warm": true}})), full);
        assert_eq!(at("2.1.335", json!({})), full, "always of the full window");
        assert_eq!(at("", json!({})), full);
    }

    #[test]
    fn auto_compact_off_is_seen_before_the_first_reply_and_under_5_pct() {
        let at = |used: u64, pct: u64, off: bool, cache: bool| {
            let mut v = json!({"version": "2.1.354", "model": {"id": "claude-opus-5-6"},
                "context_window": {"total_input_tokens": used,
                    "context_window_size": 1_000_000, "used_percentage": pct}});
            if cache {
                v["prompt_cache"] = json!({"warm": true});
            }
            let u = parse(&v, |_| off);
            (u.window, u.ctx_pct.map(f64::round), u.compact_off)
        };
        let full = |pct: f64| (Some(1_000_000), Some(pct), true);
        assert_eq!(at(273_393, 27, true, false), full(27.0), "resumed");
        assert_eq!(at(273_393, 27, true, true), full(27.0));
        assert_eq!(
            at(40_000, 4, true, true),
            full(4.0),
            "too little to tell from"
        );
        // On: a smaller window is proof by itself, so the settings aren't asked.
        assert_eq!(
            at(160_000, 40, true, true),
            (Some(400_000), Some(40.0), false)
        );
        // On, resumed with little in it: 4% of the full window is 10% of the real one.
        assert_eq!(
            at(40_000, 4, false, false),
            (Some(400_000), Some(10.0), false)
        );
        assert_eq!(at(12_000, 3, false, true), (None, Some(3.0), false));
    }

    #[test]
    fn repo_name_and_title() {
        let u = from_value(&json!({"session_name": "next milestone",
            "workspace": {"current_dir": "/x/sub", "project_dir": "/x", "repo": {"owner": "Izuulo", "name": "tankobon"}}}));
        assert_eq!(
            (u.project.as_deref(), u.session_name.as_deref()),
            (Some("tankobon"), Some("next milestone"))
        );
    }

    #[test]
    fn prompt_cache() {
        let c = |v| from_value(&v).cache;
        assert_eq!(
            c(
                json!({"prompt_cache": {"warm": true, "caching_observed": true, "hit_ratio": 0.91, "expires_at": 1793920160,
                "last_miss_at": null, "last_miss_cause": {"causes": ["ttl_expired_1h"]}}})
            ),
            Some(CacheState {
                warm: true,
                observed: true,
                hit: Some(0.91),
                expires_at: Some(1793920160),
                last_miss_at: None,
                last_miss: Some("ttl_expired_1h".into())
            })
        );
        assert_eq!(c(json!({})), None);
    }

    #[test]
    fn spend_limit() {
        // The documented example (code.claude.com/docs/en/statusline).
        let u = from_value(
            &json!({"rate_limits": {"spend_limit": {"used_percentage": 62.8,
            "resets_at": 1740787200, "used_usd": 314.12, "limit_usd": 500, "period": "monthly"}}}),
        );
        let s = u.spend.unwrap();
        assert_eq!((s.limit.pct, s.limit.resets_at), (62.8, 1740787200));
        assert_eq!(s.dollars().as_deref(), Some("$314/$500"));
        assert_eq!(s.period.as_deref(), Some("monthly"));
        let bare = from_value(&json!({"rate_limits": {"spend_limit": {"used_percentage": 104.0}}}));
        assert_eq!(bare.spend.unwrap().dollars(), None);
        assert_eq!(from_value(&json!({"rate_limits": {}})).spend, None);
    }

    #[test]
    fn pull_request() {
        let pr = |v| from_value(&v).pr;
        assert_eq!(
            pr(json!({"pr": {"number": 14, "url": "https://x/14", "review_state": "approved"}})),
            Some(Pr {
                number: 14,
                review_state: Some("approved".into()),
                mr: false
            })
        );
        assert_eq!(
            pr(json!({"pr": {"number": 3, "kind": "mr"}})),
            Some(Pr {
                number: 3,
                review_state: None,
                mr: true
            })
        );
        assert_eq!(pr(json!({})), None);
    }

    #[test]
    fn missing_rate_limits_stay_none() {
        let u =
            from_value(&json!({"session_id": "abc", "context_window": {"current_usage": null}}));
        assert_eq!((u.five_h, u.seven_d, u.ctx_pct), (None, None, None));
        assert_eq!(from_value(&json!("garbage")), Usage::default());
    }
}
