use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;

/// Ressources de la machine hôte : dans un conteneur, `/proc/stat` et `/proc/meminfo` décrivent l'hôte entier, et le
/// disque mesuré est celui qui porte le volume de données.
#[derive(Debug, Clone, Serialize)]
pub struct Resources {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory: Option<Usage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disk: Option<Usage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uptime_s: Option<u64>,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Usage {
    pub used: u64,
    pub total: u64,
}

#[derive(Clone, Copy)]
struct CpuTimes {
    busy: u64,
    total: u64,
}

#[derive(Default)]
pub struct Sampler {
    last: Mutex<Option<(Instant, CpuTimes)>>,
}

impl Sampler {
    pub async fn snapshot(&self, data_dir: &Path) -> Resources {
        Resources {
            cpu: self.cpu().await,
            memory: memory(),
            disk: disk(data_dir),
            uptime_s: std::fs::read_to_string("/proc/uptime")
                .ok()
                .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
                .map(|s| s as u64),
        }
    }

    /// Occupation depuis la mesure précédente ; sans mesure récente, deux relevés à 300 ms d'intervalle.
    async fn cpu(&self) -> Option<f64> {
        let previous = *self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let previous = match previous {
            Some((at, times)) if at.elapsed() < Duration::from_secs(300) => times,
            _ => {
                let first = cpu_times()?;
                tokio::time::sleep(Duration::from_millis(300)).await;
                first
            }
        };
        let current = cpu_times()?;
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), current));
        let total = current.total.checked_sub(previous.total)?;
        let busy = current.busy.saturating_sub(previous.busy);
        (total > 0).then(|| (busy as f64 / total as f64 * 100.0).clamp(0.0, 100.0))
    }
}

fn cpu_times() -> Option<CpuTimes> {
    let stat = std::fs::read_to_string("/proc/stat").ok()?;
    let values: Vec<u64> = stat
        .lines()
        .next()?
        .strip_prefix("cpu ")?
        .split_whitespace()
        .take(8)
        .filter_map(|v| v.parse().ok())
        .collect();
    let [user, nice, system, idle, iowait, irq, softirq, steal] = values[..] else {
        return None;
    };
    let idle = idle + iowait;
    let busy = user + nice + system + irq + softirq + steal;
    Some(CpuTimes {
        busy,
        total: busy + idle,
    })
}

fn memory() -> Option<Usage> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let field = |name: &str| -> Option<u64> {
        let line = info.lines().find(|l| l.starts_with(name))?;
        Some(
            line[name.len()..]
                .trim()
                .trim_end_matches("kB")
                .trim()
                .parse::<u64>()
                .ok()?
                * 1024,
        )
    };
    let total = field("MemTotal:")?;
    let available = field("MemAvailable:")?;
    Some(Usage {
        used: total.saturating_sub(available),
        total,
    })
}

/// Même calcul que `df` : la place réservée à root ne compte ni comme utilisée ni comme disponible.
fn disk(path: &Path) -> Option<Usage> {
    let stat = rustix::fs::statvfs(path).ok()?;
    let used = stat.f_blocks.saturating_sub(stat.f_bfree) * stat.f_frsize;
    let available = stat.f_bavail * stat.f_frsize;
    Some(Usage {
        used,
        total: used + available,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn linux_resources_are_read() {
        if !Path::new("/proc/stat").exists() {
            return;
        }
        let snapshot = Sampler::default().snapshot(Path::new(".")).await;
        assert!(snapshot.cpu.is_some_and(|c| (0.0..=100.0).contains(&c)));
        assert!(snapshot.memory.is_some_and(|m| m.used <= m.total && m.total > 0));
        assert!(snapshot.disk.is_some_and(|d| d.used <= d.total && d.total > 0));
    }
}
