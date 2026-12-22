//! `~/.config/ari/config.toml`. Every key optional; any problem falls back to defaults.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const THEMES: [&str; 9] = [
    "default",
    "soft",
    "vivid",
    "colorblind",
    "mono",
    "auto",
    "claude",
    "codex",
    "deepseek",
];
/// Colour roles a theme sets and `[colors]` can override.
pub const ROLES: [&str; 8] = [
    "good",
    "warn",
    "bad",
    "accent",
    "highlight",
    "info",
    "muted",
    "bar",
];
/// One switch for the statusline row.
pub struct Segment {
    pub id: &'static str,
    pub label: &'static str,
    /// A detail inside these items, gone when they are; empty for an item of its own.
    pub of: &'static [&'static str],
    /// Shown unless `hide` names it; the others only when `show` does.
    pub on: bool,
}

const fn item(id: &'static str, label: &'static str) -> Segment {
    Segment {
        id,
        label,
        of: &[],
        on: true,
    }
}

const fn extra(id: &'static str, label: &'static str) -> Segment {
    Segment {
        on: false,
        ..item(id, label)
    }
}

const fn detail(id: &'static str, label: &'static str, of: &'static [&'static str]) -> Segment {
    Segment {
        of,
        ..item(id, label)
    }
}

/// Everything the statusline row can show, in row order: what `hide` and `show` understand.
pub const SEGMENTS: [Segment; 30] = [
    item("verdict", "verdict · how it's going"),
    item("redo", "redo · repeated work"),
    item("test_changes", "test changes · ⚠ flags"),
    item("conflicts", "conflicts · file clashes"),
    item("now", "now · current step"),
    item("tasks", "tasks · task progress"),
    item("agents", "agents · running count"),
    item("errors", "errors · open errors"),
    item("tests", "tests · test results"),
    item("ctx", "ctx · context meter"),
    item("5h", "5h · 5-hour limit"),
    item("7d", "7d · weekly limit"),
    item("cost", "cost · session cost"),
    item("tokens", "tokens · token count"),
    extra("model", "model"),
    extra("effort", "effort level"),
    extra("fast", "fast mode"),
    extra("thinking", "thinking on"),
    extra("mode", "permission mode"),
    extra("folder", "folder · follows cd"),
    extra("branch", "git branch"),
    extra("pr", "pull request"),
    extra("lines", "lines added, removed"),
    extra("time", "session time"),
    extra("cache", "cache hit rate"),
    extra("spend", "spend limit"),
    detail("stuck_tokens", "tokens spent while stuck", &["verdict"]),
    detail("compact_forecast", "~4t · turns to compact", &["ctx"]),
    detail("resets", "↺ · time to limit reset", &["5h", "7d", "spend"]),
    detail("week_warning", "▲ · when 7d runs out", &["7d"]),
];
/// The panel's parts and whether each shows by default: `hide_panel` switches one off,
/// `show_panel` one on. `tasks` is the progress bar in the header; the rest are boxes.
pub const SECTIONS: [(&str, bool); 8] = [
    ("tasks", true),
    ("agents", true),
    ("usage", true),
    ("calls", true),
    ("errors", true),
    ("session", false),
    ("turns", false),
    ("git", false),
];
/// The boxes with a number key in `ari watch`, in key order. Errors has none: it comes and goes
/// by itself, and a stray key press must not silence it.
pub const BOX_KEYS: [&str; 6] = ["agents", "usage", "calls", "session", "turns", "git"];
/// The colours the settings screen steps through for a role, after `theme`.
pub const COLOR_CYCLE: [&str; 15] = [
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
    "gray",
    "darkgray",
    "lightred",
    "lightgreen",
    "lightyellow",
    "lightblue",
    "lightmagenta",
    "lightcyan",
];

const HEADER: &str = "# ARI settings. Edit here or press s in ari watch; changes apply live.\n# Every key: https://github.com/Izuulo/ari#config\n\n";

/// How a surface draws itself; an unknown name in the file counts as `full`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    Calm,
    Constellation,
    #[default]
    #[serde(other)]
    Full,
}

impl Look {
    pub fn next(self) -> Look {
        match self {
            Look::Full => Look::Calm,
            Look::Calm => Look::Constellation,
            Look::Constellation => Look::Full,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Look::Full => "full",
            Look::Calm => "calm",
            Look::Constellation => "constellation",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Surface {
    Watch,
    Hub,
    HubAll,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Views {
    pub watch: Look,
    pub hub: Look,
    pub hub_all: Look,
}

impl Views {
    pub fn get(&self, s: Surface) -> Look {
        match s {
            Surface::Watch => self.watch,
            Surface::Hub => self.hub,
            Surface::HubAll => self.hub_all,
        }
    }

    pub fn bump(&mut self, s: Surface) {
        let l = match s {
            Surface::Watch => &mut self.watch,
            Surface::Hub => &mut self.hub,
            Surface::HubAll => &mut self.hub_all,
        };
        *l = l.next();
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub position: Position,
    pub theme: String,
    /// Statusline segments to leave out.
    pub hide: Vec<String>,
    /// Statusline segments to add that are off by default.
    pub show: Vec<String>,
    /// Panel boxes to leave out.
    pub hide_panel: Vec<String>,
    /// Panel boxes to add that are off by default.
    pub show_panel: Vec<String>,
    pub face: bool,
    pub bell: bool,
    /// Hide finished subagents as soon as they finish (`ari watch`).
    pub auto_clear: bool,
    /// Hide subagents quiet for 5 min without finishing (`ari watch`).
    pub hide_stale: bool,
    pub ascii: bool,
    pub max_width: usize,
    pub retention_days: u64,
    pub chain: Chain,
    pub thresholds: Thresholds,
    pub notify: Notify,
    pub view: Views,
    /// Role → colour (`"red"`, `"#rrggbb"`, `"114"`), over the theme's.
    pub colors: BTreeMap<String, String>,
    pub prices: BTreeMap<String, Price>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Position {
    #[default]
    Top,
    Bottom,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Chain {
    pub commands: Vec<String>,
    pub timeout_ms: u64,
}

/// Where the session auto-compacts: worked out from its window, or a fixed % of it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(try_from = "RawCompactAt", into = "RawCompactAt")]
pub enum CompactAt {
    #[default]
    Auto,
    Pct(u8),
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum RawCompactAt {
    Pct(u8),
    Word(String),
}

impl TryFrom<RawCompactAt> for CompactAt {
    type Error = String;
    fn try_from(r: RawCompactAt) -> Result<Self, String> {
        let pct = match &r {
            RawCompactAt::Word(w) if w == "auto" => return Ok(CompactAt::Auto),
            RawCompactAt::Pct(p) => Some(*p),
            RawCompactAt::Word(w) => w.trim_end_matches([' ', '%']).trim().parse().ok(),
        };
        pct.filter(|p| (1..=100).contains(p))
            .map(CompactAt::Pct)
            .ok_or("compact_at must be \"auto\" or a percent from 1 to 100".into())
    }
}

impl From<CompactAt> for RawCompactAt {
    fn from(c: CompactAt) -> Self {
        match c {
            CompactAt::Pct(p) => RawCompactAt::Pct(p),
            CompactAt::Auto => RawCompactAt::Word("auto".into()),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(from = "RawThresholds")]
pub struct Thresholds {
    pub ctx_warn: u8,
    pub ctx_crit: u8,
    pub stuck_repeats: u8,
    pub compact_at: CompactAt,
}

/// `Thresholds` as files hold it, 0.4's `compact_pct` included.
#[derive(Deserialize, Default)]
#[serde(default)]
struct RawThresholds {
    ctx_warn: Option<u8>,
    ctx_crit: Option<u8>,
    stuck_repeats: Option<u8>,
    compact_at: Option<CompactAt>,
    compact_pct: Option<u8>,
}

impl From<RawThresholds> for Thresholds {
    fn from(r: RawThresholds) -> Self {
        let d = Thresholds::default();
        Thresholds {
            ctx_warn: r.ctx_warn.unwrap_or(d.ctx_warn),
            ctx_crit: r.ctx_crit.unwrap_or(d.ctx_crit),
            stuck_repeats: r.stuck_repeats.unwrap_or(d.stuck_repeats),
            // The settings screen saved every key, so 90, the old default, was rarely a choice.
            compact_at: r.compact_at.unwrap_or(match r.compact_pct {
                None | Some(90) => CompactAt::Auto,
                Some(p) => CompactAt::Pct(p.clamp(1, 100)),
            }),
        }
    }
}

/// Verdict ids `notify.on` accepts, in settings order.
pub const NOTIFY_ON: [&str; 5] = ["needs_you", "stuck", "blocked", "done", "idle"];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Notify {
    pub desktop: bool,
    pub on: Vec<String>,
    /// ntfy topic URL; empty is off.
    pub ntfy: String,
}

/// A usable ntfy URL: http(s), no whitespace.
pub fn ntfy_ok(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && !url.contains(char::is_whitespace)
}

/// Dollars per million tokens.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            position: Position::Top,
            theme: "default".into(),
            hide: Vec::new(),
            show: Vec::new(),
            hide_panel: Vec::new(),
            show_panel: Vec::new(),
            face: false,
            bell: false,
            auto_clear: false,
            hide_stale: false,
            ascii: false,
            max_width: 0,
            retention_days: 7,
            chain: Chain::default(),
            thresholds: Thresholds::default(),
            notify: Notify::default(),
            view: Views::default(),
            colors: BTreeMap::new(),
            prices: BTreeMap::new(),
        }
    }
}

impl Default for Chain {
    fn default() -> Self {
        Chain {
            commands: Vec::new(),
            timeout_ms: 300,
        }
    }
}

impl Default for Thresholds {
    fn default() -> Self {
        Thresholds {
            ctx_warn: 60,
            ctx_crit: 80,
            stuck_repeats: 3,
            compact_at: CompactAt::Auto,
        }
    }
}

impl Default for Notify {
    fn default() -> Self {
        Notify {
            desktop: true,
            on: ["needs_you", "stuck", "blocked", "done"]
                .map(String::from)
                .to_vec(),
            ntfy: String::new(),
        }
    }
}

impl Config {
    /// Is this statusline switch on?
    pub fn shows(&self, id: &str) -> bool {
        let on = SEGMENTS.iter().any(|s| s.id == id && s.on) || self.show.iter().any(|h| h == id);
        on && !self.hide.iter().any(|h| h == id)
    }

    /// Is this panel box switched on?
    pub fn panel_on(&self, id: &str) -> bool {
        let on = SECTIONS.contains(&(id, true)) || self.show_panel.iter().any(|h| h == id);
        on && !self.hide_panel.iter().any(|h| h == id)
    }

    /// Switch a panel box, leaving in the lists only what differs from the default.
    pub fn set_panel(&mut self, id: &str, on: bool) {
        self.hide_panel.retain(|h| h != id);
        self.show_panel.retain(|h| h != id);
        if self.panel_on(id) != on {
            let list = if on {
                &mut self.show_panel
            } else {
                &mut self.hide_panel
            };
            list.push(id.into());
        }
    }
}

pub fn path() -> Option<PathBuf> {
    crate::paths::config_root().map(|d| d.join("config.toml"))
}

pub fn parse(text: &str) -> Config {
    toml::from_str(text).unwrap_or_default()
}

/// A missing file is the defaults; an unreadable or broken one is an error naming the line.
pub fn load_from(p: &Path) -> Result<Config, String> {
    match std::fs::read_to_string(p) {
        Ok(t) => toml::from_str(&t).map_err(|e| e.to_string().trim_end().to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn load_checked() -> Result<Config, String> {
    path().map_or(Ok(Config::default()), |p| load_from(&p))
}

pub fn load() -> Config {
    load_checked().unwrap_or_default()
}

fn to_file_text(cfg: &Config) -> Result<String, toml::ser::Error> {
    Ok(HEADER.to_string() + &toml::to_string_pretty(cfg)?)
}

pub fn save_to(p: &Path, cfg: &Config) -> std::io::Result<()> {
    let text = to_file_text(cfg).map_err(std::io::Error::other)?;
    // A dotfile manager's symlink stays a symlink: write where it points.
    let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)?;
    }
    crate::paths::write_atomic(&p, text.as_bytes())
}

pub fn save(cfg: &Config) -> std::io::Result<()> {
    save_to(
        &path().ok_or_else(|| std::io::Error::other("no HOME"))?,
        cfg,
    )
}

/// Values ARI can't use and quietly replaces with defaults, one line each.
pub fn problems(cfg: &Config) -> Vec<String> {
    use std::str::FromStr;
    let mut out = Vec::new();
    if !THEMES.contains(&cfg.theme.as_str()) {
        out.push(format!("unknown theme \"{}\"", cfg.theme));
    }
    for (role, value) in &cfg.colors {
        if !ROLES.contains(&role.as_str()) {
            out.push(format!("unknown colour role \"{role}\""));
        } else if ratatui::style::Color::from_str(value).is_err() {
            out.push(format!("{role}: can't read colour \"{value}\""));
        }
    }
    for (key, ids) in [("hide", &cfg.hide), ("show", &cfg.show)] {
        for id in ids {
            if !SEGMENTS.iter().any(|s| s.id == id) {
                out.push(format!("{key}: unknown segment \"{id}\""));
            }
        }
    }
    for (key, ids) in [
        ("hide_panel", &cfg.hide_panel),
        ("show_panel", &cfg.show_panel),
    ] {
        for id in ids {
            if !SECTIONS.iter().any(|s| s.0 == id) {
                out.push(format!("{key}: unknown section \"{id}\""));
            }
        }
    }
    for id in &cfg.notify.on {
        if !NOTIFY_ON.contains(&id.as_str()) {
            out.push(format!("notify.on: unknown verdict \"{id}\""));
        }
    }
    if !cfg.notify.ntfy.is_empty() && !ntfy_ok(&cfg.notify.ntfy) {
        out.push(format!(
            "notify.ntfy: not an http(s) URL \"{}\"",
            cfg.notify.ntfy
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_at_reads_auto_and_percents_and_refuses_the_rest() {
        let at = |v: &str| {
            toml::from_str::<Config>(&format!("[thresholds]\ncompact_at = {v}\n"))
                .map(|c| c.thresholds.compact_at)
                .map_err(|e| e.to_string())
        };
        assert_eq!(at("\"auto\""), Ok(CompactAt::Auto));
        for p in ["85", "\"85\"", "\"85%\"", "\" 85 % \""] {
            assert_eq!(at(p), Ok(CompactAt::Pct(85)), "{p}");
        }
        for bad in ["\"atuo\"", "\"\"", "0", "101", "\"300%\"", "true"] {
            assert!(at(bad).is_err(), "{bad}");
        }
        assert!(
            at("\"atuo\"")
                .unwrap_err()
                .contains("\"auto\" or a percent")
        );
    }

    #[test]
    fn readme_lists_every_statusline_switch() {
        let readme = include_str!("../README.md");
        let tables = readme.split("| `hide` id |").nth(1).unwrap();
        let tables = tables.split("| Theme |").next().unwrap();
        let (hide, show) = tables.split_once("| `show` id |").unwrap();
        for s in &SEGMENTS {
            let table = if s.on { hide } else { show };
            assert!(table.contains(&format!("`{}`", s.id)), "{}", s.id);
        }
    }

    #[test]
    fn defaults() {
        let c = parse("");
        assert_eq!(c, Config::default());
        assert_eq!(c.position, Position::Top);
        assert_eq!((c.retention_days, c.chain.timeout_ms), (7, 300));
        assert_eq!((c.thresholds.ctx_warn, c.thresholds.ctx_crit), (60, 80));
        assert!(!c.face && !c.bell);
    }

    #[test]
    fn partial_override_and_garbage() {
        let c = parse(
            "position = \"bottom\"\nhide = [\"cost\"]\n[chain]\ncommands = [\"x\"]\n[thresholds]\nctx_warn = 50\n",
        );
        assert_eq!(c.position, Position::Bottom);
        assert_eq!(c.hide, vec!["cost"]);
        assert_eq!(c.chain.commands, vec!["x"]);
        assert_eq!(
            (
                c.chain.timeout_ms,
                c.thresholds.ctx_warn,
                c.thresholds.ctx_crit
            ),
            (300, 50, 80)
        );
        assert_eq!(parse("position = 12\n[[[nope"), Config::default());
        let p = parse("[prices]\n\"claude-opus-5-5\" = { input = 5.0, cache_read = 0.5 }\n");
        assert_eq!(p.prices["claude-opus-5-5"].cache_read, 0.5);
    }

    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.chain.commands = vec!["bash ~/.claude/x.sh".into()];
        c.hide = vec!["cost".into(), "tokens".into()];
        c.theme = "mono".into();
        c.colors.insert("bad".into(), "lightred".into());
        c.notify.ntfy = "https://ntfy.sh/t".into();
        c.notify.on = vec!["idle".into()];
        c.view.hub = Look::Constellation;
        assert_eq!(parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn view_defaults_cycles_and_parses() {
        assert_eq!(Config::default().view, Views::default());
        assert_eq!(Look::Full.next(), Look::Calm);
        assert_eq!(Look::Calm.next(), Look::Constellation);
        assert_eq!(Look::Constellation.next(), Look::Full);
        let c = parse("[view]\nwatch = \"calm\"\nhub_all = \"constellation\"\n");
        assert_eq!(
            (c.view.watch, c.view.hub, c.view.hub_all),
            (Look::Calm, Look::Full, Look::Constellation)
        );
        let mut v = Views::default();
        v.bump(Surface::Hub);
        assert_eq!(v.get(Surface::Hub), Look::Calm);
        assert_eq!(v.get(Surface::Watch), Look::Full);
    }

    #[test]
    fn compact_at_parses_and_takes_over_compact_pct() {
        let at = |t: &str| parse(&format!("[thresholds]\n{t}\n")).thresholds.compact_at;
        assert_eq!(parse("").thresholds.compact_at, CompactAt::Auto);
        assert_eq!(at("compact_at = \"auto\""), CompactAt::Auto);
        assert_eq!(at("compact_at = 85"), CompactAt::Pct(85));
        assert_eq!(at("compact_pct = 90"), CompactAt::Auto, "the old default");
        assert_eq!(at("compact_pct = 75"), CompactAt::Pct(75));
        assert_eq!(
            at("compact_pct = 75\ncompact_at = \"auto\""),
            CompactAt::Auto
        );
        let c = parse("[thresholds]\nctx_warn = 50\ncompact_pct = 75\n");
        assert_eq!((c.thresholds.ctx_warn, c.thresholds.ctx_crit), (50, 80));
        let text = to_file_text(&c).unwrap();
        assert!(text.contains("compact_at = 75"), "{text}");
        assert!(!text.contains("compact_pct"), "{text}");
        assert!(
            to_file_text(&Config::default())
                .unwrap()
                .contains("compact_at = \"auto\"")
        );
    }

    #[test]
    fn unknown_view_is_full_and_keeps_other_settings() {
        let c = parse("bell = true\n[view]\nwatch = \"zen\"\n");
        assert_eq!(c.view.watch, Look::Full);
        assert!(c.bell);
    }

    #[test]
    fn panel_boxes_switch_on_and_off() {
        let mut c = parse("");
        assert!(c.panel_on("calls") && !c.panel_on("git") && !c.panel_on("nope"));
        c.set_panel("git", true);
        c.set_panel("calls", false);
        assert_eq!(
            (c.show_panel.clone(), c.hide_panel.clone()),
            (vec!["git".into()], vec!["calls".into()])
        );
        assert!(c.panel_on("git") && !c.panel_on("calls"));
        c.set_panel("git", false);
        c.set_panel("calls", true);
        assert_eq!(c, Config::default(), "back to the defaults leaves no trace");
        // A file from before these were off by default.
        let mut old = parse("hide_panel = [\"turns\"]\n");
        assert!(!old.panel_on("turns"));
        old.set_panel("turns", true);
        assert!(old.panel_on("turns") && old.hide_panel.is_empty());
        for id in BOX_KEYS {
            assert!(SECTIONS.iter().any(|s| s.0 == id), "{id}");
        }
    }

    #[test]
    fn hide_panel_parses_apart_from_hide() {
        let c = parse("hide = [\"agents\"]\nhide_panel = [\"turns\"]\n");
        assert_eq!(c.hide, ["agents"]);
        assert_eq!(c.hide_panel, ["turns"]);
        assert!(parse("").hide_panel.is_empty());
    }

    #[test]
    fn theme_and_colors_parse() {
        let c = parse("theme = \"soft\"\n[colors]\ngood = \"#5fd787\"\n");
        assert_eq!(c.theme, "soft");
        assert_eq!(c.colors["good"], "#5fd787");
        let d = parse("");
        assert_eq!(d.theme, "default");
        assert!(d.colors.is_empty());
    }

    #[test]
    fn saved_file_has_header_and_parses() {
        let c = Config {
            theme: "vivid".into(),
            hide: vec!["tasks".into()],
            ..Config::default()
        };
        let text = to_file_text(&c).unwrap();
        assert!(text.starts_with("# ARI settings."), "{text}");
        assert_eq!(parse(&text), c);
    }

    #[test]
    fn load_from_and_save_to() {
        let dir = std::env::temp_dir().join(format!("ari-cfg-{}", std::process::id()));
        let p = dir.join("ari").join("config.toml");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load_from(&p), Ok(Config::default()));
        let c = Config {
            bell: true,
            ..Config::default()
        };
        save_to(&p, &c).unwrap();
        assert_eq!(load_from(&p), Ok(c));
        std::fs::write(&p, "face = [[[").unwrap();
        assert!(load_from(&p).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn save_follows_a_symlink() {
        let dir = std::env::temp_dir().join(format!("ari-cfg-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let real = dir.join("dotfiles.toml");
        let link = dir.join("config.toml");
        std::fs::write(&real, "bell = false\n").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let c = Config {
            bell: true,
            ..Config::default()
        };
        save_to(&link, &c).unwrap();
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(load_from(&real), Ok(c));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn problems_name_each_bad_value() {
        let mut c = Config {
            theme: "neon".into(),
            ..Config::default()
        };
        c.colors.insert("shiny".into(), "red".into());
        c.colors.insert("good".into(), "#zz".into());
        c.hide = vec!["nope".into(), "cost".into()];
        // `usage` is a panel section, not a statusline segment.
        c.hide_panel = vec!["usage".into(), "cost".into()];
        let p = problems(&c);
        assert_eq!(p.len(), 5, "{p:?}");
        for word in [
            "neon",
            "shiny",
            "#zz",
            "nope",
            "hide_panel: unknown section \"cost\"",
        ] {
            assert!(p.iter().any(|l| l.contains(word)), "{word} in {p:?}");
        }
        assert!(problems(&Config::default()).is_empty());
    }

    #[test]
    fn notify_defaults_and_parse() {
        let d = parse("");
        assert!(d.notify.desktop);
        assert_eq!(d.notify.on, ["needs_you", "stuck", "blocked", "done"]);
        assert_eq!(d.notify.ntfy, "");
        let c = parse("[notify]\ndesktop = false\non = [\"done\"]\nntfy = \"https://ntfy.sh/x\"\n");
        assert!(!c.notify.desktop);
        assert_eq!(c.notify.on, ["done"]);
        assert_eq!(c.notify.ntfy, "https://ntfy.sh/x");
    }

    #[test]
    fn problems_name_bad_notify_values() {
        let mut c = Config::default();
        c.notify.on = vec!["nope".into(), "done".into()];
        c.notify.ntfy = "-o /tmp/x".into();
        let p = problems(&c);
        assert_eq!(p.len(), 2, "{p:?}");
        assert!(p.iter().any(|l| l.contains("nope")));
        assert!(p.iter().any(|l| l.contains("-o /tmp/x")));
        c.notify.on = vec!["idle".into()];
        c.notify.ntfy = "https://ntfy.sh/x".into();
        assert!(problems(&c).is_empty());
        assert!(ntfy_ok("http://h/t"));
        assert!(!ntfy_ok(""));
        assert!(!ntfy_ok("https://h/a b"));
        assert!(!ntfy_ok("ftp://h/t"));
    }

    #[test]
    fn color_names_parse() {
        use std::str::FromStr;
        for name in COLOR_CYCLE.iter().chain(&["#5fd787", "114"]) {
            assert!(
                ratatui::style::Color::from_str(name).is_ok(),
                "{name} should parse"
            );
        }
    }
}
