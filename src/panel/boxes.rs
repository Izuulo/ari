//! The boxes the full panel is made of: quiet rounded outlines with titles set into the edge,
//! `╭─┐¹agents┌──────┐a all┌─╮`, coloured meters and the activity graph.

use super::{Ctx, Row, fit, level, row_width};
use crate::config::Config;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;

/// The number keys, as they sit in front of a box's title.
const KEYS: [&str; 9] = ["¹", "²", "³", "⁴", "⁵", "⁶", "⁷", "⁸", "⁹"];

pub(super) fn quiet() -> Style {
    Style::new().fg(Color::DarkGray)
}

/// One box. `left` and `right` are the titles in its top edge, `foot` one in the bottom edge.
#[derive(Default)]
pub(super) struct Pane {
    pub id: &'static str,
    pub left: Vec<Row>,
    pub right: Vec<Row>,
    pub foot: Option<Row>,
    pub rows: Vec<Row>,
    pub edge: Option<Color>,
}

impl Pane {
    /// A box titled with its id, and its number key when `key` is given.
    pub fn new(c: &Ctx, id: &'static str, key: Option<usize>, rows: Vec<Row>) -> Pane {
        let mut title = Vec::new();
        if let Some(k) = key.and_then(|k| KEYS.get(k)) {
            title.push(c.span(*k, Style::new().fg(Color::Cyan)));
        }
        title.push(c.span(id, Style::new().add_modifier(Modifier::BOLD)));
        Pane {
            id,
            left: vec![title],
            rows,
            ..Default::default()
        }
    }

    /// Add `key label` to the right of the top edge.
    pub fn hint(mut self, c: &Ctx, key: &'static str, label: impl Into<String>) -> Pane {
        self.right.push(vec![
            c.span(key, Style::new().fg(Color::Cyan)),
            c.dim(format!(" {}", label.into())),
        ]);
        self
    }

    pub fn height(&self) -> usize {
        self.rows.len() + 2
    }

    /// Exactly `w` columns wide and at least `h` rows tall.
    pub fn draw(self, c: &Ctx, w: usize, h: usize) -> Vec<Row> {
        let edge = c.s(self.edge.map_or(quiet(), |e| Style::new().fg(e)));
        let inner = w.saturating_sub(4);
        let mut out = vec![top(self.left, self.right, w, edge)];
        let blank = h.saturating_sub(self.rows.len() + 2);
        for row in self
            .rows
            .into_iter()
            .chain(std::iter::repeat_n(Vec::new(), blank))
        {
            let row = fit(flat(row), inner);
            let pad = inner.saturating_sub(row_width(&row));
            let mut spans = vec![Span::styled("│ ", edge)];
            spans.extend(row);
            spans.push(Span::raw(" ".repeat(pad)));
            spans.push(Span::styled(" │", edge));
            out.push(spans);
        }
        out.push(bottom(self.foot, w, edge));
        out
    }
}

/// `╭─┐left┌─┐left┌────┐right┌─┐right┌─╮`. Short of room, the right titles go first, from the
/// left; then the last left title is cut.
pub(super) fn top(mut left: Vec<Row>, mut right: Vec<Row>, w: usize, edge: Style) -> Row {
    let wide = |v: &[Row]| v.iter().map(|t| row_width(t) + 3).sum::<usize>();
    while !right.is_empty() && 3 + wide(&left) + wide(&right) > w {
        // The last one on the right (the clock) outlives the left titles after the first.
        if right.len() == 1 && left.len() > 1 {
            let over = 3 + wide(&left) + wide(&right) - w;
            let last = left.pop().unwrap_or_default();
            let room = row_width(&last).saturating_sub(over);
            if room >= 4 {
                left.push(fit(last, room));
            }
            continue;
        }
        right.remove(0);
    }
    while left.len() > 1 && 3 + wide(&left) > w {
        left.pop();
    }
    let fill = w.saturating_sub(3 + wide(&left) + wide(&right));
    let mut out = vec![Span::styled("╭─", edge)];
    let notch = |out: &mut Row, t: Row| {
        out.push(Span::styled("┐", edge));
        out.extend(t);
        out.push(Span::styled("┌─", edge));
    };
    for t in left {
        notch(&mut out, t);
    }
    out.push(Span::styled("─".repeat(fill), edge));
    for t in right {
        notch(&mut out, t);
    }
    out.push(Span::styled("╮", edge));
    fit(out, w)
}

fn bottom(foot: Option<Row>, w: usize, edge: Style) -> Row {
    let foot = foot.filter(|f| row_width(f) + 6 <= w);
    let used = foot.as_ref().map_or(0, |f| row_width(f) + 3);
    let mut out = vec![Span::styled(
        format!("╰{}", "─".repeat(w.saturating_sub(2 + used))),
        edge,
    )];
    if let Some(f) = foot {
        out.push(Span::styled("┘", edge));
        out.extend(f);
        out.push(Span::styled("└─", edge));
    }
    out.push(Span::styled("╯", edge));
    out
}

/// Line breaks and tabs count as a column but draw as none, which would push the edge out of
/// line; a command or message can hold them.
pub(super) fn flat(mut row: Row) -> Row {
    for s in &mut row {
        if s.content.contains(char::is_control) {
            s.content = s.content.replace(char::is_control, " ").into();
        }
    }
    row
}

/// `left` and `right` at the two ends of a row; `left` is cut so `right` always shows.
pub(super) fn ends(c: &Ctx, left: Row, right: Row) -> Row {
    let left = flat(left);
    let rw = row_width(&right);
    if rw == 0 {
        return fit(left, c.inner);
    }
    let mut row = fit(left, c.inner.saturating_sub(rw + 2));
    let pad = c.inner.saturating_sub(row_width(&row) + rw);
    row.push(Span::raw(" ".repeat(pad)));
    row.extend(right);
    row
}

/// `■■■■■····`, `n` cells. Each filled cell takes the colour of its place on the scale, so a
/// long bar runs from green through yellow to red.
pub(super) fn meter(pct: f64, n: usize, cfg: &Config, c: &Ctx) -> Row {
    let full = ((pct.clamp(0.0, 100.0) / 100.0 * n as f64).round() as usize).min(n);
    let mut out: Row = Vec::new();
    for i in 0..full {
        let style = c.s(level((i as f64 + 0.5) * 100.0 / n as f64, cfg));
        match out.last_mut() {
            Some(s) if s.style == style => s.content.to_mut().push('■'),
            _ => out.push(Span::styled("■", style)),
        }
    }
    out.push(c.span("·".repeat(n - full), quiet()));
    out
}

/// `■■■■■····` in one colour: how much of the plan is done.
pub(super) fn progress(done: usize, total: usize, n: usize, c: &Ctx) -> Row {
    let full = (done * n + total / 2) / total.max(1);
    let full = full.min(n);
    vec![
        c.span("■".repeat(full), Style::new().fg(Color::Cyan)),
        c.span("·".repeat(n - full), quiet()),
    ]
}

/// `vals` as a braille area graph `h` rows tall, two values to a cell and newest on the right.
/// Quiet stretches keep a flat line, and the scale never tops out below `floor`.
pub(super) fn graph(vals: &[u32], h: usize, floor: u32) -> Vec<String> {
    const LEFT: [u32; 4] = [0x40, 0x04, 0x02, 0x01];
    const RIGHT: [u32; 4] = [0x80, 0x20, 0x10, 0x08];
    let max = vals.iter().copied().max().unwrap_or(0).max(floor).max(1);
    let dots = (h * 4) as u32;
    let tall = |v: u32| (v * dots).div_ceil(max).clamp(1, dots) as usize;
    (0..h)
        .rev()
        .map(|row| {
            vals.chunks(2)
                .map(|pair| {
                    let mut bits = 0;
                    for (v, col) in pair.iter().zip([LEFT, RIGHT]) {
                        let lit = tall(*v).saturating_sub(row * 4).min(4);
                        bits |= col[..lit].iter().sum::<u32>();
                    }
                    char::from_u32(0x2800 + bits).unwrap_or(' ')
                })
                .map(|c| if c == '\u{2800}' { ' ' } else { c })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel::to_plain;
    use ratatui::text::Line;

    fn c(w: usize) -> Ctx {
        Ctx {
            color: false,
            inner: w - 4,
        }
    }
    fn text(rows: Vec<Row>) -> String {
        to_plain(&rows.into_iter().map(Line::from).collect::<Vec<_>>())
    }
    fn t(s: &str) -> Row {
        vec![Span::raw(s.to_string())]
    }

    #[test]
    fn a_pane_is_exactly_as_wide_as_asked_and_stretches() {
        let c = c(30);
        let p = Pane::new(&c, "agents", Some(0), vec![t("one")]).hint(&c, "a", "all");
        assert_eq!(p.height(), 3);
        assert_eq!(
            text(p.draw(&c, 30, 4)),
            "╭─┐¹agents┌──────────┐a all┌─╮\n\
             │ one                        │\n\
             │                            │\n\
             ╰────────────────────────────╯"
        );
    }

    #[test]
    fn titles_give_way_when_narrow() {
        let at = |w: usize| {
            let row = top(
                vec![t("ARI"), t("~/a/long/folder")],
                vec![t("Opus"), t("12:41")],
                w,
                Style::new(),
            );
            assert_eq!(row_width(&row), w, "{w}");
            text(vec![row])
        };
        assert!(at(60).contains("┐Opus┌─┐12:41┌─╮"));
        let mid = at(36);
        assert!(!mid.contains("Opus") && mid.contains("12:41"), "{mid}");
        let small = at(28);
        assert!(small.contains("~/a/") && small.contains("…┌"), "{small}");
        assert!(small.contains("12:41"), "{small}");
        let tiny = at(18);
        assert!(tiny.contains("ARI") && !tiny.contains('~'), "{tiny}");
        at(12);
    }

    #[test]
    fn ends_keeps_the_right_side() {
        let c = c(20);
        assert_eq!(
            text(vec![ends(&c, t("short"), t("8s"))]),
            "short         8s"
        );
        assert_eq!(
            text(vec![ends(&c, t("a rather long command"), t("8s"))]),
            "a rather lo…  8s"
        );
    }

    #[test]
    fn line_breaks_in_text_keep_the_edge_straight() {
        let c = c(20);
        let row = ends(&c, t("a\nb\tc"), t("8s"));
        assert_eq!(text(vec![row]), "a b c         8s");
        let p = Pane::new(&c, "x", None, vec![t("a\nb")]);
        assert!(text(p.draw(&c, 20, 0)).contains("│ a b              │"));
    }

    #[test]
    fn meters_colour_by_place_on_the_scale() {
        let cfg = Config::default();
        let on = Ctx {
            color: true,
            inner: 40,
        };
        let m = meter(90.0, 10, &cfg, &on);
        let got: Vec<_> = m
            .iter()
            .map(|s| (s.content.to_string(), s.style.fg))
            .collect();
        assert_eq!(
            got,
            [
                ("■■■■■■".into(), Some(Color::Green)),
                ("■■".into(), Some(Color::Yellow)),
                ("■".into(), Some(Color::Red)),
                ("·".into(), Some(Color::DarkGray)),
            ]
        );
        assert_eq!(row_width(&meter(250.0, 10, &cfg, &on)), 10);
        assert_eq!(row_width(&meter(0.0, 0, &cfg, &on)), 0);
        assert_eq!(row_width(&progress(3, 0, 8, &on)), 8);
    }

    #[test]
    fn graph_draws_newest_right_with_a_flat_floor() {
        assert_eq!(graph(&[0, 0, 0, 0], 1, 4), ["⣀⣀"]);
        assert_eq!(graph(&[0, 8], 2, 4), ["⢸", "⣸"]);
        assert_eq!(graph(&[1, 1], 1, 4), ["⣀"], "one call is no spike");
        assert!(graph(&[], 2, 4).iter().all(String::is_empty));
    }
}
