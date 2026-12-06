#!/usr/bin/env bash
# weft demo — the end-to-end path, exactly as the demo video shows it.
#
#   store -> link -> recall (with the graph actually traversed)
#         -> neighbourhood subgraph -> the lane wall -> verify
#         -> the same store over MCP -> the same store read by
#            Neo4j's own Relate CLI.
#
# Usage: scripts/demo.sh [db-path]     (default: demo.rl, recreated)
set -euo pipefail
cd "$(dirname "$0")/.."

DB="${1:-demo.rl}"
rm -f "$DB"

if [ -x ./target/release/weft ]; then
  WEFT="./target/release/weft"
else
  cargo build --release --quiet
  WEFT="./target/release/weft"
fi

# Pretty-print JSON when python3 is around; raw JSON otherwise.
if command -v python3 >/dev/null 2>&1; then
  pp() { python3 -m json.tool; }
else
  pp() { cat; }
fi

step() { printf '\n=== %s ===\n' "$1"; }

step "1. remember: three lessons are born with provenance and a content hash"
"$WEFT" remember --db "$DB" \
  --title "Freeze-hash identity holds only on IEEE-conforming interpreters" \
  --body "A .pyc written by a non-conforming interpreter is itself non-conforming; the G1 golden re-run is the detecting control." \
  --lane qompass-research --label sfw \
  --evidence "Kimodo seat record, 2026-12-05" \
  --about kimodo --about python --at 1796000000 | pp

OUT2=$("$WEFT" remember --db "$DB" \
  --title "A Relate store is one .rl file" \
  --body "WAL, snapshot, and catalog live in a single host file; the vendor CLI opens the same path and reads the same graph." \
  --lane qompass-research --label sfw \
  --evidence "Relate 1.5.0 documentation, verified 2026-12-06" \
  --about relate --about weft --at 1796000100)
echo "$OUT2" | pp
ID2=$(echo "$OUT2" | grep -o '"id":"m_[0-9a-f]*"' | head -1 | cut -d'"' -f4)

"$WEFT" remember --db "$DB" \
  --title "Cypher alternation traverses several relationship types in one pattern" \
  --body "[:RELATES_TO|SUPERSEDES|DERIVED_FROM] lets a single traversal follow every memory-to-memory edge kind." \
  --lane qompass-research --label sfw \
  --evidence "weft recall depth-2 test, 2026-12-06" \
  --about cypher --relates "$ID2" --at 1796000200 | pp

step "2. recall depth 1: what do we know about relate?"
"$WEFT" recall --db "$DB" --about relate | pp

step "3. recall depth 2: the traversal pulls in the linked lesson (hop 1, via)"
"$WEFT" recall --db "$DB" --about relate --depth 2 | pp

step "4. neighbours: the subgraph around relate"
"$WEFT" neighbours --db "$DB" --about relate | pp

step "5. the lane wall: the label decides, never the origin lane"
"$WEFT" remember --db "$DB" \
  --title "Lane-wall demonstration entry" \
  --body "An innocuous body. The nsfw label alone is what the sfw-audience wall filters on." \
  --lane ntranch-lane --label nsfw \
  --evidence "weft control test: control_lane_wall_hides_nsfw_from_sfw_audience" \
  --about wall-demo --at 1796000300 | pp
"$WEFT" remember --db "$DB" \
  --title "Open companion entry for the wall demo" \
  --body "sfw-labelled, so every audience sees it; it exists so the wall has something to contrast against. Same origin lane as the restricted entry." \
  --lane ntranch-lane --label sfw \
  --evidence "weft control test: control_lane_wall_hides_nsfw_from_sfw_audience" \
  --about wall-demo --at 1796000400 | pp
echo "--- recall wall-demo, default audience (sfw): the nsfw entry is absent"
"$WEFT" recall --db "$DB" --about wall-demo | pp
echo "--- recall wall-demo, audience nsfw: both entries appear"
"$WEFT" recall --db "$DB" --about wall-demo --audience nsfw | pp

step "6. verify: every birth hash recomputed"
"$WEFT" verify --db "$DB" | pp

step "7. the same store over MCP (what an agent sees)"
# MCP is one JSON object per line, so pretty-print line by line.
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}' \
  '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"memory_recall","arguments":{"about":"relate","depth":2}}}' \
  | "$WEFT" serve --db "$DB" \
  | while IFS= read -r line; do echo "$line" | pp; done

step "8. cross-check: Neo4j's own Relate CLI reads the same store"
RELATE="${RELATE_BIN:-$HOME/.local/bin/relate}"
if [ -x "$RELATE" ]; then
  "$RELATE" --database "$DB" --read-only --mode envelope \
    "MATCH (m:Memory) RETURN count(m) AS memories"
  "$RELATE" --database "$DB" --read-only --mode envelope \
    "MATCH (a:Memory)-[:RELATES_TO]->(b:Memory) RETURN a.title AS from_title, b.title AS to_title"
else
  echo "(relate CLI not installed; skipping the cross-check)"
fi

step "demo complete"
"$WEFT" stats --db "$DB" | pp
