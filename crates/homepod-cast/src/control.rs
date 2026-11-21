//! Background control thread owning the Tokio runtime and AirPlay session.
//!
//! Added for the AI-assisted HomePod Cast changes on 2026-11-21.

use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use crate::cast::{self, DiscoveredDevice};
use crate::config;
use crate::types::{CastStatus, Cmd, ControlEvent};

pub fn run(cmd_rx: Receiver<Cmd>, event_tx: Sender<ControlEvent>) {
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            tracing::error!("failed to start tokio runtime: {e}");
            return;
        }
    };

    let mut session: Option<cast::Session> = None;
    let mut volume = config::load_volume();
    let mut devices: Vec<DiscoveredDevice> = Vec::new();
    let mut last_feedback = Instant::now();
    // Immediately notify UI that we are stopped and scanning
    let _ = event_tx.send(ControlEvent::StatusChanged(CastStatus::Stopped));
    let _ = event_tx.send(ControlEvent::VolumeChanged(volume));
    let _ = event_tx.send(ControlEvent::Scanning(true));
    let mut is_scanning = true;
    let mut scan_handle: Option<tokio::task::JoinHandle<anyhow::Result<Vec<DiscoveredDevice>>>> =
        Some(rt.spawn(cast::discover(Duration::from_secs(3))));

    loop {
        // Poll for scan completion if a scan is active
        if is_scanning {
            if let Some(h) = scan_handle.as_mut() {
                if h.is_finished() {
                    let res = rt.block_on(h);
                    is_scanning = false;
                    scan_handle = None;
                    match res {
                        Ok(Ok(devs)) => {
                            devices = devs;
                            let _ = event_tx.send(ControlEvent::DevicesUpdated(devices.clone()));
                        }
                        Ok(Err(e)) => {
                            tracing::error!("discovery error: {e:#}");
                            let _ = event_tx.send(ControlEvent::DevicesUpdated(devices.clone()));
                        }
                        Err(e) => {
                            tracing::error!("discovery join error: {e}");
                        }
                    }
                    let _ = event_tx.send(ControlEvent::Scanning(false));
                }
            }
        }

        match cmd_rx.recv_timeout(Duration::from_millis(200)) {
            Ok(Cmd::Start(idx)) => {
                if let Some(s) = session.take() {
                    rt.block_on(s.stop());
                }

                if let Some(dev) = devices.get(idx).cloned() {
                    let name = dev.name.clone();
                    let _ = event_tx.send(ControlEvent::StatusChanged(CastStatus::Connecting(
                        name.clone(),
                    )));
                    match rt.block_on(cast::Session::start(dev.raw_device, volume)) {
                        Ok(s) => {
                            tracing::info!("streaming to {name}");
                            session = Some(s);
                            last_feedback = Instant::now();
                            config::save_last_device(&name);
                            let _ = event_tx.send(ControlEvent::StatusChanged(CastStatus::Streaming(
                                idx,
                                name.clone(),
                            )));
                        }
                        Err(e) => {
                            let err_msg = format!("{e:#}");
                            tracing::error!("failed to start streaming to {name}: {err_msg}");
                            let _ = event_tx.send(ControlEvent::StatusChanged(CastStatus::Error(
                                format!("无法连接至「{name}」: {err_msg}"),
                            )));
                        }
                    }
                } else {
                    let _ = event_tx.send(ControlEvent::StatusChanged(CastStatus::Error(
                        "所选设备不存在或已离线，请重新搜索设备。".to_string(),
                    )));
                }
            }
            Ok(Cmd::Stop) => {
                if let Some(s) = session.take() {
                    rt.block_on(s.stop());
                    tracing::info!("streaming stopped");
                }
                let _ = event_tx.send(ControlEvent::StatusChanged(CastStatus::Stopped));
            }
            Ok(Cmd::SetVolume(v)) => {
                volume = v;
                config::save_volume(v);
                if let Some(s) = session.as_mut() {
                    rt.block_on(s.set_volume(v));
                }
                let _ = event_tx.send(ControlEvent::VolumeChanged(v));
            }
            Ok(Cmd::Rescan) => {
                if !is_scanning {
                    is_scanning = true;
                    let _ = event_tx.send(ControlEvent::Scanning(true));
                    scan_handle = Some(rt.spawn(cast::discover(Duration::from_secs(3))));
                }
            }
            Ok(Cmd::Quit) => {
                if let Some(s) = session.take() {
                    rt.block_on(s.stop());
                }
                break;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }

        // Periodic AirPlay keepalive (~2 s)
        if let Some(s) = session.as_mut() {
            if last_feedback.elapsed() >= Duration::from_secs(2) {
                rt.block_on(s.feedback());
                last_feedback = Instant::now();
            }
        }
    }

    rt.shutdown_timeout(Duration::from_millis(300));
}
