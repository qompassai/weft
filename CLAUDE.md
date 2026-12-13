# CLAUDE.md — weft

Read `AGENTS.md` first: it is the primary instruction file for this
repo. Do not assume another instruction file was auto-loaded. If
anything here conflicts with `AGENTS.md`, surface the conflict
instead of silently weakening the repo rules in `AGENTS.md`.

## Claude Code notes

- Skills discovery: `.claude/skills/` if present; the evidence pack
  lists no skills entries for this repo.
- Memory: repo memory, if present, lives under `.agents/memory/`.
  The product's own graph store is a `.rl` file (`./weft.rl` by
  default, or `--db` / `WEFT_DB`) — a different thing.
- Preferred verification route: `./scripts/demo.sh` is the README's
  full end-to-end path, and `weft verify` recomputes every birth
  hash; use those before inventing new checks.
- Keep both surfaces governed by the same operations: CLI and the
  `weft serve` MCP tools are two faces of one binary.
