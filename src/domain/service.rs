//! Domain logic for inspecting and keeping Nielsen Accessibility service enabled.

use crate::domain::DeviceCommander;
pub use crate::domain::detect::detect_nielsen_service;
use anyhow::Result;
use log::{debug, info, warn};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Minimum interval between forced accessibility re-bind toggles.
const REBIND_BACKOFF: Duration = Duration::from_secs(60);

/// Epoch-millis of the last forced re-bind toggle (0 = never).
static LAST_REBIND_MS: AtomicU64 = AtomicU64::new(0);

/// Returns the current Unix time in milliseconds, saturating on overflow.
fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(u64::MAX)
}

/// Checks whether the re-bind backoff window has elapsed since the last toggle.
fn rebind_backoff_elapsed() -> bool {
    let last = LAST_REBIND_MS.load(Ordering::Relaxed);
    if last == 0 {
        return true;
    }
    let window = u64::try_from(REBIND_BACKOFF.as_millis()).unwrap_or(u64::MAX);
    now_millis().saturating_sub(last) >= window
}

/// Records that a forced re-bind toggle was just performed.
fn mark_rebind() {
    LAST_REBIND_MS.store(now_millis(), Ordering::Relaxed);
}

/// Resets the re-bind backoff window (test helper).
#[cfg(test)]
fn reset_rebind_backoff() {
    LAST_REBIND_MS.store(0, Ordering::Relaxed);
}

/// Queries the currently enabled accessibility services list from Android settings.
///
/// # Errors
/// Returns an error if querying device settings fails.
pub fn get_enabled_services(
    device: &impl DeviceCommander,
    device_target: &str,
) -> Result<Vec<String>> {
    let output = device.run_shell(
        device_target,
        "settings get secure enabled_accessibility_services",
    )?;
    let trimmed = output.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return Ok(Vec::new());
    }

    let services: Vec<String> = trimmed
        .split(':')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    Ok(services)
}

/// Checks if the master accessibility switch (`accessibility_enabled`) is set to 1.
///
/// # Errors
/// Returns an error if querying device settings fails.
pub fn is_global_accessibility_enabled(
    device: &impl DeviceCommander,
    device_target: &str,
) -> Result<bool> {
    let output = device.run_shell(device_target, "settings get secure accessibility_enabled")?;
    Ok(output.trim() == "1")
}

/// Checks whether a service component identifier matches the target Nielsen component.
#[must_use]
pub fn is_nielsen_match(service: &str, nielsen_component: &str) -> bool {
    if service == nielsen_component {
        return true;
    }
    let s_lower = service.to_lowercase();
    let n_lower = nielsen_component.to_lowercase();
    (s_lower.contains("nielsen") || s_lower.contains("nlsn"))
        && (n_lower.contains("nielsen") || n_lower.contains("nlsn"))
}

/// Checks if the Nielsen accessibility service is actively bound in Android's accessibility manager.
#[must_use]
pub fn is_service_bound(
    device: &impl DeviceCommander,
    device_target: &str,
    nielsen_component: &str,
) -> bool {
    let Ok(dumpsys) = device.run_shell(device_target, "dumpsys accessibility") else {
        return false;
    };
    parse_is_service_bound(&dumpsys, nielsen_component)
}

fn section_contains_component(dumpsys: &str, header: &str, nielsen_component: &str) -> bool {
    let Some(start_idx) = dumpsys.find(header) else {
        return false;
    };
    let after = &dumpsys[start_idx + header.len()..];
    let Some(end_idx) = after.find('}') else {
        return false;
    };
    let section = &after[..end_idx];
    let cleaned = section.trim_matches(|c: char| c == '{' || c == '}' || c.is_whitespace());
    if cleaned.is_empty() {
        return false;
    }

    if cleaned.contains(nielsen_component) {
        return true;
    }

    let pkg = nielsen_component
        .split_once('/')
        .map_or(nielsen_component, |(p, _)| p);
    if cleaned.contains(pkg) {
        return true;
    }

    let lower = cleaned.to_lowercase();
    lower.contains("nlsn") || lower.contains("nielsen") || lower.contains("confluence")
}

/// Parses `dumpsys accessibility` output to determine if the service is currently in `Bound services`.
#[must_use]
pub fn parse_is_service_bound(dumpsys: &str, nielsen_component: &str) -> bool {
    section_contains_component(dumpsys, "Bound services:{", nielsen_component)
}

/// Parses `dumpsys accessibility` output to determine if the service is currently in `Binding services`.
#[must_use]
pub fn parse_is_service_binding(dumpsys: &str, nielsen_component: &str) -> bool {
    section_contains_component(dumpsys, "Binding services:{", nielsen_component)
}

/// Forces an accessibility toggle cycle when listed in settings but not bound by Android system server.
fn force_rebind_toggle(
    device: &impl DeviceCommander,
    device_target: &str,
    other_services: &[String],
    nielsen_component: &str,
) -> Result<()> {
    if !rebind_backoff_elapsed() {
        debug!("Skipping forced re-bind: backoff window not elapsed yet.");
        return Ok(());
    }
    mark_rebind();
    info!("Nielsen service listed in settings but not bound. Forcing re-bind toggle...");
    let temp_str = other_services.join(":");
    device.run_shell(
        device_target,
        &format!("settings put secure enabled_accessibility_services \"{temp_str}\""),
    )?;
    std::thread::sleep(std::time::Duration::from_millis(200));

    let pkg = nielsen_component
        .split_once('/')
        .map_or(nielsen_component, |(p, _)| p);
    let _ = device.run_shell(
        device_target,
        &format!("am broadcast -a com.android.imi.HOURLY_INTENT -p {pkg}"),
    );
    Ok(())
}

/// Writes the enabled accessibility services list and ensures the global switch is active.
fn write_accessibility_settings(
    device: &impl DeviceCommander,
    device_target: &str,
    services: &[String],
    global_enabled: bool,
) -> Result<()> {
    let joined = services.join(":");
    device.run_shell(
        device_target,
        &format!("settings put secure enabled_accessibility_services \"{joined}\""),
    )?;
    if !global_enabled {
        info!("Enabling global accessibility switch (accessibility_enabled=1)...");
        device.run_shell(device_target, "settings put secure accessibility_enabled 1")?;
    }
    Ok(())
}

/// Ensures that the Nielsen accessibility service is enabled and bound while preserving other services.
///
/// # Errors
/// Returns an error if running settings or verification commands fails.
pub fn ensure_accessibility_enabled(
    device: &impl DeviceCommander,
    device_target: &str,
    nielsen_component: &str,
) -> Result<bool> {
    let nielsen_primary = nielsen_component
        .split(':')
        .find(|s| !s.trim().is_empty())
        .map_or(nielsen_component, str::trim);
    let current_services = get_enabled_services(device, device_target)?;
    let global_enabled = is_global_accessibility_enabled(device, device_target)?;
    let dumpsys = device
        .run_shell(device_target, "dumpsys accessibility")
        .unwrap_or_default();
    let service_bound = parse_is_service_bound(&dumpsys, nielsen_primary);
    let service_binding = parse_is_service_binding(&dumpsys, nielsen_primary);

    let already_present = current_services
        .iter()
        .any(|s| is_nielsen_match(s, nielsen_primary));

    if already_present && (service_bound || service_binding) {
        debug!(
            "Nielsen accessibility service is {} ({nielsen_primary})",
            if service_bound { "bound" } else { "binding" }
        );
        if !global_enabled {
            info!("Enabling global accessibility switch (accessibility_enabled=1)...");
            device.run_shell(device_target, "settings put secure accessibility_enabled 1")?;
        }
        return Ok(false);
    }

    if !already_present {
        let mut new_services = current_services;
        new_services.push(nielsen_primary.to_string());
        info!(
            "Enabling Nielsen accessibility service (setting enabled_accessibility_services='{}')...",
            new_services.join(":")
        );
        write_accessibility_settings(device, device_target, &new_services, global_enabled)?;
        return verify_enabled_state(device, device_target, nielsen_primary);
    }

    rebind_preserving_other_services(
        device,
        device_target,
        &current_services,
        (nielsen_primary, global_enabled),
    )
}

fn rebind_preserving_other_services(
    device: &impl DeviceCommander,
    device_target: &str,
    current_services: &[String],
    nielsen_ctx: (&str, bool),
) -> Result<bool> {
    let (nielsen_primary, global_enabled) = nielsen_ctx;
    if !rebind_backoff_elapsed() {
        debug!(
            "Nielsen service listed but unbound; within re-bind backoff window, skipping remediation."
        );
        return Ok(false);
    }

    let other_services: Vec<String> = current_services
        .iter()
        .filter(|s| !is_nielsen_match(s, nielsen_primary))
        .cloned()
        .collect();
    force_rebind_toggle(device, device_target, &other_services, nielsen_primary)?;
    let mut restored = other_services;
    restored.push(nielsen_primary.to_string());
    write_accessibility_settings(device, device_target, &restored, global_enabled)?;
    verify_enabled_state(device, device_target, nielsen_primary)
}

/// Verifies that the accessibility service is properly enabled and active.
fn verify_enabled_state(
    device: &impl DeviceCommander,
    device_target: &str,
    nielsen_component: &str,
) -> Result<bool> {
    let verified_services = get_enabled_services(device, device_target)?;
    let verified_global = is_global_accessibility_enabled(device, device_target)?;

    let is_ok = verified_services
        .iter()
        .any(|s| is_nielsen_match(s, nielsen_component))
        && verified_global;
    if is_ok {
        info!("Successfully enabled Nielsen accessibility service on {device_target}!");
        Ok(true)
    } else {
        warn!("Verification showed services={verified_services:?}, global={verified_global}");
        Ok(false)
    }
}

#[cfg(test)]
mod tests;
