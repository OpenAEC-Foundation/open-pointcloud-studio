//! File loading and bounded point sampling shared by the native UI and future clients.

use std::cell::Cell;
use std::fmt;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Seek};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use snapshots::Snapshots;

#[cfg(feature = "bag3d")]
mod bag3d;
pub mod cad3d;
mod closed_mesh;
mod drawing;
mod dxf;
mod e57_groups;
mod e57_limits;
mod e57_parallel;
mod e57_points;
mod e57_quick;
mod e57_write;
mod export;
mod glb;
mod glb_import;
pub mod grid2d;
mod las_crs;
mod las_output;
pub mod local_fit;
mod mesh_formats;
mod mesh_photo;
mod mesh_point_texture;
mod mesh_points;
mod mesh_quality;
mod mesh_simplify;
mod mesh_texture;
mod mesh_write;
mod mesher;
mod obj_mesh;
mod octree;
pub mod ops;
mod oriented_box;
mod pcd;
pub mod photo_colour;
pub mod photo_edits;
pub mod plans;
mod ply;
mod ply_mesh;
mod point_index;
mod ptx;
pub mod region_source;
pub mod registration;
mod scan_image;
pub mod scene_export;
pub mod scene_transform;
mod section_caps;
mod snapshots;
pub mod stable_hash;
mod surface_mesh;
pub mod surfaces;
pub mod surfels;
#[cfg(test)]
mod test_shapes;
mod turns;
mod window_reader;

#[cfg(feature = "bag3d")]
pub use bag3d::{
    fetch_bag3d_obj, fetch_bag3d_obj_with, BagBounds, BagLod, BagProgress, BagStats,
    BAG3D_USER_AGENT,
};
pub use closed_mesh::{
    mesh_closed, ClosedMeshConfig, ClosedMeshProgress, ClosedMeshReport, ClosedMeshStage,
    ClosedMeshTimings, MeshOrientation, OrientationUsed, DEFAULT_CLOSED_MESH_TRIANGLES,
    DEFAULT_CLOSED_MESH_VERTICES, MAX_CLOSED_MESH_HOLE, MIN_CLOSED_MESH_SAMPLE_PERCENT,
};
pub use drawing::{
    class_point_layer, collect_slab, collect_slab_kept, dimension_axes, dimension_shape,
    dimension_step, dimension_value, drawing_info_text, export_section_drawing, layer_name,
    leader_shape, preview_cut_regions, preview_section_drawing, preview_section_drawing_kept,
    read_drawing, section_drawing, slab_from_section, source_point_layer, straighten_cut_regions,
    trace_cut_regions, wall_direction, write_drawing, write_drawing_progress, CutGrid, CutOutline,
    CutPreview, CutRegion, DimensionShape, Drawing2d, DrawingEntity, DrawingFormat, DrawingFrame,
    DrawingLayer, DrawingOrigin, DrawingProgress, DrawingRequest, DrawingSource, DrawingStage,
    DrawingStats, DrawingUnits, DrawingVersion, DrawingView, KeptSlab, LeaderShape, OutlineOptions,
    PointColor, PointLayers, PreviewRegion, ReadDrawing, Slab, SlabCut, SlabOptions, SlabPoint,
    StraightLineOptions, StraightLineStats, StraightLines, WallDirection, CUT_MIN_POINTS_PER_CELL,
    DEFAULT_CUT_GRID, DEFAULT_DRAWING_POINTS, DEFAULT_MAX_WALL_THICKNESS, DEFAULT_MIN_WALL_LENGTH,
    DEFAULT_MIN_WALL_THICKNESS, DEFAULT_POINT_SPACING, DEFAULT_SLAB_THICKNESS, DEFAULT_TEXT_HEIGHT,
    KEPT_POINT_BYTES, LAYER_CUT_FILL, LAYER_CUT_OUTLINE, LAYER_DIMENSIONS, LAYER_FRAME, LAYER_INFO,
    LAYER_LEADERS, LAYER_LINES, LAYER_POINTS, LAYER_RGB_CONTRAST, LAYER_RGB_CUT_FILL,
    LAYER_RGB_FRAME, LAYER_STRAIGHT_LINES, LAYER_TEXT, MAX_CUT_GRID_CELLS, MAX_DRAWING_POINTS,
    MAX_SLAB_THICKNESS, MAX_WALL_THICKNESS, MIN_CUT_GRID, MIN_CUT_HOLE_AREA,
    MIN_DRAWING_SAMPLE_PERCENT, MIN_SLAB_THICKNESS, SQUARE_TOLERANCE,
};
pub use dxf::read_mesh as read_dxf_mesh;
pub use export::{
    export_affine, export_affine_axes, export_affine_axes_where, export_affine_where,
    export_e57_colours_where, export_e57_map_with_images, export_e57_translated_where,
    export_e57_uniform_affine_where, export_full, export_map, export_map_auto_count,
    export_section, export_section_where, export_thin_percent_where, export_where,
    merge_las_map_count, ExportFormat,
};
pub use mesh_formats::{read_off_mesh, read_stl_mesh};
pub use mesh_quality::{
    mesh_deviation, mesh_deviation_progress, mesh_source_deviation, mesh_topology,
    mesh_topology_by_position, mesh_topology_progress, open_boundary_vertices,
    open_boundary_vertices_progress, MeshDeviation, MeshTopology,
};
pub use mesh_simplify::{simplify_mesh, simplify_mesh_progress, SimplifiedMesh};
pub use mesh_texture::{
    write_colored_obj_atlas, write_colored_obj_atlas_with_layout, write_measured_obj_atlas,
    write_photographic_obj_atlas, AtlasChart, AtlasOptions, AtlasReport, BakedAtlas,
    PhotoAtlasReport, PhotoAtlasRequest, PhotoTextureCoverage, PhotoTextureOptions,
    MAX_TEXTURE_POINTS,
};
pub use mesh_write::{read_stl_origin, write_mesh, MeshFormat, MeshWriteReport};
pub use mesher::{
    mesh_terrain_obj, mesh_terrain_obj_where, mesh_terrain_obj_where_progress, MeshConfig,
    MeshProgress, MeshStage, MeshStats,
};
pub use obj_mesh::{
    read_obj_mesh, write_obj_mesh, MeshGeometry, MAX_TRIANGLES as MAX_MESH_TRIANGLES,
    MAX_VERTICES as MAX_MESH_VERTICES,
};
pub use octree::{
    disk_caches, minimum_index_bytes, set_disk_caches, IndexConfig, IndexProgress, IndexStage,
    IndexedNode, IndexedPoint, OctreeIndex,
};
pub use oriented_box::{bounds_corners, normalized_degrees, OrientedBox};
pub use ply_mesh::read_ply_mesh;
pub use scan_image::{
    select_scan_image, FilePhoto, FilePhotos, PhotoKind, PhotoProjection, ScanImage,
    ScanImageFormat,
};
pub use section_caps::{
    section_caps, CapOptions, DEFAULT_CAP_MAX_THICKNESS, MAX_CAP_MAX_THICKNESS,
    MIN_CAP_MAX_THICKNESS,
};
pub use surface_mesh::{
    mesh_surface_obj, mesh_surface_obj_from, mesh_surface_obj_where,
    mesh_surface_obj_where_progress, mesh_surface_obj_where_progress_colours, SurfaceMeshConfig,
    SurfacePoints, SURFACE_MESH_NEIGHBORS, SURFACE_MESH_VERTICES,
};
pub use turns::SourceTurn;

pub fn read_mesh_geometry(path: impl AsRef<Path>) -> Result<Option<MeshGeometry>, LoadError> {
    let path = path.as_ref();
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("obj") => read_obj_mesh(path).map(Some),
        Some("ply") => read_ply_mesh(path),
        Some("off") => read_off_mesh(path),
        Some("stl") => read_stl_mesh(path),
        Some("glb") => glb_import::read(path).map(Some),
        Some("dxf") => read_dxf_mesh(path),
        _ => Err(LoadError::UnsupportedFormat(
            path.extension()
                .and_then(|extension| extension.to_str())
                .unwrap_or_default()
                .to_owned(),
        )),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Point {
    pub xyz: [f64; 3],
    pub rgb: Option<[u8; 3]>,
    pub intensity: Option<u16>,
    pub classification: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ScanPose {
    pub label: String,
    pub position: [f64; 3],
    /// Registered unit directions of the scanner's local X, Y and Z axes.
    pub axes: Option<[[f64; 3]; 3]>,
}

/// The points of one scan in a source that holds several: scans are read one
/// after another, so a scan owns the source ordinals from its first one up to
/// the first one of the next scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScanRange {
    pub first_ordinal: u64,
    /// Index into `PointCloud::scan_poses`; a scan without a station has none.
    pub station: Option<u32>,
}

/// The scans a source pass has met so far: their stations in file order and
/// the ordinal each scan began at.
#[derive(Default)]
struct ScanLog {
    poses: Vec<ScanPose>,
    ranges: Vec<ScanRange>,
}

impl ScanLog {
    fn begin(&mut self, first_ordinal: u64, pose: Option<ScanPose>) {
        self.ranges.push(ScanRange {
            first_ordinal,
            station: pose
                .as_ref()
                .and_then(|_| u32::try_from(self.poses.len()).ok()),
        });
        self.poses.extend(pose);
    }
}

fn quaternion_axes(rotation: [f64; 4]) -> Option<[[f64; 3]; 3]> {
    if !rotation.iter().all(|value| value.is_finite()) {
        return None;
    }
    let norm = rotation
        .iter()
        .map(|value| value * value)
        .sum::<f64>()
        .sqrt();
    if !norm.is_finite() || norm <= f64::EPSILON {
        return None;
    }
    let [w, x, y, z] = rotation.map(|value| value / norm);
    Some([
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y + w * z),
            2.0 * (x * z - w * y),
        ],
        [
            2.0 * (x * y - w * z),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z + w * x),
        ],
        [
            2.0 * (x * z + w * y),
            2.0 * (y * z - w * x),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ])
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Bounds {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Bounds {
    pub fn center(self) -> [f64; 3] {
        std::array::from_fn(|axis| (self.min[axis] + self.max[axis]) * 0.5)
    }

    pub fn extent(self) -> f64 {
        (0..3)
            .map(|axis| self.max[axis] - self.min[axis])
            .fold(0.0, f64::max)
    }

    fn include(&mut self, xyz: [f64; 3]) {
        for (axis, value) in xyz.into_iter().enumerate() {
            self.min[axis] = self.min[axis].min(value);
            self.max[axis] = self.max[axis].max(value);
        }
    }
}

#[derive(Debug, Clone)]
pub struct PointCloud {
    pub path: PathBuf,
    pub total_points: u64,
    pub bounds: Bounds,
    pub points: Vec<Point>,
    /// Source ordinals parallel to the bounded preview points. A value of
    /// `u64::MAX` means the compressed random-access reader could not prove
    /// the exact source ordinal; the disk octree always has exact ordinals.
    pub point_ordinals: Vec<u64>,
    pub has_rgb: bool,
    pub has_intensity: bool,
    pub has_classification: bool,
    pub scan_poses: Vec<ScanPose>,
    /// The scans of a source that is read scan by scan, in ordinal order, as
    /// a pass over the source met them. Empty for other sources, and while
    /// `scan_ranges_known` is false.
    pub scan_ranges: Vec<ScanRange>,
    /// Photos stored with the scanner stations, listed without decoding them.
    pub scan_images: Vec<ScanImage>,
    /// Shown ahead of a full pass over the source: the count is the stated
    /// one and the bounds are loose. Such a cloud is replaced by the checked
    /// result and cannot be indexed.
    pub provisional: bool,
    source_stamp: Option<SourceStamp>,
    /// Whether `scan_ranges` say for every point which scan holds it. Kept
    /// apart from the ranges because "no scans" and "not recorded" are both
    /// empty, and only the first may be written to a cache as a fact.
    scan_ranges_known: bool,
}

impl PointCloud {
    /// Compare the loaded file revision, even when one view contains only a header.
    pub fn same_source_revision(&self, other: &Self) -> bool {
        self.path == other.path && self.source_stamp == other.source_stamp
    }

    /// Ensure a long-running operation still reads the loaded source revision.
    pub fn validate_source(&self) -> Result<(), LoadError> {
        let stamp = self
            .source_stamp
            .ok_or_else(|| LoadError::InvalidData("source identity is unavailable".into()))?;
        if SourceStamp::read(&self.path)? != stamp {
            return Err(LoadError::InvalidData(
                "source changed since loading".into(),
            ));
        }
        Ok(())
    }

    /// Whether the scan that holds each point is known, so that `station_of`
    /// can answer. It is not for a provisional cloud, whose count and
    /// ordinals are not checked yet, and not for a cloud from a cache written
    /// before scan ranges were recorded when its source holds several scans
    /// and nothing else tells where they begin. `read_scan_ranges` finds out.
    pub fn scan_ranges_known(&self) -> bool {
        self.scan_ranges_known && !self.provisional
    }

    /// Read the source once more, without keeping any point, to record where
    /// its scans begin when the cache this cloud came from did not say. Does
    /// nothing when they are known. `progress` receives the points read so
    /// far and may cancel, as in `open_with_progress`. Afterwards
    /// `OctreeIndex::open_cached_if_present` or `OctreeIndex::build_cached`
    /// with this cloud keeps the ranges in the index cache.
    pub fn read_scan_ranges(
        &mut self,
        mut progress: impl FnMut(u64) -> Result<(), LoadError>,
    ) -> Result<(), LoadError> {
        if self.provisional {
            return Err(LoadError::InvalidData(
                "the cloud is a preview that was not checked against its source".into(),
            ));
        }
        if self.scan_ranges_known {
            return Ok(());
        }
        self.validate_source()?;
        let mut scans = ScanLog::default();
        let read = Cell::new(0u64);
        visit_points_with_poses(
            &self.path,
            &mut |_| {
                read.set(read.get() + 1);
                if read.get().is_multiple_of(65_536) {
                    progress(read.get())?;
                }
                Ok(())
            },
            &mut |pose| scans.begin(read.get(), pose),
        )?;
        progress(read.get())?;
        self.validate_source()?;
        if read.get() != self.total_points {
            return Err(LoadError::InvalidData(
                "source no longer holds the points of the loaded cloud".into(),
            ));
        }
        self.scan_poses = scans.poses;
        self.scan_ranges = scans.ranges;
        self.scan_ranges_known = true;
        Ok(())
    }

    /// Forget which scan holds each point, which leaves the cloud as one from
    /// an index cache written before that was recorded. The application has
    /// no use for this: it lets a test outside this crate reach the code that
    /// asks for `read_scan_ranges`, without a cache of its own to edit.
    #[doc(hidden)]
    pub fn forget_scan_ranges(&mut self) {
        self.scan_ranges.clear();
        self.scan_ranges_known = false;
    }

    /// Index into `scan_poses` of the station that measured the point with
    /// this source ordinal. `None` when the point belongs to a scan without a
    /// station, or when it is not known which scan it belongs to.
    pub fn station_of(&self, ordinal: u64) -> Option<usize> {
        if !self.scan_ranges_known() || ordinal >= self.total_points {
            return None;
        }
        if self.scan_ranges.is_empty() {
            // One file per station needs no ranges: all points are its own.
            return (self.scan_poses.len() == 1).then_some(0);
        }
        // An empty scan begins where the next one does; the last range that
        // begins at or before the ordinal is the scan that holds the point.
        let after = self
            .scan_ranges
            .partition_point(|range| range.first_ordinal <= ordinal);
        let station = self.scan_ranges[after.checked_sub(1)?].station? as usize;
        (station < self.scan_poses.len()).then_some(station)
    }

    /// The pose of the station that measured the point with this source
    /// ordinal, as `station_of` finds it.
    pub fn station_pose(&self, ordinal: u64) -> Option<&ScanPose> {
        self.station_of(ordinal)
            .map(|station| &self.scan_poses[station])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SourceStamp {
    length: u64,
    modified: Option<SystemTime>,
    // A Docs mount can atomically replace a scan and preserve its mtime.
    #[cfg(unix)]
    file_id: (u64, u64),
    #[cfg(unix)]
    changed: (i64, i64),
}

impl SourceStamp {
    fn read(path: &Path) -> Result<Self, LoadError> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        let metadata = fs::metadata(path)?;
        Ok(Self {
            length: metadata.len(),
            modified: metadata.modified().ok(),
            #[cfg(unix)]
            file_id: (metadata.dev(), metadata.ino()),
            #[cfg(unix)]
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        })
    }
}

/// Bytes after the buffered cursor when the source reports a usable file size.
/// For streams and generated files with unknown size, readers check records as they go.
fn remaining_file_bytes(reader: &mut BufReader<File>) -> std::io::Result<Option<u64>> {
    let metadata = reader.get_ref().metadata()?;
    if metadata.is_file() && metadata.len() > 0 {
        Ok(Some(
            metadata.len().saturating_sub(reader.stream_position()?),
        ))
    } else {
        Ok(None)
    }
}

#[derive(Debug)]
pub enum LoadError {
    Io(std::io::Error),
    Las(las::Error),
    E57(e57::Error),
    UnsupportedFormat(String),
    InvalidData(String),
    Cancelled,
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "I/O error: {error}"),
            Self::Las(error) => write!(f, "LAS/LAZ error: {error}"),
            Self::E57(error) => write!(f, "E57 error: {error}"),
            Self::UnsupportedFormat(extension) => write!(f, "Unsupported format: {extension}"),
            Self::InvalidData(reason) => write!(f, "Invalid point cloud: {reason}"),
            Self::Cancelled => f.write_str("Operation cancelled"),
        }
    }
}

impl std::error::Error for LoadError {}

impl From<std::io::Error> for LoadError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<las::Error> for LoadError {
    fn from(error: las::Error) -> Self {
        Self::Las(error)
    }
}

impl From<e57::Error> for LoadError {
    fn from(error: e57::Error) -> Self {
        Self::E57(error)
    }
}

/// Open a point cloud while keeping at most `sample_limit` points in memory.
/// Bounds and point counts are computed from the full input stream.
pub fn open(path: impl AsRef<Path>, sample_limit: usize) -> Result<PointCloud, LoadError> {
    open_with_progress(path, sample_limit, |_| Ok(()))
}

/// Open a point cloud while reporting the count of decoded, finite points.
/// The callback runs on the reader's thread after each 65,536-point batch and
/// once more at completion. Returning an error cancels the load.
pub fn open_with_progress(
    path: impl AsRef<Path>,
    sample_limit: usize,
    progress: impl FnMut(u64) -> Result<(), LoadError>,
) -> Result<PointCloud, LoadError> {
    open_showing(path.as_ref(), sample_limit, progress, None, None)
}

/// Source size from which a file is shown densely while it is still being
/// read, as `open_with_snapshots` describes.
pub const LARGE_SOURCE_BYTES: u64 = 512 * 1024 * 1024;

/// Open a point cloud like `open_with_progress`, and show it while it is
/// being read: `snapshot` receives provisional clouds of the points known so
/// far, each replacing the one before, and the returned cloud replaces the
/// last. A source that states how many points it holds, at least a million,
/// is shown at every tenth of them from the sample the pass keeps anyway,
/// which is spread over everything read so far; a large file that states no
/// count is shown every few seconds. The returned cloud is then the one
/// `open_with_progress` returns. A source of at least `LARGE_SOURCE_BYTES`
/// is instead shown every second from a denser sample, first with the points
/// spread through an E57 scan that allows it, coarsely at once and densely
/// from a read beside the pass: its returned cloud keeps up to two million
/// points instead of `sample_limit`, so that it is as dense as the last
/// snapshot. At most four sources are shown densely at a time; further ones
/// are shown in steps, after the coarse spread of such a scan, and then keep
/// the denser sample as well.
pub fn open_with_snapshots(
    path: impl AsRef<Path>,
    sample_limit: usize,
    progress: impl FnMut(u64) -> Result<(), LoadError>,
    mut snapshot: impl FnMut(&PointCloud) -> Result<(), LoadError>,
) -> Result<PointCloud, LoadError> {
    open_showing(
        path.as_ref(),
        sample_limit,
        progress,
        Some((&mut snapshot, snapshots::Showing::DEFAULT)),
        None,
    )
}

/// Open a point cloud like `open_with_snapshots`, and read it in its turn:
/// after the sources of its disk that took their turn before, as
/// `SourceTurn` orders them. What is known without reading it, such as the
/// spread preview of a large E57 scan, is shown at once; while it waits,
/// `waiting` is called a few times a second, and an error from it ends the
/// wait. `progress` hears 0 when the read starts. The turn ends with the
/// pass.
pub fn open_with_snapshots_in_turn(
    path: impl AsRef<Path>,
    sample_limit: usize,
    turn: SourceTurn,
    mut waiting: impl FnMut() -> Result<(), LoadError>,
    progress: impl FnMut(u64) -> Result<(), LoadError>,
    mut snapshot: impl FnMut(&PointCloud) -> Result<(), LoadError>,
) -> Result<PointCloud, LoadError> {
    open_showing(
        path.as_ref(),
        sample_limit,
        progress,
        Some((&mut snapshot, snapshots::Showing::DEFAULT)),
        Some((turn, &mut waiting)),
    )
}

/// The turn a pass waits for, and what it calls while it waits.
type Turn<'a> = (SourceTurn, &'a mut dyn FnMut() -> Result<(), LoadError>);

/// Showing a source in steps only, never densely.
const STEPS_ONLY: snapshots::Showing = snapshots::Showing {
    dense_from: u64::MAX,
    ..snapshots::Showing::DEFAULT
};

/// Open a point cloud like `open_with_snapshots`, and show it in steps only,
/// never densely: the returned cloud is always the one `open_with_progress`
/// returns, whatever the size of the source.
pub fn open_with_steps(
    path: impl AsRef<Path>,
    sample_limit: usize,
    progress: impl FnMut(u64) -> Result<(), LoadError>,
    mut snapshot: impl FnMut(&PointCloud) -> Result<(), LoadError>,
) -> Result<PointCloud, LoadError> {
    open_showing(
        path.as_ref(),
        sample_limit,
        progress,
        Some((&mut snapshot, STEPS_ONLY)),
        None,
    )
}

/// The first picture of a LAS or LAZ file opened from its header: points
/// from places spread through the file, as `open_las_preview` takes them.
/// A file that cannot be sampled in place, such as a LAZ file whose
/// compressed chunks vary in size, is read in full instead and shown in
/// steps on the way, as `open_with_steps` shows a source.
pub fn open_las_sample(
    path: impl AsRef<Path>,
    sample_limit: usize,
    snapshot: impl FnMut(&PointCloud) -> Result<(), LoadError>,
) -> Result<PointCloud, LoadError> {
    las_sample(path.as_ref(), sample_limit, snapshot, STEPS_ONLY)
}

fn las_sample(
    path: &Path,
    sample_limit: usize,
    mut snapshot: impl FnMut(&PointCloud) -> Result<(), LoadError>,
    showing: snapshots::Showing,
) -> Result<PointCloud, LoadError> {
    open_las_preview(path, sample_limit).or_else(|_| {
        open_showing(
            path,
            sample_limit,
            |_| Ok(()),
            Some((&mut snapshot, showing)),
            None,
        )
    })
}

fn open_showing(
    path: &Path,
    sample_limit: usize,
    mut progress: impl FnMut(u64) -> Result<(), LoadError>,
    mut snapshot: Option<(snapshots::Show, snapshots::Showing)>,
    mut turn: Option<Turn<'_>>,
) -> Result<PointCloud, LoadError> {
    if sample_limit == 0 {
        return Err(LoadError::InvalidData(
            "sample limit must be greater than zero".into(),
        ));
    }
    if path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            [
                "ply", "e57", "pcd", "ptx", "xyz", "asc", "txt", "csv", "pts",
            ]
            .iter()
            .any(|format| extension.eq_ignore_ascii_case(format))
        })
    {
        if let Ok(Some(cached)) =
            octree::open_cached_preview(path, sample_limit, octree::IndexConfig::default())
        {
            progress(cached.total_points)?;
            return Ok(cached);
        }
        if let Ok(Some(cached)) = octree::open_preview_cache(path, sample_limit) {
            progress(cached.total_points)?;
            return Ok(cached);
        }
    }
    let before = SourceStamp::read(path)?;
    let mut snapshots = match &mut snapshot {
        Some((show, showing)) => showing.begin(path, before, &mut **show)?,
        None => None,
    };
    if let Some((turn, waiting)) = &mut turn {
        turn.wait_to_read(|| {
            if let (Some(snapshots), Some((show, _))) = (&mut snapshots, &mut snapshot) {
                snapshots.tick_waiting(&mut **show)?;
            }
            waiting()
        })?;
        if let Some(snapshots) = &mut snapshots {
            snapshots.start_clock();
        }
        progress(0)?;
    }
    // A source that is shown densely keeps enough points for its snapshots,
    // and its checked cloud is as dense as the last of them.
    let mut collector = Collector::new(
        if snapshots
            .as_ref()
            .is_some_and(Snapshots::keeps_dense_sample)
        {
            Snapshots::sample_limit(sample_limit)
        } else {
            sample_limit
        },
    );
    let mut scans = ScanLog::default();
    // The scan callback cannot look into the collector while the point
    // callback holds it, so the count of points read is kept beside it.
    let read = Cell::new(0u64);
    visit_points_with_poses(
        path,
        &mut |point| {
            collector.push(point)?;
            read.set(collector.total);
            let counted = collector.total.is_multiple_of(65_536);
            if counted {
                progress(collector.total)?;
            }
            // A step can be due after any point; the clock is looked at only
            // where progress is reported.
            if let (Some(snapshots), Some((show, _))) = (&mut snapshots, &mut snapshot) {
                if counted || snapshots.stepped() {
                    snapshots.tick(&collector, &mut **show)?;
                }
            }
            Ok(())
        },
        &mut |pose| scans.begin(read.get(), pose),
    )?;
    drop(snapshots);
    drop(turn);
    progress(collector.total)?;
    let after = SourceStamp::read(path)?;
    if before != after {
        return Err(LoadError::InvalidData(
            "source changed while loading".into(),
        ));
    }
    let mut cloud = collector.finish(path.to_path_buf())?;
    cloud.scan_poses = scans.poses;
    cloud.scan_ranges = scans.ranges;
    cloud.scan_images = scan_images(path);
    cloud.source_stamp = Some(after);
    // The next open of an unchanged source then needs no point decoding.
    octree::write_preview_cache(&cloud);
    Ok(cloud)
}

/// Open an E57 scan from its metadata alone: stations, photos, stated extent
/// and record count are available at once, with no points yet. The count is
/// an upper bound and the bounds are a loose box, so the caller replaces this
/// cloud with `open`'s checked result and must not index or export it.
pub fn open_e57_header(path: impl AsRef<Path>) -> Result<PointCloud, LoadError> {
    let path = path.as_ref();
    if !is_e57(path) {
        return Err(LoadError::UnsupportedFormat(
            path.extension()
                .and_then(|extension| extension.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase(),
        ));
    }
    let stamp = SourceStamp::read(path)?;
    let summary = e57_points::summary(path)?;
    // A scan that states no extent is framed by its stations instead.
    let mut bounds = summary.bounds;
    if bounds.is_none() {
        for pose in &summary.poses {
            match &mut bounds {
                Some(bounds) => bounds.include(pose.position),
                None => {
                    bounds = Some(Bounds {
                        min: pose.position,
                        max: pose.position,
                    })
                }
            }
        }
    }
    let (Some(bounds), true) = (bounds, summary.records > 0) else {
        return Err(LoadError::InvalidData(
            "scan metadata states no points or extent".into(),
        ));
    };
    Ok(PointCloud {
        path: path.to_path_buf(),
        total_points: summary.records,
        bounds,
        points: Vec::new(),
        point_ordinals: Vec::new(),
        has_rgb: summary.has_rgb,
        has_intensity: summary.has_intensity,
        has_classification: false,
        scan_poses: summary.poses,
        // The metadata counts records, not points: where a scan begins among
        // the points is known once they have been read.
        scan_ranges: Vec::new(),
        scan_images: scan_images(path),
        provisional: true,
        source_stamp: Some(stamp),
        scan_ranges_known: false,
    })
}

/// Open a bounded preview of a large E57 scan by reading point records
/// spread through the file, on several threads, instead of all of it. `None`
/// means the file is not stored in a way that allows this. The count is the
/// stated number of records and the bounds cover only the sampled points, so
/// the caller replaces this cloud with `open`'s checked result and must not
/// index or export it.
pub fn open_e57_quick_preview(
    path: impl AsRef<Path>,
    sample_limit: usize,
) -> Result<Option<PointCloud>, LoadError> {
    let path = path.as_ref();
    if !is_e57(path) {
        return Ok(None);
    }
    e57_quick::preview(path, sample_limit)
}

fn is_e57(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("e57"))
}

/// List the station photos of a source. Photos are optional extras: a file
/// whose photo metadata cannot be read still opens, without photos.
fn scan_images(path: &Path) -> Vec<ScanImage> {
    if !is_e57(path) {
        return Vec::new();
    }
    e57_points::scan_images(path).unwrap_or_default()
}

/// Read scanner stations and their photo list from file metadata alone,
/// without decoding any point. Formats without such metadata return nothing.
pub fn scan_stations(path: impl AsRef<Path>) -> Result<(Vec<ScanPose>, Vec<ScanImage>), LoadError> {
    let path = path.as_ref();
    if !is_e57(path) {
        return Ok((Vec::new(), Vec::new()));
    }
    Ok((
        e57_points::scan_poses(path)?,
        e57_points::scan_images(path)?,
    ))
}

/// List the photos of a source that are not the pinhole photos of a scanner
/// station, from its metadata alone, with the coordinate system it states.
/// Formats without photos have none.
pub fn file_photos(path: impl AsRef<Path>) -> Result<FilePhotos, LoadError> {
    let path = path.as_ref();
    if !is_e57(path) {
        return Ok(photo_edits::PhotoEdits::load(path)?.apply(FilePhotos::default()));
    }
    Ok(photo_edits::PhotoEdits::load(path)?.apply(e57_points::file_photos(path)?))
}

/// Read the encoded bytes (JPEG or PNG) of one photo `file_photos` listed.
pub fn read_file_photo(path: impl AsRef<Path>, photo: &FilePhoto) -> Result<Vec<u8>, LoadError> {
    let path = path.as_ref();
    if photo.offset >= photo_edits::EXTERNAL_PHOTO {
        let edits = photo_edits::PhotoEdits::load(path)?;
        let external = edits
            .added
            .get(&photo.offset)
            .ok_or_else(|| LoadError::InvalidData("external panorama is missing".into()))?;
        external.validate()?;
        if fs::metadata(&external.path)?.len() > 256 * 1024 * 1024 {
            return Err(LoadError::InvalidData(
                "panorama image exceeds 256 MiB".into(),
            ));
        }
        return Ok(fs::read(&external.path)?);
    }
    if !is_e57(path) {
        return Err(LoadError::InvalidData(
            "this format stores no photos".into(),
        ));
    }
    e57_points::read_photo(path, photo)
}

/// Read the encoded bytes (JPEG or PNG) of station photos from their source
/// file, in the order given. The descriptors come from `PointCloud::scan_images`.
pub fn read_scan_images(
    path: impl AsRef<Path>,
    images: &[ScanImage],
) -> Result<Vec<Vec<u8>>, LoadError> {
    let path = path.as_ref();
    if !is_e57(path) {
        return Err(LoadError::InvalidData(
            "this format stores no station photos".into(),
        ));
    }
    e57_points::read_images(path, images)
}

/// Open LAS/LAZ metadata immediately, before the preview sampling pass finishes.
/// The caller may replace this cloud with `open`'s fully checked result later.
pub fn open_las_header(path: impl AsRef<Path>) -> Result<PointCloud, LoadError> {
    open_las_header_with_grid(path).map(|(cloud, _)| cloud)
}

/// The per-axis coefficients that map a stored LAS integer to a source coordinate.
#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct LasCoordinateGrid {
    pub scale: [f64; 3],
    pub offset: [f64; 3],
}

/// Read the header-only cloud and its coordinate grid from the same LAS/LAZ header.
pub fn open_las_header_with_grid(
    path: impl AsRef<Path>,
) -> Result<(PointCloud, LasCoordinateGrid), LoadError> {
    let path = path.as_ref();
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if extension != "las" && extension != "laz" {
        return Err(LoadError::UnsupportedFormat(extension));
    }
    let stamp = SourceStamp::read(path)?;
    let reader = las::Reader::from_path(path)?;
    let header = reader.header();
    let count = header.number_of_points();
    let raw = header.bounds();
    let bounds = Bounds {
        min: [raw.min.x, raw.min.y, raw.min.z],
        max: [raw.max.x, raw.max.y, raw.max.z],
    };
    if count == 0
        || !bounds
            .min
            .iter()
            .chain(bounds.max.iter())
            .all(|v| v.is_finite())
    {
        return Err(LoadError::InvalidData("empty or invalid LAS header".into()));
    }
    let transforms = header.transforms();
    let axes = [transforms.x, transforms.y, transforms.z];
    let grid = LasCoordinateGrid {
        scale: axes.map(|axis| axis.scale),
        offset: axes.map(|axis| axis.offset),
    };
    let cloud = PointCloud {
        path: path.to_path_buf(),
        total_points: count,
        bounds,
        points: Vec::new(),
        point_ordinals: Vec::new(),
        has_rgb: header.point_format().has_color,
        has_intensity: true,
        has_classification: true,
        scan_poses: Vec::new(),
        scan_ranges: Vec::new(),
        scan_images: Vec::new(),
        provisional: false,
        source_stamp: Some(stamp),
        scan_ranges_known: true,
    };
    Ok((cloud, grid))
}

/// Sample LAS/LAZ in bounded, evenly spaced source ranges. Header bounds and
/// point count remain exact while a large preview no longer requires decoding
/// every point. Editing and selection still stream the full source.
pub fn open_las_preview(
    path: impl AsRef<Path>,
    sample_limit: usize,
) -> Result<PointCloud, LoadError> {
    if sample_limit == 0 {
        return Err(LoadError::InvalidData(
            "sample limit must be greater than zero".into(),
        ));
    }
    let path = path.as_ref();
    let stamp = SourceStamp::read(path)?;
    let mut cloud = open_las_header(path)?;
    let count = cloud.total_points;
    let target = count.min(sample_limit as u64);
    let blocks = if count <= target { 1 } else { 256.min(target) };
    let base_len = target / blocks;
    let extra = target % blocks;
    let gaps = (blocks - 1).max(1);
    cloud.points.reserve(target as usize);
    let mut reader = las::Reader::from_path(path)?;
    let format = *reader.header().point_format();
    // The chunk of a point cannot be found from its number when the chunks
    // vary in size; such a file is read in full instead.
    if format.is_compressed
        && reader
            .header()
            .laz_vlr()
            .is_ok_and(|vlr| vlr.uses_variable_size_chunks())
    {
        return Err(LoadError::InvalidData(
            "LAZ chunks of varying size cannot be sampled in place".into(),
        ));
    }
    let mut reader_position = 0;
    for block in 0..blocks {
        // Distribute the sampled points among the blocks and the omitted
        // points among the gaps between them.
        let length = base_len + u64::from(block < extra);
        let skipped = (u128::from(count - target) * u128::from(block) / u128::from(gaps)) as u64;
        let start = cloud.points.len() as u64 + skipped;
        if start != reader_position {
            reader.seek(start)?;
        }
        reader_position = start + length;
        for (offset, point) in reader.read_points(length)?.into_iter().enumerate() {
            cloud.points.push(convert_las_point(&point, format));
            cloud
                .point_ordinals
                .push(if format.is_compressed && count > target {
                    u64::MAX
                } else {
                    start + offset as u64
                });
        }
    }
    if cloud.points.len() as u64 != target || SourceStamp::read(path)? != stamp {
        return Err(LoadError::InvalidData(
            "LAS source changed while sampling".into(),
        ));
    }
    Ok(cloud)
}

/// Stream every point from a supported source file. The callback may stop the
/// read by returning an error; the caller controls any retained memory.
pub fn visit_points(
    path: impl AsRef<Path>,
    push: &mut impl FnMut(Point) -> Result<(), LoadError>,
) -> Result<(), LoadError> {
    visit_points_with_poses(path, push, &mut |_| {})
}

/// Like `visit_points`, and tell when a scan begins in a format that is read
/// scan by scan: `scan_begin` is called before the first point of every scan,
/// with the station of the scan if it has one.
fn visit_points_with_poses(
    path: impl AsRef<Path>,
    push: &mut impl FnMut(Point) -> Result<(), LoadError>,
    scan_begin: &mut impl FnMut(Option<ScanPose>),
) -> Result<(), LoadError> {
    let path = path.as_ref();
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "las" | "laz" => read_las(path, &mut |point, _| push(point)),
        "ply" => ply::read(path, push),
        "obj" => mesh_points::read_obj(path, push),
        "off" => mesh_points::read_off(path, push),
        "stl" => mesh_points::read_stl(path, push),
        "glb" => {
            let mesh = glb_import::read(path)?;
            for (i, xyz) in mesh.vertices.into_iter().enumerate() {
                push(Point {
                    xyz,
                    rgb: mesh.colors.as_ref().map(|colors| colors[i]),
                    intensity: None,
                    classification: None,
                })?;
            }
            Ok(())
        }
        "ptx" => ptx::read(path, push, scan_begin),
        "pcd" => pcd::read(path, push, scan_begin),
        "dxf" => dxf::read(path, push),
        "e57" => e57_points::read(path, push, scan_begin),
        "xyz" | "asc" | "txt" | "csv" | "pts" => read_text(path, push, &extension),
        _ => Err(LoadError::UnsupportedFormat(extension)),
    }
}

struct Collector {
    points: Vec<Point>,
    ordinals: Vec<u64>,
    limit: usize,
    total: u64,
    bounds: Option<Bounds>,
    has_rgb: bool,
    has_intensity: bool,
    has_classification: bool,
    random_state: u64,
}

impl Collector {
    fn new(limit: usize) -> Self {
        Self {
            points: Vec::with_capacity(limit.min(100_000)),
            ordinals: Vec::with_capacity(limit.min(100_000)),
            limit,
            total: 0,
            bounds: None,
            has_rgb: false,
            has_intensity: false,
            has_classification: false,
            random_state: 0x9e37_79b9_7f4a_7c15,
        }
    }

    fn push(&mut self, point: Point) -> Result<(), LoadError> {
        if !point.xyz.iter().all(|value| value.is_finite()) {
            return Err(LoadError::InvalidData("non-finite coordinate".into()));
        }
        let ordinal = self.total;
        self.total += 1;
        match &mut self.bounds {
            Some(bounds) => bounds.include(point.xyz),
            None => {
                self.bounds = Some(Bounds {
                    min: point.xyz,
                    max: point.xyz,
                })
            }
        }
        self.has_rgb |= point.rgb.is_some();
        self.has_intensity |= point.intensity.is_some();
        self.has_classification |= point.classification.is_some();

        if self.points.len() < self.limit {
            self.points.push(point);
            self.ordinals.push(ordinal);
        } else {
            // Reservoir sampling gives every input point the same inclusion chance.
            self.random_state ^= self.random_state << 13;
            self.random_state ^= self.random_state >> 7;
            self.random_state ^= self.random_state << 17;
            let index = self.random_state % self.total;
            if index < self.limit as u64 {
                self.points[index as usize] = point;
                self.ordinals[index as usize] = ordinal;
            }
        }
        Ok(())
    }

    fn finish(self, path: PathBuf) -> Result<PointCloud, LoadError> {
        let bounds = self
            .bounds
            .ok_or_else(|| LoadError::InvalidData("file contains no points".into()))?;
        Ok(PointCloud {
            path,
            total_points: self.total,
            bounds,
            points: self.points,
            point_ordinals: self.ordinals,
            has_rgb: self.has_rgb,
            has_intensity: self.has_intensity,
            has_classification: self.has_classification,
            scan_poses: Vec::new(),
            scan_ranges: Vec::new(),
            scan_images: Vec::new(),
            provisional: false,
            source_stamp: None,
            // The pass that fills a collector meets every scan of the source.
            scan_ranges_known: true,
        })
    }
}

fn read_las(
    path: &Path,
    push: &mut impl FnMut(Point, &las::Point) -> Result<(), LoadError>,
) -> Result<(), LoadError> {
    let mut reader = las::Reader::from_path(path)?;
    // The LAZ reader only uses its parallel decompressor for read_points_into;
    // calling read() for every point silently takes the serial path. Eight
    // default 50,000-point chunks bound memory while using multiple cores.
    let batch_limit = if reader.header().point_format().is_compressed {
        400_000
    } else {
        16_384
    };
    read_las_batches(&mut reader, push, batch_limit)
}

fn read_las_batches(
    reader: &mut las::Reader,
    push: &mut impl FnMut(Point, &las::Point) -> Result<(), LoadError>,
    batch_limit: usize,
) -> Result<(), LoadError> {
    let format = *reader.header().point_format();
    let mut batch = Vec::with_capacity(batch_limit);
    loop {
        batch.clear();
        if reader.read_points_into(batch_limit as u64, &mut batch)? == 0 {
            break;
        }
        for point in &batch {
            push(convert_las_point(point, format), point)?;
        }
    }
    Ok(())
}

fn convert_las_point(point: &las::Point, format: las::point::Format) -> Point {
    let rgb = point.color.map(|color| {
        let channels = [color.red, color.green, color.blue];
        if channels.iter().all(|channel| *channel <= 255) {
            channels.map(|channel| channel as u8)
        } else {
            channels.map(|channel| (channel / 257) as u8)
        }
    });
    Point {
        xyz: [point.x, point.y, point.z],
        rgb,
        intensity: Some(point.intensity),
        // las-rs exposes legacy class 12 as Unclassified plus an overlap flag.
        // Extended records encode the class and the flag independently.
        classification: Some(if !format.is_extended && point.is_overlap {
            12
        } else {
            u8::from(point.classification)
        }),
    }
}

/// Open a text scan at its first content byte, after any leading UTF-8 BOM.
fn open_text_scan(path: &Path) -> std::io::Result<BufReader<File>> {
    let mut input = BufReader::new(File::open(path)?);
    let utf8_bom = "\u{feff}".as_bytes();
    if input.fill_buf()?.starts_with(utf8_bom) {
        input.consume(utf8_bom.len());
    }
    Ok(input)
}

#[derive(Clone, Copy)]
struct TextColumns {
    intensity: Option<usize>,
    rgb: Option<[usize; 3]>,
    classification: Option<usize>,
}

impl TextColumns {
    // Legacy text layouts infer intensity and RGB from the row width after
    // excluding the named CSV classification field, wherever it occurs.
    fn positional(width: usize, classification: Option<usize>) -> Self {
        let count = width - usize::from(classification.is_some());
        let index = |i| i + usize::from(classification.is_some_and(|class| class <= i));
        let has_intensity = count == 4 || count >= 7;
        let start = if has_intensity { 4 } else { 3 };
        Self {
            intensity: has_intensity.then(|| index(3)),
            rgb: (count >= 6).then(|| [index(start), index(start + 1), index(start + 2)]),
            classification,
        }
    }

    fn csv_header(fields: &[&str], line: usize) -> Result<Option<Self>, LoadError> {
        let mut intensity = None;
        let mut classification = None;
        let mut channels = [None; 3];
        let mut custom_labels = false;
        let mut duplicate = None;
        for (index, &name) in fields.iter().enumerate().skip(3) {
            let slot = match name.to_ascii_lowercase().as_str() {
                "intensity" => &mut intensity,
                "classification" => &mut classification,
                "red" | "r" => &mut channels[0],
                "green" | "g" => &mut channels[1],
                "blue" | "b" => &mut channels[2],
                _ => {
                    custom_labels = true;
                    continue;
                }
            };
            if slot.is_some() {
                duplicate = Some(name);
            } else {
                *slot = Some(index);
            }
        }
        // Keep positional parsing for legacy/custom headers and bare XYZ.
        if custom_labels || fields.len() == 3 {
            return Ok(classification.map(|i| Self::positional(fields.len(), Some(i))));
        }
        if let Some(name) = duplicate {
            return Err(LoadError::InvalidData(format!(
                "duplicate CSV attribute {name} on line {line}"
            )));
        }
        let rgb = match channels {
            [Some(r), Some(g), Some(b)] => Some([r, g, b]),
            [None, None, None] => None,
            _ => {
                return Err(LoadError::InvalidData(format!(
                    "incomplete RGB header on line {line}"
                )))
            }
        };
        Ok(Some(Self {
            intensity,
            rgb,
            classification,
        }))
    }
}

fn read_text(
    path: &Path,
    push: &mut impl FnMut(Point) -> Result<(), LoadError>,
    extension: &str,
) -> Result<(), LoadError> {
    let mut csv_header = None;
    let mut coordinate_columns = [0, 1, 2];
    let reader = open_text_scan(path)?;
    let mut check_pts_header = extension == "pts";
    let mut points_read = 0u64;
    let mut declared_points = None;
    for (line_number, line) in reader.lines().enumerate() {
        let line = line?;
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        if check_pts_header {
            check_pts_header = false;
            declared_points = line.parse::<u64>().ok();
            if declared_points.is_some() {
                continue;
            }
        }
        let fields: Vec<&str> = line
            .split(|character: char| {
                character.is_ascii_whitespace() || character == ',' || character == ';'
            })
            .filter(|field| !field.is_empty())
            .collect();
        if fields.len() < 3 {
            return Err(LoadError::InvalidData(format!(
                "line {} has fewer than three coordinates",
                line_number + 1
            )));
        }
        if points_read == 0 {
            let mut is_header = fields[0].eq_ignore_ascii_case("x");
            if extension == "csv" {
                let axes = ["x", "y", "z"];
                let positions = axes.map(|axis| {
                    fields[..3]
                        .iter()
                        .position(|name| name.eq_ignore_ascii_case(axis))
                });
                if let [Some(x), Some(y), Some(z)] = positions {
                    coordinate_columns = [x, y, z];
                    is_header = true;
                } else if fields[..3]
                    .iter()
                    .all(|name| axes.iter().any(|axis| name.eq_ignore_ascii_case(axis)))
                {
                    return Err(LoadError::InvalidData(format!(
                        "duplicate coordinate axis on line {}",
                        line_number + 1
                    )));
                }
                if is_header {
                    csv_header = TextColumns::csv_header(&fields, line_number + 1)?
                        .map(|columns| (fields.len(), columns));
                }
            }
            if is_header {
                continue;
            }
        }
        let [Ok(x), Ok(y), Ok(z)] = coordinate_columns.map(|i| fields[i].parse::<f64>()) else {
            return Err(LoadError::InvalidData(format!(
                "invalid coordinate on line {}",
                line_number + 1
            )));
        };
        let columns = if let Some((width, columns)) = csv_header {
            if fields.len() != width {
                return Err(LoadError::InvalidData(format!(
                    "expected {width} CSV fields on line {}",
                    line_number + 1
                )));
            }
            columns
        } else {
            TextColumns::positional(fields.len(), None)
        };
        let classification = if let Some(index) = columns.classification {
            Some(fields[index].parse::<u8>().map_err(|_| {
                LoadError::InvalidData(format!(
                    "invalid classification on line {}",
                    line_number + 1
                ))
            })?)
        } else {
            None
        };
        let intensity = if let Some(index) = columns.intensity {
            let raw = fields[index].parse::<f64>().map_err(|_| {
                LoadError::InvalidData(format!("invalid intensity on line {}", line_number + 1))
            })?;
            let normalized = if raw < 0.0 {
                (raw + 2048.0) / 4095.0
            } else if raw <= 1.0 {
                raw
            } else {
                raw / 255.0
            };
            Some((normalized.clamp(0.0, 1.0) * 65535.0).round() as u16)
        } else {
            None
        };
        let rgb = if let Some(indices) = columns.rgb {
            let [r, g, b] = indices.map(|index| fields[index].parse::<u8>());
            let (Ok(r), Ok(g), Ok(b)) = (r, g, b) else {
                return Err(LoadError::InvalidData(format!(
                    "invalid RGB color on line {}",
                    line_number + 1
                )));
            };
            Some([r, g, b])
        } else {
            None
        };
        push(Point {
            xyz: [x, y, z],
            rgb,
            intensity,
            classification,
        })?;
        points_read += 1;
    }
    if let Some(expected) = declared_points.filter(|&count| points_read < count) {
        return Err(LoadError::InvalidData(format!(
            "truncated PTS: header declares {expected} points, found {points_read}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The parts of two opened clouds that the window shows and keeps.
    fn assert_same_cloud(left: &PointCloud, right: &PointCloud) {
        assert_eq!(left.total_points, right.total_points);
        assert_eq!(left.bounds, right.bounds);
        assert_eq!(left.points.len(), right.points.len());
        assert!(left.points.iter().zip(&right.points).all(|(a, b)| {
            a.xyz == b.xyz
                && a.rgb == b.rgb
                && a.intensity == b.intensity
                && a.classification == b.classification
        }));
        assert_eq!(left.point_ordinals, right.point_ordinals);
        assert_eq!(
            (left.has_rgb, left.has_intensity, left.has_classification),
            (right.has_rgb, right.has_intensity, right.has_classification)
        );
        assert_eq!(left.scan_poses, right.scan_poses);
        assert_eq!(left.scan_ranges, right.scan_ranges);
        assert!(!left.provisional && !right.provisional);
    }

    /// Open a source with snapshots in steps from `steps_from` stated points.
    fn open_in_steps(
        path: &Path,
        sample_limit: usize,
        steps_from: u64,
    ) -> (PointCloud, Vec<PointCloud>) {
        let mut shown = Vec::new();
        let mut show = |cloud: &PointCloud| {
            shown.push(cloud.clone());
            Ok(())
        };
        let showing = snapshots::Showing {
            dense_from: u64::MAX,
            steps_from,
        };
        let cloud = open_showing(
            path,
            sample_limit,
            |_| Ok(()),
            Some((&mut show, showing)),
            None,
        )
        .unwrap();
        (cloud, shown)
    }

    /// A PLY file of 20,000 points with every attribute.
    fn steps_source(directory: &Path) -> PathBuf {
        let source = directory.join("steps.ply");
        let points: Vec<Point> = (0..20_000u32)
            .map(|index| Point {
                xyz: [
                    f64::from(index) * 0.01,
                    f64::from(index % 97),
                    f64::from(index / 97) * 0.5,
                ],
                rgb: Some([(index % 256) as u8, 7, 9]),
                intensity: Some((index % 4_000) as u16),
                classification: Some(2),
            })
            .collect();
        test_shapes::write_cloud(&points, &source);
        source
    }

    #[test]
    fn showing_a_source_in_steps_leaves_the_opened_cloud_as_it_was() {
        let directory = tempfile::tempdir().unwrap();
        let source = steps_source(directory.path());
        let plain = open(&source, 500).unwrap();
        let (stepped, shown) = open_in_steps(&source, 500, 1);
        assert_same_cloud(&stepped, &plain);
        // A snapshot at every tenth of the stated points but the last, each
        // from the same sample as the checked cloud, spread over what was
        // read and counting what the source states.
        assert_eq!(shown.len(), 9);
        for (step, cloud) in shown.iter().enumerate() {
            let read = 2_000 * (step as u64 + 1);
            assert!(cloud.provisional);
            assert_eq!(cloud.total_points, 20_000);
            assert_eq!(cloud.points.len(), 500);
            assert!(cloud.point_ordinals.iter().all(|ordinal| *ordinal < read));
            assert!(cloud
                .point_ordinals
                .iter()
                .any(|ordinal| *ordinal < read / 10));
            assert!(cloud
                .point_ordinals
                .iter()
                .any(|ordinal| *ordinal >= read * 9 / 10));
            assert!(cloud.has_rgb && cloud.has_intensity);
        }
        // Too small for the minimum the window uses: no snapshot at all.
        let (unshown, none) = open_in_steps(&source, 500, snapshots::STEP_MIN_POINTS);
        assert!(none.is_empty());
        assert_same_cloud(&unshown, &plain);
        let mut called = false;
        let public = open_with_snapshots(
            &source,
            500,
            |_| Ok(()),
            |_| {
                called = true;
                Ok(())
            },
        )
        .unwrap();
        assert!(!called);
        assert_same_cloud(&public, &plain);
        let steps = open_with_steps(&source, 500, |_| Ok(()), |_| Ok(())).unwrap();
        assert_same_cloud(&steps, &plain);
    }

    /// A LAS file, a LAZ file in chunks of the same size and one in chunks
    /// of varying size, each of the same 20,000 points.
    fn las_files(directory: &Path) -> [PathBuf; 3] {
        let points = las_points();
        let files = [
            directory.join("plain.las"),
            directory.join("fixed.laz"),
            directory.join("varying.laz"),
        ];
        write_las(&files[0], &points);
        write_las(&files[1], &points);
        write_laz_of_varying_chunks(&files[2], &points);
        files
    }

    /// 20,000 points of a LAS file with intensity and a class.
    fn las_points() -> Vec<las::Point> {
        (0..20_000u32)
            .map(|index| las::Point {
                x: f64::from(index) * 0.01,
                y: f64::from(index % 97),
                z: f64::from(index / 97) * 0.5,
                intensity: (index % 4_000) as u16,
                classification: las::point::Classification::Ground,
                ..las::Point::default()
            })
            .collect()
    }

    /// Write `points` as a LAS file, or a LAZ file in chunks of the same
    /// size, as the writer of las makes them.
    fn write_las(path: &Path, points: &[las::Point]) {
        let header = las::Builder::from((1, 2)).into_header().unwrap();
        let mut writer = las::Writer::from_path(path, header).unwrap();
        for point in points {
            writer.write_point(point.clone()).unwrap();
        }
        writer.close().unwrap();
    }

    /// Write `points` as a LAZ file whose chunks hold 3,000, 1,000, 5,000,
    /// 6,500 and 4,500 points, as some writers make them.
    fn write_laz_of_varying_chunks(path: &Path, points: &[las::Point]) {
        let mut builder = las::Builder::from((1, 2));
        builder.point_format.is_compressed = true;
        let items = laz::LazItemRecordBuilder::default_for_point_format_id(
            builder.point_format.to_u8().unwrap(),
            0,
        )
        .unwrap();
        let vlr = laz::LazVlrBuilder::new(items)
            .with_variable_chunk_size()
            .build();
        let mut data = Vec::new();
        vlr.write_to(&mut data).unwrap();
        builder.vlrs.push(las::Vlr {
            user_id: laz::LazVlr::USER_ID.to_owned(),
            record_id: laz::LazVlr::RECORD_ID,
            description: laz::LazVlr::DESCRIPTION.to_owned(),
            data,
        });
        let mut header = builder.into_header().unwrap();
        for point in points {
            header.add_point(point);
        }
        let mut file = std::io::BufWriter::new(File::create(path).unwrap());
        header.write_to(&mut file).unwrap();
        let mut compressor = laz::LasZipCompressor::new(file, vlr).unwrap();
        let mut record = Vec::new();
        for (index, point) in points.iter().enumerate() {
            record.clear();
            point
                .clone()
                .into_raw(header.transforms())
                .unwrap()
                .write_to(&mut record, header.point_format())
                .unwrap();
            compressor.compress_one(&record).unwrap();
            if [3_000, 4_000, 9_000, 15_500].contains(&(index + 1)) {
                compressor.finish_current_chunk().unwrap();
            }
        }
        compressor.done().unwrap();
    }

    #[test]
    fn las_and_laz_files_read_in_full_are_shown_in_steps() {
        let directory = tempfile::tempdir().unwrap();
        for path in &las_files(directory.path()) {
            let name = path.display();
            // The header states the count the steps are a tenth of.
            assert_eq!(snapshots::stated_points(path), Some(20_000), "{name}");
            let whole = open(path, 500).unwrap();
            assert_eq!(whole.total_points, 20_000, "{name}");
            let (stepped, shown) = open_in_steps(path, 500, 1);
            assert_same_cloud(&stepped, &whole);
            assert_eq!(shown.len(), 9, "{name}");
            for (step, cloud) in shown.iter().enumerate() {
                let read = 2_000 * (step as u64 + 1);
                assert!(cloud.provisional);
                assert_eq!(cloud.total_points, 20_000);
                assert_eq!(cloud.points.len(), 500);
                assert!(cloud.point_ordinals.iter().all(|ordinal| *ordinal < read));
                assert!(cloud
                    .point_ordinals
                    .iter()
                    .any(|ordinal| *ordinal >= read * 9 / 10));
                assert!(cloud.has_intensity && cloud.has_classification);
            }
            // As the window reads such a file: no steps below a million
            // stated points, and the same cloud.
            let mut called = false;
            let read = open_with_steps(
                path,
                500,
                |_| Ok(()),
                |_| {
                    called = true;
                    Ok(())
                },
            )
            .unwrap();
            assert!(!called);
            assert_same_cloud(&read, &whole);
        }
    }

    #[test]
    fn las_preview_uses_the_header_when_the_extension_disagrees() {
        let directory = tempfile::tempdir().unwrap();
        let [plain, fixed, varying] = las_files(directory.path());
        for (original, extension) in [(&plain, "laz"), (&fixed, "las")] {
            let renamed = original.with_extension(extension);
            std::fs::copy(original, &renamed).unwrap();
            let expected = open_las_preview(original, 500).unwrap();
            let actual = open_las_preview(&renamed, 500).unwrap();
            assert_same_cloud(&actual, &expected);
        }

        let renamed = varying.with_extension("las");
        std::fs::copy(&varying, &renamed).unwrap();
        assert!(open_las_preview(&renamed, 500).is_err());
        let expected = open_las_sample(&varying, 500, |_| Ok(())).unwrap();
        let actual = open_las_sample(&renamed, 500, |_| Ok(())).unwrap();
        assert_same_cloud(&actual, &expected);
    }

    #[test]
    fn a_laz_file_that_cannot_be_sampled_in_place_is_read_in_steps() {
        let directory = tempfile::tempdir().unwrap();
        let [plain, fixed, varying] = las_files(directory.path());
        let showing = snapshots::Showing {
            dense_from: u64::MAX,
            steps_from: 1,
        };
        // Sampled in place: points spread through the file, at once.
        for path in [&plain, &fixed] {
            let unshown = |_: &PointCloud| -> Result<(), LoadError> { panic!("no steps") };
            let sampled = las_sample(path, 500, unshown, showing).unwrap();
            let preview = open_las_preview(path, 500).unwrap();
            assert_eq!(sampled.points.len(), 500);
            assert_eq!(sampled.total_points, 20_000);
            assert_eq!(sampled.bounds, preview.bounds);
            assert!(sampled
                .points
                .iter()
                .zip(&preview.points)
                .all(|(a, b)| a.xyz == b.xyz));
        }
        // The chunk of a point cannot be found in chunks of varying size:
        // the whole file is read, and shown in steps on the way.
        assert!(open_las_preview(&varying, 500).is_err());
        let mut shown = Vec::new();
        let read = las_sample(
            &varying,
            500,
            |cloud| {
                shown.push(cloud.clone());
                Ok(())
            },
            showing,
        )
        .unwrap();
        let whole = open(&varying, 500).unwrap();
        assert_same_cloud(&read, &whole);
        assert_eq!(shown.len(), 9);
        assert!(shown.iter().all(|cloud| cloud.provisional));
        // What the window calls: the same cloud, and no steps below a
        // million stated points.
        let public = open_las_sample(&varying, 500, |_| Ok(())).unwrap();
        assert_same_cloud(&public, &whole);
    }

    #[test]
    fn a_scan_indexed_while_it_is_read_is_shown_in_the_same_steps() {
        let directory = tempfile::tempdir().unwrap();
        let source = steps_source(directory.path());
        let plain = open(&source, 500).unwrap();
        let mut previews = Vec::new();
        let showing = snapshots::Showing {
            dense_from: u64::MAX,
            steps_from: 1,
        };
        let (cloud, index) = octree::OctreeIndex::open_and_build(
            &source,
            500,
            octree::IndexConfig {
                scratch_dir: Some(directory.path().join("cache")),
                ..octree::IndexConfig::default()
            },
            Some(showing),
            None,
            |preview| {
                previews.push(preview.clone());
                Ok(())
            },
            |_| Ok(()),
        )
        .unwrap();
        assert_same_cloud(&cloud, &plain);
        assert_eq!(index.root.total_points, 20_000);
        // Nine steps, then the checked cloud before the tree is built.
        assert_eq!(previews.len(), 10);
        assert!(previews[..9].iter().all(|preview| preview.provisional));
        assert_same_cloud(&previews[9], &plain);
    }

    #[test]
    fn an_e57_scan_shown_in_steps_keeps_its_stations_and_its_result() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("stations.e57");
        let first: Vec<bool> = (0..400).map(|record| record % 4 != 0).collect();
        let second = vec![true; 400];
        e57_points::tests::write_scans(&source, &[(true, &first), (true, &second)]);
        let plain = open(&source, 50).unwrap();
        let (stepped, shown) = open_in_steps(&source, 50, 1);
        assert_same_cloud(&stepped, &plain);
        assert_eq!(plain.scan_poses.len(), 2);
        // The stated count is the records, of which a quarter of the first
        // scan's hold no point: the pass ends before the last step.
        assert_eq!(plain.total_points, 700);
        assert_eq!(shown.len(), 8);
        for cloud in &shown {
            assert!(cloud.provisional);
            assert_eq!(cloud.total_points, 800);
            assert_eq!(cloud.scan_poses, plain.scan_poses);
            assert!(cloud.scan_ranges.is_empty());
        }
    }

    #[test]
    fn reservoir_keeps_bound_and_count() {
        let mut collector = Collector::new(3);
        for index in 0..10_000 {
            collector
                .push(Point {
                    xyz: [index as f64, 0.0, 0.0],
                    rgb: None,
                    intensity: None,
                    classification: None,
                })
                .unwrap();
        }
        let cloud = collector.finish(PathBuf::from("test.xyz")).unwrap();
        assert_eq!(cloud.total_points, 10_000);
        assert_eq!(cloud.points.len(), 3);
        assert_eq!(cloud.bounds.min, [0.0, 0.0, 0.0]);
        assert_eq!(cloud.bounds.max, [9_999.0, 0.0, 0.0]);
    }

    #[test]
    fn station_lookup_searches_the_scan_ranges() {
        let mut collector = Collector::new(10);
        for index in 0..10 {
            collector
                .push(Point {
                    xyz: [f64::from(index), 0.0, 0.0],
                    rgb: None,
                    intensity: None,
                    classification: None,
                })
                .unwrap();
        }
        let mut cloud = collector.finish(PathBuf::from("scans.xyz")).unwrap();
        let pose = |x: f64| ScanPose {
            label: format!("Scan {x}"),
            position: [x, 0.0, 0.0],
            axes: None,
        };
        assert!(cloud.scan_ranges.is_empty());
        assert_eq!(cloud.station_of(0), None);

        // One file per station: every point is its own, without ranges.
        cloud.scan_poses = vec![pose(1.0)];
        assert_eq!(cloud.station_of(0), Some(0));
        assert_eq!(cloud.station_of(9), Some(0));
        assert_eq!(cloud.station_of(10), None);
        assert_eq!(cloud.station_of(u64::MAX), None);

        // Several stations and nothing that tells their points apart.
        cloud.scan_poses = vec![pose(1.0), pose(2.0), pose(3.0)];
        assert!((0..10).all(|ordinal| cloud.station_of(ordinal).is_none()));

        let range = |first_ordinal, station| ScanRange {
            first_ordinal,
            station,
        };
        cloud.scan_ranges = vec![
            range(0, Some(0)),
            // A scan without a station.
            range(3, None),
            // An empty scan begins where the next one does.
            range(5, Some(1)),
            range(5, Some(2)),
            // A station the cloud does not have.
            range(8, Some(9)),
        ];
        let stations: Vec<_> = (0..11).map(|ordinal| cloud.station_of(ordinal)).collect();
        assert_eq!(
            stations,
            [
                Some(0),
                Some(0),
                Some(0),
                None,
                None,
                Some(2),
                Some(2),
                Some(2),
                None,
                None,
                None
            ]
        );
        assert_eq!(cloud.station_pose(2).unwrap().position, [1.0, 0.0, 0.0]);
        assert_eq!(cloud.station_pose(7).unwrap().position, [3.0, 0.0, 0.0]);
        assert!(cloud.station_pose(4).is_none());
        assert!(cloud.station_pose(u64::MAX).is_none());

        // A single station does not claim the points of a scan without one.
        cloud.scan_poses = vec![pose(1.0)];
        cloud.scan_ranges = vec![range(0, None), range(4, Some(0))];
        assert_eq!(cloud.station_of(3), None);
        assert_eq!(cloud.station_of(4), Some(0));

        // A provisional cloud tells no station: its count is the stated one
        // and its ordinals are not checked against it.
        assert!(cloud.scan_ranges_known());
        cloud.provisional = true;
        assert!(!cloud.scan_ranges_known());
        assert_eq!(cloud.station_of(4), None);
        assert!(cloud.station_pose(4).is_none());
        assert!(cloud.read_scan_ranges(|_| Ok(())).is_err());
    }

    #[test]
    fn open_reports_bounded_progress_and_allows_cancellation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("progress.xyz");
        std::fs::write(&path, "1 2 3\n".repeat(65_537)).unwrap();
        let mut updates = Vec::new();
        let cloud = open_with_progress(&path, 10, |count| {
            updates.push(count);
            Ok(())
        })
        .unwrap();
        assert_eq!(updates, [65_536, 65_537]);
        assert_eq!(cloud.total_points, 65_537);
        assert_eq!(cloud.points.len(), 10);
        assert!(matches!(
            open_with_progress(&path, 10, |_| Err(LoadError::Cancelled)),
            Err(LoadError::Cancelled)
        ));
    }

    #[test]
    fn parses_text_header_and_color() {
        let path = std::env::temp_dir().join(format!("pointcloud-core-{}.csv", std::process::id()));
        std::fs::write(&path, "x,y,z,r,g,b\n1,2,3,12,34,56\n4,5,6,77,88,99\n").unwrap();
        let cloud = open(&path, 1).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(cloud.total_points, 2);
        assert_eq!(cloud.bounds.min, [1.0, 2.0, 3.0]);
        assert_eq!(cloud.bounds.max, [4.0, 5.0, 6.0]);
        assert!(cloud.has_rgb);
    }

    #[test]
    fn utf8_bom_preserves_text_scan_headers_and_the_first_point() {
        let dir = tempfile::tempdir().unwrap();
        for (extension, text) in [
            (
                "csv",
                "x,y,z,intensity,red,green,blue,classification\r\n12,23,34,291,65,66,67,42\r\n",
            ),
            ("pts", "1\r\n12 23 34 291 65 66 67\r\n"),
            ("xyz", "12 23 34\r\n"),
        ] {
            let path = dir.path().join(format!("scan.{extension}"));
            std::fs::write(&path, text).unwrap();
            let expected = open(&path, 10).unwrap();
            std::fs::write(&path, format!("\u{feff}{text}")).unwrap();
            assert_same_cloud(&expected, &open(&path, 10).unwrap());
        }
    }

    #[test]
    fn classified_csv_keeps_intensity_and_rgb_independent() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("points.CSV");
        for (header, row, class, intensity, rgb) in [
            ("classification", "0", 0, None, None),
            ("intensity,classification", "0.5,12", 12, Some(32768), None),
            ("Classification,intensity", "5,0.5", 5, Some(32768), None),
            (
                "red,green,blue,classification",
                "1,2,3,255",
                255,
                None,
                Some([1, 2, 3]),
            ),
            (
                "intensity,red,green,blue,classification",
                "0.5,1,2,3,42",
                42,
                Some(32768),
                Some([1, 2, 3]),
            ),
        ] {
            std::fs::write(&file, format!("x,y,z,{header}\n1,2,3,{row}\n")).unwrap();
            let cloud = open(&file, 10).unwrap();
            let point = cloud.points[0];
            assert_eq!(point.classification, Some(class));
            assert_eq!(point.intensity, intensity);
            assert_eq!(point.rgb, rgb);
        }
        for row in ["1,2,3", "1,2,3,256", "1,2,3,-1"] {
            std::fs::write(&file, format!("x,y,z,classification\n{row}\n")).unwrap();
            assert!(open(&file, 10).unwrap_err().to_string().contains("line 2"));
        }
    }

    #[test]
    fn csv_reads_the_declared_order_of_the_coordinate_axes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("survey.csv");
        let labels = ["X", "y", "Z"];
        let xyz = [208499.663, 475000.202, 6.41];
        for [a, b, c] in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            let csv = format!(
                "{},{},{},b,r,g,classification\n{},{},{},92,81,86,2\n",
                labels[a], labels[b], labels[c], xyz[a], xyz[b], xyz[c]
            );
            std::fs::write(&file, csv).unwrap();
            let point = open(&file, 10).unwrap().points[0];
            assert_eq!(point.xyz, xyz);
            assert_eq!(point.rgb, Some([81, 86, 92]));
            assert_eq!(point.classification, Some(2));
        }
        std::fs::write(&file, "# survey\nx,z,x\n1,2,3\n").unwrap();
        assert!(open(&file, 10)
            .unwrap_err()
            .to_string()
            .contains("duplicate coordinate axis on line 2"));
    }

    #[test]
    fn csv_reads_named_attributes_in_source_column_order() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ordered.csv");
        for (attributes, values, intensity, class) in [
            ("B,g,R", "67,66,65", None, None),
            (
                "red,green,blue,intensity",
                "65,66,67,100",
                Some(25700),
                None,
            ),
            (
                "b,classification,red,intensity,G",
                "67,42,65,0.5,66",
                Some(32768),
                Some(42),
            ),
        ] {
            std::fs::write(&file, format!("x,y,z,{attributes}\n12,23,34,{values}\n")).unwrap();
            let point = open(&file, 10).unwrap().points[0];
            assert_eq!(point.xyz, [12., 23., 34.]);
            assert_eq!(point.rgb, Some([65, 66, 67]));
            assert_eq!(point.intensity, intensity);
            assert_eq!(point.classification, class);
        }
    }

    #[test]
    fn csv_checks_named_headers_and_keeps_legacy_layouts() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cloud.csv");
        for (text, error) in [
            (
                "x,y,z,r,red,b\n1,2,3,4,5,6\n",
                "duplicate CSV attribute red on line 1",
            ),
            ("x,y,z,r,b\n1,2,3,4,5\n", "incomplete RGB header on line 1"),
            (
                "x,y,z,b,g,r\n1,2,3,4,5\n",
                "expected 6 CSV fields on line 2",
            ),
        ] {
            std::fs::write(&file, text).unwrap();
            assert!(open(&file, 10).unwrap_err().to_string().contains(error));
        }
        let text = "x,y,z,signal,classification,c1,c2,c3\n1,2,3,0.5,42,65,66,67\n";
        std::fs::write(&file, text).unwrap();
        let point = open(&file, 10).unwrap().points[0];
        assert_eq!(point.rgb, Some([65, 66, 67]));
        assert_eq!(point.intensity, Some(32768));
        assert_eq!(point.classification, Some(42));
    }

    #[test]
    fn pts_reports_a_short_count_and_keeps_headerless_scans() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scan.pts");
        for (contents, expected) in [("# scan\n3\n1 2 3\n\n// gap\n4 5 6\n", 2), ("3\n", 0)] {
            std::fs::write(&path, contents).unwrap();
            let error = visit_points(&path, &mut |_| Ok(())).unwrap_err();
            assert!(error.to_string().contains(&format!(
                "truncated PTS: header declares 3 points, found {expected}"
            )));
        }
        for header in ["2\n", "", "1\n"] {
            std::fs::write(&path, format!("{header}0 1 2\n3 4 5\n")).unwrap();
            assert_eq!(open(&path, 1).unwrap().total_points, 2);
        }
    }

    #[test]
    fn parses_pts_intensity_before_rgb() {
        let path = std::env::temp_dir().join(format!("pointcloud-core-{}.pts", std::process::id()));
        std::fs::write(&path, "1\n1 2 3 128 10 20 30\n").unwrap();
        let cloud = open(&path, 10).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(cloud.total_points, 1);
        assert_eq!(cloud.points[0].rgb, Some([10, 20, 30]));
        assert!(cloud.points[0].intensity.is_some());
    }

    #[test]
    fn reads_las_and_laz_color_and_classification() {
        for extension in ["las", "laz"] {
            let path = std::env::temp_dir().join(format!(
                "pointcloud-core-{}-{extension}.{extension}",
                std::process::id()
            ));
            let mut builder = las::Builder::from((1, 2));
            builder.point_format = las::point::Format::new(2).unwrap();
            builder.transforms.x = las::Transform {
                scale: 0.125,
                offset: 10.5,
            };
            builder.transforms.y = las::Transform {
                scale: 0.0625,
                offset: -1.25,
            };
            builder.transforms.z = las::Transform {
                scale: 0.015625,
                offset: 48.5,
            };
            let header = builder.into_header().unwrap();
            let mut writer = las::Writer::from_path(&path, header).unwrap();
            writer
                .write_point(las::Point {
                    x: 12.0,
                    y: 34.0,
                    z: 56.0,
                    color: Some(las::Color {
                        red: 65535,
                        green: 0,
                        blue: 32768,
                    }),
                    classification: las::point::Classification::Ground,
                    intensity: 1234,
                    ..las::Point::default()
                })
                .unwrap();
            drop(writer);

            let (quick, grid) = open_las_header_with_grid(&path).unwrap();
            assert_eq!(grid.scale, [0.125, 0.0625, 0.015625]);
            assert_eq!(grid.offset, [10.5, -1.25, 48.5]);
            assert_eq!(quick.total_points, 1);
            assert_eq!(quick.bounds.min, [12.0, 34.0, 56.0]);
            assert!(quick.points.is_empty());
            quick.validate_source().unwrap();

            let preview = open_las_preview(&path, 1).unwrap();
            assert!(quick.same_source_revision(&preview));
            assert_eq!(preview.total_points, 1);
            assert_eq!(preview.bounds, quick.bounds);
            assert_eq!(preview.points.len(), 1);

            let cloud = open(&path, 10).unwrap();
            assert!(cloud.same_source_revision(&quick));
            assert_eq!(cloud.total_points, 1);
            assert_eq!(cloud.points[0].xyz, [12.0, 34.0, 56.0]);
            assert_eq!(cloud.points[0].rgb, Some([255, 0, 127]));
            assert_eq!(cloud.points[0].classification, Some(2));
            assert_eq!(cloud.points[0].intensity, Some(1234));

            let exported = path.with_extension("ply");
            export_full(&cloud, &exported, ExportFormat::PlyBinary).unwrap();
            let reopened = open(&exported, 10).unwrap();
            assert_eq!(reopened.points[0].classification, Some(2));
            assert_eq!(reopened.points[0].intensity, Some(1234));
            assert_eq!(reopened.points[0].rgb, Some([255, 0, 127]));
            std::fs::remove_file(path).unwrap();
            std::fs::remove_file(exported).unwrap();
        }
    }

    #[test]
    fn las_and_laz_batches_keep_point_order_and_stop_at_callback_error() {
        let dir = tempfile::tempdir().unwrap();
        for extension in ["las", "laz"] {
            let path = dir.path().join(format!("ordered.{extension}"));
            let mut builder = las::Builder::from((1, 2));
            builder.point_format = las::point::Format::new(2).unwrap();
            let mut writer = las::Writer::from_path(&path, builder.into_header().unwrap()).unwrap();
            for index in 0..7 {
                writer
                    .write_point(las::Point {
                        x: index as f64,
                        intensity: 100 + index as u16,
                        color: Some(las::Color {
                            red: index as u16 * 257,
                            green: 0,
                            blue: 0,
                        }),
                        ..las::Point::default()
                    })
                    .unwrap();
            }
            drop(writer);

            let mut reader = las::Reader::from_path(&path).unwrap();
            let mut points = Vec::new();
            read_las_batches(
                &mut reader,
                &mut |point, _| {
                    points.push(point);
                    Ok(())
                },
                2,
            )
            .unwrap();
            assert_eq!(points.len(), 7);
            for (index, point) in points.iter().enumerate() {
                assert_eq!(point.xyz[0], index as f64);
                assert_eq!(point.intensity, Some(100 + index as u16));
                assert_eq!(point.rgb, Some([index as u8, 0, 0]));
            }

            let mut reader = las::Reader::from_path(&path).unwrap();
            let mut visited = Vec::new();
            let stopped = read_las_batches(
                &mut reader,
                &mut |point, _| {
                    visited.push(point.xyz[0]);
                    if visited.len() == 3 {
                        Err(LoadError::Cancelled)
                    } else {
                        Ok(())
                    }
                },
                2,
            );
            assert!(matches!(stopped, Err(LoadError::Cancelled)));
            assert_eq!(visited, [0.0, 1.0, 2.0]);
        }
    }

    #[test]
    fn las_preview_samples_across_entire_source() {
        let dir = tempfile::tempdir().unwrap();
        for extension in ["las", "laz"] {
            let path = dir.path().join(format!("spread.{extension}"));
            let header = las::Builder::from((1, 2)).into_header().unwrap();
            let mut writer = las::Writer::from_path(&path, header).unwrap();
            for x in 0..1_000 {
                writer
                    .write_point(las::Point {
                        x: f64::from(x),
                        ..las::Point::default()
                    })
                    .unwrap();
            }
            drop(writer);
            let preview = open_las_preview(&path, 40).unwrap();
            assert_eq!(preview.total_points, 1_000);
            assert_eq!(preview.points.len(), 40);
            assert_eq!(preview.point_ordinals.len(), preview.points.len());
            for (point, ordinal) in preview.points.iter().zip(&preview.point_ordinals) {
                if extension == "laz" {
                    assert_eq!(*ordinal, u64::MAX);
                } else {
                    assert_eq!(point.xyz[0] as u64, *ordinal);
                }
            }
            assert_eq!(preview.bounds.min[0], 0.0);
            assert_eq!(preview.bounds.max[0], 999.0);
            assert_eq!(preview.points.first().unwrap().xyz[0], 0.0);
            // LAZ chunk seeking may land a few points before the requested
            // ordinal; preview coverage still reaches the far end.
            assert!(preview.points.last().unwrap().xyz[0] > 900.0);

            // Unequal block sizes must still cover the end of the file, even
            // when the budget leaves out just one point.
            for limit in [257, 999] {
                let preview = open_las_preview(&path, limit).unwrap();
                assert_eq!(preview.points.len(), limit);
                assert_eq!(preview.points.first().unwrap().xyz[0], 0.0);
                assert_eq!(
                    preview.points.last().unwrap().xyz[0],
                    999.0,
                    "{extension} {limit}"
                );
                assert!(preview
                    .points
                    .windows(2)
                    .all(|pair| pair[0].xyz[0] < pair[1].xyz[0]));
            }
        }
    }
}
