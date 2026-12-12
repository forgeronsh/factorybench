use std::process::ExitCode;

use clap::Parser;
use factorybench::cli::{self, Cli, Command};
use factorybench::exec;

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Plan(args) => cli::plan(&args).map(|()| ExitCode::SUCCESS),
        Command::Prompt(cmd) => cli::prompt(&cmd).map(|()| ExitCode::SUCCESS),
        Command::Validate { methods } => cli::validate(&methods).map(|()| ExitCode::SUCCESS),
        Command::Run(cmd) => exec::run(cmd).await,
        Command::Resume(cmd) => exec::resume(cmd).await,
        Command::Report(cmd) => exec::report_cmd(cmd),
        Command::Sessions { run_dir, reviewer } => exec::sessions_cmd(&run_dir, &reviewer),
        Command::Tasks { dir } => exec::tasks_cmd(&dir),
        Command::Doctor(args) => exec::doctor(&args).await,
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("fb: {e:#}");
            ExitCode::from(2)
        }
    }
}
