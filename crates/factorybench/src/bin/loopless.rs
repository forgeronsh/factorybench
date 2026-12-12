//! `loopless`: the factory harness CLI. See `spec/harness.md`.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use factorybench::loopless::backend::Files;
use factorybench::loopless::harness::{Mode, RunOpts, run};
use factorybench::loopless::{hooks, item, schema, summary};
use serde_json::{Value, json};

#[derive(Parser)]
#[command(
    name = "loopless",
    version,
    about = "Run any agent on one work item, observe from outside, write a session report."
)]
struct Cli {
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
    /// Check a JSON file against its schema (picked from its `schema` field) and the named rules.
    Validate { file: PathBuf },
    /// Check an item and print its gate.
    #[command(name = "item-check")]
    ItemCheck { file: PathBuf },
    /// The benchmark: run methods on tasks, score them, report. Reads the same session reports.
    #[command(subcommand)]
    Bench(Box<factorybench::cli::Command>),
    /// Try it in seconds: four throwaway agents on a throwaway repo, no model, no login.
    Demo {
        #[arg(long)]
        dir: Option<PathBuf>,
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

async fn bench(c: factorybench::cli::Command) -> anyhow::Result<ExitCode> {
    use factorybench::cli::{self, Command};
    use factorybench::exec;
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

async fn real_main() -> anyhow::Result<ExitCode> {
    match Cli::parse().cmd {
        Cmd::Bench(c) => bench(*c).await,
        Cmd::Demo { dir } => {
            factorybench::loopless::demo::demo(dir)?;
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
                json,
                agent,
            } = *a;
            let stem = item
                .file_stem()
                .map_or("item".into(), |s| s.to_string_lossy().to_string());
            let out = out.unwrap_or_else(|| PathBuf::from("loopless-out").join(&stem));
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
