//! System tray UI and application event orchestration.
//!
//! Modified for the AI-assisted HomePod Cast changes on 2026-11-21.

use std::sync::mpsc::channel;
use std::time::Duration;

use tray_icon::menu::{CheckMenuItem, Menu, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetWindowLongPtrW, PeekMessageW, PostQuitMessage, TranslateMessage, MSG,
    PM_REMOVE,
};

use crate::cast::DiscoveredDevice;
use crate::config;
use crate::control;
use crate::control_panel::{self, PanelState};
use crate::types::{CastStatus, Cmd, ControlEvent};

const WM_HOTKEY: u32 = 0x0312;
const MOD_ALT: u32 = 0x0001;
const MOD_CONTROL: u32 = 0x0002;
const MOD_NOREPEAT: u32 = 0x4000;
const HOTKEY_ID: i32 = 1;

const DEFAULT_HOTKEY_MODS: u32 = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
const DEFAULT_HOTKEY_VK: u32 = 0x48; // 'H'

fn set_hotkey(mods: u32, vk: u32) {
    unsafe {
        UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID);
        if vk != 0 {
            RegisterHotKey(std::ptr::null_mut(), HOTKEY_ID, mods, vk);
        }
    }
}

struct MenuMap {
    pub menu: Menu,
    pub toggle_id: MenuId,
    pub rescan_id: MenuId,
    pub panel_id: MenuId,
    pub quit_id: MenuId,
    pub device_items: Vec<(MenuId, usize)>,
    pub mute_id: MenuId,
    pub vol_25_id: MenuId,
    pub vol_50_id: MenuId,
    pub vol_75_id: MenuId,
    pub vol_100_id: MenuId,
}

fn build_tray_menu(
    status: &CastStatus,
    devices: &[DiscoveredDevice],
    volume: f32,
) -> anyhow::Result<MenuMap> {
    let menu = Menu::new();

    // 1. Status header
    let status_str = match status {
        CastStatus::Streaming(_, name) => format!("● 正在串流: {name}"),
        CastStatus::Connecting(name) => format!("🟡 正在连接: {name}..."),
        CastStatus::Stopped => "○ 待机中 (未连接音箱)".to_string(),
        CastStatus::Error(_) => "🔴 连接异常".to_string(),
    };
    let header = MenuItem::new(status_str, false, None);
    menu.append(&header)?;

    // 2. Primary action toggle
    let (toggle_text, toggle_enabled) = match status {
        CastStatus::Streaming(_, _) => ("■ 停止串流 (Stop)", true),
        CastStatus::Connecting(_) => ("连接中...", false),
        CastStatus::Stopped | CastStatus::Error(_) => ("▶ 快速开始串流 (Start)", !devices.is_empty()),
    };
    let toggle_item = MenuItem::new(toggle_text, toggle_enabled, None);
    let toggle_id = toggle_item.id().clone();
    menu.append(&toggle_item)?;
    menu.append(&PredefinedMenuItem::separator())?;

    // 3. Devices list
    let mut device_items = Vec::new();
    let current_streaming_idx = match status {
        CastStatus::Streaming(idx, _) => Some(*idx),
        _ => None,
    };

    if devices.is_empty() {
        let no_dev = MenuItem::new("未发现 AirPlay 音箱", false, None);
        menu.append(&no_dev)?;
    } else {
        for (i, d) in devices.iter().enumerate() {
            let label = format!("🔊 {}  ({})", d.name, d.friendly_model);
            let is_checked = current_streaming_idx == Some(i);
            let item = CheckMenuItem::new(label, true, is_checked, None);
            device_items.push((item.id().clone(), i));
            menu.append(&item)?;
        }
    }

    let rescan_item = MenuItem::new("🔄 重新搜索设备 (Scan)", true, None);
    let rescan_id = rescan_item.id().clone();
    menu.append(&rescan_item)?;
    menu.append(&PredefinedMenuItem::separator())?;

    // 4. Volume Submenu
    let vol_sub = Submenu::new("🔊 快速音量设置 (Volume)", true);
    let pct = (volume.clamp(0.0, 1.0) * 100.0).round() as i32;
    let vol_hdr = MenuItem::new(format!("当前音量: {pct}%"), false, None);
    vol_sub.append(&vol_hdr)?;
    vol_sub.append(&PredefinedMenuItem::separator())?;

    let mute_item = MenuItem::new("🔇 静音 (0%)", true, None);
    let vol_25 = MenuItem::new("🔈 25% (推荐舒适音量)", true, None);
    let vol_50 = MenuItem::new("🔉 50%", true, None);
    let vol_75 = MenuItem::new("🔊 75%", true, None);
    let vol_100 = MenuItem::new("🔊 100%", true, None);

    let mute_id = mute_item.id().clone();
    let vol_25_id = vol_25.id().clone();
    let vol_50_id = vol_50.id().clone();
    let vol_75_id = vol_75.id().clone();
    let vol_100_id = vol_100.id().clone();

    vol_sub.append(&mute_item)?;
    vol_sub.append(&vol_25)?;
    vol_sub.append(&vol_50)?;
    vol_sub.append(&vol_75)?;
    vol_sub.append(&vol_100)?;
    menu.append(&vol_sub)?;

    menu.append(&PredefinedMenuItem::separator())?;

    // 5. Open Control Panel & Quit
    let panel_item = MenuItem::new("🎛️ 打开控制面板与设置... (Panel)", true, None);
    let panel_id = panel_item.id().clone();
    menu.append(&panel_item)?;

    let quit_item = MenuItem::new("❌ 退出程序 (Quit)", true, None);
    let quit_id = quit_item.id().clone();
    menu.append(&quit_item)?;

    Ok(MenuMap {
        menu,
        toggle_id,
        rescan_id,
        panel_id,
        quit_id,
        device_items,
        mute_id,
        vol_25_id,
        vol_50_id,
        vol_75_id,
        vol_100_id,
    })
}

pub fn run(start_minimized: bool) -> anyhow::Result<()> {
    let (cmd_tx, cmd_rx) = channel::<Cmd>();
    let (event_tx, event_rx) = channel::<ControlEvent>();
    let (hk_tx, hk_rx) = channel::<(u32, u32)>();

    // Start background control thread
    let control_handle = std::thread::spawn(move || {
        control::run(cmd_rx, event_tx);
    });

    let (mut cur_mods, mut cur_vk) =
        config::load_hotkey().unwrap_or((DEFAULT_HOTKEY_MODS, DEFAULT_HOTKEY_VK));
    set_hotkey(cur_mods, cur_vk);

    let mut current_volume = config::load_volume();
    let mut current_status = CastStatus::Stopped;
    let mut current_devices: Vec<DiscoveredDevice> = Vec::new();
    let mut last_selected_idx: usize = 0;

    // Create the Control Panel window
    let panel_hwnd = control_panel::create_panel(
        cmd_tx.clone(),
        hk_tx.clone(),
        current_volume,
        cur_mods,
        cur_vk,
    );

    if !start_minimized {
        unsafe { control_panel::show_panel(panel_hwnd) };
    }

    // Build initial tray menu
    let mut menu_map = build_tray_menu(&current_status, &current_devices, current_volume)?;

    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu_map.menu.clone()))
        .with_tooltip("HomePod Cast — 空闲 (单击打开控制面板)")
        .with_icon(make_icon(false))
        .build()?;

    let menu_channel = tray_icon::menu::MenuEvent::receiver();
    let tray_channel = TrayIconEvent::receiver();

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    let mut quit = false;

    while !quit {
        // 1. Pump Windows messages (drives window events + hotkeys)
        while unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
            if msg.message == WM_HOTKEY && msg.wParam == HOTKEY_ID as usize {
                // Global Hotkey pressed: toggle streaming
                match &current_status {
                    CastStatus::Streaming(_, _) => {
                        let _ = cmd_tx.send(Cmd::Stop);
                    }
                    _ => {
                        if !current_devices.is_empty() {
                            let _ = cmd_tx.send(Cmd::Start(last_selected_idx));
                        } else {
                            let _ = cmd_tx.send(Cmd::Rescan);
                        }
                    }
                }
            }
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        // 2. Tray Icon Click Events (Left click opens Control Panel!)
        while let Ok(tray_ev) = tray_channel.try_recv() {
            match tray_ev {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } => {
                    unsafe { control_panel::show_panel(panel_hwnd) };
                }
                TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => {
                    unsafe { control_panel::show_panel(panel_hwnd) };
                }
                _ => {}
            }
        }

        // 3. Tray Context Menu Item Clicks
        while let Ok(ev) = menu_channel.try_recv() {
            if ev.id == menu_map.quit_id {
                let _ = cmd_tx.send(Cmd::Quit);
                quit = true;
            } else if ev.id == menu_map.panel_id {
                unsafe { control_panel::show_panel(panel_hwnd) };
            } else if ev.id == menu_map.toggle_id {
                match &current_status {
                    CastStatus::Streaming(_, _) => {
                        let _ = cmd_tx.send(Cmd::Stop);
                    }
                    _ => {
                        if !current_devices.is_empty() {
                            let _ = cmd_tx.send(Cmd::Start(last_selected_idx));
                        }
                    }
                }
            } else if ev.id == menu_map.rescan_id {
                let _ = cmd_tx.send(Cmd::Rescan);
            } else if ev.id == menu_map.mute_id {
                let _ = cmd_tx.send(Cmd::SetVolume(0.0));
            } else if ev.id == menu_map.vol_25_id {
                let _ = cmd_tx.send(Cmd::SetVolume(0.25));
            } else if ev.id == menu_map.vol_50_id {
                let _ = cmd_tx.send(Cmd::SetVolume(0.50));
            } else if ev.id == menu_map.vol_75_id {
                let _ = cmd_tx.send(Cmd::SetVolume(0.75));
            } else if ev.id == menu_map.vol_100_id {
                let _ = cmd_tx.send(Cmd::SetVolume(1.00));
            } else if let Some((_, idx)) = menu_map.device_items.iter().find(|(id, _)| *id == ev.id) {
                last_selected_idx = *idx;
                let _ = cmd_tx.send(Cmd::Start(*idx));
            }
        }

        // 4. Hotkey update from settings
        while let Ok((mods, vk)) = hk_rx.try_recv() {
            cur_mods = mods;
            cur_vk = vk;
            set_hotkey(cur_mods, cur_vk);
            config::save_hotkey(cur_mods, cur_vk);
        }

        // 5. Control Events from casting backend
        let mut menu_needs_update = false;
        while let Ok(event) = event_rx.try_recv() {
            match event {
                ControlEvent::DevicesUpdated(devs) => {
                    current_devices = devs;
                    unsafe {
                        let state_ptr = GetWindowLongPtrW(panel_hwnd, -21) as *mut PanelState;
                        if !state_ptr.is_null() {
                            (*state_ptr).update_devices(current_devices.clone());
                            last_selected_idx = (*state_ptr).selected_idx;
                        }
                    }
                    menu_needs_update = true;
                }
                ControlEvent::StatusChanged(st) => {
                    current_status = st;
                    match &current_status {
                        CastStatus::Streaming(idx, name) => {
                            last_selected_idx = *idx;
                            let _ = tray.set_icon(Some(make_icon(true)));
                            let tip = format!("HomePod Cast — 正在串流至: {name}");
                            let _ = tray.set_tooltip(Some(tip));
                        }
                        CastStatus::Connecting(name) => {
                            let _ = tray.set_icon(Some(make_icon(false)));
                            let tip = format!("HomePod Cast — 正在连接: {name}...");
                            let _ = tray.set_tooltip(Some(tip));
                        }
                        CastStatus::Stopped => {
                            let _ = tray.set_icon(Some(make_icon(false)));
                            let _ = tray.set_tooltip(Some("HomePod Cast — 空闲 (单击打开控制面板)"));
                        }
                        CastStatus::Error(e) => {
                            let _ = tray.set_icon(Some(make_icon(false)));
                            let tip = format!("HomePod Cast — 错误: {e}");
                            let _ = tray.set_tooltip(Some(tip));
                        }
                    }

                    unsafe {
                        let state_ptr = GetWindowLongPtrW(panel_hwnd, -21) as *mut PanelState;
                        if !state_ptr.is_null() {
                            (*state_ptr).update_status(&current_status);
                        }
                    }
                    menu_needs_update = true;
                }
                ControlEvent::VolumeChanged(v) => {
                    current_volume = v;
                    unsafe {
                        let state_ptr = GetWindowLongPtrW(panel_hwnd, -21) as *mut PanelState;
                        if !state_ptr.is_null() {
                            (*state_ptr).update_volume(current_volume);
                        }
                    }
                    menu_needs_update = true;
                }
                ControlEvent::Scanning(scanning) => {
                    unsafe {
                        let state_ptr = GetWindowLongPtrW(panel_hwnd, -21) as *mut PanelState;
                        if !state_ptr.is_null() {
                            (*state_ptr).update_scanning(scanning);
                        }
                    }
                }
            }
        }

        if menu_needs_update {
            if let Ok(new_map) = build_tray_menu(&current_status, &current_devices, current_volume) {
                tray.set_menu(Some(Box::new(new_map.menu.clone())));
                menu_map = new_map;
            }
        }

        if quit {
            break;
        }

        std::thread::sleep(Duration::from_millis(30));
    }

    unsafe {
        UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID);
        PostQuitMessage(0);
    }
    let _ = control_handle.join();
    std::process::exit(0);
}

/// 32x32 teal icon: a filled disc when active, a hollow ring when stopped.
fn make_icon(filled: bool) -> Icon {
    let size: u32 = 32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let c = (size as f32 - 1.0) / 2.0;
    let r_outer = 14.0_f32;
    let r_inner = 9.0_f32;
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - c;
            let dy = y as f32 - c;
            let d2 = dx * dx + dy * dy;
            let inside = if filled {
                d2 <= r_outer * r_outer
            } else {
                d2 <= r_outer * r_outer && d2 >= r_inner * r_inner
            };
            if inside {
                let idx = ((y * size + x) * 4) as usize;
                rgba[idx] = 0x14;     // R: Modern teal
                rgba[idx + 1] = 0xb8; // G
                rgba[idx + 2] = 0xa6; // B
                rgba[idx + 3] = 0xff; // A
            }
        }
    }
    Icon::from_rgba(rgba, size, size).expect("valid icon")
}
