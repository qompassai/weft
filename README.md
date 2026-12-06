# weft

**Graph memory for AI agent fleets, powered by [Relate](https://relatedb.ai)** — Neo4j's embedded graph database.

A fleet of agents learns lessons in separate lanes and forgets them in flat files: the next agent greps markdown, misses the connection, and re-learns the lesson the hard way. weft keeps the lessons as a **property graph** in a single Relate store (one `.rl` file). Every memory is born with provenance, entities are nodes, and the connections between lessons are edges an agent can traverse:

> "What do we know about X — and what is it connected to?"

One Rust binary, two surfaces, same governed operations:

- **CLI** — scriptable, one JSON object per command, made to be driven by code *and* run by a human by hand.
- **MCP server** (`weft serve`, stdio) — five tools an agent calls: `memory_remember`, `memory_recall`, `memory_link`, `memory_neighbours`, `memory_verify`.

No server to run, no paid key, no network: Relate is embedded in the binary and the whole store is one file you can copy, diff, and hand to Neo4j's own `relate` CLI — it reads the same graph (step 8 of the demo proves it).

## Quickstart

Prerequisites: a Rust toolchain (`rustup`, stable). Nothing else — no database server, no API key.

```bash
cargo build --release
./scripts/demo.sh            # the full end-to-end path, ~1 minute
```

Or by hand:

```bash
W=./target/release/weft

$W remember --title "A Relate store is one .rl file" \
  --body "WAL, snapshot, and catalog live in a single host file." \
  --lane research --label sfw \
  --evidence "Relate 1.5.0 documentation" \
  --about relate

$W recall --about relate --depth 2     # depth 2 traverses the links
$W neighbours --about relate           # the subgraph around an entity
$W verify                               # recompute every birth hash
$W cypher "MATCH (m:Memory) RETURN count(m)"   # by-hand Cypher
```

The store defaults to `./weft.rl`; pass `--db <path>` or set `WEFT_DB`.

### As an MCP server

```json
{
  "mcpServers": {
    "weft": {
      "command": "/path/to/weft",
      "args": ["serve", "--db", "/path/to/fleet.rl"]
    }
  }
}
```

## How Relate is used (the meaningful part)

weft is not a key-value shim over a graph store; the graph does the work:

- **Embedded engine, real Cypher.** All storage and traversal runs through the `relate` crate (Relate 1.5.0) — `MERGE` for idempotent birth, parameterized Cypher throughout, explicit transactions for multi-write operations.
- **Traversal is the recall.** Depth-2 recall is one Cypher pattern — `[:RELATES_TO|SUPERSEDES|DERIVED_FROM]` — following the edges between lessons, so a lesson surfaces the lessons it supersedes and derives from.
- **One file, two engines.** The store is a standard Relate `.rl` file: `relate --database fleet.rl "MATCH (m:Memory) RETURN m"` in Neo4j's CLI reads exactly what weft wrote.
- **Deterministic.** Memory ids derive from a SHA-256 birth hash of the canonical content, so the same lesson stored twice is the same node — and a tampered store fails `verify` by name.

## Lane law

weft borrows its governance from Bloch, the estate memory system it is shaped after:

- **Birth metadata from birth.** A candidate memory without a content label, an origin lane, or evidence is *refused by name* and nothing is written: `unlabelled_candidate`, `missing_origin_lane`, `missing_evidence`. There is no "classify it later."
- **A closed label set.** Content labels are exactly `sfw` / `nsfw`; anything else is `invalid_content_label`.
- **The wall is on the label, not the origin.** Recall for an `sfw` audience never returns an `nsfw`-labelled memory — wherever it was learned. The default audience is `sfw`: the restricted side fails closed.
- **Hash-bound integrity.** Every memory carries `content_sha256` over its title, body, lane, label, and birth epoch. `verify` recomputes all of them and names any memory whose stored content no longer matches its birth hash.
- **Raw Cypher is a by-hand surface only.** The CLI has a `cypher` command for a human at a terminal; the MCP surface deliberately does not expose it. Agents get the governed tools.

## Data model

```
(:Lane)  <-[:FROM]-  (:Memory)  -[:ABOUT]->  (:Entity)
                         |
                         +--[:RELATES_TO]--->  (:Memory)
                         +--[:SUPERSEDES]--->  (:Memory)
                         +--[:DERIVED_FROM]-> (:Memory)

(:Memory) { id, title, body, origin_lane, content_label,
            evidence, created_at, content_sha256 }
(:Entity) { key, name }        key = trimmed, lowercased name
(:Lane)   { name }
```

## Tests

```bash
cargo test
```

13 tests, half validation, half adversarial. Every claimed gate ships with a planted-error control:

- `control_lane_wall_hides_nsfw_from_sfw_audience` — an `nsfw` memory exists in the store; an `sfw` recall must not contain it.
- `control_tampered_body_fails_verify` — a body rewritten behind the library's back with raw Cypher must be named by `verify`.

Plus named-refusal coverage (nothing written on refusal), idempotent remember, depth-2 traversal, the neighbourhood subgraph, a file-store persistence round-trip, and a full MCP transcript test.

## Provenance

Built for the **Relate by Neo4j Hackathon** (December 2026). Started 2026-12-06. Development was AI-assisted (Claude, by Anthropic) under human direction; the design constraints — lane law, named refusals, planted-error controls — are the human author's, and every gate result in the test suite was run and verified on a real machine.

## License

Apache-2.0. Relate itself is Apache-2.0 (© Neo4j).
