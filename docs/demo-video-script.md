# Demo video script — weft (target: under 2 minutes)

One terminal, one take if possible. `scripts/demo.sh` produces every
shot in order; narrate over it. Font large, window ~100 columns.

| Time | Shot (terminal shows) | Narration |
|---|---|---|
| 0:00–0:12 | Title card / README top | "Agent fleets learn lessons — and forget them in flat files. weft is graph memory for a fleet: lessons as a graph in Relate, Neo4j's embedded graph database." |
| 0:12–0:35 | Demo step 1: four `remember` calls, each returning an id + `content_sha256` | "Every memory is born with provenance — the lane that learned it, a content label, the evidence — and a hash of its content. No label, no lane, no evidence: refused by name, nothing written." |
| 0:35–0:50 | Step 2 vs step 3: recall depth 1, then depth 2 — the linked lesson appears with `hop: 1` and `via` | "Ask what we know about Relate. Depth two doesn't grep — it traverses. The linked lesson surfaces, with the edge it arrived on." |
| 0:50–1:05 | Step 4: `neighbours` subgraph JSON — memory, entity, and lane nodes with edges | "And the neighbourhood: the lessons, the entities, the lanes, and every edge between them. That is 'what is X connected to' as data." |
| 1:05–1:25 | Step 5: the wall — sfw recall shows one entry, nsfw recall shows both | "The lane wall: same origin lane, two labels. An SFW audience never sees the NSFW-labelled memory. The wall reads the label, never the origin — and the default fails closed." |
| 1:25–1:38 | Step 6: `verify` → `ok: true, checked: 5` | "Every birth hash recomputed. Tamper with a stored lesson and verify names it — there's a test that does exactly that." |
| 1:38–1:52 | Step 7: MCP transcript through `weft serve` | "Same store, second surface: five governed tools over MCP. Raw Cypher stays a by-hand surface — agents don't get it." |
| 1:52–2:00 | Step 8: Neo4j's own `relate` CLI counts 5 memories in weft's file | "And the proof it's a real Relate graph: Neo4j's own CLI opens weft's file and reads the same store. One file, no server, no key. weft — graph memory for agent fleets." |

Fallback if a shot runs long: drop step 4's narration to one sentence
("The neighbourhood subgraph — nodes and edges as data.") and tighten
step 1 to the first two `remember` calls on camera.
