# AGENTS.md — peck

Read this file first, in full, before touching anything. It applies to every
agent session in this repository.

## What peck is

A personal autoclicker for Wayland desktops (Hyprland / Omarchy), written in
Rust with GTK4. One compact 440 px window, three cards, one primary action.
It is a focused personal utility, **not** an automation suite.

## Stack

- Rust (stable), Cargo workspace: `core` / `backend` / `ui`
- GTK4 via `gtk4-rs` — stock widgets only, no custom drawing
- Wayland: Hyprland compositor, Waybar panel
- Config: TOML at `$XDG_CONFIG_HOME/peck/config.toml`

## Scope fence — non-negotiable

peck does NOT get, and will never get:

- click profiles or presets
- scripting, macros, or recorded pointer paths
- recorded/replayed pointer positions — peck clicks wherever the cursor is
- statistics, click counters, charts, session history
- human-like randomization or jitter
- cloud accounts, sync, telemetry, updaters
- AI features of any kind
- a mobile or touch layout

Proposing any of these is an automatic review failure. It is not a
discussion. If you believe a task cannot be completed without one, stop and
report — do not implement it.

**Fast clicking is not a mode.** It is a small interval. Never add a
"Fast click" toggle.

**Click interval and total runtime are separate controls.** This separation
is deliberate and prevents the most likely usability mistake. Never merge,
collapse, or "simplify" them into one field.

## Repo layout

```
core/      domain types, traits, unit conversion — no I/O, no GTK
backend/   pointer emission + global shortcut implementations
ui/        GTK4 widgets, CSS provider, window assembly
assets/    icons (svg), peck.desktop
docs/      ADRs from spike nodes
PLAN.md    the node graph — authoritative build order
DESIGN.md  the visual + behavioural spec — authoritative for all UI
BRIEFS.md  per-node briefs, one per agent session
```

## How work is dispatched

Work is a dependency graph of numbered nodes (`PLAN.md`). One node = one
agent session = one branch = one merge.

- You will be given exactly one node brief. Do that node only.
- Read only the files listed under `INPUTS`.
- Write only the files listed under `OUTPUTS`. Never edit another node's
  files. If you need a change there, stop and report it as a contract change.
- Do not start the next node, even if it looks trivial.
- Do not refactor code you did not write in this session.

## Gate — every node, no exceptions

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
```

Plus the node's own named check from its brief. If the gate is red, the node
is not done. Never commit with a failing gate, and never weaken a lint,
delete a test, or add `#[allow(...)]` to make it pass.

## Conventions

- **No `unwrap()` / `expect()` outside tests.** Return typed errors
  (`thiserror`). A panic in this app can leave a mouse button physically
  pressed.
- **Guaranteed release.** Any code path that presses a button must release it
  on stop, error, panic, SIGINT/SIGTERM, and session end. This is the single
  most important invariant in the project.
- **No new colour values.** All colour, radius, spacing and font tokens live
  in the single CSS provider created by node N8. Need a token? Contract
  change to N8.
- **Monospace numerals** for every timing value and key chord. Sans for
  everything else.
- **Never colour-only.** Every state must be readable in greyscale: label
  text changes, iconography, or position, with colour as reinforcement only.
- **Accessible names** on every icon-only button. Full keyboard reachability,
  visible 2 px focus ring.

## Naming

The binary is `peck`. The wordmark is lowercase in monospace: `peck`. If the
crates.io name is taken, publish as `peck-autoclick` with
`[[bin]] name = "peck"`. Never capitalise it in UI strings.

## Definition of done for a UI node

A screenshot of your work sits next to the matching section of the design
board and no one can tell which is which — spacing, weights, sizes, copy.
Copy strings in `DESIGN.md` are exact; do not paraphrase them.
