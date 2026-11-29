//! Background app-ops, Doze whitelist, and notification listener enforcement via ADB.

use super::detect::is_notification_listener_live;
use crate::domain::DeviceCommander;
use anyhow::Result;
use log::{debug, info};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Relative service name of Nielsen's notification listener service.
pub const NIELSEN_LISTENER_CLASS: &str = "nielsen.confluence.nlsdk.Clsdk";

/// App-ops permissions required unconditionally for Nielsen background survival on Android TV / TCL Guard.
const REQUIRED_BG_APPOPS: &[&str] = &[
    "AUTO_START",
    "ASSOC_START",
    "GET_USAGE_STATS",
    "SYSTEM_ALERT_WINDOW",
    "ACCESS_RESTRICTED_SETTINGS",
];

/// Minimum interval (in milliseconds) between notification listener rebind toggles.
const LISTENER_REBIND_BACKOFF_MS: u64 = 60_000;

/// Epoch millis of the last notification listener rebind attempt.
static LAST_LISTENER_REBIND_MS: AtomicU64 = AtomicU64::new(0);

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(u64::MAX)
}

fn listener_rebind_backoff_elapsed() -> bool {
    let last = LAST_LISTENER_REBIND_MS.load(Ordering::Relaxed);
    last == 0 || now_millis().saturating_sub(last) >= LISTENER_REBIND_BACKOFF_MS
}

#[cfg(test)]
pub(super) fn reset_listener_backoff() {
    LAST_LISTENER_REBIND_MS.store(0, Ordering::Relaxed);
}

/// Checks `cmd appops get <pkg>` and sets any non-allowed app-op in `ops` to `allow` (both package and `--uid` scope).
/// Returns `true` if any app-op was updated.
pub fn ensure_appops_allowed(
    device: &impl DeviceCommander,
    device_target: &str,
    package_name: &str,
    ops: &[&str],
) -> bool {
    let existing = device
        .run_shell(device_target, &format!("cmd appops get {package_name}"))
        .unwrap_or_default();

    let mut updated = false;
    for op in ops {
        if appop_is_allowed(&existing, op) {
            continue;
        }
        info!("Granting {op} appop to {package_name} on {device_target}...");
        let _ = device.run_shell(
            device_target,
            &format!("cmd appops set {package_name} {op} allow"),
        );
        let _ = device.run_shell(
            device_target,
            &format!("cmd appops set --uid {package_name} {op} allow"),
        );
        updated = true;
    }
    updated
}

/// Returns `true` if `cmd appops get` output explicitly shows `<op>: allow`.
#[must_use]
pub fn appop_is_allowed(appops_output: &str, op: &str) -> bool {
    let prefix = format!("{op}:");
    appops_output.lines().any(|raw_line| {
        let line = raw_line.trim();
        let Some(rest) = line.strip_prefix(&prefix) else {
            return false;
        };
        rest.trim().starts_with("allow")
    })
}

/// Ensures `package_name` is present in Android's Doze battery-optimization whitelist.
pub fn ensure_deviceidle_whitelisted(
    device: &impl DeviceCommander,
    device_target: &str,
    package_name: &str,
) -> bool {
    let current = device
        .run_shell(device_target, "dumpsys deviceidle whitelist")
        .unwrap_or_default();
    let needle = format!(",{package_name},");
    if current.lines().any(|line| line.contains(&needle)) {
        return false;
    }

    info!("Adding {package_name} to deviceidle Doze whitelist...");
    let _ = device.run_shell(
        device_target,
        &format!("cmd deviceidle whitelist +{package_name}"),
    );
    true
}

/// Ensures Nielsen's `NotificationListenerService` (`Clsdk`) is enabled without clobbering other listeners,
/// and triggers a rate-limited rebind if Android has not bound it live yet.
///
/// # Errors
/// Returns an error if reading or updating notification listener settings fails.
pub fn ensure_notification_listener_active(
    device: &impl DeviceCommander,
    device_target: &str,
    package_name: &str,
) -> Result<bool> {
    let component = format!("{package_name}/{NIELSEN_LISTENER_CLASS}");
    let current_raw = device.run_shell(
        device_target,
        "settings get secure enabled_notification_listeners",
    )?;
    let mut listeners: Vec<String> = parse_colon_list(&current_raw);
    let mut changed = false;

    if !listeners.iter().any(|item| item == &component) {
        listeners.push(component.clone());
        let joined = listeners.join(":");
        info!(
            "Adding {component} to enabled_notification_listeners (preserving existing listeners)..."
        );
        let _ = device.run_shell(
            device_target,
            &format!("cmd notification allow_listener {component}"),
        );
        device.run_shell(
            device_target,
            &format!("settings put secure enabled_notification_listeners \"{joined}\""),
        )?;
        changed = true;
    }

    if is_notification_listener_live(device, device_target, &component) {
        return Ok(changed);
    }

    if !listener_rebind_backoff_elapsed() {
        debug!("Notification listener {component} not live yet; waiting for rebind backoff.");
        return Ok(changed);
    }

    LAST_LISTENER_REBIND_MS.store(now_millis(), Ordering::Relaxed);
    info!(
        "Notification listener {component} is unbound; toggling allow_listener to trigger bind..."
    );
    let _ = device.run_shell(
        device_target,
        &format!("cmd notification disallow_listener {component}"),
    );
    std::thread::sleep(std::time::Duration::from_millis(250));
    let _ = device.run_shell(
        device_target,
        &format!("cmd notification allow_listener {component}"),
    );
    Ok(true)
}

/// Parses a colon-separated Android secure setting string into non-empty items.
#[must_use]
pub fn parse_colon_list(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return Vec::new();
    }
    trimmed
        .split(':')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Ensures non-VPN background permissions (`AUTO_START`, `ASSOC_START`, Doze whitelist, notification listener)
/// stay healthy on every daemon pass without disrupting Tailscale's active VPN tunnel.
///
/// # Errors
/// Returns an error if updating Android settings fails.
pub fn ensure_nielsen_background_health(
    device: &impl DeviceCommander,
    device_target: &str,
    package_name: &str,
) -> Result<bool> {
    let mut updated =
        ensure_appops_allowed(device, device_target, package_name, REQUIRED_BG_APPOPS);
    if ensure_deviceidle_whitelisted(device, device_target, package_name) {
        updated = true;
    }
    if ensure_notification_listener_active(device, device_target, package_name)? {
        updated = true;
    }
    Ok(updated)
}

/// Grants all background permissions, Doze whitelist, and VPN app-ops for `package_name`.
///
/// Preserves existing `enabled_notification_listeners` and avoids locking `always_on_vpn_app`
/// so Tailscale and Nielsen VPN can coexist cleanly.
///
/// # Errors
/// Returns an error if critical shell configuration commands fail.
pub fn grant_all_background_permissions(
    device: &impl DeviceCommander,
    device_target: &str,
    package_name: &str,
) -> Result<()> {
    info!(
        "Ensuring all background ADB permissions and VPN app-ops for {package_name} on {device_target}..."
    );

    ensure_appops_allowed(
        device,
        device_target,
        package_name,
        &[
            "AUTO_START",
            "ASSOC_START",
            "ACCESS_RESTRICTED_SETTINGS",
            "ACTIVATE_VPN",
            "ESTABLISH_VPN_SERVICE",
            "GET_USAGE_STATS",
            "SYSTEM_ALERT_WINDOW",
        ],
    );
    ensure_deviceidle_whitelisted(device, device_target, package_name);
    ensure_notification_listener_active(device, device_target, package_name)?;

    info!("[SUCCESS] All ADB background permissions configured for {package_name}!");
    Ok(())
}

/// Grants the `ACTIVATE_VPN` app-op permission to the target package via ADB.
///
/// # Errors
/// Returns an error if executing the ADB shell command fails.
pub fn grant_vpn_appops(
    device: &impl DeviceCommander,
    device_target: &str,
    package_name: &str,
) -> Result<()> {
    debug!("Granting ACTIVATE_VPN appop to {package_name} on {device_target}...");
    device.run_shell(
        device_target,
        &format!("cmd appops set {package_name} ACTIVATE_VPN allow"),
    )?;
    let _ = device.run_shell(
        device_target,
        &format!("cmd appops set {package_name} ESTABLISH_VPN_SERVICE allow"),
    );
    Ok(())
}

/// Revokes `ACTIVATE_VPN` and `ESTABLISH_VPN_SERVICE` for `package_name` so background receivers
/// do not hijack the active Tailscale VPN tunnel between 12-hour pulses.
pub fn suppress_nielsen_vpn_takeover(
    device: &impl DeviceCommander,
    device_target: &str,
    package_name: &str,
) {
    let current = device
        .run_shell(device_target, &format!("cmd appops get {package_name}"))
        .unwrap_or_default();

    for op in ["ACTIVATE_VPN", "ESTABLISH_VPN_SERVICE"] {
        if current.contains(&format!("{op}: ignore")) {
            continue;
        }
        let _ = device.run_shell(
            device_target,
            &format!("cmd appops set {package_name} {op} ignore"),
        );
    }
}
