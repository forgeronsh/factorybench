use clap::Parser;
use factorybench::cli::{self, Cli, Command};

fn main() {
    let cli = Cli::parse();
    let result = match &cli.command {
        Command::Plan(args) => cli::plan(args),
        Command::Validate { methods } => cli::validate(methods),
    };
    if let Err(e) = result {
        eprintln!("fb: {e:#}");
        std::process::exit(2);
    }
}
