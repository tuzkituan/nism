//! Flatpak apps, per-user and system-wide.

use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use crate::{Package, Source, run};

pub fn list() -> Vec<Package> {
    let lines = run::lines(
        "flatpak",
        &[
            "list",
            "--app",
            "--columns=application,name,version,size,installation,description",
        ],
    );
    let mut out = parse(&lines);
    for p in &mut out {
        let base = base(p.user);
        p.desktop_files = vec![base.join(format!("exports/share/applications/{}.desktop", p.name))];
        p.installed = std::fs::metadata(base.join("app").join(&p.name))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs());
    }
    out
}

fn base(user: bool) -> PathBuf {
    if user {
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"));
        data.join("flatpak")
    } else {
        PathBuf::from("/var/lib/flatpak")
    }
}

fn parse(lines: &[String]) -> Vec<Package> {
    lines
        .iter()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let [id, name, version, size, installation, rest @ ..] = f.as_slice() else {
                return None;
            };
            Some(Package {
                source: Source::Flatpak,
                name: id.to_string(),
                version: version.to_string(),
                // The display name leads; the description follows when there is one.
                summary: match rest.first().filter(|d| !d.is_empty()) {
                    Some(d) => d.to_string(),
                    None => name.to_string(),
                },
                size: parse_size(size),
                installed: None,
                explicit: true,
                protected: false,
                user: *installation == "user",
                desktop_files: Vec::new(),
                local: None,
            })
        })
        .collect()
}

/// Flatpak prints sizes like `597.8 MB` (powers of 1000).
fn parse_size(s: &str) -> u64 {
    let s = s.replace('\u{a0}', " ");
    let (num, unit) = s.trim().split_once(' ').unwrap_or((s.trim(), "B"));
    let n: f64 = num.parse().unwrap_or(0.0);
    let mult = match unit {
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        _ => 1.0,
    };
    (n * mult) as u64
}

pub fn remove_args(user: bool, names: &[String]) -> Vec<String> {
    let scope = if user { "--user" } else { "--system" };
    let mut args: Vec<String> = ["uninstall", "-y", "--noninteractive", scope].map(String::from).into();
    args.extend(names.iter().cloned());
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_list() {
        let lines = [
            "com.discordapp.Discord\tDiscord\t1.0.173\t597.8 MB\tsystem\tTalk, play, hang out".to_string(),
            "org.example.App\tExample\t\t1.2 GB\tuser\t".into(),
        ];
        let p = parse(&lines);
        assert_eq!(p[0].size, 597_800_000);
        assert_eq!(p[0].summary, "Talk, play, hang out");
        assert!(!p[0].user);
        assert_eq!(p[1].summary, "Example");
        assert!(p[1].user);
        assert_eq!(parse_size("14.1\u{a0}kB"), 14_100);
    }
}
