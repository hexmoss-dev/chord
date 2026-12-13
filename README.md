# Chord

Chord is the text editor of the Meridian desktop, written in Rust with `meridian-toolkit` and `syntect`. It opens files in tabs, highlights syntax across common programming and configuration languages, and preserves each file's UTF-8 encoding (including UTF-8 BOM) and line endings (`LF` and `CRLF`).

Find and replace works as you type with case sensitivity, whole words, and regular expressions; `Ctrl+L` jumps to a line or a `line:column` target such as `12:4`. When an open file changes on disk, a banner above the editor offers to reload it, and saving over an external change asks before overwriting. A path passed on the command line that does not exist yet opens empty and is created on save. Makefiles always use tabs regardless of the spaces preference. Text uses the system monospace font or one chosen in Preferences, follows the desktop light or dark style, zooms with `Ctrl++`, `Ctrl+-`, and `Ctrl+0`, and shades alternating lines (which can be turned off in Preferences).

Running `chord FILE…` again forwards files to the running instance, or opens an independent window with `--new-window`; a file already open in any window is brought forward instead of opened twice. Preferences are stored in `$XDG_CONFIG_HOME/io.github.meridian_de.chord/config.toml`.

## Building and installing

```bash
just build
sudo just install        # or: just prefix=$HOME/.local build install
just set-default         # plain text opens in Chord
```

Building requires Rust 1.92 or newer, `just`, and development packages for `fontconfig`, `wayland-client`, and `xkbcommon`.

```bash
just run [FILE…]         # debug build with runtime translations from locale/
just check               # fmt, clippy -D warnings, desktop and metainfo validators
just test                # unit, catalog, and UI tests
just deny                # dependency advisories, licenses, and sources
```

User-visible strings use `meridian-i18n` Fluent catalogs in `locale/en-US/chord.ftl` (compiled in) and `locale/uk/chord.ftl` (installed under `$PREFIX/share/locale/`).

GPL-3.0-or-later.
