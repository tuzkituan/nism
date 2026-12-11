//! What looks safe to remove, and what must stay.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hint {
    /// Bundled extra most people never use, with the reason in plain words.
    Extra(&'static str),
    /// Never opened since GNOME started keeping track.
    NeverOpened,
    /// Last opened this many days ago.
    Unused { days: u64 },
    /// Part of the system; can't be removed here.
    Protected,
}

impl Hint {
    /// How sure the hint is; a package with several apps takes the weakest.
    pub fn rank(&self) -> u8 {
        match self {
            Hint::Unused { .. } => 0,
            Hint::NeverOpened => 1,
            Hint::Extra(_) => 2,
            Hint::Protected => 3,
        }
    }

    pub fn text(&self) -> String {
        match self {
            Hint::Extra(reason) => reason.to_string(),
            Hint::NeverOpened => "Never opened".into(),
            Hint::Unused { days } if *days >= 60 => format!("Not opened in {} months", days / 30),
            Hint::Unused { days } => format!("Not opened in {days} days"),
            Hint::Protected => "Needed by the system".into(),
        }
    }

    /// Suggested for removal (everything but Protected).
    pub fn removable(&self) -> bool {
        !matches!(self, Hint::Protected)
    }
}

const GAME: &str = "Game";
const PHONE: &str = "Made for phones";
const TOUR: &str = "Welcome tour, used once";
const HELP: &str = "Help pages";
const DEV: &str = "Developer tool";
const DEMO: &str = "Demo or test app";
const OLD: &str = "Old tool, replaced by newer apps";

/// Keyed by desktop ID (the same on every distro and on Flathub) or package name.
const EXTRAS: &[(&str, &str)] = &[
    // GNOME games
    ("org.gnome.Chess", GAME),
    ("org.gnome.Mines", GAME),
    ("org.gnome.Nibbles", GAME),
    ("org.gnome.Robots", GAME),
    ("org.gnome.Sudoku", GAME),
    ("org.gnome.Reversi", GAME),
    ("org.gnome.LightsOff", GAME),
    ("org.gnome.Quadrapassel", GAME),
    ("org.gnome.SwellFoop", GAME),
    ("org.gnome.Aisleriot", GAME),
    ("sol", GAME),
    ("org.gnome.Mahjongg", GAME),
    ("org.gnome.Tali", GAME),
    ("org.gnome.Klotski", GAME),
    ("org.gnome.Taquin", GAME),
    ("org.gnome.Tetravex", GAME),
    ("org.gnome.Hitori", GAME),
    ("org.gnome.Four-in-a-row", GAME),
    ("org.gnome.atomix", GAME),
    ("org.gnome.five-or-more", GAME),
    ("org.gnome.TwentyFortyEight", GAME),
    // KDE games
    ("org.kde.kmines", GAME),
    ("org.kde.kpat", GAME),
    ("org.kde.kmahjongg", GAME),
    ("org.kde.ksudoku", GAME),
    ("org.kde.knights", GAME),
    ("org.kde.kbreakout", GAME),
    ("org.kde.kblocks", GAME),
    ("org.kde.bovo", GAME),
    ("org.kde.klines", GAME),
    ("org.kde.kdiamond", GAME),
    ("org.kde.granatier", GAME),
    ("org.kde.kapman", GAME),
    ("org.kde.kbounce", GAME),
    ("org.kde.kfourinline", GAME),
    ("org.kde.killbots", GAME),
    ("org.kde.kjumpingcube", GAME),
    ("org.kde.klickety", GAME),
    ("org.kde.knetwalk", GAME),
    ("org.kde.kolf", GAME),
    ("org.kde.kollision", GAME),
    ("org.kde.konquest", GAME),
    ("org.kde.kreversi", GAME),
    ("org.kde.kshisen", GAME),
    ("org.kde.ksnakeduel", GAME),
    ("org.kde.kspaceduel", GAME),
    ("org.kde.ksquares", GAME),
    ("org.kde.kubrick", GAME),
    ("org.kde.lskat", GAME),
    ("org.kde.palapeli", GAME),
    ("org.kde.picmi", GAME),
    ("org.kde.kigo", GAME),
    ("org.kde.kgoldrunner", GAME),
    ("org.kde.katomic", GAME),
    ("org.kde.bomber", GAME),
    ("org.kde.kblackbox", GAME),
    ("org.kde.kiriki", GAME),
    ("org.kde.ktuberling", GAME),
    // Phones
    ("sm.puri.Chatty", PHONE),
    ("org.gnome.Calls", PHONE),
    // First-run and help
    ("org.gnome.Tour", TOUR),
    ("org.kde.plasma-welcome", TOUR),
    ("org.gnome.Yelp", HELP),
    ("yelp", HELP),
    ("org.kde.khelpcenter", HELP),
    ("gnome-user-docs", HELP),
    // Developer tools that desktop groups pull in
    ("org.gnome.Builder", DEV),
    ("org.gnome.Sysprof", DEV),
    ("org.gnome.dspy", DEV),
    ("org.gnome.GHex", DEV),
    ("app.devsuite.Manuals", DEV),
    ("org.gnome.Devhelp", DEV),
    ("lstopo", DEV),
    ("qv4l2", DEMO),
    ("qvidcap", DEMO),
    ("org.gtk.Demo4", DEMO),
    ("org.gtk.WidgetFactory4", DEMO),
    ("org.gtk.IconBrowser4", DEMO),
    ("org.gtk.PrintEditor4", DEMO),
    ("org.gtk.gtk4.NodeEditor", DEMO),
    ("gtk3-demo", DEMO),
    ("gtk3-widget-factory", DEMO),
    ("gtk3-icon-browser", DEMO),
    ("avahi-discover", DEMO),
    ("bssh", DEMO),
    ("bvnc", DEMO),
    ("xterm", OLD),
    ("uxterm", OLD),
    ("debian-xterm", OLD),
    ("debian-uxterm", OLD),
];

pub fn extra(key: &str) -> Option<&'static str> {
    EXTRAS.iter().find(|(k, _)| *k == key).map(|(_, r)| *r)
}

/// GNOME Web is bundled; with another browser installed it's a spare.
pub fn is_spare_browser<'a>(id: &str, mut all: impl Iterator<Item = &'a str>) -> bool {
    const OTHERS: &[&str] = &[
        "firefox",
        "org.mozilla.firefox",
        "google-chrome",
        "com.google.Chrome",
        "chromium",
        "org.chromium.Chromium",
        "microsoft-edge",
        "com.microsoft.Edge",
        "brave-browser",
        "com.brave.Browser",
        "vivaldi-stable",
        "librewolf",
        "io.gitlab.librewolf-community",
        "zen",
        "app.zen_browser.zen",
    ];
    id == "org.gnome.Epiphany" && all.any(|a| OTHERS.contains(&a))
}

/// Package names (or prefixes ending in `*`) that a working desktop needs.
const PROTECTED: &[&str] = &[
    "nism",
    "io.github.tuzkituan.nism",
    // Base system
    "base",
    "filesystem",
    "glibc",
    "libc6",
    "bash",
    "coreutils",
    "util-linux",
    "systemd",
    "systemd-*",
    "udev",
    "dbus",
    "dbus-*",
    "polkit",
    "sudo",
    "shadow",
    "pam",
    "linux",
    "linux-lts",
    "linux-zen",
    "linux-hardened",
    "linux-firmware",
    "linux-firmware-*",
    "linux-image-*",
    "linux-generic*",
    "kernel",
    "kernel-*",
    "grub",
    "grub2-*",
    "grub-*",
    "efibootmgr",
    "shim*",
    "systemd-boot*",
    "mkinitcpio",
    "dracut",
    "initramfs-tools",
    "btrfs-progs",
    "e2fsprogs",
    "xfsprogs",
    "dosfstools",
    // Package tools
    "pacman",
    "pacman-mirrorlist",
    "archlinux-keyring",
    "apt",
    "dpkg",
    "dnf",
    "dnf5",
    "rpm",
    "flatpak",
    "pkexec",
    // Hardware and sessions
    "mesa",
    "mesa-*",
    "networkmanager",
    "NetworkManager",
    "network-manager",
    "wpa_supplicant",
    "iwd",
    "pipewire",
    "pipewire-*",
    "wireplumber",
    "xorg-server",
    "xorg-xwayland",
    "xwayland",
    "xorg-x11-server-Xwayland",
    "nvidia",
    "nvidia-*",
    // Desktops
    "gnome-shell",
    "gnome-session",
    "gnome-settings-daemon",
    "gnome-control-center",
    "mutter",
    "gdm",
    "gdm3",
    "nautilus",
    "xdg-desktop-portal",
    "xdg-desktop-portal-*",
    "plasma-workspace",
    "plasma-desktop",
    "kwin",
    "sddm",
    "plasma-login-manager",
    "xfce4-session",
    "xfwm4",
    "lightdm",
    "cinnamon",
    "muffin",
    "ubuntu-desktop",
    "ubuntu-desktop-minimal",
    "gnome-core",
    "task-gnome-desktop",
];

pub fn protected(name: &str) -> bool {
    PROTECTED.iter().any(|p| match p.strip_suffix('*') {
        Some(prefix) => name.starts_with(prefix),
        None => name == *p,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists() {
        assert_eq!(extra("org.gnome.Chess"), Some(GAME));
        assert_eq!(extra("org.gnome.Nautilus"), None);
        assert!(protected("systemd-libs"));
        assert!(protected("gnome-shell"));
        assert!(!protected("gnome-shell-extension-appindicator"));
        assert!(!protected("gnome-weather"));
        assert!(is_spare_browser(
            "org.gnome.Epiphany",
            ["firefox", "org.gnome.Epiphany"].into_iter()
        ));
        assert!(!is_spare_browser(
            "org.gnome.Epiphany",
            ["org.gnome.Epiphany"].into_iter()
        ));
    }

    #[test]
    fn hint_text() {
        assert_eq!(Hint::Unused { days: 200 }.text(), "Not opened in 6 months");
        assert_eq!(Hint::Unused { days: 45 }.text(), "Not opened in 45 days");
    }
}
