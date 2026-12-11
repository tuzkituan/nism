//! When apps were last opened, from GNOME Shell's own record.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use crate::Hint;

const DAY: u64 = 86_400;
/// Not opened in this long counts as unused.
const UNUSED_AFTER: u64 = 90 * DAY;
/// Never opened only counts once GNOME has been watching (and the app installed) this long.
const NEVER_AFTER: u64 = 30 * DAY;

#[derive(Clone, Debug)]
pub struct Usage {
    last_seen: HashMap<String, u64>,
    /// When GNOME started keeping track.
    since: u64,
}

impl Usage {
    /// None when not on GNOME or it hasn't written the file yet.
    pub fn load() -> Option<Self> {
        let dir = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"))
            .join("gnome-shell");
        let text = std::fs::read_to_string(dir.join("application_state")).ok()?;
        let since = std::fs::metadata(&dir)
            .and_then(|m| m.created())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())?;
        Some(Self {
            last_seen: parse(&text),
            since,
        })
    }

    pub fn hint(&self, app_id: &str, installed: Option<u64>, now: u64) -> Option<Hint> {
        match self.last_seen.get(&format!("{app_id}.desktop")) {
            Some(&seen) if now.saturating_sub(seen) > UNUSED_AFTER => Some(Hint::Unused {
                days: (now - seen) / DAY,
            }),
            Some(_) => None,
            None => {
                let watched_from = self.since.max(installed.unwrap_or(0));
                (now.saturating_sub(watched_from) > NEVER_AFTER).then_some(Hint::NeverOpened)
            }
        }
    }
}

/// Reads `<application id="org.gnome.Nautilus.desktop" ... last-seen="1700000000"/>`.
fn parse(text: &str) -> HashMap<String, u64> {
    text.split("<application ")
        .skip(1)
        .filter_map(|el| {
            let el = el.split('>').next()?;
            let id = attr(el, "id")?;
            let seen = attr(el, "last-seen")?.parse().ok()?;
            Some((id.to_string(), seen))
        })
        .collect()
}

fn attr<'a>(el: &'a str, name: &str) -> Option<&'a str> {
    let start = el
        .find(&format!(" {name}=\""))
        .map(|i| i + name.len() + 3)
        .or_else(|| el.starts_with(&format!("{name}=\"")).then_some(name.len() + 2))?;
    let len = el[start..].find('"')?;
    Some(&el[start..start + len])
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    #[test]
    fn hints() {
        let xml = "<?xml version=\"1.0\"?>\n<application-state>\n  <context id=\"\">\n    \
                   <application id=\"org.gnome.Nautilus.desktop\" open-window-count=\"0\" score=\"12\" last-seen=\"1799990000\"/>\n    \
                   <application id=\"org.gnome.Maps.desktop\" score=\"1\" last-seen=\"1780000000\"/>\n  </context>\n</application-state>\n";
        let u = Usage {
            last_seen: parse(xml),
            since: NOW - 365 * DAY,
        };
        assert_eq!(u.hint("org.gnome.Nautilus", None, NOW), None);
        assert_eq!(u.hint("org.gnome.Maps", None, NOW), Some(Hint::Unused { days: 231 }));
        assert_eq!(u.hint("org.gnome.Weather", None, NOW), Some(Hint::NeverOpened));
        // Installed last week: too soon to say.
        assert_eq!(u.hint("org.gnome.Weather", Some(NOW - 7 * DAY), NOW), None);
    }
}
