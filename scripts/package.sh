#!/usr/bin/env bash
# Builds the Linux release into dist/: .deb, .rpm (Fedora), .pkg.tar.zst (Arch)
# and a tarball. The .deb and .rpm are made in Debian and Fedora containers
# with rootless podman, whose root is the calling user, so files written to
# /src stay owned by them.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app_id=io.github.tuzkituan.nism
dist=$root/dist
stage=$dist/stage

rm -rf "$dist"
mkdir -p "$dist"

cargo build --release -p nism

# The installed file tree, shared by every package.
install -Dm755 target/release/nism "$stage/usr/bin/nism"
install -Dm644 "packaging/$app_id.desktop" "$stage/usr/share/applications/$app_id.desktop"
install -Dm644 "assets/$app_id.svg" "$stage/usr/share/icons/hicolor/scalable/apps/$app_id.svg"
install -Dm644 LICENSE "$stage/usr/share/licenses/nism/LICENSE"

# Debian and Ubuntu.
deb=$dist/deb
cp -a "$stage" "$deb"
rm -rf "$deb/usr/share/licenses"
install -Dm644 LICENSE "$deb/usr/share/doc/nism/copyright"
mkdir -p "$deb/DEBIAN"
cat > "$deb/DEBIAN/control" <<CONTROL
Package: nism
Version: $version
Architecture: amd64
Maintainer: Tuan Nguyen <tuannguyenitpy@gmail.com>
Depends: libgtk-4-1 (>= 4.12), libadwaita-1-0 (>= 1.6), libc6 (>= 2.39), libgcc-s1, pkexec
Section: admin
Priority: optional
Homepage: https://github.com/tuzkituan/nism
Description: Find and remove software you do not need
 nism lists the apps and packages on the system, points out what looks safe
 to remove (bundled extras, apps not opened in months, leftover packages) and
 removes it, never touching parts the system needs. It has a GTK 4 and
 libadwaita interface.
CONTROL
podman run --rm -v "$root:/src:Z" docker.io/library/debian:trixie \
  dpkg-deb --root-owner-group -Zxz --build /src/dist/deb "/src/dist/nism_${version}_amd64.deb"

# Fedora.
podman run --rm -v "$root:/src:Z" registry.fedoraproject.org/fedora:latest bash -euc "
  dnf -y -q install rpm-build >/dev/null
  rpmbuild -bb /src/packaging/nism.spec --define '_version $version' --define '_stage /src/dist/stage' \
    --define '_rpmdir /src/dist/rpm' --define 'dist %{nil}' --quiet"
mv "$dist"/rpm/x86_64/*.rpm "$dist/"

# Arch. makepkg will not run as root.
podman run --rm -v "$root:/src:Z" docker.io/library/archlinux:latest bash -euc "
  pacman -Sy --noconfirm --needed fakeroot >/dev/null
  useradd -m builder
  cp -a /src/dist/stage /home/builder/stage && cp /src/packaging/PKGBUILD /home/builder/
  chown -R builder /home/builder
  su builder -c 'cd ~ && NISM_VERSION=$version NISM_STAGE=/home/builder/stage PKGEXT=.pkg.tar.zst makepkg --nodeps --noconfirm >/dev/null'
  cp /home/builder/nism-$version-1-x86_64.pkg.tar.zst /src/dist/"

# Tarball, installed with its own install.sh into ~/.local.
tar_dir=nism-$version-linux-x86_64
mkdir -p "$dist/$tar_dir/bin" "$dist/$tar_dir/assets" "$dist/$tar_dir/scripts" "$dist/$tar_dir/packaging"
cp target/release/nism "$dist/$tar_dir/bin/"
cp "assets/$app_id.svg" "$dist/$tar_dir/assets/"
cp "packaging/$app_id.desktop" "$dist/$tar_dir/packaging/"
cp scripts/install.sh "$dist/$tar_dir/scripts/"
cp LICENSE README.md "$dist/$tar_dir/"
tar -C "$dist" -czf "$dist/$tar_dir.tar.gz" "$tar_dir"

rm -rf "$stage" "$deb" "$dist/rpm" "$dist/$tar_dir"
(cd "$dist" && sha256sum -- * > SHA256SUMS)
ls -l "$dist"
