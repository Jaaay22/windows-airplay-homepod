//! Shared data types, commands, and events between UI and casting engine.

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
