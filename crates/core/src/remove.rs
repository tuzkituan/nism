//! Working out what a removal takes with it, then doing it.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::data::{self, DataDir};
use crate::{Inventory, Source, dpkg, flatpak, pacman, rpm, run};

/// One package manager's share of a removal.
#[derive(Clone, Debug)]
pub struct Step {
    pub source: Source,
    user: bool,
    targets: Vec<String>,
    /// Everything that goes, with sizes: the targets and what only they used.
    pub removes: Vec<(String, u64)>,
    cleanup: bool,
    /// Files deleted directly, for AppImages and local apps.
    files: Vec<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub steps: Vec<Step>,
    /// Things the person should know before confirming, in plain words.
    pub notes: Vec<String>,
    /// Data the apps leave behind; deleted only when `delete_data` is set.
    pub data: Vec<DataDir>,
    pub delete_data: bool,
}

impl Plan {
    pub fn size(&self) -> u64 {
        self.steps.iter().flat_map(|s| &s.removes).map(|(_, n)| n).sum()
    }

    pub fn count(&self) -> usize {
        self.steps.iter().map(|s| s.removes.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// Package managers need root; files in the home folder don't.
    pub fn needs_password(&self) -> bool {
        self.steps
            .iter()
            .any(|s| matches!(s.source, Source::Pacman | Source::Apt | Source::Dnf))
    }

    pub fn data_size(&self) -> u64 {
        self.data.iter().map(|d| d.size).sum()
    }

    /// Asks for the password once per package manager. Blocks.
    pub fn run(&self) -> Result<(), String> {
        let data = if self.delete_data { self.data.as_slice() } else { &[] };
        // Root-owned data goes in the same password prompt as the package removal.
        let mut root: Vec<String> = data
            .iter()
            .filter(|d| d.root)
            .map(|d| d.path.display().to_string())
            .collect();
        let mut privileged = |args: &[String]| run::privileged_then_remove(args, &std::mem::take(&mut root));
        for s in &self.steps {
            match (s.source, s.cleanup) {
                (Source::Pacman, _) => privileged(&pacman::remove_args(&s.targets))?,
                (Source::Apt, false) => privileged(&dpkg::remove_args(&s.targets))?,
                (Source::Apt, true) => privileged(
                    &["env", "DEBIAN_FRONTEND=noninteractive", "apt-get", "autoremove", "-y"].map(String::from),
                )?,
                (Source::Dnf, false) => privileged(&rpm::remove_args(&s.targets))?,
                (Source::Dnf, true) => privileged(&["dnf", "autoremove", "-y"].map(String::from))?,
                (Source::Flatpak, _) => run::plain("flatpak", &flatpak::remove_args(s.user, &s.targets))?,
                (Source::AppImage | Source::Local, _) => {
                    for f in &s.files {
                        match std::fs::remove_file(f) {
                            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                                return Err(format!("{}: {e}", f.display()));
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        if !root.is_empty() {
            run::privileged_then_remove(&[], &root)?;
        }
        data::delete_user(data)
    }
}

/// Adds the data these packages leave behind to a plan, so the person can choose to delete it.
pub fn find_data(inv: &Inventory, targets: &[usize], plan: &mut Plan) {
    for &i in targets {
        for d in data::find(inv, i) {
            if !plan.data.contains(&d) {
                plan.data.push(d);
            }
        }
    }
}

/// What removing these packages (indexes into `inv.packages`) would take.
/// Err explains in plain words why it can't be done.
pub fn plan(inv: &Inventory, targets: &[usize]) -> Result<Plan, String> {
    let mut groups: Vec<((Source, bool), Vec<String>)> = Vec::new();
    let mut plan = Plan::default();
    for &i in targets {
        let p = &inv.packages[i];
        if p.protected {
            return Err(format!("{} is needed by the system.", p.name));
        }
        if let Some(local) = &p.local {
            let name = inv
                .apps
                .iter()
                .find(|a| a.package == i)
                .map_or(p.name.clone(), |a| a.name.clone());
            let (files, size) = if p.source == Source::AppImage {
                let mut files = vec![local.program.clone(), local.launcher.clone()];
                files.extend(local.icons.iter().cloned());
                (files, p.size)
            } else {
                let place = local.folder.as_ref().unwrap_or(&local.program);
                plan.notes.push(format!(
                    "{name}: only its launcher is removed. Its files stay in {}.",
                    place.display()
                ));
                (vec![local.launcher.clone()], 0)
            };
            plan.steps.push(Step {
                source: p.source,
                user: true,
                targets: vec![p.name.clone()],
                removes: vec![(name, size)],
                cleanup: false,
                files,
            });
            continue;
        }
        let key = (p.source, p.user);
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, names)) => names.push(p.name.clone()),
            None => groups.push((key, vec![p.name.clone()])),
        }
    }

    let info: HashMap<(Source, &str), (u64, bool, bool)> = inv
        .packages
        .iter()
        .map(|p| ((p.source, p.name.as_str()), (p.size, p.protected, p.explicit)))
        .collect();
    for ((source, user), names) in groups {
        let preview = match source {
            Source::Pacman => pacman::preview(&names),
            Source::Apt => dpkg::preview(&names, &|n| info.get(&(Source::Apt, n)).is_some_and(|i| i.2)),
            Source::Dnf => rpm::preview(&names),
            Source::Flatpak => Ok(names.clone()),
            // Handled above, one step each.
            Source::AppImage | Source::Local => continue,
        }
        .map_err(|e| format!("Can't remove {}. {e}", names.join(", ")))?;

        let mut removes = Vec::new();
        for n in preview {
            let (size, protected, _) = info.get(&(source, n.as_str())).copied().unwrap_or_default();
            if protected {
                return Err(format!(
                    "Removing {} would also remove {n}, which the system needs.",
                    names.join(", ")
                ));
            }
            removes.push((n, size));
        }
        plan.steps.push(Step {
            source,
            user,
            targets: names,
            removes,
            cleanup: false,
            files: Vec::new(),
        });
    }
    Ok(plan)
}

/// Removes the packages nothing needs anymore.
pub fn cleanup_plan(inv: &Inventory) -> Plan {
    let Some(first) = inv.leftovers.first() else {
        return Plan::default();
    };
    let removes: Vec<(String, u64)> = inv
        .leftovers
        .iter()
        .map(|&i| (inv.packages[i].name.clone(), inv.packages[i].size))
        .collect();
    Plan {
        steps: vec![Step {
            source: inv.packages[*first].source,
            user: false,
            targets: removes.iter().map(|(n, _)| n.clone()).collect(),
            removes,
            cleanup: true,
            files: Vec::new(),
        }],
        ..Plan::default()
    }
}
