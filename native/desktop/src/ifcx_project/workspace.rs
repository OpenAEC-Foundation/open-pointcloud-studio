//! The window layout of a project: which tabs are open, how the window is
//! split between them and where each of them looks. The file names a scan by
//! its node and never by a path on this computer, so that the layout holds
//! wherever the project is opened. Where a window of its own stood on the
//! screens of one computer is left out: its tabs come back in the main
//! window.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::document_panes::layout::{Node, Window, Workspace};
use crate::document_panes::store::{Camera, Look, State, Walking};
use crate::view_tabs::TabId;

const MODEL: &str = "model";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceData {
    windows: Vec<WindowData>,
    active_pane: u64,
    /// The scans of which a photo or a station is open.
    scans: Vec<String>,
    looks: Vec<LookData>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct WindowData {
    id: u64,
    root: Node,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum LookKind {
    Scene,
    Photo,
    Station,
    Drawing,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CameraData {
    yaw: f32,
    pitch: f32,
    zoom: f32,
    pan_px: [f32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reference_size_px: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    orbit_point: Option<[f64; 3]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WalkData {
    eye: [f64; 3],
    yaw: f32,
    pitch: f32,
    field_of_view: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct LayerData {
    name: String,
    visible: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct LookData {
    document: String,
    kind: LookKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    camera: Option<CameraData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    walk: Option<WalkData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    photo: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    station: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pinned: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    zoom: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    blend: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    centre: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scale: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    layers: Option<Vec<LayerData>>,
}

impl WalkData {
    fn of(walk: &Walking) -> Self {
        Self {
            eye: walk.eye,
            yaw: walk.yaw,
            pitch: walk.pitch,
            field_of_view: walk.field_of_view,
        }
    }

    fn walking(&self) -> Walking {
        Walking {
            eye: self.eye,
            yaw: self.yaw,
            pitch: self.pitch,
            field_of_view: self.field_of_view,
        }
    }
}

impl LookData {
    fn of(document: String, look: &Look) -> Self {
        let mut data = Self {
            document,
            kind: LookKind::Scene,
            camera: None,
            walk: None,
            photo: None,
            station: None,
            pinned: None,
            zoom: None,
            blend: None,
            centre: None,
            scale: None,
            layers: None,
        };
        match look {
            Look::Scene { camera } => {
                data.camera = Some(CameraData {
                    yaw: camera.yaw,
                    pitch: camera.pitch,
                    zoom: camera.zoom,
                    pan_px: camera.pan,
                    reference_size_px: Some(camera.reference_size),
                    color_mode: Some(camera.colour.clone()),
                    label: (!camera.label.is_empty()).then(|| camera.label.clone()),
                    orbit_point: camera.orbit_point,
                });
                data.walk = camera.walk.as_ref().map(WalkData::of);
            }
            Look::Photo {
                index,
                camera,
                pinned,
                zoom,
                blend,
            } => {
                data.kind = LookKind::Photo;
                data.walk = Some(WalkData::of(camera));
                data.photo = Some(*index);
                data.pinned = Some(*pinned);
                data.zoom = Some(*zoom);
                data.blend = Some(*blend);
            }
            Look::Station { station, camera } => {
                data.kind = LookKind::Station;
                data.walk = Some(WalkData::of(camera));
                data.station = Some(*station);
            }
            Look::Drawing {
                center,
                scale,
                layers,
            } => {
                data.kind = LookKind::Drawing;
                data.centre = Some(*center);
                data.scale = Some(*scale);
                data.layers = (!layers.is_empty()).then(|| {
                    layers
                        .iter()
                        .map(|(name, visible)| LayerData {
                            name: name.clone(),
                            visible: *visible,
                        })
                        .collect()
                });
            }
        }
        data
    }

    fn look(&self) -> Option<Look> {
        Some(match self.kind {
            LookKind::Scene => {
                let camera = self.camera.as_ref()?;
                Look::Scene {
                    camera: Camera {
                        reference_size: camera.reference_size_px.unwrap_or([1.0; 2]),
                        colour: camera.color_mode.clone().unwrap_or_else(|| "rgb".into()),
                        label: camera.label.clone().unwrap_or_default(),
                        yaw: camera.yaw,
                        pitch: camera.pitch,
                        zoom: camera.zoom,
                        pan: camera.pan_px,
                        orbit_point: camera.orbit_point,
                        walk: self.walk.as_ref().map(WalkData::walking),
                    },
                }
            }
            LookKind::Photo => Look::Photo {
                index: self.photo?,
                camera: self.walk.as_ref()?.walking(),
                pinned: self.pinned.unwrap_or(false),
                zoom: self.zoom.unwrap_or(1.0),
                blend: self.blend.unwrap_or(1.0),
            },
            LookKind::Station => Look::Station {
                station: self.station?,
                camera: self.walk.as_ref()?.walking(),
            },
            LookKind::Drawing => Look::Drawing {
                center: self.centre?,
                scale: self.scale?,
                layers: self
                    .layers
                    .iter()
                    .flatten()
                    .map(|layer| (layer.name.clone(), layer.visible))
                    .collect(),
            },
        })
    }
}

/// Give every tab of a layout another name. A tab without one closes.
fn renamed(workspace: &Workspace, name: impl Fn(&str) -> Option<String>) -> Option<Workspace> {
    let mut workspace = workspace.clone();
    let tabs: Vec<String> = workspace
        .panes()
        .into_iter()
        .flat_map(|pane| pane.tabs.clone())
        .collect();
    let mut names = BTreeMap::new();
    for tab in tabs {
        match name(&tab) {
            Some(name) => {
                names.insert(tab, name);
            }
            None => workspace.close_tab(&tab).ok()?,
        }
    }
    let panes: Vec<u64> = workspace.panes().into_iter().map(|pane| pane.id).collect();
    for id in panes {
        let pane = workspace.pane_mut(id)?;
        for tab in &mut pane.tabs {
            tab.clone_from(names.get(tab)?);
        }
        if let Some(active) = &mut pane.active {
            active.clone_from(names.get(active)?);
        }
    }
    Some(workspace)
}

impl WorkspaceData {
    /// The layout of the window as the project keeps it. `scan` gives the
    /// node of a scan by its path, and `kept` whether the project holds a
    /// view, a drawing or a sheet. None when there is nothing arranged: only
    /// the 3D model is open.
    pub fn of(
        state: &State,
        scan: impl Fn(&PathBuf) -> Option<String>,
        kept: impl Fn(&str) -> bool,
    ) -> Option<Self> {
        let name = |key: &str| {
            let of = |kind: &str, id: String| Some(format!("{kind}:{id}"));
            match TabId::from_document_key(key)? {
                TabId::Model => Some(MODEL.to_owned()),
                TabId::View(guid) => kept(&guid).then(|| format!("view:{guid}")),
                TabId::Drawing(guid) => kept(&guid).then(|| format!("drawing:{guid}")),
                TabId::Layout(guid) => kept(&guid).then(|| format!("sheet:{guid}")),
                TabId::Photo(path) => of("photo", scan(&path)?),
                TabId::StationPhoto(path) => of("station", scan(&path)?),
                // A drawing file that was opened is no part of the project.
                TabId::File(_) => None,
            }
        };
        let workspace = renamed(&state.workspace, name)?;
        let tabs: Vec<&String> = workspace
            .panes()
            .into_iter()
            .flat_map(|pane| &pane.tabs)
            .collect();
        if tabs.iter().all(|tab| *tab == MODEL) {
            return None;
        }
        let mut scans: Vec<String> = tabs
            .iter()
            .filter_map(|tab| tab.strip_prefix("photo:").or(tab.strip_prefix("station:")))
            .map(str::to_owned)
            .collect();
        scans.sort();
        scans.dedup();
        Some(Self {
            active_pane: workspace.active_pane,
            scans,
            looks: state
                .looks
                .iter()
                .filter_map(|(key, look)| Some((name(key)?, look)))
                .filter(|(name, _)| workspace.owner(name).is_some())
                .map(|(name, look)| LookData::of(name, look))
                .collect(),
            windows: workspace
                .windows
                .into_iter()
                .map(|window| WindowData {
                    id: window.id,
                    root: window.root,
                })
                .collect(),
        })
    }

    /// The layout for a window. `scan` gives the path of a scan by its node,
    /// and `known` whether the window has a view, a drawing or a sheet. A tab
    /// of something that is gone is left out.
    pub fn state(
        &self,
        scan: impl Fn(&str) -> Option<PathBuf>,
        known: impl Fn(&TabId) -> bool,
    ) -> Result<State, String> {
        let workspace = self.arranged()?;
        let key = |name: &str| {
            let tab = match name.split_once(':') {
                None => (name == MODEL).then_some(TabId::Model),
                Some(("view", guid)) => Some(TabId::View(guid.to_owned())),
                Some(("drawing", guid)) => Some(TabId::Drawing(guid.to_owned())),
                Some(("sheet", guid)) => Some(TabId::Layout(guid.to_owned())),
                Some(("photo", id)) => scan(id).map(TabId::Photo),
                Some(("station", id)) => scan(id).map(TabId::StationPhoto),
                Some(_) => None,
            }?;
            known(&tab).then(|| tab.document_key()).flatten()
        };
        let workspace =
            renamed(&workspace, key).ok_or("the window layout names a tab in two ways")?;
        let looks = self
            .looks
            .iter()
            .filter_map(|data| Some((key(&data.document)?, data.look()?)))
            .filter(|(key, _)| workspace.owner(key).is_some())
            .collect();
        let state = State {
            workspace,
            looks,
            ..State::default()
        };
        state.validate().map_err(|error| error.to_string())?;
        Ok(state)
    }

    fn arranged(&self) -> Result<Workspace, String> {
        let workspace = Workspace::of(
            self.windows
                .iter()
                .map(|window| Window {
                    id: window.id,
                    root: window.root.clone(),
                    placement: None,
                })
                .collect(),
            self.active_pane,
        );
        workspace
            .validate()
            .map_err(|error| format!("the window layout cannot be used: {error}"))?;
        Ok(workspace)
    }

    /// Whether a window can take this layout.
    pub fn check(&self) -> Result<(), String> {
        self.arranged().map(|_| ())
    }

    /// Whether two layouts are the same, whatever size the window has.
    pub fn same(&self, other: &Self) -> bool {
        let sizeless = |data: &Self| {
            let mut data = data.clone();
            for look in &mut data.looks {
                if let Some(camera) = &mut look.camera {
                    camera.reference_size_px = None;
                }
            }
            data
        };
        sizeless(self) == sizeless(other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document_panes::layout::Side;

    fn walking() -> Walking {
        Walking {
            eye: [155_000.1, 463_000.2, 1.6],
            yaw: 0.8,
            pitch: 0.1,
            field_of_view: 1.2,
        }
    }

    #[test]
    fn a_layout_names_scans_by_their_nodes_and_comes_back() {
        let folder = std::env::temp_dir();
        let (hall, roof) = (folder.join("hall.e57"), folder.join("roof.e57"));
        let key = |tab: TabId| tab.document_key().unwrap();
        let photo = key(TabId::Photo(hall.clone()));
        let station = key(TabId::StationPhoto(hall.clone()));
        let drawing = key(TabId::Drawing("plan".into()));
        let mut state = State::default();
        for tab in [
            photo.clone(),
            station.clone(),
            drawing.clone(),
            key(TabId::View("gone".into())),
            key(TabId::Photo(roof.clone())),
            key(TabId::File(Some(folder.join("other.dxf")))),
        ] {
            state.workspace.open(tab, 1).unwrap();
        }
        state.workspace.split_tab(&photo, 1, Side::Right).unwrap();
        state.workspace.split_tab(&drawing, 1, Side::Below).unwrap();
        state.workspace.resize(0, &[], 0.3).unwrap();
        let camera = Camera {
            reference_size: [800.0, 600.0],
            colour: "elevation".into(),
            label: "Top".into(),
            yaw: 0.4,
            pitch: 0.2,
            zoom: 1.5,
            pan: [18.0, -6.0],
            orbit_point: Some([1.0, 2.0, 1.0 / 3.0]),
            walk: None,
        };
        state.looks = BTreeMap::from([
            (MODEL.to_owned(), Look::Scene { camera }),
            (
                photo.clone(),
                Look::Photo {
                    index: 3,
                    camera: walking(),
                    pinned: true,
                    zoom: 2.0,
                    blend: 0.25,
                },
            ),
            (
                station.clone(),
                Look::Station {
                    station: 7,
                    camera: walking(),
                },
            ),
            (
                drawing.clone(),
                Look::Drawing {
                    center: [0.1, 0.2],
                    scale: 40.0,
                    layers: vec![("WALLS".into(), false)],
                },
            ),
        ]);
        let data = WorkspaceData::of(
            &state,
            |path| (*path == hall).then(|| "hall-node".to_owned()),
            |guid| guid == "plan",
        )
        .unwrap();
        let text = serde_json::to_string(&data).unwrap();
        assert!(!text.contains("hall.e57") && !text.contains("other.dxf"));
        assert!(!text.contains("gone") && text.contains("photo:hall-node"));
        assert_eq!(data.scans, ["hall-node"]);
        let read: WorkspaceData = serde_json::from_str(&text).unwrap();
        assert_eq!(read, data);

        // On a computer with the scans somewhere else.
        let elsewhere = folder.join("elsewhere").join("hall.e57");
        let there = read
            .state(
                |id| (id == "hall-node").then(|| elsewhere.clone()),
                |_| true,
            )
            .unwrap();
        assert_eq!(there.looks.len(), 4);
        let moved = key(TabId::Photo(elsewhere.clone()));
        assert_eq!(there.looks.get(&moved), state.looks.get(&photo));
        assert_eq!(there.looks.get(&drawing), state.looks.get(&drawing));
        assert_eq!(there.looks.get(MODEL), state.looks.get(MODEL));
        assert_eq!(there.workspace.panes().len(), 3);
        let again = WorkspaceData::of(
            &there,
            |path| (*path == elsewhere).then(|| "hall-node".to_owned()),
            |_| true,
        );
        assert_eq!(again.as_ref(), Some(&data));

        // Without the scan and the drawing only the model is left.
        let bare = read.state(|_| None, |tab| *tab == TabId::Model).unwrap();
        assert_eq!(bare.workspace.panes().len(), 1);
        assert!(WorkspaceData::of(&bare, |_| None, |_| false).is_none());

        // A window of another size is not another layout.
        let mut resized = data.clone();
        for look in &mut resized.looks {
            if let Some(camera) = &mut look.camera {
                camera.reference_size_px = Some([1.0, 1.0]);
            }
        }
        assert!(resized != data && resized.same(&data));
        let mut broken = data;
        broken.active_pane = 99;
        assert!(broken.check().is_err());
    }
}
