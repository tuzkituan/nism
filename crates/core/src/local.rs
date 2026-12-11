//! Apps in the home folder that no package manager knows: AppImages and
//! programs unpacked or built by hand, found through their launchers.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::{Local, Package, Source, apps};

pub fn list(packages: &[Package]) -> Vec<Package> {
    let home = home();
    let owned: HashSet<&str> = packages
        .iter()
        .flat_map(|p| &p.desktop_files)
        .filter_map(|f| f.file_stem()?.to_str())
        .collect();
    let mut out = Vec::new();
    for (id, launcher) in apps::desktop_files(&apps::user_data().join("applications")) {
        // A copy of a packaged launcher (say, Steam with an extra variable) is not an app of its own.
        if owned.contains(id.as_str()) {
            continue;
        }
        let Some(entry) = fs::read_to_string(&launcher).ok().and_then(|t| apps::parse(&t)) else {
            continue;
        };
        let Some(program) = entry.exec.as_deref().and_then(program_path) else {
            continue;
        };
        if !entry.shown || !program.starts_with(&home) {
            continue;
        }
        let appimage = program.extension().is_some_and(|e| e.eq_ignore_ascii_case("appimage"));
        let folder = if appimage { None } else { own_folder(&program, &home) };
        let size = match &folder {
            Some(dir) => dir_size(dir),
            None => fs::metadata(&program).map_or(0, |m| m.len()),
        };
        let icons = if appimage {
            icon_files(entry.icon.as_deref(), &home)
        } else {
            Vec::new()
        };
        out.push(Package {
            source: if appimage { Source::AppImage } else { Source::Local },
            installed: fs::metadata(&program)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs()),
            name: id,
            version: String::new(),
            summary: program.display().to_string(),
            size,
            explicit: true,
            protected: false,
            user: true,
            desktop_files: vec![launcher.clone()],
            local: Some(Local {
                program,
                folder,
                launcher,
                icons,
            }),
        });
    }
    out
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// The program an `Exec=` line runs: skips `env` and `VAR=value`, honours
/// quotes, and looks bare names up in PATH.
fn program_path(exec: &str) -> Option<PathBuf> {
    let mut rest = exec.trim();
    loop {
        let (token, tail) = if let Some(q) = rest.strip_prefix('"') {
            let end = q.find('"')?;
            (&q[..end], &q[end + 1..])
        } else {
            rest.split_once(char::is_whitespace).unwrap_or((rest, ""))
        };
        rest = tail.trim_start();
        if token == "env" || (token.contains('=') && !token.starts_with('/')) {
            continue;
        }
        if token.is_empty() {
            return None;
        }
        let path = PathBuf::from(token);
        if path.is_absolute() {
            return Some(path);
        }
        return std::env::var_os("PATH")?
            .to_str()?
            .split(':')
            .map(|d| Path::new(d).join(token))
            .find(|p| p.is_file());
    }
}

/// The folder an app was unpacked into (`~/.local/share/fluxcode`), when it has one of its own.
fn own_folder(program: &Path, home: &Path) -> Option<PathBuf> {
    let roots = [".local/share", ".local/opt", ".local/lib", "opt", "Applications"].map(|r| home.join(r));
    let mut dir = program.parent()?;
    loop {
        let parent = dir.parent()?;
        if roots.iter().any(|r| r == parent) {
            return Some(dir.to_path_buf());
        }
        if parent == home || !parent.starts_with(home) {
            return None;
        }
        dir = parent;
    }
}

fn dir_size(dir: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            match e.metadata() {
                Ok(m) if m.is_dir() => stack.push(e.path()),
                Ok(m) => total += m.len(),
                Err(_) => {}
            }
        }
    }
    total
}

/// Icon files in the home folder for an AppImage's `Icon=` value.
fn icon_files(icon: Option<&str>, home: &Path) -> Vec<PathBuf> {
    let Some(icon) = icon else {
        return Vec::new();
    };
    let path = Path::new(icon);
    if path.is_absolute() {
        return if path.starts_with(home) && path.is_file() {
            vec![path.to_path_buf()]
        } else {
            Vec::new()
        };
    }
    let mut out = Vec::new();
    let mut stack = vec![apps::user_data().join("icons")];
    while let Some(d) = stack.pop() {
        let Ok(entries) = fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.file_stem().is_some_and(|s| s == icon) {
                out.push(p);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_exec() {
        assert_eq!(
            program_path("env MANGOHUD=1 /home/u/Applications/Epic.AppImage %u"),
            Some("/home/u/Applications/Epic.AppImage".into())
        );
        assert_eq!(
            program_path("\"/home/u/My Apps/x\" --flag %F"),
            Some("/home/u/My Apps/x".into())
        );
        assert_eq!(
            program_path("/home/u/.local/share/fluxcode/fluxcode %F"),
            Some("/home/u/.local/share/fluxcode/fluxcode".into())
        );
    }

    #[test]
    fn finds_own_folder() {
        let home = Path::new("/home/u");
        assert_eq!(
            own_folder(Path::new("/home/u/.local/share/fluxcode/bin/fluxcode"), home),
            Some("/home/u/.local/share/fluxcode".into())
        );
        assert_eq!(own_folder(Path::new("/home/u/.local/bin/nism"), home), None);
        assert_eq!(own_folder(Path::new("/home/u/projects/x/target/release/x"), home), None);
    }
}
