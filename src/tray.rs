//! The icon next to the clock while a game runs.
//!
//! It is also what keeps the process around once the window has closed, so there
//! is always something on screen that says cheesestrap is still here and a way
//! to turn it off.

use std::cell::RefCell;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use windows_sys::core::{w, PCWSTR};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::discord;
use crate::game::Shared;

const WM_TRAY: u32 = WM_APP + 1;

const CMD_PAGE: usize = 1;
const CMD_PRESENCE: usize = 2;
const CMD_OPEN: usize = 3;
const CMD_CLOSE_ROBLOX: usize = 4;
const CMD_QUIT: usize = 5;

struct Tray {
    shared: Arc<Shared>,
    tip: String,
    /// Explorer broadcasts this after a crash, every icon has to be added again.
    taskbar_created: u32,
}

thread_local! {
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
}

/// Shows the icon until roblox is gone or the user quits. Blocks.
pub fn run(shared: Arc<Shared>) {
    // every pointer handed over below outlives the call it goes into, and the
    // window lives and dies on this thread
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: GetModuleHandleW(std::ptr::null()),
            lpszClassName: w!("cheesestrap-tray"),
            ..std::mem::zeroed()
        };
        // fails when a second game is started from the same window, the class is
        // still there then and that is all we need
        RegisterClassW(&class);
        let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        TRAY.set(Some(Tray {
            shared: shared.clone(),
            tip: String::new(),
            taskbar_created,
        }));
        // a normal hidden window, message only ones never hear broadcasts
        let hwnd = CreateWindowExW(
            0,
            class.lpszClassName,
            class.lpszClassName,
            0,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            class.hInstance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            while !shared.done() {
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            return;
        }
        // we run elevated and explorer does not, so these need letting through
        for msg in [WM_TRAY, taskbar_created] {
            ChangeWindowMessageFilterEx(hwnd, msg, MSGFLT_ALLOW, std::ptr::null_mut());
        }
        notify(hwnd, NIM_ADD);
        SetTimer(hwnd, 1, 500, None);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    }
}

fn shared() -> Option<Arc<Shared>> {
    TRAY.with_borrow(|t| t.as_ref().map(|t| t.shared.clone()))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn game_name(shared: &Shared) -> Option<String> {
    let game = shared.playing.lock().unwrap();
    game.as_ref().map(|g| g.name.clone())
}

unsafe fn notify(hwnd: HWND, action: u32) {
    let mut data: NOTIFYICONDATAW = std::mem::zeroed();
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = 1;
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = WM_TRAY;
    // the icon build.rs puts into the exe, winres gives it the id 1
    data.hIcon = LoadIconW(GetModuleHandleW(std::ptr::null()), 1 as PCWSTR);
    let tip = shared()
        .and_then(|s| game_name(&s))
        .map_or("cheesestrap".to_string(), |n| format!("cheesestrap - {n}"));
    // cut on characters, half a surrogate pair would show up as garbage
    let mut len = 0;
    for c in tip.chars() {
        let mut units = [0u16; 2];
        let units = c.encode_utf16(&mut units);
        if len + units.len() >= data.szTip.len() {
            break;
        }
        data.szTip[len..len + units.len()].copy_from_slice(units);
        len += units.len();
    }
    Shell_NotifyIconW(action, &data);
    TRAY.with_borrow_mut(|t| {
        if let Some(t) = t {
            t.tip = tip;
        }
    });
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let taskbar_created = TRAY.with_borrow(|t| t.as_ref().map(|t| t.taskbar_created));
    match msg {
        WM_TIMER => {
            let Some(shared) = shared() else {
                return 0;
            };
            if shared.done() {
                EndMenu();
                DestroyWindow(hwnd);
                return 0;
            }
            let tip = game_name(&shared)
                .map_or("cheesestrap".to_string(), |n| format!("cheesestrap - {n}"));
            let stale = TRAY.with_borrow(|t| t.as_ref().is_some_and(|t| t.tip != tip));
            if stale {
                notify(hwnd, NIM_MODIFY);
            }
            0
        }
        WM_TRAY => {
            match lparam as u32 {
                WM_RBUTTONUP | WM_LBUTTONUP => menu(hwnd),
                _ => {}
            }
            0
        }
        WM_DESTROY => {
            notify(hwnd, NIM_DELETE);
            PostQuitMessage(0);
            0
        }
        m if Some(m) == taskbar_created => {
            notify(hwnd, NIM_ADD);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn menu(hwnd: HWND) {
    let Some(shared) = shared() else {
        return;
    };
    let name = game_name(&shared);
    let m = CreatePopupMenu();
    let add = |flags: u32, id: usize, text: &str| {
        // an ampersand would underline the next letter instead of showing up
        let text = wide(&text.replace('&', "&&"));
        AppendMenuW(m, MF_STRING | flags, id, text.as_ptr());
    };
    let line = || AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());

    add(MF_GRAYED, 0, name.as_deref().unwrap_or("roblox is running"));
    if name.is_some() {
        add(0, CMD_PAGE, "open game page");
    }
    line();
    let tick = if discord::enabled() { MF_CHECKED } else { 0 };
    add(tick, CMD_PRESENCE, "discord presence");
    line();
    add(0, CMD_OPEN, "open cheesestrap");
    add(0, CMD_CLOSE_ROBLOX, "close roblox");
    add(0, CMD_QUIT, "quit cheesestrap");

    let mut at = POINT { x: 0, y: 0 };
    GetCursorPos(&mut at);
    // without the focus the menu would not close on a click elsewhere
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        m,
        TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
        at.x,
        at.y,
        0,
        hwnd,
        std::ptr::null(),
    );
    DestroyMenu(m);

    match cmd as usize {
        CMD_PAGE => {
            let place = shared.playing.lock().unwrap().as_ref().map(|g| g.root_place);
            if let Some(p) = place {
                // through explorer, so the browser does not come up elevated
                let _ = Command::new("explorer")
                    .arg(format!("https://www.roblox.com/games/{p}"))
                    .spawn();
            }
        }
        CMD_PRESENCE => {
            discord::set_enabled(!discord::enabled());
            crate::app::store_presence();
        }
        CMD_OPEN => {
            if let Ok(exe) = std::env::current_exe() {
                let _ = Command::new(exe).spawn();
            }
        }
        CMD_CLOSE_ROBLOX => {
            let _ = Command::new("taskkill")
                .args(["/F", "/PID", &shared.pid.to_string()])
                .creation_flags(crate::roblox::CREATE_NO_WINDOW)
                .spawn();
        }
        CMD_QUIT => shared.quit.store(true, Ordering::Relaxed),
        _ => {}
    }
}
