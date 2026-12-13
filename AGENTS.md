# AGENTS.md — weft

## What this repo is

Graph memory for AI agent fleets, powered by Relate — Neo4j's
embedded graph database.

A fleet of agents learns lessons in separate lanes and forgets them
in flat files; weft keeps the lessons as a property graph in a
single Relate store (one `.rl` file). Every memory is born with
provenance, entities are nodes, and the connections between lessons
are edges an agent can traverse.

One Rust binary, two surfaces, same governed operations:

- **CLI** — scriptable, one JSON object per command, made to be
  driven by code *and* run by a human by hand.
- **MCP server** (`weft serve`, stdio) — five tools: `memory_remember`,
  `memory_recall`, `memory_link`, `memory_neighbours`,
  `memory_verify`.

No server to run, no paid key, no network: Relate is embedded in
the binary and the whole store is one file. Licence: Apache-2.0.
Package: `weft` 0.1.0, edition 2024 (root `Cargo.toml`).

## Layout

- `src/` — the binary.
- `scripts/` — includes `demo.sh`, the full end-to-end path.
- `tests/`, `docs/` (`demo-video-script.md` in the evidence pack).

## Build / run entry points (evidence: README, Cargo.toml)

Prerequisites: a Rust toolchain (rustup, stable). Nothing else —
no database server, no API key.

```bash
cargo build --release
./scripts/demo.sh            # the full end-to-end path, ~1 minute
```

By hand (store defaults to `./weft.rl`; pass `--db <path>` or set
`WEFT_DB`):

```bash
W=./target/release/weft
$W remember --title "..." --body "..." --lane research --label sfw --evidence "..." --about relate
$W recall --about relate --depth 2
$W neighbours --about relate
$W verify
$W cypher "MATCH (m:Memory) RETURN count(m)"
```

As an MCP server, the README shows an `mcpServers` entry running
the `weft` binary (see the README for the full JSON snippet).

`flake.nix` provides a reproducible dev environment (fleet pin).

## Agent memory and skills

- Repo memory, if present, lives under `.agents/memory/`; check it
  before starting. Note weft itself is a memory system — do not
  confuse the product's `.rl` store with repo agent memory.
- Skills slots, if present, are `.claude/skills/` for Claude Code;
  the evidence pack lists no skills entries for this repo.
