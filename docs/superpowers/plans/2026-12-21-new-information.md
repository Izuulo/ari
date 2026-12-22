# New Information Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** ARI shows and reacts to what current Claude Code and Codex send: twelve new statusline items (off by default), the spend limit, four new hooks, workflow agents' tokens, and Codex 0.179.0's numbers.

**Architecture:** New items are rows in `config::SEGMENTS` with `on: false`; `show` in the config turns them on, so the renderer, settings screen and README test pick them up from the same table. New hooks go through the existing `event::normalize` → `State::apply` path. Codex's percentage lives in `Window::pct`, so every screen uses it.

**Tech Stack:** Rust 2024, ratatui 0.30, serde. No new crates.

**Spec:** `docs/superpowers/specs/2026-12-21-modernize-design.md`, part 3.

## Global Constraints

- Nobody's row changes on upgrade: every new item is off until switched on.
- `show = []` lists off-by-default items that are on; `hide` wins over `show`.
- `branch` is read from `.git/HEAD`, never by running git, and only when shown.
- Hooks print nothing and always exit 0. The statusline stays under its benchmark (p95 now 0.71 ms).
- Codex isn't installed here: its parts are tested against its source and samples, and the docs say so.

## Review Focus

1. **`.git` can be a file** (worktrees, submodules), HEAD can be detached, and reftable repos keep a dummy HEAD (`refs/heads/.invalid`).
2. **`thinking` next to `now`**, which already prints `⠋ thinking` between tools: the item reads `thinking on`.
3. **Interrupt with background work or subagents still running:** the turn is over, the agents are not.
4. **Interrupt then Stop, or Stop then Interrupt,** must land in the same state.
5. **The same workflow agent known from hooks and from its log** must be counted once.
6. **An older Claude Code** given hooks it doesn't know: 2.1.354 carries on, but 2.1.250 refuses the whole hooks file (found while building; see D35).

---

### Task 1: the new statusline items and the spend limit

**Files:** `src/config.rs`, `src/usage.rs`, `src/git.rs`, `src/bar.rs`, `src/panel.rs`, `src/settings.rs`, `src/statusline.rs`, `src/watch.rs`, `README.md`.

**Produces:** `Segment.on: bool`; `Config.show: Vec<String>`; `Usage.{cwd, thinking, spend}`; `CacheState.hit`; `git::head(dir: &Path) -> Option<String>`; `Extras.branch`; `panel::{mode_label, pr_label}` shared by the row and the panel.

- [x] Failing tests: nothing new shows by default; each id in `show` adds exactly its text at the end; `hide` wins; `git::head` on a repo, a subfolder, a worktree file, a detached HEAD, a reftable dummy and no repo; the spend limit in the panel.
- [x] Implement; commit `feat(statusline): model, folder, branch, spend and more, off by default`.

### Task 2: hooks

**Files:** `hooks/hooks.json`, `hooks/since-*.json`, `.claude-plugin/plugin.json`, `src/event.rs`, `src/state.rs`, `src/panel.rs`, `src/setup.rs` (Codex list), `README.md`.

- [x] Failing tests: Interrupt ends the turn (IDLE, not ON TRACK) and leaves subagents running, in either order with Stop; a denied call is no longer open and is counted; a model switch and a denial show in the panel; an idle teammate isn't running or stale until it works again.
- [x] Implement; bump `CACHE_VERSION`; commit `feat(hooks): Interrupt, PermissionDenied, PostModelSwitch, TeammateIdle`.

### Task 3: workflow agents' tokens

**Files:** `src/tokens.rs`.

- [x] Failing test: `subagents/workflows/<run>/agent-<id>.jsonl` is counted, once, whether or not hooks named the agent.
- [x] Implement; commit `fix(tokens): count workflow agents`.

### Task 4: Codex 0.179.0

**Files:** `src/codex.rs`, `src/window.rs`, `src/setup.rs`, `fixtures/codex/*`, `README.md`.

- [x] Failing tests: 50k of a 272k window reads 14.6% (12k baseline removed from both); limits in swapped positions; one weekly limit alone in `primary`; the `Interrupt` event registered; the compaction point agrees with the percentage.
- [x] Implement; commit `feat(codex): match 0.179.0`.

### Task 5: docs and checks

- [x] README, CHANGELOG, DECISIONS D35; fmt, clippy, all tests, both benchmarks; a run on copies of real sessions.
