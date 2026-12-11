use std::process::{Command, Output};

/// Runs a command with English output, so it can be parsed. None if it can't start.
pub fn output(program: &str, args: &[&str]) -> Option<Output> {
    Command::new(program).args(args).env("LC_ALL", "C").output().ok()
}

/// Non-empty stdout lines of a command that succeeded.
pub fn lines(program: &str, args: &[&str]) -> Vec<String> {
    match output(program, args) {
        Some(o) if o.status.success() => text_lines(&o.stdout),
        _ => Vec::new(),
    }
}

pub fn text_lines(bytes: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

/// Runs a change as root through polkit, returning stderr on failure.
pub fn privileged(args: &[String]) -> Result<(), String> {
    let out = Command::new("pkexec")
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| format!("pkexec: {e}"))?;
    match out.status.code() {
        Some(0) => Ok(()),
        // pkexec: dialog dismissed or not authorized.
        Some(126 | 127) => Err("Cancelled".into()),
        _ => Err(last_lines(&out)),
    }
}

/// Runs a change as root, then deletes `paths`, behind one password prompt.
/// With no command, only deletes.
pub fn privileged_then_remove(args: &[String], paths: &[String]) -> Result<(), String> {
    if paths.is_empty() {
        return privileged(args);
    }
    let rm = format!(
        "rm -rf -- {}",
        paths.iter().map(|p| quote(p)).collect::<Vec<_>>().join(" ")
    );
    let script = if args.is_empty() {
        rm
    } else {
        format!(
            "{} && {rm}",
            args.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ")
        )
    };
    privileged(&["sh".to_string(), "-c".to_string(), script])
}

/// Single-quotes a word for sh.
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Runs a change as the user (Flatpak asks polkit by itself).
pub fn plain(program: &str, args: &[String]) -> Result<(), String> {
    let out = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(last_lines(&out))
    }
}

fn last_lines(out: &Output) -> String {
    let mut lines = text_lines(&out.stderr);
    if lines.is_empty() {
        lines = text_lines(&out.stdout);
    }
    let start = lines.len().saturating_sub(4);
    lines[start..].join("\n")
}

/// `a, b, c, d, e and 12 others`.
pub fn short_list<S: AsRef<str>>(names: &[S]) -> String {
    const SHOWN: usize = 5;
    let head: Vec<&str> = names.iter().take(SHOWN).map(AsRef::as_ref).collect();
    match names.len().saturating_sub(SHOWN) {
        0 => head.join(", "),
        1 => format!("{} and 1 other", head.join(", ")),
        n => format!("{} and {n} others", head.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes() {
        assert_eq!(quote("/var/lib/way droid"), "'/var/lib/way droid'");
        assert_eq!(quote("it's"), "'it'\\''s'");
    }
}
