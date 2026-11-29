//! Domain logic for VPN permissions, Tailscale coexistence, and background listener health.

pub mod detect;
pub mod permissions;
pub mod scheduler;
pub mod tailscale;

#[cfg(test)]
mod tests;

pub use detect::{
    active_vpn_package, is_always_on_vpn_configured, is_notification_listener_live,
    is_package_installed, is_vpn_active, is_vpn_tunnel_active, parse_active_vpn_package,
    parse_is_listener_live, parse_proc_net_dev_has_tun,
};
pub use permissions::{
    NIELSEN_LISTENER_CLASS, ensure_nielsen_background_health, ensure_notification_listener_active,
    grant_all_background_permissions, grant_vpn_appops, suppress_nielsen_vpn_takeover,
};
pub use scheduler::VpnCycleTracker;
pub use tailscale::{VpnPulseOptions, ensure_tailscale_connected, run_nielsen_vpn_pulse};

use crate::domain::DeviceCommander;
use anyhow::Result;
use log::{debug, info};
use regex::Regex;
use std::time::Duration;

/// Default Android package name for Nielsen `ConfluenceTV`.
pub const DEFAULT_NIELSEN_PACKAGE: &str = "com.nlsn.confluencetv";

/// Ensures Nielsen background permissions & notification listener health when managing Tailscale alongside Nielsen,
/// or falls back to direct Nielsen VPN activation when Tailscale is disabled/absent.
///
/// # Errors
/// Returns an error if communicating with the device fails.
pub fn ensure_vpn_enabled(
    device: &impl DeviceCommander,
    device_target: &str,
    package_name: &str,
) -> Result<bool> {
    if is_vpn_active(device, device_target, package_name)? {
        debug!("VPN is already active for {package_name} on {device_target}");
        let _ = handle_vpn_dialog(device, device_target);
        return Ok(false);
    }

    info!(
        "VPN is inactive for {package_name} on {device_target}. Configuring background access..."
    );
    grant_all_background_permissions(device, device_target, package_name)?;
    let _ = device.run_shell(
        device_target,
        &format!("am start-foreground-service -n {package_name}/.ConService"),
    );
    std::thread::sleep(Duration::from_secs(1));
    let _ = handle_vpn_dialog(device, device_target);
    Ok(true)
}

/// Checks if an Android VPN confirmation dialog (`com.android.vpndialogs`) is active.
/// If present, extracts the confirmation button coordinates, clicks OK, and confirms.
///
/// # Errors
/// Returns an error if device shell commands fail.
pub fn handle_vpn_dialog(device: &impl DeviceCommander, device_target: &str) -> Result<bool> {
    let Ok(focus) = device.run_shell(
        device_target,
        "dumpsys window | grep -E 'mCurrentFocus|mFocusedApp'",
    ) else {
        return Ok(false);
    };

    if !focus.contains("com.android.vpndialogs") && !focus.contains("VpnDialog") {
        return Ok(false);
    }

    info!("[VPN PROMPT DETECTED] VPN connection request dialog is active on {device_target}!");
    let dump_cmd = "uiautomator dump /data/local/tmp/uidump.xml >/dev/null 2>&1 && cat /data/local/tmp/uidump.xml";
    let Ok(ui_dump) = device.run_shell(device_target, dump_cmd) else {
        return send_dpad_confirm(device, device_target);
    };

    if let Some((x, y)) = extract_vpn_ok_button(&ui_dump) {
        info!("Tapping VPN confirmation button at ({x}, {y})...");
        device.run_shell(device_target, &format!("input tap {x} {y}"))?;
        info!("[SUCCESS] Confirmed VPN connection request via UI tap!");
        return Ok(true);
    }

    send_dpad_confirm(device, device_target)
}

/// Extracts center coordinates of the confirmation button in `com.android.vpndialogs`.
#[must_use]
pub fn extract_vpn_ok_button(ui_dump: &str) -> Option<(u32, u32)> {
    let button_re = Regex::new(
        r#"<node\b[^>]*(?:resource-id="android:id/button1"|text="(?i)(?:ok|allow)")[^>]*>"#,
    )
    .ok()?;
    let bounds_re = Regex::new(r#"bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]""#).ok()?;

    let button_match = button_re.find(ui_dump)?;
    let bounds = bounds_re.captures(button_match.as_str())?;

    let x1: u32 = bounds[1].parse().unwrap_or(0);
    let y1: u32 = bounds[2].parse().unwrap_or(0);
    let x2: u32 = bounds[3].parse().unwrap_or(0);
    let y2: u32 = bounds[4].parse().unwrap_or(0);

    Some((x1.midpoint(x2), y1.midpoint(y2)))
}

/// Fallback for Android TV interfaces by sending D-pad right and enter key events.
fn send_dpad_confirm(device: &impl DeviceCommander, device_target: &str) -> Result<bool> {
    info!("Confirming VPN dialog via Android TV D-Pad navigation...");
    device.run_shell(device_target, "input keyevent 22")?;
    device.run_shell(device_target, "input keyevent 66")?;
    device.run_shell(device_target, "input keyevent 23")?;
    info!("[SUCCESS] Dispatched D-Pad confirmation keys for VPN dialog!");
    Ok(true)
}
