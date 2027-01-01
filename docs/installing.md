# Installing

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

## Build dependencies

Building Chord requires Rust 1.92 or newer, `just`, `gcc`, and development headers for `fontconfig`, `wayland-client`, and `xkbcommon`. On Fedora:

```bash
sudo dnf install rust cargo just gcc fontconfig-devel wayland-devel libxkbcommon-devel
```

`just check` also uses `desktop-file-validate` and `appstreamcli`.

Running Chord requires a Wayland compositor and `vulkan-loader` (`libvulkan.so.1`).

## Build

```bash
just build          # release
just build-debug
just check          # rustfmt, clippy, desktop file, and metainfo validation
just test           # unit, catalog, and headless UI tests
just deny           # advisory, license, and source checks
just run notes.txt  # debug build, uninstalled
```

English strings are compiled into the binary; additional Fluent translations load from `locale/<language>/chord.ftl` under `XDG_DATA_DIRS`. `just run` prepends the repository root to `XDG_DATA_DIRS` so translations resolve without installing.

## Install

```bash
sudo just install
just prefix=$HOME/.local build install
DESTDIR=/tmp/stage just install
just set-default    # make Chord the default plain-text editor for the current user
```

`install` copies what `just build` produced; it never builds. The default prefix is `/usr/local`. It installs the binary in `bin`, and the desktop entry, metainfo, icons, and Fluent catalogs under `share`, then refreshes the desktop and icon caches. With `DESTDIR` set, cache updates are skipped so the package manager's triggers handle them.

## Removing

```bash
sudo just uninstall
just prefix=$HOME/.local uninstall
```

User preferences remain in `~/.config/org.hexmoss.Chord/config.toml`.
