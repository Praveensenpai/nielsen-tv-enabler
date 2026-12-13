//! Continuous background daemon loop and TV network discovery.

use crate::config::Config;
use crate::domain::sync::DailySyncTracker;
use crate::domain::vpn::{self, VpnCycleTracker, VpnPulseOptions};
use crate::domain::{prompt, service, sync};
use crate::infra::adb::{AdbClient, DeviceStatus};
use crate::infra::scanner::Scanner;
use anyhow::{Result, bail};
use log::{info, warn};
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

const SUBNET_SCAN_COOLDOWN: Duration = Duration::from_secs(300);
const MAX_OFFLINE_BACKOFF_SECS: u64 = 120;

/// Mutable runtime state tracked across daemon polling ticks.
struct DaemonState {
    was_connected: bool,
    logged_offline: bool,
    consecutive_offline: u32,
    last_subnet_scan: Option<Instant>,
    cached_component: Option<String>,
    sync_tracker: DailySyncTracker,
    vpn_tracker: VpnCycleTracker,
}

impl DaemonState {
    fn from_config(cfg: &Config) -> Self {
        Self {
            was_connected: false,
            logged_offline: false,
            consecutive_offline: 0,
            last_subnet_scan: None,
            cached_component: sanitize_component(&cfg.service_component),
            sync_tracker: DailySyncTracker::new(cfg.sync_delay_secs, cfg.sync_jitter_mins),
            vpn_tracker: VpnCycleTracker::new(cfg.vpn_interval_hours, cfg.vpn_active_window_secs),
        }
    }
}

/// Extracts the primary Nielsen service component, discarding empty values, `"auto"`, or stray extras.
fn sanitize_component(raw: &str) -> Option<String> {
    let primary = raw.split(':').next()?.trim();
    if primary.is_empty() || primary == "auto" {
        None
    } else {
        Some(primary.to_string())
    }
}

/// Continuous daemon loop keeping accessibility active and prompts answered.
///
/// # Errors
/// Returns an error if an unrecoverable failure occurs in the daemon loop.
pub fn run_daemon(adb: &AdbClient, mut cfg: Config, config_path: &Path) -> Result<()> {
    info!("Starting Nielsen TV Enabler daemon");
    info!(
        "Check interval: {}s | Offline retry: {}s | VPN pulse gap: {}h",
        cfg.check_interval_secs, cfg.offline_retry_interval_secs, cfg.vpn_interval_hours
    );

    let mut state = DaemonState::from_config(&cfg);
    loop {
        let sleep_secs = process_daemon_tick(adb, &mut cfg, config_path, &mut state);
        thread::sleep(Duration::from_secs(sleep_secs));
    }
}

/// Executes one outer daemon tick and returns the delay before the next poll.
fn process_daemon_tick(
    adb: &AdbClient,
    cfg: &mut Config,
    config_path: &Path,
    state: &mut DaemonState,
) -> u64 {
    let ip = match resolve_tv_ip_throttled(adb, cfg, config_path, Some(&mut state.last_subnet_scan))
    {
        Ok(ip) => ip,
        Err(e) => {
            if state.was_connected || !state.logged_offline {
                info!("TV offline or unreachable ({e}). Waiting...");
                state.was_connected = false;
                state.logged_offline = true;
            }
            let wait =
                offline_backoff_secs(cfg.offline_retry_interval_secs, state.consecutive_offline);
            state.consecutive_offline = state.consecutive_offline.saturating_add(1);
            return wait;
        }
    };

    let target = format!("{ip}:{}", cfg.adb_port);
    if !check_target_ready(adb, &ip, cfg.adb_port, &target, &mut state.logged_offline) {
        state.was_connected = false;
        let wait = offline_backoff_secs(cfg.offline_retry_interval_secs, state.consecutive_offline);
        state.consecutive_offline = state.consecutive_offline.saturating_add(1);
        return wait;
    }

    if !state.was_connected {
        info!("Connected to Android TV at {target}");
        state.was_connected = true;
        state.logged_offline = false;
    }
    state.consecutive_offline = 0;

    handle_active_cycle(adb, &target, state, (cfg, config_path));
    cfg.check_interval_secs
}

fn offline_backoff_secs(base_secs: u64, consecutive_offline: u32) -> u64 {
    let base = base_secs.max(5);
    let shift = consecutive_offline.min(4);
    base.saturating_mul(1_u64 << shift)
        .min(MAX_OFFLINE_BACKOFF_SECS)
}

fn should_scan_now(last_scan: Option<Instant>, now: Instant, cooldown: Duration) -> bool {
    last_scan.is_none_or(|prev| now.saturating_duration_since(prev) >= cooldown)
}

/// Discovers the TV IP address via attached devices, config, or network scan.
///
/// # Errors
/// Returns an error if the TV cannot be found on the network.
pub fn resolve_tv_ip(adb: &AdbClient, cfg: &mut Config, config_path: &Path) -> Result<String> {
    resolve_tv_ip_throttled(adb, cfg, config_path, None)
}

fn resolve_tv_ip_throttled(
    adb: &AdbClient,
    cfg: &mut Config,
    config_path: &Path,
    last_subnet_scan: Option<&mut Option<Instant>>,
) -> Result<String> {
    if let Some(ip) = find_attached_device_ip(adb, cfg, config_path) {
        return Ok(ip);
    }

    if !cfg.tv_ip.is_empty() && cfg.tv_ip != "auto" {
        return Ok(cfg.tv_ip.clone());
    }

    if let Some(ip) = probe_last_known_ip(cfg) {
        return Ok(ip);
    }

    if let Some(slot) = last_subnet_scan {
        let now = Instant::now();
        if !should_scan_now(*slot, now, SUBNET_SCAN_COOLDOWN) {
            bail!("TV offline; skipping /24 subnet scan during cooldown.");
        }
        *slot = Some(now);
    }

    let found = Scanner::scan_subnet_for_adb(
        cfg.adb_port,
        cfg.subnet_cidr.as_deref(),
        cfg.last_known_ip.as_deref(),
    )?;
    let Some(first) = found.first() else {
        bail!("Could not locate Android TV on local network. TV may be off or sleeping.");
    };

    info!("Auto-detected Android TV at {first}");
    cfg.last_known_ip = Some(first.clone());
    let _ = cfg.save(config_path);
    Ok(first.clone())
}

fn find_attached_device_ip(
    adb: &AdbClient,
    cfg: &mut Config,
    config_path: &Path,
) -> Option<String> {
    let attached = adb.list_attached_devices().ok()?;
    for dev in attached {
        if dev.state != "device" {
            continue;
        }
        let Some((ip_part, _)) = dev.serial.split_once(':') else {
            continue;
        };
        if cfg.last_known_ip.as_deref() != Some(ip_part) {
            cfg.last_known_ip = Some(ip_part.to_string());
            let _ = cfg.save(config_path);
        }
        return Some(ip_part.to_string());
    }
    None
}

fn probe_last_known_ip(cfg: &Config) -> Option<String> {
    let last_ip = cfg.last_known_ip.as_ref()?;
    for _ in 0..2 {
        if Scanner::probe_tcp_port(last_ip, cfg.adb_port, Duration::from_millis(1000)) {
            return Some(last_ip.clone());
        }
        thread::sleep(Duration::from_millis(150));
    }
    None
}

/// Verifies whether the target device is ready or logs unauthorized.
fn check_target_ready(
    adb: &AdbClient,
    ip: &str,
    port: u16,
    target: &str,
    logged_offline: &mut bool,
) -> bool {
    let status = match adb.check_device_status(target) {
        DeviceStatus::Ready => return true,
        DeviceStatus::Unauthorized => DeviceStatus::Unauthorized,
        _ => {
            let _ = adb.connect(ip, port);
            adb.check_device_status(target)
        }
    };

    if status == DeviceStatus::Unauthorized && !*logged_offline {
        warn!(
            "[ACTION REQUIRED] TV at {target} is UNAUTHORIZED! Please accept the prompt on TV screen."
        );
        *logged_offline = true;
    }
    status == DeviceStatus::Ready
}

/// Executes one monitoring cycle for accessibility service, background health, 12h VPN pulse, and daily sync.
fn handle_active_cycle(
    adb: &AdbClient,
    target: &str,
    state: &mut DaemonState,
    cfg_ctx: (&mut Config, &Path),
) {
    let (cfg, config_path) = cfg_ctx;
    let Some(component) =
        resolve_component(adb, target, &mut state.cached_component, (cfg, config_path))
    else {
        return;
    };

    if let Ok(changed) = service::ensure_accessibility_enabled(adb, target, &component)
        && changed
    {
        info!("[STATUS] Nielsen accessibility service was re-enabled successfully!");
    }

    let package = component
        .split_once('/')
        .map_or(vpn::DEFAULT_NIELSEN_PACKAGE, |(pkg, _)| pkg);

    if cfg.auto_allow_vpn
        && manage_vpn_cycle(
            adb,
            target,
            (&component, package),
            (cfg, &mut state.vpn_tracker),
        )
        && cfg.daily_sync
    {
        state.sync_tracker.mark_synced();
    }

    if cfg.auto_handle_who_is_watching {
        let _ = prompt::handle_who_is_watching(adb, target);
    }

    if cfg.daily_sync && state.sync_tracker.is_sync_due() {
        info!(
            "Daily sync is due. Waiting {:?} delay after enabling services...",
            state.sync_tracker.post_enable_delay()
        );
        thread::sleep(state.sync_tracker.post_enable_delay());
        let _ = sync::trigger_background_sync(adb, target, package);
        state.sync_tracker.mark_synced();
    }
}

fn resolve_component(
    adb: &AdbClient,
    target: &str,
    cached_component: &mut Option<String>,
    cfg_ctx: (&mut Config, &Path),
) -> Option<String> {
    if let Some(comp) = cached_component.clone() {
        return Some(comp);
    }
    let Ok(Some(detected)) = service::detect_nielsen_service(adb, target) else {
        return None;
    };
    let clean = sanitize_component(&detected).unwrap_or(detected);
    info!("Detected Nielsen accessibility component: {clean}");
    let (cfg, config_path) = cfg_ctx;
    cfg.service_component.clone_from(&clean);
    let _ = cfg.save(config_path);
    *cached_component = Some(clean.clone());
    Some(clean)
}

fn manage_vpn_cycle(
    adb: &AdbClient,
    target: &str,
    nielsen: (&str, &str),
    vpn_ctx: (&Config, &mut VpnCycleTracker),
) -> bool {
    let (component, package) = nielsen;
    let (cfg, vpn_tracker) = vpn_ctx;
    let _ = vpn::ensure_nielsen_background_health(adb, target, package);

    let ts_pkg = cfg.tailscale_pkg();
    let has_tailscale = ts_pkg.is_some_and(|pkg| vpn::is_package_installed(adb, target, pkg));

    if !has_tailscale {
        let _ = vpn::ensure_vpn_enabled(adb, target, package);
        return false;
    }

    if vpn_tracker.is_due() {
        vpn_tracker.mark_attempt();
        let opts = VpnPulseOptions {
            nielsen_package: package,
            nielsen_component: component,
            tailscale_package: ts_pkg,
            active_window: vpn_tracker.active_window(),
            trigger_sync: cfg.daily_sync,
        };
        if vpn::run_nielsen_vpn_pulse(adb, target, &opts).unwrap_or(false) {
            vpn_tracker.mark_completed();
        }
        return true;
    }

    let _ = vpn::ensure_tailscale_connected(adb, target, package, ts_pkg);
    false
}

#[cfg(test)]
mod tests {
    use super::{offline_backoff_secs, should_scan_now};
    use std::time::{Duration, Instant};

    #[test]
    fn test_offline_backoff_doubles_and_caps() {
        assert_eq!(offline_backoff_secs(30, 0), 30);
        assert_eq!(offline_backoff_secs(30, 1), 60);
        assert_eq!(offline_backoff_secs(30, 2), 120);
        assert_eq!(offline_backoff_secs(30, 5), 120);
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
