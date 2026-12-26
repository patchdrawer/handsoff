# Handsoff

Control your Linux desktop with your voice. Say "Hey Linux, open Firefox" and it opens.

The goal is to use the whole computer without a keyboard or mouse, for people who can't use them or
for whom it hurts. Opening apps, switching windows and clicking work today. Typing comes next.

Speech recognition runs on your own computer. Handsoff only listens for a fixed list of commands. It
doesn't transcribe or save what you say, and nothing is sent over the network.

## Status

Early and experimental. It has been tested with one person's voice, on NixOS with Hyprland.

- [x] Open installed apps
- [x] Close and switch windows, change workspaces (Hyprland only)
- [x] Click anywhere with a numbered grid
- [ ] Type, scroll and dictate

## Requirements

- Linux with PipeWire
- [Nix](https://nixos.org/download/) with flakes enabled
- A microphone

Opening apps doesn't depend on a specific desktop, but only Hyprland has been tried. The window and
workspace commands need Hyprland with a Lua config (`hyprland.lua`).

The grid needs the `wlr-layer-shell` and `wlr-virtual-pointer` protocols. Hyprland, Sway and similar desktops
have both. KDE and GNOME don't, so the grid doesn't work there yet.

## Usage

Clone the repository, then run this inside it:

```sh
nix develop -c cargo run --release
```

The first run downloads the speech model (33 MB) and the build tools. Handsoff then lists the names it
knows and starts listening:

```
Say "Hey Linux" and then:
  close window
  workspace one ... workspace ten
  open ... / go to ...
  grid (then a number, click, back or cancel)

Apps:
  Firefox / Web Browser
  Obsidian
  File Manager

Listening. Press Ctrl+C to stop.
```

"Close window" closes the window that has focus. "Go to" switches to a window of an app that is already
open.

### Starting it with the desktop (NixOS)

Add Handsoff to the flake of your system:

```nix
inputs.handsoff.url = "github:patchdrawer/handsoff";
```

Don't let it follow your own nixpkgs, because the speech library has to be the version Handsoff was made for.
Then add these to the modules of your system:

```nix
inputs.handsoff.nixosModules.default
{ services.handsoff.enable = true; }
```

Handsoff now starts and stops with your desktop, and starts again if the microphone disappears. This needs a
session that uses `graphical-session.target`, such as Hyprland started with UWSM.

After installing apps or changing the files in `~/.config/handsoff`, restart it. Apps you opened stay open:

```sh
systemctl --user restart handsoff
```

To see the names it knows and the commands it recognized, run `journalctl --user -u handsoff`.

### Clicking with the grid

Say "Hey Linux, grid" to split the screen into nine numbered parts. Then you don't need "Hey Linux" until the
grid closes:

- **A number** zooms into that part. Three or four numbers are enough for most links and buttons.
- **"Click"** clicks on the red dot and closes the grid.
- **"Back"** undoes the last zoom.
- **"Cancel"** closes the grid. It also closes after 20 seconds without a command.

If a number isn't heard, the grid doesn't change, so look before you say "click".

### Changing the wake phrase

To say something other than "Hey Linux", write it in `~/.config/handsoff/wake-phrase` and restart
Handsoff:

```
computer
```

It replaces "Hey Linux". Pick something you don't say often, because a common word can trigger commands by
accident. If Handsoff doesn't know how to pronounce it, write English words that sound the same.

### Names it can't pronounce

Handsoff looks up how to pronounce app names in an English dictionary. Names that aren't in it are
listed when it starts. To use them, write words that sound the same in `~/.config/handsoff/aliases`,
followed by the app id:

```
m p v = mpv
```

This also works for giving an app a second name, like `music = spotify`.

## Known limits

- Commands are in English only.
- The grid only does left clicks, and only on the monitor that has focus.
- Apps that run in a terminal can't be opened yet.
- With around 50 app names, it sometimes picks a short name that sounds similar to the right one.
- Sentences that sound a lot like a command can trigger it.

## Development

`nix develop` provides everything needed to build and test:

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

To measure how well it understands you, record some commands. The file name is what you say
after "Hey Linux", followed by a number. For example, `grid six one click-1.raw`:

```sh
mkdir -p recordings/commands recordings/other
pw-record --raw --rate 16000 --channels 1 --format s16 "recordings/commands/open firefox-1.raw"
```

Stop each recording with Ctrl+C. Put recordings of normal talking, which should trigger nothing, in
`recordings/other`. Then run:

```sh
cargo test --release -- --ignored --nocapture
```

The `recordings` folder is ignored by git.

## Built with

- [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) for speech recognition
- [freedesktop-desktop-entry](https://github.com/pop-os/freedesktop-desktop-entry) for finding apps
- [smithay-client-toolkit](https://github.com/Smithay/client-toolkit) for showing the grid

## Licence

[GPL-3.0](LICENSE). This covers the code in this repository. The speech model is a separate download from
the sherpa-onnx project and has its own terms.
