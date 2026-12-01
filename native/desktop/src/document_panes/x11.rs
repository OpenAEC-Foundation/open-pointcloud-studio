//! Window geometry in physical pixels relative to an active RandR monitor.
use super::layout::Placement;
use iced::window::raw_window_handle::{RawWindowHandle, WindowHandle};
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};
use x11rb::rust_connection::RustConnection;

pub(crate) fn xid(handle: WindowHandle<'_>) -> Option<u32> {
    match handle.as_raw() {
        RawWindowHandle::Xlib(h) => u32::try_from(h.window).ok(),
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        _ => None,
    }
}

/// EWMH defines a zero user timestamp on a new window as a request to
/// map it without taking focus. Set it before showing a background pane.
pub(super) fn open_in_background(handle: WindowHandle<'_>) -> Option<()> {
    use x11rb::protocol::xproto::PropMode;
    use x11rb::wrapper::ConnectionExt as _;
    let window = xid(handle)?;
    let (connection, _) = x11rb::connect(None).ok()?;
    let time = connection
        .intern_atom(false, b"_NET_WM_USER_TIME")
        .ok()?
        .reply()
        .ok()?
        .atom;
    let request = connection
        .change_property32(PropMode::REPLACE, window, time, AtomEnum::CARDINAL, &[0])
        .ok()?;
    request.check().ok()
}

pub(super) struct Screen {
    pub name: String,
    origin: [f32; 2],
    size: [f32; 2],
}

impl Screen {
    // When the monitor moves or shrinks, keep the restored window within it.
    pub fn target(&self, saved: &Placement) -> Placement {
        let size = std::array::from_fn(|i| saved.size[i].min(self.size[i]));
        let position = std::array::from_fn(|i| {
            self.origin[i] + saved.position[i].clamp(0., self.size[i] - size[i])
        });
        Placement {
            position,
            size,
            ..saved.clone()
        }
    }
}

pub(super) struct Desktop {
    connection: RustConnection,
    root: u32,
    pub screens: Vec<Screen>,
}

impl Desktop {
    pub fn of(window: u32) -> Option<Self> {
        let (connection, _) = x11rb::connect(None).ok()?;
        let root = connection.get_geometry(window).ok()?.reply().ok()?.root;
        let monitors = connection
            .randr_get_monitors(root, true)
            .ok()?
            .reply()
            .ok()?
            .monitors;
        let edid = atom(&connection, b"EDID");
        let mut screens = Vec::new();
        for monitor in monitors {
            let name = connection
                .get_atom_name(monitor.name)
                .ok()?
                .reply()
                .ok()?
                .name;
            let mut name = format!("x11:{}", String::from_utf8(name).ok()?);
            // The output name distinguishes identical monitors. If a different
            // physical display replaces one on the same connector, its EDID changes.
            if let Some(edid) = edid {
                for output in monitor.outputs {
                    let data = connection
                        .randr_get_output_property(
                            output,
                            edid,
                            AtomEnum::ANY,
                            0,
                            256,
                            false,
                            false,
                        )
                        .ok()?
                        .reply()
                        .ok()?
                        .data;
                    if !data.is_empty() {
                        use std::fmt::Write as _;
                        name.push('/');
                        for byte in data {
                            write!(name, "{byte:02x}").ok()?;
                        }
                    }
                }
            }
            if monitor.width > 0 && monitor.height > 0 {
                screens.push(Screen {
                    name,
                    origin: [monitor.x as f32, monitor.y as f32],
                    size: [monitor.width as f32, monitor.height as f32],
                });
            }
        }
        Some(Self {
            connection,
            root,
            screens,
        })
    }

    pub fn placement(&self, window: u32) -> Option<Placement> {
        let geometry = self.connection.get_geometry(window).ok()?.reply().ok()?;
        let coords = self
            .connection
            .translate_coordinates(window, self.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        let client = [coords.dst_x as f32, coords.dst_y as f32];
        let size = [geometry.width as f32, geometry.height as f32];
        if size.iter().any(|v| *v < 100.) {
            return None;
        }
        let overlap = |s: &Screen| {
            (0..2)
                .map(|i| {
                    ((client[i] + size[i]).min(s.origin[i] + s.size[i])
                        - client[i].max(s.origin[i]))
                    .max(0.) as u32
                })
                .product::<u32>()
        };
        let screen = self.screens.iter().max_by_key(|s| overlap(s))?;
        if overlap(screen) == 0 {
            return None;
        }
        let frame = self.property(window, b"_NET_FRAME_EXTENTS", AtomEnum::CARDINAL);
        let position = [
            client[0] - frame.first().copied().unwrap_or(0) as f32 - screen.origin[0],
            client[1] - frame.get(2).copied().unwrap_or(0) as f32 - screen.origin[1],
        ];
        let state = self.property(window, b"_NET_WM_STATE", AtomEnum::ATOM);
        let maximized = !state.is_empty()
            && [
                b"_NET_WM_STATE_MAXIMIZED_VERT".as_slice(),
                b"_NET_WM_STATE_MAXIMIZED_HORZ",
            ]
            .iter()
            .all(|name| atom(&self.connection, name).is_some_and(|id| state.contains(&id)));
        Some(Placement {
            monitor: screen.name.clone(),
            position,
            size,
            maximized,
        })
    }

    fn property(&self, window: u32, name: &[u8], kind: AtomEnum) -> Vec<u32> {
        let read = || {
            let id = atom(&self.connection, name)?;
            let reply = self
                .connection
                .get_property(false, window, id, kind, 0, 64)
                .ok()?
                .reply()
                .ok()?;
            let values = reply.value32()?.collect();
            Some(values)
        };
        read().unwrap_or_default()
    }
}

fn atom(connection: &RustConnection, name: &[u8]) -> Option<u32> {
    let id = connection.intern_atom(true, name).ok()?.reply().ok()?.atom;
    (id != 0).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reconfigured_monitor_keeps_the_window_visible() {
        let saved = Placement {
            monitor: "x11:DP-1".into(),
            position: [120., 50.],
            size: [720., 530.],
            maximized: false,
        };
        let mut screen = Screen {
            name: saved.monitor.clone(),
            origin: [1280., 0.],
            size: [1280., 800.],
        };
        assert_eq!(screen.target(&saved).position, [1400., 50.]);
        screen.origin = [-800., 40.];
        screen.size = [800., 500.];
        let target = screen.target(&saved);
        assert_eq!(target.position, [-720., 40.]);
        assert_eq!(target.size, [720., 500.]);
    }
}
