mod cli;
mod config;
mod download;

use bytesize::ByteSize;
use chrono::Utc;
use clap::Parser;
use cron::Schedule;
use indicatif::{MultiProgress, ProgressBar, ProgressStyle};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::cli::Cli;
use crate::config::{Config, SAMPLE_CONFIG};
use crate::download::{download_one, RateLimiter};

async fn run_session(config: &Config) -> anyhow::Result<()> {
    let urls = Arc::new(config.pick_urls());
    let url_count = urls.len();
    eprintln!("Downloading {url_count} URL(s) with concurrency {}", config.concurrency);

    let rate_limiter = config.rate_limit_bps().map(|bps| {
        eprintln!("Rate limit: {}/s", ByteSize(bps));
        RateLimiter::new(bps)
    });

    let total_bytes = Arc::new(AtomicU64::new(0));
    let start = Instant::now();
    let deadline = if config.duration > 0 {
        Some(start + Duration::from_secs(config.duration))
    } else {
        None
    };

    let multi = MultiProgress::new();
    let overall = multi.add(ProgressBar::new_spinner());
    if config.quiet {
        overall.set_draw_target(indicatif::ProgressDrawTarget::hidden());
    }
    overall.set_style(
        ProgressStyle::default_spinner()
            .template("{spinner:.cyan} {msg}")
            .unwrap(),
    );
    overall.enable_steady_tick(Duration::from_millis(200));

    // Tuned client: no compression (measure wire bytes), separate connect timeout
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .pool_max_idle_per_host(config.concurrency)
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .build()?;

    // Stats reporter
    let total_clone = Arc::clone(&total_bytes);
    let overall_clone = overall.clone();
    let stats_handle = tokio::spawn(async move {
        let mut last_bytes = 0u64;
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let now = total_clone.load(Ordering::Relaxed);
            let speed = now - last_bytes;
            last_bytes = now;
            let elapsed = start.elapsed().as_secs().max(1);
            let avg = now / elapsed;
            overall_clone.set_message(format!(
                "Total: {} | Speed: {}/s | Avg: {}/s",
                ByteSize(now),
                ByteSize(speed),
                ByteSize(avg),
            ));
        }
    });

    // Spawn N persistent workers that loop through URLs until done/deadline
    let do_loop = config.r#loop;
    let quiet = config.quiet;
    let concurrency = config.concurrency;
    let mut handles = Vec::new();

    for worker_id in 0..concurrency {
        let client = client.clone();
        let urls = Arc::clone(&urls);
        let total = Arc::clone(&total_bytes);
        let rate_limiter = rate_limiter.clone();
        let pb = multi.insert_before(&overall, ProgressBar::new_spinner());
        if quiet {
            pb.set_draw_target(indicatif::ProgressDrawTarget::hidden());
        }
        pb.set_style(
            ProgressStyle::default_spinner()
                .template("{spinner:.green} [{elapsed_precise}] {msg}")
                .unwrap(),
        );

        handles.push(tokio::spawn(async move {
            let mut url_idx = worker_id;
            loop {
                if let Some(d) = deadline {
                    if Instant::now() >= d {
                        break;
                    }
                }

                let url = &urls[url_idx % url_count];
                url_idx += concurrency; // round-robin across workers

                pb.set_message(format!("#{worker_id} connecting..."));
                let rl = rate_limiter.as_deref();
                if let Err(e) =
                    download_one(&client, url, &total, &pb, deadline, rl, quiet, worker_id).await
                {
                    pb.set_message(format!("#{worker_id} error: {e}"));
                    // Brief backoff on error before retry
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }

                // If not looping, stop after we've gone through all URLs
                if !do_loop && url_idx >= url_count {
                    break;
                }
            }
            pb.finish_and_clear();
        }));
    }

    for h in handles {
        let _ = h.await;
    }

    stats_handle.abort();

    let total = total_bytes.load(Ordering::Relaxed);
    let elapsed = start.elapsed();
    let summary = format!(
        "Done! Total: {} in {:.1}s (avg {}/s)",
        ByteSize(total),
        elapsed.as_secs_f64(),
        ByteSize(total / elapsed.as_secs().max(1)),
    );

    if quiet {
        eprintln!("{summary}");
    }
    overall.finish_with_message(summary);

    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    if cli.init {
        print!("{SAMPLE_CONFIG}");
        return Ok(());
    }

    let config = config::load(&cli)?;

    match &config.schedule {
        Some(expr) => {
            let schedule = Schedule::from_str(expr)
                .map_err(|e| anyhow::anyhow!("Invalid cron expression '{}': {}", expr, e))?;

            eprintln!("Running as daemon with schedule: {expr}");
            if let Some(next) = schedule.upcoming(Utc).next() {
                eprintln!("Next run at: {next}");
            }

            loop {
                let next = schedule
                    .upcoming(Utc)
                    .next()
                    .expect("cron schedule has no upcoming time");

                let wait = (next - Utc::now()).to_std().unwrap_or(Duration::ZERO);

                eprintln!("Sleeping until {next} ({wait:.0?})");
                tokio::time::sleep(wait).await;

                eprintln!(
                    "Starting scheduled run at {}",
                    Utc::now().format("%Y-%m-%d %H:%M:%S UTC")
                );
                if let Err(e) = run_session(&config).await {
                    eprintln!("Session error: {e}");
                }
            }
        }
        None => run_session(&config).await?,
    }

    Ok(())
}
