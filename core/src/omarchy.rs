use crate::protocol::{Action, Item};
use serde::Deserialize;
use indexmap::IndexMap;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const CONDITION_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Entry {
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub when: Option<String>,
    #[serde(default)]
    pub checked: Option<String>,
    #[serde(default, rename = "iconFont")]
    pub icon_font: Option<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
}

pub fn strip_jsonc(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if c == '\\' {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
            out.push(c);
        } else if c == '/' && chars.peek() == Some(&'/') {
            for skipped in chars.by_ref() {
                if skipped == '\n' {
                    out.push('\n');
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    remove_trailing_commas(&out)
}

fn remove_trailing_commas(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 1;
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
            out.push(c);
        } else if c == ',' {
            let next = chars[i + 1..].iter().find(|ch| !ch.is_whitespace());
            if !matches!(next, Some('}') | Some(']')) {
                out.push(c);
            }
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

pub fn parse(raw: &str) -> IndexMap<String, Entry> {
    serde_json::from_str::<IndexMap<String, serde_json::Value>>(&strip_jsonc(raw))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(id, value)| serde_json::from_value::<Entry>(value).ok().map(|entry| (id, entry)))
        .collect()
}

pub fn load(default_path: &Path, user_path: &Path) -> IndexMap<String, Entry> {
    let mut entries = std::fs::read_to_string(default_path).map(|raw| parse(&raw)).unwrap_or_default();
    if let Ok(raw) = std::fs::read_to_string(user_path) {
        entries.extend(parse(&raw));
    }
    entries
}

fn holds(condition: &str) -> bool {
    let Ok(mut child) = Command::new("bash")
        .args(["-c", condition])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if started.elapsed() < CONDITION_TIMEOUT => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn passing(conditions: &[(String, String)]) -> Vec<String> {
    std::thread::scope(|scope| {
        let handles: Vec<_> = conditions
            .chunks(conditions.len().div_ceil(8).max(1))
            .map(|chunk| scope.spawn(move || chunk.iter().filter(|(_, c)| holds(c)).map(|(key, _)| key.clone()).collect::<Vec<_>>()))
            .collect();
        handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    })
}

pub struct Evaluation {
    pub visible: Vec<String>,
    pub checked: Vec<String>,
}

pub fn evaluate(entries: &IndexMap<String, Entry>) -> Evaluation {
    let mut conditions: Vec<(String, String)> = Vec::new();
    for (id, entry) in entries {
        if let Some(when) = &entry.when {
            conditions.push((format!("when:{id}"), when.clone()));
        }
        if let Some(checked) = &entry.checked {
            conditions.push((format!("checked:{id}"), checked.clone()));
        }
    }
    let passed = passing(&conditions);
    let holds = |prefix: &str, id: &str| passed.iter().any(|key| key.strip_prefix(prefix) == Some(id));
    Evaluation {
        visible: entries.iter().filter(|(id, e)| e.when.is_none() || holds("when:", id)).map(|(id, _)| id.clone()).collect(),
        checked: entries.keys().filter(|id| holds("checked:", id)).cloned().collect(),
    }
}

#[cfg(test)]
pub fn visible_ids(entries: &IndexMap<String, Entry>) -> Vec<String> {
    evaluate(entries).visible
}

const CONFIRM: &[&str] = &["system.logout", "system.reboot", "system.shutdown", "system.hibernate"];

fn needs_confirmation(id: &str, entry: &Entry) -> bool {
    entry.action.is_some() && (CONFIRM.contains(&id) || id.starts_with("remove.") || entry.label.contains("Reset"))
}

#[cfg(test)]
pub fn items(entries: &IndexMap<String, Entry>, visible: &[String]) -> Vec<Item> {
    items_with(entries, visible, &[])
}

pub fn items_with(entries: &IndexMap<String, Entry>, visible: &[String], checked: &[String]) -> Vec<Item> {
    let has_children = |id: &str| entries.keys().any(|other| other.len() > id.len() && other.starts_with(id) && other.as_bytes()[id.len()] == b'.');
    let label = |id: &str| entries.get(id).map(|e| e.label.clone()).unwrap_or_default();
    let mut out = Vec::new();
    for id in visible {
        let Some(entry) = entries.get(id) else { continue };
        if entry.label.is_empty() {
            continue;
        }
        let parts: Vec<&str> = id.split('.').collect();
        let ancestors: Vec<String> = (1..parts.len()).map(|n| label(&parts[..n].join("."))).collect();
        let ancestors_visible = (1..parts.len()).all(|n| visible.contains(&parts[..n].join(".")));
        if !ancestors_visible {
            continue;
        }
        let title = match ancestors.as_slice() {
            [] | [_] => entry.label.clone(),
            [.., parent] => format!("{parent} › {}", entry.label),
        };
        let mut path = vec!["Omarchy".to_string()];
        path.extend(ancestors.iter().take(ancestors.len().saturating_sub(1)).cloned());
        let (action, kind_label) = match (&entry.action, &entry.target) {
            _ if entry.provider.is_some() => (Action::Run { command: format!("omarchy-menu toggle {}", shell_quote(id)) }, "Omarchy Menu"),
            (Some(command), _) => (Action::Run { command: command.clone() }, "Omarchy"),
            (None, Some(target)) => (Action::Run { command: format!("omarchy-menu toggle {}", shell_quote(target)) }, "Omarchy Menu"),
            (None, None) if has_children(id) => (Action::Run { command: format!("omarchy-menu toggle {}", shell_quote(id)) }, "Omarchy Menu"),
            _ => continue,
        };
        let mut item = Item::new("omarchy", title, path.join(" › "), action);
        item.id = id.clone();
        if entry.icon_font.is_none() {
            item.glyph = entry.icon.clone();
        }
        item.label = kind_label.to_string();
        item.aliases = entry.aliases.clone();
        item.name = entry.label.clone();
        item.target = entry.target.clone().unwrap_or_default();
        item.checked = checked.contains(id);
        item.confirm = needs_confirmation(id, entry);
        item.native = entry.provider.is_some();
        out.push(item);
    }
    out
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MENU: &str = r#"{
      // Root
      "trigger": {"icon":"T","label":"Trigger"},
      "system": {"icon":"S","label":"System"},
      "system.lock": {"icon":"L","label":"Lock","action":"omarchy-system-lock"}, // trailing comment
      "trigger.reminder": {"icon":"R","label":"Reminder"},
      "trigger.reminder.set": {"icon":"R","label":"Set one","action":"omarchy-reminder set \"x // y\""},
      "trigger.toggle": {"icon":"t","label":"Toggle"},
      "trigger.toggle.on": {"icon":"o","label":"Stay Awake","when":"true","action":"a"},
      "trigger.toggle.off": {"icon":"o","label":"Allow Sleep","when":"false","action":"b"},
      "apps": {"icon":"A","label":"Apps","provider":"apps","action":"x"},
    }"#;

    #[test]
    fn parses_jsonc_with_comments_inside_and_outside_strings() {
        let entries = parse(MENU);
        assert_eq!(entries.len(), 9);
        assert_eq!(entries["trigger.reminder.set"].action.as_deref(), Some("omarchy-reminder set \"x // y\""));
    }

    #[test]
    fn builds_titled_items_and_drops_failing_conditions() {
        let entries = parse(MENU);
        let visible = visible_ids(&entries);
        let items = items(&entries, &visible);
        let titles: Vec<(&str, &str)> = items.iter().map(|i| (i.title.as_str(), i.subtitle.as_str())).collect();
        assert_eq!(titles[0].0, "Trigger", "keeps the menu's order");
        assert!(titles.contains(&("Reminder › Set one", "Omarchy › Trigger")));
        assert!(titles.contains(&("Lock", "Omarchy")));
        assert!(titles.contains(&("Toggle › Stay Awake", "Omarchy › Trigger")));
        assert!(!titles.iter().any(|(t, _)| t.contains("Allow Sleep")));
        let apps = items.iter().find(|i| i.title == "Apps").expect("provider menus are listed");
        assert!(apps.native);
        let reminder = items.iter().find(|i| i.title == "Reminder").unwrap();
        assert_eq!(reminder.action, Action::Run { command: "omarchy-menu toggle 'trigger.reminder'".into() });
        assert_eq!(reminder.id, "trigger.reminder");
    }

    #[test]
    fn marks_checked_and_destructive_entries() {
        let menu = r#"{
          "system": {"label":"System"},
          "system.shutdown": {"label":"Shutdown","action":"omarchy-system shutdown"},
          "system.lock": {"label":"Lock","action":"omarchy-system-lock"},
          "appearance": {"label":"Appearance"},
          "appearance.dark": {"label":"Dark","checked":"true","action":"x"},
          "appearance.light": {"label":"Light","checked":"false","action":"y"}
        }"#;
        let entries = parse(menu);
        let evaluation = evaluate(&entries);
        let items = items_with(&entries, &evaluation.visible, &evaluation.checked);
        let find = |id: &str| items.iter().find(|i| i.id == id).unwrap();
        assert!(find("system.shutdown").confirm);
        assert!(!find("system.lock").confirm);
        assert!(find("appearance.dark").checked);
        assert!(!find("appearance.light").checked);
        assert_eq!(find("appearance.dark").name, "Dark");
    }

    #[test]
    fn reads_the_installed_menu() {
        let path = Path::new("/usr/share/omarchy/default/omarchy/omarchy-menu.jsonc");
        if path.exists() {
            let entries = load(path, Path::new("/nonexistent"));
            assert!(entries.len() > 300);
            assert!(entries.contains_key("trigger.capture.screenshot"));
        }
    }
}
