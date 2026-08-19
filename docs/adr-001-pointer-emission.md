# ADR-001 — Pointer emission mechanism

- **Status:** accepted
- **Node:** N2 (pointer emission spike)
- **Date:** 2026-08-19
- **Verified on:** Hyprland 0.56.2 (wlroots-derived, Aquamarine), Arch Linux,
  two 1920×1080 outputs, live session

## Context

peck needs to synthesize mouse button press/release events that land in
whatever real application sits under the cursor, at intervals down to 1 ms,
on Hyprland/Wayland. Three candidate mechanisms were evaluated, all against
a live session, using an alacritty window with xterm SGR mouse reporting
(`CSI ? 1006/1000 h`) as a verifiable click target: every press/release the
app receives is logged as an escape sequence, so delivery is checked by
reading a file, not by eyeballing.

The evaluation is shaped by the project's worst failure mode (PLAN.md R2):
a mouse button left physically pressed after a crash.

## Candidates

### 1. `zwlr_virtual_pointer_v1` — chosen

Hyprland advertises `zwlr_virtual_pointer_manager_v1` v2 to every Wayland
client. No permission, portal dialog, or group membership is involved.

Measured, live:

- A press/release pair emitted with `button` + `frame` is delivered to the
  client under the cursor: left, right, and a 500 ms press-and-hold all
  arrived intact.
- Delivery at rate: 100 clicks at a 5 ms interval arrived as exactly
  200 button events. No coalescing, no drops.
- `motion_absolute` warps across the whole output layout precisely
  (requested (3357, 553), `hyprctl cursorpos` reported (3357, 553)).
- **The compositor does not clean up after a dead client.** A press followed
  by client exit (uncleanly, no release) left the button logically held —
  the target saw the press and never a release. Hyprland does not synthesize
  a release when the virtual pointer is destroyed.
- **A different client can release a stuck button.** A fresh connection
  emitting `button … released` cleared the held state — the target received
  the release. This makes an out-of-process release guardian workable.

### 2. `uinput` — fallback

A kernel-level virtual mouse via `/dev/uinput`, seen by Hyprland through
libinput like real hardware.

Measured, live:

- Requires write access to `/dev/uinput`. On this machine that exists
  because the user is in the `input` group; that is **not** a default —
  packaging would need a udev rule or documented group membership.
- The device appears in `hyprctl devices` and delivers press/release to the
  focused surface, but only after a settling delay (~1–3 s between device
  creation and events being routed). A press 1 s after creation was lost;
  3 s after creation it delivered reliably. The device must therefore be
  created once at startup, never per run.
- **SIGKILL is inherently safe.** With the button held, `kill -9` on the
  emitting process closed the fd, removed the device, and libinput
  synthesized the release — the target log shows press, then release, with
  no cooperation from the dying process.

### 3. libei / EIS via the RemoteDesktop portal — rejected

Not available on the target platform. `xdg-desktop-portal-hyprland`
implements only `Screenshot`, `ScreenCast`, `GlobalShortcuts`, and
`InputCapture` (checked in `/usr/share/xdg-desktop-portal/portals/
hyprland.portal`). There is no `RemoteDesktop` interface, so no portal will
ever hand peck an EIS sender socket, and Hyprland offers no direct EIS
endpoint. `hyprland_input_capture_manager_v1` exists but is the opposite
direction (capturing input, not emitting it).

## Timer accuracy

Deadline scheduling (`deadline = start + n·interval`, sleep until deadline)
against `Instant`, per-tick lateness while actually emitting clicks:

| Interval | Strategy            | Mean late | Worst late | Wall vs ideal |
|----------|---------------------|-----------|------------|---------------|
| 10 ms    | sleep               | 43 µs     | 66 µs      | 1.990 / 1.990 s |
| 5 ms     | sleep               | 54 µs     | 69 µs      | 0.995 / 0.995 s |
| 1 ms     | sleep               | 57 µs     | 583 µs     | 0.299 / 0.299 s |
| 1 ms     | sleep + 300 µs spin | 0 µs      | 0 µs       | 0.299 / 0.299 s |

Because deadlines are absolute, lateness never accumulates: wall time
matched ideal to under a millisecond over every run. Plain `thread::sleep`
already beats N4's < 5 % drift gate at 10 ms by two orders of magnitude;
the spin tail is only worth its CPU cost if 1 ms per-tick jitter ever
matters, which for an autoclicker it does not.

## Decision

**Primary: `zwlr_virtual_pointer_v1`.** Zero permissions, zero setup,
native semantics, verified delivery at 5 ms. Press-and-hold is: press once,
keep the connection alive, release on stop.

**Fallback: `uinput`,** for compositors without the wlr protocol, at the
documented cost of `/dev/uinput` access (udev rule or `input` group) and a
startup settling delay.

## Consequence for N4 — the release guarantee

The chosen protocol gives no free crash-safety, so the engine must build it:

1. In-process: a scope guard owns "button is pressed"; release runs on
   stop, drop, panic (hook + catch), SIGINT and SIGTERM.
2. Out-of-process, for SIGKILL: a small guardian child holds a pipe from
   the engine and mirrors press/release state written to it; on pipe EOF
   with a button still pressed, it connects with its own virtual pointer
   and emits the release. Cross-client release is verified above, so this
   works.

Not needed if the uinput fallback is active — device removal releases
buttons at the libinput layer, which doubles as the last-resort story:
even the guardian dying with the engine cannot strand a button held by
uinput, whereas the wlr path accepts that double-SIGKILL residual risk.
