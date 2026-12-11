//! Phase 0 spike: validates the overlay design of RUST_REWRITE_PLAN.md section 5 on Windows.
//! See README.md for the build instructions and the pass/fail checklist.
#![forbid(unsafe_code)]
#![cfg_attr(not(windows), allow(dead_code))]

#[cfg(not(any(feature = "glow", feature = "wgpu")))]
compile_error!("enable one renderer feature: `glow` (default) or `wgpu`");

#[cfg(windows)]
mod app;
mod area_tracker;

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    use anyhow::Context as _;

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,ee2_win=debug,spike_overlay=debug".into()),
        )
        .init();

    // Per-Monitor-V2 before any window exists. winit would also try; "access denied" just
    // means it is already set.
    if let Err(e) = ee2_win::dpi::set_per_monitor_v2() {
        tracing::warn!("set_per_monitor_v2: {e}");
    }

    let renderer = if cfg!(feature = "wgpu") {
        "wgpu"
    } else {
        "glow"
    };
    tracing::info!("starting spike-overlay with the {renderer} renderer");

    let options = app::native_options();
    eframe::run_native(
        "ee2 spike overlay",
        options,
        Box::new(|cc| Ok(Box::new(app::SpikeApp::new(cc)?))),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
    .context("eframe failed")
}

#[cfg(not(windows))]
fn main() {
    eprintln!("spike-overlay only runs on Windows 10/11 x64");
}
