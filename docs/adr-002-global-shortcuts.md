# ADR-002 — Global shortcuts on Hyprland

- **Status:** accepted
- **Node:** N3 (global shortcut spike)
- **Date:** 2026-08-19
- **Verified on:** Hyprland 0.56.2, xdg-desktop-portal 1.22.1,
  xdg-desktop-portal-hyprland 1.4.1, Arch Linux, live session

## Context

Wayland has no client-side global key grab: something outside peck must own
the chord and tell peck it was pressed. Two routes were tested live, plus
the question the conflict UI hangs on: can an already-taken chord be
*detected*, with its owner's name, so the red inline row in DESIGN.md tells
the truth?

Both routes were exercised end-to-end with a D-Bus stub standing in for
peck (`org.peck.Spike1`, a `Toggle()` method that flips run state), and the
chord was pressed for real — synthesized at the evdev layer through a
uinput keyboard, indistinguishable from physical typing — while an
unrelated application held focus.

## Route A — Hyprland bind line + D-Bus activation (chosen)

```
hyprctl keyword bind "SUPER SHIFT, C, exec, busctl --user call \
  org.peck.Spike1 /org/peck/Spike1 org.peck.Spike1 Toggle"
```

Verified live:

- Two synthesized `Super + Shift + C` presses toggled the stub
  active → idle → active while a terminal (not the stub) was focused.
  Compositor binds are global by construction.
- `hyprctl keyword bind` / `keyword unbind` add and remove binds at
  runtime with no config-file edit and no reload — a rebind from the
  recorder UI is: unbind old, bind new, and on any failure re-apply the
  old one (re-apply verified: the user's original bind on this very chord
  was swapped out for the test and restored byte-for-byte).
- Caveat: keyword-set binds are runtime state; a Hyprland config reload
  drops them. The shortcut service (N5) must re-apply its bind on startup
  and when the compositor signals `configreloaded` on its event socket.

## Conflict detection — possible, and truthful

Hyprland's IPC socket answers `j/binds` with every active bind as
modmask + key + dispatcher + arg. Matching a candidate chord against that
list gives exactly what DESIGN.md's red row needs. Live, on this machine,
the default chord is genuinely taken, and the spike reports:

```
CONFLICT: SUPER+SHIFT + C -> exec omarchy-launch-webapp "…"
```

So the copy pattern `` `Super + Q` is already bound in Hyprland
(`killactive`). `` is fully realizable: owner name = dispatcher + arg.
Free chords report clean (verified with `SUPER+SHIFT+F9`, `SUPER+Q`).
N5 must ignore peck's own bind when checking, and N11's recorder design
stands as specified — **no design change needed**.

Modifier masks are X11-style bits (`SHIFT=1, CTRL=4, ALT=8, SUPER=64`);
verified against live data (`SUPER+SHIFT` = 65, `SUPER+CTRL` = 68).

## Route B — XDG GlobalShortcuts portal via ashpd (rejected)

The portal route was made to work, but every step revealed friction and
the payoff is a leg peck does not need replaced:

1. `CreateSession` fails with `NotAllowed("An app id is required")` for a
   plain host binary — even when running inside a correctly named
   `app-org.peck.spike-*.scope` systemd unit.
2. It succeeds only after `org.freedesktop.host.portal.Registry.Register`
   (ashpd: `register_host_app`), which itself requires an installed
   `.desktop` file whose name matches the app id.
3. `BindShortcuts` with `preferred_trigger: SUPER+SHIFT+C` returns the
   shortcut with an **empty trigger**. xdg-desktop-portal-hyprland 1.4.1
   creates no key bind; it only registers `org.peck.spike:toggle` (visible
   in `hyprctl globalshortcuts`) as a target for Hyprland's `global`
   dispatcher. The key bind must still be created exactly as in Route A —
   `bind = ..., global, org.peck.spike:toggle`.
4. Activation delivery itself works: `hyprctl dispatch global
   org.peck.spike:toggle` produced `Activated("toggle")` twice, and no
   consent dialog appeared.
5. After the client exits, xdg-desktop-portal-hyprland keeps the dead
   registration in `hyprctl globalshortcuts` (harmless — nothing is bound
   to it and it clears on portal restart, but it is a leak the native
   route does not have).

So on Hyprland the portal replaces only the `exec busctl` delivery leg
while adding a registry + desktop-file dependency and leaving bind
management, rebinding, and conflict detection to Hyprland IPC anyway.
Route A does the same job with one moving part.

## Decision

- **Bind management:** `hyprctl keyword bind` / `unbind` over Hyprland
  IPC; re-apply on startup and on `configreloaded`.
- **Delivery:** the bind `exec`s a session-bus call to a `Toggle` method
  peck exports. Owning the well-known bus name doubles as the
  single-instance lock N14 needs.
- **Conflict detection:** query `j/binds`, match modmask + key, present
  dispatcher + arg as the owner. Detection is possible; the Shortcuts
  card ships as designed.
- **Fallback** (non-Hyprland wlroots compositors, out of scope for v1):
  the portal route as above, accepting its desktop-file requirement.
