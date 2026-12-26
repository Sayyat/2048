//! Native system-menu fullscreen command; no permanent game overlay.
#[cfg(windows)]
mod platform {
    use crate::*;
    use bevy::{ecs::system::NonSendMarker, window::RawHandleWrapper};
    use ffi::*;
    use raw_window_handle::RawWindowHandle;
    use std::sync::atomic::{AtomicBool, Ordering};

    // Stable Win32 ABI, limited to our own window and its native system menu.
    // Signatures match the Windows SDK; avoid adding a platform feature set to
    // the renderer's shared Windows bindings for seven small menu functions.
    #[allow(non_snake_case, clippy::upper_case_acronyms)]
    mod ffi {
        use std::ffi::c_void;
        pub type HWND = *mut c_void;
        pub type HMENU = *mut c_void;
        pub type WPARAM = usize;
        pub type LPARAM = isize;
        pub type LRESULT = isize;
        pub type SubclassProc =
            Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM, usize, usize) -> LRESULT>;
        pub const MF_BYCOMMAND: u32 = 0;
        pub const MF_STRING: u32 = 0;
        pub const MF_SEPARATOR: u32 = 0x800;
        pub const MF_CHECKED: u32 = 8;
        pub const MF_UNCHECKED: u32 = 0;
        pub const SC_CLOSE: u32 = 0xf060;
        pub const WM_NCDESTROY: u32 = 0x82;
        pub const WM_SYSCOMMAND: u32 = 0x112;
        #[link(name = "user32")]
        unsafe extern "system" {
            pub fn GetSystemMenu(hwnd: HWND, revert: i32) -> HMENU;
            pub fn InsertMenuW(
                menu: HMENU,
                position: u32,
                flags: u32,
                id: usize,
                label: *const u16,
            ) -> i32;
            pub fn CheckMenuItem(menu: HMENU, id: u32, flags: u32) -> u32;
        }
        #[link(name = "comctl32")]
        unsafe extern "system" {
            pub fn SetWindowSubclass(
                hwnd: HWND,
                callback: SubclassProc,
                id: usize,
                data: usize,
            ) -> i32;
            pub fn RemoveWindowSubclass(hwnd: HWND, callback: SubclassProc, id: usize) -> i32;
            pub fn DefSubclassProc(
                hwnd: HWND,
                message: u32,
                wparam: WPARAM,
                lparam: LPARAM,
            ) -> LRESULT;
        }
    }

    const COMMAND: u32 = 0x1f00; // Custom system commands must be below 0xf000.
    const SUBCLASS: usize = 0x2048;
    static TOGGLE_REQUESTED: AtomicBool = AtomicBool::new(false);

    #[derive(Default)]
    pub(crate) struct Hook {
        attempted: Option<usize>,
        installed: bool,
        checked: Option<bool>,
    }

    unsafe extern "system" fn window_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        if message == WM_SYSCOMMAND && (wparam & 0xfff0) == COMMAND as usize {
            // Never touch ECS/window state reentrantly inside the OS callback.
            TOGGLE_REQUESTED.fetch_xor(true, Ordering::Relaxed);
            return 0;
        }
        // SAFETY: Win32 invoked this callback for our registered live window.
        // Remove only our hook at destruction; all other messages stay native.
        unsafe {
            if message == WM_NCDESTROY {
                RemoveWindowSubclass(hwnd, Some(window_proc), SUBCLASS);
            }
            DefSubclassProc(hwnd, message, wparam, lparam)
        }
    }

    fn install(hwnd: HWND) -> bool {
        let label: Vec<u16> = "&Fullscreen\tF11\0".encode_utf16().collect();
        // SAFETY: update runs on the window's owning main thread, and obtains
        // this live HWND from Bevy's retained RawHandleWrapper. The OS owns the
        // system menu and copies the label; neither is retained as Rust data.
        unsafe {
            let menu = GetSystemMenu(hwnd, 0);
            if menu.is_null() || SetWindowSubclass(hwnd, Some(window_proc), SUBCLASS, 0) == 0 {
                return false;
            }
            if InsertMenuW(
                menu,
                SC_CLOSE,
                MF_BYCOMMAND | MF_STRING,
                COMMAND as usize,
                label.as_ptr(),
            ) == 0
            {
                RemoveWindowSubclass(hwnd, Some(window_proc), SUBCLASS);
                return false;
            }
            InsertMenuW(
                menu,
                SC_CLOSE,
                MF_BYCOMMAND | MF_SEPARATOR,
                0,
                std::ptr::null(),
            );
            true
        }
    }

    pub(crate) fn update(
        _main_thread: NonSendMarker,
        mut windows: Query<(&RawHandleWrapper, &mut Window), With<bevy::window::PrimaryWindow>>,
        mut state: ResMut<display::WindowState>,
        view: Option<Res<display::ViewMode>>,
        mut hook: Local<Hook>,
    ) {
        let Ok((raw, mut window)) = windows.single_mut() else {
            return;
        };
        let RawWindowHandle::Win32(raw) = raw.get_window_handle() else {
            return;
        };
        let hwnd = raw.hwnd.get() as HWND;
        if hook.attempted != Some(hwnd as usize) {
            hook.attempted = Some(hwnd as usize);
            hook.installed = install(hwnd);
            hook.checked = None;
            if !hook.installed {
                eprintln!("Fullscreen menu unavailable; F11 / Alt+Enter remain available.");
            }
        }
        if TOGGLE_REQUESTED.swap(false, Ordering::Relaxed) {
            let aspect = view.as_ref().map_or(display::Aspect::Wide, |v| v.aspect);
            display::toggle(&mut window, &mut state, aspect);
        }
        let fullscreen = window.mode != bevy::window::WindowMode::Windowed;
        if hook.installed && hook.checked != Some(fullscreen) {
            // SAFETY: the same live HWND and owning thread as installation.
            unsafe {
                CheckMenuItem(
                    GetSystemMenu(hwnd, 0),
                    COMMAND,
                    MF_BYCOMMAND | if fullscreen { MF_CHECKED } else { MF_UNCHECKED },
                );
            }
            hook.checked = Some(fullscreen);
        }
    }
}

#[cfg(windows)]
pub(super) use platform::update;
#[cfg(not(windows))]
pub(super) fn update() {}
