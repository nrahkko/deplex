Name:       harbour-deplex
Summary:    Deplex media server client
Version:    0.39.0
Release:    1
License:    AGPLv3
URL:        https://github.com/nrahkko/deplex
Source0:    %{name}-%{version}.tar.bz2
Requires:   sailfishsilica-qt5 >= 0.10.9
# Nemo.KeepAlive is in libkeepalive and the QtMultimedia import in qt5-qtdeclarative-import-multimedia. Only names from
# Harbour's allowed dependencies; tools/testi/sailfish_spec_testi.py and the CI install check keep it that way.
Requires:   libkeepalive
Requires:   qt5-qtmultimedia
Requires:   qt5-qtdeclarative-import-multimedia
BuildRequires:  pkgconfig(sailfishapp) >= 1.0.2
BuildRequires:  pkgconfig(Qt5Core)
BuildRequires:  pkgconfig(Qt5Qml)
BuildRequires:  pkgconfig(Qt5Quick)
BuildRequires:  pkgconfig(Qt5Network)
BuildRequires:  desktop-file-utils

%description
Native Sailfish OS client for a Deplex media server: movies, series,
live TV and music.

%prep
%setup -q -n %{name}-%{version}

%build
%qmake5
%make_build

%install
%qmake5_install

desktop-file-install --delete-original \
  --dir %{buildroot}%{_datadir}/applications \
  %{buildroot}%{_datadir}/applications/*.desktop

%files
%defattr(-,root,root,-)
%{_bindir}/%{name}
%{_datadir}/%{name}
%{_datadir}/applications/%{name}.desktop
%{_datadir}/icons/hicolor/*/apps/%{name}.png
