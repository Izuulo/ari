//! The full panel, as styled lines. Pure: everything `ari watch` draws comes from here.

mod boxes;

use crate::bar::{Extras, cells, countdown, fmt_tokens, spinner};
use crate::config::{BOX_KEYS, Config, Look};
use crate::hub::Input;
use crate::recap::Recap;
use crate::state::{AgentStatus, ErrorRec, State, Verdict};
use crate::usage::{Limit, Usage};
use crate::window::Window;
use boxes::{Pane, ends};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    pub expand_errors: bool,
    pub expand_agents: bool,
    /// `c`: finished subagents that ended at or before this time (ms) are hidden.
    pub cleared: u64,
    /// Show the recap (`Extras::recap`) in place of the sections.
    pub recap: bool,
    /// `ari watch --all`: the highlighted row, and whether its session is open.
    pub sel: usize,
    pub open: bool,
    /// The hub (`x`) instead of the panel.
    pub hub: Option<crate::hub::HubView>,
    /// The settings screen (`s`) over everything, at this row of `settings::items`.
    pub settings: Option<usize>,
    /// A settings change the key handler queued: 1 forward, -1 back, 0 reset.
    pub edit: Option<i8>,
    /// A settings text row is being typed into: every key goes to its editor.
    pub typing: bool,
    /// `v`: a queued view change, taken by the frame like `edit`.
    pub next_look: bool,
    /// The view of the screen on show, set by the frame before keys are read.
    pub look: Look,
    /// Calm hub `--all`'s session cards are on show: no selection to move or open.
    pub cards: bool,
    /// A live window: the boxes name the keys that work on them.
    pub keys: bool,
    /// A box number (an index into `BOX_KEYS`) to switch, taken by the frame like `edit`.
    pub toggle: Option<usize>,
}

type Row = Vec<Span<'static>>;

struct Section {
    title: Option<&'static str>,
    rows: Vec<Row>,
}

struct Ctx {
    color: bool,
    inner: usize,
}

impl Ctx {
    fn s(&self, style: Style) -> Style {
        if self.color { style } else { Style::default() }
    }
    fn span(&self, text: impl Into<String>, style: Style) -> Span<'static> {
        Span::styled(text.into(), self.s(style))
    }
    fn dim(&self, text: impl Into<String>) -> Span<'static> {
        self.span(text, Style::new().add_modifier(Modifier::DIM))
    }
}

pub fn face(v: Verdict) -> &'static str {
    match v {
        Verdict::OnTrack => "(•_•)",
        Verdict::NeedsYou => "(◉_◉)",
        Verdict::Blocked | Verdict::Retrying | Verdict::Stuck => "(>_<)",
        Verdict::Done => "(^_^)",
        Verdict::Idle => "(-_-)zz",
    }
}

pub fn verdict_style(v: Verdict) -> Style {
    let s = Style::new().add_modifier(Modifier::BOLD);
    match v {
        Verdict::NeedsYou => s.fg(Color::Magenta).add_modifier(Modifier::REVERSED),
        Verdict::Blocked => s.fg(Color::Red),
        Verdict::Retrying | Verdict::Stuck => s.fg(Color::Yellow),
        Verdict::OnTrack => s.fg(Color::Green),
        Verdict::Done => s.fg(Color::Cyan),
        Verdict::Idle => s.add_modifier(Modifier::DIM),
    }
}

fn level(pct: f64, cfg: &Config) -> Style {
    Style::new().fg(if pct >= cfg.thresholds.ctx_crit as f64 {
        Color::Red
    } else if pct >= cfg.thresholds.ctx_warn as f64 {
        Color::Yellow
    } else {
        Color::Green
    })
}

/// `/Users/me/ari/` → `~/ari`.
pub fn tilde(dir: &str) -> String {
    let dir = dir.trim_end_matches('/');
    let home = std::env::var("HOME").unwrap_or_default();
    match dir.strip_prefix(home.trim_end_matches('/')) {
        Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with('/')) => {
            format!("~{rest}")
        }
        _ => dir.to_string(),
    }
}

/// Local wall-clock `HH:MM`.
pub fn local_hhmm(ms: u64) -> String {
    #[cfg(unix)]
    {
        let t = (ms / 1000) as libc::time_t;
        // SAFETY: localtime_r only writes into the tm we own.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        if !unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
            return format!("{:02}:{:02}", tm.tm_hour, tm.tm_min);
        }
    }
    let s = ms / 1000;
    format!("{:02}:{:02}", s / 3600 % 24, s / 60 % 60)
}

/// Local `YYYY-MM-DD HH:MM`.
pub fn local_date(ms: u64) -> String {
    #[cfg(unix)]
    {
        let t = (ms / 1000) as libc::time_t;
        // SAFETY: localtime_r only writes into the tm we own.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        if !unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
            return format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                tm.tm_year + 1900,
                tm.tm_mon + 1,
                tm.tm_mday,
                tm.tm_hour,
                tm.tm_min
            );
        }
    }
    utc_date(ms)
}

/// UTC `YYYY-MM-DD HH:MM`, civil-from-days (Howard Hinnant).
fn utc_date(ms: u64) -> String {
    let z = (ms / 86_400_000) as i64 + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (
        doy - (153 * mp + 2) / 5 + 1,
        if mp < 10 { mp + 3 } else { mp - 9 },
    );
    let y = yoe + era * 400 + i64::from(m <= 2);
    let s = ms / 1000;
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}",
        s / 3600 % 24,
        s / 60 % 60
    )
}

/// Local weekday, `Sun`…`Sat`.
pub fn local_weekday(ms: u64) -> &'static str {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    #[cfg(unix)]
    {
        let t = (ms / 1000) as libc::time_t;
        // SAFETY: localtime_r only writes into the tm we own.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        if !unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
            return DAYS[tm.tm_wday as usize % 7];
        }
    }
    DAYS[((ms / 86_400_000 + 4) % 7) as usize] // 1970-01-01 was a Thursday
}

pub fn dur(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m{:02}s", s / 60, s % 60),
        _ => format!("{}h{:02}m", s / 3600, s / 60 % 60),
    }
}

pub fn age(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m", s / 60),
        3600..86_400 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86_400),
    }
}

fn tokens_k(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1e6)
    } else {
        format!("{}k", n / 1000)
    }
}

/// The error's signature in words: `cargo build`, `edit main.rs`, `api rate_limit`.
pub fn sig_words(e: &ErrorRec) -> String {
    let (tool, key) = e.sig.split_once(':').unwrap_or((&e.sig, ""));
    match tool {
        "Bash" | "PowerShell" => key.to_string(),
        "StopFailure" => format!("api {key}"),
        _ if key.is_empty() => tool.to_lowercase(),
        _ => format!(
            "{} {}",
            tool.to_lowercase(),
            key.rsplit('/').next().unwrap_or(key)
        ),
    }
}

fn row_width(row: &[Span]) -> usize {
    row.iter().map(|s| s.content.width()).sum()
}

/// Cut a row to `max` display columns, ending in `…` when anything was dropped.
fn fit(row: Row, max: usize) -> Row {
    if row_width(&row) <= max {
        return row;
    }
    let mut out = Vec::new();
    let mut used = 0;
    for span in row {
        let w = span.content.width();
        if used + w < max {
            used += w;
            out.push(span);
            continue;
        }
        let mut text = String::new();
        for c in span.content.chars() {
            let cw = c.width().unwrap_or(0);
            if used + cw + 1 > max {
                break;
            }
            used += cw;
            text.push(c);
        }
        text.push('…');
        out.push(Span::styled(text, span.style));
        break;
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn lines(
    st: &State,
    u: &Usage,
    x: &Extras,
    cfg: &Config,
    view: View,
    now: u64,
    clock: &str,
    width: u16,
    height: u16,
    color: bool,
) -> Vec<Line<'static>> {
    if !view.recap && cfg.view.watch != Look::Full {
        let i = crate::hub::Input {
            st,
            u,
            x,
            cfg,
            now,
            clock,
        };
        let out = if cfg.view.watch == Look::Calm {
            crate::simple::calm::panel(&i, width, height, color, "constellation")
        } else {
            crate::simple::sky::panel(&i, width, height, color)
        };
        return if cfg.ascii {
            crate::ascii::map_lines(out)
        } else {
            out
        };
    }
    let i = Input {
        st,
        u,
        x,
        cfg,
        now,
        clock,
    };
    let out = full(&i, view, width as usize, height as usize, color)
        .into_iter()
        .map(Line::from)
        .collect();
    if cfg.ascii {
        crate::ascii::map_lines(out)
    } else {
        out
    }
}

/// From this width the boxes stand in two columns, and the header has room for its graph.
const WIDE: usize = 100;
/// Rows the calls box keeps when the others need room.
const CALLS_MIN: usize = 3;
/// Rows the usage box keeps: its meters, without the totals under them.
const METERS: usize = 3;

/// The full view: the header box, then agents, usage, calls and whatever else is switched on.
fn full(i: &Input, view: View, w: usize, h: usize, color: bool) -> Vec<Row> {
    let ctx = |w: usize| Ctx {
        color,
        inner: w.saturating_sub(4),
    };
    let c = ctx(w);
    let v = i.st.verdict_with(i.cfg.thresholds.stuck_repeats);
    if w < 12 {
        let row = vec![c.span(format!("{} {}", v.glyph(), v.label()), verdict_style(v))];
        return vec![fit(row, w)];
    }
    let head = header(i, &c, view, v, w >= WIDE && h >= 20);
    let room = h.saturating_sub(head.height());
    if view.recap
        && let Some(r) = &i.x.recap
    {
        let mut out = head.draw(&c, w, 0);
        let mut title = vec![vec![
            c.span("recap", Style::new().add_modifier(Modifier::BOLD)),
        ]];
        title.push(vec![c.dim(format!("since {}", r.since))]);
        let close = vec![c.span("r", Style::new().fg(Color::Cyan)), c.dim(" close")];
        out.extend(frame(
            title,
            vec![close],
            recap_sections(r, &c, false),
            &c,
            w,
        ));
        return out;
    }
    let pane = |id: &'static str, c: &Ctx| -> Option<Pane> {
        if !i.cfg.panel_on(id) {
            return None;
        }
        let mut rows = match id {
            "agents" => agents(i, c, view),
            "usage" => usage(i, c),
            "calls" => calls(i, c, if w >= WIDE { 12 } else { 8 }),
            "errors" => errors(i, c, view),
            "session" => session(i, c),
            "turns" => turns(i, c),
            _ => git(i.x.git.as_ref(), c, i.now),
        };
        if rows.is_empty() {
            // Switched on by hand: say why there's nothing rather than ignore the key.
            if !i.cfg.show_panel.iter().any(|s| s == id) {
                return None;
            }
            rows.push(vec![c.dim("nothing yet")]);
        }
        let key = BOX_KEYS.iter().position(|k| *k == id && view.keys);
        let p = Pane::new(c, id, key, rows);
        Some(match id {
            "agents" if view.keys => agent_hints(i, c, view, p),
            "errors" if view.keys => error_hints(i, c, view, p),
            _ => p,
        })
    };
    let pick = |ids: &[&'static str], c: &Ctx| -> Vec<Pane> {
        ids.iter().filter_map(|id| pane(id, c)).collect()
    };
    if w >= WIDE {
        let rw = (w * 2 / 5).clamp(44, 64);
        let (lc, rc) = (ctx(w - rw), ctx(rw));
        let mut left = pick(&["agents", "calls", "turns"], &lc);
        let mut right = pick(&["usage", "errors", "session", "git"], &rc);
        if !left.is_empty() && !right.is_empty() {
            collapse(&mut left, room);
            collapse(&mut right, room);
            let tall = total(&left).max(total(&right));
            let mut out = head.draw(&c, w, 0);
            let left = column(left, &lc, w - rw, tall);
            let right = column(right, &rc, rw, tall);
            out.extend(left.into_iter().zip(right).map(|(mut l, r)| {
                l.extend(r);
                l
            }));
            return out;
        }
    }
    let mut all = pick(
        &[
            "agents", "errors", "usage", "calls", "session", "turns", "git",
        ],
        &c,
    );
    collapse(&mut all, room);
    let mut out = head.draw(&c, w, 0);
    out.extend(column(all, &c, w, 0));
    out
}

/// Boxes under each other, the last one stretched so the column is at least `tall` rows.
fn column(panes: Vec<Pane>, c: &Ctx, w: usize, tall: usize) -> Vec<Row> {
    let spare = tall.saturating_sub(total(&panes));
    let last = panes.len().saturating_sub(1);
    panes
        .into_iter()
        .enumerate()
        .flat_map(|(k, p)| {
            let h = p.height() + if k == last { spare } else { 0 };
            p.draw(c, w, h)
        })
        .collect()
}

/// The keys under a live panel, then the boxes that are off and the numbers that bring them
/// back. `note` (the hub doesn't fit) takes their place. Entries that don't fit are left out.
pub fn footer(
    view: &View,
    cfg: &Config,
    note: Option<&str>,
    back: Option<(&'static str, &'static str)>,
    width: u16,
    color: bool,
) -> Line<'static> {
    let w = width as usize;
    let c = Ctx { color, inner: w };
    let mut row: Row = Vec::new();
    if let Some(n) = note {
        row.push(c.dim(crate::event::truncate(n, w)));
    } else {
        let entry = |k: &str, what: &str| {
            vec![
                c.span(format!(" {k}"), Style::new().fg(Color::Cyan)),
                c.dim(format!(" {what} ")),
            ]
        };
        let mut keys = if view.recap {
            vec![("r", "close recap")]
        } else {
            vec![("x", "hub"), ("r", "recap"), ("v", "calm")]
        };
        keys.push(("s", "settings"));
        keys.extend(back);
        keys.push(("q", "quit"));
        for (k, what) in keys {
            let e = entry(k, what);
            if row_width(&row) + row_width(&e) <= w {
                row.extend(e);
            }
        }
        let off: Row = BOX_KEYS
            .iter()
            .enumerate()
            .filter(|(_, id)| !view.recap && !cfg.panel_on(id))
            .flat_map(|(n, id)| entry(&(n + 1).to_string(), id))
            .collect();
        if row_width(&row) + row_width(&off) + 2 <= w {
            row = ends(&c, row, off);
        }
    }
    let line = Line::from(row);
    if cfg.ascii {
        crate::ascii::map_lines(vec![line]).remove(0)
    } else {
        line
    }
}

/// The recap's box: titles set into the top edge, then `├─┐name┌───┤` before each section.
fn frame(left: Vec<Row>, right: Vec<Row>, sections: Vec<Section>, c: &Ctx, w: usize) -> Vec<Row> {
    let edge = c.s(boxes::quiet());
    let mut out = vec![boxes::top(left, right, w, edge)];
    for sec in sections {
        if let Some(t) = sec.title {
            let fill = w.saturating_sub(t.width() + 5);
            out.push(vec![
                Span::styled("├─┐", edge),
                c.span(t, Style::new().add_modifier(Modifier::BOLD)),
                Span::styled(format!("┌{}┤", "─".repeat(fill)), edge),
            ]);
        }
        for row in sec.rows {
            let row = fit(boxes::flat(row), c.inner);
            let pad = c.inner.saturating_sub(row_width(&row));
            let mut spans = vec![Span::styled("│ ", edge)];
            spans.extend(row);
            spans.push(Span::raw(" ".repeat(pad)));
            spans.push(Span::styled(" │", edge));
            out.push(spans);
        }
    }
    out.push(vec![Span::styled(
        format!("╰{}╯", "─".repeat(w.saturating_sub(2))),
        edge,
    )]);
    out
}

/// `ari recap` as a box: `╭─┐ARI recap┌─┐since start┌──┐~/proj┌─╮`, then the sections.
pub fn recap_lines(r: &Recap, width: u16, color: bool, ascii: bool) -> Vec<Line<'static>> {
    let w = (width as usize).max(12);
    let c = Ctx {
        color,
        inner: w.saturating_sub(4),
    };
    let bold = Style::new().add_modifier(Modifier::BOLD);
    let left = vec![
        vec![c.span("ARI recap", bold)],
        vec![c.dim(format!("since {}", r.since))],
    ];
    let right = (!r.dir.is_empty()).then(|| vec![c.span(tilde(&r.dir), bold)]);
    let out = frame(
        left,
        right.into_iter().collect(),
        recap_sections(r, &c, true),
        &c,
        w,
    );
    let out = out.into_iter().map(Line::from).collect();
    if ascii {
        crate::ascii::map_lines(out)
    } else {
        out
    }
}

/// The recap's sections; `header` adds the verdict and milestone rows (the panel has its own).
fn recap_sections(r: &Recap, c: &Ctx, header: bool) -> Vec<Section> {
    let mut out = Vec::new();
    if header {
        let mut rows =
            vec![vec![c.span(
                r.verdict.clone(),
                Style::new().add_modifier(Modifier::BOLD),
            )]];
        if let Some(t) = &r.title {
            rows.push(vec![c.dim(t.clone())]);
        }
        out.push(Section { title: None, rows });
    }
    if r.events == 0 {
        out.push(Section {
            title: None,
            rows: vec![vec![
                c.dim(format!("nothing happened since {}", local_hhmm(r.from))),
            ]],
        });
        return out;
    }
    let ok = |t: String| vec![c.span("✓ ", Style::new().fg(Color::Green)), Span::raw(t)];
    let total = r.done.len() + r.open.len();
    if total > 0 {
        let mut rows = vec![vec![
            c.span(
                cells(r.done.len() as f64 / total as f64, 20, '■', '·'),
                Style::new().fg(Color::Green),
            ),
            Span::raw(format!(" {}/{total} tasks", r.done.len())),
        ]];
        rows.extend(r.done.iter().map(|t| ok(t.clone())));
        rows.extend(
            r.open
                .iter()
                .map(|t| vec![c.dim("◻ "), Span::raw(t.clone())]),
        );
        out.push(Section {
            title: Some("tasks"),
            rows,
        });
    }
    if r.errors_hit + r.fixed.len() + r.still_open.len() > 0 {
        let mut rows = vec![vec![Span::raw(format!(
            "{} hit · {} fixed · {} open",
            r.errors_hit,
            r.fixed.len(),
            r.still_open.len()
        ))]];
        rows.extend(
            r.fixed
                .iter()
                .map(|(what, _)| ok(format!("{what} · passed on retry"))),
        );
        rows.extend(r.still_open.iter().map(|what| {
            vec![
                c.span("✗ ", Style::new().fg(Color::Red)),
                Span::raw(what.clone()),
            ]
        }));
        out.push(Section {
            title: Some("errors"),
            rows,
        });
    }
    if !r.risky.is_empty() {
        let warn = Style::new().fg(Color::Yellow);
        let row = |k: &crate::state::Risky| {
            let mut t = format!("{} · {}", k.cmd, k.rule);
            if k.agent != "main" {
                t += &format!(" · {}", k.agent);
            }
            if !k.ok {
                t += " · failed";
            }
            vec![c.span("⚠ ", warn), Span::raw(t)]
        };
        out.push(Section {
            title: Some("risky"),
            rows: r.risky.iter().map(row).collect(),
        });
    }
    if !r.test_flags.is_empty() {
        let warn = Style::new().fg(Color::Yellow);
        out.push(Section {
            title: Some("check"),
            rows: r
                .test_flags
                .iter()
                .map(|f| vec![c.span("⚠ ", warn), Span::raw(f.clone())])
                .collect(),
        });
    }
    if !r.groups.is_empty() {
        use crate::recap::{FILES_PER_GROUP, GROUPS_SHOWN, REVIEW_SHOWN};
        let warn = Style::new().fg(Color::Yellow);
        let order = crate::recap::review_order(&r.groups);
        let flagged = order.iter().filter(|f| f.look.is_some()).count();
        let mut head = format!("{} edited", order.len());
        if flagged > 0 {
            head += &format!(" · {flagged} to look at");
        }
        let mut rows: Vec<Row> = vec![vec![Span::raw(head)]];
        let hidden = r.groups.len().saturating_sub(GROUPS_SHOWN);
        if hidden > 0 {
            rows.push(vec![c.dim(format!("and {hidden} earlier"))]);
        }
        for g in &r.groups[hidden..] {
            rows.push(vec![c.dim("› "), Span::raw(g.cause.clone())]);
            for f in g.files.iter().take(FILES_PER_GROUP) {
                let mut row = vec![Span::raw(format!("  {}", f.path))];
                if f.edits > 1 {
                    row.push(c.dim(format!(" ×{}", f.edits)));
                }
                if f.added > 0 {
                    row.push(c.dim(format!("  +{}", f.added)));
                }
                if f.removed > 0 {
                    row.push(c.dim(format!(" −{}", f.removed)));
                }
                if let Some(l) = f.look {
                    row.push(c.span(format!(" · {l}"), warn));
                }
                rows.push(row);
            }
            if g.files.len() > FILES_PER_GROUP {
                rows.push(vec![
                    c.dim(format!("  and {} more", g.files.len() - FILES_PER_GROUP)),
                ]);
            }
        }
        out.push(Section {
            title: Some("files"),
            rows,
        });
        if order.len() >= 2 {
            let mut rows: Vec<Row> = order
                .iter()
                .take(REVIEW_SHOWN)
                .enumerate()
                .map(|(i, f)| {
                    let mut row = vec![Span::raw(format!("{}. {}", i + 1, f.path))];
                    if let Some(l) = f.look {
                        row.push(c.span(format!(" · {l}"), warn));
                    }
                    row
                })
                .collect();
            if order.len() > REVIEW_SHOWN {
                rows.push(vec![
                    c.dim(format!("and {} more", order.len() - REVIEW_SHOWN)),
                ]);
            }
            out.push(Section {
                title: Some("review"),
                rows,
            });
        }
    }
    if !r.commits.is_empty() {
        let rows = r
            .commits
            .iter()
            .map(|line| match line.split_once(' ') {
                Some((hash, msg)) => vec![
                    c.span(hash.to_string(), Style::new().fg(Color::Yellow)),
                    Span::raw(format!(" {msg}")),
                ],
                None => vec![Span::raw(line.clone())],
            })
            .collect();
        out.push(Section {
            title: Some("commits"),
            rows,
        });
    }
    let mut rows = Vec::new();
    let mut row = |label: &str, value: String| {
        rows.push(vec![c.dim(format!("{label:<9}")), Span::raw(value)]);
    };
    if let Some(t) = crate::recap::tests_line(r) {
        row("tests", t);
    }
    if let Some(t) = crate::recap::split_line(r) {
        row("time", t);
    }
    let mut cost = Vec::new();
    if let Some(v) = r.cost {
        cost.push(format!("${v:.2}"));
    }
    if let Some((a, d)) = r.lines {
        cost.push(format!("+{a} −{d} lines"));
    }
    if !cost.is_empty() {
        row("cost", cost.join(" · "));
    }
    if !r.models.is_empty() {
        row("models", r.models.join(", "));
    }
    if let Some(m) = crate::recap::mistakes_line(r) {
        row("mistakes", m);
    }
    if !rows.is_empty() {
        out.push(Section {
            title: Some("session"),
            rows,
        });
    }
    out
}

/// Shrink or drop boxes, least important first, until they fit `height` rows.
fn collapse(panes: &mut Vec<Pane>, height: usize) {
    // (box, rows it keeps; 0 lets it go)
    for (id, keep) in [
        ("calls", CALLS_MIN),
        ("turns", 0),
        ("git", 0),
        ("session", 0),
        ("usage", METERS),
        ("calls", 0),
        ("usage", 0),
        ("errors", 1),
        ("agents", 1),
    ] {
        while total(panes) > height {
            let Some(at) = panes.iter().position(|p| p.id == id) else {
                break;
            };
            // Half of these says little: past what they keep, they go in one piece.
            let whole = keep == 0 && matches!(id, "usage" | "session" | "git");
            let rows = &mut panes[at].rows;
            if rows.len() <= keep {
                break;
            }
            rows.pop();
            if rows.last().is_some_and(Vec::is_empty) {
                rows.pop();
            }
            if whole || rows.is_empty() {
                panes.remove(at);
            }
        }
    }
}

fn total(panes: &[Pane]) -> usize {
    panes.iter().map(Pane::height).sum()
}

/// Cost between two times from the sampled cumulative cost; never negative.
fn cost_between(samples: &[crate::burn::Sample], a: u64, b: u64) -> Option<f64> {
    let at = |t: u64| samples.iter().rev().find(|s| s.t <= t)?.cost;
    Some((at(b)? - at(a)?).max(0.0))
}

/// A call in two words: what kind it is, and what it worked on.
fn call_words(r: &crate::state::CallRec) -> (String, String) {
    let tool = r.tool.as_str();
    if matches!(tool, "TaskCreate" | "TaskUpdate" | "TodoWrite") {
        return ("Plan".into(), String::new());
    }
    if tool.starts_with("mcp__") {
        let what = r.act.split_once(": ").map_or(r.act.as_str(), |t| t.1);
        return ("mcp".into(), what.into());
    }
    match r.act.split_once(' ') {
        Some((_, target)) => (tool.into(), short_home(without_setup(target))),
        None if tool.width() > 6 => ("tool".into(), tool.into()),
        None => (tool.into(), String::new()),
    }
}

/// A shell command without the `cd somewhere &&` and `NAME=value;` in front of it.
/// Kept whole when the recorded text was cut so early that only a stub would be left.
fn without_setup(whole: &str) -> &str {
    let mut cmd = whole;
    while cmd.starts_with("cd ") || sets_variable(cmd) {
        let cut = [cmd.find("&&").map(|k| k + 2), cmd.find(';').map(|k| k + 1)];
        let Some(k) = cut.into_iter().flatten().min() else {
            break;
        };
        let rest = cmd[k..].trim_start();
        if rest.is_empty() {
            break;
        }
        cmd = rest;
    }
    let stub = cmd.ends_with('…') && cmd.width() < STUB;
    if stub { whole } else { cmd }
}

/// A cut-off command shorter than this says too little to stand alone.
const STUB: usize = 24;

/// `NAME=value;` or `NAME=value &&` in front of a command, with a value of one plain word.
/// `NAME=value command` sets it for that command and stays.
fn sets_variable(cmd: &str) -> bool {
    let Some((name, rest)) = cmd.split_once('=') else {
        return false;
    };
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    if name.is_empty() || !name.chars().all(ident) {
        return false;
    }
    let end = rest.find([' ', ';', '"', '\'', '`', '(']);
    let tail = end.map_or("", |k| &rest[k..]);
    tail.starts_with(';') || tail.trim_start().starts_with("&&")
}

/// What an agent is doing, as it reads in a row: `$ cd x && cargo test` → `cargo test`.
fn act_words(act: &str) -> String {
    short_home(act.strip_prefix("$ ").map_or(act, without_setup))
}

/// Your home folder as `~`, wherever it stands in the text.
fn short_home(text: &str) -> String {
    match std::env::var("HOME") {
        Ok(h) if h.len() > 1 => text.replace(&format!("{}/", h.trim_end_matches('/')), "~/"),
        _ => text.into(),
    }
}

/// Main's recent tool calls, newest first. A repeat folds into the row above it, only failures
/// carry a mark, and older rows are dim.
fn calls(i: &Input, c: &Ctx, max: usize) -> Vec<Row> {
    use crate::hub::agents::short_ms;
    let Some(main) = i.st.agents.iter().find(|a| a.id == "main") else {
        return Vec::new();
    };
    let mut folded: Vec<((String, String), &crate::state::CallRec, usize)> = Vec::new();
    for r in main.recent.iter().rev() {
        let words = call_words(r);
        let full = folded.len() == max;
        match folded.last_mut() {
            Some((w, first, n)) if *w == words && first.ok == r.ok => *n += 1,
            _ if full => break,
            _ => folded.push((words, r, 1)),
        }
    }
    let red = Style::new().fg(Color::Red);
    folded
        .into_iter()
        .enumerate()
        .map(|(k, ((tool, target), r, n))| {
            let mut left = vec![c.dim(format!("{:<7}", crate::event::truncate(&tool, 6)))];
            left.push(match r.ok {
                Some(false) => c.span(target, red),
                _ if k >= CALLS_BRIGHT => c.dim(target),
                _ => Span::raw(target),
            });
            let mut right = Vec::new();
            if n > 1 {
                right.push(c.dim(format!("×{n}")));
            }
            let running = r.ok.is_none() && k == 0 && main.running_since.is_some();
            if running {
                let t = dur(i.now.saturating_sub(r.t));
                right.push(c.span(format!("  {t}"), Style::new().fg(Color::Cyan)));
            } else if let Some(d) = r.dur.filter(|d| *d >= 100) {
                let zero = if d < 1000 { "0" } else { "" };
                right.push(c.dim(format!("  {zero}{}", short_ms(d))));
            }
            if r.ok == Some(false) {
                right.push(c.span("  ✗", red));
            }
            ends(c, left, right)
        })
        .collect()
}

/// The newest calls that aren't dimmed.
const CALLS_BRIGHT: usize = 3;

/// Turns and compactions, newest first: what was asked, then calls, cost and time.
fn turns(i: &Input, c: &Ctx) -> Vec<Row> {
    let (st, x) = (i.st, i.x);
    let mut items: Vec<(u64, Row)> = Vec::new();
    for r in &st.turn_log {
        let end = r.end.unwrap_or(i.now);
        let style = match (r.end, r.ok) {
            (None, _) => Style::new().fg(Color::Cyan),
            (_, false) => Style::new().fg(Color::Red),
            _ => Style::new(),
        };
        let left = vec![
            c.dim(format!("{}  ", local_hhmm(r.start))),
            c.span(r.prompt.clone(), style),
        ];
        let mut right = Vec::new();
        if r.failed > 0 {
            right.push(c.span(format!("✗ {}  ", r.failed), Style::new().fg(Color::Red)));
        }
        let s = if r.calls == 1 { "" } else { "s" };
        right.push(c.dim(format!("{} call{s}", r.calls)));
        if let Some(usd) = r.end.and_then(|e| cost_between(&x.samples, r.start, e)) {
            right.push(c.dim(format!("  ${usd:.2}")));
        }
        right.push(c.dim(format!("  {:>6}", dur(end.saturating_sub(r.start)))));
        items.push((r.start, ends(c, left, right)));
    }
    for (t, kind) in &st.compactions {
        let before = x
            .samples
            .iter()
            .rev()
            .find(|s| s.t <= *t)
            .and_then(|s| s.ctx);
        let after = x.samples.iter().find(|s| s.t > *t).and_then(|s| s.ctx);
        let left = vec![c.dim(format!("{}  ⟲ compacted ({kind})", local_hhmm(*t)))];
        let right = match (before, after) {
            (Some(b), Some(a)) => vec![c.dim(format!("ctx {b:.0}% → {a:.0}%"))],
            _ => Vec::new(),
        };
        items.push((*t, ends(c, left, right)));
    }
    items.sort_by_key(|(t, _)| std::cmp::Reverse(*t));
    items.into_iter().map(|(_, r)| r).collect()
}

/// Alerts the header shows before folding the rest into `+N more`; `e` shows them all.
const ALERTS: usize = 3;
/// The minutes the header's graph covers: every lane bucket an agent keeps.
const GRAPH_MIN: u64 = crate::state::LANES as u64 * crate::state::LANE_MS / 60_000;

/// The top box: the verdict and why, what's in progress and how far along, and (`graph`) the
/// tool calls of the last minutes. Its outline takes the verdict's colour when you're needed.
fn header(i: &Input, c: &Ctx, view: View, v: Verdict, graph: bool) -> Pane {
    let bold = Style::new().add_modifier(Modifier::BOLD);
    let mut name = vec![c.span("ARI", bold)];
    if i.cfg.face {
        name.push(Span::raw(" "));
        name.push(c.span(
            face(v),
            verdict_style(v).remove_modifier(Modifier::REVERSED),
        ));
    }
    let mut left = vec![name];
    // Which repo this panel is following, so several sessions can't be confused.
    left.extend(i.u.dir.as_ref().map(|d| vec![c.span(tilde(d), bold)]));
    let mut right = Vec::new();
    right.extend(badges(i.st, i.u, i.x, c));
    if let Some(m) = mode_label(i.st) {
        right.push(vec![if m == BYPASS {
            c.span(m, Style::new().fg(Color::Red).add_modifier(Modifier::BOLD))
        } else {
            c.dim(m)
        }]);
    }
    right.push(vec![c.dim(i.clock.to_string())]);

    let lanes = if graph && !i.cfg.ascii {
        lanes(i.st, i.now)
    } else {
        Vec::new()
    };
    // Two values to a cell; with room to spare every value gets a cell of its own.
    let lanes: Vec<u32> = if c.inner >= 136 {
        lanes.iter().flat_map(|n| [*n, *n]).collect()
    } else {
        lanes
    };
    let gw = lanes.len().div_ceil(2);
    let text = Ctx {
        color: c.color,
        inner: c.inner.saturating_sub(if gw > 0 { gw + 4 } else { 0 }),
    };
    let (mut rows, plan) = header_rows(i, &text, view, v);
    let mut foot = None;
    if gw > 0 {
        // Three rows of graph need three rows of box; the gap keeps the plan off the verdict.
        while rows.len() + plan.len() < 3 {
            rows.push(Vec::new());
        }
        rows.extend(plan);
        let tall = rows.len().min(4);
        let skip = rows.len() - tall;
        for (k, g) in boxes::graph(&lanes, tall, 4).into_iter().enumerate() {
            let mut style = Style::new().fg(Color::Cyan);
            if k + 1 == tall {
                style = style.add_modifier(Modifier::DIM);
            }
            let row = std::mem::take(&mut rows[skip + k]);
            rows[skip + k] = ends(c, row, vec![c.span(g, style)]);
        }
        foot = Some(vec![c.dim(format!("tool calls · {GRAPH_MIN} min"))]);
    } else {
        rows.extend(plan);
    }
    Pane {
        id: "header",
        left,
        right,
        foot,
        rows,
        edge: match v {
            Verdict::NeedsYou => Some(Color::Magenta),
            Verdict::Blocked => Some(Color::Red),
            Verdict::Stuck => Some(Color::Yellow),
            _ => None,
        },
    }
}

/// Every agent's tool calls together, per lane bucket, oldest first; none before the first call.
fn lanes(st: &State, now: u64) -> Vec<u32> {
    use crate::state::{LANE_MS, LANES};
    let first = (now / LANE_MS + 1).saturating_sub(LANES as u64);
    let mut out = vec![0; LANES];
    for (b, n) in st.agents.iter().flat_map(|a| &a.lane) {
        if let Some(slot) = b.checked_sub(first).and_then(|k| out.get_mut(k as usize)) {
            *slot += u32::from(*n);
        }
    }
    if st.agents.iter().all(|a| a.lane.is_empty()) {
        out.clear();
    }
    out
}

/// The header's rows: verdict and alerts, and apart from them the plan.
fn header_rows(i: &Input, c: &Ctx, view: View, v: Verdict) -> (Vec<Row>, Vec<Row>) {
    let (st, x) = (i.st, i.x);
    if st.first_t == 0 {
        let what = if x.looks_active() {
            c.span(
                "● WORKING · not tracked, so no details",
                Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD),
            )
        } else {
            c.dim("– not tracked")
        };
        let how = c.dim("no hook events · new session or /reload-plugins");
        return (vec![vec![what], vec![how]], Vec::new());
    }
    let warn = Style::new().fg(Color::Yellow);
    let mut row = vec![if let Some(note) = st.verdict_note(v) {
        c.span(
            format!("{} {} · {note}", v.glyph(), v.label()),
            warn.add_modifier(Modifier::BOLD),
        )
    } else {
        c.span(format!("{} {}", v.glyph(), v.label()), verdict_style(v))
    }];
    if x.app != crate::app::App::Claude {
        row.push(c.span(
            format!("  {}", x.app.label()),
            Style::new().fg(x.app.accent()).add_modifier(Modifier::BOLD),
        ));
    }
    // Claude Code's own session title beats a truncated first prompt.
    if let Some(label) = i.u.session_name.as_ref().or(st.label.as_ref())
        && c.inner.saturating_sub(row_width(&row)) >= 8
    {
        row.push(c.dim(format!("  {label}")));
    }
    let mut rows = vec![row];

    let mut alerts = alerts(i, c, v);
    if alerts.len() > ALERTS && !view.expand_errors {
        let more = alerts.len() - (ALERTS - 1);
        alerts.truncate(ALERTS - 1);
        alerts.push(vec![c.dim(format!("  +{more} more (e)"))]);
    }
    rows.extend(alerts);
    if matches!(v, Verdict::Idle | Verdict::Done)
        && let Some(a) = x.tokens.as_ref().and_then(|t| t.main.away.as_ref())
    {
        rows.push(vec![c.dim(format!("“{a}”"))]);
    }

    // The plan: a bar with the step in progress beside it, or above it when narrow.
    let (done, total) = st.tasks_done();
    let step = st.now_task().map(|t| t.subject.clone());
    let (done, total, name) = match &x.plan {
        Some(p) if total == 0 => (p.done, p.total, Some(p.name.clone())),
        _ => (done, total, None),
    };
    let mut plan = Vec::new();
    let what = step.or(name);
    if total == 0 || !i.cfg.panel_on("tasks") {
        plan.extend(
            what.filter(|_| i.cfg.panel_on("tasks"))
                .map(|t| vec![Span::raw(t)]),
        );
        return (rows, plan);
    }
    let count = format!("  {done}/{total}");
    let beside = c.inner >= 60;
    let n = if beside {
        30
    } else {
        c.inner - count.width().min(c.inner)
    };
    let mut bar = boxes::progress(done, total, n, c);
    bar.push(c.span(count, Style::new().add_modifier(Modifier::BOLD)));
    if let Some(t) = what {
        if beside {
            bar.push(Span::raw(format!("  {t}")));
        } else {
            plan.push(vec![Span::raw(t)]);
        }
    }
    plan.push(bar);
    (rows, plan)
}

/// What needs a look, most pressing first, a row each.
fn alerts(i: &Input, c: &Ctx, v: Verdict) -> Vec<Row> {
    let (st, x) = (i.st, i.x);
    let repeats = i.cfg.thresholds.stuck_repeats;
    let warn = Style::new().fg(Color::Yellow);
    let loud = warn.add_modifier(Modifier::BOLD);
    let mut rows = Vec::new();
    if let Some(msg) = &st.needs_you {
        rows.push(vec![c.span(
            format!("◉ {msg}"),
            verdict_style(Verdict::NeedsYou).remove_modifier(Modifier::REVERSED),
        )]);
    }
    if v == Verdict::Stuck
        && let Some(why) = st.stuck_reason(repeats)
    {
        let burned = crate::bar::stuck_tokens(st, x, repeats)
            .map(|n| format!(" · {} tok while stuck", crate::bar::fmt_tokens(n)))
            .unwrap_or_default();
        rows.push(vec![c.span(format!("↻ {why}{burned}"), warn)]);
    }
    if let Some(r) = st.risky.back() {
        let mut s = format!(
            "⚠ ran {} · {} · {}",
            r.cmd,
            r.rule,
            age(i.now.saturating_sub(r.t))
        );
        if st.risky.len() > 1 {
            s += &format!(" · +{} more", st.risky.len() - 1);
        }
        rows.push(vec![c.span(s, loud)]);
    }
    if let Some(s) = crate::conflicts::summary(&x.conflicts) {
        rows.push(vec![c.span(s, loud)]);
    }
    if let Some(r) = st.redoing() {
        rows.push(vec![c.span(
            format!("⟲ redoing work since compaction · {}× · {}", r.n, r.last),
            warn,
        )]);
    }
    for f in st.turn_flags() {
        let file = std::path::Path::new(&f.path)
            .file_name()
            .map_or(f.path.as_str(), |n| n.to_str().unwrap_or(&f.path));
        rows.push(vec![c.span(format!("⚠ {} · {file}", f.kind), loud)]);
    }
    if let Some(r) = st.resume.as_ref().filter(|r| r.cold == Some(true)) {
        rows.push(vec![c.span(resumed(r), warn)]);
    }
    rows
}

/// `↻ resumed after 3h · cache cold · ~$0.40 to rebuild`.
fn resumed(r: &crate::state::Resume) -> String {
    let mut t = "↻ resumed".to_string();
    if let Some(ms) = r.away_ms {
        t += &format!(" after {}", age(ms));
    }
    if r.cold == Some(true) {
        t += " · cache cold";
    }
    if let Some(usd) = r.rebuild_usd {
        t += &format!(" · ~${usd:.2} to rebuild");
    }
    t
}

/// The subagents the panel lists: running and stale ones, plus the 3 most recent that finished
/// in the last 5 minutes after doing some work (all of them are folded away with `expand`).
pub(crate) fn shown_agents(st: &State, expand: bool, now: u64) -> Vec<&crate::state::Agent> {
    let subs = || st.agents.iter().skip(1);
    let mut done: Vec<_> = subs()
        .filter(|a| a.done)
        .filter(|a| a.calls > 0 || a.ended_t.unwrap_or(a.last_t) >= a.started + 1_000)
        .filter(|a| now.saturating_sub(a.ended_t.unwrap_or(a.last_t)) < 5 * 60_000)
        .collect();
    done.sort_by_key(|a| std::cmp::Reverse(a.ended_t));
    let recent: Vec<&str> = done.iter().take(3).map(|a| a.id.as_str()).collect();
    subs()
        .filter(|a| !a.done || (!expand && recent.contains(&a.id.as_str())))
        .collect()
}

/// Who is doing what, and for how long. `a` adds each one's model and tokens, and every
/// finished agent grouped by kind.
fn agents(i: &Input, c: &Ctx, view: View) -> Vec<Row> {
    let (st, now) = (i.st, i.now);
    let ledger = |id: &str| {
        let t = i.x.tokens.as_ref()?;
        if id == "main" {
            Some(&t.main)
        } else {
            t.agents.get(id)
        }
    };
    let model = |id: &str| {
        let m = ledger(id)?.last_model.as_deref()?;
        (m != "unknown").then(|| crate::tokens::short_model(m))
    };
    // `opus-5-6  957k  ` before the time, only while expanded.
    let more = |id: &str| {
        let mut out = String::new();
        if view.expand_agents {
            out.extend(model(id).map(|m| m + "  "));
            let n = ledger(id).map_or(0, |l| l.total());
            if n > 0 {
                out += &format!("{}  ", fmt_tokens(n));
            }
        }
        out
    };
    let Some(main) = st.agents.first() else {
        return vec![vec![c.dim("no activity yet")]];
    };
    let shown = shown_agents(st, view.expand_agents, now);
    let name_w = std::iter::once(4)
        .chain(shown.iter().map(|a| a.kind.width()))
        .max()
        .unwrap_or(4)
        .min(12);
    let bold = Style::new().add_modifier(Modifier::BOLD);
    let spin = || c.span(spinner(now).to_string(), Style::new().fg(Color::Cyan));
    let line = |glyph: Span<'static>, name: Span<'static>, act: Span<'static>, right: String| {
        let left = vec![glyph, Span::raw(" "), name, Span::raw("  "), act];
        ends(c, left, vec![c.dim(right.trim_end().to_string())])
    };
    let pad = |s: &str| format!("{:<name_w$}", crate::event::truncate(s, name_w));

    // The command running now, with its timer; otherwise thinking or idle.
    let (act, time) = match (st.tool_running(main, now), st.turn_active) {
        (Some(ms), _) => (
            Span::raw(act_words(main.act.as_deref().unwrap_or("working"))),
            dur(ms),
        ),
        (None, true) if st.background > 0 => (
            Span::raw(format!("{} in background", st.background)),
            String::new(),
        ),
        (None, true) => (c.dim("thinking…"), String::new()),
        (None, false) => (c.dim("idle"), String::new()),
    };
    let glyph = if st.turn_active { spin() } else { c.dim("◌") };
    let mut rows = vec![line(
        glyph,
        c.span(pad("main"), bold),
        act,
        more("main") + &time,
    )];
    // Background subagents already have rows below; list shells, monitors, workflows.
    for b in st
        .background_names
        .iter()
        .filter(|b| !b.starts_with("subagent"))
    {
        rows.push(vec![c.dim(format!("↳ {b}"))]);
    }
    for k in &st.crons {
        rows.push(vec![c.dim(format!("◷ {k}"))]);
    }

    for a in shown.iter() {
        let took = || dur(a.ended_t.unwrap_or(a.last_t).saturating_sub(a.started));
        let doing = || act_words(a.act.as_deref().unwrap_or(""));
        let (glyph, act, time) = match st.agent_status(a, now) {
            AgentStatus::Running => (
                spin(),
                match st.tool_running(a, now) {
                    Some(_) => Span::raw(doing()),
                    None if a.calls == 0 => c.dim("starting"),
                    None => c.dim("thinking…"),
                },
                dur(now.saturating_sub(a.started)),
            ),
            AgentStatus::Done => (
                c.span("✓", Style::new().fg(Color::Green)),
                c.dim(a.result.clone().unwrap_or_else(|| "done".into())),
                took(),
            ),
            AgentStatus::Idle => (
                c.dim("◌"),
                c.dim("idle"),
                age(now.saturating_sub(a.idle.unwrap_or(a.last_t))),
            ),
            AgentStatus::Stale => (
                c.span("?", Style::new().fg(Color::Yellow)),
                c.dim(format!("quiet  {}", doing())),
                age(now.saturating_sub(a.last_t)),
            ),
        };
        rows.push(line(
            glyph,
            Span::raw(pad(&a.kind)),
            act,
            more(&a.id) + &time,
        ));
    }
    let subs = || st.agents.iter().skip(1);
    let folded = subs().count() - shown.len();
    if !view.expand_agents {
        if folded > 0 {
            // One quiet count; the kinds and tokens live behind `a`.
            rows.push(vec![c.dim(format!("✓ {folded} more done"))]);
        }
        return rows;
    }
    // One row per (kind, model), newest group first; instant no-call helpers fold together.
    let mut all: Vec<&crate::state::Agent> = subs().filter(|a| a.done).collect();
    all.sort_by_key(|a| std::cmp::Reverse(a.ended_t.unwrap_or(a.last_t)));
    let mut groups: Vec<((String, String), Vec<&crate::state::Agent>)> = vec![];
    let mut helpers = 0;
    for a in all {
        if a.calls == 0 && a.ended_t.unwrap_or(a.last_t) < a.started + 1_000 {
            helpers += 1;
            continue;
        }
        let key = (a.kind.clone(), model(&a.id).unwrap_or_default());
        match groups.iter_mut().find(|g| g.0 == key) {
            Some(g) => g.1.push(a),
            None => groups.push((key, vec![a])),
        }
    }
    let times = |n: usize| {
        if n > 1 {
            format!("  ×{n}")
        } else {
            String::new()
        }
    };
    let mut done = |name: String, right: String| {
        let tick = c.span("✓ ", Style::new().fg(Color::Green));
        rows.push(ends(c, vec![tick, c.dim(name)], vec![c.dim(right)]));
    };
    for ((kind, m), g) in &groups {
        let toks: u64 = g
            .iter()
            .filter_map(|a| ledger(&a.id))
            .map(|l| l.total())
            .sum();
        let time: u64 = g
            .iter()
            .map(|a| a.ended_t.unwrap_or(a.last_t).saturating_sub(a.started))
            .sum();
        let mut right = String::new();
        for part in [
            m.clone(),
            if toks > 0 {
                fmt_tokens(toks)
            } else {
                String::new()
            },
        ] {
            if !part.is_empty() {
                right += &format!("{part}  ");
            }
        }
        done(format!("{kind}{}", times(g.len())), right + &dur(time));
    }
    if helpers > 0 {
        done(format!("helpers{}", times(helpers)), String::new());
    }
    rows
}

/// The keys that work on the agents box, while there's something for them to do.
fn agent_hints(i: &Input, c: &Ctx, view: View, p: Pane) -> Pane {
    if i.st.agents.len() < 2 {
        return p;
    }
    let shown = shown_agents(i.st, view.expand_agents, i.now);
    let p = if shown.iter().any(|a| a.done) || view.expand_agents {
        p.hint(c, "c", "clear")
    } else {
        p
    };
    p.hint(c, "a", if view.expand_agents { "less" } else { "all" })
}

/// Open errors one by one; the box goes away once they're fixed. `e` lists the fixed ones too,
/// with what the failures cost.
fn errors(i: &Input, c: &Ctx, view: View) -> Vec<Row> {
    let st = i.st;
    let mut errs: Vec<&ErrorRec> = st.errors.iter().collect();
    errs.sort_by_key(|e| std::cmp::Reverse(e.last_t));
    let (open, fixed): (Vec<_>, Vec<_>) = errs.into_iter().partition(|e| e.resolved_t.is_none());
    let max = if view.expand_errors { 15 } else { 5 };
    let ago = |e: &ErrorRec| c.dim(age(i.now.saturating_sub(e.last_t)));
    let mut rows = Vec::new();
    for e in open.iter().take(max) {
        let what = sig_words(e);
        let mut left = vec![
            c.span("✗ ", Style::new().fg(Color::Red)),
            Span::raw(what.clone()),
        ];
        if !e.msg.is_empty() && e.msg != what {
            left.push(c.dim(format!("  {}", e.msg)));
        }
        let mut right = Vec::new();
        if e.retries > 0 {
            let n = format!("×{}  ", e.retries + 1);
            right.push(c.span(n, Style::new().fg(Color::Yellow)));
        }
        right.push(ago(e));
        rows.push(ends(c, left, right));
    }
    if open.len() > max {
        rows.push(vec![c.dim(format!("+{} older", open.len() - max))]);
    }
    if !view.expand_errors {
        return rows;
    }
    for e in fixed.iter().take(max) {
        let left = vec![
            c.span("✓ ", Style::new().fg(Color::Green)),
            c.dim(format!("{}  passed on retry", sig_words(e))),
        ];
        rows.push(ends(c, left, vec![ago(e)]));
    }
    let mut parts = Vec::new();
    let time: u64 = st.errors.iter().map(|e| e.time_ms).sum();
    if time >= 1000 {
        parts.push(format!("{} on failed calls", dur(time)));
    }
    if st.reread > 0 {
        let s = if st.reread == 1 { "" } else { "s" };
        parts.push(format!("{} file{s} read twice", st.reread));
    }
    if rows.is_empty() {
        parts.insert(0, "no errors".into());
    }
    if !parts.is_empty() {
        rows.push(vec![c.dim(parts.join(" · "))]);
    }
    rows
}

fn error_hints(i: &Input, c: &Ctx, view: View, p: Pane) -> Pane {
    let fixed =
        i.st.errors
            .iter()
            .filter(|e| e.resolved_t.is_some())
            .count();
    match (view.expand_errors, fixed) {
        (true, _) => p.hint(c, "e", "less"),
        (_, 0) => p,
        (_, n) => p.hint(c, "e", format!("{n} fixed")),
    }
}

const TREND_MS: u64 = 30 * 60_000;
/// Context already used at start, as a percent of the window, that earns the `▲` warning.
pub const START_LARGE_PCT: f64 = 20.0;

/// `at start 31k (16%)`: the first request's input side; `None` when unknown.
pub(crate) fn start_note(start: u64, window: u64) -> Option<(String, bool)> {
    if start == 0 {
        return None;
    }
    let pct = start as f64 * 100.0 / window.max(1) as f64;
    let n = format!("at start {} ({pct:.0}%)", fmt_tokens(start));
    Some(if pct >= START_LARGE_PCT {
        (format!("▲ {n} · system, tools, MCP, CLAUDE.md"), true)
    } else {
        (n, false)
    })
}

/// Samples from the 30 min before the newest one that carry a value, as (t, value).
fn recent(
    samples: &[crate::burn::Sample],
    f: fn(&crate::burn::Sample) -> Option<f64>,
) -> Vec<(u64, f64)> {
    let v: Vec<_> = samples.iter().filter_map(|s| Some((s.t, f(s)?))).collect();
    let from = v
        .iter()
        .map(|p| p.0)
        .max()
        .unwrap_or(0)
        .saturating_sub(TREND_MS);
    v.into_iter().filter(|p| p.0 >= from).collect()
}

/// 12 equal time buckets over the window, empty ones carrying the last value; none if flat.
fn trend(pts: &[(u64, f64)]) -> Option<String> {
    let from = pts.iter().map(|p| p.0).max()?.saturating_sub(TREND_MS);
    let mut buckets = [None; 12];
    for &(t, v) in pts {
        buckets[((t.saturating_sub(from) * 12 / TREND_MS) as usize).min(11)] = Some(v);
    }
    let mut last = None;
    let v: Vec<f64> = buckets
        .iter()
        .filter_map(|b| {
            last = b.or(last);
            last
        })
        .collect();
    (v.len() >= 3 && v.iter().any(|x| *x != v[0])).then(|| crate::bar::spark(&v))
}

/// $/h from the first to the last point, over at least 10 min.
fn rate(pts: &[(u64, f64)]) -> Option<f64> {
    let first = pts.iter().min_by_key(|p| p.0)?;
    let last = pts.iter().max_by_key(|p| p.0)?;
    let span = last.0.saturating_sub(first.0);
    (span >= 10 * 60_000).then(|| ((last.1 - first.1) / (span as f64 / 3.6e6)).max(0.0))
}

/// Meters for context and each limit, then warnings, then the session's totals.
fn usage(i: &Input, c: &Ctx) -> Vec<Row> {
    let (st, u, x, cfg, now) = (i.st, i.u, i.x, i.cfg, i.now);
    let window = Window::of_session(u, x.app, x.tokens.as_ref());
    let reset = |l: &Limit| {
        if l.resets_at > 0 {
            countdown(l.resets_at, now)
        } else {
            String::new()
        }
    };
    let mut meters: Vec<(&str, f64, String)> = Vec::new();
    if let Some(p) = u.ctx_pct {
        let used = u.ctx_used.map_or(String::new(), |n| {
            format!("{}/{}", tokens_k(n), tokens_k(window.size))
        });
        meters.push(("ctx", p, used));
    }
    for (name, l) in [("5h", &u.five_h), ("7d", &u.seven_d)] {
        meters.extend(l.as_ref().map(|l| (name, l.pct, reset(l))));
    }
    if let Some(s) = &u.spend {
        let parts = [s.dollars(), s.period.clone(), Some(reset(&s.limit))];
        let note: Vec<String> = parts
            .into_iter()
            .flatten()
            .filter(|p| !p.is_empty())
            .collect();
        meters.push(("spend", s.limit.pct, note.join(" ")));
    }
    let name_w = meters.iter().map(|m| m.0.width()).max().unwrap_or(0) + 2;
    let mut note_w = meters.iter().map(|m| m.2.width()).max().unwrap_or(0);
    // `name ■■■■····  71%  note`: the bar takes what's left, and wins over the notes.
    let bar = |note_w: usize| {
        let gap = if note_w > 0 { 2 } else { 0 };
        c.inner.saturating_sub(name_w + 6 + gap + note_w)
    };
    if bar(note_w) < 8 {
        note_w = 0;
    }
    let mut rows: Vec<Row> = Vec::new();
    for (name, pct, note) in meters {
        let mut row = vec![Span::raw(format!("{name:<name_w$}"))];
        row.extend(boxes::meter(pct, bar(note_w), cfg, c));
        row.push(c.span(
            format!("  {pct:>3.0}%"),
            Style::new().add_modifier(Modifier::BOLD),
        ));
        if note_w > 0 {
            row.push(c.dim(format!("  {note:>note_w$}")));
        }
        rows.push(row);
    }

    let warn = Style::new().fg(Color::Yellow);
    let loud = warn.add_modifier(Modifier::BOLD);
    let soon = x.compacts_in.filter(|n| *n <= crate::bar::COMPACT_SOON);
    if st.agents.first().is_some_and(|a| st.compacting(a, now)) {
        rows.push(vec![c.span("⟲ compacting now", warn)]);
    } else if let (Some(n), Some(_)) = (soon, window.at(cfg)) {
        let s = if n == 1 { "" } else { "s" };
        rows.push(vec![c.span(format!("▲ compacts in ~{n} turn{s}"), warn)]);
    }
    if let Some(eta) = x.burn_eta {
        let t = format!("▲ at this pace: 5h limit in ~{}", age(eta));
        rows.push(vec![c.span(t, loud)]);
    }
    if let Some(eta) = x.week_eta {
        let at = now + eta;
        let t = format!(
            "▲ 7d runs out {} ~{} at this pace",
            local_weekday(at),
            local_hhmm(at)
        );
        rows.push(vec![c.span(t, loud)]);
    }
    if let Some((from, to)) = x.tokens.as_ref().and_then(|t| t.drop_alert()) {
        let t = format!(
            "⚠ cache hit fell {:.0}% → {:.0}% · compaction or a changed prompt",
            from * 100.0,
            to * 100.0
        );
        rows.push(vec![c.span(t, warn)]);
    }
    // The session box has the same numbers and more.
    if !cfg.panel_on("session") {
        let totals = totals(i, c);
        if !rows.is_empty() && !totals.is_empty() {
            rows.push(Vec::new());
        }
        rows.extend(totals);
    }
    rows
}

/// Cost, tokens, time and tests side by side, or in pairs when narrow.
fn totals(i: &Input, c: &Ctx) -> Vec<Row> {
    let (st, u) = (i.st, i.u);
    let bold = Style::new().add_modifier(Modifier::BOLD);
    let mut cells: Vec<(&str, Span<'static>)> = Vec::new();
    if let Some(cost) = u.cost_usd {
        cells.push(("cost", c.span(format!("${cost:.2}"), bold)));
    }
    let tok = i.x.tokens.as_ref().map_or(0, |t| t.total().total());
    if tok > 0 {
        cells.push(("tokens", c.span(fmt_tokens(tok), bold)));
    }
    let wall = wall(i);
    if wall > 0 {
        cells.push(("time", c.span(dur(wall), bold)));
    }
    cells.extend(tests_span(st, c).map(|t| ("tests", t)));
    let per = if c.inner >= 54 { 4 } else { 2 };
    let cw = c.inner / per;
    cells
        .chunks(per)
        .map(|line| {
            let mut row = Vec::new();
            for (name, value) in line {
                let cell = vec![c.dim(format!("{name} ")), value.clone()];
                let pad = cw.saturating_sub(row_width(&cell)).max(1);
                row.extend(cell);
                row.push(Span::raw(" ".repeat(pad)));
            }
            row
        })
        .collect()
}

/// The last whole test run: `✓ 70`, or `✗ 2/69` in red.
fn tests_span(st: &State, c: &Ctx) -> Option<Span<'static>> {
    let r = st.headline_run()?;
    Some(if r.fail > 0 {
        let t = format!("✗ {}/{}", r.fail, r.pass + r.fail);
        c.span(t, Style::new().fg(Color::Red))
    } else {
        c.span(format!("✓ {}", r.pass), Style::new().fg(Color::Green))
    })
}

/// How long the session has run, ms.
fn wall(i: &Input) -> u64 {
    let seen = i.st.last_t.saturating_sub(i.st.first_t);
    i.u.duration_ms.unwrap_or(seen)
}

pub(crate) const BYPASS: &str = "bypass permissions";

/// The permission mode in words; `None` for the default one.
pub(crate) fn mode_label(st: &State) -> Option<String> {
    Some(match st.permission_mode.as_deref()? {
        "default" => return None,
        "bypassPermissions" => BYPASS.into(),
        "plan" => "plan mode".into(),
        "acceptEdits" => "accept edits".into(),
        "auto" => "auto mode".into(),
        "dontAsk" => "don't-ask mode".into(),
        other => other.to_string(),
    })
}

/// `PR #14 approved`. GitLab writes merge requests as !N, GitHub PRs as #N.
pub(crate) fn pr_label(pr: &crate::usage::Pr) -> String {
    let (label, sign) = if pr.mr { ("MR", '!') } else { ("PR", '#') };
    let state = pr.review_state.as_deref().unwrap_or("").replace('_', " ");
    format!("{label} {sign}{} {state}", pr.number)
        .trim_end()
        .into()
}

/// `Opus 5.6 · xhigh · fast`, for the header's edge; each part only when known.
fn badges(st: &State, u: &Usage, x: &Extras, c: &Ctx) -> Option<Row> {
    let used = || {
        let m = x.tokens.as_ref()?.main.last_model.as_deref()?;
        (m != "unknown" && st.first_t > 0).then(|| crate::tokens::short_model(m))
    };
    let mut parts: Vec<String> = Vec::new();
    parts.extend(u.model.clone().or_else(used));
    parts.extend(u.effort.clone());
    if u.fast {
        parts.push("fast".into());
    }
    (!parts.is_empty()).then(|| vec![c.dim(parts.join(" · "))])
}

/// Worktree, pull request and line counts, for the session box.
fn changes(u: &Usage, c: &Ctx) -> Row {
    let mut parts: Vec<Span<'static>> = Vec::new();
    if let (Some(a), Some(r)) = (u.lines_added, u.lines_removed)
        && a + r > 0
    {
        parts.push(Span::raw(format!("+{a} −{r}")));
    }
    if let Some(pr) = &u.pr {
        let style = match pr.review_state.as_deref() {
            None => Style::new(),
            Some("approved") => Style::new().fg(Color::Green),
            Some("changes_requested") => Style::new().fg(Color::Red).add_modifier(Modifier::BOLD),
            Some(_) => Style::new().add_modifier(Modifier::DIM),
        };
        parts.push(c.span(pr_label(pr), style));
    }
    parts.extend(u.worktree.as_ref().map(|w| Span::raw(format!("⎇ {w}"))));
    let mut row = Vec::new();
    for (k, p) in parts.into_iter().enumerate() {
        if k > 0 {
            row.push(c.dim(" · "));
        }
        row.push(p);
    }
    row
}

/// Cold warning and recent miss for the cache row; empty when there's nothing to say.
fn cache_suffix(u: &Usage, now: u64) -> String {
    let Some(c) = &u.cache else {
        return String::new();
    };
    let within = |t: u64| t.saturating_mul(1000).saturating_sub(now) <= 10 * 60_000;
    let mut out = String::new();
    match c.expires_at {
        Some(e) if c.warm && within(e) => {
            let m = (e.saturating_mul(1000).saturating_sub(now) / 60_000).max(1);
            out += &format!(" · cold in {m}m");
        }
        _ if !c.warm && c.observed => out += " · cold",
        _ => {}
    }
    if let (Some(t), Some(why)) = (c.last_miss_at, &c.last_miss)
        && now.saturating_sub(t.saturating_mul(1000)) <= 10 * 60_000
    {
        out += &format!(" · last miss: {why}");
    }
    out
}

/// The session in detail: what it cost, how well the cache works, where the time went, and how
/// its context fills. Off by default; `usage` has the totals.
fn session(i: &Input, c: &Ctx) -> Vec<Row> {
    let (st, u, x, cfg) = (i.st, i.u, i.x, i.cfg);
    let mut rows = Vec::new();
    let row = |label: &str, value: String| vec![c.dim(format!("{label:<9}")), Span::raw(value)];
    // Half a sparkline misleads.
    let fits = |text: &str, spark: &str| 10 + text.width() + spark.width() <= c.inner;
    if let Some(cost) = u.cost_usd {
        let (done, _) = st.tasks_done();
        let mut text = format!("${cost:.2}");
        if done > 0 {
            text += &format!(" · ${:.2}/task", cost / done as f64);
        }
        let costs = recent(&x.samples, |s| s.cost);
        if let Some(r) = rate(&costs) {
            text += &format!(" · ${r:.2}/h");
        }
        if let Some(t) = trend(&costs).filter(|t| fits(&text, t)) {
            text += &format!(" {t}");
        }
        rows.push(row("cost", text));
    }
    if let Some(t) = &x.tokens
        && t.total().total() > 0
    {
        let total = t.total();
        rows.push(row(
            "tokens",
            format!(
                "{} · {} out",
                fmt_tokens(total.total()),
                fmt_tokens(total.output)
            ),
        ));
        if let Some(hit) = total.hit() {
            let mut text = format!("{:.0}% hit", hit * 100.0);
            if x.app == crate::app::App::Claude
                && let Some(saved) = crate::tokens::savings(&total, u.cost_usd, &cfg.prices)
            {
                text += &format!(" · saved ${saved:.2}");
            }
            rows.push(row("cache", text + &cache_suffix(u, i.now)));
        }
    }
    if let Some(last) = tests_span(st, c) {
        let mut line = vec![c.dim(format!("{:<9}", "tests")), last];
        let full: Vec<_> = st.test_runs.iter().filter(|r| !r.partial).collect();
        let runs: Vec<_> = full.iter().rev().take(10).rev().collect();
        if runs.len() > 1 {
            let vals: Vec<f64> = runs.iter().map(|r| f64::from(r.pass)).collect();
            line.push(Span::raw(" · "));
            for (r, bar) in runs.iter().zip(crate::bar::spark(&vals).chars()) {
                let style = if r.fail > 0 {
                    Style::new().fg(Color::Red)
                } else {
                    Style::new()
                };
                line.push(c.span(bar.to_string(), style));
            }
            line.push(c.dim(format!(" last {} runs", runs.len())));
        }
        rows.push(line);
    }
    let wall = wall(i);
    if wall > 0 {
        let sp = st.split(wall, u.api_duration_ms);
        // API time can overlap tool time; percentages are of whichever is larger.
        let total = wall.max(sp.claude + sp.tools + sp.waiting + sp.idle) as f64;
        let pct = |ms: u64| (ms as f64 * 100.0 / total).round();
        let model = if x.app == crate::app::App::Claude {
            "claude"
        } else {
            "model"
        };
        let mut text = dur(wall);
        for (name, ms) in [
            (model, sp.claude),
            ("tools", sp.tools),
            ("you", sp.waiting),
            ("idle", sp.idle),
        ] {
            // Unattributed time is left out: it explains nothing.
            if pct(ms) > 0.0 {
                text += &format!(" · {name} {:.0}%", pct(ms));
            }
        }
        rows.push(row("time", text));
    }
    if u.ctx_pct.is_some() {
        let window = Window::of_session(u, x.app, x.tokens.as_ref());
        let mut text = window.note(cfg);
        if let Some(t) = st.compacted_at {
            text += &format!(" · last {}", local_hhmm(t));
        }
        if let Some(t) = trend(&recent(&x.samples, |s| s.ctx)).filter(|t| fits(&text, t)) {
            text += &format!(" {t}");
        }
        rows.push(row("context", text));
        let start = x.tokens.as_ref().map_or(0, |t| t.main.start);
        if let Some((text, large)) = start_note(start, window.size) {
            let mut line = row("", text);
            if large {
                line[1].style = c.s(Style::new().fg(Color::Yellow));
            }
            rows.push(line);
        }
    }
    let diff = changes(u, c);
    if !diff.is_empty() {
        let mut line = vec![c.dim(format!("{:<9}", "changes"))];
        line.extend(diff);
        rows.push(line);
    }
    if st.denied > 0 {
        let last = st.last_denied.as_deref().unwrap_or("a call");
        rows.push(row(
            "denied",
            format!("{} by auto mode · last: {last}", st.denied),
        ));
    }
    if let Some(r) = st.resume.as_ref().filter(|r| r.cold != Some(true)) {
        rows.push(vec![c.dim(resumed(r))]);
    }
    for d in &x.quality {
        let t = format!("⚠ {}", d.text());
        rows.push(vec![c.span(t, Style::new().fg(Color::Yellow))]);
    }
    rows
}

/// The git section's rows, colored, for the hub's git panes.
pub(crate) fn git_rows(g: Option<&crate::git::Git>, now: u64) -> Vec<Vec<Span<'static>>> {
    git(
        g,
        &Ctx {
            color: true,
            inner: 0,
        },
        now,
    )
}

/// Branch and working tree, then recent commits and PRs, each led by its age.
fn git(g: Option<&crate::git::Git>, c: &Ctx, now: u64) -> Vec<Row> {
    let Some(g) = g else { return vec![] };
    let mut head = g.branch.clone();
    if g.ahead > 0 {
        head += &format!(" ↑{}", g.ahead);
    }
    if g.behind > 0 {
        head += &format!(" ↓{}", g.behind);
    }
    let tree = match g.changed.len() {
        0 => "clean".to_string(),
        n => format!("{n} changed"),
    };
    let mut rows = vec![vec![
        c.dim("branch  "),
        c.span(head, Style::new().add_modifier(Modifier::BOLD)),
        c.dim(format!(" · {tree}")),
    ]];
    let ago = |t: u64| c.dim(format!("{:>3}  ", age(now.saturating_sub(t))));
    for k in &g.commits {
        rows.push(vec![
            ago(k.t),
            c.dim(format!("{} ", k.hash)),
            Span::raw(k.subject.clone()),
        ]);
    }
    for p in &g.prs {
        let (state, color) = match (p.state.as_str(), p.draft) {
            ("OPEN", true) => ("draft ", Color::DarkGray),
            ("OPEN", _) => ("open  ", Color::Green),
            ("MERGED", _) => ("merged", Color::Magenta),
            _ => ("closed", Color::Red),
        };
        let t = crate::git::parse_utc(&p.updated).unwrap_or(now);
        rows.push(vec![
            ago(t),
            c.span(
                format!("#{} ", p.number),
                Style::new().add_modifier(Modifier::BOLD),
            ),
            c.span(format!("{state} "), Style::new().fg(color)),
            Span::raw(p.title.clone()),
        ]);
    }
    rows
}

pub fn to_plain(lines: &[Line]) -> String {
    lines
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::state::{Agent, Task};

    pub(crate) const NOW: u64 = 1_738_419_600_000;

    fn render(st: &State, u: &Usage, view: View, w: u16, h: u16) -> String {
        let out = lines(
            st,
            u,
            &Extras::default(),
            &Config::default(),
            view,
            NOW,
            "12:41",
            w,
            h,
            false,
        );
        for l in &out {
            assert!(
                l.width() <= w as usize,
                "line wider than {w}: {:?}",
                to_plain(std::slice::from_ref(l))
            );
        }
        to_plain(&out)
    }

    /// Every box on, for what sits in the ones that are off by default.
    fn all_on() -> Config {
        Config {
            show_panel: ["session", "turns", "git"].map(String::from).into(),
            ..Config::default()
        }
    }

    fn render_all(st: &State, u: &Usage, x: &Extras, w: u16, h: u16) -> String {
        let view = View::default();
        let out = lines(st, u, x, &all_on(), view, NOW, "12:41", w, h, false);
        for l in &out {
            assert!(l.width() <= w as usize, "wider than {w}: {l}");
        }
        to_plain(&out)
    }

    #[test]
    fn simple_watch_dispatches_unless_recap() {
        let mut cfg = Config::default();
        cfg.view.watch = crate::config::Look::Constellation;
        let draw = |view| {
            let out = lines(
                &State::default(),
                &Usage::default(),
                &Extras::default(),
                &cfg,
                view,
                NOW,
                "12:41",
                80,
                30,
                false,
            );
            to_plain(&out)
        };
        assert!(draw(View::default()).contains("no agents yet"));
        let recap = View {
            recap: true,
            ..Default::default()
        };
        assert!(!draw(recap).contains("no agents yet"));
    }

    pub(crate) fn multi() -> (State, Usage) {
        let mut st = State {
            turn_active: true,
            turns: 2,
            first_t: NOW - 600_000,
            label: Some("auth refactor".into()),
            last_t: NOW,
            ..Default::default()
        };
        let agent = |id: &str, kind: &str| Agent {
            id: id.into(),
            kind: kind.into(),
            started: NOW - 72_000,
            last_t: NOW,
            ..Default::default()
        };
        st.agents = vec![
            Agent {
                act: Some("$ cargo test".into()),
                running_since: Some(NOW - 8_000),
                ..agent("main", "main")
            },
            Agent {
                act: Some("grep refresh_token".into()),
                running_since: Some(NOW - 3_000),
                calls: 14,
                ..agent("a1", "Explore")
            },
            Agent {
                done: true,
                ended_t: Some(NOW - 34_000),
                result: Some("12 passed".into()),
                ..agent("a2", "tests")
            },
            Agent {
                act: Some("reading big.log".into()),
                last_t: NOW - 6 * 60_000,
                ..agent("a3", "Plan")
            },
        ];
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
                subject: if i == 4 {
                    "hook up token refresh".into()
                } else {
                    format!("t{i}")
                },
                status: s.to_string(),
                ..Default::default()
            });
        }
        st.errors = vec![
            ErrorRec {
                sig: "Bash:cargo build".into(),
                tool: "Bash".into(),
                msg: "error[E0382]: use of moved value".into(),
                last_t: NOW - 120_000,
                retries: 2,
                resolved_t: Some(NOW - 60_000),
                resolved_by: Some("main".into()),
                turn: 2,
                ..Default::default()
            },
            ErrorRec {
                sig: "Edit:/p/src/lib.rs".into(),
                tool: "Edit".into(),
                msg: "String to replace not found in file.".into(),
                last_t: NOW - 5_000,
                turn: 2,
                ..Default::default()
            },
        ];
        let u = Usage {
            ctx_pct: Some(71.0),
            ctx_used: Some(142_000),
            ctx_size: Some(200_000),
            five_h: Some(Limit {
                pct: 62.0,
                resets_at: NOW / 1000 + 6000,
            }),
            seven_d: None,
            cost_usd: Some(2.69),
            duration_ms: Some(840_000),
            api_duration_ms: Some(594_000),
            ..Default::default()
        };
        (st, u)
    }

    #[test]
    fn resume_row() {
        let (mut st, u) = multi();
        let x = Extras::default();
        assert!(!render_all(&st, &u, &x, 90, 60).contains("resumed"));
        st.resume = Some(crate::state::Resume::default());
        let out = render_all(&st, &u, &x, 90, 60);
        assert!(
            out.contains("↻ resumed ") && !out.contains("resumed after"),
            "{out}"
        );
        let out = render(&st, &u, View::default(), 90, 60);
        assert!(
            !out.contains("resumed"),
            "a warm resume needs no alert: {out}"
        );
        st.resume = Some(crate::state::Resume {
            away_ms: Some(3 * 3_600_000),
            cold: Some(true),
            rebuild_usd: Some(0.4),
        });
        let out = render(&st, &u, View::default(), 90, 60);
        assert!(
            out.contains("↻ resumed after 3h · cache cold · ~$0.40 to rebuild"),
            "{out}"
        );
        assert_eq!(
            render_all(&st, &u, &x, 90, 60).matches("resumed").count(),
            1
        );
    }

    #[test]
    fn background_and_cron_rows() {
        let (mut st, u) = multi();
        let base = render(&st, &u, View::default(), 100, 30);
        assert!(!base.contains('↳') && !base.contains('◷'));
        st.background_names = vec!["subagent: hidden".into(), "shell: npm run dev".into()];
        st.crons = vec!["*/5 * * * * · check deploy".into()];
        let out = render(&st, &u, View::default(), 100, 30);
        assert!(out.contains("↳ shell: npm run dev"), "{out}");
        assert!(!out.contains("subagent: hidden"));
        assert!(out.contains("◷ */5 * * * * · check deploy"), "{out}");
    }

    #[test]
    fn multi_agent_panel() {
        let (st, u) = multi();
        insta::assert_snapshot!(render(&st, &u, View::default(), 50, 40));
    }

    fn badge_usage() -> Usage {
        Usage {
            model: Some("Opus".into()),
            effort: Some("high".into()),
            fast: true,
            worktree: Some("wt".into()),
            pr: Some(crate::usage::Pr {
                number: 14,
                review_state: Some("approved".into()),
                mr: false,
            }),
            lines_added: Some(156),
            lines_removed: Some(23),
            ..Default::default()
        }
    }

    fn text_of(row: &[Span]) -> String {
        row.iter().map(|s| s.content.as_ref()).collect()
    }

    #[test]
    fn badges_and_changes() {
        let c = Ctx {
            color: true,
            inner: 60,
        };
        let u = badge_usage();
        let b = badges(&State::default(), &u, &Extras::default(), &c).unwrap();
        assert_eq!(text_of(&b), "Opus · high · fast");
        assert_eq!(
            text_of(&changes(&u, &c)),
            "+156 −23 · PR #14 approved · ⎇ wt"
        );
        let (mut st, mut u) = multi();
        st.permission_mode = Some("auto".into());
        u.model = Some("Opus".into());
        u.pr = Some(crate::usage::Pr {
            number: 3,
            review_state: Some("changes_requested".into()),
            mr: true,
        });
        let out = render_all(&st, &u, &Extras::default(), 70, 60);
        let top = out.lines().next().unwrap();
        assert!(top.contains("┐Opus┌─┐auto mode┌─┐12:41┌─╮"), "{out}");
        assert!(out.contains("changes  MR !3 changes requested"), "{out}");
    }

    #[test]
    fn badges_show_without_hooks() {
        let u = Usage {
            model: Some("Opus".into()),
            pr: Some(crate::usage::Pr {
                number: 14,
                review_state: Some("approved".into()),
                mr: false,
            }),
            ..Default::default()
        };
        let out = render_all(&State::default(), &u, &Extras::default(), 70, 40);
        let l: Vec<_> = out.lines().collect();
        assert!(l[0].contains("┐Opus┌"), "{out}");
        assert!(l[1].contains("– not tracked"), "{out}");
        assert!(l[2].contains("new session or /reload-plugins"), "{out}");
        assert!(out.contains("PR #14 approved"), "{out}");
    }

    #[test]
    fn badges_modes() {
        let mode = |m: &str| {
            mode_label(&State {
                permission_mode: Some(m.into()),
                ..Default::default()
            })
        };
        assert_eq!(mode("default"), None);
        assert_eq!(mode("plan").as_deref(), Some("plan mode"));
        assert_eq!(mode("dontAsk").as_deref(), Some("don't-ask mode"));
        assert_eq!(mode("weird").as_deref(), Some("weird"));
        let (mut st, u) = multi();
        st.permission_mode = Some("bypassPermissions".into());
        let (x, cfg) = (Extras::default(), Config::default());
        let out = lines(
            &st,
            &u,
            &x,
            &cfg,
            View::default(),
            NOW,
            "12:41",
            60,
            40,
            true,
        );
        let red = out[0].spans.iter().find(|s| s.content == BYPASS).unwrap();
        assert_eq!(red.style.fg, Some(Color::Red));
        let zero = Usage {
            lines_added: Some(0),
            lines_removed: Some(0),
            ..Default::default()
        };
        let c = Ctx {
            color: true,
            inner: 60,
        };
        assert!(changes(&zero, &c).is_empty());
    }

    #[test]
    fn narrow_and_short() {
        let (st, u) = multi();
        insta::assert_snapshot!("narrow_40", render(&st, &u, View::default(), 40, 40));
        insta::assert_snapshot!("short_14", render(&st, &u, View::default(), 50, 14));
        let short = render(&st, &u, View::default(), 50, 18);
        assert!(
            short.contains("┐usage┌") && !short.contains("cost"),
            "{short}"
        );
        assert!(short.lines().count() <= 18, "{short}");
        render(&st, &u, View::default(), 30, 6);
        render(&st, &u, View::default(), 8, 3);
    }

    fn turn_state() -> (State, Extras) {
        use crate::state::TurnRec;
        let m = 60_000;
        let t0 = NOW - 60 * m;
        let rec = |start, end: Option<u64>, calls, failed, ok, p: &str| TurnRec {
            start,
            end,
            calls,
            failed,
            ok,
            prompt: p.into(),
        };
        let st = State {
            first_t: t0,
            last_t: NOW,
            turn_log: [
                rec(t0, Some(t0 + 252_000), 23, 2, true, "fix the panel"),
                rec(t0 + 20 * m, Some(t0 + 21 * m), 1, 0, false, "second"),
                rec(NOW - 5_000, None, 4, 0, true, "third"),
            ]
            .into(),
            compactions: [
                (t0 + 10 * m, "auto".to_string()),
                (t0 + 15 * m, "manual".into()),
            ]
            .into(),
            ..Default::default()
        };
        let s = |t, ctx, cost| crate::burn::Sample {
            t,
            ctx,
            cost,
            ..Default::default()
        };
        let x = Extras {
            samples: vec![
                s(t0 - 1, Some(10.0), Some(1.0)),
                s(t0 + 252_000, Some(91.0), Some(1.41)),
                s(t0 + 11 * m, Some(18.0), Some(2.0)),
            ],
            ..Default::default()
        };
        (st, x)
    }

    #[test]
    fn weekday_names() {
        assert!(["Wed", "Thu"].contains(&local_weekday(0)));
        let days = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        for ms in (0..7 * 4).map(|i| i * 6 * 3_600_000) {
            assert!(days.contains(&local_weekday(ms)));
        }
        // Noon UTC keeps seven days distinct in any time zone.
        let mut seen: Vec<_> = (0..7)
            .map(|d| local_weekday(43_200_000 + d * 86_400_000))
            .collect();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), 7);
    }

    #[test]
    fn week_runs_out_row() {
        let (st, u) = (State::default(), Usage::default());
        let eta = 30 * 3_600_000;
        let go = |week_eta| {
            let x = Extras {
                week_eta,
                ..Default::default()
            };
            to_plain(&lines(
                &st,
                &u,
                &x,
                &Config::default(),
                View::default(),
                NOW,
                "12:41",
                80,
                40,
                false,
            ))
        };
        let want = format!(
            "▲ 7d runs out {} ~{} at this pace",
            local_weekday(NOW + eta),
            local_hhmm(NOW + eta)
        );
        assert!(go(Some(eta)).contains(&want), "{}", go(Some(eta)));
        assert!(!go(None).contains("7d runs out"));
    }

    #[test]
    fn trends() {
        let mk = |pts: Vec<(u64, f64, f64)>| Extras {
            samples: pts
                .into_iter()
                .map(|(t, ctx, cost)| crate::burn::Sample {
                    t,
                    ctx: Some(ctx),
                    cost: Some(cost),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let u = Usage {
            cost_usd: Some(5.0),
            ctx_pct: Some(46.0),
            ..Default::default()
        };
        let go = |x: &Extras| {
            to_plain(&lines(
                &State::default(),
                &u,
                x,
                &all_on(),
                View::default(),
                NOW,
                "12:41",
                90,
                40,
                false,
            ))
        };
        let row = |out: &str, k: &str| out.lines().find(|l| l.contains(k)).unwrap().to_string();
        let sparks = |l: &str| l.chars().filter(|c| "▁▂▃▄▅▆▇█".contains(*c)).count();
        // A sample every 6 s for 40 min: flat for 10 min, then ctx rising and
        // cost stepping $0.83 every 5 min ($10/h, but a burst in the last minute).
        let min = 60_000;
        let pts = |flat_ctx: bool| {
            (0..=400u64)
                .map(|i| i * 6_000)
                .map(|t| {
                    let on = t.saturating_sub(10 * min);
                    let ctx = if flat_ctx {
                        46.0
                    } else {
                        20.0 + on as f64 / 1e5
                    };
                    (t, ctx, (on / (5 * min)) as f64 * 10.0 / 12.0)
                })
                .collect::<Vec<_>>()
        };
        let out = go(&mk(pts(false)));
        let cost = row(&out, "cost");
        assert!(
            cost.contains("$5.00 · $10.00/h ▁"),
            "older samples ignored: {cost}"
        );
        assert!(cost.trim_end_matches([' ', '│']).ends_with('█'), "{cost}");
        assert_eq!(sparks(&cost), 12, "{cost}");
        let ctx = row(&out, "context");
        assert!(ctx.contains(" ▁") && sparks(&ctx) == 12, "{ctx}");
        let flat = go(&mk(pts(true)));
        assert_eq!(
            sparks(&row(&flat, "context")),
            0,
            "flat ctx draws no sparkline"
        );
        // Under 10 min of samples: no rate.
        let short = go(&mk(pts(false)
            .into_iter()
            .filter(|p| p.0 >= 31 * min)
            .collect()));
        assert!(!short.contains("/h"), "{short}");
        // Two points: no sparkline either.
        let two = go(&mk(vec![(0, 10.0, 1.0), (60_000, 20.0, 2.0)]));
        assert!(!two.contains('▁'), "{two}");
        // Out-of-order timestamps must not panic.
        go(&mk(vec![
            (5 * min, 30.0, 3.0),
            (1_000, 10.0, 1.0),
            (20 * min, 20.0, 2.0),
        ]));
    }

    #[test]
    fn spend_limit_and_denied_calls() {
        let mut st = State {
            first_t: 1,
            denied: 2,
            last_denied: Some("$ rm -rf /tmp/build".into()),
            ..Default::default()
        };
        let mut u = Usage {
            spend: Some(crate::usage::Spend {
                limit: Limit {
                    pct: 104.0,
                    resets_at: 0,
                },
                used_usd: Some(520.0),
                limit_usd: Some(500.0),
                period: Some("monthly".into()),
            }),
            ..Default::default()
        };
        let text = render_all(&st, &u, &Extras::default(), 80, 40);
        assert!(text.contains(" 104%  $520/$500 monthly"), "{text}");
        assert!(
            text.contains("denied   2 by auto mode · last: $ rm -rf /tmp/build"),
            "{text}"
        );
        for l in text.lines() {
            assert_eq!(l.width(), 80, "{l}");
        }
        (st.denied, u.spend) = (0, None);
        let text = render_all(&st, &u, &Extras::default(), 80, 40);
        assert!(
            !text.contains("spend") && !text.contains("denied"),
            "{text}"
        );
    }

    fn render_x(st: &State, x: &Extras, w: u16, h: u16) -> String {
        to_plain(&lines(
            st,
            &Usage::default(),
            x,
            &all_on(),
            View::default(),
            NOW,
            "12:41",
            w,
            h,
            false,
        ))
    }

    #[test]
    fn turn_timeline() {
        let (mut st, x) = turn_state();
        let out = render_x(&st, &x, 80, 40);
        let l = |k: &str| out.lines().position(|l| l.contains(k)).unwrap_or(999);
        assert!(
            l("third") < l("second") && l("second") < l("fix the panel"),
            "{out}"
        );
        assert!(
            out.contains("  fix the panel  ") && out.contains("✗ 2  23 calls  $0.41   4m12s │"),
            "{out}"
        );
        assert!(
            out.contains("  1 call  ") && out.contains("  4 calls      5s │"),
            "{out}"
        );
        let has = |k: &str| out.lines().find(|l| l.contains(k)).unwrap_or("");
        assert!(
            has("⟲ compacted (auto)").contains("ctx 91% → 18% │"),
            "{out}"
        );
        assert!(!has("⟲ compacted (manual)").contains("ctx"), "{out}");
        assert!(
            l("second") < l("compacted (manual)")
                && l("compacted (manual)") < l("compacted (auto)"),
            "{out}"
        );
        st.turn_log.truncate(1);
        assert!(
            render_x(&st, &x, 80, 40).contains("fix the panel"),
            "one is enough"
        );
        st.turn_log.clear();
        st.compactions.clear();
        assert!(!render_x(&st, &x, 80, 40).contains(" call"));
    }

    #[test]
    fn turns_collapse_first() {
        let (mut st, u) = multi();
        let (t, x) = turn_state();
        st.turn_log = t.turn_log;
        for i in 0..30 {
            st.turn_log.push_back(crate::state::TurnRec {
                start: NOW - 1000 + i,
                prompt: format!("p{i}"),
                ..Default::default()
            });
        }
        let r = |h| {
            to_plain(&lines(
                &st,
                &u,
                &x,
                &all_on(),
                View::default(),
                NOW,
                "12:41",
                50,
                h,
                false,
            ))
        };
        let rows = |o: &str| {
            o.lines()
                .filter(|l| l.contains(" calls") || l.contains(" call "))
                .count()
        };
        let full = r(100);
        let mid = r(full.lines().count() as u16 - 5);
        assert!(full.contains("┐turns┌"));
        assert!(
            mid.contains("┐turns┌") && rows(&mid) == rows(&full) - 5,
            "{mid}"
        );
        assert!(
            mid.contains("┐usage┌") && mid.contains("┐session┌"),
            "{mid}"
        );
        let short = r(14);
        assert!(!short.contains("┐turns┌"), "{short}");
        let mut bare = st.clone();
        bare.turn_log.clear();
        let want = to_plain(&lines(
            &bare,
            &u,
            &x,
            &all_on(),
            View::default(),
            NOW,
            "12:41",
            50,
            14,
            false,
        ));
        assert_eq!(short, want);
    }

    #[test]
    fn needs_you_and_empty() {
        let (mut st, u) = multi();
        st.needs_you = Some("Claude needs your permission to use Bash".into());
        let out = render(&st, &u, View::default(), 50, 40);
        assert!(
            out.contains("◉ NEEDS YOU") && out.contains("◉ Claude needs your permission"),
            "{out}"
        );
        insta::assert_snapshot!(
            "empty",
            render(
                &State::default(),
                &Usage::default(),
                View::default(),
                46,
                40
            )
        );
    }

    #[test]
    fn wide_text_truncates_by_display_width() {
        let (mut st, u) = multi();
        st.agents[0].act = Some("editing 日本語のファイル名がとても長いです🦀🦀🦀🦀🦀🦀.rs".into());
        let out = render(&st, &u, View::default(), 40, 40);
        assert!(out.contains('…'), "{out}");
    }

    #[test]
    fn stuck_reason_in_header() {
        let (mut st, u) = multi();
        st.errors[1].retries = 3;
        st.recent.push_back((false, st.errors[1].sig.clone()));
        let out = render(&st, &u, View::default(), 50, 40);
        assert!(
            out.contains("↻ STUCK") && out.contains("↻ edit lib.rs failed 4× in a row"),
            "{out}"
        );
    }

    #[test]
    fn stuck_row_shows_tokens() {
        let (mut st, _) = multi();
        st.errors[1].retries = 3;
        st.errors[1].first_t = 20;
        st.recent.push_back((false, st.errors[1].sig.clone()));
        let samples = [(10, 100), (20, 150), (30, 400)]
            .iter()
            .map(|&(t, tok)| crate::burn::Sample {
                t,
                tok: Some(tok),
                ..Default::default()
            })
            .collect();
        let x = Extras {
            samples,
            ..Default::default()
        };
        let out = render_x(&st, &x, 60, 40);
        assert!(
            out.contains("↻ edit lib.rs failed 4× in a row · 250 tok while stuck"),
            "{out}"
        );
        let out = render_x(&st, &Extras::default(), 60, 40);
        assert!(
            out.contains("↻ edit lib.rs failed 4× in a row") && !out.contains("while stuck"),
            "{out}"
        );
    }

    #[test]
    fn start_note_copy() {
        assert_eq!(
            start_note(31_000, 200_000),
            Some(("at start 31k (16%)".into(), false))
        );
        assert_eq!(
            start_note(46_000, 200_000),
            Some((
                "▲ at start 46k (23%) · system, tools, MCP, CLAUDE.md".into(),
                true
            ))
        );
        assert!(start_note(40_000, 200_000).unwrap().1);
        assert_eq!(
            start_note(46_000, 1_000_000).unwrap(),
            ("at start 46k (5%)".into(), false)
        );
        assert_eq!(start_note(0, 200_000), None);
    }

    #[test]
    fn ctx_at_start_row() {
        let (st, mut u) = multi();
        u.ctx_pct = Some(40.0);
        u.ctx_size = Some(200_000);
        let at = |u: &Usage, start: u64, w: u16| {
            let x = Extras {
                tokens: Some(crate::tokens::TokenCache {
                    main: crate::tokens::Ledger {
                        start,
                        ..Default::default()
                    },
                    ..Default::default()
                }),
                ..Default::default()
            };
            let out = lines(
                &st,
                u,
                &x,
                &all_on(),
                View::default(),
                NOW,
                "12:41",
                w,
                60,
                false,
            );
            for l in &out {
                assert!(l.width() <= w as usize, "line wider than {w}");
            }
            to_plain(&out)
        };
        let out = at(&u, 46_000, 80);
        let l = |k: &str| out.lines().position(|l| l.contains(k)).unwrap_or(999);
        assert!(l("▲ at start 46k (23%)") < 999, "{out}");
        assert!(l("ctx ") < l("▲ at start 46k (23%)"), "{out}");
        assert!(!at(&u, 0, 80).contains("at start"));
        u.ctx_pct = None;
        assert!(
            !at(&u, 46_000, 80).contains("at start"),
            "no ctx meter, no row"
        );
        at(&u, 46_000, 40);
    }

    #[test]
    fn redo_row_in_header() {
        let (mut st, _) = multi();
        st.redo = Some(crate::state::Redo {
            since: 1,
            n: 3,
            last: "editing a.rs".into(),
            ..Default::default()
        });
        let out = render_x(&st, &Extras::default(), 80, 40);
        assert!(
            out.contains("⟲ redoing work since compaction · 3× · editing a.rs"),
            "{out}"
        );
        let (u, x, cfg) = Default::default();
        let out = lines(
            &st,
            &u,
            &x,
            &cfg,
            View::default(),
            NOW,
            "12:41",
            80,
            40,
            true,
        );
        let span = out
            .iter()
            .flat_map(|l| &l.spans)
            .find(|s| s.content.starts_with('⟲'))
            .unwrap();
        assert_eq!(span.style.fg, Some(Color::Yellow));
    }

    #[test]
    fn test_history_row_and_done_failing() {
        use crate::state::TestRun;
        let (mut st, u) = multi();
        for (pass, fail) in [(10, 0), (40, 0), (69, 0), (67, 2)] {
            st.test_runs.push_back(TestRun {
                t: NOW,
                pass,
                fail,
                ..Default::default()
            });
        }
        let out = render_all(&st, &u, &Extras::default(), 60, 60);
        assert!(out.contains("tests    ✗ 2/69 · ▁▄█▇ last 4 runs"), "{out}");
        st.test_runs.push_back(TestRun {
            t: NOW,
            pass: 1,
            partial: true,
            ..Default::default()
        });
        let out = render_all(&st, &u, &Extras::default(), 60, 60);
        assert!(
            out.contains("▁▄█▇ last 4 runs"),
            "partial runs stay off the trend: {out}"
        );
        st.test_runs.pop_back();
        st.turn_active = false;
        st.background = 0;
        st.agents.iter_mut().for_each(|a| a.done = true);
        st.tasks
            .iter_mut()
            .for_each(|t| t.status = "completed".into());
        st.errors.clear();
        st.recent.clear();
        st.last_main_result = None;
        assert_eq!(st.verdict(), crate::state::Verdict::Done);
        let out = render_all(&st, &u, &Extras::default(), 60, 60);
        assert!(out.contains("DONE · tests failing"), "{out}");
    }

    #[test]
    fn risky_row_under_the_verdict() {
        let (mut st, u) = multi();
        assert!(!render(&st, &u, View::default(), 80, 40).contains("⚠ ran"));
        for (t, rule, cmd) in [
            (
                NOW - 180_000,
                "discards uncommitted work",
                "git reset --hard",
            ),
            (NOW - 60_000, "delete outside repo", "rm -rf ../x"),
        ] {
            st.apply(&crate::event::Event {
                t,
                e: "PostToolUse".into(),
                tool: Some("Bash".into()),
                ok: Some(true),
                risk: Some((rule.into(), cmd.into())),
                ..Default::default()
            });
        }
        let out = render(&st, &u, View::default(), 80, 40);
        assert!(
            out.contains("⚠ ran rm -rf ../x · delete outside repo · 1m · +1 more"),
            "{out}"
        );
        let cfg = Config {
            ascii: true,
            ..Config::default()
        };
        let asc = to_plain(&lines(
            &st,
            &u,
            &Extras::default(),
            &cfg,
            View::default(),
            NOW,
            "12:41",
            80,
            40,
            false,
        ));
        assert!(asc.contains("! ran rm -rf ../x"), "{asc}");
    }

    #[test]
    fn test_flags_in_header() {
        let (mut st, u) = multi();
        let t = st.turn_start();
        for (i, kind) in ["skip added", "deleted", "edited while failing", "deleted"]
            .iter()
            .enumerate()
        {
            st.test_flags.push_back(crate::state::TestFlag {
                t,
                path: format!("/r/tests/t{i}.py"),
                kind: (*kind).into(),
            });
        }
        let out = render(&st, &u, View::default(), 80, 60);
        assert!(out.contains("⚠ skip added · t0.py"), "{out}");
        assert!(out.contains("⚠ deleted · t1.py"), "{out}");
        assert!(
            !out.contains("t2.py") && out.contains("+2 more (e)"),
            "{out}"
        );
        let all = View {
            expand_errors: true,
            ..View::default()
        };
        let out = render(&st, &u, all, 80, 60);
        assert!(out.contains("t3.py") && !out.contains("more (e)"), "{out}");
    }

    #[test]
    fn away_summary_row_only_when_quiet() {
        use crate::tokens::{Ledger, TokenCache};
        let (mut st, u) = multi();
        let x = Extras {
            tokens: Some(TokenCache {
                main: Ledger {
                    away: Some("Next, wire the desktop".into()),
                    ..Default::default()
                },
                ..Default::default()
            }),
            ..Default::default()
        };
        let show = |st: &State| {
            to_plain(&lines(
                st,
                &u,
                &x,
                &Config::default(),
                View::default(),
                NOW,
                "12:41",
                60,
                60,
                false,
            ))
        };
        assert!(!show(&st).contains("“Next, wire"), "on track");
        st.turn_active = false;
        st.background = 0;
        st.agents.iter_mut().for_each(|a| a.done = true);
        st.tasks
            .iter_mut()
            .for_each(|t| t.status = "completed".into());
        st.errors.clear();
        st.recent.clear();
        st.last_main_result = None;
        assert!(show(&st).contains("“Next, wire the desktop”"), "done");
    }

    #[test]
    fn time_split_leaves_out_unattributed_time() {
        let (mut st, mut u) = multi();
        st.time.tools_ms = 22_000;
        u.duration_ms = Some(100_000);
        u.api_duration_ms = Some(61_000);
        let out = render_all(&st, &u, &Extras::default(), 70, 60);
        assert!(out.contains("claude 61% · tools 22%"), "{out}");
        assert!(!out.contains("other"), "{out}");
    }

    #[test]
    fn git_section() {
        let (st, _) = multi();
        let mut x = Extras::default();
        let out = render_x(&st, &x, 80, 60);
        let git = &out[out.find("┐git┌").unwrap()..];
        assert!(git.contains("nothing yet"), "on, but not read yet: {out}");
        x.git = Some(crate::git::Git {
            branch: "main".into(),
            ahead: 2,
            changed: vec!["a".into(), "b".into(), "c".into()],
            commits: vec![crate::git::Commit {
                hash: "1ec1c52".into(),
                subject: "Merge pull request #38".into(),
                t: NOW - 7_200_000,
            }],
            prs: vec![crate::git::Pr {
                number: 39,
                title: "git section".into(),
                state: "OPEN".into(),
                draft: false,
                updated: "1970-01-01T00:00:00Z".into(),
            }],
            ..Default::default()
        });
        let out = render_x(&st, &x, 80, 60);
        let git = &out[out.find("┐git┌").unwrap()..];
        assert!(!git.contains("nothing yet"), "{out}");
        assert!(out.contains("branch  main ↑2 · 3 changed"), "{out}");
        assert!(out.contains(" 2h  1ec1c52 Merge pull request #38"), "{out}");
        assert!(out.contains("#39 open   git section"), "{out}");
    }

    #[test]
    fn time_split_row() {
        let (mut st, mut u) = multi();
        st.time.tools_ms = 22_000;
        st.time.waiting_ms = 9_000;
        st.time.idle_ms = 8_000;
        u.duration_ms = Some(100_000);
        u.api_duration_ms = Some(61_000);
        let out = render_all(&st, &u, &Extras::default(), 70, 60);
        assert!(
            out.contains("time     1m40s · claude 61% · tools 22% · you 9% · idle 8%"),
            "{out}"
        );
    }

    #[test]
    fn mistake_cost_footer() {
        let (mut st, u) = multi();
        let all = View {
            expand_errors: true,
            ..View::default()
        };
        let out = render(&st, &u, all, 70, 60);
        assert!(!out.contains("on failed calls"), "{out}");
        st.errors[0].retries = 1;
        st.errors[0].time_ms = 5_000;
        st.reread = 1;
        let failed: u32 = st.errors.iter().map(|e| e.retries + 1).sum();
        assert!(!render(&st, &u, View::default(), 70, 60).contains("on failed calls"));
        let out = render(&st, &u, all, 70, 60);
        assert!(failed > 0);
        assert!(
            out.contains("5s on failed calls · 1 file read twice"),
            "{out}"
        );
    }

    fn render_cfg(st: &State, u: &Usage, x: &Extras, cfg: &Config) -> String {
        to_plain(&lines(
            st,
            u,
            x,
            cfg,
            View::default(),
            NOW,
            "12:41",
            50,
            60,
            false,
        ))
    }

    #[test]
    fn calls_box_lists_main_calls() {
        use crate::state::CallRec;
        let (mut st, u) = multi();
        let call = |t, tool: &str, act: &str, ok, dur| CallRec {
            t,
            tool: tool.into(),
            act: act.into(),
            ok,
            dur,
            ..Default::default()
        };
        let plan = || {
            call(
                NOW - 60_000,
                "TaskUpdate",
                "updating plan",
                Some(true),
                Some(5),
            )
        };
        st.agents[0].recent = [
            call(
                NOW - 90_000,
                "ToolSearch",
                "ToolSearch",
                Some(true),
                Some(3),
            ),
            plan(),
            plan(),
            plan(),
            call(
                NOW - 50_000,
                "mcp__gh__list_prs",
                "gh: list_prs",
                Some(true),
                None,
            ),
            call(
                NOW - 30_000,
                "Bash",
                "$ cd /r && cargo build",
                Some(true),
                Some(4_000),
            ),
            call(NOW - 20_000, "Bash", "$ cargo fmt", Some(false), Some(500)),
            call(NOW - 8_000, "Bash", "$ cargo test", None, None),
        ]
        .into();
        let out = render_cfg(&st, &u, &Extras::default(), &Config::default());
        let from = out.find("┐calls┌").unwrap_or_else(|| panic!("{out}"));
        let row = |k: usize| out[from..].lines().nth(k).unwrap().to_string();
        let want = [
            ("Bash   cargo test ", " 8s │"),
            ("Bash   cargo fmt ", " 0.5s  ✗ │"),
            ("Bash   cargo build ", " 4.0s │"),
            ("mcp    list_prs ", "  │"),
            ("Plan ", " ×3 │"),
            ("tool   ToolSearch ", "  │"),
        ];
        for (k, (start, end)) in want.iter().enumerate() {
            let r = row(k + 1);
            assert!(
                r.starts_with(&format!("│ {start}")) && r.ends_with(end),
                "{r}"
            );
        }
        let hid = render_cfg(&st, &u, &Extras::default(), &hiding(&["calls"]));
        assert!(!hid.contains("┐calls┌"), "{hid}");
    }

    #[test]
    fn commands_read_without_setup_and_home() {
        assert_eq!(act_words("$ cd /r && cargo test"), "cargo test");
        assert_eq!(act_words("$ cd /r; ls"), "ls");
        assert_eq!(act_words("$ cd /r"), "cd /r");
        assert_eq!(act_words("$ D=/tmp/x; R=$PWD/a && ls $D"), "ls $D");
        assert_eq!(act_words("$ cd /r && D=/x; ls"), "ls");
        assert_eq!(act_words("$ CI=1 cargo test; ls"), "CI=1 cargo test; ls");
        assert_eq!(act_words("$ X=$(a; b); ls"), "X=$(a; b); ls");
        assert_eq!(act_words("$ X=\"a; b\"; ls"), "X=\"a; b\"; ls");
        assert_eq!(act_words("$ X=1;"), "X=1;");
        assert_eq!(act_words("$ cd /r && git l…"), "cd /r && git l…", "a stub");
        assert_eq!(
            act_words("$ cd /r && cargo test --workspace --no…"),
            "cargo test --workspace --no…"
        );
        assert_eq!(act_words("reading a.rs"), "reading a.rs");
        let home = std::env::var("HOME").unwrap();
        assert_eq!(short_home(&format!("cat {home}/x {home}/y")), "cat ~/x ~/y");
    }

    #[test]
    fn header_graph_only_when_wide() {
        let (mut st, u) = multi();
        let b = NOW / crate::state::LANE_MS;
        st.agents[0].lane = [(b - 60, 9), (b - 1, 4), (b, 2)].into();
        st.agents[1].lane = [(b, 2)].into();
        let l = lanes(&st, NOW);
        assert_eq!(
            (l.len(), l[48], l[49], l[0]),
            (50, 4, 4, 0),
            "older ones fall off"
        );
        let wide = render(&st, &u, View::default(), 100, 40);
        assert!(
            wide.contains("⣿") && wide.contains("┘tool calls · 10 min└─╯"),
            "{wide}"
        );
        for (w, h) in [(99, 40), (100, 19)] {
            let out = render(&st, &u, View::default(), w, h);
            assert!(!out.contains("tool calls"), "{w}x{h}: {out}");
        }
        st.agents.iter_mut().for_each(|a| a.lane.clear());
        let quiet = render(&st, &u, View::default(), 100, 40);
        assert!(!quiet.contains("tool calls"), "{quiet}");
    }

    #[test]
    fn live_boxes_name_their_keys() {
        let (st, u) = multi();
        let keys = View {
            keys: true,
            ..View::default()
        };
        let out = render(&st, &u, keys, 60, 60);
        for t in [
            "┐¹agents┌",
            "┐²usage┌",
            "┐a all┌",
            "┐c clear┌",
            "┐errors┌",
            "┐e 1 fixed┌",
        ] {
            assert!(out.contains(t), "{t}: {out}");
        }
        assert!(!render(&st, &u, View::default(), 60, 60).contains('¹'));
        let cfg = Config::default();
        let foot = |w: u16| {
            let l = footer(&keys, &cfg, None, Some(("tab", "next session")), w, false);
            assert!(l.width() <= w as usize);
            to_plain(&[l])
        };
        assert_eq!(
            foot(110).split_whitespace().collect::<Vec<_>>().join(" "),
            "x hub r recap v calm s settings tab next session q quit 4 session 5 turns 6 git"
        );
        assert!(!foot(70).contains("turns") && foot(70).contains("q quit"));
        let recap = View {
            recap: true,
            ..keys
        };
        let l = footer(&recap, &cfg, None, None, 80, false);
        assert_eq!(to_plain(&[l]).trim(), "r close recap  s settings  q quit");
        let l = footer(&keys, &cfg, Some("hub needs more room"), None, 12, false);
        assert_eq!(to_plain(&[l]), "hub needs m…");
    }

    #[test]
    fn errors_box_comes_and_goes() {
        let (mut st, u) = multi();
        assert!(render(&st, &u, View::default(), 60, 60).contains("┐errors┌"));
        st.errors.iter_mut().for_each(|e| e.resolved_t = Some(NOW));
        assert!(!render(&st, &u, View::default(), 60, 60).contains("┐errors┌"));
        let all = View {
            expand_errors: true,
            ..View::default()
        };
        let out = render(&st, &u, all, 60, 60);
        assert!(out.contains("✓ cargo build  passed on retry"), "{out}");
    }

    #[test]
    fn quality_rows_only_when_deviating() {
        let (st, u) = multi();
        let x = Extras {
            quality: vec![crate::quality::Deviation {
                what: "reads/edit",
                now: 2.0,
                usual: 6.1,
            }],
            ..Extras::default()
        };
        let out = render_cfg(&st, &u, &x, &all_on());
        assert!(out.contains("⚠ reads/edit 2.0 · your usual 6.1"), "{out}");
        let none = render_cfg(&st, &u, &Extras::default(), &all_on());
        assert!(!none.contains("your usual"), "{none}");
        let hid = render_cfg(&st, &u, &x, &Config::default());
        assert!(!hid.contains("your usual"), "{hid}");
    }

    fn hiding(ids: &[&str]) -> Config {
        Config {
            hide_panel: ids.iter().map(|s| s.to_string()).collect(),
            ..Config::default()
        }
    }

    #[test]
    fn statusline_hide_leaves_the_panel_alone() {
        let (st, u) = multi();
        let cfg = Config {
            hide: vec!["agents".into(), "tasks".into(), "errors".into()],
            ..Config::default()
        };
        let out = render_cfg(&st, &u, &Extras::default(), &cfg);
        assert!(out.contains("┐agents┌"), "{out}");
        assert!(out.contains("┐errors┌"), "{out}");
        assert!(out.contains("4/7"), "{out}");
    }

    #[test]
    fn boxes_switch_on_and_off() {
        let (st, u) = multi();
        let x = Extras::default();
        let def = render_cfg(&st, &u, &x, &Config::default());
        for t in ["┐agents┌", "┐errors┌", "┐usage┌"] {
            assert!(def.contains(t), "{t} in {def}");
        }
        assert!(
            !def.contains("┐session┌") && def.contains("cost $2.69"),
            "{def}"
        );
        let out = render_cfg(&st, &u, &x, &hiding(&["agents", "usage"]));
        assert!(
            !out.contains("┐agents┌") && !out.contains("┐usage┌"),
            "{out}"
        );
        assert!(out.contains("┐errors┌"), "{out}");
        let all = render_cfg(&st, &u, &x, &all_on());
        assert!(all.contains("┐session┌"), "{all}");
        assert!(
            !all.contains("cost $2.69"),
            "the totals aren't said twice: {all}"
        );
        // One column's worth of boxes takes the whole width.
        let cfg = hiding(&["agents", "calls"]);
        let wide = lines(
            &st,
            &u,
            &x,
            &cfg,
            View::default(),
            NOW,
            "12:41",
            120,
            40,
            false,
        );
        assert!(wide.iter().all(|l| l.width() == 120), "{}", to_plain(&wide));
        assert!(!to_plain(&wide).contains("││"));
    }

    #[test]
    fn hide_tasks_drops_the_checklist_bar() {
        let (mut st, u) = multi();
        let x = Extras::default();
        assert!(render_cfg(&st, &u, &x, &Config::default()).contains("4/7"));
        let out = render_cfg(&st, &u, &x, &hiding(&["tasks"]));
        assert!(
            !out.contains("4/7") && !out.contains("token refresh"),
            "{out}"
        );
        st.tasks.clear();
        let x = Extras {
            plan: Some(crate::state::PlanFile {
                name: "plan.md".into(),
                done: 2,
                total: 5,
            }),
            ..Extras::default()
        };
        assert!(render_cfg(&st, &u, &x, &Config::default()).contains("2/5"));
        assert!(!render_cfg(&st, &u, &x, &hiding(&["tasks"])).contains("plan.md"));
    }

    #[test]
    fn features_on_by_default() {
        assert!(Config::default().hide.is_empty());
        assert!(Config::default().hide_panel.is_empty());
        assert!(Config::default().show_panel.is_empty());
    }

    #[test]
    fn no_plan_row_without_tasks() {
        let (mut st, u) = multi();
        st.tasks.clear();
        let out = render(&st, &u, View::default(), 70, 60);
        let head: Vec<_> = out.lines().take(3).collect();
        assert!(head[1].contains("auth refactor"), "{out}");
        assert!(head[2].starts_with('╰') && !out.contains("0/0"), "{out}");
    }

    #[test]
    fn cheap_mistakes_drop_the_time() {
        let (mut st, u) = multi();
        st.errors[0].retries = 1;
        st.errors.iter_mut().for_each(|e| e.time_ms = 0);
        st.errors[0].time_ms = 400;
        st.reread = 1;
        let all = View {
            expand_errors: true,
            ..View::default()
        };
        let out = render(&st, &u, all, 70, 60);
        assert!(!out.contains("on failed calls"), "{out}");
        assert!(out.contains("1 file read twice"), "{out}");
    }

    fn cache_row(c: Option<crate::usage::CacheState>) -> String {
        use crate::tokens::{Ledger, TokenCache};
        let (st, mut u) = multi();
        u.cache = c;
        u.cost_usd = None; // no savings to show
        let x = Extras {
            tokens: Some(TokenCache {
                main: Ledger {
                    input: 1,
                    cache_read: 99,
                    output: 5,
                    ..Default::default()
                },
                ..Default::default()
            }),
            ..Default::default()
        };
        let out = render_all(&st, &u, &x, 90, 60);
        let row = out.lines().find(|l| l.contains("cache    ")).unwrap();
        row.trim_end_matches('│').trim_end().to_string()
    }

    #[test]
    fn cache_suffix() {
        use crate::usage::CacheState;
        let s = NOW / 1000;
        let warm = |exp: u64| CacheState {
            warm: true,
            observed: true,
            expires_at: Some(exp),
            ..Default::default()
        };
        assert!(cache_row(Some(warm(s + 4 * 60 + 10))).ends_with("% hit · cold in 4m"));
        assert!(cache_row(Some(warm(s + 20 * 60))).ends_with("% hit"));
        let cold = CacheState {
            observed: true,
            ..Default::default()
        };
        assert!(cache_row(Some(cold)).ends_with("% hit · cold"));
        let miss = CacheState {
            warm: true,
            last_miss_at: Some(s - 120),
            last_miss: Some("ttl_expired_1h".into()),
            ..Default::default()
        };
        assert!(cache_row(Some(miss)).ends_with("% hit · last miss: ttl_expired_1h"));
        assert!(cache_row(None).ends_with("% hit"));
        let huge = CacheState {
            last_miss_at: Some(u64::MAX),
            last_miss: Some("x".into()),
            ..warm(u64::MAX)
        };
        cache_row(Some(huge)); // a garbage usage.json must not panic
    }

    #[test]
    fn agent_rows_line_up_and_a_adds_models() {
        use crate::tokens::{Ledger, TokenCache};
        let (mut st, u) = multi();
        st.agents[1].kind = "general-purpose".into();
        let led = |m: &str| Ledger {
            output: 1_000,
            last_model: Some(m.into()),
            ..Default::default()
        };
        let x = Extras {
            tokens: Some(TokenCache {
                main: led("claude-opus-5-5-20261001"),
                agents: [(st.agents[1].id.clone(), led("claude-haiku-5-5"))].into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let row = |out: &str, k: &str| out.lines().find(|l| l.contains(k)).unwrap().to_string();
        let out = render_ex(&st, &u, &x, View::default());
        let (main, sub) = (row(&out, " main "), row(&out, "general-pur… "));
        let at = |l: &str, k: &str| l[..l.find(k).unwrap()].width();
        assert_eq!(
            at(&main, "cargo test"),
            at(&sub, "grep refresh_token"),
            "{out}"
        );
        assert!(
            main.ends_with(" 8s │") && sub.ends_with(" 1m12s │"),
            "{out}"
        );
        assert!(!out.contains("haiku"), "{out}");
        assert!(
            row(&out, "Plan").contains("quiet  reading big.log"),
            "{out}"
        );
        let all = View {
            expand_agents: true,
            ..View::default()
        };
        let out = render_ex(&st, &u, &x, all);
        assert!(
            row(&out, " main ").ends_with("opus-5-5  1.0k  8s │"),
            "{out}"
        );
        assert!(
            row(&out, "general-pur").ends_with("haiku-5-5  1.0k  1m12s │"),
            "{out}"
        );
    }

    #[test]
    fn compaction_forecast_in_usage() {
        let (st, u) = multi();
        let at = |n| {
            let x = Extras {
                compacts_in: Some(n),
                ..Default::default()
            };
            render_all(&st, &u, &x, 70, 60)
        };
        assert!(at(4).contains("│ ▲ compacts in ~4 turns "), "{}", at(4));
        assert!(
            at(4).contains("context  compacts at ~167k (84%)"),
            "{}",
            at(4)
        );
        assert!(!at(11).contains("compacts in"), "{}", at(11));
    }

    #[test]
    fn usage_measures_against_the_auto_compact_window() {
        let (mut st, _) = multi();
        let mut u = crate::usage::from_value(&serde_json::json!({
            "context_window": {"total_input_tokens": 159_950,
                "context_window_size": 1_000_000, "used_percentage": 40}}));
        let show = |st: &State, u: &Usage| render_all(st, u, &Extras::default(), 70, 60);
        let out = show(&st, &u);
        assert!(out.contains("40%  159k/400k"), "{out}");
        assert!(out.contains("context  compacts at ~367k (92%)"), "{out}");
        u.compact_off = true;
        assert!(show(&st, &u).contains("context  auto-compact off"));
        st.agents[0].compacting = Some(NOW - 5_000);
        let out = show(&st, &u);
        assert!(out.contains("│ ⟲ compacting now"), "{out}");
    }

    #[test]
    fn hides_instant_and_old_finished_agents() {
        use crate::state::Agent;
        let (mut st, u) = multi();
        let done = |id: &str, calls: u32, started: u64, ended: u64| Agent {
            id: id.into(),
            kind: id.into(),
            calls,
            started,
            last_t: ended,
            ended_t: Some(ended),
            done: true,
            result: Some(format!("{id} result")),
            ..Default::default()
        };
        st.agents.retain(|a| a.id == "main");
        st.agents.push(done("instant", 0, NOW - 5_000, NOW - 5_000));
        st.agents
            .push(done("oldone", 9, NOW - 30 * 60_000, NOW - 20 * 60_000));
        st.agents
            .push(done("recent", 4, NOW - 90_000, NOW - 60_000));
        let out = render(&st, &u, View::default(), 70, 60);
        assert!(out.contains("recent result"), "{out}");
        assert!(!out.contains("instant result"), "{out}");
        assert!(!out.contains("oldone result"), "{out}");
        assert!(out.contains("✓ 2 more done"), "{out}");
        let all = View {
            expand_agents: true,
            ..View::default()
        };
        let out = render(&st, &u, all, 70, 60);
        assert!(
            out.contains("✓ oldone") && out.contains("✓ helpers"),
            "{out}"
        );
    }

    fn long_list() -> (State, Usage, Extras) {
        use crate::state::Agent;
        use crate::tokens::{Ledger, TokenCache};
        let (mut st, u) = multi();
        st.agents.retain(|a| a.id == "main");
        let mut led = std::collections::BTreeMap::new();
        let mut add =
            |st: &mut State, id: String, kind: &str, calls: u32, model: Option<&str>, i: u64| {
                let ended = NOW - 60_000 - i * 1_000;
                st.agents.push(Agent {
                    id: id.clone(),
                    kind: kind.into(),
                    calls,
                    started: ended - if calls > 0 { 30_000 } else { 100 },
                    last_t: ended,
                    ended_t: Some(ended),
                    done: true,
                    ..Default::default()
                });
                if let Some(m) = model {
                    led.insert(
                        id,
                        Ledger {
                            output: 1000,
                            last_model: Some(m.into()),
                            ..Default::default()
                        },
                    );
                }
            };
        for i in 0..2 {
            add(
                &mut st,
                format!("o{i}"),
                "general-purpose",
                3,
                Some("claude-opus-5-5"),
                i,
            );
        }
        for i in 0..30 {
            add(
                &mut st,
                format!("s{i}"),
                "general-purpose",
                3,
                Some("claude-sonnet-5-5"),
                10 + i,
            );
        }
        for i in 0..3 {
            add(&mut st, format!("h{i}"), "agent", 0, None, 50 + i);
        }
        st.agents.push(Agent {
            id: "run".into(),
            kind: "runner".into(),
            calls: 1,
            started: NOW - 5_000,
            last_t: NOW - 1_000,
            ..Default::default()
        });
        let x = Extras {
            tokens: Some(TokenCache {
                agents: led,
                ..Default::default()
            }),
            ..Default::default()
        };
        (st, u, x)
    }

    fn render_ex(st: &State, u: &Usage, x: &Extras, view: View) -> String {
        to_plain(&lines(
            st,
            u,
            x,
            &Config::default(),
            view,
            NOW,
            "12:41",
            90,
            80,
            false,
        ))
    }

    #[test]
    fn long_list_default_folds_with_summary() {
        let (st, u, x) = long_list();
        let out = render_ex(&st, &u, &x, View::default());
        assert!(out.contains("runner"), "{out}");
        assert!(out.contains("✓ 32 more done"), "{out}");
    }

    #[test]
    fn long_list_expanded_groups() {
        let (st, u, x) = long_list();
        let v = View {
            expand_agents: true,
            ..View::default()
        };
        let out = render_ex(&st, &u, &x, v);
        let row = |k: &str| out.lines().find(|l| l.contains(k)).unwrap_or("");
        assert!(
            row("✓ general-purpose  ×30").contains("sonnet-5-5  30k"),
            "{out}"
        );
        assert!(
            row("✓ general-purpose  ×2").contains("opus-5-5  2.0k"),
            "{out}"
        );
        assert!(out.contains("✓ helpers  ×3"), "{out}");
        assert!(out.contains("runner"), "{out}");
        assert_eq!(out.matches('✓').count(), 3, "{out}");
    }

    #[test]
    fn two_done_agents_show_without_fold() {
        let (mut st, u, x) = long_list();
        st.agents
            .retain(|a| a.id == "main" || a.id == "o0" || a.id == "o1");
        let out = render_ex(&st, &u, &x, View::default());
        assert!(!out.contains("more done"), "{out}");
        assert_eq!(out.matches("general-pur").count(), 2, "{out}");
    }

    #[test]
    fn conflict_under_header() {
        let (st, u) = multi();
        let x = Extras {
            conflicts: vec![crate::conflicts::Conflict {
                path: "/x/a.rs".into(),
                other: "tankobon #bbbb".into(),
            }],
            ..Default::default()
        };
        let out = to_plain(&lines(
            &st,
            &u,
            &x,
            &Config::default(),
            View::default(),
            NOW,
            "12:41",
            70,
            60,
            false,
        ));
        assert_eq!(
            out.lines().nth(2).unwrap_or(""),
            format!("│ {:<66} │", "⚠ a.rs also in tankobon #bbbb"),
            "{out}"
        );
    }

    #[test]
    fn recap_view_replaces_sections() {
        let (st, u) = multi();
        let x = Extras {
            recap: Some(sample_recap()),
            ..Default::default()
        };
        let view = View {
            recap: true,
            ..View::default()
        };
        let out = to_plain(&lines(
            &st,
            &u,
            &x,
            &Config::default(),
            view,
            NOW,
            "12:41",
            40,
            30,
            false,
        ));
        for l in out.lines() {
            assert!(l.width() <= 40, "{l}");
        }
        assert!(out.contains("╭─┐recap┌─┐since start┌"), "{out}");
        assert!(out.contains("│ ✓ scaffold"), "{out}");
        assert!(out.contains("├─┐errors┌"), "{out}");
        assert!(!out.contains("┐agents┌"), "{out}");
        insta::assert_snapshot!("recap_view", out);
        // Recap toggled on before it's built: the normal sections stay.
        let out = to_plain(&lines(
            &st,
            &u,
            &Extras::default(),
            &Config::default(),
            view,
            NOW,
            "12:41",
            40,
            30,
            false,
        ));
        assert!(out.contains("┐agents┌"), "{out}");
    }

    fn sample_recap() -> crate::recap::Recap {
        crate::recap::Recap {
            dir: "/x/proj".into(),
            title: Some("auth refactor".into()),
            since: "start".into(),
            events: 40,
            verdict: "✓ DONE".into(),
            done: vec!["scaffold".into(), "build".into()],
            open: vec!["write docs".into()],
            errors_hit: 1,
            fixed: vec![("cargo test".into(), "main".into())],
            tests: Some((
                Some(crate::state::TestRun {
                    t: 1,
                    pass: 58,
                    fail: 0,
                    ..Default::default()
                }),
                crate::state::TestRun {
                    t: 2,
                    pass: 71,
                    fail: 0,
                    ..Default::default()
                },
            )),
            files: vec![("src/a.rs".into(), 2), ("tests/a.rs".into(), 1)],
            groups: vec![crate::recap::Group {
                cause: "“fix the token refresh”".into(),
                files: vec![
                    crate::recap::Changed {
                        path: "src/a.rs".into(),
                        edits: 2,
                        added: 30,
                        removed: 4,
                        look: None,
                    },
                    crate::recap::Changed {
                        path: "tests/a.rs".into(),
                        edits: 1,
                        added: 12,
                        removed: 0,
                        look: Some("test"),
                    },
                ],
            }],
            commits: vec!["abc1234 feat: retry the token refresh".into()],
            wall_ms: 21 * 60_000,
            cost: Some(2.69),
            lines: Some((156, 23)),
            models: vec!["opus-5-5 (main)".into(), "haiku-5-5 (2 agents)".into()],
            failed_calls: 1,
            failed_ms: 2_000,
            ..Default::default()
        }
    }

    #[test]
    fn recap_box() {
        let r = sample_recap();
        let out = recap_lines(&r, 60, false, false);
        for l in &out {
            assert!(l.width() <= 60, "{:?}", to_plain(std::slice::from_ref(l)));
        }
        let text = to_plain(&out);
        insta::assert_snapshot!("recap_box", text);
        let narrow = to_plain(&recap_lines(&r, 30, false, false));
        assert!(narrow.lines().all(|l| l.width() <= 30), "{narrow}");
        let asc = to_plain(&recap_lines(&r, 60, false, true));
        assert!(asc.starts_with("+-|ARI recap|"), "{asc}");
    }

    #[test]
    fn ascii_keeps_layout() {
        let (st, u) = multi();
        let uni = lines(
            &st,
            &u,
            &Extras::default(),
            &Config::default(),
            View::default(),
            NOW,
            "12:41",
            50,
            40,
            false,
        );
        let cfg = Config {
            ascii: true,
            ..Config::default()
        };
        let asc = lines(
            &st,
            &u,
            &Extras::default(),
            &cfg,
            View::default(),
            NOW,
            "12:41",
            50,
            40,
            false,
        );
        assert_eq!(uni.len(), asc.len());
        for (a, b) in uni.iter().zip(&asc) {
            assert_eq!(a.width(), b.width());
        }
        let text = to_plain(&asc);
        assert!(text.starts_with("+-|ARI|-"), "{text}");
        insta::assert_snapshot!("ascii", text);
    }

    #[test]
    fn two_columns_when_wide() {
        let (st, u) = multi();
        let at = |w: u16, ascii: bool| {
            let cfg = Config {
                ascii,
                ..Config::default()
            };
            lines(
                &st,
                &u,
                &Extras::default(),
                &cfg,
                View::default(),
                NOW,
                "12:41",
                w,
                40,
                false,
            )
        };
        let wide = at(140, false);
        for l in &wide {
            assert_eq!(l.width(), 140, "{:?}", to_plain(std::slice::from_ref(l)));
        }
        let text = to_plain(&wide);
        assert!(
            text.lines()
                .any(|l| l.contains("┐agents┌") && l.contains("┐usage┌")),
            "{text}"
        );
        let asc = at(140, true);
        assert_eq!(asc.len(), wide.len());
        for l in &asc {
            assert_eq!(l.width(), 140);
        }
        let narrow = to_plain(&at(99, false));
        assert!(
            !narrow
                .lines()
                .any(|l| l.contains("┐agents┌") && l.contains("┐usage┌")),
            "{narrow}"
        );
        insta::assert_snapshot!("wide_140", text);
    }

    #[test]
    fn short_wide_collapses_per_column() {
        let (st, u) = multi();
        let out = render(&st, &u, View::default(), 140, 12);
        assert!(out.lines().count() <= 12, "{out}");
    }

    #[test]
    fn project_and_session_title_in_header() {
        let (st, mut u) = multi();
        u.dir = Some("/x/tankobon/".into());
        u.session_name = Some("next milestone".into());
        let out = render(&st, &u, View::default(), 50, 40);
        let first: Vec<&str> = out.lines().take(2).collect();
        assert!(first[0].starts_with("╭─┐ARI┌─┐/x/tankobon┌─"), "{out}");
        assert!(first[1].contains("● ON TRACK  next milestone"), "{out}");
        render(&st, &u, View::default(), 20, 10);
    }

    #[test]
    fn helpers() {
        assert_eq!(
            (dur(5_000), dur(594_000), dur(3_900_000)),
            ("5s".into(), "9m54s".into(), "1h05m".into())
        );
        let e = |sig: &str| ErrorRec {
            sig: sig.into(),
            ..Default::default()
        };
        assert_eq!(sig_words(&e("Bash:cargo build")), "cargo build");
        assert_eq!(sig_words(&e("Edit:/a/b/main.rs")), "edit main.rs");
        assert_eq!(sig_words(&e("StopFailure:rate_limit")), "api rate_limit");
        assert_eq!(sig_words(&e("WebFetch")), "webfetch");
        assert_eq!(local_hhmm(NOW).len(), 5);
        let d = local_date(1_793_901_768_682);
        assert_eq!(
            (d.len(), &d[4..5], &d[10..11], &d[13..14]),
            (16, "-", " ", ":")
        );
        assert_eq!(utc_date(1_793_901_768_682), "2026-11-05 18:02");
        assert_eq!(utc_date(951_782_400_000), "2000-02-29 00:00");
        let home = std::env::var("HOME").unwrap();
        assert_eq!(tilde(&format!("{home}/ari/")), "~/ari");
        assert_eq!(tilde(&format!("{home}x/ari")), format!("{home}x/ari"));
    }
}
