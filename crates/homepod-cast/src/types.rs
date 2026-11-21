//! Shared data types, commands, and events between UI and casting engine.
//!
//! Added for the AI-assisted HomePod Cast changes on 2026-11-21.

use crate::cast::DiscoveredDevice;

#[derive(Clone, Debug, PartialEq)]
pub enum CastStatus {
    Stopped,
    Connecting(String),
    Streaming(usize, String),
    Error(String),
}

#[derive(Clone, Debug)]
pub enum Cmd {
    Start(usize),
    Stop,
    SetVolume(f32),
    Rescan,
    Quit,
}

#[derive(Clone, Debug)]
pub enum ControlEvent {
    DevicesUpdated(Vec<DiscoveredDevice>),
    StatusChanged(CastStatus),
    VolumeChanged(f32),
    Scanning(bool),
}
