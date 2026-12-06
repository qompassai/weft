//! weft test suite. Half validation, half adversarial: every gate the
//! library claims (the lane wall, the birth-metadata refusals, the
//! birth-hash integrity check) ships with a planted-error control —
//! a test that fails if the gate stops working.

use serde_json::{json, Value as Json};
use weft::mcp;
use weft::{Remember, Store};

const T0: i64 = 1_700_000_000;

fn req(title: &str, about: &[&str], at_epoch: i64) -> Remember {
    Remember {
        title: title.to_string(),
        body: format!("body of {title}"),
        origin_lane: "qompass".to_string(),
        content_label: "sfw".to_string(),
        evidence: "test evidence".to_string(),
        about: about.iter().map(|s| s.to_string()).collect(),
        relates_to: Vec::new(),
        supersedes: None,
        at_epoch,
    }
}

fn store_with_two() -> (Store, String, String) {
    let mut store = Store::open_memory().unwrap();
    let a = store
        .remember(&req("Lesson A", &["torogao"], T0))
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let b = store
        .remember(&req("Lesson B", &["torogao"], T0 + 10))
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    (store, a, b)
}

fn titles(recall: &Json) -> Vec<String> {
    recall["memories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["title"].as_str().unwrap().to_string())
        .collect()
}

// ---------- validation ----------

#[test]
fn remember_and_recall_direct() {
    let (mut store, _a, _b) = store_with_two();
    let recall = store.recall("torogao", "sfw", 1).unwrap();
    assert_eq!(titles(&recall), vec!["Lesson A", "Lesson B"]);
    // Entity matching is case-insensitive on the normalized key.
    let recall = store.recall("  ToroGao ", "sfw", 1).unwrap();
    assert_eq!(titles(&recall).len(), 2);
    // Every recalled memory carries its birth hash and provenance.
    let first = &recall["memories"][0];
    assert_eq!(first["origin_lane"], json!("qompass"));
    assert_eq!(first["content_label"], json!("sfw"));
    assert_eq!(first["about"], json!(["torogao"]));
    assert_eq!(first["hop"], json!(0));
}

#[test]
fn recall_depth2_traverses_links() {
    let mut store = Store::open_memory().unwrap();
    let a = store.remember(&req("Lesson A", &["torogao"], T0)).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let mut b_req = req("Lesson B", &["relate"], T0 + 10);
    b_req.relates_to = vec![a.clone()];
    store.remember(&b_req).unwrap();

    // Depth 1: only the memory about torogao itself.
    let recall = store.recall("torogao", "sfw", 1).unwrap();
    assert_eq!(titles(&recall), vec!["Lesson A"]);

    // Depth 2: the linked lesson about relate surfaces, marked as a hop.
    let recall = store.recall("torogao", "sfw", 2).unwrap();
    assert_eq!(titles(&recall), vec!["Lesson A", "Lesson B"]);
    let hop = &recall["memories"][1];
    assert_eq!(hop["hop"], json!(1));
    assert_eq!(hop["via"]["from"], json!(a));
    assert_eq!(hop["via"]["kind"], json!("relates"));
}

#[test]
fn neighbours_subgraph_shape() {
    let (mut store, a, b) = store_with_two();
    store.link(&a, &b, "relates").unwrap();
    let graph = store.neighbours(Some("torogao"), None, "sfw").unwrap();
    let kinds: Vec<&str> = graph["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds.iter().filter(|k| **k == "memory").count(), 2);
    assert_eq!(kinds.iter().filter(|k| **k == "entity").count(), 1);
    assert_eq!(kinds.iter().filter(|k| **k == "lane").count(), 1);
    let edge_kinds: Vec<&str> = graph["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap())
        .collect();
    assert!(edge_kinds.contains(&"RELATES_TO"));
    assert!(edge_kinds.contains(&"ABOUT"));
    assert!(edge_kinds.contains(&"FROM"));
}

#[test]
fn persistence_roundtrip_file_store() {
    let path = std::env::temp_dir().join(format!("weft-test-{}.rl", std::process::id()));
    let path_str = path.to_string_lossy().to_string();
    let _ = std::fs::remove_file(&path);
    let id = {
        let mut store = Store::open(&path_str).unwrap();
        store.remember(&req("Lesson A", &["torogao"], T0)).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let mut store = Store::open(&path_str).unwrap();
    let recall = store.recall("torogao", "sfw", 1).unwrap();
    assert_eq!(titles(&recall), vec!["Lesson A"]);
    assert_eq!(recall["memories"][0]["id"], json!(id));
    drop(store);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn remember_is_idempotent() {
    let mut store = Store::open_memory().unwrap();
    let first = store.remember(&req("Lesson A", &["torogao"], T0)).unwrap();
    let second = store.remember(&req("Lesson A", &["torogao"], T0)).unwrap();
    assert_eq!(first["id"], second["id"]);
    assert_eq!(first["content_sha256"], second["content_sha256"]);
    let stats = store.stats().unwrap();
    assert_eq!(stats["memories"], json!(1));
}

#[test]
fn verify_clean_store_ok() {
    let (mut store, _a, _b) = store_with_two();
    let report = store.verify().unwrap();
    assert_eq!(report["ok"], json!(true));
    assert_eq!(report["checked"], json!(2));
    assert_eq!(report["mismatches"], json!([]));
}

#[test]
fn supersedes_edge_is_recorded() {
    let mut store = Store::open_memory().unwrap();
    let old = store.remember(&req("Old lesson", &["torogao"], T0)).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let mut new_req = req("New lesson", &["torogao"], T0 + 10);
    new_req.supersedes = Some(old.clone());
    let new = store.remember(&new_req).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let graph = store.neighbours(None, Some(&new), "sfw").unwrap();
    let supersedes: Vec<&Json> = graph["edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == json!("SUPERSEDES"))
        .collect();
    assert_eq!(supersedes.len(), 1);
    assert_eq!(supersedes[0]["from"], json!(new));
    assert_eq!(supersedes[0]["to"], json!(old));
}

// ---------- adversarial: planted-error controls ----------

/// CONTROL: the lane wall. An nsfw-labelled memory exists in the store;
/// an sfw-audience recall must not contain it. If the wall filter ever
/// stops working, this test is what fails.
#[test]
fn control_lane_wall_hides_nsfw_from_sfw_audience() {
    let mut store = Store::open_memory().unwrap();
    let mut nsfw_req = req("Restricted lesson", &["wall-demo"], T0);
    nsfw_req.content_label = "nsfw".to_string();
    nsfw_req.origin_lane = "ntranch".to_string();
    store.remember(&nsfw_req).unwrap();
    store.remember(&req("Open lesson", &["wall-demo"], T0 + 10)).unwrap();

    let sfw = store.recall("wall-demo", "sfw", 2).unwrap();
    assert_eq!(titles(&sfw), vec!["Open lesson"]);

    let nsfw = store.recall("wall-demo", "nsfw", 2).unwrap();
    assert_eq!(titles(&nsfw).len(), 2);

    // The wall also applies to the neighbourhood subgraph.
    let graph = store.neighbours(Some("wall-demo"), None, "sfw").unwrap();
    let node_titles: Vec<&str> = graph["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|n| n["title"].as_str())
        .collect();
    assert!(!node_titles.contains(&"Restricted lesson"));
}

/// CONTROL: tamper detection. A stored body is rewritten behind the
/// library's back with raw Cypher; `verify` must name that memory.
#[test]
fn control_tampered_body_fails_verify() {
    let (mut store, a, _b) = store_with_two();
    store
        .raw_query(&format!(
            "MATCH (m:Memory {{id: '{a}'}}) SET m.body = 'tampered'"
        ))
        .unwrap();
    let report = store.verify().unwrap();
    assert_eq!(report["ok"], json!(false));
    assert_eq!(report["checked"], json!(2));
    let mismatches = report["mismatches"].as_array().unwrap();
    assert_eq!(mismatches.len(), 1);
    assert_eq!(mismatches[0]["id"], json!(a));
}

/// The birth-metadata gate refuses by name and writes nothing.
#[test]
fn refusals_are_named_and_write_nothing() {
    let mut store = Store::open_memory().unwrap();

    let mut bad = req("X", &["e"], T0);
    bad.content_label = String::new();
    assert_eq!(store.remember(&bad).unwrap_err().name, "unlabelled_candidate");

    let mut bad = req("X", &["e"], T0);
    bad.content_label = "weird".to_string();
    assert_eq!(store.remember(&bad).unwrap_err().name, "invalid_content_label");

    let mut bad = req("X", &["e"], T0);
    bad.origin_lane = String::new();
    assert_eq!(store.remember(&bad).unwrap_err().name, "missing_origin_lane");

    let mut bad = req("X", &["e"], T0);
    bad.evidence = String::new();
    assert_eq!(store.remember(&bad).unwrap_err().name, "missing_evidence");

    let mut bad = req("X", &["e"], T0);
    bad.relates_to = vec!["m_doesnotexist".to_string()];
    assert_eq!(store.remember(&bad).unwrap_err().name, "unknown_memory");

    let stats = store.stats().unwrap();
    assert_eq!(stats["memories"], json!(0));
    assert_eq!(stats["relationships"], json!(0));
}

#[test]
fn recall_unknown_entity_is_empty_not_error() {
    let (mut store, _a, _b) = store_with_two();
    let recall = store.recall("no-such-entity", "sfw", 2).unwrap();
    assert_eq!(recall["memories"], json!([]));
}

#[test]
fn link_refusals() {
    let (mut store, a, _b) = store_with_two();
    assert_eq!(
        store.link(&a, "m_doesnotexist", "relates").unwrap_err().name,
        "unknown_memory"
    );
    assert_eq!(store.link(&a, &a, "relates").unwrap_err().name, "self_link");
    assert_eq!(
        store.link(&a, &_b, "teleports").unwrap_err().name,
        "invalid_link_kind"
    );
}

/// The MCP surface end to end: initialize, list, store, recall — and a
/// notification correctly taking no response.
#[test]
fn mcp_transcript_roundtrip() {
    let mut store = Store::open_memory().unwrap();

    let init = mcp::handle_line(
        &mut store,
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
    )
    .unwrap();
    let init: Json = serde_json::from_str(&init).unwrap();
    assert_eq!(init["result"]["serverInfo"]["name"], json!("weft"));

    let notification = mcp::handle_line(
        &mut store,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
    );
    assert!(notification.is_none());

    let list = mcp::handle_line(
        &mut store,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
    )
    .unwrap();
    let list: Json = serde_json::from_str(&list).unwrap();
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, mcp::TOOL_NAMES);

    let call = mcp::handle_line(
        &mut store,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"memory_remember","arguments":{"title":"MCP lesson","body":"stored over MCP","origin_lane":"qompass","content_label":"sfw","evidence":"transcript test","about":["torogao"],"at_epoch":1700000000}}}"#,
    )
    .unwrap();
    let call: Json = serde_json::from_str(&call).unwrap();
    assert_eq!(call["result"]["isError"], json!(false));

    let call = mcp::handle_line(
        &mut store,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"memory_recall","arguments":{"about":"torogao"}}}"#,
    )
    .unwrap();
    let call: Json = serde_json::from_str(&call).unwrap();
    let text = call["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("MCP lesson"), "recall text was: {text}");

    // A refusal over MCP is a tool error carrying the refusal's name.
    let call = mcp::handle_line(
        &mut store,
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"memory_remember","arguments":{"title":"X","body":"Y","origin_lane":"qompass","content_label":"weird","evidence":"e","at_epoch":1700000000}}}"#,
    )
    .unwrap();
    let call: Json = serde_json::from_str(&call).unwrap();
    assert_eq!(call["result"]["isError"], json!(true));
    let text = call["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("invalid_content_label"), "text was: {text}");
}
