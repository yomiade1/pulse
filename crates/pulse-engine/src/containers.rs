//! Container figures from Docker's API, read-only: CPU and memory from one stats sample, and the Compose
//! project and service from the container labels.

/// CPU use as a share of the whole machine (0–100). Linux containers (Docker Desktop's default) report
/// cumulative nanoseconds with a system total; Windows containers report 100 ns units with read timestamps.
pub fn cpu_percent(stats: &serde_json::Value) -> Option<f64> {
    let cpu = stats.get("cpu_stats")?;
    let pre = stats.get("precpu_stats")?;
    let total = |v: &serde_json::Value| v.pointer("/cpu_usage/total_usage")?.as_f64();
    let cpu_delta = total(cpu)? - total(pre)?;
    if let (Some(system), Some(pre_system)) = (
        cpu.get("system_cpu_usage").and_then(|v| v.as_f64()),
        pre.get("system_cpu_usage").and_then(|v| v.as_f64()),
    ) {
        let system_delta = system - pre_system;
        if system_delta <= 0.0 || cpu_delta < 0.0 {
            return None;
        }
        // The system total already counts every CPU, so the ratio is a share of the machine.
        return Some((cpu_delta / system_delta * 100.0).clamp(0.0, 100.0));
    }
    let read = time_100ns(stats.get("read")?.as_str()?)?;
    let preread = time_100ns(stats.get("preread")?.as_str()?)?;
    let procs = stats.get("num_procs")?.as_f64().filter(|n| *n > 0.0)?;
    let elapsed = read - preread;
    if elapsed <= 0.0 || cpu_delta < 0.0 {
        return None;
    }
    Some((cpu_delta / (elapsed * procs) * 100.0).clamp(0.0, 100.0))
}

/// RFC 3339 time in 100 ns units (only differences are used).
fn time_100ns(text: &str) -> Option<f64> {
    let t = crate::time::Timestamp::parse(text)?;
    Some(t.unix_millis() as f64 * 10_000.0 + fraction_100ns(text))
}

/// The sub-millisecond part of an RFC 3339 fraction, in 100 ns units.
fn fraction_100ns(text: &str) -> f64 {
    let Some(dot) = text.find('.') else {
        return 0.0;
    };
    let digits: String = text[dot + 1..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let padded = format!("{digits:0<7}");
    padded[3..7].parse::<f64>().unwrap_or(0.0)
}

/// Memory in use (without file cache, as `docker stats` shows it) and the limit, in bytes.
pub fn memory(stats: &serde_json::Value) -> (Option<i64>, Option<i64>) {
    let m = stats.get("memory_stats");
    let usage = m.and_then(|m| m.get("usage")).and_then(|v| v.as_i64());
    let cache = m
        .and_then(|m| m.get("stats"))
        .and_then(|s| {
            s.get("inactive_file")
                .or_else(|| s.get("total_inactive_file"))
                .or_else(|| s.get("cache"))
        })
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    // Windows containers report private working set instead.
    let private = m
        .and_then(|m| m.get("privateworkingset"))
        .and_then(|v| v.as_i64());
    let used = usage.map(|u| (u - cache).max(0)).or(private);
    let limit = m
        .and_then(|m| m.get("limit"))
        .and_then(|v| v.as_i64())
        .filter(|l| *l > 0);
    (used, limit)
}

/// Compose project and service from the container's labels.
pub fn compose(container: &serde_json::Value) -> (Option<String>, Option<String>) {
    let label = |k: &str| {
        container
            .pointer(&format!("/Labels/{}", k.replace('/', "~1")))
            .and_then(|v| v.as_str())
            .filter(|v| !v.is_empty())
            .map(crate::text::field)
    };
    (
        label("com.docker.compose.project"),
        label("com.docker.compose.service"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn linux_cpu_share_of_the_machine() {
        let s = json!({
            "cpu_stats": {"cpu_usage": {"total_usage": 2_000_000_000u64}, "system_cpu_usage": 40_000_000_000u64, "online_cpus": 4},
            "precpu_stats": {"cpu_usage": {"total_usage": 1_000_000_000u64}, "system_cpu_usage": 30_000_000_000u64}
        });
        assert_eq!(cpu_percent(&s), Some(10.0));
        let first = json!({"cpu_stats": {"cpu_usage": {"total_usage": 5}, "system_cpu_usage": 10}, "precpu_stats": {"cpu_usage": {"total_usage": 5}, "system_cpu_usage": 10}});
        assert_eq!(cpu_percent(&first), None, "no elapsed system time yet");
        assert_eq!(cpu_percent(&json!({})), None);
    }

    #[test]
    fn windows_cpu_uses_read_times_and_processor_count() {
        let s = json!({
            "read": "2026-11-28T09:00:01.0000000Z", "preread": "2026-11-28T09:00:00.0000000Z", "num_procs": 4,
            "cpu_stats": {"cpu_usage": {"total_usage": 20_000_000u64}},
            "precpu_stats": {"cpu_usage": {"total_usage": 10_000_000u64}}
        });
        // 1 s elapsed × 4 processors = 40,000,000 units; 10,000,000 used = 25%.
        assert_eq!(cpu_percent(&s), Some(25.0));
    }

    #[test]
    fn memory_without_cache_and_limit() {
        let v2 =
            json!({"memory_stats": {"usage": 300, "limit": 1000, "stats": {"inactive_file": 100}}});
        assert_eq!(memory(&v2), (Some(200), Some(1000)));
        let v1 = json!({"memory_stats": {"usage": 300, "limit": 0, "stats": {"cache": 50}}});
        assert_eq!(memory(&v1), (Some(250), None));
        let win = json!({"memory_stats": {"privateworkingset": 4096}});
        assert_eq!(memory(&win), (Some(4096), None));
        assert_eq!(memory(&json!({})), (None, None));
    }

    #[test]
    fn compose_labels() {
        let c = json!({"Labels": {"com.docker.compose.project": "web-app", "com.docker.compose.service": "db"}});
        assert_eq!(compose(&c), (Some("web-app".into()), Some("db".into())));
        assert_eq!(compose(&json!({"Labels": {}})), (None, None));
        assert_eq!(compose(&json!({})), (None, None));
    }
}
