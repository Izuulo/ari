# Status Bar Switches and Settings Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Everything ARI draws in the statusline can be switched off, and every setting can be changed from the settings screen.

**Architecture:** `config::SEGMENTS` becomes the one table of statusline switches (id, label, the item it decorates); the renderer, the settings rows and `problems()` all read it. The settings screen builds its rows from the config, so chained commands and model prices get rows of their own. Text rows open `src/editor.rs`, a one-line editor fed by the event loop.

**Tech Stack:** Rust 2024, ratatui 0.30 (crossterm bracketed paste). No new crates.

**Spec:** `docs/superpowers/specs/2026-12-21-modernize-design.md`, part 2. `show` and the off-by-default items come with part 3.

## Global Constraints

- `hide` keeps its meaning; every config that parses today parses to the same thing.
- New ids: `verdict redo test_changes`; details `resets` (of `5h` and `7d`), `week_warning` (of `7d`), `compact_forecast` (of `ctx`), `stuck_tokens` (of `verdict`).
- With everything hidden ARI prints no row; chained lines are untouched.
- The `--all` list always shows the verdict, whatever the statusline hides.
- A bad value is refused with a reason and nothing is written. The chain changes only on an explicit `⏎`.
- While typing, every key belongs to the editor except Ctrl-C.

## Review Focus

1. **A paste with a newline** must not save half a command and turn the rest into key presses: bracketed paste, newlines become spaces.
2. **`--all` splits the row on ` │ `** and takes the first part as the verdict: a hidden verdict would put the next item there.
3. **Rows that move:** removing chained command 1 shifts the rest; the selection must stay on a row.
4. **A hand edit while typing** wins over the save (existing rule), and a broken file blocks it.
5. **Long commands** (the owner's is 4 KB): the row truncates, the editor scrolls, nothing is cut on save.

---

### Task 1: one table of switches

**Files:** `src/config.rs`, `src/bar.rs`, `src/statusline.rs`, `src/watch.rs`, `src/settings.rs`; tests beside them and in `tests/statusline.rs`.

**Produces:** `config::Segment { id, label, of }`, `config::SEGMENTS`, `Config::shows(&self, id: &str) -> bool`.

- [x] Failing tests: hiding each id removes exactly its text and nothing else; everything hidden renders `""` and prints only the chained lines; the `--all` list keeps its verdict; every table id has a settings row.
- [x] Implement; commit `feat(statusline): a switch for everything in the row`.

### Task 2: the editor

**Files:** create `src/editor.rs`.

**Produces:** `Editor::new(key, label, text)`, `Editor::press(KeyEvent) -> Press { More, Save, Cancel }`, `Editor::paste(&str)`, `Editor::text()`, `Editor::line(width) -> [String; 3]` (before the cursor, under it, after).

- [x] Failing tests: typing, Backspace, Delete, arrows, Home/End, Ctrl-U, paste with a newline, a long value scrolled to the cursor within the width, wide characters.
- [x] Implement; commit `feat(settings): one-line editor`.

### Task 3: text rows in the settings screen

**Files:** `src/settings.rs`, `src/watch.rs`, `src/panel.rs` (`View.typing`), `src/demo.rs`.

**Produces:** `settings::items(cfg, models) -> Vec<Item>` with owned keys; `settings::is_text(key)`; `settings::text(cfg, key)`; `settings::set_text(cfg, key, text) -> Result<(), String>`.

- [x] Failing tests: ntfy accepts a URL and empty, refuses `ftp://x`; a chained command is edited, added, and removed by emptying it; a price parses `5 0.5`, refuses `five`, and empties to nothing; the timeout steps by 100 from 100 to 5000; in `watch`, `⏎` types and saves, `esc` leaves the file alone, a refused value keeps the editor open, `q` types a `q`.
- [x] Implement; review the settings snapshot; commit `feat(settings): edit ntfy, the chain and prices on the screen`.

### Task 4: docs and checks

- [x] README config section, CHANGELOG, DECISIONS D34; fmt, clippy, all tests, bench; a real terminal run.
