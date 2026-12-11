//! Arch: reads the local database directly, removes with `pacman -Rns`.

use std::fs;
use std::path::{Path, PathBuf};

use crate::{Package, Source, run};

const DB: &str = "/var/lib/pacman/local";

pub fn list() -> Option<Vec<Package>> {
    let dirs = fs::read_dir(DB).ok()?;
    let mut out = Vec::new();
    for dir in dirs.flatten() {
        let path = dir.path();
        let Ok(desc) = fs::read_to_string(path.join("desc")) else {
            continue;
        };
        let Some(mut pkg) = parse_desc(&desc) else {
            continue;
        };
        if let Ok(files) = fs::read_to_string(path.join("files")) {
            pkg.desktop_files = desktop_files(&files);
        }
        out.push(pkg);
    }
    Some(out)
}

fn parse_desc(text: &str) -> Option<Package> {
    let mut pkg = Package {
        source: Source::Pacman,
        name: String::new(),
        version: String::new(),
        summary: String::new(),
        size: 0,
        installed: None,
        explicit: true,
        protected: false,
        user: false,
        desktop_files: Vec::new(),
        local: None,
    };
    let mut lines = text.lines();
    while let Some(key) = lines.next() {
        if !key.starts_with('%') {
            continue;
        }
        // A value runs to the next blank line; only the first line matters here.
        let mut value = String::new();
        for (n, l) in lines.by_ref().enumerate() {
            if l.is_empty() {
                break;
            }
            if n == 0 {
                value = l.to_string();
            }
        }
        match key {
            "%NAME%" => pkg.name = value,
            "%VERSION%" => pkg.version = value,
            "%DESC%" => pkg.summary = value,
            "%SIZE%" => pkg.size = value.parse().unwrap_or(0),
            "%INSTALLDATE%" => pkg.installed = value.parse().ok(),
            // Absent for packages installed explicitly.
            "%REASON%" => pkg.explicit = value != "1",
            _ => {}
        }
    }
    (!pkg.name.is_empty()).then_some(pkg)
}

fn desktop_files(files: &str) -> Vec<PathBuf> {
    files
        .lines()
        .filter(|l| l.starts_with("usr/share/applications/") && l.ends_with(".desktop"))
        .map(|l| Path::new("/").join(l))
        .collect()
}

pub fn leftovers() -> Vec<String> {
    run::lines("pacman", &["-Qdtq"])
}

/// Everything `pacman -Rns` would remove, or why it can't.
pub fn preview(names: &[String]) -> Result<Vec<String>, String> {
    let mut args = vec!["-Rs", "--print", "--print-format", "%n"];
    args.extend(names.iter().map(String::as_str));
    let out = run::output("pacman", &args).ok_or("pacman is not available")?;
    if out.status.success() {
        return Ok(run::text_lines(&out.stdout));
    }
    // The dependency lines go to stdout, the error line to stderr.
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    let needed_by = needed_by(&text);
    if needed_by.is_empty() {
        Err(text.trim().to_string())
    } else {
        Err(format!("Other software needs it: {}", run::short_list(&needed_by)))
    }
}

/// Parses `:: removing gtk4 breaks dependency 'gtk4' required by baobab`.
fn needed_by(stderr: &str) -> Vec<String> {
    let mut out: Vec<String> = stderr
        .lines()
        .filter_map(|l| l.split_once(" required by ").map(|(_, by)| by.trim().to_string()))
        .collect();
    out.sort();
    out.dedup();
    out
}

pub fn remove_args(names: &[String]) -> Vec<String> {
    let mut args: Vec<String> = ["pacman", "-Rns", "--noconfirm"].map(String::from).into();
    args.extend(names.iter().cloned());
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_desc() {
        let desc = "%NAME%\ngnome-weather\n\n%VERSION%\n50.0-2\n\n%DESC%\nWeather\n\n%INSTALLDATE%\n1796952329\n\n\
                    %SIZE%\n811253\n\n%DEPENDS%\ngtk4\nlibadwaita\n\n%REASON%\n1\n\n";
        let p = parse_desc(desc).unwrap();
        assert_eq!(p.name, "gnome-weather");
        assert_eq!(p.version, "50.0-2");
        assert_eq!(p.summary, "Weather");
        assert_eq!(p.size, 811253);
        assert_eq!(p.installed, Some(1796952329));
        assert!(!p.explicit);
    }

    #[test]
    fn explicit_without_reason() {
        let p = parse_desc("%NAME%\nfoo\n\n%DEPENDS%\na\nb\n\n").unwrap();
        assert!(p.explicit);
    }

    #[test]
    fn finds_desktop_files() {
        let files = "%FILES%\nusr/\nusr/share/applications/\nusr/share/applications/org.gnome.Weather.desktop\n";
        assert_eq!(
            desktop_files(files),
            [PathBuf::from("/usr/share/applications/org.gnome.Weather.desktop")]
        );
    }

    #[test]
    fn parses_needed_by() {
        let err = "error: failed to prepare transaction (could not satisfy dependencies)\n\
                   :: removing gtk4 breaks dependency 'gtk4' required by baobab\n\
                   :: removing gtk4 breaks dependency 'gtk4' required by decibels\n";
        assert_eq!(needed_by(err), ["baobab", "decibels"]);
    }
}
