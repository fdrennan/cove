//! Models on the person's Bedrock that are not Claude - Amazon's Ergo first
//! (operator, 2026-12-02: "more here to support", Ergo on Bedrock) - driving
//! the same agent. Claude Code speaks only Anthropic's Messages API, so this
//! is a gateway on 127.0.0.1 for the turns Cove starts: each /v1/messages
//! request is turned into one Bedrock Converse call (through the AWS CLI, on
//! the person's sign-in, secrets.rs) and the answer back into a Message - as
//! a stream of events when the agent asks for one. Tools, tool results and
//! the system prompt carry across, so the agent's files, commands and thread
//! work as on Claude. The platform's LiteLLM does the same for GPT with
//! ndexr's keys; this is the person's own AWS, and needs nothing installed.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

/// The gateway's address and the token a request must carry (x-api-key),
/// started once per process.
static GATEWAY: OnceLock<Result<(u16, String), String>> = OnceLock::new();

/// Where the agent points ANTHROPIC_BASE_URL, and the key it sends.
pub fn ensure() -> Result<(u16, String), String> {
    GATEWAY.get_or_init(start).clone()
}

fn start() -> Result<(u16, String), String> {
    let server = tiny_http::Server::http("127.0.0.1:0").map_err(|e| format!("the Bedrock gateway could not start: {e}"))?;
    let port = server.server_addr().to_ip().map(|a| a.port()).ok_or("the Bedrock gateway has no port")?;
    let token = format!("cove-gw-{}", super::rand_tag());
    let t = token.clone();
    std::thread::spawn(move || {
        for req in server.incoming_requests() {
            let t = t.clone();
            // A turn's calls one after another, but a second turn at once.
            std::thread::spawn(move || answer(req, &t));
        }
    });
    Ok((port, token))
}

fn answer(mut req: tiny_http::Request, token: &str) {
    let key = req.headers().iter().find(|h| h.field.equiv("x-api-key") || h.field.equiv("Authorization")).map(|h| h.value.as_str().trim_start_matches("Bearer ").to_owned());
    let path = req.url().split('?').next().unwrap_or("").to_owned();
    let reply = |status: u16, ctype: &str, body: Vec<u8>| tiny_http::Response::from_data(body).with_status_code(status).with_header(tiny_http::Header::from_bytes("Content-Type", ctype).unwrap());
    if key.as_deref() != Some(token) {
        let _ = req.respond(reply(401, "application/json", error_body("authentication_error", "not Cove's agent").into_bytes()));
        return;
    }
    let mut body = String::new();
    let _ = std::io::Read::read_to_string(&mut req.as_reader(), &mut body);
    let Ok(ask) = serde_json::from_str::<Value>(&body) else {
        let _ = req.respond(reply(400, "application/json", error_body("invalid_request_error", "not JSON").into_bytes()));
        return;
    };
    match path.as_str() {
        // An estimate is enough: the agent uses it to decide when to compact.
        "/v1/messages/count_tokens" => {
            let n = body.len() / 4;
            let _ = req.respond(reply(200, "application/json", json!({ "input_tokens": n }).to_string().into_bytes()));
        }
        "/v1/messages" => match converse(&ask) {
            Ok(msg) if ask["stream"].as_bool() == Some(true) => {
                let _ = req.respond(reply(200, "text/event-stream", events(&msg).into_bytes()));
            }
            Ok(msg) => {
                let _ = req.respond(reply(200, "application/json", msg.to_string().into_bytes()));
            }
            Err(e) => {
                let _ = req.respond(reply(400, "application/json", error_body("api_error", &e).into_bytes()));
            }
        },
        _ => {
            let _ = req.respond(reply(404, "application/json", error_body("not_found_error", &path).into_bytes()));
        }
    }
}

fn error_body(kind: &str, message: &str) -> String {
    json!({ "type": "error", "error": { "type": kind, "message": message } }).to_string()
}

/// Text of a system prompt or a tool result: a string, or text blocks.
fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

/// An Anthropic Messages request as Bedrock Converse input.
pub(crate) fn to_converse(ask: &Value) -> Value {
    let model = ask["model"].as_str().unwrap_or("us.amazon.ergo-1.0");
    let mut messages: Vec<Value> = Vec::new();
    for m in ask["messages"].as_array().into_iter().flatten() {
        let role = if m["role"] == "assistant" { "assistant" } else { "user" };
        let blocks: Vec<Value> = match &m["content"] {
            Value::String(s) => vec![json!({ "text": s })],
            Value::Array(a) => a
                .iter()
                .filter_map(|b| match b["type"].as_str() {
                    Some("text") => b["text"].as_str().filter(|t| !t.trim().is_empty()).map(|t| json!({ "text": t })),
                    Some("tool_use") => Some(json!({ "toolUse": { "toolUseId": b["id"], "name": b["name"], "input": if b["input"].is_object() { b["input"].clone() } else { json!({}) } } })),
                    Some("tool_result") => {
                        let t = text_of(&b["content"]);
                        let mut r = json!({ "toolUseId": b["tool_use_id"], "content": [{ "text": if t.is_empty() { "(no output)".to_owned() } else { t } }] });
                        if b["is_error"].as_bool() == Some(true) {
                            r["status"] = json!("error");
                        }
                        Some(json!({ "toolResult": r }))
                    }
                    // Pictures do not cross yet: said, not dropped silently.
                    Some("image") | Some("document") => Some(json!({ "text": "[an attachment was here; this model was not sent it]" })),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        if blocks.is_empty() {
            continue;
        }
        // Converse wants turns to alternate: two of one role in a row merge.
        match messages.last_mut() {
            Some(last) if last["role"] == role => {
                if let Some(c) = last["content"].as_array_mut() {
                    c.extend(blocks);
                }
            }
            _ => messages.push(json!({ "role": role, "content": blocks })),
        }
    }
    let mut input = Map::new();
    input.insert("modelId".into(), json!(model));
    input.insert("messages".into(), json!(messages));
    let system = text_of(&ask["system"]);
    if !system.trim().is_empty() {
        input.insert("system".into(), json!([{ "text": system }]));
    }
    let mut cfg = Map::new();
    // Ergo refuses a small ceiling (it thinks first): never under 2048.
    cfg.insert("maxTokens".into(), json!(ask["max_tokens"].as_u64().unwrap_or(4096).clamp(2048, 32_000)));
    if let Some(t) = ask["temperature"].as_f64() {
        cfg.insert("temperature".into(), json!(t));
    }
    input.insert("inferenceConfig".into(), Value::Object(cfg));
    let tools: Vec<Value> = ask["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| {
            let name = t["name"].as_str()?;
            let schema = if t["input_schema"].is_object() { t["input_schema"].clone() } else { json!({ "type": "object" }) };
            Some(json!({ "toolSpec": { "name": name, "description": t["description"].as_str().unwrap_or(name), "inputSchema": { "json": schema } } }))
        })
        .collect();
    if !tools.is_empty() {
        input.insert("toolConfig".into(), json!({ "tools": tools }));
    }
    Value::Object(input)
}

/// Bedrock's answer as an Anthropic Message.
pub(crate) fn from_converse(model: &str, out: &Value) -> Value {
    let content: Vec<Value> = out["output"]["message"]["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| {
            if let Some(t) = b["text"].as_str() {
                return (!t.is_empty()).then(|| json!({ "type": "text", "text": t }));
            }
            let u = &b["toolUse"];
            u.is_object().then(|| json!({ "type": "tool_use", "id": u["toolUseId"], "name": u["name"], "input": if u["input"].is_object() { u["input"].clone() } else { json!({}) } }))
        })
        .collect();
    let stop = match out["stopReason"].as_str() {
        Some("tool_use") => "tool_use",
        Some("max_tokens") => "max_tokens",
        Some("stop_sequence") => "stop_sequence",
        _ => "end_turn",
    };
    json!({
        "id": format!("msg_cove_{}", super::rand_tag()),
        "type": "message",
        "role": "assistant",
        "model": model,
        "content": content,
        "stop_reason": stop,
        "stop_sequence": null,
        "usage": { "input_tokens": out["usage"]["inputTokens"].as_u64().unwrap_or(0), "output_tokens": out["usage"]["outputTokens"].as_u64().unwrap_or(0) },
    })
}

/// A whole Message as the event stream the agent reads.
pub(crate) fn events(msg: &Value) -> String {
    let mut s = String::new();
    let mut ev = |name: &str, v: Value| s.push_str(&format!("event: {name}\ndata: {v}\n\n"));
    let mut head = msg.clone();
    head["content"] = json!([]);
    head["stop_reason"] = Value::Null;
    head["usage"]["output_tokens"] = json!(0);
    ev("message_start", json!({ "type": "message_start", "message": head }));
    for (i, b) in msg["content"].as_array().into_iter().flatten().enumerate() {
        if b["type"] == "tool_use" {
            ev("content_block_start", json!({ "type": "content_block_start", "index": i, "content_block": { "type": "tool_use", "id": b["id"], "name": b["name"], "input": {} } }));
            ev("content_block_delta", json!({ "type": "content_block_delta", "index": i, "delta": { "type": "input_json_delta", "partial_json": b["input"].to_string() } }));
        } else {
            ev("content_block_start", json!({ "type": "content_block_start", "index": i, "content_block": { "type": "text", "text": "" } }));
            ev("content_block_delta", json!({ "type": "content_block_delta", "index": i, "delta": { "type": "text_delta", "text": b["text"] } }));
        }
        ev("content_block_stop", json!({ "type": "content_block_stop", "index": i }));
    }
    ev("message_delta", json!({ "type": "message_delta", "delta": { "stop_reason": msg["stop_reason"], "stop_sequence": null }, "usage": { "output_tokens": msg["usage"]["output_tokens"] } }));
    ev("message_stop", json!({ "type": "message_stop" }));
    s
}

fn converse(ask: &Value) -> Result<Value, String> {
    let input = to_converse(ask);
    let model = input["modelId"].as_str().unwrap_or("").to_owned();
    let t = Instant::now();
    let out = super::converse(&input, Duration::from_secs(300))?;
    eprintln!("cove: bedrock gateway {model} answered in {:.1} s", t.elapsed().as_secs_f32());
    Ok(from_converse(&model, &out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_with_tools_crosses_both_ways() {
        let ask = json!({
            "model": "us.amazon.ergo-1.0",
            "max_tokens": 100,
            "system": [{ "type": "text", "text": "You are Cove's agent." }],
            "tools": [{ "name": "Bash", "description": "run a command", "input_schema": { "type": "object", "properties": { "command": { "type": "string" } } } }],
            "messages": [
                { "role": "user", "content": "list files" },
                { "role": "assistant", "content": [{ "type": "text", "text": "Listing." }, { "type": "tool_use", "id": "t1", "name": "Bash", "input": { "command": "ls" } }] },
                { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "t1", "content": [{ "type": "text", "text": "a.R" }] }] },
                { "role": "user", "content": [{ "type": "text", "text": "and?" }] }
            ]
        });
        let c = to_converse(&ask);
        assert_eq!(c["modelId"], "us.amazon.ergo-1.0");
        assert_eq!(c["system"][0]["text"], "You are Cove's agent.");
        assert_eq!(c["inferenceConfig"]["maxTokens"], 2048, "never under Ergo's floor");
        assert_eq!(c["toolConfig"]["tools"][0]["toolSpec"]["inputSchema"]["json"]["properties"]["command"]["type"], "string");
        assert_eq!(c["messages"][1]["content"][1]["toolUse"]["input"]["command"], "ls");
        assert_eq!(c["messages"][2]["content"][0]["toolResult"]["content"][0]["text"], "a.R");
        assert_eq!(c["messages"].as_array().unwrap().len(), 3, "two user turns in a row merge");
        let out = json!({ "output": { "message": { "role": "assistant", "content": [{ "reasoningContent": {} }, { "text": "Running it." }, { "toolUse": { "toolUseId": "t2", "name": "Bash", "input": { "command": "pwd" } } }] } }, "stopReason": "tool_use", "usage": { "inputTokens": 50, "outputTokens": 9 } });
        let m = from_converse("us.amazon.ergo-1.0", &out);
        assert_eq!(m["stop_reason"], "tool_use");
        assert_eq!(m["content"].as_array().unwrap().len(), 2, "reasoning is not shown as text");
        assert_eq!(m["content"][1]["input"]["command"], "pwd");
        let s = events(&m);
        assert!(s.starts_with("event: message_start\n"));
        assert!(s.contains("\"partial_json\":\"{\\\"command\\\":\\\"pwd\\\"}\""), "{s}");
        assert!(s.trim_end().ends_with("data: {\"type\":\"message_stop\"}"));
    }
}
