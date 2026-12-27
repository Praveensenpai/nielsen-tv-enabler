//! Main entrypoint for nielsen-tv-enabler.

use clap::Parser;
use nielsen_tv_enabler::app;
use nielsen_tv_enabler::cli::Args;

mod self_update;

fn main() -> anyhow::Result<()> {
    let raw_args: Vec<String> = std::env::args().collect();
    if raw_args.get(1).is_some_and(|a| a == "update") {
        let yes = raw_args.iter().skip(2).any(|a| a == "-y" || a == "--yes");
        self_update::run_update_cli(yes).map_err(|e| anyhow::anyhow!(e))?;
        return Ok(());
    }
    let update_rx = self_update::spawn_background_check();
    let args = Args::parse();
    init_logger(args.verbose);
    let res = app::run(&args);
    self_update::report_if_ready(update_rx);
    res
}

/// Initializes environment logger with appropriate filter level.
fn init_logger(verbose: bool) {
    let default_level = if verbose { "debug" } else { "info" };
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(default_level))
        .format_timestamp_secs()
        .init();
}
