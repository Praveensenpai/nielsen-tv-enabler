//! Command-line argument parsing definitions.

use clap::Parser;
use std::path::PathBuf;

/// Daemon and discovery mode flags.
#[derive(clap::Args, Debug)]
pub struct RunFlags {
    /// Run as a continuous background daemon (default if no other mode is selected)
    #[arg(long, short = 'd')]
    pub daemon: bool,

    /// Run once and exit
    #[arg(long)]
    pub once: bool,

    /// Scan local network for Android TV / ADB devices and exit
    #[arg(long)]
    pub scan: bool,
}

/// Immediate device action flags.
#[derive(clap::Args, Debug)]
pub struct ActionFlags {
    /// Detect Nielsen accessibility service on target device and exit
    #[arg(long)]
    pub detect: bool,

    /// Check and answer 'Who is watching?' dialog immediately (selects member + clicks OK)
    #[arg(long, alias = "answer-prompt")]
    pub dismiss_prompt: bool,

    /// Grant VPN permission and approve any active VPN connection request dialog immediately
    #[arg(long, alias = "allow-vpn")]
    pub vpn: bool,
}

/// Systemd user service management flags.
#[derive(clap::Args, Debug)]
pub struct ServiceFlags {
    /// Install and enable systemd user service
    #[arg(long)]
    pub install_service: bool,

    /// Uninstall systemd user service
    #[arg(long)]
    pub uninstall_service: bool,

    /// Check status of systemd user service
    #[arg(long)]
    pub status_service: bool,
}

/// Command line arguments for nielsen-tv-enabler.
#[derive(Parser, Debug)]
#[command(
    name = "nielsen-tv-enabler",
    version,
    about = "Keeps Nielsen Accessibility Service enabled on Android TV via ADB"
)]
pub struct Args {
    /// Execution mode flags
    #[command(flatten)]
    pub run: RunFlags,

    /// Immediate action flags
    #[command(flatten)]
    pub action: ActionFlags,

    /// Service management flags
    #[command(flatten)]
    pub service_cmd: ServiceFlags,

    /// Trigger background data sync via ADB immediately without opening the app UI
    #[arg(long, alias = "sync-now")]
    pub sync: bool,

    /// Target Android TV IP address (overrides config)
    #[arg(long, short = 'i')]
    pub ip: Option<String>,

    /// Target ADB port (default: 5555)
    #[arg(long, short = 'p')]
    pub port: Option<u16>,

    /// Nielsen accessibility service component (overrides config)
    #[arg(long, short = 's')]
    pub service: Option<String>,

    /// Interval in seconds between checks in daemon mode
    #[arg(long, short = 't')]
    pub interval: Option<u64>,

    /// Path to config file
    #[arg(long, short = 'c')]
    pub config: Option<PathBuf>,

    /// Enable verbose / debug logging
    #[arg(long, short = 'v')]
    pub verbose: bool,
}
