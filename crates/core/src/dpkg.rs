//! Debian and Ubuntu: reads dpkg's status file, removes with apt-get.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use crate::{Package, Source, run};

const STATUS: &str = "/var/lib/dpkg/status";
const EXTENDED: &str = "/var/lib/apt/extended_states";
const INFO: &str = "/var/lib/dpkg/info";

pub fn list() -> Option<Vec<Package>> {
    let status = fs::read_to_string(STATUS).ok()?;
    let auto = auto_installed(&fs::read_to_string(EXTENDED).unwrap_or_default());
    let mut out = parse_status(&status, &auto);
    for p in &mut out {
        // Multi-arch packages keep their file list under name:arch.
        let list = [
            format!("{INFO}/{}.list", p.name),
            format!("{INFO}/{}:{}.list", p.name, arch()),
        ]
        .into_iter()
        .find(|f| fs::metadata(f).is_ok());
        if let Some(list) = list {
            if let Ok(text) = fs::read_to_string(&list) {
                p.desktop_files = text
                    .lines()
                    .filter(|l| l.starts_with("/usr/share/applications/") && l.ends_with(".desktop"))
                    .map(PathBuf::from)
                    .collect();
            }
            p.installed = fs::metadata(&list)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs());
        }
    }
    Some(out)
}

fn arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "x86" => "i386",
        other => other,
    }
}

fn paragraphs(text: &str) -> impl Iterator<Item = Vec<(&str, &str)>> {
    text.split("\n\n").map(|para| {
        para.lines()
            .filter(|l| !l.starts_with(' '))
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k, v.trim()))
            .collect()
    })
}

fn field<'a>(para: &[(&str, &'a str)], key: &str) -> Option<&'a str> {
    para.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

fn auto_installed(text: &str) -> HashSet<String> {
    paragraphs(text)
        .filter(|p| field(p, "Auto-Installed") == Some("1"))
        .filter_map(|p| field(&p, "Package").map(String::from))
        .collect()
}

fn parse_status(text: &str, auto: &HashSet<String>) -> Vec<Package> {
    paragraphs(text)
        .filter(|p| field(p, "Status") == Some("install ok installed"))
        .filter_map(|p| {
            let name = field(&p, "Package")?.to_string();
            let priority = field(&p, "Priority").unwrap_or("");
            Some(Package {
                source: Source::Apt,
                version: field(&p, "Version").unwrap_or("").into(),
                summary: field(&p, "Description").unwrap_or("").into(),
                size: field(&p, "Installed-Size")
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0)
                    * 1024,
                installed: None,
                explicit: !auto.contains(&name),
                protected: field(&p, "Essential") == Some("yes") || matches!(priority, "required" | "important"),
                user: false,
                desktop_files: Vec::new(),
                local: None,
                name,
            })
        })
        .collect()
}

pub fn leftovers() -> Vec<String> {
    run::output("apt-get", &["-s", "autoremove"]).map_or_else(Vec::new, |o| removed(&run::text_lines(&o.stdout)))
}

/// Names from apt-get simulation lines like `Remv gnome-chess [1:46.0-1]`.
fn removed(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter_map(|l| l.strip_prefix("Remv "))
        .filter_map(|l| l.split_whitespace().next())
        .map(|n| n.split(':').next().unwrap_or(n).to_string())
        .collect()
}

/// Everything apt would remove, or why it can't. apt removes packages that
/// depend on the target too; when one of those was installed on purpose,
/// refuse instead.
pub fn preview(names: &[String], explicit: &dyn Fn(&str) -> bool) -> Result<Vec<String>, String> {
    let mut args = vec!["-s", "remove", "--autoremove"];
    args.extend(names.iter().map(String::as_str));
    let out = run::output("apt-get", &args).ok_or("apt-get is not available")?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let all = removed(&run::text_lines(&out.stdout));
    let needed_by: Vec<&str> = all
        .iter()
        .map(String::as_str)
        .filter(|n| !names.iter().any(|t| t == n) && explicit(n))
        .collect();
    if needed_by.is_empty() {
        Ok(all)
    } else {
        Err(format!("Other software needs it: {}", run::short_list(&needed_by)))
    }
}

pub fn remove_args(names: &[String]) -> Vec<String> {
    let mut args: Vec<String> = [
        "env",
        "DEBIAN_FRONTEND=noninteractive",
        "apt-get",
        "remove",
        "--autoremove",
        "-y",
    ]
    .map(String::from)
    .into();
    args.extend(names.iter().cloned());
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_status() {
        let status = "Package: gnome-chess\nStatus: install ok installed\nPriority: optional\n\
                      Installed-Size: 2048\nVersion: 1:46.0-1\nDescription: simple chess game\n more text\n\n\
                      Package: bash\nStatus: install ok installed\nEssential: yes\nPriority: required\n\
                      Installed-Size: 10\nVersion: 5.2\nDescription: shell\n\n\
                      Package: old\nStatus: deinstall ok config-files\nVersion: 1\n";
        let auto = auto_installed("Package: bash\nArchitecture: amd64\nAuto-Installed: 1\n");
        let pkgs = parse_status(status, &auto);
        assert_eq!(pkgs.len(), 2);
        assert_eq!(pkgs[0].name, "gnome-chess");
        assert_eq!(pkgs[0].size, 2048 * 1024);
        assert_eq!(pkgs[0].summary, "simple chess game");
        assert!(pkgs[0].explicit && !pkgs[0].protected);
        assert!(!pkgs[1].explicit && pkgs[1].protected);
    }

    #[test]
    fn reads_simulation() {
        let lines = [
            "NOTE: simulation".to_string(),
            "Remv gnome-chess [1:46.0-1]".into(),
            "Remv libfoo:amd64 [2]".into(),
        ];
        assert_eq!(removed(&lines), ["gnome-chess", "libfoo"]);
    }
}
