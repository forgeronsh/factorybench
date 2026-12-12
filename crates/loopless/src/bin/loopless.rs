//! `loopless`: the factory harness CLI. See `spec/harness.md`.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use loopless::loopless::backend::Files;
use loopless::loopless::harness::{Mode, RunOpts, run};
use loopless::loopless::{hooks, item, pilot, plugin, schema, summary};
use serde_json::{Value, json};

#[derive(Parser)]
#[command(
    name = "loopless",
    version,
    about = "Run any agent on one work item, observe from outside, write a session report."
)]
struct Cli {
    /// Where a pilot keeps items, agents and runs (default `$LOOPLESS_HOME`, else `~/.loopless`).
    #[arg(long, global = true)]
    home: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Clone, Copy, ValueEnum)]
enum WorkMode {
    Worktree,
    Full,
    Shallow,
}

#[derive(clap::Args)]
struct RunArgs {
    /// Item file, or an item id with --backend.
    item: PathBuf,
    #[arg(long)]
    backend: Option<PathBuf>,
    #[arg(long)]
    repo: Option<String>,
    #[arg(long, value_enum, default_value = "full")]
    workspace: WorkMode,
    #[arg(long)]
    dir: Option<PathBuf>,
    #[arg(long)]
    keep: bool,
    #[arg(long)]
    out: Option<PathBuf>,
    #[arg(long)]
    run_id: Option<String>,
    #[arg(long)]
    check: Option<String>,
    /// Hidden tests copied over a copy of the final workspace before the check.
    #[arg(long)]
    overlay: Option<PathBuf>,
    #[arg(long, default_value = "none")]
    usage: String,
    #[arg(long, default_value = "none")]
    stdin: String,
    #[arg(long)]
    timeout: Option<f64>,
    #[arg(long)]
    budget_usd: Option<f64>,
    #[arg(long)]
    max_turns: Option<u32>,
    #[arg(long)]
    require_ready: bool,
    /// Exit code of the agent that means "I cannot go on" (event work.blocked).
    #[arg(long)]
    blocked_exit: Option<i64>,
    /// With a backend: close the item when the check passes.
    #[arg(long)]
    close_on_pass: bool,
    #[arg(long)]
    clean_env: bool,
    /// Where the item comes from: `file` (default, or `source` of `<home>/config.toml`) or a plugin.
    #[arg(long)]
    source: Option<String>,
    /// The name written in the report (`agent.name`); default: the command, or the script it runs.
    #[arg(long)]
    agent_name: Option<String>,
    /// A plugin whose hooks receive the events (repeatable).
    #[arg(long = "plugin")]
    plugins: Vec<String>,
    /// Print the session report as JSON instead of the short summary.
    #[arg(long)]
    json: bool,
    #[arg(last = true, required = true)]
    agent: Vec<String>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run an agent command on an item. The agent command goes after `--`.
    Run(Box<RunArgs>),
    /// Start a run in the background and return at once. For a pilot: see docs/pilot.md.
    Start {
        /// An item file, or an id of `<home>/items/<id>.json`.
        item: String,
        /// A named agent of `<home>/agents.toml`.
        #[arg(long)]
        agent: String,
        /// A run this one follows (a reviewer after a coder): its folder is `$LOOPLESS_PREV_DIR`.
        #[arg(long)]
        after: Option<String>,
        /// Where the item comes from: `file` (default, or `source` of `<home>/config.toml`) or a plugin.
        #[arg(long)]
        source: Option<String>,
    },
    /// Call a command of a plugin: `loopless plugin NAME -- ARGS`.
    Plugin {
        name: String,
        #[arg(last = true)]
        args: Vec<String>,
    },
    /// List the runs of the home, oldest first.
    Runs {
        #[arg(long)]
        json: bool,
    },
    /// The state of a run as one short JSON object.
    Status { run: String },
    /// Wait for a run to end, then print its status. Exit 0 done, 1 any other end, 5 still running.
    Wait {
        run: String,
        /// Seconds to wait at most.
        #[arg(long)]
        timeout: Option<f64>,
    },
    /// The last things the agent did, one short line each.
    Tail {
        run: String,
        #[arg(short, default_value_t = 15)]
        n: usize,
    },
    /// Stop a running agent: the session is recorded as killed.
    Stop { run: String },
    /// The final message of a finished run, verbatim.
    Result { run: String },
    /// Check a JSON file against its schema (picked from its `schema` field) and the named rules.
    Validate { file: PathBuf },
    /// Check an item and print its gate.
    #[command(name = "item-check")]
    ItemCheck { file: PathBuf },
    /// The benchmark: run methods on tasks, score them, report. Reads the same session reports.
    #[command(subcommand)]
    Bench(Box<loopless::cli::Command>),
    /// Try it in seconds: four throwaway agents on a throwaway repo, no model, no login.
    Demo {
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// A local, read-only view of the runs, items and indicators of this machine, in the terminal.
    Ui {
        /// A folder searched for session reports (`loopless.session/0`), besides the runs of the
        /// home. Repeatable.
        #[arg(long = "reports")]
        reports: Vec<PathBuf>,
        /// Print one frame as text and leave (for documentation and tests).
        #[arg(long)]
        snapshot: bool,
        /// With --snapshot: the page (home, runs, items, indicators, settings).
        #[arg(long, default_value = "home")]
        page: String,
        /// With --snapshot: the size, `WIDTHxHEIGHT`.
        #[arg(long, default_value = "120x36")]
        size: String,
        /// With --snapshot: keep the colours as ANSI escape sequences.
        #[arg(long)]
        ansi: bool,
        /// With --snapshot: the moment of the animation, in seconds.
        #[arg(long, default_value_t = 2.0)]
        at: f64,
        /// With --snapshot: open the card of this run.
        #[arg(long)]
        run: Option<String>,
    },
    /// Deliver the events of a finished run to a backend again (idempotent).
    Deliver {
        out: PathBuf,
        #[arg(long)]
        backend: PathBuf,
        #[arg(long)]
        close_on_pass: bool,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    match real_main().await {
        Ok(code) => code,
        Err(e) => {
            eprintln!("loopless: {e:#}");
            ExitCode::from(2)
        }
    }
}

async fn bench(c: loopless::cli::Command) -> anyhow::Result<ExitCode> {
    use loopless::cli::{self, Command};
    use loopless::exec;
    let code = match c {
        Command::Plan(args) => cli::plan(&args).map(|()| ExitCode::SUCCESS),
        Command::Prompt(cmd) => cli::prompt(&cmd).map(|()| ExitCode::SUCCESS),
        Command::Validate { methods } => cli::validate(&methods).map(|()| ExitCode::SUCCESS),
        Command::Run(cmd) => exec::run(cmd).await,
        Command::Resume(cmd) => exec::resume(cmd).await,
        Command::Report(cmd) => exec::report_cmd(cmd),
        Command::Sessions { run_dir, reviewer } => exec::sessions_cmd(&run_dir, &reviewer),
        Command::Baseline { run_dir, json } => exec::baseline_cmd(&run_dir, json),
        Command::Tasks { dir } => exec::tasks_cmd(&dir),
        Command::Doctor(args) => exec::doctor(&args).await,
    }?;
    Ok(code)
}

fn pilot_cmd(home: PathBuf, cmd: Cmd) -> anyhow::Result<ExitCode> {
    let code = match cmd {
        Cmd::Start {
            item,
            agent,
            after,
            source,
        } => pilot::start(&home, &item, &agent, after.as_deref(), source.as_deref())?,
        Cmd::Runs { json } => {
            let all = pilot::runs(&home)?;
            if json {
                println!("{}", Value::Array(all));
            } else {
                for r in &all {
                    println!(
                        "{:<34} {:<9} {:<9} {}",
                        r["run"].as_str().unwrap_or(""),
                        r["state"].as_str().unwrap_or(""),
                        r["agent"].as_str().unwrap_or(""),
                        r["item"].as_str().unwrap_or("")
                    );
                }
            }
            0
        }
        Cmd::Status { run } => {
            println!("{}", pilot::status(&home, &run)?);
            0
        }
        Cmd::Wait { run, timeout } => {
            let s = pilot::wait(&home, &run, timeout)?;
            println!("{s}");
            pilot::exit_of(&s)
        }
        Cmd::Tail { run, n } => {
            for l in pilot::tail(&home, &run, n)? {
                println!("{l}");
            }
            0
        }
        Cmd::Stop { run } => {
            println!("{}", pilot::stop(&home, &run)?);
            0
        }
        Cmd::Result { run } => match pilot::result(&home, &run)? {
            Some(t) => {
                println!("{t}");
                0
            }
            None => {
                eprintln!("loopless: {run} has no final message yet");
                1
            }
        },
        Cmd::Plugin { name, args } => {
            let (ok, out, err) = plugin::Plugin::load(&home, &name)?.passthrough(&home, &args)?;
            print!("{out}");
            eprint!("{err}");
            u8::from(!ok)
        }
        _ => 2,
    };
    Ok(ExitCode::from(code))
}

async fn real_main() -> anyhow::Result<ExitCode> {
    let cli = Cli::parse();
    let home_flag = cli.home.clone();
    if matches!(
        cli.cmd,
        Cmd::Start { .. }
            | Cmd::Runs { .. }
            | Cmd::Status { .. }
            | Cmd::Wait { .. }
            | Cmd::Tail { .. }
            | Cmd::Stop { .. }
            | Cmd::Result { .. }
            | Cmd::Plugin { .. }
    ) {
        return pilot_cmd(pilot::home(cli.home)?, cli.cmd);
    }
    match cli.cmd {
        Cmd::Start { .. }
        | Cmd::Runs { .. }
        | Cmd::Status { .. }
        | Cmd::Wait { .. }
        | Cmd::Tail { .. }
        | Cmd::Stop { .. }
        | Cmd::Result { .. }
        | Cmd::Plugin { .. } => Ok(ExitCode::from(2)),
        Cmd::Bench(c) => bench(*c).await,
        Cmd::Ui {
            reports,
            snapshot,
            page,
            size,
            ansi,
            at,
            run,
        } => {
            let home = pilot::home(home_flag)?;
            if snapshot {
                let frame = loopless::view::frame(&home, &reports, &page, &size, ansi, at, run)?;
                print!("{frame}");
                Ok(ExitCode::SUCCESS)
            } else {
                loopless::view::run(loopless::view::Options { home, reports })?;
                Ok(ExitCode::SUCCESS)
            }
        }
        Cmd::Demo { dir } => {
            loopless::loopless::demo::demo(dir)?;
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Validate { file } => {
            let text = std::fs::read_to_string(&file)?;
            let docs: Vec<Value> = if file.extension().is_some_and(|e| e == "jsonl") {
                text.lines()
                    .filter(|l| !l.trim().is_empty())
                    .map(serde_json::from_str)
                    .collect::<Result<_, _>>()?
            } else {
                vec![serde_json::from_str(&text)?]
            };
            let mut bad = 0;
            for d in &docs {
                let (kind, problems) = schema::check(d)?;
                if problems.is_empty() {
                    println!("ok {kind}");
                } else {
                    bad += 1;
                    println!("invalid {kind}: {}", problems.join("; "));
                }
            }
            Ok(ExitCode::from(u8::from(bad > 0)))
        }
        Cmd::ItemCheck { file } => {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(file)?)?;
            let problems = schema::schema_errors("item", &v)?;
            if !problems.is_empty() {
                println!("invalid item: {}", problems.join("; "));
                return Ok(ExitCode::from(1));
            }
            let g = item::gate(&v);
            println!("{g}");
            Ok(ExitCode::from(u8::from(g["ready"] != true)))
        }
        Cmd::Deliver {
            out,
            backend,
            close_on_pass,
        } => {
            let r: Value =
                serde_json::from_str(&std::fs::read_to_string(out.join("report.json"))?)?;
            let pass = r["outcome"]["check"]["result"] == "pass";
            let defs = hooks::load_hooks(&backend, close_on_pass, pass);
            let n = hooks::deliver(&out, &Files::new(&backend), &defs)?;
            println!("{}", json!({"delivered": n}));
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Run(a) => {
            let RunArgs {
                item,
                backend,
                repo,
                workspace,
                dir,
                keep,
                out,
                run_id,
                check,
                overlay,
                usage,
                stdin,
                timeout,
                budget_usd,
                max_turns,
                require_ready,
                blocked_exit,
                close_on_pass,
                clean_env,
                source,
                agent_name,
                plugins,
                json,
                agent,
            } = *a;
            let stem = item
                .file_stem()
                .map_or("item".into(), |s| s.to_string_lossy().to_string());
            let out = out.unwrap_or_else(|| PathBuf::from("loopless-out").join(&stem));
            let home = pilot::home(home_flag)?;
            let source = match source {
                Some(s) => s,
                None => plugin::config(&home)?
                    .source
                    .unwrap_or_else(|| "file".into()),
            };
            let item = if source == "file" {
                item
            } else {
                // The plugin gives the item: it is written next to the report, as the run's input.
                let id = item.to_string_lossy().to_string();
                let doc = plugin::Plugin::load(&home, &source)?.fetch_item(&home, &id)?;
                std::fs::create_dir_all(&out)?;
                let f = out.join("source-item.json");
                std::fs::write(&f, serde_json::to_string_pretty(&doc)?)?;
                f
            };
            let o = RunOpts {
                item_file: item,
                backend,
                run_id,
                repo,
                argv: agent,
                mode: match workspace {
                    WorkMode::Worktree => Mode::Worktree,
                    WorkMode::Full => Mode::Full,
                    WorkMode::Shallow => Mode::Shallow,
                },
                dir,
                keep,
                out,
                check,
                overlay,
                usage,
                stdin,
                timeout_s: timeout,
                budget_usd,
                max_turns,
                require_ready,
                blocked_exit,
                close_on_pass,
                clean_env,
                agent_name,
                plugins,
                home: Some(home),
            };
            let r = run(&o)?;
            if r.code == 0 && json {
                println!("{}", serde_json::to_string_pretty(&r.report)?);
            } else if r.code == 0 {
                print!(
                    "{}",
                    summary::session(&r.report, &r.out, &summary::Style::stdout())
                );
            } else if r.code == 3 {
                eprintln!(
                    "loopless: the item is not ready (needs a criterion, a proof, a real intention): {}",
                    r.report["gate"]
                );
            } else {
                eprintln!("loopless: {}", r.report);
            }
            Ok(ExitCode::from(u8::try_from(r.code).unwrap_or(4)))
        }
    }
}
