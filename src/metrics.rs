use anyhow::{Context, Result};
use std::{fs, time::Duration};
use tokio::{
    process::Command,
    time::{sleep, timeout},
};

#[derive(Debug, Clone)]
pub struct Metrics {
    pub cpu_percent: f32,
    pub ram_used_bytes: u64,
    pub ram_total_bytes: u64,
    pub disk_used_bytes: u64,
    pub disk_total_bytes: u64,
}

pub async fn collect() -> Result<Metrics> {
    let before = read_cpu_times()?;
    sleep(Duration::from_millis(200)).await;
    let after = read_cpu_times()?;
    let cpu_percent = cpu_usage(before, after);
    let (ram_used_bytes, ram_total_bytes) = read_memory()?;
    let (disk_used_bytes, disk_total_bytes) = read_disk().await?;
    Ok(Metrics {
        cpu_percent,
        ram_used_bytes,
        ram_total_bytes,
        disk_used_bytes,
        disk_total_bytes,
    })
}

fn read_cpu_times() -> Result<(u64, u64)> {
    let stat = fs::read_to_string("/proc/stat").context("read /proc/stat")?;
    let line = stat.lines().next().context("missing cpu line")?;
    let mut values = line
        .split_whitespace()
        .skip(1)
        .filter_map(|value| value.parse::<u64>().ok());
    let user = values.next().unwrap_or(0);
    let nice = values.next().unwrap_or(0);
    let system = values.next().unwrap_or(0);
    let idle = values.next().unwrap_or(0);
    let iowait = values.next().unwrap_or(0);
    let irq = values.next().unwrap_or(0);
    let softirq = values.next().unwrap_or(0);
    let steal = values.next().unwrap_or(0);
    let total = user + nice + system + idle + iowait + irq + softirq + steal;
    Ok((total, idle + iowait))
}

fn cpu_usage(before: (u64, u64), after: (u64, u64)) -> f32 {
    let total_delta = after.0.saturating_sub(before.0);
    let idle_delta = after.1.saturating_sub(before.1);
    if total_delta == 0 {
        return 0.0;
    }
    ((total_delta - idle_delta) as f32 / total_delta as f32 * 100.0).clamp(0.0, 100.0)
}

fn read_memory() -> Result<(u64, u64)> {
    let meminfo = fs::read_to_string("/proc/meminfo").context("read /proc/meminfo")?;
    let mut total = 0;
    let mut available = 0;
    for line in meminfo.lines() {
        if let Some(value) = line.strip_prefix("MemTotal:") {
            total = parse_kib(value);
        } else if let Some(value) = line.strip_prefix("MemAvailable:") {
            available = parse_kib(value);
        }
    }
    if total == 0 {
        anyhow::bail!("MemTotal not found");
    }
    Ok((total.saturating_sub(available) * 1024, total * 1024))
}

fn parse_kib(value: &str) -> u64 {
    value
        .split_whitespace()
        .next()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0)
}

async fn read_disk() -> Result<(u64, u64)> {
    let output = timeout(
        Duration::from_secs(3),
        Command::new("df")
            .args(["-B1", "--output=used,size", "/"])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .context("df timed out")?
    .context("run df")?;
    if !output.status.success() {
        anyhow::bail!("df failed: {}", String::from_utf8_lossy(&output.stderr));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let values: Vec<u64> = text
        .lines()
        .skip(1)
        .flat_map(|line| line.split_whitespace())
        .filter_map(|value| value.parse::<u64>().ok())
        .collect();
    if values.len() < 2 {
        anyhow::bail!("unexpected df output");
    }
    Ok((values[0], values[1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_delta_is_percentage() {
        assert_eq!(cpu_usage((100, 40), (200, 100)), 40.0);
        assert_eq!(cpu_usage((100, 40), (100, 40)), 0.0);
    }
}
