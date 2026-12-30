# Binary package built from an already compiled release binary (see build-linux.sh).
%global debug_package %{nil}
%global __strip /bin/true
%global appid io.github.magnusolsson80.Jobbsok

Name:           jobbsok
Version:        @VERSION@
Release:        1%{?dist}
Summary:        Search, rank and follow up jobs with AI help
License:        MIT
Source0:        stage.tar.gz
ExclusiveArch:  x86_64 aarch64
Requires:       fontconfig
Recommends:     libxkbcommon
Recommends:     mesa-libEGL
Recommends:     xdg-utils
Recommends:     claude-code

%description
Jobbsök searches Platsbanken every day, assesses the ads against your CV and helps with
letters, tailored CVs, interview preparation, follow-ups and replies to employers.
The AI features use Claude through the command line with your own login.
The app never sends anything on your behalf.

%prep
%setup -q -c

%install
cp -a usr %{buildroot}/usr

%files
%license %{_datadir}/licenses/jobbsok/LICENSE
%{_datadir}/licenses/jobbsok/THIRD-PARTY-LICENSES.md
%{_bindir}/jobbsok
%{_datadir}/applications/%{appid}.desktop
%{_datadir}/metainfo/%{appid}.metainfo.xml
%{_datadir}/icons/hicolor/*/apps/%{appid}.*

%changelog
* Wed Dec 30 2026 Magnus Olsson - @VERSION@-1
- Rust and Slint rewrite
