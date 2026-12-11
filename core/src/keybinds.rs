use serde::Serialize;
use std::path::Path;
use std::process::Command;

#[derive(Serialize, Debug, PartialEq)]
pub struct Binding {
    pub keys: Vec<String>,
    pub description: String,
    pub dispatcher: String,
    pub arg: String,
}

fn normalize_keys(raw: &str) -> String {
    let (mods, key) = raw.rsplit_once(" + ").unwrap_or(("", raw));
    let mut parts: Vec<&str> = mods.split_whitespace().collect();
    parts.push(key.trim());
    parts.join(" + ")
}

pub fn parse(records: &str) -> Vec<Binding> {
    records
        .lines()
        .filter_map(|line| {
            let mut columns = line.splitn(3, '\t');
            let (display, dispatcher, arg) = (columns.next()?, columns.next()?, columns.next().unwrap_or(""));
            let (keys, description) = display.split_once('→')?;
            let dispatcher = dispatcher.trim();
            if !matches!(dispatcher, "exec" | "lua") {
                return None;
            }
            Some(Binding {
                keys: keys.split(" / ").map(|k| normalize_keys(k.trim())).filter(|k| !k.is_empty()).collect(),
                description: description.trim().to_string(),
                dispatcher: dispatcher.to_string(),
                arg: arg.trim().to_string(),
            })
        })
        .filter(|b| !b.description.starts_with("Tinycast"))
        .collect()
}

fn stdout(command: &mut Command) -> String {
    command.output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

fn desktop_id(name: &str) -> String {
    name.trim().trim_end_matches(".desktop").to_string()
}

pub fn fetch(omarchy_path: &Path, config_home: &Path) -> serde_json::Value {
    let script = omarchy_path.join("bin/omarchy-menu-keybindings");
    let loader = r#"functions=$(awk '/^if \[\[ .*"--print"/ { found = 1; exit } { print } END { exit !found }' "$0") && eval "$functions" && output_binding_records"#;
    let records = stdout(Command::new("bash").args(["-c", loader]).arg(&script));
    let browser = desktop_id(&stdout(&mut Command::new("omarchy-cmd-default-browser")));
    let terminal = std::fs::read_to_string(config_home.join("xdg-terminals.list"))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .map(desktop_id)
        .unwrap_or_default();
    serde_json::json!({
        "binds": parse(&records),
        "defaults": { "browser": browser, "terminal": terminal },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORDS: &str = "SUPER ALT + F                       → Full width\tlua\thl.dsp.window.fullscreen({ mode = \"maximized\" })\n\
SUPER + W / SUPER + Q               → Close window\tlua\thl.dsp.window.close()\n\
PRINT                               → Screenshot\texec\tomarchy-capture-screenshot\n\
SUPER + SPACE                       → Tinycast\tlua\tsomething\n\
CTRL + C                            → Copy\tsendshortcut\tCTRL, C\n";

    #[test]
    fn parses_records_into_tinycast_hotkey_format() {
        let binds = parse(RECORDS);
        assert_eq!(binds.len(), 3);
        assert_eq!(binds[0].keys, vec!["SUPER + ALT + F"]);
        assert_eq!(binds[0].arg, "hl.dsp.window.fullscreen({ mode = \"maximized\" })");
        assert_eq!(binds[1].keys, vec!["SUPER + W", "SUPER + Q"]);
        assert_eq!(binds[2].keys, vec!["PRINT"]);
        assert!(binds.iter().all(|b| b.description != "Tinycast" && b.dispatcher != "sendshortcut"));
    }

    #[test]
    fn never_runs_the_keybindings_menu() {
        let dir = std::env::temp_dir().join(format!("tinycast-keybinds-{}", std::process::id()));
        let menu = dir.join("menu-opened");
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let dispatch_lines = ["if [[ $1 == \"--print\" ]]; then", "if [[ ${1:-} == \"--print\" || ${1:-} == \"-p\" ]]; then", "if [[ \"$1\" = --print ]]; then"];
        for dispatch in dispatch_lines {
            let script = format!(
                "output_binding_records() {{ printf 'PRINT → Screenshot\\texec\\tomarchy-capture-screenshot\\n'; }}\n{dispatch}\n  :\nfi\ntouch {}\n",
                menu.display()
            );
            std::fs::write(dir.join("bin/omarchy-menu-keybindings"), script).unwrap();
            fetch(&dir, &dir);
            assert!(!menu.exists(), "reading keybindings opened the menu with: {dispatch}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reads_the_installed_bindings() {
        let path = Path::new("/usr/share/omarchy");
        if path.join("bin/omarchy-menu-keybindings").exists() {
            let value = fetch(path, Path::new("/nonexistent"));
            assert!(value["binds"].as_array().is_some_and(|b| b.len() > 100), "Omarchy's binding records are readable");
        }
    }
}
