#!/usr/bin/env bash
# Installs nism for the current user (Linux), building it first when run
# from the repo: binary, launcher entry and icon.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
bin=${PREFIX:-$HOME/.local}/bin
share=${XDG_DATA_HOME:-$HOME/.local/share}
app_id=io.github.tuzkituan.nism

# From a release tarball the binary is prebuilt; from the repo, build it.
if [ -x "$root/bin/nism" ]; then
  built=$root/bin
else
  cargo build --release --manifest-path "$root/Cargo.toml" -p nism
  built=$root/target/release
fi
install -Dm755 "$built/nism" "$bin/nism"
install -Dm644 "$root/assets/$app_id.svg" "$share/icons/hicolor/scalable/apps/$app_id.svg"
# GTK only rescans a theme when its top folder changes.
touch "$share/icons/hicolor"
sed "s|^Exec=nism|Exec=$bin/nism|" "$root/packaging/$app_id.desktop" |
  install -Dm644 /dev/stdin "$share/applications/$app_id.desktop"

echo "installed nism to $bin"
