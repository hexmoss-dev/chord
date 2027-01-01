%global app_id org.hexmoss.Chord
# Line-table debuginfo preserves -debuginfo/-debugsource packages with half the link memory.
%global rustflags_debuginfo 1

Name:           chord
# The release workflow and Copr set Version to the tag they build.
Version:        0.5.2
Release:        1%{?dist}
Summary:        Edit text files

# Own crate: GPL-3.0-or-later.
# Statically linked dependency breakdown is installed in LICENSE.dependencies.
License:        (0BSD OR Apache-2.0 OR MIT) AND Apache-2.0 AND (Apache-2.0 OR Apache-2.0 WITH LLVM-exception OR MIT) AND (Apache-2.0 OR GPL-2.0-only) AND (Apache-2.0 OR MIT) AND (Apache-2.0 OR MIT OR Zlib) AND BSD-2-Clause AND BSD-3-Clause AND GPL-3.0-or-later AND ISC AND MIT AND (MIT OR Unlicense) AND Unicode-3.0 AND Zlib
URL:            https://github.com/hexmoss-dev/chord
Source0:        %{url}/archive/refs/tags/v%{version}.tar.gz#/%{name}-%{version}.tar.gz
# Offline vendored crate sources produced for each tagged release.
Source1:        %{url}/releases/download/v%{version}/%{name}-%{version}-vendor.tar.xz

# Matches the architectures supported by the meridian runtime packages.
ExclusiveArch:  x86_64 aarch64 riscv64

BuildRequires:  appstream
BuildRequires:  cargo-rpm-macros >= 24
BuildRequires:  desktop-file-utils
BuildRequires:  gcc
BuildRequires:  rust >= 1.92
BuildRequires:  pkgconfig(fontconfig)
BuildRequires:  pkgconfig(wayland-client)
BuildRequires:  pkgconfig(xkbcommon)

# Chord runs in a meridian session with Vulkan rendering fallback.
Requires:       meridian
Requires:       vulkan-loader%{?_isa}
Requires:       hicolor-icon-theme

%description
Chord is the text editor of the Meridian desktop, written in Rust. It opens
files in tabs, highlights syntax across common programming and configuration
languages, and keeps each file's UTF-8 encoding and line endings intact.

Chord includes live find and replace with regular expressions, jump to line and
column, external disk-change alerts with one-click reload and overwrite
confirmation, customizable monospace fonts and zoom, alternating-line shading,
and automatic tab indentation for Makefiles.

%prep
%autosetup -n %{name}-%{version} -b 1
%cargo_prep -v vendor
# Upstream crates occasionally ship executable source files whose #![...]
# attributes trip brp-mangle-shebangs when copied into debugsource.
find vendor -type f \( -name '*.rs' -o -name '*.c' -o -name '*.h' \) -perm /111 -exec chmod -x {} +

%build
%{cargo_build}

%cargo_license_summary
%{cargo_license} > LICENSE.dependencies
%cargo_vendor_manifest
chmod 0644 LICENSE.dependencies cargo-vendor.txt

%install
install -Dpm 0755 target/rpm/chord %{buildroot}%{_bindir}/chord

install -Dpm 0644 data/%{app_id}.desktop \
  %{buildroot}%{_datadir}/applications/%{app_id}.desktop
install -Dpm 0644 data/%{app_id}.metainfo.xml \
  %{buildroot}%{_metainfodir}/%{app_id}.metainfo.xml
install -Dpm 0644 data/icons/hicolor/scalable/apps/%{app_id}.svg \
  %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/%{app_id}.svg
install -Dpm 0644 data/icons/hicolor/symbolic/apps/%{app_id}-symbolic.svg \
  %{buildroot}%{_datadir}/icons/hicolor/symbolic/apps/%{app_id}-symbolic.svg

# English strings are compiled in; tag runtime Fluent catalogs with %%lang.
: > %{name}.lang
for catalog in locale/*/chord.ftl; do
  lang=$(basename "$(dirname "$catalog")")
  [ "$lang" = "en-US" ] && continue
  rpm_lang="${lang//-/_}"
  install -Dpm 0644 "$catalog" "%{buildroot}%{_datadir}/locale/${lang}/chord.ftl"
  echo "%%lang(${rpm_lang}) %{_datadir}/locale/${lang}/chord.ftl" >> %{name}.lang
done
sort -u -o %{name}.lang %{name}.lang
# Clear inherited setgid or default ACL bits on staged directories.
find %{buildroot} -type d -exec chmod 00755 {} +

%check
desktop-file-validate %{buildroot}%{_datadir}/applications/%{app_id}.desktop
appstreamcli validate --no-net --pedantic %{buildroot}%{_metainfodir}/%{app_id}.metainfo.xml
test -x %{buildroot}%{_bindir}/chord

%files -f %{name}.lang
%license LICENSE
%license LICENSE.dependencies
%license cargo-vendor.txt
%doc README.md docs
%{_bindir}/chord
%{_datadir}/applications/%{app_id}.desktop
%{_metainfodir}/%{app_id}.metainfo.xml
%{_datadir}/icons/hicolor/scalable/apps/%{app_id}.svg
%{_datadir}/icons/hicolor/symbolic/apps/%{app_id}-symbolic.svg

%changelog
* Fri Jan 01 2027 sachesi <xsachesi@pm.me> - 0.5.2-1
- Build against meridian-toolkit, meridian-loop, meridian-dirs, and meridian-i18n 0.12.1
- Add openSUSE OBS and Arch AUR packaging

* Wed Dec 30 2026 sachesi <xsachesi@pm.me> - 0.5.1-1
- Build against meridian-toolkit, meridian-loop, meridian-dirs, and meridian-i18n 0.11.2

* Wed Dec 30 2026 sachesi <xsachesi@pm.me> - 0.5.0-1
- Publish File, Edit, View, and Window menus to the global menu bar with Preferences in the application menu
- Scroll overflowing tab strips with the mouse wheel instead of switching tabs
- Build against meridian-toolkit, meridian-loop, meridian-dirs, and meridian-i18n 0.11.0

* Tue Dec 29 2026 sachesi <xsachesi@pm.me> - 0.4.4-1
- Show an error border and hint on invalid Go to Line input and step backward on Shift+Enter in Find
- Ignore stale disk polls after save or reload and open documents without blocking on non-regular files
- Debounce large-file Find queries, bound regex size and match counts, and avoid highlight clones on edit
- Build against meridian-toolkit, meridian-loop, meridian-dirs, and meridian-i18n 0.10.0

* Sat Dec 26 2026 sachesi <xsachesi@pm.me> - 0.4.3-1
- Pause disk change polling while windows are suspended, bound document and config reads, and save files atomically
- Build against meridian-toolkit, meridian-loop, meridian-dirs, and meridian-i18n 0.9.0

* Thu Dec 24 2026 sachesi <xsachesi@pm.me> - 0.4.2-1
- Build against meridian-toolkit, meridian-loop, meridian-dirs, and meridian-i18n 0.8.3

* Thu Dec 24 2026 sachesi <xsachesi@pm.me> - 0.4.1-1
- Scroll editor content beneath the floating toolbar
- Add Russian translations to the desktop entry
- Build against meridian-toolkit, meridian-loop, meridian-dirs, and meridian-i18n 0.8.2

* Thu Dec 24 2026 sachesi <xsachesi@pm.me> - 0.4.0-1
- Switch application ID to org.hexmoss.Chord and show the localized Text Editor name
- Build against meridian-toolkit, meridian-loop, meridian-dirs, and meridian-i18n 0.8.1

* Tue Dec 22 2026 sachesi <xsachesi@pm.me> - 0.3.0-1
- Wrap long lines by default, track viewport search highlights, add Russian catalog, and adopt satin icon
- Release 0.3.0 against meridian-toolkit 0.7.0 crates

* Fri Dec 18 2026 sachesi <xsachesi@pm.me> - 0.2.2-1
- Release 0.2.2 against meridian-toolkit 0.6.1 crates
- Use active toggle styling on search bar controls and toggle toolbar Find state

* Thu Dec 17 2026 sachesi <xsachesi@pm.me> - 0.2.1-1
- Release 0.2.1 against meridian-toolkit 0.6.0 crates

* Thu Dec 17 2026 sachesi <xsachesi@pm.me> - 0.2.0-1
- Release 0.2.0 against Meridian 0.5.0 crates

* Sun Dec 13 2026 sachesi <xsachesi@pm.me> - 0.1.0-1
- Switch application ID to io.github.meridian_de.chord
- Build with cargo-rpm-macros against Meridian crates, syntect, and Fluent catalogs
