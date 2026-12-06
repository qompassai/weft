//! weft — graph memory for AI agent fleets, backed by Relate.
//!
//! A fleet of agents learns lessons in separate lanes and forgets them in
//! flat files. weft keeps the lessons as a property graph in a single
//! Relate store (one `.rl` file): every memory is born with provenance
//! (origin lane, content label, evidence) and a content hash, entities
//! are nodes, and the connections between lessons are edges an agent can
//! traverse — "what do we know about X, and what is it connected to?"
//!
//! Lane law, after the estate's Bloch:
//! - Birth metadata from birth. A candidate without a content label,
//!   an origin lane, or evidence is refused by name and nothing is written.
//! - Content labels are a closed set: `sfw`, `nsfw`.
//! - The wall is on the content label, not the origin: recall for an
//!   `sfw` audience never returns an `nsfw`-labelled memory. The default
//!   audience is `sfw` — the restricted side fails closed.
//! - Every memory carries `content_sha256` over its canonical content;
//!   `verify` recomputes it and names any memory whose stored body no
//!   longer matches its birth hash.

pub mod mcp;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use relate::{Connection, Database, Value};
use serde_json::{json, Value as Json};
use sha2::{Digest, Sha256};

/// The closed set of content labels a memory may be born with.
pub const CONTENT_LABELS: [&str; 2] = ["sfw", "nsfw"];
/// The closed set of audiences a recall may run for.
pub const AUDIENCES: [&str; 2] = ["sfw", "nsfw"];
/// Link kinds accepted by `link`; each maps to one relationship type.
pub const LINK_KINDS: [&str; 3] = ["relates", "supersedes", "derived_from"];

/// A named refusal. A refusal is the gate working, not an obstacle:
/// it carries a stable machine-readable name and nothing was written.
#[derive(Debug, Clone)]
pub struct Refusal {
    pub name: String,
    pub detail: String,
}

impl Refusal {
    pub fn new(name: &str, detail: impl Into<String>) -> Self {
        Refusal {
            name: name.to_string(),
            detail: detail.into(),
        }
    }

    pub fn to_json(&self) -> Json {
        json!({"error": self.name, "detail": self.detail})
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.name, self.detail)
    }
}

impl std::error::Error for Refusal {}

pub type OpResult<T> = Result<T, Refusal>;

fn engine(e: relate::Error) -> Refusal {
    Refusal::new("engine_error", e.to_string())
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// The birth hash of a memory: sha256 over its canonical content.
/// The same content at the same epoch always hashes the same, which is
/// what makes `remember` idempotent and `verify` possible.
pub fn content_sha256(
    title: &str,
    body: &str,
    origin_lane: &str,
    content_label: &str,
    created_at: i64,
) -> String {
    sha256_hex(format!("{title}\n{body}\n{origin_lane}\n{content_label}\n{created_at}").as_bytes())
}

/// A memory's id is derived from its birth hash: `m_<first 16 hex>`.
pub fn memory_id(content_sha256: &str) -> String {
    format!("m_{}", &content_sha256[..16])
}

/// Entities match on a normalized key: trimmed, lowercased.
pub fn entity_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// A recalled memory with its hop distance from the centre entity
/// (0 = about the entity, 1 = one edge away) and, for hop 1, the
/// (source memory id, link kind) it was reached through.
type RecallEntry = (Memory, i64, Option<(String, String)>);

/// One memory, as stored.
#[derive(Debug, Clone, PartialEq)]
pub struct Memory {
    pub id: String,
    pub title: String,
    pub body: String,
    pub origin_lane: String,
    pub content_label: String,
    pub evidence: String,
    pub created_at: i64,
    pub content_sha256: String,
}

impl Memory {
    pub fn to_json(&self) -> Json {
        json!({
            "id": self.id,
            "title": self.title,
            "body": self.body,
            "origin_lane": self.origin_lane,
            "content_label": self.content_label,
            "evidence": self.evidence,
            "created_at": self.created_at,
            "content_sha256": self.content_sha256,
        })
    }
}

/// What `remember` is asked to store. All birth metadata is required;
/// the gate refuses by name before anything is written.
#[derive(Debug, Clone)]
pub struct Remember {
    pub title: String,
    pub body: String,
    pub origin_lane: String,
    pub content_label: String,
    pub evidence: String,
    pub about: Vec<String>,
    pub relates_to: Vec<String>,
    pub supersedes: Option<String>,
    pub at_epoch: i64,
}

fn cols(var: &str) -> String {
    format!(
        "{var}.id AS id, {var}.title AS title, {var}.body AS body, \
         {var}.origin_lane AS origin_lane, {var}.content_label AS content_label, \
         {var}.evidence AS evidence, {var}.created_at AS created_at, \
         {var}.content_sha256 AS content_sha256"
    )
}

fn row_to_memory(row: &[Value]) -> Memory {
    let text = |i: usize| {
        row.get(i)
            .and_then(|v| v.as_string())
            .unwrap_or("")
            .to_string()
    };
    Memory {
        id: text(0),
        title: text(1),
        body: text(2),
        origin_lane: text(3),
        content_label: text(4),
        evidence: text(5),
        created_at: row.get(6).and_then(|v| v.as_int()).unwrap_or(0),
        content_sha256: text(7),
    }
}

fn params(pairs: Vec<(&str, Value)>) -> BTreeMap<String, Value> {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

fn text(value: &str) -> Value {
    Value::String(value.into())
}

fn id_list(ids: &[String]) -> Value {
    Value::List(Arc::new(ids.iter().map(|id| text(id)).collect()))
}

fn edge_type(kind: &str) -> OpResult<&'static str> {
    match kind {
        "relates" => Ok("RELATES_TO"),
        "supersedes" => Ok("SUPERSEDES"),
        "derived_from" => Ok("DERIVED_FROM"),
        _ => Err(Refusal::new(
            "invalid_link_kind",
            format!("kind must be one of {LINK_KINDS:?}"),
        )),
    }
}

fn kind_of(edge: &str) -> &'static str {
    match edge {
        "RELATES_TO" => "relates",
        "SUPERSEDES" => "supersedes",
        "DERIVED_FROM" => "derived_from",
        _ => "relates",
    }
}

fn check_audience(audience: &str) -> OpResult<()> {
    if AUDIENCES.contains(&audience) {
        Ok(())
    } else {
        Err(Refusal::new(
            "invalid_audience",
            format!("audience must be one of {AUDIENCES:?}"),
        ))
    }
}

/// The lane wall: an `sfw` audience never sees an `nsfw`-labelled memory.
fn visible(memory: &Memory, audience: &str) -> bool {
    audience == "nsfw" || memory.content_label != "nsfw"
}

/// A weft store: one Relate database, one connection, one writer.
pub struct Store {
    conn: Connection,
    _db: Database,
}

impl Store {
    /// Open (or create) a store at `path`: a `.rl` file, a directory,
    /// or `:memory:`.
    pub fn open(path: &str) -> OpResult<Store> {
        let db = Database::open(path).map_err(engine)?;
        let conn = db.connect().map_err(engine)?;
        Ok(Store { conn, _db: db })
    }

    /// Open an in-memory store (tests, throwaway graphs).
    pub fn open_memory() -> OpResult<Store> {
        Store::open(":memory:")
    }

    fn query_memories(
        &mut self,
        cypher: &str,
        bound: BTreeMap<String, Value>,
    ) -> OpResult<Vec<Memory>> {
        let result = self
            .conn
            .query_with_params(cypher, bound)
            .map_err(engine)?;
        Ok(result.rows.iter().map(|row| row_to_memory(row)).collect())
    }

    fn memory_exists(&mut self, id: &str) -> OpResult<bool> {
        let result = self
            .conn
            .query_with_params(
                "MATCH (m:Memory {id: $id}) RETURN count(m) AS n",
                params(vec![("id", text(id))]),
            )
            .map_err(engine)?;
        let n = result
            .rows
            .first()
            .and_then(|row| row.first())
            .and_then(|v| v.as_int())
            .unwrap_or(0);
        Ok(n > 0)
    }

    fn require_memory(&mut self, id: &str) -> OpResult<()> {
        if self.memory_exists(id)? {
            Ok(())
        } else {
            Err(Refusal::new(
                "unknown_memory",
                format!("no memory with id {id}"),
            ))
        }
    }

    /// Store a memory with its birth metadata, entity edges, lane edge,
    /// and any links. Idempotent: the same content at the same epoch
    /// yields the same id and merges onto the same node.
    pub fn remember(&mut self, req: &Remember) -> OpResult<Json> {
        // The birth-metadata gate. Every refusal here writes nothing.
        if req.content_label.trim().is_empty() {
            return Err(Refusal::new(
                "unlabelled_candidate",
                "content_label is required from birth",
            ));
        }
        if !CONTENT_LABELS.contains(&req.content_label.as_str()) {
            return Err(Refusal::new(
                "invalid_content_label",
                format!("content_label must be one of {CONTENT_LABELS:?}"),
            ));
        }
        if req.origin_lane.trim().is_empty() {
            return Err(Refusal::new(
                "missing_origin_lane",
                "origin_lane is required from birth",
            ));
        }
        if req.evidence.trim().is_empty() {
            return Err(Refusal::new(
                "missing_evidence",
                "evidence is required from birth",
            ));
        }
        if req.title.trim().is_empty() {
            return Err(Refusal::new("missing_title", "title is required"));
        }

        let hash = content_sha256(
            &req.title,
            &req.body,
            &req.origin_lane,
            &req.content_label,
            req.at_epoch,
        );
        let id = memory_id(&hash);

        self.conn.begin().map_err(engine)?;
        let outcome = self.remember_in_txn(req, &id, &hash);
        match outcome {
            Ok(memory) => {
                self.conn.commit().map_err(engine)?;
                Ok(memory)
            }
            Err(refusal) => {
                let _ = self.conn.rollback();
                Err(refusal)
            }
        }
    }

    fn remember_in_txn(&mut self, req: &Remember, id: &str, hash: &str) -> OpResult<Json> {
        for other in &req.relates_to {
            self.require_memory(other)?;
        }
        if let Some(superseded) = &req.supersedes {
            self.require_memory(superseded)?;
        }

        self.conn
            .query_with_params(
                "MERGE (m:Memory {id: $id})
                 SET m.title = $title, m.body = $body, m.origin_lane = $origin_lane,
                     m.content_label = $content_label, m.evidence = $evidence,
                     m.created_at = $created_at, m.content_sha256 = $hash",
                params(vec![
                    ("id", text(id)),
                    ("title", text(&req.title)),
                    ("body", text(&req.body)),
                    ("origin_lane", text(&req.origin_lane)),
                    ("content_label", text(&req.content_label)),
                    ("evidence", text(&req.evidence)),
                    ("created_at", Value::Int(req.at_epoch)),
                    ("hash", text(hash)),
                ]),
            )
            .map_err(engine)?;

        self.conn
            .query_with_params(
                "MATCH (m:Memory {id: $id})
                 MERGE (l:Lane {name: $lane})
                 MERGE (m)-[:FROM]->(l)",
                params(vec![("id", text(id)), ("lane", text(&req.origin_lane))]),
            )
            .map_err(engine)?;

        for name in &req.about {
            let key = entity_key(name);
            if key.is_empty() {
                continue;
            }
            self.conn
                .query_with_params(
                    "MATCH (m:Memory {id: $id})
                     MERGE (e:Entity {key: $key})
                     ON CREATE SET e.name = $name
                     MERGE (m)-[:ABOUT]->(e)",
                    params(vec![
                        ("id", text(id)),
                        ("key", text(&key)),
                        ("name", text(name.trim())),
                    ]),
                )
                .map_err(engine)?;
        }

        for other in &req.relates_to {
            self.link_in_txn(id, other, "relates")?;
        }
        if let Some(superseded) = &req.supersedes {
            self.link_in_txn(id, superseded, "supersedes")?;
        }

        Ok(json!({
            "id": id,
            "content_sha256": hash,
            "title": req.title,
            "origin_lane": req.origin_lane,
            "content_label": req.content_label,
            "created_at": req.at_epoch,
        }))
    }

    fn link_in_txn(&mut self, from: &str, to: &str, kind: &str) -> OpResult<()> {
        let edge = edge_type(kind)?;
        self.conn
            .query_with_params(
                &format!(
                    "MATCH (a:Memory {{id: $from}}), (b:Memory {{id: $to}})
                     MERGE (a)-[:{edge}]->(b)"
                ),
                params(vec![("from", text(from)), ("to", text(to))]),
            )
            .map_err(engine)?;
        Ok(())
    }

    /// Create a typed edge between two existing memories.
    pub fn link(&mut self, from: &str, to: &str, kind: &str) -> OpResult<Json> {
        let edge = edge_type(kind)?;
        if from == to {
            return Err(Refusal::new(
                "self_link",
                "a memory cannot link to itself",
            ));
        }
        self.require_memory(from)?;
        self.require_memory(to)?;
        self.link_in_txn(from, to, kind)?;
        Ok(json!({"from": from, "to": to, "kind": kind, "edge": edge}))
    }

    /// Entity links for a set of memories: (memory id, entity key, entity name).
    fn entity_links(
        &mut self,
        ids: &[String],
    ) -> OpResult<Vec<(String, String, String)>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let result = self
            .conn
            .query_with_params(
                "MATCH (m:Memory)-[:ABOUT]->(e:Entity)
                 WHERE m.id IN $ids
                 RETURN m.id AS id, e.key AS key, e.name AS name
                 ORDER BY m.id, e.key",
                params(vec![("ids", id_list(ids))]),
            )
            .map_err(engine)?;
        Ok(result
            .rows
            .iter()
            .map(|row| {
                (
                    row[0].as_string().unwrap_or("").to_string(),
                    row[1].as_string().unwrap_or("").to_string(),
                    row[2].as_string().unwrap_or("").to_string(),
                )
            })
            .collect())
    }

    /// Recall what the fleet knows about an entity. Depth 1 returns the
    /// memories about the entity; depth 2 also traverses one hop of
    /// memory-to-memory edges, so a lesson surfaces the lessons it is
    /// connected to. The lane wall filters by audience.
    pub fn recall(&mut self, about: &str, audience: &str, depth: i64) -> OpResult<Json> {
        check_audience(audience)?;
        if !(1..=2).contains(&depth) {
            return Err(Refusal::new("invalid_depth", "depth must be 1 or 2"));
        }
        let key = entity_key(about);

        let direct = self.query_memories(
            &format!(
                "MATCH (m:Memory)-[:ABOUT]->(e:Entity {{key: $key}})
                 RETURN {}
                 ORDER BY m.created_at, m.id",
                cols("m")
            ),
            params(vec![("key", text(&key))]),
        )?;

        // (memory, hop, via) — hop 0 is direct, hop 1 is one edge away.
        let mut entries: Vec<RecallEntry> = direct
            .iter()
            .cloned()
            .map(|memory| (memory, 0, None))
            .collect();

        if depth == 2 {
            let result = self
                .conn
                .query_with_params(
                    &format!(
                        "MATCH (m:Memory)-[:ABOUT]->(e:Entity {{key: $key}})
                         MATCH (m)-[r:RELATES_TO|SUPERSEDES|DERIVED_FROM]-(n:Memory)
                         RETURN {}, type(r) AS via_kind, m.id AS via_from
                         ORDER BY n.created_at, n.id, m.id",
                        cols("n")
                    ),
                    params(vec![("key", text(&key))]),
                )
                .map_err(engine)?;
            let direct_ids: BTreeSet<&str> = direct.iter().map(|m| m.id.as_str()).collect();
            let mut seen: BTreeSet<String> = BTreeSet::new();
            for row in &result.rows {
                let memory = row_to_memory(row);
                if direct_ids.contains(memory.id.as_str()) || !seen.insert(memory.id.clone()) {
                    continue;
                }
                let via_kind = row[8].as_string().unwrap_or("");
                let via_from = row[9].as_string().unwrap_or("").to_string();
                entries.push((memory, 1, Some((via_from, kind_of(via_kind).to_string()))));
            }
        }

        entries.retain(|(memory, _, _)| visible(memory, audience));
        entries.sort_by(|a, b| {
            a.1.cmp(&b.1)
                .then(a.0.created_at.cmp(&b.0.created_at))
                .then(a.0.id.cmp(&b.0.id))
        });

        let ids: Vec<String> = entries.iter().map(|(m, _, _)| m.id.clone()).collect();
        let links = self.entity_links(&ids)?;
        let mut about_by_id: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (memory_id, _key, name) in links {
            about_by_id.entry(memory_id).or_default().push(name);
        }

        let memories: Vec<Json> = entries
            .iter()
            .map(|(memory, hop, via)| {
                let mut out = memory.to_json();
                out["about"] = json!(about_by_id.get(&memory.id).cloned().unwrap_or_default());
                out["hop"] = json!(hop);
                if let Some((from, kind)) = via {
                    out["via"] = json!({"from": from, "kind": kind});
                }
                out
            })
            .collect();

        Ok(json!({
            "about": about,
            "entity_key": key,
            "audience": audience,
            "depth": depth,
            "memories": memories,
        }))
    }

    /// The neighbourhood subgraph around an entity or a memory: the
    /// memories in scope, the entities and lanes they touch, and every
    /// edge among them. This is the "what is X connected to?" answer.
    pub fn neighbours(
        &mut self,
        about: Option<&str>,
        id: Option<&str>,
        audience: &str,
    ) -> OpResult<Json> {
        check_audience(audience)?;
        let (centre, seed_ids) = match (about, id) {
            (Some(name), None) => {
                let key = entity_key(name);
                let found = self.query_memories(
                    &format!(
                        "MATCH (m:Memory)-[:ABOUT]->(e:Entity {{key: $key}})
                         RETURN {}
                         ORDER BY m.created_at, m.id",
                        cols("m")
                    ),
                    params(vec![("key", text(&key))]),
                )?;
                let ids = found
                    .iter()
                    .filter(|m| visible(m, audience))
                    .map(|m| m.id.clone())
                    .collect();
                (json!({"kind": "entity", "key": key, "name": name}), ids)
            }
            (None, Some(memory_id)) => {
                self.require_memory(memory_id)?;
                (
                    json!({"kind": "memory", "id": memory_id}),
                    vec![memory_id.to_string()],
                )
            }
            _ => {
                return Err(Refusal::new(
                    "missing_centre",
                    "give exactly one of about / id",
                ))
            }
        };

        // Expand one hop over memory-to-memory edges, then fetch records.
        let mut all_ids: BTreeSet<String> = seed_ids.iter().cloned().collect();
        if !seed_ids.is_empty() {
            let result = self
                .conn
                .query_with_params(
                    "MATCH (m:Memory)-[:RELATES_TO|SUPERSEDES|DERIVED_FROM]-(n:Memory)
                     WHERE m.id IN $ids
                     RETURN DISTINCT n.id AS id",
                    params(vec![("ids", id_list(&seed_ids))]),
                )
                .map_err(engine)?;
            for row in &result.rows {
                all_ids.insert(row[0].as_string().unwrap_or("").to_string());
            }
        }
        let all_ids: Vec<String> = all_ids.into_iter().collect();

        let mut memories = if all_ids.is_empty() {
            Vec::new()
        } else {
            self.query_memories(
                &format!(
                    "MATCH (m:Memory) WHERE m.id IN $ids
                     RETURN {}
                     ORDER BY m.created_at, m.id",
                    cols("m")
                ),
                params(vec![("ids", id_list(&all_ids))]),
            )?
        };
        memories.retain(|m| visible(m, audience));
        let kept: BTreeSet<String> = memories.iter().map(|m| m.id.clone()).collect();
        let kept_ids: Vec<String> = kept.iter().cloned().collect();

        let mut nodes: Vec<Json> = Vec::new();
        let mut edges: Vec<Json> = Vec::new();

        for memory in &memories {
            nodes.push(json!({
                "id": memory.id,
                "kind": "memory",
                "title": memory.title,
                "content_label": memory.content_label,
                "origin_lane": memory.origin_lane,
                "created_at": memory.created_at,
            }));
        }

        for (memory_id, key, name) in self.entity_links(&kept_ids)? {
            let node_id = format!("entity:{key}");
            if !nodes.iter().any(|n| n["id"].as_str() == Some(node_id.as_str())) {
                nodes.push(json!({"id": node_id, "kind": "entity", "name": name}));
            }
            edges.push(json!({
                "from": memory_id,
                "to": format!("entity:{key}"),
                "kind": "ABOUT",
            }));
        }

        if !kept_ids.is_empty() {
            let result = self
                .conn
                .query_with_params(
                    "MATCH (m:Memory)-[:FROM]->(l:Lane)
                     WHERE m.id IN $ids
                     RETURN m.id AS id, l.name AS name
                     ORDER BY m.id, l.name",
                    params(vec![("ids", id_list(&kept_ids))]),
                )
                .map_err(engine)?;
            for row in &result.rows {
                let memory_id = row[0].as_string().unwrap_or("");
                let lane = row[1].as_string().unwrap_or("");
                let node_id = format!("lane:{lane}");
                if !nodes.iter().any(|n| n["id"].as_str() == Some(node_id.as_str())) {
                    nodes.push(json!({"id": node_id, "kind": "lane", "name": lane}));
                }
                edges.push(json!({"from": memory_id, "to": node_id, "kind": "FROM"}));
            }

            let result = self
                .conn
                .query_with_params(
                    "MATCH (a:Memory)-[r:RELATES_TO|SUPERSEDES|DERIVED_FROM]->(b:Memory)
                     WHERE a.id IN $ids AND b.id IN $ids
                     RETURN a.id AS from_id, type(r) AS kind, b.id AS to_id
                     ORDER BY from_id, kind, to_id",
                    params(vec![("ids", id_list(&kept_ids))]),
                )
                .map_err(engine)?;
            for row in &result.rows {
                edges.push(json!({
                    "from": row[0].as_string().unwrap_or(""),
                    "to": row[2].as_string().unwrap_or(""),
                    "kind": row[1].as_string().unwrap_or(""),
                }));
            }
        }

        nodes.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        edges.sort_by(|a, b| {
            (a["from"].as_str(), a["kind"].as_str(), a["to"].as_str())
                .cmp(&(b["from"].as_str(), b["kind"].as_str(), b["to"].as_str()))
        });

        Ok(json!({"centre": centre, "audience": audience, "nodes": nodes, "edges": edges}))
    }

    /// Recompute every memory's birth hash and name any whose stored
    /// content no longer matches it.
    pub fn verify(&mut self) -> OpResult<Json> {
        let all = self.query_memories(
            &format!("MATCH (m:Memory) RETURN {} ORDER BY m.id", cols("m")),
            BTreeMap::new(),
        )?;
        let mut mismatches: Vec<Json> = Vec::new();
        for memory in &all {
            let computed = content_sha256(
                &memory.title,
                &memory.body,
                &memory.origin_lane,
                &memory.content_label,
                memory.created_at,
            );
            if computed != memory.content_sha256 {
                mismatches.push(json!({
                    "id": memory.id,
                    "stored_sha256": memory.content_sha256,
                    "computed_sha256": computed,
                }));
            }
        }
        Ok(json!({
            "ok": mismatches.is_empty(),
            "checked": all.len(),
            "mismatches": mismatches,
        }))
    }

    /// Node and relationship counts, by label.
    pub fn stats(&mut self) -> OpResult<Json> {
        let count = |conn: &mut Connection, cypher: &str| -> OpResult<i64> {
            let result = conn.query(cypher).map_err(engine)?;
            Ok(result
                .rows
                .first()
                .and_then(|row| row.first())
                .and_then(|v| v.as_int())
                .unwrap_or(0))
        };
        Ok(json!({
            "memories": count(&mut self.conn, "MATCH (m:Memory) RETURN count(m) AS n")?,
            "entities": count(&mut self.conn, "MATCH (e:Entity) RETURN count(e) AS n")?,
            "lanes": count(&mut self.conn, "MATCH (l:Lane) RETURN count(l) AS n")?,
            "relationships": count(&mut self.conn, "MATCH ()-[r]->() RETURN count(r) AS n")?,
        }))
    }

    /// The by-hand surface: run one raw Cypher statement and return its
    /// rows as JSON. Deliberately not exposed over MCP — the MCP surface
    /// is the governed one; this is for a human at a terminal.
    pub fn raw_query(&mut self, cypher: &str) -> OpResult<Json> {
        let result = self.conn.query(cypher).map_err(engine)?;
        let rows: Vec<Json> = result
            .rows
            .iter()
            .map(|row| Json::Array(row.iter().map(value_to_json).collect()))
            .collect();
        Ok(json!({"columns": result.header.columns, "rows": rows}))
    }
}

fn value_to_json(value: &Value) -> Json {
    match value {
        Value::Null => Json::Null,
        Value::Bool(b) => json!(b),
        Value::Int(i) => json!(i),
        Value::Float(f) => serde_json::Number::from_f64(*f).map_or(Json::Null, Json::Number),
        Value::String(s) => json!(s.as_ref()),
        Value::List(items) => Json::Array(items.iter().map(value_to_json).collect()),
        Value::Map(map) => Json::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), value_to_json(v)))
                .collect(),
        ),
        other => json!(format!("{other:?}")),
    }
}
