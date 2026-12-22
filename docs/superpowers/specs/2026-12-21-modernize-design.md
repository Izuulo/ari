# ARI 0.5 design: auto-compact window, full toggles, current Claude Code and Codex

## Intent

ARI's last feature work was in early November 2026 (0.4.7). Since then Claude Code changed what its context percentage means, added payload fields and hooks ARI ignores, and Codex moved on too. The owner wants the project brought up to date: a context meter that knows about auto-compact and never reads over 100%, a switch for everything in the status bar, and the new things Claude Code and Codex offer.

Three parts, each its own plan and pull request, in this order. 0.5.0 is all three.

## What was measured (2026-12-21, Claude Code 2.1.354, the owner's logs)

- Since 2.1.336 `context_window.used_percentage` is relative to the **auto-compact window**; `context_window_size` is still the model's full window (1M).
- Deriving the window from `total_input_tokens` ÷ `used_percentage` gives 400k for 69 sessions, 1M for 3, and nothing for 20 that had no reading yet. The three weren't 1M windows: a resumed or forked session reports a percent of the full window until its first reply (one went from 23% to 9% with the same tokens). `prompt_cache` is missing in exactly that state.
- The docs put compaction at about 367k on a 400k window and 967k on 1M: a reserve of about 33k. Logged drops start at 89–92%.
- The largest subagent contexts are 367–371k, so subagents compact at the same point.
- A session with no statusline payload falls back to a 200k window: its main works out to 123% and its subagents to as much as 141%.
- `ari hub --all` and every subagent divide by the full 1M: a session at 40% works out to 16%.

---

## Part 1: context and auto-compact

### Behaviour

- One window everywhere: status bar, panel, hub, zoom, `--all`, `at start` and the forecast all measure against the auto-compact window.
- Panel tail and zoom read `160k/400k`, with `compacts at ~367k (92%)` under them.
- While a compaction runs (`PreCompact` seen, no `PostCompact` or later main activity yet) the ctx segment reads `ctx ⟲ compacting`.
- Context meters and percentages stop at 100%. Rate and spend limits may really pass 100%, so those keep their number and only their bar is capped.
- Auto-compact off: the full window is used, there is no forecast, and the panel says `auto-compact off`.

### Finding the window

New `src/window.rs`, pure functions, no state on disk. First match wins:

1. **From the payload:** the range of windows that would round to the reported percentage, `used·100/(pct±0.5)`. If the model's full size is in the range, that is the window. This also covers Claude Code before 2.1.336. Otherwise it is the roundest number in the range (steps of 100k, 50k, 25k, 10k, 5k, 1k).
   Before a resumed session's first reply (full size fits, no `prompt_cache`, 2.1.336 or later) the reading is dropped, and the percentage is worked out from rule 2.
2. **By model, when there is no reading:** 400k for models with a native 1M window (Fable, Opus 4.7 and later, Sonnet 5 and later, Haiku 5.5), else 200k; never above the reported full size.
3. **Correction:** if the tokens in use exceed the result, use the full size, or 1M when that is unknown.

Subagents use the session's window when their model has the same full size, else rule 2 for their own model.

Rejected: reading Claude Code's settings for the window. It has at least five sources (env, flag, per-model, top-level, managed) and an `auto` value that isn't written anywhere; the payload already holds the answer.

"Off" is the one thing the payload can't show. Only when the window equals the full size does ARI check `DISABLE_AUTO_COMPACT`, `DISABLE_COMPACT` and `autoCompactEnabled` (project-local, project, then user settings).

### When it compacts

- Claude Code: `window − 33k`. Codex: 90% of the model's window.
- New key `thresholds.compact_at = "auto"`, or a percentage from 50 to 100.
- The old `compact_pct` is written into every config the settings screen ever saved, so a leftover `90` means "never chosen" and becomes `auto`. Any other value carries over. The old key goes away on the next save.

### Tests

Window table tests built from the measured cases (400k, 1M, custom 380k and 700k, pct 0 or null, pre-2.1.336), a `usage` with no size and 246k tokens, hub `--all` agreeing with the panel for one session, the config carry-over, and the compacting state clearing.

---

## Part 2: switches and settings

### Every status bar item has a switch

One table in `config.rs` holds id, label and default. The settings screen, `problems()`, the README list and the renderer read from it.

| Group | Ids |
|---|---|
| Have a switch today | `conflicts now tasks agents errors tests ctx 5h 7d cost tokens` |
| New switches, on by default | `verdict redo test_changes` |
| Small extras, on by default | `resets` (↺ countdowns), `week_warning` (▲Thu 14:00), `compact_forecast` (~4t), `stuck_tokens` |
| New items, off by default (part 3) | `model effort fast thinking mode folder branch pr lines time cache spend` |

- `hide` keeps its meaning and gains the new ids. A new `show = []` lists the off-by-default items that are on. Existing configs keep working and nobody's row changes on upgrade.
- An extra disappears with its parent item.
- With everything off ARI prints no row at all, only the chained statusline.
- Rejected: one ordered `segments = [...]` list. It would also allow reordering, but needs every config migrated and freezes out items added later. It can come later.

### Settings screen

- STATUS BAR splits into three headed groups: items, extras, more items.
- `⏎` on a text row opens a one-line editor (type, paste, `←→`, Home/End, `⏎` save, `esc` cancel). A bad value is refused with the reason, and nothing is saved.
- New rows: ntfy URL, each chained command (saving it empty removes it), "add command", chain timeout, and prices per model (input, cache read) for models in `[prices]` or seen in the current session.
- `compact at` steps `auto`, 50% … 100%.
- A long command shows its start and scrolls while editing. The chain is only ever changed by an explicit save.

### Tests

Each id really adds and removes its text; every table id has a settings row; everything off gives no row; the text editor's keys; a refused URL leaves the file untouched; old configs parse the same.

---

## Part 3: current Claude Code and Codex

### New status bar items

They sit at the end of the row, so they are the first to drop when it is narrow.

| Id | Shows | Source |
|---|---|---|
| `model` `effort` `fast` `thinking` | `Opus 5.6` · `xhigh` · `fast` · `thinking` | statusline payload |
| `mode` | `plan`, `auto`, `accept edits`, `bypass` | hooks (already kept) |
| `folder` | `~/ari`, following `cd` | `workspace.current_dir` |
| `branch` | `⎇ main` | `.git/HEAD` read directly, no git process |
| `pr` `lines` `time` | `PR #64 approved` · `+156 −23` · `1h32m` | payload |
| `cache` | `cache 97%` | `prompt_cache.hit_ratio` |
| `spend` | `spend 62%`, with dollars when sent | `rate_limits.spend_limit` |

The panel's usage section also gets the spend limit, on whenever Claude Code sends one.

### Claude Code hooks

| Hook | Used for |
|---|---|
| `Interrupt` | the turn is over at once, so an interrupted session doesn't sit at ON TRACK |
| `PermissionDenied` | what auto mode blocked: a count in the session section, a line in the timeline |
| `PostModelSwitch` | a `model → …` line in the timeline |
| `TeammateIdle` | an idle teammate shows as idle, not running or stale |

- `CwdChanged` is left out: the payload's `current_dir` already gives the folder.
- `agent_needs_input` notifications count as NEEDS YOU.
- Workflow agents keep their transcripts under `subagents/workflows/<run>/`, where ARI doesn't look; their tokens and context get counted.
- Before release, check that an older Claude Code accepts a plugin that registers events it doesn't know. If one refuses, `ari setup` says which version is needed.

### Codex (read from the 0.179.0 source)

- Add the `Interrupt` hook. Codex ties approval to the hook file's contents, so `ari setup` and the changelog say to run `/hooks` once more.
- Tell the 5h and 7d limits apart by `window_minutes`, not by position.
- Compute the context percentage the way Codex does (12k baseline removed), so ARI and Codex agree.
- Compaction at 90% of the model's window.
- Refresh `fixtures/codex` to the 0.179.0 hook and log shapes.
- Codex isn't installed on the owner's machine, so this part is tested against its source and sample data, not a live session. The README says so.

### Tests

Fixture payloads per new field and hook, an interrupted turn going to IDLE, a workflow agent's tokens counted, Codex limits in swapped positions.

---

## Non-goals

- Other agents (Gemini CLI, Copilot CLI, OpenCode, Cursor). The owner chose Claude Code plus a Codex refresh.
- Reordering status bar items.
- Any change to DeepSeek Harness support.
- Editing the owner's own `~/.claude/statusline.sh`, which adds the folder today. The `folder` item can replace it when they choose.

## Limits that stay

- Hooks stay silent and exit 0. The statusline stays within its 3–6 ms (`scripts/bench-statusline.sh` before and after each part).
- No tokens are spent and nothing leaves the machine except through `notify.ntfy`.
- An unset key means today's look, apart from the corrected context numbers.

## Docs and release

Each part updates README, CHANGELOG and DECISIONS (D33 onward). 0.5.0 is tagged and published only when the owner says so.
