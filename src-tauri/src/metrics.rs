use crate::config::GpuTelemetry;
use tokio::process::Command;

/// `nvidia-smi` から NVIDIA GPU の VRAM 使用量・使用率・温度を取得する（未搭載環境では `None`）
pub async fn query_gpu_telemetry() -> Option<GpuTelemetry> {
    let mut cmd = Command::new("nvidia-smi");
    cmd.args([
        "--query-gpu=name,memory.used,memory.total,utilization.gpu,temperature.gpu",
        "--format=csv,noheader,nounits",
    ]);

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = tokio::time::timeout(std::time::Duration::from_secs(2), cmd.output())
        .await
        .ok()?
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_nvidia_smi_csv(&stdout)
}

pub fn parse_nvidia_smi_csv(stdout: &str) -> Option<GpuTelemetry> {
    let line = stdout.lines().find(|l| !l.trim().is_empty())?;
    let parts: Vec<&str> = line.split(',').map(str::trim).collect();
    if parts.len() < 5 {
        return None;
    }

    let name = parts[0].to_string();
    let vram_used_mb = parts[1].parse::<u64>().ok()?;
    let vram_total_mb = parts[2].parse::<u64>().ok()?;
    let utilization_pct = parts[3].parse::<u32>().unwrap_or(0);
    let temperature_c = parts[4].parse::<u32>().unwrap_or(0);

    Some(GpuTelemetry {
        name,
        vram_used_mb,
        vram_total_mb,
        utilization_pct,
        temperature_c,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nvidia_smi_csv_accurately() {
        let sample = "NVIDIA GeForce RTX 2080 Ti, 9294, 11264, 42, 53\n";
        let gpu = parse_nvidia_smi_csv(sample).unwrap();
        assert_eq!(gpu.name, "NVIDIA GeForce RTX 2080 Ti");
        assert_eq!(gpu.vram_used_mb, 9294);
        assert_eq!(gpu.vram_total_mb, 11264);
        assert_eq!(gpu.utilization_pct, 42);
        assert_eq!(gpu.temperature_c, 53);
    }

    #[test]
    fn returns_none_on_malformed_output() {
        assert!(parse_nvidia_smi_csv("").is_none());
        assert!(parse_nvidia_smi_csv("bad,data").is_none());
    }
}
