//! weft's MCP surface: the governed tools, over stdio.
//!
//! A minimal JSON-RPC 2.0 / MCP server (newline-delimited messages on
//! stdin/stdout). Five tools mirror the CLI operations one-for-one.
//! Refusals from the library come back as tool errors whose text is the
//! named-refusal JSON, so an agent reads the gate's answer by name.
//! Raw Cypher is deliberately not a tool: it stays a by-hand surface.

use std::io::{BufRead, Write};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value as Json};

use crate::{Remember, Store};

/// The five tool names, in list order.
pub const TOOL_NAMES: [&str; 5] = [
    "memory_remember",
    "memory_recall",
    "memory_link",
    "memory_neighbours",
    "memory_verify",
];

/// The `tools/list` payload.
pub fn tool_definitions() -> Json {
    json!([
        {
            "name": "memory_remember",
            "description": "Store a lesson as a graph memory with birth metadata: origin lane, content label (closed set: sfw, nsfw), and evidence. Entities named in `about` become nodes the memory links to; `relates_to` and `supersedes` take existing memory ids. Returns the memory id and its content sha256. Unlabelled or unprovenanced candidates are refused by name and nothing is written.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": {"type": "string"},
                    "body": {"type": "string"},
                    "origin_lane": {"type": "string", "description": "The lane this memory was learned in."},
                    "content_label": {"type": "string", "enum": ["sfw", "nsfw"]},
                    "evidence": {"type": "string", "description": "What backs this memory: a gate, a record, a measurement."},
                    "about": {"type": "array", "items": {"type": "string"}},
                    "relates_to": {"type": "array", "items": {"type": "string"}},
                    "supersedes": {"type": ["string", "null"]},
                    "at_epoch": {"type": "integer", "description": "Creation time, seconds since the Unix epoch. Defaults to now; pass it for deterministic stores."}
                },
                "required": ["title", "body", "origin_lane", "content_label", "evidence"]
            }
        },
        {
            "name": "memory_recall",
            "description": "Recall what the fleet knows about an entity. Depth 1 returns the memories about it; depth 2 also traverses one hop of memory-to-memory edges. The lane wall applies: an sfw audience never receives nsfw-labelled memories. The audience defaults to sfw, the restricted side.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "about": {"type": "string"},
                    "audience": {"type": "string", "enum": ["sfw", "nsfw"], "default": "sfw"},
                    "depth": {"type": "integer", "enum": [1, 2], "default": 1}
                },
                "required": ["about"]
            }
        },
        {
            "name": "memory_link",
            "description": "Create a typed edge between two existing memories: relates, supersedes, or derived_from.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "from_id": {"type": "string"},
                    "to_id": {"type": "string"},
                    "kind": {"type": "string", "enum": ["relates", "supersedes", "derived_from"], "default": "relates"}
                },
                "required": ["from_id", "to_id"]
            }
        },
        {
            "name": "memory_neighbours",
            "description": "The neighbourhood subgraph around an entity (`about`) or a memory (`id`): the memories in scope, the entities and lanes they touch, and every edge among them. Answers 'what is X connected to?'",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "about": {"type": "string"},
                    "id": {"type": "string"},
                    "audience": {"type": "string", "enum": ["sfw", "nsfw"], "default": "sfw"}
                }
            }
        },
        {
            "name": "memory_verify",
            "description": "Recompute every memory's birth hash and report any whose stored content no longer matches it. The integrity gate for the store.",
            "inputSchema": {"type": "object", "properties": {}}
        }
    ])
}

fn arg_text(args: &Json, key: &str) -> String {
    args.get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn arg_list(args: &Json, key: &str) -> Vec<String> {
    args.get(key)
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn arg_int(args: &Json, key: &str, default: i64) -> i64 {
    args.get(key).and_then(|v| v.as_i64()).unwrap_or(default)
}

fn now_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn call_tool(store: &mut Store, name: &str, args: &Json) -> Json {
    let outcome = match name {
        "memory_remember" => store.remember(&Remember {
            title: arg_text(args, "title"),
            body: arg_text(args, "body"),
            origin_lane: arg_text(args, "origin_lane"),
            content_label: arg_text(args, "content_label"),
            evidence: arg_text(args, "evidence"),
            about: arg_list(args, "about"),
            relates_to: arg_list(args, "relates_to"),
            supersedes: args
                .get("supersedes")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            at_epoch: arg_int(args, "at_epoch", now_epoch()),
        }),
        "memory_recall" => store.recall(
            &arg_text(args, "about"),
            &arg_text(args, "audience").if_empty("sfw"),
            arg_int(args, "depth", 1),
        ),
        "memory_link" => store.link(
            &arg_text(args, "from_id"),
            &arg_text(args, "to_id"),
            &arg_text(args, "kind").if_empty("relates"),
        ),
        "memory_neighbours" => {
            let about = arg_text(args, "about");
            let id = arg_text(args, "id");
            store.neighbours(
                if about.is_empty() { None } else { Some(&about) },
                if id.is_empty() { None } else { Some(&id) },
                &arg_text(args, "audience").if_empty("sfw"),
            )
        }
        "memory_verify" => store.verify(),
        _ => {
            return json!({
                "content": [{"type": "text", "text": json!({"error": "unknown_tool", "detail": name}).to_string()}],
                "isError": true,
            })
        }
    };
    match outcome {
        Ok(value) => json!({
            "content": [{"type": "text", "text": value.to_string()}],
            "isError": false,
        }),
        Err(refusal) => json!({
            "content": [{"type": "text", "text": refusal.to_json().to_string()}],
            "isError": true,
        }),
    }
}

trait IfEmpty {
    fn if_empty(self, fallback: &str) -> String;
}

impl IfEmpty for String {
    fn if_empty(self, fallback: &str) -> String {
        if self.is_empty() {
            fallback.to_string()
        } else {
            self
        }
    }
}

fn rpc_result(id: &Json, result: Json) -> String {
    json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()
}

fn rpc_error(id: &Json, code: i64, message: &str) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}).to_string()
}

/// Handle one line of MCP input. Returns the response line, or `None`
/// for notifications (which take no response).
pub fn handle_line(store: &mut Store, line: &str) -> Option<String> {
    let request: Json = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(e) => {
            return Some(rpc_error(
                &Json::Null,
                -32700,
                &format!("parse error: {e}"),
            ))
        }
    };
    // Notifications carry no id and take no response.
    request.get("id")?;
    let id = request.get("id").cloned().unwrap_or(Json::Null);
    let method = request.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let response = match method {
        "initialize" => {
            let version = request
                .pointer("/params/protocolVersion")
                .and_then(|v| v.as_str())
                .unwrap_or("2024-11-05");
            rpc_result(
                &id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "weft", "version": env!("CARGO_PKG_VERSION")},
                }),
            )
        }
        "ping" => rpc_result(&id, json!({})),
        "tools/list" => rpc_result(&id, json!({"tools": tool_definitions()})),
        "tools/call" => {
            let name = request
                .pointer("/params/name")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let args = request
                .pointer("/params/arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            rpc_result(&id, call_tool(store, name, &args))
        }
        _ => rpc_error(&id, -32601, &format!("method not found: {method}")),
    };
    Some(response)
}

/// Serve MCP over stdio until EOF.
pub fn serve(
    store: &mut Store,
    input: impl BufRead,
    mut output: impl Write,
) -> std::io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(response) = handle_line(store, &line) {
            writeln!(output, "{response}")?;
            output.flush()?;
        }
    }
    Ok(())
}
