//! Monitor-relative placement of ordinary Win32 top-level windows.
use super::{layout::Placement, screen::Screen};
use iced::window::raw_window_handle::{RawWindowHandle, WindowHandle};
use std::mem::size_of;
use std::num::NonZeroIsize;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, DISPLAY_DEVICEW,
    DISPLAY_DEVICE_ACTIVE, HDC, HMONITOR, MONITORINFOEXW, MONITOR_DEFAULTTONULL,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, SetWindowPlacement, EDD_GET_DEVICE_INTERFACE_NAME, SW_SHOWMAXIMIZED,
    SW_SHOWMINIMIZED, SW_SHOWNOACTIVATE, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
};

pub(crate) type NativeId = NonZeroIsize;

pub(crate) fn window_id(handle: WindowHandle<'_>) -> Option<NativeId> {
    match handle.as_raw() {
        RawWindowHandle::Win32(window) => Some(window.hwnd),
        _ => None,
    }
}

fn screen(monitor: HMONITOR) -> Option<Screen> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // MONITORINFOEXW starts with MONITORINFO and cbSize selects the extended form.
    if unsafe { GetMonitorInfoW(monitor, &mut info.monitorInfo) } == 0 {
        return None;
    }
    // DISPLAY1 and DISPLAY2 can swap after unplugging a screen. Identify the
    // display by its PnP interface; mirrored displays share one desktop area.
    let mut devices = Vec::new();
    for index in 0.. {
        let mut device = DISPLAY_DEVICEW {
            cb: size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        if unsafe {
            EnumDisplayDevicesW(
                info.szDevice.as_ptr(),
                index,
                &mut device,
                EDD_GET_DEVICE_INTERFACE_NAME,
            )
        } == 0
        {
            break;
        }
        if device.StateFlags & DISPLAY_DEVICE_ACTIVE != 0 {
            let end = device.DeviceID.iter().position(|&c| c == 0)?;
            if end > 0 {
                devices.push(String::from_utf16(&device.DeviceID[..end]).ok()?);
            }
        }
    }
    if devices.is_empty() {
        return None;
    }
    devices.sort();
    let bounds = info.monitorInfo.rcMonitor;
    let work = info.monitorInfo.rcWork;
    // WINDOWPLACEMENT uses workspace coordinates for ordinary top-level
    // windows. An appbar at the top or left shifts the screen origin of the
    // work area, but does not shift rcNormalPosition.
    Some(Screen {
        name: format!("win32:{}", devices.join("|")),
        origin: [bounds.left as f32, bounds.top as f32],
        size: [
            (work.right - work.left) as f32,
            (work.bottom - work.top) as f32,
        ],
    })
}

pub(super) struct Desktop {
    pub screens: Vec<Screen>,
}

impl Desktop {
    pub fn of(_: NativeId) -> Option<Self> {
        unsafe extern "system" fn collect(
            monitor: HMONITOR,
            _: HDC,
            _: *mut RECT,
            data: LPARAM,
        ) -> i32 {
            // EnumDisplayMonitors calls synchronously with the Vec below.
            unsafe { &mut *(data as *mut Vec<HMONITOR>) }.push(monitor);
            1
        }
        let mut handles = Vec::<HMONITOR>::new();
        if unsafe {
            EnumDisplayMonitors(
                null_mut(),
                null(),
                Some(collect),
                (&mut handles as *mut Vec<HMONITOR>) as LPARAM,
            )
        } == 0
        {
            return None;
        }
        let screens = handles.into_iter().filter_map(screen).collect();
        Some(Self { screens })
    }

    pub fn placement(&self, id: NativeId) -> Option<Placement> {
        let window = id.get() as HWND;
        let monitor = screen(unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONULL) })?;
        let screen = self.screens.iter().find(|s| s.name == monitor.name)?;
        let p = current(window)?;
        let normal = p.rcNormalPosition;
        let size = [
            (normal.right - normal.left) as f32,
            (normal.bottom - normal.top) as f32,
        ];
        if size.iter().any(|&v| v < 100.) {
            return None;
        }
        Some(Placement {
            monitor: screen.name.clone(),
            position: [
                normal.left as f32 - screen.origin[0],
                normal.top as f32 - screen.origin[1],
            ],
            size,
            maximized: p.showCmd == SW_SHOWMAXIMIZED as u32
                || (p.showCmd == SW_SHOWMINIMIZED as u32 && p.flags & WPF_RESTORETOMAXIMIZED != 0),
        })
    }
}

fn current(window: HWND) -> Option<WINDOWPLACEMENT> {
    let mut p = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    (unsafe { GetWindowPlacement(window, &mut p) } != 0).then_some(p)
}

pub(super) fn restore(handle: WindowHandle<'_>, target: &Placement) {
    if let Some(id) = window_id(handle) {
        set_frame(id, target);
    }
}

fn set_frame(id: NativeId, target: &Placement) -> bool {
    let window = id.get() as HWND;
    let Some(mut p) = current(window) else {
        return false;
    };
    let [x, y] = target.position.map(|n| n.round() as i32);
    let [w, h] = target.size.map(|n| n.round() as i32);
    p.flags = 0;
    p.rcNormalPosition = RECT {
        left: x,
        top: y,
        right: x.saturating_add(w),
        bottom: y.saturating_add(h),
    };
    p.showCmd = if target.maximized {
        SW_SHOWMAXIMIZED
    } else {
        SW_SHOWNOACTIVATE
    } as u32;
    unsafe { SetWindowPlacement(window, &p) != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WS_OVERLAPPEDWINDOW,
    };

    struct TestWindow(NativeId);
    impl TestWindow {
        fn new() -> Self {
            let hwnd = unsafe {
                CreateWindowExW(
                    0,
                    windows_sys::core::w!("STATIC"),
                    windows_sys::core::w!("Studio pane test"),
                    WS_OVERLAPPEDWINDOW,
                    20,
                    20,
                    320,
                    240,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null(),
                )
            };
            Self(NonZeroIsize::new(hwnd as isize).expect("create a top-level test window"))
        }
    }
    impl Drop for TestWindow {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.0.get() as HWND);
            }
        }
    }

    #[test]
    fn win32_keeps_the_normal_rectangle_when_a_pane_is_maximized() {
        let window = TestWindow::new();
        let target = Placement {
            monitor: String::new(),
            position: [30., 40.],
            size: [400., 300.],
            maximized: true,
        };
        assert!(set_frame(window.0, &target));
        let p = current(window.0.get() as HWND).unwrap();
        assert_eq!(p.showCmd, SW_SHOWMAXIMIZED as u32);
        let r = p.rcNormalPosition;
        assert_eq!(
            [r.left, r.top, r.right - r.left, r.bottom - r.top],
            [30, 40, 400, 300]
        );
    }

    #[test]
    #[ignore = "requires an interactive desktop with an identifiable monitor"]
    fn saved_screen_reopens_a_new_window_on_the_same_display() {
        let first = TestWindow::new();
        let desktop = Desktop::of(first.0).unwrap();
        let original = desktop.placement(first.0).expect("stable monitor ID");
        let monitor = desktop
            .screens
            .iter()
            .find(|s| s.name == original.monitor)
            .unwrap();
        let expected = Placement {
            position: [50., 70.],
            size: [400., 300.],
            maximized: false,
            ..original
        };
        assert!(set_frame(first.0, &monitor.target(&expected)));
        let saved = desktop.placement(first.0).unwrap();
        assert_eq!(saved, expected);
        drop(first);

        let next = TestWindow::new();
        let desktop = Desktop::of(next.0).unwrap();
        let monitor = desktop
            .screens
            .iter()
            .find(|s| s.name == saved.monitor)
            .unwrap();
        assert!(set_frame(next.0, &monitor.target(&saved)));
        assert_eq!(desktop.placement(next.0).unwrap(), saved);
    }
}
