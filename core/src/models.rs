use serde::Serialize;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const LIST_TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Serialize, serde::Deserialize, Debug, PartialEq, Clone)]
pub struct Model {
    pub id: String,
    pub label: String,
    pub efforts: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub default_effort: String,
}

fn spawn(program: &str, args: &[&str]) -> Result<Child, String> {
    Command::new("setpriv")
        .args(["--pdeathsig", "TERM", "--", program])
        .args(args)
        .current_dir(std::env::var("HOME").unwrap_or_else(|_| "/".into()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())
}

fn exchange_value(mut child: Child, messages: &[Value], mut done: impl FnMut(&Value, &mut dyn FnMut(&Value)) -> Option<Value> + Send + 'static) -> Result<Value, String> {
    let mut stdin = child.stdin.take().ok_or("no input")?;
    let stdout = child.stdout.take().ok_or("no output")?;
    for message in messages {
        writeln!(stdin, "{message}").map_err(|e| e.to_string())?;
    }
    let _ = stdin.flush();
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut reply = |value: &Value| {
            let _ = writeln!(stdin, "{value}");
            let _ = stdin.flush();
        };
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
            if let Some(result) = done(&message, &mut reply) {
                let _ = sender.send(result);
                return;
            }
        }
    });
    let result = receiver.recv_timeout(LIST_TIMEOUT).map_err(|_| "it did not answer in time".to_string());
    let _ = child.kill();
    let _ = child.wait();
    result
}

fn claude_label(resolved: &str, display: &str) -> String {
    let parts: Vec<&str> = resolved.strip_prefix("claude-").unwrap_or("").split('-').collect();
    match parts.as_slice() {
        [family, major, minor, ..] if major.chars().all(|c| c.is_ascii_digit()) && minor.chars().all(|c| c.is_ascii_digit()) => {
            let mut chars = family.chars();
            let family: String = chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default();
            format!("Claude {family} {major}.{minor}")
        }
        _ if !display.is_empty() => format!("Claude {display}"),
        _ => resolved.to_string(),
    }
}

pub fn claude_models(response: &Value) -> Vec<Model> {
    let mut seen = std::collections::HashSet::new();
    response["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["value"] != "default")
        .filter_map(|m| {
            let value = m["value"].as_str()?;
            let resolved = m["resolvedModel"].as_str().unwrap_or(value);
            if !seen.insert(resolved.to_string()) {
                return None;
            }
            Some(Model {
                id: value.to_string(),
                label: claude_label(resolved, m["displayName"].as_str().unwrap_or_default()),
                efforts: strings(&m["supportedEffortLevels"]),
                default_effort: String::new(),
            })
        })
        .collect()
}

pub fn codex_models(result: &Value) -> Vec<Model> {
    result["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["hidden"] != true)
        .map(|m| Model {
            id: m["id"].as_str().unwrap_or_default().to_string(),
            label: m["displayName"].as_str().or(m["id"].as_str()).unwrap_or_default().to_string(),
            efforts: m["supportedReasoningEfforts"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|e| e["reasoningEffort"].as_str().map(str::to_string))
                .collect(),
            default_effort: m["defaultReasoningEffort"].as_str().unwrap_or_default().to_string(),
        })
        .collect()
}

pub fn opencode_models(listing: &str) -> Vec<Model> {
    listing
        .lines()
        .map(str::trim)
        .filter(|line| line.contains('/') && !line.contains(' '))
        .map(|id| Model { id: id.to_string(), label: id.to_string(), efforts: vec![], default_effort: String::new() })
        .collect()
}

pub fn pi_models(response: &Value) -> Vec<Model> {
    response["data"]["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let provider = m["provider"].as_str()?;
            let id = m["id"].as_str()?;
            Some(Model {
                id: format!("{provider}/{id}"),
                label: m["name"].as_str().unwrap_or(id).to_string(),
                efforts: vec![],
                default_effort: String::new(),
            })
        })
        .collect()
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect()
}

#[derive(Serialize, Debug, Default)]
pub struct ProviderStatus {
    pub provider: String,
    pub installed: bool,
    pub version: String,
    pub auth: &'static str,
    pub account: String,
    pub message: String,
    pub models: Vec<Model>,
}

fn version_of(binary: &str) -> String {
    let output = Command::new(binary).arg("--version").stdin(Stdio::null()).stderr(Stdio::null()).output();
    let text = output.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    text.split_whitespace()
        .map(|word| word.trim_start_matches('v'))
        .find(|word| word.chars().next().is_some_and(|c| c.is_ascii_digit()) && word.contains('.'))
        .unwrap_or_default()
        .to_string()
}

pub fn agy_models(session: &Value) -> Vec<Model> {
    let options = session["configOptions"].as_array().cloned().unwrap_or_default();
    let find = |id: &str| options.iter().find(|o| o["id"] == id).cloned().unwrap_or(Value::Null);
    let efforts = find("thought_level");
    let effort_values: Vec<String> = efforts["options"].as_array().into_iter().flatten().filter_map(|o| o["value"].as_str().map(str::to_string)).collect();
    find("model")["options"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|o| {
            let id = o["value"].as_str()?;
            Some(Model {
                id: id.to_string(),
                label: o["name"].as_str().unwrap_or(id).to_string(),
                efforts: effort_values.clone(),
                default_effort: efforts["currentValue"].as_str().unwrap_or_default().to_string(),
            })
        })
        .collect()
}

fn check(provider: &str, binary: &str, status: &mut ProviderStatus) -> Result<(), String> {
    match provider {
        "claude" => {
            let child = spawn(binary, &["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--tools", "", "--permission-mode", "dontAsk", "--no-session-persistence"])?;
            let request = json!({ "type": "control_request", "request_id": "tinycast-status", "request": { "subtype": "initialize" } });
            let response = exchange_value(child, &[request], |message, _| (message["type"] == "control_response").then(|| message["response"]["response"].clone()))?;
            status.models = claude_models(&response);
            let account = &response["account"];
            if account.get("email").is_some() || account.get("subscriptionType").is_some() {
                status.auth = "authenticated";
                status.account = [account["email"].as_str(), account["subscriptionType"].as_str()].into_iter().flatten().collect::<Vec<_>>().join(" · ");
            } else {
                status.auth = "unauthenticated";
                status.message = "Run `claude auth login` in a terminal.".into();
            }
        }
        "codex" => {
            let child = spawn(binary, &["app-server"])?;
            let initialize = json!({ "id": 1, "method": "initialize", "params": {
                "clientInfo": { "name": "Tinycast", "title": "Tinycast", "version": env!("CARGO_PKG_VERSION") },
                "capabilities": { "experimentalApi": true },
            }});
            let (mut account, mut models, mut listed) = (None::<Value>, Vec::new(), false);
            let result = exchange_value(child, &[initialize], move |message, reply| {
                match message["id"].as_u64() {
                    Some(1) => {
                        reply(&json!({ "method": "initialized" }));
                        reply(&json!({ "id": 3, "method": "account/read", "params": {} }));
                        reply(&json!({ "id": 2, "method": "model/list", "params": {} }));
                    }
                    Some(2) => {
                        models.extend(codex_models(&message["result"]));
                        match message["result"]["nextCursor"].as_str() {
                            Some(cursor) => reply(&json!({ "id": 2, "method": "model/list", "params": { "cursor": cursor } })),
                            None => listed = true,
                        }
                    }
                    Some(3) => account = Some(message["result"].clone()),
                    _ => {}
                }
                (listed && account.is_some()).then(|| json!({ "account": account.clone(), "models": serde_json::to_value(&models).unwrap_or_default() }))
            })?;
            status.models = serde_json::from_value::<Vec<Model>>(result["models"].clone()).unwrap_or_default();
            let account = &result["account"]["account"];
            if account.is_object() {
                status.auth = "authenticated";
                let plan = account["planType"].as_str().map(|p| format!("ChatGPT {p}"));
                status.account = [account["email"].as_str().map(str::to_string), plan].into_iter().flatten().collect::<Vec<_>>().join(" · ");
            } else if result["account"]["requiresOpenaiAuth"] == true {
                status.auth = "unauthenticated";
                status.message = "Run `codex login` in a terminal.".into();
            }
        }
        "opencode" => {
            let output = Command::new(binary).arg("models").stdin(Stdio::null()).stderr(Stdio::null()).output().map_err(|e| e.to_string())?;
            status.models = opencode_models(&String::from_utf8_lossy(&output.stdout));
            status.message = "Sign-in is checked when you ask. Manage providers with `opencode auth login`.".into();
        }
        "pi" => {
            let child = spawn(binary, &["--mode", "rpc", "--no-session", "--no-extensions", "--no-tools"])?;
            let response = exchange_value(child, &[json!({ "type": "get_available_models", "id": "tinycast-status" })], |message, _| {
                (message["type"] == "response" && message["command"] == "get_available_models").then(|| message.clone())
            })?;
            status.models = pi_models(&response);
            if status.models.is_empty() {
                status.auth = "unauthenticated";
                status.message = "Run `pi` in a terminal and use /login.".into();
            } else {
                status.auth = "authenticated";
            }
        }
        "agy" => {
            let child = Command::new("setpriv")
                .args(["--pdeathsig", "TERM", "--", binary, "acp"])
                .current_dir(crate::ai::agy_workdir())
                .env("BROWSER", "true")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| e.to_string())?;
            let initialize = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                "protocolVersion": 1,
                "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
                "clientInfo": { "name": "tinycast", "version": env!("CARGO_PKG_VERSION") },
            }});
            let mut tier = Value::Null;
            let result = exchange_value(child, &[initialize], move |message, reply| {
                match message["id"].as_u64() {
                    Some(1) if message.get("method").is_none() => {
                        reply(&json!({ "jsonrpc": "2.0", "id": 2, "method": "authenticate", "params": { "methodId": "oauth-personal" } }));
                        None
                    }
                    Some(2) if message.get("method").is_none() => {
                        if message.get("error").is_some() {
                            return Some(json!({ "signedIn": false }));
                        }
                        tier = message["result"]["_meta"]["antigravity"]["tier"]["name"].clone();
                        reply(&json!({ "jsonrpc": "2.0", "id": 3, "method": "session/new", "params": { "cwd": crate::ai::agy_workdir(), "mcpServers": [] } }));
                        None
                    }
                    Some(3) if message.get("method").is_none() => Some(json!({
                        "signedIn": message.get("error").is_none(),
                        "tier": tier.clone(),
                        "session": message["result"].clone(),
                    })),
                    _ => None,
                }
            });
            match result {
                Ok(result) if result["signedIn"] == true => {
                    status.auth = "authenticated";
                    status.account = result["tier"].as_str().unwrap_or_default().to_string();
                    status.models = agy_models(&result["session"]);
                }
                _ => {
                    status.auth = "unauthenticated";
                    status.message = crate::ai::AGY_SIGN_IN.into();
                }
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn status(provider: &str, binary: &str) -> ProviderStatus {
    let mut status = ProviderStatus { provider: provider.to_string(), auth: "unknown", ..ProviderStatus::default() };
    let Some(path) = crate::ai::resolve(binary) else {
        status.message = format!("`{binary}` was not found on PATH.");
        return status;
    };
    let binary = path.display().to_string();
    status.installed = true;
    status.version = version_of(&binary);
    if let Err(error) = check(provider, &binary, &mut status) {
        status.auth = "unknown";
        status.message = format!("Could not check: {error}");
    }
    status
}

pub fn fetch(providers: &[(String, String)]) -> Vec<ProviderStatus> {
    std::thread::scope(|scope| {
        let handles: Vec<_> = providers.iter().map(|(provider, binary)| scope.spawn(move || status(provider, binary))).collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_catalog_names_models_from_the_resolved_id() {
        let response = json!({ "models": [
            { "value": "default", "resolvedModel": "claude-opus-5-5", "description": "For complex work and everyday tasks" },
            { "value": "opus", "resolvedModel": "claude-opus-5-5", "displayName": "Opus", "description": "For complex work and everyday tasks", "supportedEffortLevels": ["low", "high", "max"] },
            { "value": "claude-opus-5-5", "resolvedModel": "claude-opus-5-5", "description": "For complex work and everyday tasks" },
            { "value": "claude-fable-5-2[1m]", "resolvedModel": "claude-fable-5-2", "displayName": "Fable" },
            { "value": "custom", "displayName": "Custom" },
        ]});
        let models = claude_models(&response);
        let labels: Vec<&str> = models.iter().map(|m| m.label.as_str()).collect();
        assert_eq!(labels, vec!["Claude Opus 5.5", "Claude Fable 5.2", "Claude Custom"]);
        assert_eq!(models[0].id, "opus");
        assert_eq!(models[0].efforts, vec!["low", "high", "max"]);
    }

    #[test]
    fn codex_catalog_hides_hidden_models_and_keeps_efforts() {
        let result = json!({ "data": [
            { "id": "gpt-6.2-sol", "displayName": "GPT-6.2-Sol", "hidden": false, "defaultReasoningEffort": "medium",
              "supportedReasoningEfforts": [{ "reasoningEffort": "low" }, { "reasoningEffort": "medium" }] },
            { "id": "secret", "displayName": "Secret", "hidden": true },
        ]});
        let models = codex_models(&result);
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].efforts, vec!["low", "medium"]);
        assert_eq!(models[0].default_effort, "medium");
    }

    #[test]
    fn antigravity_models_come_from_config_options() {
        let session = json!({ "configOptions": [
            { "id": "model", "currentValue": "gemini-4-neon", "options": [
                { "value": "gemini-4-neon", "name": "Gemini 4 Neon" }, { "value": "claude-opus-5-5", "name": "Claude Opus 5.5" } ] },
            { "id": "thought_level", "currentValue": "high", "options": [{ "value": "low" }, { "value": "high" }] },
            { "id": "mode", "currentValue": "default", "options": [{ "value": "default" }] },
        ]});
        let models = agy_models(&session);
        assert_eq!(models.iter().map(|m| m.label.as_str()).collect::<Vec<_>>(), vec!["Gemini 4 Neon", "Claude Opus 5.5"]);
        assert_eq!((models[0].efforts.clone(), models[0].default_effort.as_str()), (vec!["low".to_string(), "high".to_string()], "high"));
    }

    #[test]
    fn a_missing_binary_reports_not_found() {
        let status = status("claude", "/nonexistent/claude");
        assert!(!status.installed);
        assert_eq!(status.message, "`/nonexistent/claude` was not found on PATH.");
    }

    #[test]
    fn opencode_and_pi_listings() {
        assert_eq!(opencode_models("opencode-go/glm-5.3\nWarning: something\n\nopenai/gpt-5\n").len(), 2);
        let pi = pi_models(&json!({ "data": { "models": [{ "provider": "openrouter", "id": "deepseek/v4", "name": "DeepSeek V4" }] } }));
        assert_eq!((pi[0].id.as_str(), pi[0].label.as_str()), ("openrouter/deepseek/v4", "DeepSeek V4"));
    }
}
