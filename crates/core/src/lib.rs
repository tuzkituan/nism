//! What is installed, which of it looks safe to remove, and removing it.

mod advice;
mod apps;
mod data;
mod dpkg;
mod flatpak;
mod local;
mod pacman;
mod remove;
mod rpm;
mod run;
mod usage;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub use advice::Hint;
pub use data::DataDir;
pub use remove::{Plan, Step, cleanup_plan, find_data, plan};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Pacman,
    Apt,
    Dnf,
    Flatpak,
    /// An AppImage in the home folder.
    AppImage,
    /// A program unpacked or built into the home folder, with its own launcher.
    Local,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Pacman => "pacman",
            Source::Apt => "apt",
            Source::Dnf => "dnf",
            Source::Flatpak => "Flatpak",
            Source::AppImage => "AppImage",
            Source::Local => "Local app",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Package {
    pub source: Source,
    /// Package name, or the app ID for a Flatpak.
    pub name: String,
    pub version: String,
    pub summary: String,
    /// Installed size in bytes.
    pub size: u64,
    /// Unix time it was installed, when known.
    pub installed: Option<u64>,
    /// Installed on purpose rather than pulled in by something else.
    pub explicit: bool,
    /// Part of the system that must stay.
    pub protected: bool,
    /// A Flatpak in the per-user installation.
    pub user: bool,
    /// Desktop entries the package ships, as absolute paths.
    pub desktop_files: Vec<PathBuf>,
    /// Where an AppImage or local app lives; None for packages.
    pub local: Option<Local>,
}

#[derive(Clone, Debug)]
pub struct Local {
    /// The file the launcher runs.
    pub program: PathBuf,
    /// The folder the app was unpacked into, when it has one of its own.
    pub folder: Option<PathBuf>,
    pub launcher: PathBuf,
    /// Icons an AppImage integration put in the home folder.
    pub icons: Vec<PathBuf>,
}

/// An app with a launcher, and the package it came from.
#[derive(Clone, Debug)]
pub struct App {
    /// Desktop file ID without `.desktop`, e.g. `org.gnome.Weather`.
    pub id: String,
    pub name: String,
    pub comment: String,
    pub icon: Option<String>,
    pub package: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Inventory {
    pub packages: Vec<Package>,
    pub apps: Vec<App>,
    /// Packages nothing needs anymore, as indexes into `packages`.
    pub leftovers: Vec<usize>,
    usage: Option<usage::Usage>,
    /// Packages other software depends on: no removal hints for these.
    needed: HashSet<usize>,
}

impl Inventory {
    /// Reads everything installed. Takes a second or two; run it off the UI thread.
    pub fn scan() -> Self {
        let mut packages = Vec::new();
        let mut leftover_names = Vec::new();
        if let Some(list) = pacman::list() {
            packages.extend(list);
            leftover_names.extend(pacman::leftovers().into_iter().map(|n| (Source::Pacman, n)));
        } else if let Some(list) = dpkg::list() {
            packages.extend(list);
            leftover_names.extend(dpkg::leftovers().into_iter().map(|n| (Source::Apt, n)));
        } else if let Some(list) = rpm::list() {
            packages.extend(list);
            leftover_names.extend(rpm::leftovers().into_iter().map(|n| (Source::Dnf, n)));
        }
        packages.extend(flatpak::list());
        let local = local::list(&packages);
        packages.extend(local);
        for p in &mut packages {
            p.protected |= advice::protected(&p.name);
        }

        let index: HashMap<(Source, &str), usize> = packages
            .iter()
            .enumerate()
            .map(|(i, p)| ((p.source, p.name.as_str()), i))
            .collect();
        let leftovers = leftover_names
            .iter()
            .filter_map(|(s, n)| index.get(&(*s, n.as_str())).copied())
            .filter(|&i| !packages[i].protected)
            .collect();

        let apps = apps::find(&packages);
        let mut inv = Self {
            packages,
            apps,
            leftovers,
            usage: usage::Usage::load(),
            needed: HashSet::new(),
        };
        // Only suggest what can actually go: ask the package manager about
        // each hinted package and drop the hint when something needs it.
        let mut hinted: Vec<usize> = (0..inv.packages.len())
            .filter(|&i| inv.package_hint(i).is_some_and(|h| h.removable()))
            .chain(
                inv.apps
                    .iter()
                    .filter(|a| inv.app_hint(a).is_some_and(|h| h.removable()))
                    .map(|a| a.package),
            )
            .collect();
        hinted.sort_unstable();
        hinted.dedup();
        inv.needed = hinted.into_iter().filter(|&i| plan(&inv, &[i]).is_err()).collect();
        inv
    }

    /// Why an app looks safe to remove, or that it must stay.
    pub fn app_hint(&self, app: &App) -> Option<Hint> {
        let pkg = &self.packages[app.package];
        if pkg.protected {
            return Some(Hint::Protected);
        }
        if self.needed.contains(&app.package) {
            return None;
        }
        if let Some(reason) = advice::extra(&app.id).or_else(|| advice::extra(&pkg.name)) {
            return Some(Hint::Extra(reason));
        }
        if advice::is_spare_browser(&app.id, self.apps.iter().map(|a| a.id.as_str())) {
            return Some(Hint::Extra("A second web browser"));
        }
        self.usage.as_ref()?.hint(&app.id, pkg.installed, now())
    }

    /// The hint for a package: from its apps, or from the package name.
    pub fn package_hint(&self, i: usize) -> Option<Hint> {
        let pkg = &self.packages[i];
        if pkg.protected {
            return Some(Hint::Protected);
        }
        if self.needed.contains(&i) {
            return None;
        }
        let mut apps = self.apps.iter().filter(|a| a.package == i).peekable();
        if apps.peek().is_none() {
            return advice::extra(&pkg.name).map(Hint::Extra);
        }
        // A package is only as removable as its most used app.
        let hints: Vec<_> = apps.map(|a| self.app_hint(a)).collect();
        if hints.iter().any(Option::is_none) {
            return None;
        }
        hints.into_iter().flatten().min_by_key(Hint::rank)
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
