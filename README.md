# Chord

Chord is the text editor of the Meridian desktop, written in Rust on `meridian-toolkit` and `syntect`. It opens files in tabs, highlights syntax across common programming and configuration languages, and preserves each file's UTF-8 encoding (including UTF-8 BOM) and line endings (`LF` and `CRLF`).

![Chord editing Rust source code across three tabs with syntax highlighting and line numbers](data/screenshots/editor.png)

Find and replace works as you type with case sensitivity, whole words, and regular expressions; `Ctrl+L` jumps to a line or a `line:column` target such as `12:4`. Tabs can be reordered, dragged between windows, or detached into independent windows, and dragging files onto a window opens them as tabs. When an open file changes on disk, a banner above the editor offers to reload it, and saving over an external change asks before overwriting. A path passed on the command line that does not exist yet opens empty and is created on save. Makefiles always use tabs regardless of the spaces preference. Text uses the system monospace font or one chosen in Preferences, follows the desktop light or dark style, zooms with `Ctrl++`, `Ctrl+-`, and `Ctrl+0`, and shades alternating lines.

## Packages

Fedora 44, 45, and Rawhide, from the Copr project
[sachesi/meridian](https://copr.fedorainfracloud.org/coprs/sachesi/meridian/):

```bash
sudo dnf copr enable sachesi/meridian
sudo dnf install chord
```

openSUSE Tumbleweed and Slowroll, from the OBS project
[home:sachesi:meridian](https://build.opensuse.org/project/show/home:sachesi:meridian)
(replace `openSUSE_Tumbleweed` with `openSUSE_Slowroll` for Slowroll, or
`openSUSE_Factory_ARM` on aarch64):

```bash
sudo zypper addrepo https://download.opensuse.org/repositories/home:/sachesi:/meridian/openSUSE_Tumbleweed/home:sachesi:meridian.repo
sudo zypper refresh
sudo zypper install chord
```

Arch Linux, from the AUR package
[meridian-chord](https://aur.archlinux.org/packages/meridian-chord):

```bash
git clone https://aur.archlinux.org/meridian-chord.git
cd meridian-chord
makepkg -si
```

Vendored source archives and checksums are attached to each
[release](https://github.com/hexmoss-dev/chord/releases).

## Building and installing

```bash
just build
sudo just install        # or: just prefix=$HOME/.local build install
just set-default         # plain text opens in Chord
```

Building requires Rust 1.92 or newer, `just`, `gcc`, and development packages for `fontconfig`, `wayland-client`, and `xkbcommon`. Details, prefixes, and removal are in [docs/installing.md](docs/installing.md).

## Documentation

- [Installing](docs/installing.md)
- [Using Chord](docs/usage.md), with editing features, preferences, and keyboard shortcuts
- [Contributing](CONTRIBUTING.md)

The interface is available in English, Russian, and Ukrainian.

GPL-3.0-or-later.
