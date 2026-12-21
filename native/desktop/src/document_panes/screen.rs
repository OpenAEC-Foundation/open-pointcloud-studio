use super::layout::Placement;

pub(super) struct Screen {
    pub name: String,
    pub origin: [f32; 2],
    pub size: [f32; 2],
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
