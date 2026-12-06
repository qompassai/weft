//! weft CLI: the by-hand surface. Every command prints one JSON object;
//! refusals are named, printed to stderr as JSON, and exit 1; usage
//! errors exit 2. `weft serve` runs the MCP server over stdio.

use std::collections::BTreeMap;
use std::env;
use std::io::{BufReader, stdin, stdout};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use weft::{OpResult, Remember, Store};

const USAGE: &str = "\
weft — graph memory for agent fleets (Relate-backed)

USAGE:
  weft <command> [--db <path>] [flags]
  The store defaults to $WEFT_DB or ./weft.rl (a single .rl file).

COMMANDS:
  remember    --title T --body B --lane L --label sfw|nsfw --evidence E
              [--about NAME ...] [--relates ID ...] [--supersedes ID] [--at EPOCH]
  recall      --about NAME [--audience sfw|nsfw] [--depth 1|2]
  link        --from ID --to ID [--kind relates|supersedes|derived_from]
  neighbours  (--about NAME | --id ID) [--audience sfw|nsfw]
  verify      recompute every birth hash; name any mismatch
  stats       node and relationship counts
  cypher      <statement...>   by-hand surface; not exposed over MCP
  serve       MCP server over stdio (the governed surface)

Every command prints one JSON object. Refusals are named and exit 1.
";

struct Flags {
    single: BTreeMap<String, String>,
    multi: BTreeMap<String, Vec<String>>,
}

fn parse_flags(args: &[String]) -> Result<Flags, String> {
    let mut flags = Flags {
        single: BTreeMap::new(),
        multi: BTreeMap::new(),
    };
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        let Some(key) = arg.strip_prefix("--") else {
            return Err(format!("unexpected positional argument: {arg}"));
        };
        let Some(value) = args.get(i + 1) else {
            return Err(format!("flag --{key} needs a value"));
        };
        flags.single.insert(key.to_string(), value.clone());
        flags.multi.entry(key.to_string()).or_default().push(value.clone());
        i += 2;
    }
    Ok(flags)
}

fn now_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn open(db: &str) -> Result<Store, ExitCode> {
    Store::open(db).map_err(|refusal| {
        eprintln!("{}", refusal.to_json());
        ExitCode::from(1)
    })
}

fn exec(db: &str, op: impl FnOnce(&mut Store) -> OpResult<serde_json::Value>) -> ExitCode {
    let mut store = match open(db) {
        Ok(store) => store,
        Err(code) => return code,
    };
    match op(&mut store) {
        Ok(value) => {
            println!("{value}");
            ExitCode::SUCCESS
        }
        Err(refusal) => {
            eprintln!("{}", refusal.to_json());
            ExitCode::from(1)
        }
    }
}

fn usage_error(message: &str) -> ExitCode {
    eprintln!("usage error: {message}");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let argv: Vec<String> = env::args().skip(1).collect();
    if argv.is_empty() {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    }
    let command = argv[0].as_str();
    if matches!(command, "help" | "--help" | "-h") {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }

    // cypher takes a free-form statement: pull --db out, join the rest.
    if command == "cypher" {
        let mut db = env::var("WEFT_DB").unwrap_or_else(|_| "weft.rl".to_string());
        let mut words: Vec<String> = Vec::new();
        let mut i = 1;
        while i < argv.len() {
            if argv[i] == "--db" && i + 1 < argv.len() {
                db = argv[i + 1].clone();
                i += 2;
            } else {
                words.push(argv[i].clone());
                i += 1;
            }
        }
        let statement = words.join(" ");
        if statement.trim().is_empty() {
            return usage_error("cypher needs a statement");
        }
        return exec(&db, |store| store.raw_query(&statement));
    }

    let flags = match parse_flags(&argv[1..]) {
        Ok(flags) => flags,
        Err(message) => return usage_error(&message),
    };
    let db = flags
        .single
        .get("db")
        .cloned()
        .or_else(|| env::var("WEFT_DB").ok())
        .unwrap_or_else(|| "weft.rl".to_string());
    let get = |key: &str| flags.single.get(key).cloned().unwrap_or_default();
    let get_or = |key: &str, fallback: &str| {
        flags
            .single
            .get(key)
            .cloned()
            .unwrap_or_else(|| fallback.to_string())
    };

    match command {
        "serve" => {
            let mut store = match open(&db) {
                Ok(store) => store,
                Err(code) => return code,
            };
            let input = BufReader::new(stdin());
            match weft::mcp::serve(&mut store, input, stdout().lock()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("serve error: {e}");
                    ExitCode::from(1)
                }
            }
        }
        "remember" => exec(&db, |store| {
            store.remember(&Remember {
                title: get("title"),
                body: get("body"),
                origin_lane: get("lane"),
                content_label: get("label"),
                evidence: get("evidence"),
                about: flags.multi.get("about").cloned().unwrap_or_default(),
                relates_to: flags.multi.get("relates").cloned().unwrap_or_default(),
                supersedes: flags.single.get("supersedes").cloned(),
                at_epoch: flags
                    .single
                    .get("at")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or_else(now_epoch),
            })
        }),
        "recall" => {
            if get("about").is_empty() {
                return usage_error("recall needs --about");
            }
            let depth = match get_or("depth", "1").parse::<i64>() {
                Ok(depth) => depth,
                Err(_) => return usage_error("--depth must be an integer"),
            };
            exec(&db, |store| {
                store.recall(&get("about"), &get_or("audience", "sfw"), depth)
            })
        }
        "link" => {
            if get("from").is_empty() || get("to").is_empty() {
                return usage_error("link needs --from and --to");
            }
            exec(&db, |store| {
                store.link(&get("from"), &get("to"), &get_or("kind", "relates"))
            })
        }
        "neighbours" => {
            let about = get("about");
            let id = get("id");
            exec(&db, |store| {
                store.neighbours(
                    if about.is_empty() { None } else { Some(&about) },
                    if id.is_empty() { None } else { Some(&id) },
                    &get_or("audience", "sfw"),
                )
            })
        }
        "verify" => exec(&db, |store| store.verify()),
        "stats" => exec(&db, |store| store.stats()),
        other => usage_error(&format!("unknown command: {other}")),
    }
}
