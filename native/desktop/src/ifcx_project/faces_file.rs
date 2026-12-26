//! The faces that were detected in a scan, in a file of their own beside the
//! project. The file holds the faces as the detection found them, the scans
//! that took part and whether the faces are out of date, so that faces that
//! are read back are the faces that were saved.

use std::io::{self, Write};
use std::sync::Arc;

use pointcloud_core::surfaces::DetectedSurfaces;
use serde::{Deserialize, Serialize};

const FORMAT: &str = "open-pointcloud-studio faces 1";

/// Why faces no longer belong to the points as they are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outdated {
    /// "points", "index", "scan" or "moved".
    pub reason: String,
    /// The file name of the scan it is about.
    pub scan: String,
}

/// The faces a scan keeps, as the project holds them.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    pub surfaces: Arc<DetectedSurfaces>,
    /// How long the detection took.
    pub seconds: f64,
    /// The scans that took part, by the paths of their nodes.
    pub scans: Vec<String>,
    pub outdated: Option<Outdated>,
}

#[derive(Serialize)]
struct Written<'a> {
    format: &'a str,
    seconds: f64,
    scans: &'a [String],
    outdated: &'a Option<Outdated>,
    surfaces: &'a DetectedSurfaces,
}

#[derive(Deserialize)]
struct Read {
    format: String,
    seconds: f64,
    scans: Vec<String>,
    outdated: Option<Outdated>,
    surfaces: DetectedSurfaces,
}

impl Kept {
    /// The faces and the cylinders together.
    pub fn count(&self) -> u64 {
        (self.surfaces.planes.len() + self.surfaces.cylinders.len()) as u64
    }

    /// Write the faces as the file holds them.
    pub fn write(&self, to: &mut impl Write) -> io::Result<()> {
        serde_json::to_writer(
            to,
            &Written {
                format: FORMAT,
                seconds: self.seconds,
                scans: &self.scans,
                outdated: &self.outdated,
                surfaces: &self.surfaces,
            },
        )
        .map_err(io::Error::other)
    }

    /// The file as it would be written. A number that a file cannot hold, one
    /// that is not finite, is found here and not when the project is opened.
    pub fn bytes(&self) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        self.write(&mut bytes).map_err(|error| error.to_string())?;
        let back = read(&bytes)?;
        if back != *self {
            return Err("they do not come back from their file as they are".into());
        }
        Ok(bytes)
    }
}

/// The faces in a file.
pub fn read(bytes: &[u8]) -> Result<Kept, String> {
    let read: Read = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    if read.format != FORMAT {
        return Err(format!(
            "\"{}\" is not a format this version reads",
            read.format
        ));
    }
    let surfaces = &read.surfaces;
    let whole = surfaces.planes.iter().all(|face| {
        let cells = u64::from(face.deviation.width) * u64::from(face.deviation.height);
        face.deviation.counts.len() as u64 == cells && face.deviation.means.len() as u64 == cells
    }) && surfaces.cylinders.iter().all(|face| {
        let cells = u64::from(face.deviation.columns) * u64::from(face.deviation.rows);
        face.deviation.counts.len() as u64 == cells && face.deviation.means.len() as u64 == cells
    });
    if !whole {
        return Err("a grid of deviations has another size than it says".into());
    }
    Ok(Kept {
        surfaces: Arc::new(read.surfaces),
        seconds: read.seconds,
        scans: read.scans,
        outdated: read.outdated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pointcloud_core::region_source::SourceTransform;
    use pointcloud_core::surfaces::SurfaceDetectConfig;

    #[test]
    fn faces_come_back_from_their_file() {
        let config = SurfaceDetectConfig::default();
        let kept = Kept {
            surfaces: Arc::new(DetectedSurfaces {
                planes: Vec::new(),
                cylinders: Vec::new(),
                edges: Vec::new(),
                region: None,
                voxel_size: 0.1 + 0.2,
                density_doublings: 1,
                boundary_cell: config.boundary_cell,
                read_points: 9,
                source_points: 8,
                working_points: 7,
                assigned_points: 6,
                config,
                placement: SourceTransform {
                    scale: [1.0, 2.0, 1.0 / 3.0],
                    offset: [155_000.123_456_789, 463_000.1, -0.0],
                },
            }),
            seconds: 1.25,
            scans: vec!["a/b".into()],
            outdated: Some(Outdated {
                reason: "points".into(),
                scan: "hall.xyz".into(),
            }),
        };
        let bytes = kept.bytes().unwrap();
        assert_eq!(read(&bytes).unwrap(), kept);
        assert!(read(&bytes[..bytes.len() - 2]).is_err());
        let other = String::from_utf8(bytes)
            .unwrap()
            .replace("faces 1", "faces 9");
        assert!(read(other.as_bytes()).unwrap_err().contains("faces 9"));
    }
}
