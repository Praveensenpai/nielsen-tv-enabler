//! Main entrypoint for nielsen-tv-enabler.

use clap::Parser;
use nielsen_tv_enabler::app;
use nielsen_tv_enabler::cli::Args;

const UPDATE: koushin::UpdateConfig = koushin::UpdateConfig::new(
    "Praveensenpai/nielsen-tv-enabler",
    "nielsen-tv-enabler",
    env!("CARGO_PKG_VERSION"),
    "NIELSEN_NO_UPDATE_CHECK",
)
.with_preferred_asset(koushin::PreferredAsset::linux_x86_64(
    "nielsen-tv-enabler-x86_64-unknown-linux-gnu.tar.gz",
));

fn main() -> anyhow::Result<()> {
    let raw_args: Vec<String> = std::env::args().collect();
    if raw_args.get(1).is_some_and(|a| a == "update") {
        let yes = raw_args.iter().skip(2).any(|a| a == "-y" || a == "--yes");
        koushin::run_update_cli(&UPDATE, yes).map_err(|e| anyhow::anyhow!(e))?;
        return Ok(());
    }
    let update_rx = koushin::spawn_background_check(&UPDATE);
    let args = Args::parse();
    init_logger(args.verbose);
    let res = app::run(&args);
    koushin::report_if_ready(&UPDATE, update_rx);
    res
}

/// Initializes environment logger with appropriate filter level.
fn init_logger(verbose: bool) {
    let default_level = if verbose { "debug" } else { "info" };
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(default_level))
        .format_timestamp_secs()
        .init();
}
