//! Chord's strings, from its own Fluent catalog: English compiled in, and
//! other languages read from `locale/<language>/chord.ftl` in XDG data dirs.

pub use meridian_i18n;

pub static CATALOG: meridian_i18n::Catalog =
    meridian_i18n::Catalog::new("chord", include_str!("../locale/en-US/chord.ftl"));

/// [`meridian_i18n::tr!`] from Chord's catalog.
#[macro_export]
macro_rules! tr {
    ($($message:tt)+) => {
        $crate::i18n::meridian_i18n::tr!(@ $crate::i18n::CATALOG, $($message)+)
    };
}
