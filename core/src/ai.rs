use crate::protocol::Output;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const IDLE_LIMIT: Duration = Duration::from_secs(15 * 60);
pub const PROVIDERS: &[&str] = &["claude", "codex", "opencode", "pi", "agy"];

#[derive(Clone, Debug, Default)]
pub struct Launch {
    pub binary: String,
    pub extra: Vec<String>,
}

pub enum AiCommand {
    Ask { conversation: u64, provider: String, model: String, effort: String, prompt: String, session: String, launch: Launch },
    Cancel,
    Close,
}

#[derive(Clone)]
struct Emitter {
    output: Output,
    conversation: u64,
}

impl Emitter {
    fn send(&self, event: &str, extra: Value) {
        let mut message = json!({ "id": 0, "group": "assistant", "conversation": self.conversation, "event": event });
        if let (Some(target), Some(fields)) = (message.as_object_mut(), extra.as_object()) {
            for (k, v) in fields {
                target.insert(k.clone(), v.clone());
            }
        }
        self.output.send_value(&message);
    }

    fn delta(&self, text: &str) {
        if !text.is_empty() {
            self.send("delta", json!({ "text": text }));
        }
    }

    fn done(&self) {
        self.send("done", json!({}));
    }

    fn error(&self, message: impl Into<String>) {
        self.send("error", json!({ "message": message.into() }));
    }
}

trait Driver: Send {
    fn prompt(&mut self, text: &str) -> Result<(), String>;
    fn reconfigure(&mut self, _model: &str, _effort: &str) -> bool {
        false
    }
    fn session(&self) -> Option<String> {
        None
    }
    fn cancel(&mut self);
    fn resume_command(&self) -> Option<String>;
    fn close(&mut self);
}

pub fn resolve(binary: &str) -> Option<std::path::PathBuf> {
    let found = if binary.contains('/') {
        Some(std::path::PathBuf::from(binary)).filter(|p| p.is_file())
    } else {
        std::env::var("PATH").unwrap_or_default().split(':').map(|dir| std::path::Path::new(dir).join(binary)).find(|p| p.is_file())
    }?;
    if !found.to_string_lossy().contains("/mise/shims/") {
        return Some(found);
    }
    // A mise shim exists for every tool in a mise config, installed or not, so ask mise where the real binary is.
    let name = found.file_name()?.to_string_lossy().into_owned();
    let output = Command::new("mise").args(["which", &name]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    let real = std::path::PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    (output.status.success() && real.is_file()).then_some(real)
}

pub fn installed_map(providers: &[(String, String)]) -> Value {
    Value::Object(providers.iter().map(|(p, binary)| (p.clone(), Value::Bool(resolve(binary).is_some()))).collect())
}

pub fn spawn_worker(output: Output) -> Sender<AiCommand> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || worker(output, receiver));
    sender
}

struct Current {
    conversation: u64,
    provider: String,
    model: String,
    effort: String,
    driver: Box<dyn Driver>,
}

fn worker(output: Output, receiver: Receiver<AiCommand>) {
    let mut current: Option<Current> = None;
    let mut last_used = Instant::now();
    loop {
        let command = match receiver.recv_timeout(Duration::from_secs(60)) {
            Ok(command) => command,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if last_used.elapsed() > IDLE_LIMIT {
                    if let Some(mut old) = current.take() {
                        old.driver.close();
                    }
                }
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        last_used = Instant::now();
        match command {
            AiCommand::Ask { conversation, provider, model, effort, prompt, session, launch } => {
                let emitter = Emitter { output: output.clone(), conversation };
                let same_conversation = current.as_ref().is_some_and(|c| c.conversation == conversation && c.provider == provider);
                let mut resume = None;
                if same_conversation {
                    if let Some(c) = current.as_mut() {
                        if (c.model != model || c.effort != effort) && !c.driver.reconfigure(&model, &effort) {
                            resume = c.driver.session();
                            c.driver.close();
                            current = None;
                        } else {
                            c.model = model.clone();
                            c.effort = effort.clone();
                        }
                    }
                } else if let Some(mut old) = current.take() {
                    old.driver.close();
                }
                if current.is_none() {
                    let resume = resume.or_else(|| (!session.is_empty()).then(|| session.clone()));
                    match start(&provider, &model, &effort, resume, &launch, emitter.clone()) {
                        Ok(driver) => current = Some(Current { conversation, provider, model, effort, driver }),
                        Err(error) => {
                            emitter.error(error);
                            continue;
                        }
                    }
                }
                if let Some(c) = current.as_mut() {
                    match c.driver.prompt(&prompt) {
                        Ok(()) => emitter.send("started", json!({ "resume": c.driver.resume_command(), "session": c.driver.session() })),
                        Err(error) => emitter.error(error),
                    }
                }
            }
            AiCommand::Cancel => {
                if let Some(c) = current.as_mut() {
                    c.driver.cancel();
                }
            }
            AiCommand::Close => {
                if let Some(mut old) = current.take() {
                    old.driver.close();
                }
            }
        }
    }
    if let Some(mut old) = current.take() {
        old.driver.close();
    }
}

fn start(provider: &str, model: &str, effort: &str, resume: Option<String>, launch: &Launch, emitter: Emitter) -> Result<Box<dyn Driver>, String> {
    match provider {
        "claude" => Claude::start(model, effort, resume, launch, emitter).map(|d| Box::new(d) as Box<dyn Driver>),
        "codex" => Codex::start(model, effort, resume, launch, emitter).map(|d| Box::new(d) as Box<dyn Driver>),
        "opencode" => OpenCode::start(model, resume, launch, emitter).map(|d| Box::new(d) as Box<dyn Driver>),
        "pi" => Pi::start(model, resume, launch, emitter).map(|d| Box::new(d) as Box<dyn Driver>),
        "agy" => Antigravity::start(model, effort, resume, launch, emitter).map(|d| Box::new(d) as Box<dyn Driver>),
        other => Err(format!("Unknown Quick AI provider “{other}”")),
    }
}

// ------------------------------------------------------------------ helpers

fn home() -> String {
    std::env::var("HOME").unwrap_or_else(|_| "/".into())
}

fn uuid() -> String {
    let mut bytes = [0u8; 16];
    if let Ok(mut random) = std::fs::File::open("/dev/urandom") {
        let _ = random.read_exact(&mut bytes);
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn spawn(launch: &Launch, args: &[String], envs: &[(&str, String)], remove: &[&str]) -> Result<Child, String> {
    let program = launch.binary.as_str();
    let mut command = Command::new("setpriv");
    command
        .arg("--pdeathsig")
        .arg("TERM")
        .arg("--")
        .arg(program)
        .args(args)
        .args(&launch.extra)
        .current_dir(home())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in envs {
        command.env(key, value);
    }
    for key in remove {
        command.env_remove(key);
    }
    command.spawn().map_err(|e| format!("Could not start {program}: {e}"))
}

type StderrTail = Arc<Mutex<String>>;

fn collect_stderr(child: &mut Child) -> StderrTail {
    let tail = Arc::new(Mutex::new(String::new()));
    if let Some(stderr) = child.stderr.take() {
        let tail = tail.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if let Ok(mut t) = tail.lock() {
                    t.push_str(&line);
                    t.push('\n');
                    let len = t.len();
                    if len > 2000 {
                        t.drain(..len - 2000);
                    }
                }
            }
        });
    }
    tail
}

fn last_line(tail: &StderrTail) -> String {
    tail.lock()
        .ok()
        .and_then(|t| t.lines().rev().find(|l| !l.trim().is_empty()).map(|l| l.trim().chars().take(300).collect()))
        .unwrap_or_default()
}

fn write_line(stdin: &Arc<Mutex<ChildStdin>>, value: &Value) -> Result<(), String> {
    let mut stdin = stdin.lock().map_err(|_| "input closed".to_string())?;
    writeln!(stdin, "{value}").and_then(|_| stdin.flush()).map_err(|e| format!("The assistant stopped: {e}"))
}

fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

// -------------------------------------------------------------------- Claude

struct Claude {
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    session: String,
    busy: Arc<AtomicBool>,
}

impl Claude {
    fn start(model: &str, effort: &str, resume: Option<String>, launch: &Launch, emitter: Emitter) -> Result<Self, String> {
        let mut args: Vec<String> = [
            "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
            "--include-partial-messages", "--tools", "", "--permission-mode", "dontAsk",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let session = match resume {
            Some(session) => {
                args.extend(["--resume".to_string(), session.clone()]);
                session
            }
            None => {
                let session = uuid();
                args.extend(["--session-id".to_string(), session.clone()]);
                session
            }
        };
        if !model.is_empty() {
            args.extend(["--model".to_string(), model.to_string()]);
        }
        if !effort.is_empty() {
            args.extend(["--effort".to_string(), effort.to_string()]);
        }
        let mut child = spawn(launch, &args, &[], &[])?;
        let stderr = collect_stderr(&mut child);
        let stdout = child.stdout.take().ok_or("no output")?;
        let stdin = Arc::new(Mutex::new(child.stdin.take().ok_or("no input")?));
        let busy = Arc::new(AtomicBool::new(false));
        let reader_busy = busy.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
                match message["type"].as_str() {
                    Some("stream_event") if message["parent_tool_use_id"].is_null() => {
                        let event = &message["event"];
                        if event["type"] == "content_block_delta" && event["delta"]["type"] == "text_delta" {
                            emitter.delta(event["delta"]["text"].as_str().unwrap_or(""));
                        }
                    }
                    Some("result") => {
                        reader_busy.store(false, Ordering::SeqCst);
                        if message["is_error"].as_bool() == Some(true) {
                            emitter.error(message["result"].as_str().unwrap_or("Claude reported an error").to_string());
                        } else {
                            emitter.done();
                        }
                    }
                    _ => {}
                }
            }
            if reader_busy.load(Ordering::SeqCst) {
                emitter.error(format!("Claude stopped. {}", last_line(&stderr)));
            }
        });
        Ok(Claude { child, stdin, session, busy })
    }
}

impl Driver for Claude {
    fn prompt(&mut self, text: &str) -> Result<(), String> {
        self.busy.store(true, Ordering::SeqCst);
        write_line(&self.stdin, &json!({ "type": "user", "message": { "role": "user", "content": text }, "parent_tool_use_id": null }))
    }

    fn cancel(&mut self) {
        let _ = write_line(&self.stdin, &json!({ "type": "control_request", "request_id": uuid(), "request": { "subtype": "interrupt" } }));
    }

    fn resume_command(&self) -> Option<String> {
        Some(format!("claude --resume {}", self.session))
    }

    fn session(&self) -> Option<String> {
        Some(self.session.clone())
    }

    fn close(&mut self) {
        stop(&mut self.child);
    }
}

// --------------------------------------------------------------------- Codex

#[derive(Default)]
struct CodexState {
    thread: Option<String>,
    turn: Option<String>,
    pending: Vec<String>,
    next_id: u64,
    model: String,
    effort: String,
}

struct Codex {
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    state: Arc<Mutex<CodexState>>,
}

fn codex_turn(stdin: &Arc<Mutex<ChildStdin>>, state: &mut CodexState, thread: &str, text: &str) -> Result<(), String> {
    state.next_id += 1;
    let mut params = json!({
        "threadId": thread,
        "input": [{ "type": "text", "text": text }],
        "cwd": home(),
        "approvalPolicy": "never",
        "sandboxPolicy": { "type": "readOnly" },
    });
    if !state.model.is_empty() {
        params["model"] = json!(state.model);
    }
    if !state.effort.is_empty() {
        params["effort"] = json!(state.effort);
    }
    write_line(stdin, &json!({ "id": state.next_id + 100, "method": "turn/start", "params": params }))
}

impl Codex {
    fn start(model: &str, effort: &str, resume: Option<String>, launch: &Launch, emitter: Emitter) -> Result<Self, String> {
        let mut child = spawn(launch, &["app-server".to_string()], &[("CODEX_INTERNAL_ORIGINATOR_OVERRIDE", "Tinycast".into())], &[])?;
        let stderr = collect_stderr(&mut child);
        let stdout = child.stdout.take().ok_or("no output")?;
        let stdin = Arc::new(Mutex::new(child.stdin.take().ok_or("no input")?));
        let state = Arc::new(Mutex::new(CodexState { model: model.to_string(), effort: effort.to_string(), ..CodexState::default() }));
        write_line(&stdin, &json!({ "id": 1, "method": "initialize", "params": {
            "clientInfo": { "name": "Tinycast", "title": "Tinycast", "version": env!("CARGO_PKG_VERSION") },
            "capabilities": { "experimentalApi": true },
        }}))?;
        let (reader_stdin, reader_state, model_name) = (stdin.clone(), state.clone(), model.to_string());
        std::thread::spawn(move || {
            let mut busy = false;
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
                let method = message["method"].as_str();
                match (message["id"].as_u64(), method) {
                    (Some(1), None) => {
                        if message.get("error").is_some() && message["error"]["code"] != -32600 {
                            emitter.error(format!("Codex could not start: {}", message["error"]["message"]));
                            continue;
                        }
                        let _ = write_line(&reader_stdin, &json!({ "method": "initialized" }));
                        let mut params = json!({ "cwd": home(), "config": {} });
                        if !model_name.is_empty() {
                            params["model"] = json!(model_name);
                        }
                        let _ = match &resume {
                            Some(thread) => write_line(&reader_stdin, &json!({ "id": 2, "method": "thread/resume", "params": { "threadId": thread } })),
                            None => write_line(&reader_stdin, &json!({ "id": 2, "method": "thread/start", "params": params })),
                        };
                    }
                    (Some(2), None) => {
                        let Some(thread) = message["result"]["thread"]["id"].as_str().map(str::to_string) else {
                            emitter.error(format!("Codex could not start a thread: {}", message["error"]["message"]));
                            continue;
                        };
                        emitter.send("resume", json!({ "resume": format!("codex resume {thread}"), "session": thread }));
                        if let Ok(mut state) = reader_state.lock() {
                            state.thread = Some(thread.clone());
                            for text in std::mem::take(&mut state.pending) {
                                busy = true;
                                if let Err(e) = codex_turn(&reader_stdin, &mut state, &thread, &text) {
                                    emitter.error(e);
                                }
                            }
                        }
                    }
                    (Some(_), None) => {
                        if let Some(turn) = message["result"]["turn"]["id"].as_str() {
                            if let Ok(mut state) = reader_state.lock() {
                                state.turn = Some(turn.to_string());
                            }
                        } else if message.get("error").is_some() {
                            busy = false;
                            emitter.error(message["error"]["message"].as_str().unwrap_or("Codex refused the request").to_string());
                        }
                    }
                    (Some(id), Some(_)) => {
                        let _ = write_line(&reader_stdin, &json!({ "id": id, "result": { "decision": "decline" } }));
                    }
                    (None, Some("item/agentMessage/delta")) => {
                        busy = true;
                        emitter.delta(message["params"]["delta"].as_str().unwrap_or(""));
                    }
                    (None, Some("turn/completed")) => {
                        busy = false;
                        let turn = &message["params"]["turn"];
                        match turn["status"].as_str() {
                            Some("failed") => emitter.error(turn["error"]["message"].as_str().unwrap_or("Codex failed").to_string()),
                            _ => emitter.done(),
                        }
                    }
                    (None, Some("error")) if message["params"]["willRetry"] != true => {
                        busy = false;
                        emitter.error(message["params"]["error"]["message"].as_str().unwrap_or("Codex reported an error").to_string());
                    }
                    _ => {}
                }
            }
            if busy {
                emitter.error(format!("Codex stopped. {}", last_line(&stderr)));
            }
        });
        Ok(Codex { child, stdin, state })
    }
}

impl Driver for Codex {
    fn prompt(&mut self, text: &str) -> Result<(), String> {
        let mut state = self.state.lock().map_err(|_| "Codex is unavailable".to_string())?;
        match state.thread.clone() {
            Some(thread) => codex_turn(&self.stdin, &mut state, &thread, text),
            None => {
                state.pending.push(text.to_string());
                Ok(())
            }
        }
    }

    fn cancel(&mut self) {
        let ids = self.state.lock().ok().and_then(|s| Some((s.thread.clone()?, s.turn.clone()?)));
        if let Some((thread, turn)) = ids {
            let _ = write_line(&self.stdin, &json!({ "id": 99, "method": "turn/interrupt", "params": { "threadId": thread, "turnId": turn } }));
        }
    }

    fn resume_command(&self) -> Option<String> {
        self.state.lock().ok()?.thread.clone().map(|thread| format!("codex resume {thread}"))
    }

    fn session(&self) -> Option<String> {
        self.state.lock().ok()?.thread.clone()
    }

    fn reconfigure(&mut self, model: &str, effort: &str) -> bool {
        if let Ok(mut state) = self.state.lock() {
            state.model = model.to_string();
            state.effort = effort.to_string();
        }
        true
    }

    fn close(&mut self) {
        stop(&mut self.child);
    }
}

// ------------------------------------------------------------------ OpenCode

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

struct OpenCode {
    child: Child,
    base: String,
    auth: String,
    session: String,
    agent: ureq::Agent,
}

impl OpenCode {
    fn post(agent: &ureq::Agent, base: &str, auth: &str, path: &str, body: Value) -> Result<Value, String> {
        agent
            .post(&format!("{base}{path}"))
            .header("Authorization", auth)
            .send_json(&body)
            .map_err(|e| format!("OpenCode: {e}"))?
            .body_mut()
            .read_json::<Value>()
            .map_err(|e| format!("OpenCode: {e}"))
    }

    fn start(model: &str, resume: Option<String>, launch: &Launch, emitter: Emitter) -> Result<Self, String> {
        let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map(|a| a.port()).map_err(|e| e.to_string())?;
        let mut secret = [0u8; 32];
        if let Ok(mut random) = std::fs::File::open("/dev/urandom") {
            let _ = random.read_exact(&mut secret);
        }
        let password = base64(&secret);
        let args = vec!["serve".to_string(), "--hostname=127.0.0.1".to_string(), format!("--port={port}")];
        let command_env = [("OPENCODE_PASSWORD", password.clone()), ("OPENCODE_CONFIG_CONTENT", "{}".to_string())];
        let mut child = spawn(launch, &args, &command_env, &["OPENCODE_SERVER_PASSWORD"])?;
        let stderr = collect_stderr(&mut child);
        let stdout = child.stdout.take().ok_or("no output")?;
        let (url_sender, url_receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let mut sent = false;
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if !sent {
                    if let Some(index) = line.to_lowercase().find("server listening on") {
                        let url = line[index + "server listening on".len()..].trim().trim_end_matches('/').to_string();
                        let _ = url_sender.send(url);
                        sent = true;
                    }
                }
            }
        });
        let base = match url_receiver.recv_timeout(Duration::from_secs(20)) {
            Ok(base) => base,
            Err(_) => {
                stop(&mut child);
                return Err(format!("OpenCode's server did not start. {}", last_line(&stderr)));
            }
        };
        let auth = format!("Basic {}", base64(format!("opencode:{password}").as_bytes()));
        let agent: ureq::Agent = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(5))).build().into();

        let (ready_sender, ready_receiver) = mpsc::channel::<()>();
        let session_slot: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
        {
            let (agent, base, auth, session_slot) = (agent.clone(), base.clone(), auth.clone(), session_slot.clone());
            std::thread::spawn(move || {
                let response = agent.get(&format!("{base}/api/event")).header("Authorization", &auth).header("Accept", "text/event-stream").call();
                let Ok(response) = response else {
                    emitter.error("Could not listen to OpenCode's events");
                    return;
                };
                let _ = ready_sender.send(());
                let reader = BufReader::new(response.into_body().into_reader());
                for line in reader.lines().map_while(Result::ok) {
                    let Some(data) = line.strip_prefix("data:") else { continue };
                    let Ok(event) = serde_json::from_str::<Value>(data.trim()) else { continue };
                    let session = session_slot.lock().map(|s| s.clone()).unwrap_or_default();
                    let payload = &event["data"];
                    if payload["sessionID"].as_str() != Some(session.as_str()) {
                        continue;
                    }
                    match event["type"].as_str() {
                        Some("session.text.delta") => emitter.delta(payload["delta"].as_str().unwrap_or("")),
                        Some("session.execution.succeeded") | Some("session.execution.interrupted") => emitter.done(),
                        Some("session.execution.failed") => {
                            emitter.error(payload["error"]["message"].as_str().unwrap_or("OpenCode failed").to_string())
                        }
                        Some("permission.asked") => {
                            if let Some(request) = payload["id"].as_str().or(payload["requestID"].as_str()) {
                                let path = format!("/api/session/{session}/permission/{request}/reply");
                                let _ = OpenCode::post(&agent, &base, &auth, &path, json!({ "decision": "reject" }));
                            }
                        }
                        _ => {}
                    }
                }
            });
        }
        if ready_receiver.recv_timeout(Duration::from_secs(10)).is_err() {
            stop(&mut child);
            return Err("OpenCode's event stream did not open".into());
        }

        let mut body = json!({ "permissions": [{ "action": "*", "resource": "*", "effect": "ask" }] });
        if let Some((provider, id)) = model.split_once('/') {
            body["model"] = json!({ "providerID": provider, "id": id });
        }
        let session = match resume {
            Some(session) => session,
            None => match OpenCode::post(&agent, &base, &auth, "/api/session", body) {
                Ok(created) => created["data"]["id"].as_str().unwrap_or_default().to_string(),
                Err(error) => {
                    stop(&mut child);
                    return Err(error);
                }
            },
        };
        if let Ok(mut slot) = session_slot.lock() {
            *slot = session.clone();
        }
        Ok(OpenCode { child, base, auth, session, agent })
    }
}

impl Driver for OpenCode {
    fn prompt(&mut self, text: &str) -> Result<(), String> {
        let path = format!("/api/session/{}/prompt", self.session);
        OpenCode::post(&self.agent, &self.base, &self.auth, &path, json!({ "text": text })).map(|_| ())
    }

    fn cancel(&mut self) {
        let path = format!("/api/session/{}/interrupt", self.session);
        let _ = OpenCode::post(&self.agent, &self.base, &self.auth, &path, json!({}));
    }

    fn resume_command(&self) -> Option<String> {
        Some(format!("opencode --session {}", shell_quote(&self.session)))
    }

    fn session(&self) -> Option<String> {
        Some(self.session.clone())
    }

    fn reconfigure(&mut self, model: &str, _effort: &str) -> bool {
        let Some((provider, id)) = model.split_once('/') else { return false };
        let path = format!("/api/session/{}/model", self.session);
        OpenCode::post(&self.agent, &self.base, &self.auth, &path, json!({ "model": { "providerID": provider, "id": id } })).is_ok()
    }

    fn close(&mut self) {
        stop(&mut self.child);
    }
}

// ------------------------------------------------------------------------ Pi

struct Pi {
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    session: String,
    next_id: u64,
}

impl Pi {
    fn start(model: &str, resume: Option<String>, launch: &Launch, emitter: Emitter) -> Result<Self, String> {
        let session = resume.unwrap_or_else(uuid);
        let mut args: Vec<String> = ["--mode", "rpc", "--no-extensions", "--no-tools", "--session-id"].iter().map(|s| s.to_string()).collect();
        args.push(session.clone());
        if !model.is_empty() {
            args.extend(["--model".to_string(), model.to_string()]);
        }
        let mut child = spawn(launch, &args, &[], &[])?;
        let stderr = collect_stderr(&mut child);
        let stdout = child.stdout.take().ok_or("no output")?;
        let stdin = Arc::new(Mutex::new(child.stdin.take().ok_or("no input")?));
        let reply = stdin.clone();
        std::thread::spawn(move || {
            let mut busy = false;
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
                match message["type"].as_str() {
                    Some("response") if message["success"] == false => {
                        busy = false;
                        emitter.error(message["error"].as_str().unwrap_or("Pi refused the request").to_string());
                    }
                    Some("response") if message["command"] == "prompt" => busy = true,
                    Some("message_update") => {
                        let event = &message["assistantMessageEvent"];
                        if event["type"] == "text_delta" {
                            emitter.delta(event["delta"].as_str().unwrap_or(""));
                        }
                    }
                    Some("message_end") if message["message"]["stopReason"] == "error" => {
                        busy = false;
                        emitter.error(message["message"]["errorMessage"].as_str().unwrap_or("Pi reported an error").to_string());
                    }
                    Some("agent_settled") => {
                        if busy {
                            emitter.done();
                        }
                        busy = false;
                    }
                    Some("extension_ui_request") if matches!(message["method"].as_str(), Some("confirm" | "select" | "input" | "editor")) => {
                        let _ = write_line(&reply, &json!({ "type": "extension_ui_response", "id": message["id"], "cancelled": true }));
                    }
                    _ => {}
                }
            }
            if busy {
                emitter.error(format!("Pi stopped. {}", last_line(&stderr)));
            }
        });
        Ok(Pi { child, stdin, session, next_id: 0 })
    }
}

impl Driver for Pi {
    fn prompt(&mut self, text: &str) -> Result<(), String> {
        self.next_id += 1;
        write_line(&self.stdin, &json!({ "type": "prompt", "message": text, "id": format!("tinycast-{}", self.next_id) }))
    }

    fn cancel(&mut self) {
        let _ = write_line(&self.stdin, &json!({ "type": "abort" }));
    }

    fn resume_command(&self) -> Option<String> {
        Some(format!("pi --session-id {}", self.session))
    }

    fn session(&self) -> Option<String> {
        Some(self.session.clone())
    }

    fn close(&mut self) {
        stop(&mut self.child);
    }
}

// --------------------------------------------------------------- Antigravity

pub const AGY_SIGN_IN: &str = "Sign in to Antigravity by running `agy` in a terminal.";
const AGY_START_LIMIT: Duration = Duration::from_secs(45);

#[derive(Default)]
struct AcpState {
    session: Option<String>,
    pending: Vec<String>,
    next_id: u64,
    model: String,
    effort: String,
}

struct Antigravity {
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    state: Arc<Mutex<AcpState>>,
}

pub fn agy_workdir() -> String {
    let dir = std::path::PathBuf::from(home()).join(".cache/tinycast/agy");
    let _ = std::fs::create_dir_all(&dir);
    dir.display().to_string()
}

fn rpc(stdin: &Arc<Mutex<ChildStdin>>, id: u64, method: &str, params: Value) -> Result<(), String> {
    write_line(stdin, &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
}

fn agy_configure(stdin: &Arc<Mutex<ChildStdin>>, state: &mut AcpState, session: &str) {
    for (config, value) in [("model", state.model.clone()), ("thought_level", state.effort.clone())] {
        if !value.is_empty() {
            state.next_id += 1;
            let _ = rpc(stdin, 1000 + state.next_id, "session/set_config_option", json!({ "sessionId": session, "configId": config, "value": value }));
        }
    }
}

fn agy_prompt(stdin: &Arc<Mutex<ChildStdin>>, state: &mut AcpState, session: &str, text: &str) -> Result<(), String> {
    state.next_id += 1;
    rpc(stdin, 100_000 + state.next_id, "session/prompt", json!({ "sessionId": session, "prompt": [{ "type": "text", "text": text }] }))
}

impl Antigravity {
    fn start(model: &str, effort: &str, resume: Option<String>, launch: &Launch, emitter: Emitter) -> Result<Self, String> {
        let mut child = spawn(launch, &["acp".to_string()], &[("BROWSER", "true".to_string())], &[])?;
        let stderr = collect_stderr(&mut child);
        let stdout = child.stdout.take().ok_or("no output")?;
        let stdin = Arc::new(Mutex::new(child.stdin.take().ok_or("no input")?));
        let state = Arc::new(Mutex::new(AcpState { model: model.to_string(), effort: effort.to_string(), ..AcpState::default() }));
        rpc(&stdin, 1, "initialize", json!({
            "protocolVersion": 1,
            "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
            "clientInfo": { "name": "tinycast", "version": env!("CARGO_PKG_VERSION") },
        }))?;

        let started = Arc::new(AtomicBool::new(false));
        {
            let (started, emitter, pid) = (started.clone(), emitter.clone(), child.id());
            std::thread::spawn(move || {
                std::thread::sleep(AGY_START_LIMIT);
                if !started.load(Ordering::SeqCst) {
                    emitter.error(AGY_SIGN_IN);
                    let _ = Command::new("kill").arg(pid.to_string()).status();
                }
            });
        }

        let (reply, reader_state) = (stdin.clone(), state.clone());
        std::thread::spawn(move || {
            let mut busy = false;
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
                let id = message["id"].as_u64();
                match (id, message["method"].as_str()) {
                    (Some(id), Some(method)) => {
                        let response = if method == "session/request_permission" {
                            json!({ "jsonrpc": "2.0", "id": id, "result": { "outcome": { "outcome": "cancelled" } } })
                        } else {
                            json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Tinycast does not support this request" } })
                        };
                        let _ = write_line(&reply, &response);
                    }
                    (None, Some("session/update")) => {
                        let update = &message["params"]["update"];
                        if update["sessionUpdate"] == "agent_message_chunk" && started.load(Ordering::SeqCst) {
                            busy = true;
                            emitter.delta(update["content"]["text"].as_str().unwrap_or(""));
                        }
                    }
                    (Some(1), None) => {
                        let _ = rpc(&reply, 2, "authenticate", json!({ "methodId": "oauth-personal" }));
                    }
                    (Some(2), None) => {
                        if message.get("error").is_some() {
                            emitter.error(AGY_SIGN_IN);
                            continue;
                        }
                        let _ = match &resume {
                            Some(session) => rpc(&reply, 3, "session/load", json!({ "sessionId": session, "cwd": agy_workdir(), "mcpServers": [] })),
                            None => rpc(&reply, 3, "session/new", json!({ "cwd": agy_workdir(), "mcpServers": [] })),
                        };
                    }
                    (Some(3), None) => {
                        let loaded = resume.clone().filter(|_| message.get("error").is_none());
                        let Some(session) = message["result"]["sessionId"].as_str().map(str::to_string).or(loaded) else {
                            let code = message["error"]["code"].as_i64();
                            emitter.error(if code == Some(-32000) { AGY_SIGN_IN.to_string() } else { format!("Antigravity: {}", message["error"]["message"]) });
                            continue;
                        };
                        started.store(true, Ordering::SeqCst);
                        emitter.send("resume", json!({ "resume": format!("agy --conversation {session}"), "session": session }));
                        if let Ok(mut state) = reader_state.lock() {
                            state.session = Some(session.clone());
                            agy_configure(&reply, &mut state, &session);
                            for text in std::mem::take(&mut state.pending) {
                                busy = true;
                                if let Err(e) = agy_prompt(&reply, &mut state, &session, &text) {
                                    emitter.error(e);
                                }
                            }
                        }
                    }
                    (Some(id), None) if id > 100_000 => {
                        busy = false;
                        if message.get("error").is_some() {
                            emitter.error(message["error"]["message"].as_str().unwrap_or("Antigravity failed").to_string());
                        } else {
                            emitter.done();
                        }
                    }
                    _ => {}
                }
            }
            if busy {
                emitter.error(format!("Antigravity stopped. {}", last_line(&stderr)));
            }
        });
        Ok(Antigravity { child, stdin, state })
    }
}

impl Driver for Antigravity {
    fn prompt(&mut self, text: &str) -> Result<(), String> {
        let mut state = self.state.lock().map_err(|_| "Antigravity is unavailable".to_string())?;
        match state.session.clone() {
            Some(session) => agy_prompt(&self.stdin, &mut state, &session, text),
            None => {
                state.pending.push(text.to_string());
                Ok(())
            }
        }
    }

    fn reconfigure(&mut self, model: &str, effort: &str) -> bool {
        let Ok(mut state) = self.state.lock() else { return false };
        state.model = model.to_string();
        state.effort = effort.to_string();
        if let Some(session) = state.session.clone() {
            agy_configure(&self.stdin, &mut state, &session);
        }
        true
    }

    fn cancel(&mut self) {
        if let Some(session) = self.state.lock().ok().and_then(|s| s.session.clone()) {
            let _ = write_line(&self.stdin, &json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": session } }));
        }
    }

    fn resume_command(&self) -> Option<String> {
        self.state.lock().ok()?.session.clone().map(|session| format!("agy --conversation {session}"))
    }

    fn session(&self) -> Option<String> {
        self.state.lock().ok()?.session.clone()
    }

    fn close(&mut self) {
        stop(&mut self.child);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_vectors() {
        assert_eq!(base64(b"opencode:pw"), "b3BlbmNvZGU6cHc=");
        assert_eq!(base64(b"ab"), "YWI=");
        assert_eq!(base64(b"abc"), "YWJj");
    }

    #[test]
    fn uuids_are_version_4() {
        let id = uuid();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
        assert_ne!(uuid(), id);
    }
}
