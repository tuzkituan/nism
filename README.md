# NISM

Find and remove software you don't need on Linux. Written in Rust with GTK 4 and libadwaita, so it looks and behaves like a GNOME app.

- **Suggested**: what looks safe to remove, with the reason in plain words: bundled extras (games, phone apps, welcome tours, help pages, demo and developer tools, a second web browser), apps you haven't opened in months, and leftover packages nothing uses anymore. Tick what to remove; it shows how much space that frees.
- **Apps**: everything with a launcher, A to Z, with its size.
- **All Software**: everything installed on purpose, largest first.
- **Safe by default**: parts the system needs (kernel, boot, drivers, the desktop shell, package tools) are locked. Before removing anything it shows exactly which packages go and how much space comes back, and refuses when other software still needs the target.

Works with pacman (Arch), apt (Debian, Ubuntu), dnf (Fedora) and Flatpak. Removal asks for your password through polkit.

## Install

Get a package from [Releases](https://github.com/tuzkituan/nism/releases):

| System | File | Install |
| --- | --- | --- |
| Debian 13+, Ubuntu 25.04+ | `nism_*_amd64.deb` | `sudo apt install ./nism_*_amd64.deb` |
| Fedora | `nism-*.x86_64.rpm` | `sudo dnf install ./nism-*.x86_64.rpm` |
| Arch | `nism-*-x86_64.pkg.tar.zst` | `sudo pacman -U nism-*-x86_64.pkg.tar.zst` |
| Any distro with GTK 4.12+ and libadwaita 1.6+ | `nism-*-linux-x86_64.tar.gz` | extract, then `scripts/install.sh` (installs to `~/.local`, no root) |

### From source

Building needs Rust and the GTK 4 and libadwaita headers (`sudo apt install libgtk-4-dev libadwaita-1-dev` on Debian and Ubuntu).

```sh
scripts/install.sh
```

This builds a release binary into `~/.local/bin/nism` and adds a launcher entry.

## How it decides

| Hint | Source |
| --- | --- |
| Bundled extra | A built-in list keyed by desktop ID (the same on every distro and Flathub) or package name: `crates/core/src/advice.rs` |
| Never opened, not opened in months | GNOME Shell's `~/.local/share/gnome-shell/application_state`. Needs GNOME to have tracked use for 30 days; elsewhere these hints don't show |
| Leftovers | `pacman -Qdt`, `apt-get autoremove`, `dnf repoquery --unneeded` |
| Locked | A list of packages a working desktop needs, plus Debian's `Essential` and `required`/`important` priorities |

## Layout

| Path | What |
| --- | --- |
| `crates/core` | Reading installed software per package manager, launchers, hints, removal plans |
| `crates/app` | The GTK/libadwaita window |
| `scripts/install.sh` | User install for Linux |
| `scripts/package.sh` | Release files into `dist/` (needs podman for the .deb, .rpm and Arch package) |

## Develop

```sh
cargo test          # parsers for each package manager's output
cargo run -p nism
```
