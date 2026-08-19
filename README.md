# peck

A personal autoclicker for Wayland desktops (Hyprland / Omarchy), written
in Rust with GTK4. One compact 440 px window, four cards, one primary
action. It clicks — or holds — the mouse button wherever your cursor is,
at the interval you set, until you stop it or its timer runs out.

peck is a focused utility, not an automation suite. It has no click
profiles, no macros, no recorded pointer paths, no statistics, no
randomization, no accounts, and no AI — by design, permanently.

<p align="center">
  <img src="_docs/assets/idle.png" width="49%" alt="peck idle: click action, timing, shortcuts and tray cards">
  <img src="_docs/assets/active.png" width="49%" alt="peck active: cards locked with a live readout and a stop button">
</p>
<p align="center">
  <img src="_docs/assets/shortcut-conflict.png" width="49%" alt="conflict state: Super + Q is already bound in Hyprland (killactive)">
  <img src="_docs/assets/shortcut-warning.png" width="49%" alt="bare-key warning: F8 alone works, but other apps lose F8 while peck runs">
</p>

## How it works

- **Pointer emission:** `zwlr_virtual_pointer_v1`, so no permissions or
  group memberships are needed on Hyprland (_docs/adr-001).
- **Global shortcut:** peck binds your chord through Hyprland's own
  keybind system at runtime and removes it on quit. Conflicts with your
  existing binds are detected and shown truthfully, with the owner's
  name (_docs/adr-002).
- **Safety:** a pressed button is released on stop, error, panic,
  SIGINT/SIGTERM — and even `kill -9`, via a small guardian process that
  outlives the app just long enough to emit the release.

## Install

### Arch / Omarchy

```sh
makepkg -si
```

### Anywhere else

```sh
make
sudo make install            # or: make install PREFIX=$HOME/.local
```

Requires Rust (stable), GTK4, and a Wayland compositor that offers
`zwlr_virtual_pointer_v1` (Hyprland does).

## Waybar

peck ships a StatusNotifierItem. Make sure Waybar has the tray module:

```jsonc
"modules-right": ["tray"],
"tray": {
  "icon-size": 16,
  "spacing": 8
}
```

Left-click the tray icon to start/stop; right-click for the menu. The
tooltip shows the live state: `peck — Active · 100 ms`.

## Hyprland

The Shortcuts card manages the keybind for you — record a chord and peck
binds it via `hyprctl keyword` immediately, no config edit, no reload.

If you prefer owning the bind in `hyprland.conf` yourself, point it at
peck's D-Bus actions (`toggle`, `start`, `stop`):

```conf
bind = SUPER SHIFT, C, exec, gdbus call --session --dest org.peck.peck --object-path /org/peck/peck --method org.freedesktop.Application.ActivateAction toggle [] {}
```

Runtime binds don't survive a Hyprland config reload; peck re-applies its
own on the next start (and never duplicates an existing one).

## Configuration

Settings persist to `$XDG_CONFIG_HOME/peck/config.toml` as you change
them. Keys peck doesn't know are preserved. Deleting the file resets
everything to defaults.

## Uninstall

```sh
sudo make uninstall          # match the PREFIX you installed with
```

peck never phones home, never updates itself, and never writes outside
its config directory.
