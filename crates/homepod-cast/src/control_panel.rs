//! Modern Win32 Control Panel and Settings window for HomePod Cast.
//!
//! Added for the AI-assisted HomePod Cast changes on 2026-11-21.

use std::ffi::c_void;
use std::sync::mpsc::Sender;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, GetStockObject, SetBkMode, SetTextColor,
    HBRUSH, HDC, HFONT, NULL_BRUSH, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, IsWindow, LoadCursorW,
    LoadIconW, MessageBoxW, PostQuitMessage, RegisterClassW, SendMessageW, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowTextW, ShowWindow, CW_USEDEFAULT, IDC_ARROW, MB_ICONINFORMATION,
    MB_OK, SW_HIDE, SW_RESTORE, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_MINIMIZEBOX,
    WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

use crate::cast::DiscoveredDevice;
use crate::config;
use crate::types::{CastStatus, Cmd};

// --- Control IDs ---
pub const ID_BTN_TOGGLE: usize = 201;
pub const ID_BTN_RESCAN: usize = 202;
pub const ID_COMBO_DEVICES: usize = 203;
pub const ID_SLIDER_VOLUME: usize = 204;
pub const ID_BTN_MUTE: usize = 205;
pub const ID_BTN_VOL_25: usize = 206;
pub const ID_BTN_VOL_50: usize = 207;
pub const ID_BTN_VOL_75: usize = 208;
pub const ID_BTN_VOL_100: usize = 209;
pub const ID_HOTKEY_CTRL: usize = 210;
pub const ID_BTN_SAVE_HOTKEY: usize = 211;
pub const ID_CHK_AUTOSTART: usize = 212;
pub const ID_CHK_MIN_ON_CLOSE: usize = 213;
pub const ID_BTN_FIREWALL: usize = 214;
pub const ID_BTN_COPY_FW_CMD: usize = 215;
pub const ID_BTN_MINIMIZE: usize = 216;
pub const ID_BTN_QUIT: usize = 217;

// --- Win32 constants ---
const GWLP_USERDATA: i32 = -21;
const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_COMMAND: u32 = 0x0111;
const WM_HSCROLL: u32 = 0x0114;
const WM_CTLCOLORSTATIC: u32 = 0x0138;
const WM_CTLCOLORDLG: u32 = 0x0136;
const WM_CTLCOLORBTN: u32 = 0x0135;
const WM_SETFONT: u32 = 0x0030;

const BS_AUTOCHECKBOX: u32 = 0x0000_0003;
const BS_GROUPBOX: u32 = 0x0000_0007;
const CBS_DROPDOWNLIST: u32 = 0x0003;
const CB_ADDSTRING: u32 = 0x0143;
const CB_SETCURSEL: u32 = 0x014E;
const CB_GETCURSEL: u32 = 0x0147;
const CB_RESETCONTENT: u32 = 0x014B;
const CBN_SELCHANGE: u16 = 1;

const BM_GETCHECK: u32 = 0x00F0;
const BM_SETCHECK: u32 = 0x00F1;
const BST_CHECKED: usize = 1;
const BST_UNCHECKED: usize = 0;

// Trackbar
const WM_USER: u32 = 0x0400;
const TBM_GETPOS: u32 = WM_USER;
const TBM_SETPOS: u32 = WM_USER + 5;
const TBM_SETRANGE: u32 = WM_USER + 6;
const TBS_AUTOTICKS: u32 = 0x0001;
const TBS_HORZ: u32 = 0x0000;

// Hotkey
const HKM_SETHOTKEY: u32 = WM_USER + 1;
const HKM_GETHOTKEY: u32 = WM_USER + 2;
const HOTKEYF_SHIFT: u32 = 0x01;
const HOTKEYF_CONTROL: u32 = 0x02;
const HOTKEYF_ALT: u32 = 0x04;

const MOD_ALT: u32 = 0x0001;
const MOD_CONTROL: u32 = 0x0002;
const MOD_SHIFT: u32 = 0x0004;
const MOD_NOREPEAT: u32 = 0x4000;

#[repr(C)]
struct INITCOMMONCONTROLSEX {
    dw_size: u32,
    dw_icc: u32,
}
const ICC_BAR_CLASSES: u32 = 0x0004;
const ICC_HOTKEY_CLASS: u32 = 0x0040;
#[link(name = "comctl32")]
extern "system" {
    fn InitCommonControlsEx(picce: *const INITCOMMONCONTROLSEX) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn make_lparam(low: i32, high: i32) -> LPARAM {
    (((high as u32) << 16) | (low as u32 & 0xffff)) as LPARAM
}

fn mod_to_hotkeyf(mods: u32) -> u32 {
    let mut f = 0;
    if mods & MOD_ALT != 0 {
        f |= HOTKEYF_ALT;
    }
    if mods & MOD_CONTROL != 0 {
        f |= HOTKEYF_CONTROL;
    }
    if mods & MOD_SHIFT != 0 {
        f |= HOTKEYF_SHIFT;
    }
    f
}

fn hotkeyf_to_mod(f: u32) -> u32 {
    let mut m = MOD_NOREPEAT;
    if f & HOTKEYF_ALT != 0 {
        m |= MOD_ALT;
    }
    if f & HOTKEYF_CONTROL != 0 {
        m |= MOD_CONTROL;
    }
    if f & HOTKEYF_SHIFT != 0 {
        m |= MOD_SHIFT;
    }
    m
}

pub struct PanelState {
    pub hwnd: HWND,
    pub cmd_tx: Sender<Cmd>,
    pub hk_tx: Sender<(u32, u32)>,

    // Controls
    pub status_label: HWND,
    pub status_sublabel: HWND,
    pub btn_toggle: HWND,

    pub combo_devices: HWND,
    pub btn_rescan: HWND,
    pub device_note: HWND,

    pub trackbar: HWND,
    pub vol_label: HWND,
    pub btn_mute: HWND,

    pub hotkey_ctrl: HWND,
    pub chk_autostart: HWND,
    pub chk_min_on_close: HWND,

    // GDI resources
    pub bg_brush: HBRUSH,
    pub card_brush: HBRUSH,
    pub font_main: HFONT,
    pub font_bold: HFONT,
    pub font_title: HFONT,

    // Runtime state cache
    pub devices: Vec<DiscoveredDevice>,
    pub selected_idx: usize,
    pub is_streaming: bool,
    pub is_scanning: bool,
    pub volume: f32,
    pub prev_non_zero_vol: f32,
}

impl PanelState {
    pub fn update_status(&mut self, status: &CastStatus) {
        unsafe {
            match status {
                CastStatus::Streaming(idx, name) => {
                    self.is_streaming = true;
                    self.selected_idx = *idx;
                    let text = wide(&format!("🟢 正在串流音频至: {name}"));
                    SetWindowTextW(self.status_label, text.as_ptr());
                    let sub = wide("ALAC 44.1 kHz • 双声道低延迟无损串流");
                    SetWindowTextW(self.status_sublabel, sub.as_ptr());
                    let btn_text = wide("■ 停止串流 (Stop)");
                    SetWindowTextW(self.btn_toggle, btn_text.as_ptr());

                    // Sync combo box selection
                    SendMessageW(self.combo_devices, CB_SETCURSEL, *idx as WPARAM, 0);
                    self.update_device_note();
                }
                CastStatus::Connecting(name) => {
                    self.is_streaming = false;
                    let text = wide(&format!("🟡 正在连接至: {name}..."));
                    SetWindowTextW(self.status_label, text.as_ptr());
                    let sub = wide("正在建立 AirPlay 2 加密通道与音频会话...");
                    SetWindowTextW(self.status_sublabel, sub.as_ptr());
                    let btn_text = wide("连接中... (Connecting)");
                    SetWindowTextW(self.btn_toggle, btn_text.as_ptr());
                }
                CastStatus::Stopped => {
                    self.is_streaming = false;
                    let text = wide("⚪ 待机中 (未连接设备)");
                    SetWindowTextW(self.status_label, text.as_ptr());
                    let sub = wide("请选择下方音箱设备，并点击「开始串流」");
                    SetWindowTextW(self.status_sublabel, sub.as_ptr());
                    let btn_text = wide("▶ 开始串流 (Start)");
                    SetWindowTextW(self.btn_toggle, btn_text.as_ptr());
                }
                CastStatus::Error(err) => {
                    self.is_streaming = false;
                    let text = wide("🔴 连接失败 / 发生错误");
                    SetWindowTextW(self.status_label, text.as_ptr());
                    let sub = wide(err);
                    SetWindowTextW(self.status_sublabel, sub.as_ptr());
                    let btn_text = wide("▶ 开始串流 (Start)");
                    SetWindowTextW(self.btn_toggle, btn_text.as_ptr());
                }
            }
        }
    }

    pub fn update_devices(&mut self, devs: Vec<DiscoveredDevice>) {
        self.devices = devs;
        unsafe {
            SendMessageW(self.combo_devices, CB_RESETCONTENT, 0, 0);
            if self.devices.is_empty() {
                let none = wide("未发现 AirPlay 音箱 (点击右侧重新搜索)");
                SendMessageW(self.combo_devices, CB_ADDSTRING, 0, none.as_ptr() as LPARAM);
                SendMessageW(self.combo_devices, CB_SETCURSEL, 0, 0);
            } else {
                let preferred = config::load_last_device();
                let mut sel_idx = 0;
                for (i, d) in self.devices.iter().enumerate() {
                    let display_str = format!(
                        "🔊 {}  ({} • {})",
                        d.name,
                        d.friendly_model,
                        if d.ip.is_empty() { "局域网" } else { &d.ip }
                    );
                    let wstr = wide(&display_str);
                    SendMessageW(self.combo_devices, CB_ADDSTRING, 0, wstr.as_ptr() as LPARAM);
                    if let Some(pref) = &preferred {
                        if pref == &d.name {
                            sel_idx = i;
                        }
                    }
                }
                self.selected_idx = sel_idx;
                SendMessageW(self.combo_devices, CB_SETCURSEL, sel_idx as WPARAM, 0);
            }
            self.update_device_note();
        }
    }

    pub fn update_device_note(&self) {
        unsafe {
            if self.devices.is_empty() {
                let note = wide("提示: 确保 PC 与 HomePod 处于同一 Wi-Fi/局域网，且已放行防火墙。");
                SetWindowTextW(self.device_note, note.as_ptr());
            } else if let Some(d) = self.devices.get(self.selected_idx) {
                let note_str = format!(
                    "选中设备: {} | 原始型号: {} | IP 地址: {}",
                    d.friendly_model, d.model, d.ip
                );
                let note = wide(&note_str);
                SetWindowTextW(self.device_note, note.as_ptr());
            }
        }
    }

    pub fn update_scanning(&mut self, scanning: bool) {
        self.is_scanning = scanning;
        unsafe {
            let text = if scanning {
                wide("搜索中...")
            } else {
                wide("🔄 重新搜索")
            };
            SetWindowTextW(self.btn_rescan, text.as_ptr());
        }
    }

    pub fn update_volume(&mut self, vol: f32) {
        self.volume = vol.clamp(0.0, 1.0);
        if self.volume > 0.01 {
            self.prev_non_zero_vol = self.volume;
        }
        let pos = (self.volume * 100.0).round() as i32;
        unsafe {
            SendMessageW(self.trackbar, TBM_SETPOS, 1, pos as LPARAM);
            let pct_text = wide(&format!("{pos}%"));
            SetWindowTextW(self.vol_label, pct_text.as_ptr());

            let mute_text = if pos == 0 {
                wide("🔊 恢复")
            } else {
                wide("🔇 静音")
            };
            SetWindowTextW(self.btn_mute, mute_text.as_ptr());
        }
    }
}

pub fn create_panel(
    cmd_tx: Sender<Cmd>,
    hk_tx: Sender<(u32, u32)>,
    initial_volume: f32,
    initial_mods: u32,
    initial_vk: u32,
) -> HWND {
    unsafe {
        let hinstance = GetModuleHandleW(std::ptr::null());

        let icc = INITCOMMONCONTROLSEX {
            dw_size: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dw_icc: ICC_BAR_CLASSES | ICC_HOTKEY_CLASS,
        };
        InitCommonControlsEx(&icc);

        let class_name = wide("HomePodCastControlPanel");
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(panel_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: LoadIconW(hinstance, 1 as *const u16),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: CreateSolidBrush(0x00201c1c), // Dark theme bg
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        RegisterClassW(&wc);

        let title = wide("HomePod Cast — 音频串流控制中心");
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            520,
            670,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );

        if hwnd.is_null() {
            return std::ptr::null_mut();
        }

        // Enable Windows 10/11 Dark Titlebar & Frame
        let dark: i32 = 1;
        DwmSetWindowAttribute(hwnd, 20, &dark as *const _ as *const c_void, 4);
        DwmSetWindowAttribute(hwnd, 19, &dark as *const _ as *const c_void, 4);

        // Modern fonts
        let font_main = CreateFontW(
            -15, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 2, 0,
            wide("Microsoft YaHei UI").as_ptr(),
        );
        let font_bold = CreateFontW(
            -15, 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 2, 0,
            wide("Microsoft YaHei UI").as_ptr(),
        );
        let font_title = CreateFontW(
            -18, 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 2, 0,
            wide("Microsoft YaHei UI").as_ptr(),
        );

        let child = |cls: &[u16], txt: &[u16], s: u32, x, y, w, h, id: usize| -> HWND {
            CreateWindowExW(
                0,
                cls.as_ptr(),
                txt.as_ptr(),
                WS_CHILD | WS_VISIBLE | s,
                x,
                y,
                w,
                h,
                hwnd,
                id as *mut c_void,
                hinstance,
                std::ptr::null(),
            )
        };

        let static_cls = wide("STATIC");
        let btn_cls = wide("BUTTON");
        let combo_cls = wide("COMBOBOX");
        let trackbar_cls = wide("msctls_trackbar32");
        let hotkey_cls = wide("msctls_hotkey32");

        // --- 1. Status Section ---
        let grp_status = child(&btn_cls, &wide("当前串流状态 (Stream Status)"), BS_GROUPBOX, 14, 8, 476, 92, 0);
        let status_label = child(&static_cls, &wide("⚪ 待机中 (未连接设备)"), 0, 28, 30, 310, 26, 0);
        let status_sublabel = child(&static_cls, &wide("请选择下方音箱设备，并点击「开始串流」"), 0, 28, 60, 310, 20, 0);
        let btn_toggle = child(&btn_cls, &wide("▶ 开始串流 (Start)"), WS_TABSTOP, 348, 30, 130, 50, ID_BTN_TOGGLE);

        // --- 2. Devices Section ---
        let grp_dev = child(&btn_cls, &wide("AirPlay 音箱设备 (Devices)"), BS_GROUPBOX, 14, 108, 476, 96, 0);
        let combo_devices = child(&combo_cls, &wide(""), WS_TABSTOP | CBS_DROPDOWNLIST | WS_BORDER, 28, 132, 330, 220, ID_COMBO_DEVICES);
        let btn_rescan = child(&btn_cls, &wide("🔄 重新搜索"), WS_TABSTOP, 368, 131, 110, 30, ID_BTN_RESCAN);
        let device_note = child(&static_cls, &wide("正在搜索局域网中的 AirPlay 2 设备..."), 0, 28, 168, 450, 22, 0);

        // --- 3. Volume Section ---
        let grp_vol = child(&btn_cls, &wide("音量调节 (Volume Control)"), BS_GROUPBOX, 14, 212, 476, 106, 0);
        let trackbar = child(&trackbar_cls, &wide(""), WS_TABSTOP | TBS_AUTOTICKS | TBS_HORZ, 26, 236, 332, 32, ID_SLIDER_VOLUME);
        let vol_label = child(&static_cls, &wide("25%"), 0, 368, 236, 110, 28, 0);

        let btn_mute = child(&btn_cls, &wide("🔇 静音"), WS_TABSTOP, 28, 274, 70, 28, ID_BTN_MUTE);
        let btn_v25 = child(&btn_cls, &wide("25%"), WS_TABSTOP, 106, 274, 56, 28, ID_BTN_VOL_25);
        let btn_v50 = child(&btn_cls, &wide("50%"), WS_TABSTOP, 170, 274, 56, 28, ID_BTN_VOL_50);
        let btn_v75 = child(&btn_cls, &wide("75%"), WS_TABSTOP, 234, 274, 56, 28, ID_BTN_VOL_75);
        let btn_v100 = child(&btn_cls, &wide("100%"), WS_TABSTOP, 298, 274, 56, 28, ID_BTN_VOL_100);
        let vol_note = child(&static_cls, &wide("默认 25% 安全音量，实时生效"), 0, 364, 278, 116, 20, 0);

        // --- 4. Hotkey Section ---
        let grp_hk = child(&btn_cls, &wide("全局快捷开关键 (Global Hotkey)"), BS_GROUPBOX, 14, 326, 476, 90, 0);
        let hotkey_ctrl = child(&hotkey_cls, &wide(""), WS_TABSTOP | WS_BORDER, 28, 350, 220, 26, ID_HOTKEY_CTRL);
        let btn_save_hk = child(&btn_cls, &wide("保存快捷键"), WS_TABSTOP, 258, 349, 100, 28, ID_BTN_SAVE_HOTKEY);
        let hk_tip = child(&static_cls, &wide("在任意全屏游戏或程序中按下即可一键静音/切换串流 (默认: Ctrl+Alt+H)"), 0, 28, 384, 450, 20, 0);

        // --- 5. Preferences Section ---
        let grp_pref = child(&btn_cls, &wide("系统设置与网络工具 (Preferences)"), BS_GROUPBOX, 14, 424, 476, 114, 0);
        let chk_autostart = child(&btn_cls, &wide("开机自动启动 (并在托盘静默运行)"), BS_AUTOCHECKBOX | WS_TABSTOP, 28, 448, 440, 22, ID_CHK_AUTOSTART);
        let chk_min_on_close = child(&btn_cls, &wide("关闭窗口时最小化到系统托盘 (推荐保持开启)"), BS_AUTOCHECKBOX | WS_TABSTOP, 28, 474, 440, 22, ID_CHK_MIN_ON_CLOSE);
        let btn_fw = child(&btn_cls, &wide("🛡️ 一键放行 Windows 防火墙"), WS_TABSTOP, 28, 502, 210, 28, ID_BTN_FIREWALL);
        let btn_copy_fw = child(&btn_cls, &wide("📋 复制防火墙放行命令"), WS_TABSTOP, 248, 502, 210, 28, ID_BTN_COPY_FW_CMD);

        // --- 6. Footer ---
        let ver_label = child(&static_cls, &wide("HomePod Cast v0.2.0 • AirPlay 2 Sender"), 0, 16, 558, 260, 20, 0);
        let btn_min = child(&btn_cls, &wide("最小化到托盘"), WS_TABSTOP, 260, 552, 110, 32, ID_BTN_MINIMIZE);
        let btn_quit = child(&btn_cls, &wide("退出程序"), WS_TABSTOP, 380, 552, 110, 32, ID_BTN_QUIT);

        // Set modern fonts on all child controls
        let apply_font = |ctrl: HWND, f: HFONT| {
            SendMessageW(ctrl, WM_SETFONT, f as WPARAM, 1);
        };

        apply_font(status_label, font_title);
        apply_font(status_sublabel, font_main);
        apply_font(btn_toggle, font_bold);

        apply_font(grp_status, font_bold);
        apply_font(grp_dev, font_bold);
        apply_font(grp_vol, font_bold);
        apply_font(grp_hk, font_bold);
        apply_font(grp_pref, font_bold);

        apply_font(combo_devices, font_main);
        apply_font(btn_rescan, font_main);
        apply_font(device_note, font_main);

        apply_font(vol_label, font_title);
        apply_font(btn_mute, font_main);
        apply_font(btn_v25, font_main);
        apply_font(btn_v50, font_main);
        apply_font(btn_v75, font_main);
        apply_font(btn_v100, font_main);
        apply_font(vol_note, font_main);

        apply_font(btn_save_hk, font_main);
        apply_font(hk_tip, font_main);

        apply_font(chk_autostart, font_main);
        apply_font(chk_min_on_close, font_main);
        apply_font(btn_fw, font_main);
        apply_font(btn_copy_fw, font_main);

        apply_font(ver_label, font_main);
        apply_font(btn_min, font_main);
        apply_font(btn_quit, font_main);

        // Initialise slider
        SendMessageW(trackbar, TBM_SETRANGE, 1, make_lparam(0, 100));
        let pos = (initial_volume.clamp(0.0, 1.0) * 100.0).round() as i32;
        SendMessageW(trackbar, TBM_SETPOS, 1, pos as LPARAM);
        let pct_text = wide(&format!("{pos}%"));
        SetWindowTextW(vol_label, pct_text.as_ptr());

        // Initialise hotkey box
        let hk_word = (initial_vk & 0xff) | (mod_to_hotkeyf(initial_mods) << 8);
        SendMessageW(hotkey_ctrl, HKM_SETHOTKEY, hk_word as WPARAM, 0);

        // Initialise checkboxes
        let is_autostart = config::is_autostart_enabled();
        SendMessageW(
            chk_autostart,
            BM_SETCHECK,
            if is_autostart { BST_CHECKED } else { BST_UNCHECKED },
            0,
        );

        let min_on_close = config::load_minimize_on_close();
        SendMessageW(
            chk_min_on_close,
            BM_SETCHECK,
            if min_on_close { BST_CHECKED } else { BST_UNCHECKED },
            0,
        );

        let bg_brush = CreateSolidBrush(0x00201c1c);
        let card_brush = CreateSolidBrush(0x00282424);

        let state = Box::new(PanelState {
            hwnd,
            cmd_tx,
            hk_tx,
            status_label,
            status_sublabel,
            btn_toggle,
            combo_devices,
            btn_rescan,
            device_note,
            trackbar,
            vol_label,
            btn_mute,
            hotkey_ctrl,
            chk_autostart,
            chk_min_on_close,
            bg_brush,
            card_brush,
            font_main,
            font_bold,
            font_title,
            devices: Vec::new(),
            selected_idx: 0,
            is_streaming: false,
            is_scanning: false,
            volume: initial_volume,
            prev_non_zero_vol: if initial_volume > 0.01 { initial_volume } else { 0.25 },
        });

        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
        hwnd
    }
}

pub unsafe fn show_panel(hwnd: HWND) {
    if !hwnd.is_null() && IsWindow(hwnd) != 0 {
        ShowWindow(hwnd, SW_RESTORE);
        SetForegroundWindow(hwnd);
    }
}

pub unsafe fn hide_panel(hwnd: HWND) {
    if !hwnd.is_null() && IsWindow(hwnd) != 0 {
        ShowWindow(hwnd, SW_HIDE);
    }
}

unsafe extern "system" fn panel_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PanelState;

    match msg {
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            SetTextColor(hdc, 0x00f0f0f0); // Crisp light text
            SetBkMode(hdc, TRANSPARENT as i32);
            if !state_ptr.is_null() {
                (*state_ptr).bg_brush as LRESULT
            } else {
                GetStockObject(NULL_BRUSH as i32) as LRESULT
            }
        }
        WM_CTLCOLORBTN | WM_CTLCOLORDLG => {
            let hdc = wparam as HDC;
            SetTextColor(hdc, 0x00f0f0f0);
            SetBkMode(hdc, TRANSPARENT as i32);
            if !state_ptr.is_null() {
                (*state_ptr).bg_brush as LRESULT
            } else {
                GetStockObject(NULL_BRUSH as i32) as LRESULT
            }
        }
        WM_HSCROLL if !state_ptr.is_null() => {
            let s = &mut *state_ptr;
            let pos = SendMessageW(s.trackbar, TBM_GETPOS, 0, 0) as i32;
            let v = (pos as f32 / 100.0).clamp(0.0, 1.0);
            s.volume = v;
            if v > 0.01 {
                s.prev_non_zero_vol = v;
            }
            let _ = s.cmd_tx.send(Cmd::SetVolume(v));

            let pct_text = wide(&format!("{pos}%"));
            SetWindowTextW(s.vol_label, pct_text.as_ptr());

            let mute_text = if pos == 0 {
                wide("🔊 恢复")
            } else {
                wide("🔇 静音")
            };
            SetWindowTextW(s.btn_mute, mute_text.as_ptr());
            0
        }
        WM_COMMAND if !state_ptr.is_null() => {
            let s = &mut *state_ptr;
            let id = (wparam & 0xffff) as usize;
            let notif = ((wparam >> 16) & 0xffff) as u16;

            match id {
                ID_BTN_TOGGLE => {
                    if s.is_streaming {
                        let _ = s.cmd_tx.send(Cmd::Stop);
                    } else if !s.devices.is_empty() {
                        let _ = s.cmd_tx.send(Cmd::Start(s.selected_idx));
                    } else {
                        let _ = s.cmd_tx.send(Cmd::Rescan);
                    }
                }
                ID_BTN_RESCAN => {
                    let _ = s.cmd_tx.send(Cmd::Rescan);
                }
                ID_COMBO_DEVICES if notif == CBN_SELCHANGE => {
                    let sel = SendMessageW(s.combo_devices, CB_GETCURSEL, 0, 0) as i32;
                    if sel >= 0 && (sel as usize) < s.devices.len() {
                        s.selected_idx = sel as usize;
                        s.update_device_note();
                        if let Some(d) = s.devices.get(s.selected_idx) {
                            config::save_last_device(&d.name);
                        }
                    }
                }
                ID_BTN_MUTE => {
                    if s.volume > 0.01 {
                        s.prev_non_zero_vol = s.volume;
                        let _ = s.cmd_tx.send(Cmd::SetVolume(0.0));
                        s.update_volume(0.0);
                    } else {
                        let resume_vol = if s.prev_non_zero_vol > 0.05 {
                            s.prev_non_zero_vol
                        } else {
                            0.25
                        };
                        let _ = s.cmd_tx.send(Cmd::SetVolume(resume_vol));
                        s.update_volume(resume_vol);
                    }
                }
                ID_BTN_VOL_25 => {
                    let _ = s.cmd_tx.send(Cmd::SetVolume(0.25));
                    s.update_volume(0.25);
                }
                ID_BTN_VOL_50 => {
                    let _ = s.cmd_tx.send(Cmd::SetVolume(0.50));
                    s.update_volume(0.50);
                }
                ID_BTN_VOL_75 => {
                    let _ = s.cmd_tx.send(Cmd::SetVolume(0.75));
                    s.update_volume(0.75);
                }
                ID_BTN_VOL_100 => {
                    let _ = s.cmd_tx.send(Cmd::SetVolume(1.00));
                    s.update_volume(1.00);
                }
                ID_BTN_SAVE_HOTKEY => {
                    let hk = SendMessageW(s.hotkey_ctrl, HKM_GETHOTKEY, 0, 0) as u32;
                    let vk = hk & 0xff;
                    let flags = (hk >> 8) & 0xff;
                    if vk != 0 {
                        let mods = hotkeyf_to_mod(flags);
                        let _ = s.hk_tx.send((mods, vk));
                        config::save_hotkey(mods, vk);
                        MessageBoxW(
                            hwnd,
                            wide("全局快捷键已保存并成功生效！\n按下该快捷键即可随时切换 HomePod 串流。").as_ptr(),
                            wide("快捷键设置成功").as_ptr(),
                            MB_OK | MB_ICONINFORMATION,
                        );
                    }
                }
                ID_CHK_AUTOSTART => {
                    let checked = SendMessageW(s.chk_autostart, BM_GETCHECK, 0, 0) == BST_CHECKED as isize;
                    config::set_autostart(checked);
                }
                ID_CHK_MIN_ON_CLOSE => {
                    let checked = SendMessageW(s.chk_min_on_close, BM_GETCHECK, 0, 0) == BST_CHECKED as isize;
                    config::save_minimize_on_close(checked);
                }
                ID_BTN_FIREWALL => {
                    if config::apply_firewall_rule() {
                        MessageBoxW(
                            hwnd,
                            wide("已尝试通过系统管理员权限配置防火墙放行规则！\n如果弹出 UAC 授权窗口，请选择「是」。").as_ptr(),
                            wide("防火墙配置提示").as_ptr(),
                            MB_OK | MB_ICONINFORMATION,
                        );
                    } else {
                        MessageBoxW(
                            hwnd,
                            wide("无法自动调用管理员权限放行防火墙，请点击「复制命令」并在管理员 PowerShell 中运行。").as_ptr(),
                            wide("提示").as_ptr(),
                            MB_OK | MB_ICONINFORMATION,
                        );
                    }
                }
                ID_BTN_COPY_FW_CMD => {
                    let cmd = config::get_firewall_command();
                    if config::copy_to_clipboard(&cmd) {
                        MessageBoxW(
                            hwnd,
                            wide("防火墙放行命令已复制到剪贴板！\n请右键开始菜单以管理员身份打开 PowerShell 粘贴运行即可。").as_ptr(),
                            wide("已复制到剪贴板").as_ptr(),
                            MB_OK | MB_ICONINFORMATION,
                        );
                    }
                }
                ID_BTN_MINIMIZE => {
                    ShowWindow(hwnd, SW_HIDE);
                }
                ID_BTN_QUIT => {
                    let _ = s.cmd_tx.send(Cmd::Quit);
                    DestroyWindow(hwnd);
                }
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            if !state_ptr.is_null() {
                let s = &*state_ptr;
                let min_on_close = SendMessageW(s.chk_min_on_close, BM_GETCHECK, 0, 0) == BST_CHECKED as isize;
                if min_on_close {
                    ShowWindow(hwnd, SW_HIDE);
                    return 0;
                } else {
                    let _ = s.cmd_tx.send(Cmd::Quit);
                }
            }
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            if !state_ptr.is_null() {
                let s = Box::from_raw(state_ptr);
                DeleteObject(s.bg_brush as _);
                DeleteObject(s.card_brush as _);
                DeleteObject(s.font_main as _);
                DeleteObject(s.font_bold as _);
                DeleteObject(s.font_title as _);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
