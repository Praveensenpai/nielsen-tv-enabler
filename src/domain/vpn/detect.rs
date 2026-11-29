//! Android 14–compatible VPN tunnel, service, and notification listener inspection helpers.

use crate::domain::DeviceCommander;
use anyhow::Result;

/// Checks `/proc/net/dev` (and `dumpsys vpn_management` fallback) for an active VPN tunnel.
///
/// Uses `/proc/net/dev` instead of `ip -o link show`, which returns `Permission denied` on Android 14 ADB shell.
///
/// # Errors
/// Returns an error if executing device shell commands fails.
pub fn is_vpn_tunnel_active(device: &impl DeviceCommander, device_target: &str) -> Result<bool> {
    if let Ok(proc_net) = device.run_shell(device_target, "cat /proc/net/dev")
        && parse_proc_net_dev_has_tun(&proc_net)
    {
        return Ok(true);
    }

    let dumpsys = device.run_shell(device_target, "dumpsys vpn_management")?;
    Ok(parse_active_vpn_package(&dumpsys).is_some())
}

/// Parses `/proc/net/dev` output to check for an active `tun*` interface line.
#[must_use]
pub fn parse_proc_net_dev_has_tun(proc_net_dev: &str) -> bool {
    proc_net_dev.lines().any(|line| {
        let Some((iface, _)) = line.trim().split_once(':') else {
            return false;
        };
        let iface = iface.trim().to_ascii_lowercase();
        iface.starts_with("tun") || iface.starts_with("ppp") || iface.starts_with("wg")
    })
}

/// Returns the package name of the currently active Android VPN (`Active vpn type` != `-1`), if any.
///
/// # Errors
/// Returns an error if querying `dumpsys vpn_management` fails.
pub fn active_vpn_package(
    device: &impl DeviceCommander,
    device_target: &str,
) -> Result<Option<String>> {
    let output = device.run_shell(device_target, "dumpsys vpn_management")?;
    Ok(parse_active_vpn_package(&output))
}

/// Parses `dumpsys vpn_management` output and returns the active VPN package only when `Active vpn type` is valid.
#[must_use]
pub fn parse_active_vpn_package(dumpsys_vpn: &str) -> Option<String> {
    let mut current_pkg: Option<String> = None;

    for raw_line in dumpsys_vpn.lines() {
        let line = raw_line.trim();
        if let Some(rest) = line.strip_prefix("Active package name:") {
            let pkg = rest.trim();
            current_pkg = if pkg.is_empty() || pkg == "null" {
                None
            } else {
                Some(pkg.to_string())
            };
            continue;
        }

        if let Some(rest) = line.strip_prefix("Active vpn type:") {
            let vpn_type = rest.trim();
            if vpn_type != "-1" && !vpn_type.is_empty() && current_pkg.is_some() {
                return current_pkg;
            }
            current_pkg = None;
        }
    }

    None
}

/// Checks if Android's `always_on_vpn_app` setting matches `package_name`.
///
/// # Errors
/// Returns an error if querying device settings fails.
pub fn is_always_on_vpn_configured(
    device: &impl DeviceCommander,
    device_target: &str,
    package_name: &str,
) -> Result<bool> {
    let output = device.run_shell(device_target, "settings get secure always_on_vpn_app")?;
    Ok(output.trim() == package_name)
}

/// Checks if a specific package currently owns an active VPN tunnel on the device.
///
/// # Errors
/// Returns an error if querying VPN state fails.
pub fn is_vpn_active(
    device: &impl DeviceCommander,
    device_target: &str,
    package_name: &str,
) -> Result<bool> {
    if let Ok(Some(active_pkg)) = active_vpn_package(device, device_target) {
        return Ok(active_pkg == package_name);
    }
    Ok(false)
}

/// Returns `true` if `package_name` is installed on the target device.
#[must_use]
pub fn is_package_installed(
    device: &impl DeviceCommander,
    device_target: &str,
    package_name: &str,
) -> bool {
    let Ok(output) = device.run_shell(device_target, &format!("pm path {package_name}")) else {
        return false;
    };
    output.lines().any(|l| l.trim().starts_with("package:"))
}

/// Checks if the specified notification listener component is currently bound in `Live notification listeners`.
#[must_use]
pub fn is_notification_listener_live(
    device: &impl DeviceCommander,
    device_target: &str,
    component: &str,
) -> bool {
    let Ok(output) = device.run_shell(device_target, "dumpsys notification") else {
        return false;
    };
    parse_is_listener_live(&output, component)
}

/// Parses `dumpsys notification` to determine whether `component` is listed under `Live notification listeners`.
#[must_use]
pub fn parse_is_listener_live(dumpsys_notification: &str, component: &str) -> bool {
    let mut in_live_section = false;
    for raw_line in dumpsys_notification.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("Live notification listeners") {
            in_live_section = true;
            continue;
        }
        if !in_live_section {
            continue;
        }
        if trimmed.starts_with("Snoozed notification listeners")
            || trimmed.starts_with("Notification assistant")
            || trimmed.starts_with("mListenerHints:")
        {
            break;
        }
        if trimmed.contains(component) {
            return true;
        }
    }
    false
}
