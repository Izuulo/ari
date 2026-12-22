//! The settings screen in `ari watch` (`s`): every row, its value, how it steps, and the screen.

use crate::config::{self, COLOR_CYCLE, CompactAt, Config, Look, Position, SEGMENTS, THEMES};
use crate::editor::Editor;
use crate::event::truncate;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

/// The list column's width when the live preview sits beside it.
pub const LIST_W: u16 = 48;
/// The narrowest window that gets the preview.
pub const PREVIEW_MIN_W: u16 = 110;
const KEYS: &str = "↑↓ move · ←→ change · ⏎ change or type · d default · esc back";
const TYPING: &str = "⏎ save · esc cancel · ctrl-u clear";
const LABEL_W: usize = 25;

pub struct Screen<'a> {
    pub cfg: &'a Config,
    /// Index into `items(cfg, models)`.
    pub sel: usize,
    /// Models the watched session used: each gets a price row.
    pub models: &'a [String],
    /// The text row being typed into.
    pub editor: Option<&'a Editor>,
    /// The config file, as shown in the title.
    pub path: &'a str,
    /// Why config.toml couldn't be read; edits are refused while set.
    pub error: Option<&'a str>,
    /// Replaces the key hint (a failed save, a refused edit).
    pub note: Option<&'a str>,
    /// The panel drawn with `cfg`, already themed; shown when the window is wide enough.
    pub preview: Option<Vec<Line<'static>>>,
    pub color: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub group: &'static str,
    /// A `Config` field, `color.<role>`, `hide.<segment>`, `show.<segment>`, `hide_panel.<section>`,
    /// `notify_on.<verdict>`, `chain.<index>`, `chain.add` or `price.<model>`.
    pub key: String,
    pub label: String,
}

fn look_step(l: Look, d: i64) -> Look {
    if d > 0 { l.next() } else { l.next().next() }
}

/// The rows above the statusline switches.
const FIRST: [(&str, &str, &str); 16] = [
    ("LOOK", "theme", "theme"),
    ("LOOK", "face", "face"),
    ("LOOK", "ascii", "ascii glyphs"),
    ("LOOK", "view.watch", "watch view"),
    ("LOOK", "view.hub", "hub view"),
    ("LOOK", "view.hub_all", "hub --all view"),
    ("COLOURS", "color.good", "good"),
    ("COLOURS", "color.warn", "warn"),
    ("COLOURS", "color.bad", "bad"),
    ("COLOURS", "color.accent", "accent"),
    ("COLOURS", "color.highlight", "highlight"),
    ("COLOURS", "color.info", "info"),
    ("COLOURS", "color.muted", "muted"),
    ("COLOURS", "color.bar", "bar"),
    ("STATUSLINE", "position", "row"),
    ("STATUSLINE", "max_width", "width"),
];
/// The rows below them.
const NEXT: [(&str, &str, &str); 22] = [
    ("PANEL", "hide_panel.tasks", "task checklist"),
    ("PANEL", "hide_panel.agents", "agents · subagents"),
    ("PANEL", "hide_panel.errors", "errors · failed calls"),
    ("PANEL", "hide_panel.usage", "usage · context, limits"),
    ("PANEL", "hide_panel.session", "session · cost, time"),
    ("PANEL", "hide_panel.calls", "calls · recent tool calls"),
    ("PANEL", "hide_panel.turns", "turns · recent turns"),
    ("PANEL", "hide_panel.git", "git · commits, PRs"),
    ("PANEL", "auto_clear", "auto-clear done agents"),
    ("PANEL", "hide_stale", "hide stale agents"),
    ("ALERTS", "bell", "bell"),
    ("ALERTS", "notify.desktop", "desktop notifications"),
    ("ALERTS", "notify_on.needs_you", "notify · needs you"),
    ("ALERTS", "notify_on.stuck", "notify · stuck"),
    ("ALERTS", "notify_on.blocked", "notify · blocked"),
    ("ALERTS", "notify_on.done", "notify · done"),
    ("ALERTS", "notify_on.idle", "notify · idle (turn ended)"),
    ("ALERTS", "notify.ntfy", "ntfy push URL"),
    ("ALERTS", "ctx_warn", "context warn"),
    ("ALERTS", "ctx_crit", "context critical"),
    ("ALERTS", "stuck_repeats", "stuck after"),
    ("ALERTS", "compact_at", "compacts at"),
];

/// Every row: the statusline switches come from `SEGMENTS`, and each chained command and each
/// model (priced already, or in `models`) has its own.
pub fn items(cfg: &Config, models: &[String]) -> Vec<Item> {
    let row = |group, key: &str, label: &str| Item {
        group,
        key: key.into(),
        label: label.into(),
    };
    let fixed = |&(group, key, label): &(&'static str, &str, &str)| row(group, key, label);
    let switches = |group, on: bool, details: bool| {
        let list = if on { "hide" } else { "show" };
        SEGMENTS
            .iter()
            .filter(move |s| s.on == on && s.of.is_empty() != details)
            .map(move |s| row(group, &format!("{list}.{}", s.id), s.label))
    };
    let mut out: Vec<Item> = FIRST.iter().map(fixed).collect();
    out.extend(switches("STATUSLINE", true, false));
    out.extend(switches("STATUSLINE DETAILS", true, true));
    out.extend(switches("MORE FOR THE STATUSLINE", false, false));
    out.extend(NEXT.iter().map(fixed));
    let chain = "CHAINED STATUSLINE";
    out.extend(
        (0..cfg.chain.commands.len())
            .map(|i| row(chain, &format!("chain.{i}"), &format!("command {}", i + 1))),
    );
    out.push(row(chain, "chain.add", "add a command"));
    out.push(row(chain, "chain.timeout_ms", "skip when slower than"));
    let mut priced: Vec<&String> = cfg.prices.keys().chain(models).collect();
    priced.sort();
    priced.dedup();
    out.extend(priced.into_iter().map(|m| {
        let label = truncate(&crate::tokens::short_model(m), LABEL_W);
        row(
            "PRICES ($ PER MILLION TOKENS)",
            &format!("price.{m}"),
            &label,
        )
    }));
    out.push(row("DATA", "retention_days", "keep logs"));
    out
}

/// Rows you type into.
pub fn is_text(key: &str) -> bool {
    key == "notify.ntfy"
        || key.starts_with("price.")
        || (key.starts_with("chain.") && key != "chain.timeout_ms")
}

fn command(key: &str) -> Option<usize> {
    key.strip_prefix("chain.")?.parse().ok()
}

/// What the editor opens on.
pub fn text(cfg: &Config, key: &str) -> String {
    if let Some(m) = key.strip_prefix("price.") {
        return cfg
            .prices
            .get(m)
            .map(|p| format!("{} {}", p.input, p.cache_read))
            .unwrap_or_default();
    }
    if let Some(i) = command(key) {
        return cfg.chain.commands.get(i).cloned().unwrap_or_default();
    }
    match key {
        "notify.ntfy" => cfg.notify.ntfy.clone(),
        _ => String::new(),
    }
}

/// Store what was typed; the reason when it can't be used, with nothing changed.
pub fn set_text(cfg: &mut Config, key: &str, typed: &str) -> Result<(), String> {
    let typed = typed.trim();
    if let Some(m) = key.strip_prefix("price.") {
        if typed.is_empty() {
            cfg.prices.remove(m);
            return Ok(());
        }
        let n: Vec<f64> = typed
            .split([' ', ',', '$'])
            .filter(|w| !w.is_empty())
            .map_while(|w| w.parse().ok())
            .filter(|n: &f64| n.is_finite() && *n >= 0.0)
            .collect();
        let words = typed.split([' ', ',', '$']).filter(|w| !w.is_empty());
        let (2, [input, cache_read]) = (words.count(), n.as_slice()) else {
            return Err("two prices, input then cache read: 5 0.5".into());
        };
        let p = cfg.prices.entry(m.into()).or_default();
        (p.input, p.cache_read) = (*input, *cache_read);
        return Ok(());
    }
    if let Some(i) = command(key) {
        if i >= cfg.chain.commands.len() {
            return Err("that command is gone from the file".into());
        }
        if typed.is_empty() {
            cfg.chain.commands.remove(i);
        } else {
            cfg.chain.commands[i] = typed.into();
        }
        return Ok(());
    }
    match key {
        "chain.add" if !typed.is_empty() => cfg.chain.commands.push(typed.into()),
        "notify.ntfy" if !typed.is_empty() && !config::ntfy_ok(typed) => {
            return Err("needs an http(s) URL, like https://ntfy.sh/your-topic".into());
        }
        "notify.ntfy" => cfg.notify.ntfy = typed.into(),
        _ => {}
    }
    Ok(())
}

/// An on/off row's off-list and id: `hide.<segment>` or `hide_panel.<section>`.
fn switch<'a>(cfg: &'a Config, key: &'a str) -> Option<(&'a Vec<String>, &'a str)> {
    match key.split_once('.')? {
        ("hide", id) => Some((&cfg.hide, id)),
        ("hide_panel", id) => Some((&cfg.hide_panel, id)),
        _ => None,
    }
}

fn switch_mut<'a>(cfg: &'a mut Config, key: &'a str) -> Option<(&'a mut Vec<String>, &'a str)> {
    match key.split_once('.')? {
        ("hide", id) => Some((&mut cfg.hide, id)),
        ("hide_panel", id) => Some((&mut cfg.hide_panel, id)),
        _ => None,
    }
}

fn on(b: bool) -> String {
    if b { "on" } else { "off" }.into()
}

/// What the row shows.
pub fn value(cfg: &Config, key: &str) -> String {
    let t = &cfg.thresholds;
    if let Some(role) = key.strip_prefix("color.") {
        return cfg
            .colors
            .get(role)
            .cloned()
            .unwrap_or_else(|| "theme".into());
    }
    if let Some(id) = key.strip_prefix("show.") {
        return on(cfg.shows(id));
    }
    if let Some((list, id)) = switch(cfg, key) {
        return on(!list.iter().any(|h| h == id));
    }
    if let Some(id) = key.strip_prefix("notify_on.") {
        return on(cfg.notify.on.iter().any(|v| v == id));
    }
    if let Some(m) = key.strip_prefix("price.") {
        return cfg.prices.get(m).map_or("not set".into(), |p| {
            format!("{} in · {} cached", p.input, p.cache_read)
        });
    }
    if let Some(i) = command(key) {
        return cfg.chain.commands.get(i).cloned().unwrap_or_default();
    }
    match key {
        "notify.ntfy" if cfg.notify.ntfy.is_empty() => "off".into(),
        "notify.ntfy" => cfg.notify.ntfy.clone(),
        "chain.add" => "⏎".into(),
        "chain.timeout_ms" => format!("{} ms", cfg.chain.timeout_ms),
        "notify.desktop" => on(cfg.notify.desktop),
        "theme" => cfg.theme.clone(),
        "face" => on(cfg.face),
        "ascii" => on(cfg.ascii),
        "view.watch" => cfg.view.watch.name().into(),
        "view.hub" => cfg.view.hub.name().into(),
        "view.hub_all" => cfg.view.hub_all.name().into(),
        "bell" => on(cfg.bell),
        "auto_clear" => on(cfg.auto_clear),
        "hide_stale" => on(cfg.hide_stale),
        "position" => match cfg.position {
            Position::Top => "top".into(),
            Position::Bottom => "bottom".into(),
        },
        "max_width" if cfg.max_width == 0 => "auto".into(),
        "max_width" => cfg.max_width.to_string(),
        "ctx_warn" => format!("{}%", t.ctx_warn),
        "ctx_crit" => format!("{}%", t.ctx_crit),
        "compact_at" => match t.compact_at {
            CompactAt::Auto => "auto".into(),
            CompactAt::Pct(p) => format!("{p}%"),
        },
        "stuck_repeats" => format!("{} repeats", t.stuck_repeats),
        "retention_days" if cfg.retention_days == 1 => "1 day".into(),
        "retention_days" => format!("{} days", cfg.retention_days),
        _ => String::new(),
    }
}

/// `n` moved `by` within `lo..=hi`; a hand-written value outside the range is never pushed
/// further out or snapped in (no panic when the bounds cross, either).
fn nudge(n: i64, by: i64, lo: i64, hi: i64) -> i64 {
    (n + by).clamp(lo.min(n), hi.max(n))
}

/// Change the row one step: `dir` 1 forward, -1 back. On/off rows flip either way.
pub fn step(cfg: &mut Config, key: &str, dir: i8) {
    let d: i64 = if dir >= 0 { 1 } else { -1 };
    if let Some(role) = key.strip_prefix("color.") {
        // `theme` sits at both ends of the named colours; a hand-typed value steps to `theme`.
        let cur = cfg.colors.get(role).map(String::as_str);
        let next = match cur.map(|c| COLOR_CYCLE.iter().position(|n| *n == c)) {
            None if d > 0 => Some(COLOR_CYCLE[0]),
            None => Some(COLOR_CYCLE[COLOR_CYCLE.len() - 1]),
            Some(None) => None,
            Some(Some(i)) => COLOR_CYCLE.get((i as i64 + d) as usize).copied(),
        };
        match next {
            Some(c) => cfg.colors.insert(role.into(), c.into()),
            None => cfg.colors.remove(role),
        };
        return;
    }
    if let Some(id) = key.strip_prefix("show.") {
        let add = !cfg.shows(id);
        cfg.show.retain(|s| s != id);
        cfg.hide.retain(|s| s != id);
        if add {
            cfg.show.push(id.into());
        }
        return;
    }
    if let Some((list, id)) = switch_mut(cfg, key) {
        match list.iter().position(|h| h == id) {
            Some(i) => {
                list.remove(i);
            }
            None => list.push(id.into()),
        }
        return;
    }
    if let Some(id) = key.strip_prefix("notify_on.") {
        let set = !cfg.notify.on.iter().any(|v| v == id);
        let cur = &cfg.notify.on;
        cfg.notify.on = config::NOTIFY_ON
            .iter()
            .filter(|n| {
                if **n == id {
                    set
                } else {
                    cur.iter().any(|o| o == **n)
                }
            })
            .map(|n| n.to_string())
            .collect();
        return;
    }
    let t = &mut cfg.thresholds;
    match key {
        "theme" => {
            // An unknown theme counts as `default`.
            let i = THEMES.iter().position(|n| *n == cfg.theme).unwrap_or(0);
            let n = THEMES.len();
            cfg.theme = THEMES[if d > 0 { (i + 1) % n } else { (i + n - 1) % n }].into();
        }
        "face" => cfg.face ^= true,
        "ascii" => cfg.ascii ^= true,
        // Three looks: back is next twice.
        "view.watch" => cfg.view.watch = look_step(cfg.view.watch, d),
        "view.hub" => cfg.view.hub = look_step(cfg.view.hub, d),
        "view.hub_all" => cfg.view.hub_all = look_step(cfg.view.hub_all, d),
        "bell" => cfg.bell ^= true,
        "notify.desktop" => cfg.notify.desktop ^= true,
        "auto_clear" => cfg.auto_clear ^= true,
        "hide_stale" => cfg.hide_stale ^= true,
        "position" => {
            cfg.position = match cfg.position {
                Position::Top => Position::Bottom,
                Position::Bottom => Position::Top,
            }
        }
        "max_width" => {
            cfg.max_width = match (cfg.max_width, d > 0) {
                (0, true) => 40,
                (w, true) => (w + 20).min(200.max(w)),
                (w, false) if w <= 40 => 0,
                (w, false) => w - 20,
            }
        }
        "ctx_warn" => t.ctx_warn = nudge(t.ctx_warn.into(), 5 * d, 5, t.ctx_crit as i64 - 5) as u8,
        "ctx_crit" => {
            t.ctx_crit = nudge(t.ctx_crit.into(), 5 * d, t.ctx_warn as i64 + 5, 100) as u8
        }
        "stuck_repeats" => t.stuck_repeats = nudge(t.stuck_repeats.into(), d, 2, 10) as u8,
        // `auto` sits at both ends of 50% to 100%.
        "compact_at" => {
            t.compact_at = match (t.compact_at, d > 0) {
                (CompactAt::Auto, true) => CompactAt::Pct(50),
                (CompactAt::Auto, false) => CompactAt::Pct(100),
                (CompactAt::Pct(100..), true) | (CompactAt::Pct(..=50), false) => CompactAt::Auto,
                (CompactAt::Pct(p), _) => CompactAt::Pct(nudge(p.into(), 5 * d, 50, 100) as u8),
            }
        }
        "chain.timeout_ms" => {
            cfg.chain.timeout_ms = nudge(cfg.chain.timeout_ms as i64, 100 * d, 100, 5_000) as u64;
        }
        "retention_days" => cfg.retention_days = nudge(cfg.retention_days as i64, d, 1, 90) as u64,
        _ => {}
    }
}

/// The screen: title, list (scrolled to `sel`) with the preview beside it, key hint.
pub fn lines(s: &Screen, w: u16, h: u16) -> Vec<Line<'static>> {
    if w < 40 || h < 10 {
        return vec![Line::from("settings need 40×10")];
    }
    let st = |style: Style| if s.color { style } else { Style::default() };
    let bold = Style::new().add_modifier(Modifier::BOLD);
    let dim = Style::new().add_modifier(Modifier::DIM);
    let (w, h) = (w as usize, h as usize);
    let preview = s.preview.as_ref().filter(|_| w >= PREVIEW_MIN_W as usize);
    let list_w = if preview.is_some() {
        LIST_W as usize
    } else {
        w
    };
    let pal = crate::theme::Palette::new(s.cfg);

    let mut out = Vec::with_capacity(h);
    let path = truncate(s.path, w.saturating_sub(16));
    let gap = w.saturating_sub(13 + path.width() + 1);
    out.push(Line::from(vec![
        Span::styled(" ARI settings", st(bold)),
        Span::raw(" ".repeat(gap)),
        Span::styled(path, st(dim)),
    ]));
    if let Some(e) = s.error {
        // toml's message runs on with a code snippet; its first line names the spot.
        let e = e.lines().next().unwrap_or(e);
        let e = truncate(&format!(" config.toml: {e}"), w);
        out.push(Line::from(Span::styled(e, st(Style::new().fg(Color::Red)))));
    }

    // Group headers and rows; remember which row is selected.
    let mut rows: Vec<Vec<Span<'static>>> = Vec::new();
    let mut sel_row = 0;
    let mut group = "";
    for (i, it) in items(s.cfg, s.models).into_iter().enumerate() {
        if it.group != group {
            group = it.group;
            rows.push(vec![Span::styled(
                format!(" {group}"),
                st(dim.add_modifier(Modifier::BOLD)),
            )]);
        }
        let picked = i == s.sel;
        if picked {
            sel_row = rows.len();
        }
        let mark = if picked { "▸" } else { " " };
        let label = format!(" {mark} {:<LABEL_W$} ", it.label);
        let mut row = vec![Span::styled(
            label,
            st(if picked { bold } else { Style::default() }),
        )];
        // A command can hold newlines; a row can't.
        let v = value(s.cfg, &it.key).replace(char::is_control, " ");
        if let Some(role) = it.key.strip_prefix("color.") {
            let c = pal.role(role).unwrap_or(Color::Reset);
            row.push(Span::styled("■", st(Style::new().fg(c))));
            row.push(Span::raw(" "));
        }
        row.push(Span::styled(
            v,
            st(if picked { bold } else { Style::default() }),
        ));
        rows.push(row);
    }

    let body_h = h - out.len() - 1 - usize::from(s.editor.is_some());
    let start = (sel_row + 1).saturating_sub(body_h);
    let empty: Vec<Span<'static>> = Vec::new();
    for k in 0..body_h {
        let row = rows.get(start + k).unwrap_or(&empty);
        let mut spans = fit(row, list_w);
        if let Some(p) = preview {
            spans.push(Span::styled("│", st(dim)));
            if let Some(pl) = p.get(k) {
                spans.extend(fit(&pl.spans, w - list_w - 1));
            }
        }
        out.push(Line::from(spans));
    }
    if let Some(e) = s.editor {
        let label = format!(" {}: ", e.label);
        let [before, under, after] = e.line(w.saturating_sub(label.width() + 1));
        let cursor = if s.color {
            Style::new().add_modifier(Modifier::REVERSED)
        } else {
            Style::default()
        };
        out.push(Line::from(vec![
            Span::styled(label, st(bold)),
            Span::raw(before),
            Span::styled(under, cursor),
            Span::raw(after),
        ]));
    }
    let keys = if s.editor.is_some() { TYPING } else { KEYS };
    let foot = truncate(s.note.unwrap_or(keys), w.saturating_sub(1));
    let foot_style = if s.note.is_some() {
        Style::new().fg(Color::Yellow)
    } else {
        dim
    };
    out.push(Line::from(Span::styled(format!(" {foot}"), st(foot_style))));
    out
}

/// Spans cut to `w` columns and padded to exactly `w`.
fn fit(spans: &[Span<'static>], w: usize) -> Vec<Span<'static>> {
    let mut out = Vec::new();
    let mut used = 0;
    for sp in spans {
        if used >= w {
            break;
        }
        let text = if used + sp.content.width() > w {
            truncate(&sp.content, w - used)
        } else {
            sp.content.to_string()
        };
        used += text.width();
        out.push(Span::styled(text, sp.style));
    }
    if used < w {
        out.push(Span::raw(" ".repeat(w - used)));
    }
    out
}

/// Put the row back to its default.
pub fn reset(cfg: &mut Config, key: &str) {
    let def = Config::default();
    if let Some(role) = key.strip_prefix("color.") {
        cfg.colors.remove(role);
        return;
    }
    if let Some((list, id)) = switch_mut(cfg, key) {
        list.retain(|h| h != id);
        return;
    }
    if let Some(id) = key.strip_prefix("notify_on.") {
        let set = def.notify.on.iter().any(|v| v == id);
        if cfg.notify.on.iter().any(|v| v == id) != set {
            step(cfg, key, 1);
        }
        return;
    }
    if let Some(id) = key.strip_prefix("show.") {
        cfg.show.retain(|s| s != id);
        cfg.hide.retain(|s| s != id);
        return;
    }
    // Chained commands stay: emptying one is how it goes.
    if let Some(m) = key.strip_prefix("price.") {
        cfg.prices.remove(m);
        return;
    }
    let (t, dt) = (&mut cfg.thresholds, &def.thresholds);
    match key {
        "notify.desktop" => cfg.notify.desktop = def.notify.desktop,
        "theme" => cfg.theme = def.theme,
        "face" => cfg.face = def.face,
        "ascii" => cfg.ascii = def.ascii,
        "view.watch" => cfg.view.watch = def.view.watch,
        "view.hub" => cfg.view.hub = def.view.hub,
        "view.hub_all" => cfg.view.hub_all = def.view.hub_all,
        "bell" => cfg.bell = def.bell,
        "auto_clear" => cfg.auto_clear = def.auto_clear,
        "hide_stale" => cfg.hide_stale = def.hide_stale,
        "position" => cfg.position = def.position,
        "max_width" => cfg.max_width = def.max_width,
        "ctx_warn" => t.ctx_warn = dt.ctx_warn,
        "ctx_crit" => t.ctx_crit = dt.ctx_crit,
        "stuck_repeats" => t.stuck_repeats = dt.stuck_repeats,
        "compact_at" => t.compact_at = dt.compact_at,
        "retention_days" => cfg.retention_days = def.retention_days,
        "notify.ntfy" => cfg.notify.ntfy = def.notify.ntfy,
        "chain.timeout_ms" => cfg.chain.timeout_ms = def.chain.timeout_ms,
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, ROLES, SECTIONS};

    #[test]
    fn items_cover_every_role_and_feature() {
        let it = items(&Config::default(), &[]);
        for n in crate::config::NOTIFY_ON {
            let i = it
                .iter()
                .find(|i| i.key == format!("notify_on.{n}"))
                .unwrap();
            assert_eq!(i.group, "ALERTS", "{n}");
        }
        for r in ROLES {
            assert!(it.iter().any(|i| i.key == format!("color.{r}")), "{r}");
        }
        for f in &SEGMENTS {
            let list = if f.on { "hide" } else { "show" };
            let i = it.iter().find(|i| i.key == format!("{list}.{}", f.id));
            let group = match (f.on, f.of.is_empty()) {
                (true, true) => "STATUSLINE",
                (true, false) => "STATUSLINE DETAILS",
                _ => "MORE FOR THE STATUSLINE",
            };
            assert_eq!(i.unwrap().group, group, "{}", f.id);
        }
        for f in SECTIONS {
            let i = it
                .iter()
                .find(|i| i.key == format!("hide_panel.{f}"))
                .unwrap();
            assert_eq!(i.group, "PANEL", "{f}");
        }
        let mut groups: Vec<&str> = it.iter().map(|i| i.group).collect();
        groups.dedup();
        assert_eq!(
            groups,
            [
                "LOOK",
                "COLOURS",
                "STATUSLINE",
                "STATUSLINE DETAILS",
                "MORE FOR THE STATUSLINE",
                "PANEL",
                "ALERTS",
                "CHAINED STATUSLINE",
                "DATA"
            ]
        );
    }

    #[test]
    fn show_rows_switch_on_and_back_off() {
        let mut c = Config::default();
        assert_eq!(value(&c, "show.branch"), "off");
        step(&mut c, "show.branch", 1);
        assert_eq!(
            (c.show.clone(), value(&c, "show.branch")),
            (vec!["branch".into()], "on".into())
        );
        // Hidden by hand as well: the row reads off, and one press shows it.
        c.hide.push("branch".into());
        assert_eq!(value(&c, "show.branch"), "off");
        step(&mut c, "show.branch", -1);
        assert_eq!(value(&c, "show.branch"), "on");
        assert!(c.hide.is_empty());
        reset(&mut c, "show.branch");
        assert_eq!(c, Config::default());
    }

    #[test]
    fn text_rows_are_typed_and_checked() {
        let mut c = Config::default();
        assert!(set_text(&mut c, "notify.ntfy", "ftp://x").is_err());
        assert_eq!(c, Config::default(), "a refused value changes nothing");
        set_text(&mut c, "notify.ntfy", " https://ntfy.sh/t ").unwrap();
        assert_eq!(value(&c, "notify.ntfy"), "https://ntfy.sh/t");
        set_text(&mut c, "notify.ntfy", "").unwrap();
        assert_eq!(value(&c, "notify.ntfy"), "off");

        set_text(&mut c, "chain.add", "").unwrap();
        for cmd in ["a", "b", "c"] {
            set_text(&mut c, "chain.add", cmd).unwrap();
        }
        set_text(&mut c, "chain.1", "bash b.sh").unwrap();
        assert_eq!(c.chain.commands, ["a", "bash b.sh", "c"]);
        assert_eq!(text(&c, "chain.1"), "bash b.sh");
        reset(&mut c, "chain.0");
        set_text(&mut c, "chain.0", " ").unwrap();
        assert_eq!(c.chain.commands, ["bash b.sh", "c"]);
        assert!(set_text(&mut c, "chain.7", "x").is_err());
        let keys: Vec<String> = items(&c, &[]).into_iter().map(|i| i.key).collect();
        assert!(keys.contains(&"chain.1".into()) && !keys.contains(&"chain.2".into()));
    }

    #[test]
    fn price_rows() {
        let key = "price.claude-opus-5-6";
        let mut c = Config::default();
        assert_eq!(value(&c, key), "not set");
        for bad in ["five", "5", "5 x", "5 0.5 1", "-1 2", "5 inf"] {
            assert!(set_text(&mut c, key, bad).is_err(), "{bad}");
        }
        set_text(&mut c, key, "$4, 0.4").unwrap();
        assert_eq!(c.prices["claude-opus-5-6"].cache_read, 0.4);
        assert_eq!(value(&c, key), "4 in · 0.4 cached");
        assert_eq!(text(&c, key), "4 0.4");
        let models = ["claude-haiku-5-5".to_string(), "claude-opus-5-6".into()];
        let rows: Vec<String> = items(&c, &models)
            .into_iter()
            .filter(|i| i.key.starts_with("price."))
            .map(|i| i.label)
            .collect();
        assert_eq!(rows, ["haiku-5-5", "opus-5-6"]);
        set_text(&mut c, key, "").unwrap();
        assert!(c.prices.is_empty());
    }

    #[test]
    fn view_rows_cycle_and_reset() {
        let mut c = Config::default();
        assert_eq!(value(&c, "view.hub"), "full");
        step(&mut c, "view.hub", 1);
        assert_eq!(value(&c, "view.hub"), "calm");
        step(&mut c, "view.hub", -1);
        step(&mut c, "view.hub", -1);
        assert_eq!(value(&c, "view.hub"), "constellation");
        reset(&mut c, "view.hub");
        assert_eq!(c.view.hub, Look::Full);
    }

    #[test]
    fn every_item_has_a_value_and_steps_back() {
        for i in items(&Config::default(), &["claude-opus-5-6".into()]) {
            let mut c = Config::default();
            let before = value(&c, &i.key);
            assert!(!before.is_empty(), "{}", i.key);
            step(&mut c, &i.key, 1);
            if is_text(&i.key) {
                assert_eq!(c, Config::default(), "{} is typed, not stepped", i.key);
                continue;
            }
            assert_ne!(value(&c, &i.key), before, "{} didn't change", i.key);
            step(&mut c, &i.key, -1);
            assert_eq!(value(&c, &i.key), before, "{} didn't come back", i.key);
            assert_eq!(c, Config::default(), "{}", i.key);
        }
    }

    #[test]
    fn theme_cycles_and_wraps() {
        let mut c = Config::default();
        let mut seen = Vec::new();
        for _ in 0..9 {
            step(&mut c, "theme", 1);
            seen.push(c.theme.clone());
        }
        assert_eq!(
            seen,
            [
                "soft",
                "vivid",
                "colorblind",
                "mono",
                "auto",
                "claude",
                "codex",
                "deepseek",
                "default"
            ]
        );
        step(&mut c, "theme", -1);
        assert_eq!(c.theme, "deepseek");
        c.theme = "neon".into();
        step(&mut c, "theme", 1);
        assert_eq!(c.theme, "soft");
    }

    #[test]
    fn thresholds_stay_ordered() {
        let mut c = Config::default();
        for _ in 0..20 {
            step(&mut c, "ctx_warn", 1);
        }
        assert_eq!(c.thresholds.ctx_warn, 75);
        for _ in 0..20 {
            step(&mut c, "ctx_crit", -1);
        }
        assert_eq!(c.thresholds.ctx_crit, 80);
        let mut c = Config::default();
        for _ in 0..20 {
            step(&mut c, "ctx_crit", -1);
        }
        assert_eq!(c.thresholds.ctx_crit, 65);
        for _ in 0..20 {
            step(&mut c, "ctx_crit", 1);
        }
        assert_eq!(c.thresholds.ctx_crit, 100);
        for _ in 0..20 {
            step(&mut c, "ctx_warn", -1);
        }
        assert_eq!(c.thresholds.ctx_warn, 5);
        for (key, lo, hi) in [("stuck_repeats", 2, 10), ("retention_days", 1, 90)] {
            let mut c = Config::default();
            for _ in 0..200 {
                step(&mut c, key, -1);
            }
            let low = value(&c, key);
            for _ in 0..200 {
                step(&mut c, key, 1);
            }
            let high = value(&c, key);
            assert!(low.starts_with(&lo.to_string()), "{key} {low}");
            assert!(high.starts_with(&hi.to_string()), "{key} {high}");
        }
        let mut c = Config::default();
        assert_eq!(value(&c, "max_width"), "auto");
        step(&mut c, "max_width", 1);
        assert_eq!(c.max_width, 40);
        step(&mut c, "max_width", 1);
        assert_eq!(c.max_width, 60);
        for _ in 0..20 {
            step(&mut c, "max_width", 1);
        }
        assert_eq!(c.max_width, 200);
    }

    #[test]
    fn out_of_range_values_never_panic_or_shrink() {
        for (warn, crit) in [(100, 80), (255, 80), (60, 5), (96, 100)] {
            let mut c = Config::default();
            c.thresholds.ctx_warn = warn;
            c.thresholds.ctx_crit = crit;
            for k in ["ctx_warn", "ctx_crit"] {
                step(&mut c, k, 1);
                step(&mut c, k, -1);
            }
        }
        let mut c = Config {
            retention_days: 365,
            max_width: 300,
            ..Config::default()
        };
        step(&mut c, "retention_days", 1);
        step(&mut c, "max_width", 1);
        assert_eq!((c.retention_days, c.max_width), (365, 300));
        step(&mut c, "retention_days", -1);
        step(&mut c, "max_width", -1);
        assert_eq!((c.retention_days, c.max_width), (364, 280));
        c.thresholds.compact_at = CompactAt::Pct(30);
        step(&mut c, "compact_at", 1);
        assert_eq!(c.thresholds.compact_at, CompactAt::Pct(35));
        c.thresholds.compact_at = CompactAt::Pct(255);
        step(&mut c, "compact_at", 1);
        assert_eq!(c.thresholds.compact_at, CompactAt::Auto);
    }

    #[test]
    fn compact_at_cycles_through_auto() {
        let mut c = Config::default();
        assert_eq!(value(&c, "compact_at"), "auto");
        step(&mut c, "compact_at", 1);
        assert_eq!(value(&c, "compact_at"), "50%");
        step(&mut c, "compact_at", -1);
        assert_eq!(value(&c, "compact_at"), "auto");
        step(&mut c, "compact_at", -1);
        assert_eq!(value(&c, "compact_at"), "100%");
        step(&mut c, "compact_at", 1);
        assert_eq!(value(&c, "compact_at"), "auto");
        step(&mut c, "compact_at", -1);
        reset(&mut c, "compact_at");
        assert_eq!(value(&c, "compact_at"), "auto");
    }

    #[test]
    fn color_cycle() {
        let mut c = Config::default();
        assert_eq!(value(&c, "color.good"), "theme");
        step(&mut c, "color.good", 1);
        assert_eq!(value(&c, "color.good"), "red");
        step(&mut c, "color.good", 1);
        assert_eq!(value(&c, "color.good"), "green");
        let mut c = Config::default();
        step(&mut c, "color.good", -1);
        assert_eq!(value(&c, "color.good"), "lightcyan");
        c.colors.insert("good".into(), "#123456".into());
        assert_eq!(value(&c, "color.good"), "#123456");
        step(&mut c, "color.good", 1);
        assert_eq!(value(&c, "color.good"), "theme");
        assert!(c.colors.is_empty());
    }

    #[test]
    fn feature_toggle() {
        let mut c = Config::default();
        step(&mut c, "hide.tasks", 1);
        assert_eq!(c.hide, ["tasks"]);
        assert_eq!(value(&c, "hide.tasks"), "off");
        assert_eq!(value(&c, "hide_panel.tasks"), "on", "statusline only");
        step(&mut c, "hide.cost", -1);
        assert_eq!(c.hide, ["tasks", "cost"]);
        step(&mut c, "hide.tasks", 1);
        assert_eq!(c.hide, ["cost"]);
        assert_eq!(value(&c, "hide.tasks"), "on");
        step(&mut c, "hide_panel.turns", 1);
        assert_eq!(c.hide_panel, ["turns"]);
        assert_eq!(c.hide, ["cost"]);
        reset(&mut c, "hide_panel.turns");
        assert!(c.hide_panel.is_empty());
    }

    #[test]
    fn notify_rows() {
        let mut c = Config::default();
        assert_eq!(value(&c, "notify.desktop"), "on");
        assert_eq!(value(&c, "notify_on.needs_you"), "on");
        assert_eq!(value(&c, "notify_on.idle"), "off");
        step(&mut c, "notify_on.needs_you", 1);
        assert_eq!(value(&c, "notify_on.needs_you"), "off");
        step(&mut c, "notify_on.needs_you", 1);
        assert_eq!(c.notify.on, Config::default().notify.on);
        step(&mut c, "notify_on.idle", 1);
        step(&mut c, "notify.desktop", 1);
        reset(&mut c, "notify_on.idle");
        reset(&mut c, "notify.desktop");
        assert_eq!(c, Config::default());
    }

    #[test]
    fn reset_restores_default() {
        let mut c = Config::default();
        for k in [
            "theme",
            "color.bad",
            "hide.agents",
            "bell",
            "auto_clear",
            "hide_stale",
            "face",
            "ctx_warn",
        ] {
            step(&mut c, k, 1);
        }
        assert_ne!(c, Config::default());
        for k in [
            "theme",
            "color.bad",
            "hide.agents",
            "bell",
            "auto_clear",
            "hide_stale",
            "face",
            "ctx_warn",
        ] {
            reset(&mut c, k);
        }
        assert_eq!(c, Config::default());
    }

    #[test]
    fn task_checklist_is_listed_and_on() {
        let it = items(&Config::default(), &[]);
        let t = it.iter().find(|i| i.label == "task checklist").unwrap();
        assert_eq!(t.key, "hide_panel.tasks");
        assert_eq!(t.group, "PANEL");
        assert_eq!(value(&Config::default(), &t.key), "on");
    }
}

#[cfg(test)]
mod screen_tests {
    use super::*;
    use crate::config::Config;
    use crate::panel::to_plain;
    use ratatui::text::Line;

    fn draw(cfg: &Config, sel: usize, w: u16, h: u16) -> Vec<Line<'static>> {
        lines(
            &Screen {
                cfg,
                sel,
                models: &[],
                editor: None,
                path: "~/.config/ari/config.toml",
                error: None,
                note: None,
                preview: None,
                color: false,
            },
            w,
            h,
        )
    }

    fn fits(out: &[Line], w: u16) {
        for l in out {
            assert!(
                l.width() <= w as usize,
                "wider than {w}: {:?}",
                to_plain(std::slice::from_ref(l))
            );
        }
    }

    #[test]
    fn screen_lists_groups_and_marks_selection() {
        let out = draw(&Config::default(), 0, 100, 60);
        assert_eq!(out.len(), 60);
        fits(&out, 100);
        let text = to_plain(&out);
        for want in [
            "ARI settings",
            "LOOK",
            "COLOURS",
            "STATUSLINE",
            "STATUSLINE DETAILS",
            "PANEL",
            "▸ theme",
            "task checklist",
            "~/.config/ari/config.toml",
        ] {
            assert!(text.contains(want), "{want} in\n{text}");
        }
        assert!(text.contains("esc back"), "{text}");
    }

    #[test]
    fn short_window_keeps_selection_visible() {
        let last = items(&Config::default(), &[]).len() - 1;
        let out = draw(&Config::default(), last, 80, 12);
        assert_eq!(out.len(), 12);
        let text = to_plain(&out);
        assert!(text.contains("▸ keep logs"), "{text}");
        assert!(!text.contains("▸ theme"), "{text}");
        let top = to_plain(&draw(&Config::default(), 0, 80, 12));
        assert!(top.contains("▸ theme"), "{top}");
    }

    #[test]
    fn too_small() {
        let out = draw(&Config::default(), 0, 39, 10);
        assert_eq!(to_plain(&out), "settings need 40×10");
        assert_eq!(draw(&Config::default(), 0, 40, 9).len(), 1);
    }

    #[test]
    fn error_and_note_show() {
        let cfg = Config::default();
        let out = lines(
            &Screen {
                cfg: &cfg,
                sel: 0,
                models: &[],
                editor: None,
                path: "p",
                error: Some("expected `=` at line 3"),
                note: Some("couldn't save: denied"),
                preview: None,
                color: false,
            },
            80,
            20,
        );
        assert_eq!(out.len(), 20);
        let rows: Vec<String> = out
            .iter()
            .map(|l| to_plain(std::slice::from_ref(l)))
            .collect();
        assert!(rows[1].contains("expected `=` at line 3"), "{rows:?}");
        assert!(rows[19].contains("couldn't save: denied"), "{rows:?}");
    }

    #[test]
    fn error_row_is_the_first_line() {
        let cfg = Config::default();
        let out = lines(
            &Screen {
                cfg: &cfg,
                sel: 0,
                models: &[],
                editor: None,
                path: "p",
                error: Some(
                    "TOML parse error at line 1, column 11\n  |\n1 | face = [[[\n  |  ^\nunclosed array",
                ),
                note: None,
                preview: None,
                color: false,
            },
            120,
            20,
        );
        let row = to_plain(std::slice::from_ref(&out[1]));
        assert!(
            row.contains("TOML parse error at line 1, column 11"),
            "{row}"
        );
        assert!(!row.contains("face = [[["), "{row}");
    }

    #[test]
    fn preview_only_when_wide() {
        let cfg = Config::default();
        let s = |preview| Screen {
            cfg: &cfg,
            sel: 0,
            models: &[],
            editor: None,
            path: "p",
            error: None,
            note: None,
            preview,
            color: false,
        };
        let wide = lines(&s(Some(vec![Line::from("PREVIEW")])), 120, 20);
        fits(&wide, 120);
        assert!(to_plain(&wide).contains("PREVIEW"));
        let narrow = lines(&s(Some(vec![Line::from("PREVIEW")])), 100, 20);
        assert!(!to_plain(&narrow).contains("PREVIEW"));
    }

    #[test]
    fn typing_shows_the_line_and_its_keys() {
        let mut cfg = Config::default();
        cfg.chain.commands = vec!["if x;\nthen y; fi ".repeat(300)];
        let models = [];
        let its = items(&cfg, &models);
        let sel = its.iter().position(|i| i.key == "chain.0").unwrap();
        let e = Editor::new("chain.0", &its[sel].label, &text(&cfg, "chain.0"));
        let mut s = Screen {
            cfg: &cfg,
            sel,
            models: &models,
            editor: Some(&e),
            path: "p",
            error: None,
            note: None,
            preview: None,
            color: false,
        };
        let out = lines(&s, 60, 14);
        assert_eq!(out.len(), 14);
        fits(&out, 60);
        let text = to_plain(&out);
        let rows: Vec<&str> = text.lines().collect();
        assert!(rows[12].starts_with(" command 1: "), "{text}");
        assert!(rows[12].contains("then y; fi"), "{text}");
        assert!(rows[13].contains("⏎ save · esc cancel"), "{text}");
        assert!(text.contains("▸ command 1"), "{text}");
        s.note = Some("needs an http(s) URL");
        assert!(to_plain(&lines(&s, 60, 14)).ends_with("needs an http(s) URL"));
    }

    #[test]
    fn colour_rows_show_a_swatch() {
        let mut cfg = Config::default();
        cfg.colors.insert("good".into(), "red".into());
        let text = to_plain(&draw(&cfg, 0, 100, 40));
        assert!(text.contains("■ red"), "{text}");
        assert!(text.contains("■ theme"), "{text}");
    }

    #[test]
    fn settings_screen_snapshot() {
        let cfg = Config::default();
        let out = lines(
            &Screen {
                cfg: &cfg,
                sel: 16,
                models: &[],
                editor: None,
                path: "~/.config/ari/config.toml",
                error: None,
                note: None,
                preview: Some(vec![
                    Line::from("╭─ ARI ─ preview ─╮"),
                    Line::from("│ ● ON TRACK      │"),
                ]),
                color: false,
            },
            120,
            43,
        );
        insta::assert_snapshot!(to_plain(&out));
    }
}
