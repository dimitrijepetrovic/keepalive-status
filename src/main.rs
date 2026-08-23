mod cli;
mod config;
mod display;
mod gather;
mod model;
mod resolve;
mod runtime;

use std::time::Duration;

use clap::Parser;

use cli::{Cli, Command};
use gather::{gather, GatherOptions};

fn main() {
    let cli = Cli::parse();
    if let Err(e) = run(cli) {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> anyhow::Result<()> {
    let pid_file = cli.pid_file.as_deref();

    match cli.command.unwrap_or(Command::Show { detail: false }) {
        Command::Show { detail } => {
            let model = gather(GatherOptions {
                conf_path: &cli.conf,
                pid_file,
                skip_signal: cli.no_signal,
                config_only: false,
            });
            if detail {
                let mut hosts = resolve::HostnameCache::new();
                print!("{}", display::detail::render_detail(&model, &mut hosts));
            } else {
                println!("{}", display::table::render_brief(&model));
            }
        }
        Command::Config => {
            let model = gather(GatherOptions {
                conf_path: &cli.conf,
                pid_file,
                skip_signal: true,
                config_only: true,
            });
            let mut hosts = resolve::HostnameCache::new();
            print!("{}", display::detail::render_detail(&model, &mut hosts));
        }
        Command::Watch { interval } => {
            display::tui::run(&cli.conf, pid_file, Duration::from_secs(interval.max(1)))?;
        }
        Command::Json => {
            let model = gather(GatherOptions {
                conf_path: &cli.conf,
                pid_file,
                skip_signal: cli.no_signal,
                config_only: false,
            });
            println!("{}", serde_json::to_string_pretty(&model)?);
        }
    }

    Ok(())
}
