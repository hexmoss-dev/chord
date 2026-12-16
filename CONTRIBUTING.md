# Contributing

Report bugs and ideas on the [issue tracker](https://github.com/meridian-de/chord/issues).

Before submitting a change:

- `just check`, `just test`, and `just deny` pass.
- Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/).
- Every user-visible string goes through `tr!` backed by `locale/en-US/chord.ftl` and `locale/uk/chord.ftl`, verified by `tests/catalog.rs`.
- Documentation in `docs/` stays in sync with behavior changes.

## Source layout

```text
src/main.rs           program entry point, CLI flags, about metadata, single-instance setup
src/app.rs            ChordApp state, multi-window and tab lifecycle, shortcuts, file I/O
src/views.rs          declarative views for toolbar, tab bar, search bar, status bar, drop halo
src/document.rs       per-tab document buffer, UTF-8/BOM and line-ending preservation, disk fingerprints
src/syntax.rs         syntect syntax highlighting and visible-range caching
src/search.rs         find and replace engine with case, whole-word, and regex matching
src/preferences.rs    Preferences view and settings bindings
src/config.rs         TOML configuration persistence, clamping, and zoom helpers
src/i18n.rs           Fluent catalog loading and tr! macro
src/ui_tests.rs       headless UI integration tests
tests/catalog.rs      Fluent catalog key, variable, and plural verification
```

## Running

```bash
just run [FILE…]    # run debug build uninstalled with translations from locale/
just check          # fmt, clippy, desktop entry, and pedantic metainfo check
just test           # unit, catalog, and headless UI tests
just deny           # advisory, license, and source checks
```

Warnings go to stderr; set `RUST_LOG=debug` for verbose logging.
