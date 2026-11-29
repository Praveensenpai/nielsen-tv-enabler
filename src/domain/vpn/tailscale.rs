//! Tailscale coexistence and 12-hour Nielsen VPN pulse orchestration.

use super::detect::{
    active_vpn_package, is_package_installed, is_vpn_tunnel_active, parse_active_vpn_package,
};
use super::handle_vpn_dialog;
use super::permissions::{
    ensure_appops_allowed, ensure_deviceidle_whitelisted, ensure_nielsen_background_health,
    grant_all_background_permissions, suppress_nielsen_vpn_takeover,
};
use crate::domain::{DeviceCommander, service, sync};
use anyhow::Result;
use log::{debug, info, warn};
use std::thread;
use std::time::Duration;

/// Tailscale broadcast actions accepted by `.IPNReceiver`.
const TS_CONNECT_ACTION: &str = "com.tailscale.ipn.CONNECT_VPN";
const TS_DISCONNECT_ACTION: &str = "com.tailscale.ipn.DISCONNECT_VPN";

/// App-ops required on Tailscale so Android TV / TCL Guard never restricts its background tunnel.
const TAILSCALE_APPOPS: &[&str] = &[
    "AUTO_START",
    "ASSOC_START",
    "ACTIVATE_VPN",
    "ESTABLISH_VPN_SERVICE",
];

/// Options controlling a temporary Nielsen VPN pulse window.
pub struct VpnPulseOptions<'a> {
    /// Nielsen package name (e.g. `com.nlsn.confluencetv`).
    pub nielsen_package: &'a str,
    /// Full Nielsen accessibility service component (to re-verify after switchover).
    pub nielsen_component: &'a str,
    /// Optional Tailscale package name (`Some("com.tailscale.ipn")`) when coexistence is active.
    pub tailscale_package: Option<&'a str>,
    /// How long to keep Nielsen VPN active during the pulse.
    pub active_window: Duration,
    /// Whether to dispatch Nielsen background sync while its VPN is connected.
    pub trigger_sync: bool,
}

/// Deletes `always_on_vpn_app` if currently non-empty, preventing reboot-time lockouts between VPN apps.
pub fn clear_always_on_vpn_setting(device: &impl DeviceCommander, device_target: &str) {
    let Ok(raw) = device.run_shell(device_target, "settings get secure always_on_vpn_app") else {
        return;
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return;
    }
    info!(
        "Clearing lingering always_on_vpn_app='{trimmed}' so Tailscale and Nielsen can switch cleanly..."
    );
    let _ = device.run_shell(device_target, "settings delete secure always_on_vpn_app");
}

/// Ensures Tailscale has required background permissions and connects it if no VPN is active
/// (or if Nielsen still holds `tun0` outside its 12-hour pulse window).
///
/// # Errors
/// Returns an error if querying or communicating with the TV fails.
pub fn ensure_tailscale_connected(
    device: &impl DeviceCommander,
    device_target: &str,
    nielsen_package: &str,
    tailscale_package: Option<&str>,
) -> Result<bool> {
    let Some(ts_pkg) = tailscale_package.filter(|s| !s.is_empty()) else {
        return Ok(false);
    };
    if !is_package_installed(device, device_target, ts_pkg) {
        return Ok(false);
    }

    clear_always_on_vpn_setting(device, device_target);
    suppress_nielsen_vpn_takeover(device, device_target, nielsen_package);

    if is_tailscale_already_up(device, device_target, ts_pkg) {
        return Ok(false);
    }

    ensure_appops_allowed(device, device_target, ts_pkg, TAILSCALE_APPOPS);
    ensure_deviceidle_whitelisted(device, device_target, ts_pkg);
    stop_nielsen_vpn_service(device, device_target, nielsen_package, false);

    info!("Triggering Tailscale VPN connection ({ts_pkg})...");
    broadcast_tailscale(device, device_target, ts_pkg, TS_CONNECT_ACTION);
    if wait_for_tailscale_up(device, device_target, ts_pkg, 4) {
        info!("[SUCCESS] Tailscale VPN ({ts_pkg}) is connected!");
        return Ok(true);
    }

    let dump = device
        .run_shell(device_target, "dumpsys vpn_management")
        .unwrap_or_default();
    if parse_active_vpn_package(&dump).as_deref() == Some(nielsen_package) {
        warn!(
            "Nielsen VPN is still holding tun0 outside window; force-stopping Nielsen VPN to yield to Tailscale..."
        );
        stop_nielsen_vpn_service(device, device_target, nielsen_package, true);
        broadcast_tailscale(device, device_target, ts_pkg, TS_CONNECT_ACTION);
        let _ = wait_for_tailscale_up(device, device_target, ts_pkg, 3);
    } else if dump.contains(nielsen_package) && dump.contains("alwaysOn=true") {
        warn!(
            "Android VpnManager still caches alwaysOn=true for {nielsen_package} from boot; a one-time TV reboot clears that lock so Tailscale can establish tun0."
        );
    }

    let up = is_tailscale_already_up(device, device_target, ts_pkg);
    if up {
        info!("[SUCCESS] Tailscale VPN ({ts_pkg}) is connected!");
    }
    Ok(up)
}

fn wait_for_tailscale_up(
    device: &impl DeviceCommander,
    device_target: &str,
    ts_pkg: &str,
    attempts: u8,
) -> bool {
    for _ in 0..attempts {
        thread::sleep(Duration::from_millis(1500));
        let _ = handle_vpn_dialog(device, device_target);
        if is_tailscale_already_up(device, device_target, ts_pkg) {
            return true;
        }
    }
    false
}

fn is_tailscale_already_up(
    device: &impl DeviceCommander,
    device_target: &str,
    ts_pkg: &str,
) -> bool {
    let active_pkg = active_vpn_package(device, device_target).ok().flatten();
    if active_pkg.as_deref() == Some(ts_pkg) {
        return is_vpn_tunnel_active(device, device_target).unwrap_or(true);
    }
    false
}

/// Runs one temporary Nielsen VPN window: disconnects Tailscale, starts Nielsen VPN (`ConService`),
/// optionally triggers sync, and ALWAYS restores Tailscale + Nielsen Accessibility/NotificationListener afterward.
///
/// # Errors
/// Returns an error if Nielsen VPN could not establish a tunnel during the window.
pub fn run_nielsen_vpn_pulse(
    device: &impl DeviceCommander,
    device_target: &str,
    opts: &VpnPulseOptions<'_>,
) -> Result<bool> {
    let ts_installed = opts
        .tailscale_package
        .filter(|s| !s.is_empty())
        .filter(|pkg| is_package_installed(device, device_target, pkg));

    if let Some(ts_pkg) = ts_installed {
        info!("Pausing Tailscale ({ts_pkg}) temporarily for scheduled Nielsen VPN window...");
        broadcast_tailscale(device, device_target, ts_pkg, TS_DISCONNECT_ACTION);
        thread::sleep(Duration::from_secs(2));
    }

    clear_always_on_vpn_setting(device, device_target);
    grant_all_background_permissions(device, device_target, opts.nielsen_package)?;

    info!(
        "Starting Nielsen VPN ({pkg}/.ConService) for {:?}...",
        opts.active_window,
        pkg = opts.nielsen_package
    );
    let _ = device.run_shell(
        device_target,
        &format!("am stopservice -n {}/.ConService", opts.nielsen_package),
    );
    let _ = device.run_shell(
        device_target,
        &format!(
            "am start-foreground-service -n {}/.ConService",
            opts.nielsen_package
        ),
    );

    let established = wait_for_nielsen_vpn(device, device_target, opts.nielsen_package);
    if opts.trigger_sync {
        let _ = sync::trigger_background_sync(device, device_target, opts.nielsen_package);
    }

    let hold = if established {
        opts.active_window
    } else {
        Duration::from_secs(5)
    };
    debug!("Holding Nielsen VPN window for {hold:?}...");
    thread::sleep(hold);

    restore_after_nielsen_pulse(device, device_target, opts, ts_installed);
    Ok(established)
}

fn wait_for_nielsen_vpn(
    device: &impl DeviceCommander,
    device_target: &str,
    nielsen_package: &str,
) -> bool {
    for _ in 0..4 {
        let _ = handle_vpn_dialog(device, device_target);
        let active = active_vpn_package(device, device_target).ok().flatten();
        let tun_up = is_vpn_tunnel_active(device, device_target).unwrap_or(false);
        if active.as_deref() == Some(nielsen_package) && tun_up {
            info!("[SUCCESS] Nielsen VPN ({nielsen_package}) tunnel is active!");
            return true;
        }
        thread::sleep(Duration::from_secs(2));
    }
    warn!("Nielsen VPN ({nielsen_package}) did not report an active tun0 within startup wait.");
    false
}

fn restore_after_nielsen_pulse(
    device: &impl DeviceCommander,
    device_target: &str,
    opts: &VpnPulseOptions<'_>,
    ts_installed: Option<&str>,
) {
    let Some(ts_pkg) = ts_installed else {
        return;
    };
    info!("Nielsen VPN window finished; restoring Tailscale ({ts_pkg})...");
    suppress_nielsen_vpn_takeover(device, device_target, opts.nielsen_package);
    stop_nielsen_vpn_service(device, device_target, opts.nielsen_package, false);

    broadcast_tailscale(device, device_target, ts_pkg, TS_CONNECT_ACTION);
    if !wait_for_tailscale_up(device, device_target, ts_pkg, 4) {
        stop_nielsen_vpn_service(device, device_target, opts.nielsen_package, true);
        broadcast_tailscale(device, device_target, ts_pkg, TS_CONNECT_ACTION);
        let _ = wait_for_tailscale_up(device, device_target, ts_pkg, 3);
    }

    if is_tailscale_already_up(device, device_target, ts_pkg) {
        info!("[SUCCESS] Restored Tailscale VPN ({ts_pkg}) after Nielsen window!");
    } else {
        warn!("Tailscale ({ts_pkg}) did not report an active tun0 yet after restore attempt.");
    }

    let _ = ensure_nielsen_background_health(device, device_target, opts.nielsen_package);
    let _ = service::ensure_accessibility_enabled(device, device_target, opts.nielsen_component);
}

fn broadcast_tailscale(
    device: &impl DeviceCommander,
    device_target: &str,
    ts_pkg: &str,
    action: &str,
) {
    let _ = device.run_shell(
        device_target,
        &format!("am broadcast -a {action} -n {ts_pkg}/.IPNReceiver"),
    );
}

fn stop_nielsen_vpn_service(
    device: &impl DeviceCommander,
    device_target: &str,
    nielsen_package: &str,
    force_stop: bool,
) {
    let _ = device.run_shell(
        device_target,
        &format!("am stopservice -n {nielsen_package}/.ConService"),
    );
    if force_stop {
        let _ = device.run_shell(device_target, &format!("am force-stop {nielsen_package}"));
    }
}
