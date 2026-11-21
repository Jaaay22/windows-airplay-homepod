//! homepod-cast — stream Windows system audio to a HomePod over AirPlay 2.
//!
//! Run with no arguments to launch the system-tray app. Run `--list` to print
//! discovered AirPlay devices and exit.
//!
//! Modified for the AI-assisted HomePod Cast changes on 2026-11-21.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cast;
mod config;
mod control;
mod control_panel;
mod tray;
mod types;

use std::time::Duration;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new(
            std::env::var("RUST_LOG").unwrap_or_else(|_| "warn,homepod_cast=info".into()),
        ))
        .init();

    let args: Vec<String> = std::env::args().collect();

    // Diagnostic: reproduce start -> stream -> stop -> restart -> stream with logs.
    if args.iter().any(|a| a == "--selftest") {
        let rt = tokio::runtime::Runtime::new()?;
        rt.block_on(async {
            let devices = match cast::discover(Duration::from_secs(3)).await {
                Ok(d) => d,
                Err(e) => {
                    tracing::error!("discover failed: {e:#}");
                    return;
                }
            };
            let Some(dev) = devices.into_iter().next() else {
                tracing::error!("no device found");
                return;
            };
            tracing::info!("selftest target: {} ({})", dev.name, dev.friendly_model);
            tracing::info!("=== starting session ===");
            match cast::Session::start(dev.raw_device.clone(), cast::DEFAULT_VOLUME).await {
                Ok(mut s) => {
                    let secs = 50u32;
                    tracing::info!("streaming for {secs}s with 2s keepalive (play audio now)");
                    let mut elapsed = 0;
                    while elapsed < secs {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        s.feedback().await;
                        elapsed += 2;
                    }
                    s.stop().await;
                    tracing::info!("stopped");
                }
                Err(e) => tracing::error!("start failed: {e:#}"),
            }
            tracing::info!("selftest complete");
        });
        rt.shutdown_timeout(Duration::from_millis(300));
        return Ok(());
    }

    if args.iter().any(|a| a == "--list") {
        let rt = tokio::runtime::Runtime::new()?;
        let devices = rt.block_on(cast::discover(Duration::from_secs(3)))?;
        if devices.is_empty() {
            println!("未发现局域网中的 AirPlay 设备 (No AirPlay devices found).");
        } else {
            println!("发现以下 AirPlay 音频设备:");
            for d in &devices {
                println!(
                    "  {:<26} {:<18} {:<16} {}",
                    d.name,
                    d.friendly_model,
                    d.model,
                    if d.ip.is_empty() { "-" } else { &d.ip }
                );
            }
        }
        return Ok(());
    }

    // Single-instance enforcement: if already running, focus existing window and exit
    let mutex_name = wide("Local\\HomePodCastAppSingleInstance");
    let _h_mutex = unsafe { CreateMutexW(std::ptr::null_mut(), 0, mutex_name.as_ptr()) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        let class_name = wide("HomePodCastControlPanel");
        let existing = unsafe { FindWindowW(class_name.as_ptr(), std::ptr::null()) };
        if !existing.is_null() {
            unsafe {
                ShowWindow(existing, SW_RESTORE);
                SetForegroundWindow(existing);
            }
        }
        return Ok(());
    }

    let start_minimized = args.iter().any(|a| a == "--minimized");
    tray::run(start_minimized)
}
