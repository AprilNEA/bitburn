use bytesize::ByteSize;
use futures::StreamExt;
use indicatif::ProgressBar;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A time-based rate limiter using a global byte budget.
/// Much cheaper than semaphore-per-byte: just one atomic + sleep.
pub struct RateLimiter {
    start: Instant,
    bytes_per_sec: u64,
    /// Total bytes scheduled so far across all workers.
    scheduled: AtomicU64,
}

impl RateLimiter {
    pub fn new(bytes_per_sec: u64) -> Arc<Self> {
        Arc::new(Self {
            start: Instant::now(),
            bytes_per_sec,
            scheduled: AtomicU64::new(0),
        })
    }

    pub async fn acquire(&self, n: u64) {
        let end = self.scheduled.fetch_add(n, Ordering::Relaxed) + n;
        let target_offset = Duration::from_secs_f64(end as f64 / self.bytes_per_sec as f64);
        let target = self.start + target_offset;
        let now = Instant::now();
        if target > now {
            tokio::time::sleep(target - now).await;
        }
    }
}

pub async fn download_one(
    client: &reqwest::Client,
    url: &str,
    total: &AtomicU64,
    pb: &ProgressBar,
    deadline: Option<Instant>,
    rate_limiter: Option<&RateLimiter>,
    quiet: bool,
    idx: usize,
) -> anyhow::Result<()> {
    let resp = client.get(url).send().await?.error_for_status()?;
    let mut stream = resp.bytes_stream();
    let mut downloaded: u64 = 0;
    let mut pending: u64 = 0;
    let mut last_ui = Instant::now();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        let len = chunk.len() as u64;

        if let Some(rl) = rate_limiter {
            rl.acquire(len).await;
        }

        downloaded += len;
        pending += len;

        // Batch-flush to global counter every 4 MiB
        if pending >= 4 * 1024 * 1024 {
            total.fetch_add(pending, Ordering::Relaxed);
            pending = 0;
        }

        // Update UI at most every 250ms
        if !quiet && last_ui.elapsed() >= Duration::from_millis(250) {
            pb.set_message(format!("#{idx} {} — {}", ByteSize(downloaded), url));
            last_ui = Instant::now();
        }

        if let Some(d) = deadline {
            if Instant::now() >= d {
                break;
            }
        }
    }

    // Flush remaining
    if pending > 0 {
        total.fetch_add(pending, Ordering::Relaxed);
    }

    Ok(())
}
