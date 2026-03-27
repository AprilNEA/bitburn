use clap::Parser;
use serde::Serialize;
use std::path::PathBuf;

/// CLI arguments — all Optional so unset flags don't override config/env.
#[derive(Debug, Parser, Serialize)]
#[command(name = "bitburn", about = "Burn bandwidth by downloading and discarding data")]
pub struct Cli {
    /// Path to TOML config file
    #[arg(short, long)]
    #[serde(skip)]
    pub config: Option<PathBuf>,

    /// Custom URLs to download (repeatable)
    #[arg(short, long)]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub url: Vec<String>,

    /// Read URLs from a text file (one URL per line)
    #[arg(short = 'f', long)]
    #[serde(skip)]
    pub url_file: Option<PathBuf>,

    /// Number of URLs to pick per session (0 = all)
    #[arg(short = 'n', long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,

    /// Randomly pick URLs instead of sequential
    #[arg(long)]
    #[serde(skip_serializing_if = "::std::ops::Not::not")]
    pub random: bool,

    /// Number of concurrent downloads
    #[arg(short = 'j', long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub concurrency: Option<usize>,

    /// Loop downloads indefinitely
    #[arg(short, long)]
    #[serde(skip_serializing_if = "::std::ops::Not::not")]
    pub r#loop: bool,

    /// Duration limit in seconds (0 = unlimited)
    #[arg(short, long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<u64>,

    /// Rate limit, e.g. "10MB" for 10 MB/s (0 or omit = unlimited)
    #[arg(short, long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rate: Option<String>,

    /// Cron schedule expression, e.g. "0 */1 * * *" (every hour).
    /// When set, bitburn runs as a daemon and executes on schedule.
    #[arg(short, long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schedule: Option<String>,

    /// Quiet mode (no progress bars, for cronjob)
    #[arg(short, long)]
    #[serde(skip_serializing_if = "::std::ops::Not::not")]
    pub quiet: bool,

    /// Print a sample config to stdout
    #[arg(long)]
    #[serde(skip)]
    pub init: bool,
}
