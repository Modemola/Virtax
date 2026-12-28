//! `already mcp`: what an agent starts. It speaks the Model Context Protocol on its input and output, and hands each command to
//! the person's `already ask`. It has no way to the cluster of its own, and needs no key.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// Some clients give up on a call that says nothing for a minute.
const PROGRESS: Duration = Duration::from_secs(10);

const TOOL: &str = "Run a shell command (bash) in the machine. It first runs in a copy of the machine, without a network, and the \
person sees what it did there: what it wrote, and the files it made, changed and removed. If they say yes, the machine goes on as \
after the command, and you get what it wrote and its exit status. If they say no, nothing has happened, and you are told what \
the command would have done, and often why they said no. The working directory carries over from one command to the next; \
variables do not. There is nothing to read from its input.";

type Calls = Arc<Mutex<HashMap<String, UnixStream>>>;

fn say(message: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{message}").and_then(|()| out.flush());
}

fn result(id: &Value, result: &Value) {
    say(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
}

fn text(id: &Value, text: &str, failed: bool) {
    result(
        id,
        &json!({"content": [{"type": "text", "text": text}], "isError": failed}),
    );
}

pub fn run(machine: &str, socket: &PathBuf) {
    let calls = Calls::default();
    let mut read = std::io::stdin().lock();
    let mut line = Vec::new();
    while let Ok(1..) = read.read_until(b'\n', &mut line) {
        let said = std::mem::take(&mut line);
        if said.trim_ascii().is_empty() {
            continue;
        }
        match serde_json::from_slice::<Value>(&said) {
            // Several at once, as one version of the protocol has it.
            Ok(Value::Array(all)) if !all.is_empty() => {
                for message in &all {
                    hear(message, machine, socket, &calls);
                }
            }
            Ok(message @ Value::Object(_)) => hear(&message, machine, socket, &calls),
            Ok(_) => say(&json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32600, "message": "not a request"}})),
            Err(_) => say(&json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "not JSON"}})),
        }
    }
    // Nobody is there to hear the answers.
    if let Ok(calls) = calls.lock() {
        for call in calls.values() {
            let _ = call.shutdown(Shutdown::Both);
        }
    }
}

fn hear(message: &Value, machine: &str, socket: &PathBuf, calls: &Calls) {
    let (method, params) = (message["method"].as_str().unwrap_or_default(), &message["params"]);
    let Some(id) = message.get("id") else {
        if method == "notifications/cancelled"
            && let Some(call) = calls
                .lock()
                .ok()
                .and_then(|mut calls| calls.remove(&params["requestId"].to_string()))
        {
            let _ = call.shutdown(Shutdown::Both);
        }
        return;
    };
    match method {
        "initialize" => {
            let wanted = params["protocolVersion"].as_str().unwrap_or_default();
            let version = VERSIONS.iter().find(|it| **it == wanted).unwrap_or(&VERSIONS[0]);
            result(
                id,
                &json!({"protocolVersion": version, "capabilities": {"tools": {}},
                    "serverInfo": {"name": "already", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": format!("Commands given to `run` go to the machine {machine}, after a person has seen what they do.")}),
            );
        }
        "ping" => result(id, &json!({})),
        "tools/list" => result(
            id,
            &json!({"tools": [{"name": "run", "title": "Run in the machine", "description": TOOL, "inputSchema": {
                "type": "object", "required": ["command", "why"], "properties": {
                    "command": {"type": "string", "description": "The command, for bash. It may have several lines."},
                    "why": {"type": "string", "description": "What it is for, in one short sentence, for the person who decides."}}}}]}),
        ),
        "tools/call" if params["name"] == "run" => {
            let asked = json!({"command": params["arguments"]["command"], "why": params["arguments"]["why"]});
            match UnixStream::connect(socket) {
                Ok(stream) => call(id.clone(), &params["_meta"]["progressToken"], stream, &asked, calls),
                Err(_) => text(
                    id,
                    &format!(
                        "Nobody is there to say yes. Ask the person to run `already ask {machine}` in a terminal, then try again."
                    ),
                    true,
                ),
            }
        }
        "tools/call" => {
            say(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32602, "message": "there is no such tool"}}))
        }
        // An answer to something never asked.
        "" => {}
        _ => say(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "there is no such method"}})),
    }
}

fn call(id: Value, token: &Value, mut stream: UnixStream, asked: &Value, calls: &Calls) {
    let (token, calls) = (token.clone(), calls.clone());
    if let (Ok(mut calls), Ok(stream)) = (calls.lock(), stream.try_clone()) {
        calls.insert(id.to_string(), stream);
    }
    let _ = writeln!(stream, "{asked}");
    let (done, is_done) = mpsc::channel::<()>();
    if !token.is_null() {
        std::thread::spawn(move || {
            let mut so_far = 0;
            while is_done.recv_timeout(PROGRESS) == Err(RecvTimeoutError::Timeout) {
                so_far += 1;
                say(&json!({"jsonrpc": "2.0", "method": "notifications/progress",
                    "params": {"progressToken": token, "progress": so_far, "message": "waiting for the person"}}));
            }
        });
    }
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = BufReader::new(stream.take(1 << 24)).read_line(&mut line);
        drop(done);
        // One that was cancelled is not answered.
        if calls
            .lock()
            .is_ok_and(|mut calls| calls.remove(&id.to_string()).is_none())
        {
            return;
        }
        match serde_json::from_str::<Value>(&line) {
            Ok(said) => text(&id, said["text"].as_str().unwrap_or_default(), said["failed"] == true),
            Err(_) => text(
                &id,
                "The person closed `already ask`. If the command was not allowed before, it has not run.",
                true,
            ),
        }
    });
}
