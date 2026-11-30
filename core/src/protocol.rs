use serde::{Deserialize, Serialize};
use std::io::Write;
use std::sync::{Arc, Mutex};

#[derive(Deserialize)]
pub struct Request {
    pub id: u64,
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub op: Option<String>,
    #[serde(default)]
    pub settings: Option<serde_json::Value>,
    #[serde(default)]
    pub args: serde_json::Value,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Action {
    Copy { text: String },
    Paste { text: String },
    Open { url: String },
    Run { command: String },
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Trend {
    Up,
    Down,
    Flat,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Item {
    pub kind: &'static str,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub glyph: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub target: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub checked: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub confirm: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub native: bool,
    pub title: String,
    pub subtitle: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub input: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub input_caption: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trend: Option<Trend>,
    pub action: Action,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alt_action: Option<Action>,
    #[serde(skip_serializing_if = "is_zero")]
    pub score: u32,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

impl Item {
    pub fn new(kind: &'static str, title: impl Into<String>, subtitle: impl Into<String>, action: Action) -> Self {
        Item {
            kind,
            id: String::new(),
            glyph: String::new(),
            label: String::new(),
            aliases: Vec::new(),
            name: String::new(),
            target: String::new(),
            checked: false,
            confirm: false,
            native: false,
            title: title.into(),
            subtitle: subtitle.into(),
            input: String::new(),
            input_caption: String::new(),
            trend: None,
            action,
            alt_action: None,
            score: 0,
        }
    }

    pub fn with_input(mut self, input: impl Into<String>, caption: impl Into<String>) -> Self {
        self.input = input.into();
        self.input_caption = caption.into();
        self
    }

    pub fn with_alt(mut self, action: Action) -> Self {
        self.alt_action = Some(action);
        self
    }
}

#[derive(Serialize)]
struct Message<'a> {
    id: u64,
    group: &'a str,
    items: &'a [Item],
}

#[derive(Clone)]
pub struct Output(Arc<Mutex<std::io::Stdout>>);

impl Output {
    pub fn new() -> Self {
        Output(Arc::new(Mutex::new(std::io::stdout())))
    }

    pub fn send(&self, id: u64, group: &str, items: &[Item]) {
        let Ok(line) = serde_json::to_string(&Message { id, group, items }) else { return };
        self.write(&line);
    }

    pub fn send_value(&self, value: &serde_json::Value) {
        self.write(&value.to_string());
    }

    fn write(&self, line: &str) {
        let mut out = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }
}
