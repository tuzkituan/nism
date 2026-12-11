# Packs the prebuilt tree from scripts/package.sh; nothing is compiled here.
Name:           nism
Version:        %{_version}
Release:        1%{?dist}
Summary:        Find and remove software you do not need
License:        MIT
URL:            https://github.com/tuzkituan/nism
Requires:       gtk4 >= 4.12
Requires:       libadwaita >= 1.6
Requires:       polkit

%global debug_package %{nil}
%global __strip /bin/true

%description
nism lists the apps and packages on the system, points out what looks safe to
remove (bundled extras, apps not opened in months, leftover packages) and
removes it, never touching parts the system needs. It has a GTK 4 and
libadwaita interface.

%install
cp -a %{_stage}/. %{buildroot}/

%files
%license /usr/share/licenses/nism/LICENSE
/usr/bin/nism
/usr/share/applications/io.github.tuzkituan.nism.desktop
/usr/share/icons/hicolor/scalable/apps/io.github.tuzkituan.nism.svg

%changelog
* Fri Dec 11 2026 Tuan Nguyen <tuannguyenitpy@gmail.com> - 0.1.3-1
- Delete app data that holds files of other users (containers) with the password

* Fri Dec 11 2026 Tuan Nguyen <tuannguyenitpy@gmail.com> - 0.1.2-1
- Option to delete the data an app leaves behind

* Fri Dec 11 2026 Tuan Nguyen <tuannguyenitpy@gmail.com> - 0.1.1-1
- AppImages and apps installed into the home folder
- Suggest only what nothing else needs

* Fri Dec 11 2026 Tuan Nguyen <tuannguyenitpy@gmail.com> - 0.1.0-1
- First release
