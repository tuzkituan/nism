//! Fedora: lists with rpm, removes with dnf.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::{Package, Source, run};

const FORMAT: &str = "%{NAME}\t%{VERSION}-%{RELEASE}\t%{SIZE}\t%{INSTALLTIME}\t%{SUMMARY}\n";

pub fn list() -> Option<Vec<Package>> {
    let out = run::output("rpm", &["-qa", "--qf", FORMAT])?;
    if !out.status.success() {
        return None;
    }
    // Works with dnf 4 and 5; without it every package counts as chosen.
    let chosen: HashSet<String> = run::lines("dnf", &["repoquery", "--userinstalled", "--qf", "%{name}\n"])
        .into_iter()
        .collect();
    let mut pkgs = parse(&run::text_lines(&out.stdout), &chosen);
    let paths: Vec<PathBuf> = desktop_paths();
    for (path, owner) in paths.iter().zip(owners(&paths)) {
        if let Some(p) = owner.and_then(|o| pkgs.iter_mut().find(|p| p.name == o)) {
            p.desktop_files.push(path.clone());
        }
    }
    Some(pkgs)
}

fn parse(lines: &[String], chosen: &HashSet<String>) -> Vec<Package> {
    lines
        .iter()
        .filter_map(|l| {
            let mut f = l.splitn(5, '\t');
            let name = f.next()?.to_string();
            // Imported signing keys show up as packages.
            if name == "gpg-pubkey" {
                return None;
            }
            Some(Package {
                source: Source::Dnf,
                version: f.next()?.into(),
                size: f.next()?.parse().unwrap_or(0),
                installed: f.next()?.parse().ok(),
                summary: f.next().unwrap_or("").into(),
                explicit: chosen.is_empty() || chosen.contains(&name),
                protected: false,
                user: false,
                desktop_files: Vec::new(),
                local: None,
                name,
            })
        })
        .collect()
}

fn desktop_paths() -> Vec<PathBuf> {
    std::fs::read_dir("/usr/share/applications")
        .map(|d| {
            d.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
                .collect()
        })
        .unwrap_or_default()
}

/// The owning package of each path, in order.
fn owners(paths: &[PathBuf]) -> Vec<Option<String>> {
    let mut args = vec!["-qf", "--qf", "%{NAME}\n"];
    args.extend(paths.iter().filter_map(|p| p.to_str()));
    let lines = run::output("rpm", &args).map_or_else(Vec::new, |o| run::text_lines(&o.stdout));
    if lines.len() == paths.len() {
        return lines.into_iter().map(|l| (!l.contains(' ')).then_some(l)).collect();
    }
    // A file owned twice prints two lines; ask one at a time.
    paths.iter().map(|p| owner(p)).collect()
}

fn owner(path: &Path) -> Option<String> {
    run::lines("rpm", &["-qf", "--qf", "%{NAME}\n", path.to_str()?])
        .into_iter()
        .next()
}

pub fn leftovers() -> Vec<String> {
    run::lines("dnf", &["repoquery", "--unneeded", "--qf", "%{name}\n"])
}

/// dnf removes what depends on the target; refuse when something does.
pub fn preview(names: &[String]) -> Result<Vec<String>, String> {
    let mut args = vec!["-e", "--test"];
    args.extend(names.iter().map(String::as_str));
    let out = run::output("rpm", &args).ok_or("rpm is not available")?;
    if out.status.success() {
        return Ok(names.to_vec());
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    let needed_by = needed_by(&stderr);
    if needed_by.is_empty() {
        Err(stderr.trim().to_string())
    } else {
        Err(format!("Other software needs it: {}", run::short_list(&needed_by)))
    }
}

/// Parses `\tgtk4 is needed by (installed) baobab-48.0-1.fc42.x86_64`.
fn needed_by(stderr: &str) -> Vec<String> {
    let mut out: Vec<String> = stderr
        .lines()
        .filter_map(|l| {
            l.split_once(" is needed by (installed) ")
                .map(|(_, by)| strip_nevra(by.trim()))
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// `baobab-48.0-1.fc42.x86_64` to `baobab`.
fn strip_nevra(s: &str) -> String {
    let mut parts: Vec<&str> = s.rsplitn(3, '-').collect();
    if parts.len() == 3 {
        parts.pop().unwrap_or(s).to_string()
    } else {
        s.to_string()
    }
}

pub fn remove_args(names: &[String]) -> Vec<String> {
    let mut args: Vec<String> = ["dnf", "remove", "-y"].map(String::from).into();
    args.extend(names.iter().cloned());
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_query() {
        let lines = [
            "gnome-chess\t48.0-1.fc42\t3000\t1700000000\tChess game".to_string(),
            "gpg-pubkey\t1-2\t0\t0\tkey".into(),
        ];
        let chosen = HashSet::from(["gnome-chess".to_string()]);
        let p = parse(&lines, &chosen);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].size, 3000);
        assert_eq!(p[0].installed, Some(1700000000));
        assert!(p[0].explicit);
    }

    #[test]
    fn parses_needed_by() {
        let err = "error: Failed dependencies:\n\tgtk4 is needed by (installed) baobab-48.0-1.fc42.x86_64\n\
                   \tgtk4 is needed by (installed) gnome-text-editor-48.1-1.fc42.x86_64\n";
        assert_eq!(needed_by(err), ["baobab", "gnome-text-editor"]);
    }
}
