//! TV IP resolution: attached ADB devices, direct TCP probes, and outward subnet scanning.

use crate::config::Config;
use crate::infra::adb::AdbClient;
use crate::infra::scanner::Scanner;
use anyhow::{Result, bail};
use log::info;
use std::path::Path;
use std::time::{Duration, Instant};

const SUBNET_SCAN_COOLDOWN: Duration = Duration::from_secs(300);
const CANDIDATE_PROBE_TIMEOUT: Duration = Duration::from_millis(400);

/// Resolves the TV IP with cooldown gating on full `/24` subnet scans.
pub(super) fn resolve_tv_ip_throttled(
    adb: &AdbClient,
    cfg: &mut Config,
    config_path: &Path,
    last_subnet_scan: Option<&mut Option<Instant>>,
) -> Result<String> {
    if let Some(ip) = find_attached_device_ip(adb, cfg, config_path) {
        return Ok(ip);
    }

    if let Some(ip) = probe_configured_or_last_ip(cfg, config_path) {
        return Ok(ip);
    }

    let prev_ip = select_previous_ip_hint(cfg);

    if let Some(found) =
        Scanner::scan_nearby_for_adb(cfg.adb_port, cfg.subnet_cidr.as_deref(), prev_ip.as_deref())
    {
        return Ok(record_discovered_ip(cfg, config_path, &found));
    }

    if let Some(slot) = last_subnet_scan {
        let now = Instant::now();
        if !should_scan_now(*slot, now, SUBNET_SCAN_COOLDOWN) {
            bail!("TV offline; skipping /24 subnet scan during cooldown.");
        }
        *slot = Some(now);
    }

    let Some(found) =
        Scanner::scan_first_adb(cfg.adb_port, cfg.subnet_cidr.as_deref(), prev_ip.as_deref())
    else {
        bail!("Could not locate Android TV on local network. TV may be off or sleeping.");
    };

    Ok(record_discovered_ip(cfg, config_path, &found))
}

pub(super) fn should_scan_now(
    last_scan: Option<Instant>,
    now: Instant,
    cooldown: Duration,
) -> bool {
    last_scan.is_none_or(|prev| now.saturating_duration_since(prev) >= cooldown)
}

fn has_explicit_ip(ip: &str) -> bool {
    !ip.is_empty() && ip != "auto"
}

fn is_emulator_serial(serial: &str) -> bool {
    let host = serial.split(':').next().unwrap_or(serial);
    host.starts_with("emulator-")
        || host == "localhost"
        || host == "0.0.0.0"
        || host.starts_with("127.")
        || host.starts_with("10.0.2.")
}

pub(super) fn ordered_candidate_ips(cfg: &Config) -> Vec<String> {
    let mut out = Vec::new();
    for candidate in [
        has_explicit_ip(&cfg.tv_ip).then_some(cfg.tv_ip.as_str()),
        cfg.last_known_ip.as_deref().filter(|s| !s.is_empty()),
    ]
    .into_iter()
    .flatten()
    {
        if !out.iter().any(|seen: &String| seen == candidate) {
            out.push(candidate.to_string());
        }
    }
    out
}

pub(super) fn select_previous_ip_hint(cfg: &Config) -> Option<String> {
    cfg.last_known_ip
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| has_explicit_ip(&cfg.tv_ip).then_some(cfg.tv_ip.as_str()))
        .map(str::to_string)
}

fn record_discovered_ip(cfg: &mut Config, config_path: &Path, ip: &str) -> String {
    info!("Auto-detected Android TV at {ip}");
    if cfg.last_known_ip.as_deref() != Some(ip) {
        cfg.last_known_ip = Some(ip.to_string());
        let _ = cfg.save(config_path);
    }
    ip.to_string()
}

fn find_attached_device_ip(
    adb: &AdbClient,
    cfg: &mut Config,
    config_path: &Path,
) -> Option<String> {
    let attached = adb.list_attached_devices().ok()?;
    let port_str = cfg.adb_port.to_string();
    let candidates = ordered_candidate_ips(cfg);

    let ready_ips: Vec<String> = attached
        .into_iter()
        .filter(|d| d.state == "device" && !is_emulator_serial(&d.serial))
        .filter_map(|d| {
            let (ip, p) = d.serial.split_once(':')?;
            (p == port_str).then(|| ip.to_string())
        })
        .collect();

    let picked = candidates
        .into_iter()
        .find(|c| ready_ips.contains(c))
        .or_else(|| ready_ips.into_iter().next())?;

    if cfg.last_known_ip.as_deref() != Some(&picked) {
        cfg.last_known_ip = Some(picked.clone());
        let _ = cfg.save(config_path);
    }
    Some(picked)
}

fn probe_configured_or_last_ip(cfg: &mut Config, config_path: &Path) -> Option<String> {
    for ip in ordered_candidate_ips(cfg) {
        if Scanner::probe_tcp_port(&ip, cfg.adb_port, CANDIDATE_PROBE_TIMEOUT) {
            if cfg.last_known_ip.as_deref() != Some(&ip) {
                cfg.last_known_ip = Some(ip.clone());
                let _ = cfg.save(config_path);
            }
            return Some(ip);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ordered_candidate_ips_prefers_explicit_then_last_known() {
        let cfg = Config {
            tv_ip: "192.168.1.38".to_string(),
            last_known_ip: Some("192.168.1.43".to_string()),
            ..Config::default()
        };
        assert_eq!(
            ordered_candidate_ips(&cfg),
            vec!["192.168.1.38", "192.168.1.43"]
        );
    }

    #[test]
    fn test_previous_ip_hint_prefers_last_known_over_configured() {
        let mut cfg = Config {
            tv_ip: "192.168.1.38".to_string(),
            last_known_ip: None,
            ..Config::default()
        };
        assert_eq!(
            select_previous_ip_hint(&cfg).as_deref(),
            Some("192.168.1.38")
        );

        cfg.last_known_ip = Some("192.168.1.43".to_string());
        assert_eq!(
            select_previous_ip_hint(&cfg).as_deref(),
            Some("192.168.1.43")
        );
    }

    #[test]
    fn test_should_scan_now_enforces_cooldown() {
        let t0 = Instant::now();
        let cooldown = Duration::from_secs(300);
        assert!(should_scan_now(None, t0, cooldown));
        assert!(!should_scan_now(
            Some(t0),
            t0 + Duration::from_secs(60),
            cooldown
        ));
        assert!(should_scan_now(Some(t0), t0 + cooldown, cooldown));
    }
}
