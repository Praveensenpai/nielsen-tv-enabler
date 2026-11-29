//! Persistent 12-hour interval tracker for Nielsen VPN sync windows.

use log::warn;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Minimum cooldown in seconds after an unsuccessful VPN pulse attempt before retrying.
const FAILED_RETRY_COOLDOWN_SECS: u64 = 300;

/// Tracks when Nielsen's VPN pulse last ran, persisted on disk across daemon/system restarts.
pub struct VpnCycleTracker {
    interval: Duration,
    active_window: Duration,
    state_path: PathBuf,
    last_success_epoch_secs: Option<u64>,
    last_attempt_epoch_secs: Option<u64>,
}

impl VpnCycleTracker {
    /// Creates a new tracker storing state in the XDG state directory.
    #[must_use]
    pub fn new(interval_hours: u64, active_window_secs: u64) -> Self {
        let state_path = default_state_path();
        Self::with_state_path(interval_hours, active_window_secs, state_path)
    }

    /// Creates a tracker backed by a specific state file path (useful for testing).
    #[must_use]
    pub fn with_state_path(
        interval_hours: u64,
        active_window_secs: u64,
        state_path: PathBuf,
    ) -> Self {
        let last_success_epoch_secs = read_timestamp(&state_path);
        Self {
            interval: Duration::from_secs(interval_hours.saturating_mul(3600)),
            active_window: Duration::from_secs(active_window_secs.max(5)),
            state_path,
            last_success_epoch_secs,
            last_attempt_epoch_secs: None,
        }
    }

    /// Returns the configured active Nielsen VPN window duration.
    #[must_use]
    pub const fn active_window(&self) -> Duration {
        self.active_window
    }

    /// Returns `true` if a Nielsen VPN pulse is due (`now - last_success >= interval_hours`).
    #[must_use]
    pub fn is_due(&self) -> bool {
        self.is_due_at(now_epoch_secs())
    }

    /// Deterministic version of [`Self::is_due`] for a given Unix timestamp in seconds.
    #[must_use]
    pub fn is_due_at(&self, now_secs: u64) -> bool {
        if self.interval.is_zero() {
            return true;
        }
        if let Some(last_attempt) = self.last_attempt_epoch_secs
            && now_secs.saturating_sub(last_attempt) < FAILED_RETRY_COOLDOWN_SECS
        {
            return false;
        }
        let Some(last_ok) = self.last_success_epoch_secs else {
            return true;
        };
        now_secs.saturating_sub(last_ok) >= self.interval.as_secs()
    }

    /// Records the attempt timestamp (used to rate-limit retries if an attempt does not succeed).
    pub fn mark_attempt(&mut self) {
        self.last_attempt_epoch_secs = Some(now_epoch_secs());
    }

    /// Records successful completion of a Nielsen VPN pulse and persists the timestamp on disk.
    pub fn mark_completed(&mut self) {
        let ts = now_epoch_secs();
        self.last_success_epoch_secs = Some(ts);
        self.last_attempt_epoch_secs = Some(ts);
        if let Err(err) = write_timestamp(&self.state_path, ts) {
            warn!(
                "Failed to persist VPN cycle timestamp at {}: {err}",
                self.state_path.display()
            );
        }
    }
}

fn default_state_path() -> PathBuf {
    let base = dirs::state_dir()
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("nielsen-tv-enabler").join("vpn_last_sync")
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn read_timestamp(path: &Path) -> Option<u64> {
    let raw = fs::read_to_string(path).ok()?;
    raw.trim().parse::<u64>().ok()
}

fn write_timestamp(path: &Path, epoch_secs: u64) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, epoch_secs.to_string())
}
