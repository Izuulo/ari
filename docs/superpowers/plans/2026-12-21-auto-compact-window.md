# Auto-Compact Window Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Every context number in ARI is measured against the window the session really compacts at, never reads over 100%, and says where and when compaction happens.

**Architecture:** A new pure module `src/window.rs` turns a payload reading (tokens, percent, full size) or a model name into the auto-compact window and its trigger point. `Usage` carries the derived window; the panel, hub, zoom and `--all` ask `window` instead of dividing by `ctx_size`. The reducer stops crediting subagent compactions to main and remembers, per agent, that a compaction is running.

**Tech Stack:** Rust 2024, serde, toml, ratatui 0.30, insta. No new crates.

**Spec:** `docs/superpowers/specs/2026-12-21-modernize-design.md`, part 1.

## Global Constraints

- Constants: reserve `33_000` tokens; tuned window `400_000`; small window `200_000`; Codex compacts at 90% of the model's window and reports 95% of it, so at 90/95 of what it reports.
- A percentage under 5 is too coarse to derive a window from; fall back to the model.
- Copy, verbatim: `compacts at ~367k (92%)`; within 10 turns `compacts in ~4 turns · at ~367k (92%)`; `auto-compact off`; status bar `ctx ⟲ compacting`; panel `⟲ compacting now`; hub agent state `⟲ compacting`.
- Config key `thresholds.compact_at = "auto"` or 50 to 100. A leftover `compact_pct = 90` means `auto`; any other value carries over; the old key is not written again.
- Hooks stay silent; the statusline reads Claude Code's settings files only when the window equals the model's full size.
- CI: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`. Snapshots: `INSTA_UPDATE=always cargo test`, then review every `.snap` diff.

## Review Focus

1. **Payloads from before 2.1.336**, where the percent is of the full window: the full size is in the range, so it must win over a round number.
2. **`PreCompact` from a subagent** (32 of 61 in the owner's logs): must not mark main compacted, open a redo window or skip a forecast turn.
3. **`PreCompact` long before the drop** (up to 25 minutes, while main keeps working): "compacting" clears on any later event of that agent, and `compacted_at` moves to `PostCompact`.
4. **No statusline payload** (246k tokens, no size): 400k or 1M, never 200k.
5. **Configs saved by the settings screen** all carry `compact_pct = 90`.

---

### Task 1: `src/window.rs`

**Files:** Create `src/window.rs`; modify `src/lib.rs`.

**Produces:**
- `pub fn from_reading(used: u64, pct: f64, full: Option<u64>) -> Option<u64>`
- `pub fn guess(model: Option<&str>, full: Option<u64>, used: u64) -> u64`
- `pub fn trigger(at: CompactAt, app: App, window: u64) -> u64` (tokens)
- `pub fn auto_compact_off(project: Option<&Path>) -> bool`

- [x] **Step 1: Failing tests** in `window.rs`:
  - `from_reading`: `(159_950, 40, 1M) → 400k`; `(273_393, 27, 1M) → 1M`; `(93_128, 9, 1M) → 1M`; `(142_000, 71, 200k) → 200k`; `(152_000, 40, 1M) → 380k`; `(63_000, 9, 1M) → 700k`; `None` for pct 0, pct 3 and used 0.
  - `guess`: `claude-opus-5-6`, `Opus 5.6`, `claude-sonnet-5-5-20260901`, `claude-haiku-5-5`, `claude-fable-5-2`, `claude-opus-4-7` → 400k; `claude-haiku-4-5-20251001`, `claude-sonnet-4-6`, `claude-3-5-sonnet-20241022`, none → 200k; no model with 246,448 used → 400k; 450k used → 1M; full 200k caps a 5.x model at 200k; full 1M with no model → 400k.
  - `trigger`: Claude auto 400k → 367k, 1M → 967k, 200k → 167k; `Pct(80)` of 400k → 320k; Codex auto 258,400 → 244,800.
  - `off_in(files)`: the first file that says decides; `env.DISABLE_AUTO_COMPACT = "1"` counts; nothing said → on.
- [x] **Step 2:** `cargo test window::` fails to compile.
- [x] **Step 3:** Implement. The roundest number in the range is found by rounding `used·100/pct` to 100k, 50k, 25k, 10k, 5k, 1k and taking the first inside.
- [x] **Step 4:** `cargo test window::` passes.
- [x] **Step 5:** Commit `feat(window): derive the auto-compact window from the payload`.

### Task 2: `compact_at` in config and settings

**Files:** Modify `src/config.rs`, `src/settings.rs`, `src/burn.rs`.

**Produces:** `config::CompactAt { Auto, Pct(u8) }`; `Thresholds.compact_at`; settings key `compact_at`; `burn::forecast(dir, st, at_pct: Option<f64>)`.

- [x] **Step 1: Failing tests:** `compact_pct = 90` → `Auto`; `compact_pct = 75` → `Pct(75)`; `compact_at` beats `compact_pct`; `compact_at = "auto"` and `= 85` parse; the saved text has `compact_at` and no `compact_pct`. Settings: forward from `auto` is `50%`, back is `100%`, both ends return to `auto`; a hand-written 30 is not pushed lower.
- [x] **Step 2–4:** Fail, implement through `#[serde(from = "RawThresholds")]`, pass.
- [x] **Step 5:** Commit `feat(config): compact_at = "auto"`.

### Task 3: the reducer

**Files:** Modify `src/state.rs`, `src/hub/agents.rs`, `src/simple/mod.rs`.

**Produces:** `Agent.compacting: Option<u64>`; `CACHE_VERSION` 19.

- [x] **Step 1: Failing tests:** a subagent's `PreCompact` leaves `compacted_at`, `compactions` and `redo` empty and sets only its own `compacting`; main's sets `compacting`; `PostCompact`, main's next tool call and `Stop` each clear it; another agent's event doesn't; `compacted_at` moves to `PostCompact`.
- [x] **Step 2–4:** Fail, implement, pass. Hub state text `⟲ compacting`; the simple views say `making room to think`.
- [x] **Step 5:** Commit `fix(state): a subagent's compaction is not main's`.

### Task 4: one window on every screen

**Files:** Modify `src/usage.rs`, `src/codex.rs`, `src/bar.rs`, `src/panel.rs`, `src/hub/{mod,all,zoom}.rs`, `src/statusline.rs`, `src/watch.rs`, `src/demo.rs`, snapshots.

**Consumes:** Tasks 1 to 3.
**Produces:** `Usage.window: Option<u64>`, `Usage.compact_off: bool`; `window::Session { window, at }` from `window::session(u, x, cfg)`; `window::for_agent(...)`.

- [x] **Step 1: Failing tests:** the payload's window lands in `Usage`; a percent over 100 is capped; `hub::ctx_of` gives 40% for a `--all` lead at 159,950 tokens and 61% for main at 246,448 with no payload; a Haiku 4.5 subagent uses 200k; the bar shows `ctx ⟲ compacting`; the panel tail reads `160k/400k` with the `compacts at` line, the soon form and the off form; zoom says the same.
- [x] **Step 2–4:** Fail, implement, pass; review snapshots (one new line in the usage section).
- [x] **Step 5:** Commit `fix: measure context against the auto-compact window everywhere`.

### Task 5: docs and checks

- [x] README (config block, badges paragraph, hub paragraph), CHANGELOG `Unreleased`, DECISIONS D33.
- [x] `cargo fmt`, clippy, full tests, `scripts/bench-statusline.sh`, and a run against copies of real sessions.
- [x] Commit `docs: auto-compact window`.
