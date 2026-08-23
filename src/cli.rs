use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "keepalive-status", version, about = "Show keepalived VRRP status and config")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,

    /// Path to keepalived's config file
    #[arg(long, global = true, default_value = "/etc/keepalived/keepalived.conf")]
    pub conf: PathBuf,

    /// Path to keepalived's pid file (auto-detected if omitted)
    #[arg(long, global = true)]
    pub pid_file: Option<PathBuf>,

    /// Don't signal keepalived; parse whatever dump files already exist
    #[arg(long, global = true)]
    pub no_signal: bool,
}

#[derive(Subcommand)]
pub enum Command {
    /// One-shot status table (default)
    Show {
        /// Show full per-instance detail instead of the brief table
        #[arg(short, long)]
        detail: bool,
    },
    /// Show parsed configuration only, without contacting keepalived
    Config,
    /// Live-updating TUI view
    Watch {
        /// Refresh interval in seconds
        #[arg(long, default_value_t = 2)]
        interval: u64,
    },
    /// Dump the merged model as JSON
    Json,
}
