//! Working out what a removal takes with it, then doing it.

use std::collections::HashMap;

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
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub steps: Vec<Step>,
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

    /// Asks for the password once per package manager. Blocks.
    pub fn run(&self) -> Result<(), String> {
        for s in &self.steps {
            match (s.source, s.cleanup) {
                (Source::Pacman, _) => run::privileged(&pacman::remove_args(&s.targets))?,
                (Source::Apt, false) => run::privileged(&dpkg::remove_args(&s.targets))?,
                (Source::Apt, true) => run::privileged(
                    &["env", "DEBIAN_FRONTEND=noninteractive", "apt-get", "autoremove", "-y"].map(String::from),
                )?,
                (Source::Dnf, false) => run::privileged(&rpm::remove_args(&s.targets))?,
                (Source::Dnf, true) => run::privileged(&["dnf", "autoremove", "-y"].map(String::from))?,
                (Source::Flatpak, _) => run::plain("flatpak", &flatpak::remove_args(s.user, &s.targets))?,
            }
        }
        Ok(())
    }
}

/// What removing these packages (indexes into `inv.packages`) would take.
/// Err explains in plain words why it can't be done.
pub fn plan(inv: &Inventory, targets: &[usize]) -> Result<Plan, String> {
    let mut groups: Vec<((Source, bool), Vec<String>)> = Vec::new();
    for &i in targets {
        let p = &inv.packages[i];
        if p.protected {
            return Err(format!("{} is needed by the system.", p.name));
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
    let mut plan = Plan::default();
    for ((source, user), names) in groups {
        let preview = match source {
            Source::Pacman => pacman::preview(&names),
            Source::Apt => dpkg::preview(&names, &|n| info.get(&(Source::Apt, n)).is_some_and(|i| i.2)),
            Source::Dnf => rpm::preview(&names),
            Source::Flatpak => Ok(names.clone()),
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
        }],
    }
}
