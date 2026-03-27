use figment::{
    providers::{Env, Format, Serialized, Toml},
    Figment,
};
use rand::seq::SliceRandom;
use serde::Deserialize;
use std::path::{Path, PathBuf};

use crate::cli::Cli;

const DEFAULT_URLS: &[&str] = &[
    "http://speedtest.tele2.net/10MB.zip",
    "http://speedtest.tele2.net/100MB.zip",
    "https://speed.hetzner.de/100MB.bin",
    "http://speedtest.ftp.otenet.gr/files/test100Mb.db",
];

pub const SAMPLE_CONFIG: &str = r#"# bitburn configuration
# Place at ~/.config/bitburn/config.toml or pass via --config

url = [
    "http://speedtest.tele2.net/10MB.zip",
    "http://speedtest.tele2.net/100MB.zip",
    "https://speed.hetzner.de/100MB.bin",
    "http://speedtest.ftp.otenet.gr/files/test100Mb.db",
]

# Load URLs from a text file (one URL per line, # comments supported)
# url_file = "huaweicloud_mirror_all_isos.txt"

# Number of URLs to pick per session (0 = all)
count = 0

# Randomly pick URLs instead of sequential order
random = false

# Number of concurrent downloads
concurrency = 4

# Duration limit in seconds (0 or omit = unlimited)
duration = 300

# Rate limit per second, e.g. "10MB", "500KB" (omit = unlimited)
# rate = "10MB"

# Loop downloads after all finish
loop = true

# Built-in cron schedule (runs as daemon). Omit to run once.
# Examples: "0 */1 * * *" (every hour), "*/30 * * * *" (every 30 min)
# schedule = "0 */1 * * *"

# Quiet mode (no progress bars, useful for cron/daemon)
quiet = false
"#;

/// Final resolved configuration.
#[derive(Debug, Deserialize)]
pub struct Config {
    #[serde(default)]
    url: Vec<String>,
    #[serde(default)]
    url_file: Option<PathBuf>,
    #[serde(default)]
    pub count: usize,
    #[serde(default)]
    pub random: bool,
    #[serde(default = "default_concurrency")]
    pub concurrency: usize,
    #[serde(default)]
    pub r#loop: bool,
    #[serde(default)]
    pub duration: u64,
    #[serde(default)]
    pub rate: Option<String>,
    #[serde(default)]
    pub schedule: Option<String>,
    #[serde(default)]
    pub quiet: bool,
}

fn default_concurrency() -> usize {
    4
}

fn read_url_file(path: &Path) -> Vec<String> {
    match std::fs::read_to_string(path) {
        Ok(content) => content
            .lines()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(String::from)
            .collect(),
        Err(e) => {
            eprintln!("Warning: failed to read URL file {}: {e}", path.display());
            Vec::new()
        }
    }
}

impl Config {
    fn all_urls(&self) -> Vec<String> {
        let mut urls = self.url.clone();
        if let Some(path) = &self.url_file {
            urls.extend(read_url_file(path));
        }
        if urls.is_empty() {
            DEFAULT_URLS.iter().map(|s| s.to_string()).collect()
        } else {
            urls
        }
    }

    /// Pick URLs for this session based on `count` and `random` settings.
    /// - count = 0 → all URLs
    /// - count = N → take N URLs (sequential or random)
    /// Called per session so random selection varies each run.
    pub fn pick_urls(&self) -> Vec<String> {
        let mut urls = self.all_urls();
        if self.random {
            urls.shuffle(&mut rand::rng());
        }
        if self.count > 0 && self.count < urls.len() {
            urls.truncate(self.count);
        }
        urls
    }

    /// Parse the rate limit string (e.g. "10MB", "500KB") into bytes per second.
    pub fn rate_limit_bps(&self) -> Option<u64> {
        let s = self.rate.as_deref()?.trim();
        if s.is_empty() || s == "0" {
            return None;
        }
        parse_byte_size(s)
    }
}

fn parse_byte_size(s: &str) -> Option<u64> {
    let s = s.trim();
    let (num_part, suffix) = match s.find(|c: char| c.is_ascii_alphabetic()) {
        Some(i) => (&s[..i], s[i..].to_uppercase()),
        None => return s.parse().ok(),
    };
    let num: f64 = num_part.trim().parse().ok()?;
    let multiplier: u64 = match suffix.as_str() {
        "B" => 1,
        "K" | "KB" | "KIB" => 1024,
        "M" | "MB" | "MIB" => 1024 * 1024,
        "G" | "GB" | "GIB" => 1024 * 1024 * 1024,
        _ => return None,
    };
    Some((num * multiplier as f64) as u64)
}

fn resolve_config_path(explicit: Option<&PathBuf>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return Some(p.clone());
    }
    let candidates = [
        dirs::config_dir().map(|d| d.join("bitburn").join("config.toml")),
        Some(PathBuf::from("bitburn.toml")),
    ];
    candidates.into_iter().flatten().find(|p| p.exists())
}

pub fn load(cli: &Cli) -> anyhow::Result<Config> {
    let mut figment = Figment::new();

    if let Some(path) = resolve_config_path(cli.config.as_ref()) {
        eprintln!("Loading config from {}", path.display());
        figment = figment.merge(Toml::file(path));
    }

    let config: Config = figment
        .merge(Env::prefixed("BITBURN_"))
        .merge(Serialized::defaults(cli))
        .extract()?;

    Ok(config)
}
