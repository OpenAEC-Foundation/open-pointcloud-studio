use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

use rayon::prelude::*;

use super::{
    convert_las_point, e57_points, visit_points, LoadError, OrientedBox, Point, PointCloud,
    SourceStamp,
};

// The LAZ compressor parallelizes only when a write contains multiple chunks.
// Eight default 50,000-point chunks keep memory bounded and can use eight cores.
const PARALLEL_LAZ_BATCH_POINTS: usize = 400_000;
const LAS_BATCH_POINTS: usize = 16_384;
const PARALLEL_FORMAT_BATCH_POINTS: usize = 65_536;
const FORMAT_CHUNK_POINTS: usize = 4_096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Xyz,
    Pts,
    Csv,
    PlyAscii,
    PlyBinary,
    Las,
    Laz,
    E57,
}

impl ExportFormat {
    pub const ALL: [Self; 8] = [
        Self::PlyBinary,
        Self::PlyAscii,
        Self::Las,
        Self::Laz,
        Self::E57,
        Self::Xyz,
        Self::Pts,
        Self::Csv,
    ];

    pub fn extension(self) -> &'static str {
        match self {
            Self::Xyz => "xyz",
            Self::Pts => "pts",
            Self::Csv => "csv",
            Self::PlyAscii | Self::PlyBinary => "ply",
            Self::Las => "las",
            Self::Laz => "laz",
            Self::E57 => "e57",
        }
    }
}

impl fmt::Display for ExportFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Xyz => "XYZ",
            Self::Pts => "PTS",
            Self::Csv => "CSV",
            Self::PlyAscii => "PLY (ASCII)",
            Self::PlyBinary => "PLY (binary)",
            Self::Las => "LAS",
            Self::Laz => "LAZ",
            Self::E57 => "E57",
        })
    }
}

/// Export the full source stream; the preview sample is never used as output.
/// The destination is replaced only after the entire export succeeds.
pub fn export_full(
    cloud: &PointCloud,
    destination: impl AsRef<Path>,
    format: ExportFormat,
) -> Result<(), LoadError> {
    if format == ExportFormat::E57
        && crate::is_e57(&cloud.path)
        && !crate::photo_edits::PhotoEdits::load(&cloud.path)?.is_empty()
    {
        return export_e57_filtered_count(
            cloud,
            destination.as_ref(),
            Some(cloud.total_points),
            1.0,
            [0.0; 3],
            &mut |_, _| true,
        )
        .map(|_| ());
    }
    let source_extension = cloud
        .path
        .extension()
        .and_then(|extension| extension.to_str());
    let source_is_las =
        source_extension.is_some_and(|extension| extension.eq_ignore_ascii_case("las"));
    let source_is_laz =
        source_extension.is_some_and(|extension| extension.eq_ignore_ascii_case("laz"));
    if matches!(
        (source_extension, format),
        (Some(extension), ExportFormat::Las) if extension.eq_ignore_ascii_case("las")
    ) || matches!(
        (source_extension, format),
        (Some(extension), ExportFormat::Laz) if extension.eq_ignore_ascii_case("laz")
    ) || matches!(
        (source_extension, format),
        (Some(extension), ExportFormat::E57) if extension.eq_ignore_ascii_case("e57")
    ) {
        return copy_full_source(cloud, destination.as_ref());
    }
    if (source_is_las || source_is_laz) && matches!(format, ExportFormat::Las | ExportFormat::Laz) {
        return reencode_las_full(cloud, destination.as_ref(), format);
    }
    export_where(cloud, destination, format, cloud.total_points, |_, _| true)
}

fn copy_full_source(cloud: &PointCloud, destination: &Path) -> Result<(), LoadError> {
    if destination == cloud.path
        || fs::canonicalize(destination).ok() == fs::canonicalize(&cloud.path).ok()
    {
        return Err(LoadError::InvalidData(
            "source and destination must differ".into(),
        ));
    }
    let expected_stamp = cloud
        .source_stamp
        .ok_or_else(|| LoadError::InvalidData("source identity is unavailable".into()))?;
    if SourceStamp::read(&cloud.path)? != expected_stamp {
        return Err(LoadError::InvalidData(
            "source changed since loading".into(),
        ));
    }
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temporary = tempfile::NamedTempFile::new_in(parent)?;
    fs::copy(&cloud.path, temporary.path())?;
    if SourceStamp::read(&cloud.path)? != expected_stamp {
        return Err(LoadError::InvalidData(
            "source changed during export".into(),
        ));
    }
    temporary
        .persist(destination)
        .map_err(|error| LoadError::Io(error.error))?;
    Ok(())
}

/// Finalize the temporary LAS/LAZ with the extrema a reader gets from its records.
pub(crate) fn finish_las_writer(mut writer: las::Writer<fs::File>) -> Result<(), LoadError> {
    if let Err(error) = writer.close() {
        // las-rs retries close in Drop and panics if it fails again.
        std::mem::forget(writer);
        return Err(error.into());
    }
    if writer.header().number_of_points() == 0 {
        return Ok(());
    }

    // las-rs rounds the header outwards but rounds records to the nearest grid
    // coordinate. Rounding the six original extrema as records avoids a second scan.
    let bounds = writer.header().bounds();
    let grid = *writer.header().transforms();
    let stored = |coordinate, transform: las::Transform| -> Result<f64, las::Error> {
        Ok(transform.direct(transform.inverse(coordinate)?))
    };
    let mut file = writer.into_inner()?;
    let mut header = las::raw::Header::read_from(&mut file)?;
    header.min_x = stored(bounds.min.x, grid.x)?;
    header.max_x = stored(bounds.max.x, grid.x)?;
    header.min_y = stored(bounds.min.y, grid.y)?;
    header.max_y = stored(bounds.max.y, grid.y)?;
    header.min_z = stored(bounds.min.z, grid.z)?;
    header.max_z = stored(bounds.max.z, grid.z)?;
    file.rewind()?;
    header.write_to(file)?;
    Ok(())
}

fn reencode_las_full(
    cloud: &PointCloud,
    destination: &Path,
    format: ExportFormat,
) -> Result<(), LoadError> {
    if destination == cloud.path
        || fs::canonicalize(destination).ok() == fs::canonicalize(&cloud.path).ok()
    {
        return Err(LoadError::InvalidData(
            "source and destination must differ".into(),
        ));
    }
    let expected_stamp = cloud
        .source_stamp
        .ok_or_else(|| LoadError::InvalidData("source identity is unavailable".into()))?;
    if SourceStamp::read(&cloud.path)? != expected_stamp {
        return Err(LoadError::InvalidData(
            "source changed since loading".into(),
        ));
    }
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temporary = tempfile::NamedTempFile::new_in(parent)?;
    let mut reader = las::Reader::from_path(&cloud.path)?;
    let mut builder =
        las::Builder::from(crate::las_crs::export_header(&cloud.path, reader.header())?);
    builder.point_format.is_compressed = format == ExportFormat::Laz;
    builder.vlrs.retain(|vlr| {
        !(vlr.record_id == 22204 && vlr.user_id.eq_ignore_ascii_case("laszip encoded"))
    });
    let options = las::WriterOptions::default().with_laz_parallelism(las::LazParallelism::Yes);
    let mut writer =
        las::Writer::with_options(temporary.reopen()?, builder.into_header()?, options)?;
    let read_result = (|| {
        let mut count = 0u64;
        let batch_limit = if format == ExportFormat::Laz {
            PARALLEL_LAZ_BATCH_POINTS
        } else {
            LAS_BATCH_POINTS
        };
        let mut batch = Vec::with_capacity(batch_limit);
        loop {
            batch.clear();
            let read = reader.read_points_into(batch_limit as u64, &mut batch)?;
            if read == 0 {
                break;
            }
            for point in &mut batch {
                point.scan_angle = las_scan_angle_for_write(point.scan_angle);
            }
            writer.write_points(&batch)?;
            count += read;
        }
        Ok::<u64, LoadError>(count)
    })();
    let close_result = finish_las_writer(writer);
    let count = read_result?;
    close_result?;
    if count != cloud.total_points || SourceStamp::read(&cloud.path)? != expected_stamp {
        return Err(LoadError::InvalidData(
            "source changed during export".into(),
        ));
    }
    temporary
        .persist(destination)
        .map_err(|error| LoadError::Io(error.error))?;
    Ok(())
}

/// Export every source point inside a section box, including points omitted
/// from the bounded preview. The box is axis-aligned `Bounds` or an
/// `OrientedBox` turned about the vertical. Stream the source once and patch
/// the exact PLY/PTS count in the temporary output before atomically saving.
pub fn export_section(
    cloud: &PointCloud,
    destination: impl AsRef<Path>,
    format: ExportFormat,
    section: impl Into<OrientedBox>,
) -> Result<u64, LoadError> {
    export_section_where(cloud, destination, format, section, |_, _| true)
}

/// Export a section of the full source stream with an additional edit filter.
pub fn export_section_where(
    cloud: &PointCloud,
    destination: impl AsRef<Path>,
    format: ExportFormat,
    section: impl Into<OrientedBox>,
    mut include: impl FnMut(u64, &Point) -> bool,
) -> Result<u64, LoadError> {
    let section: OrientedBox = section.into();
    if !section.is_valid() {
        return Err(LoadError::InvalidData("invalid section bounds".into()));
    }
    if format == ExportFormat::E57 && source_is_e57(cloud) {
        return export_e57_filtered_count(
            cloud,
            destination.as_ref(),
            None,
            1.0,
            [0.0; 3],
            &mut |ordinal, point| section.contains(point.xyz) && include(ordinal, point),
        );
    }
    if format == ExportFormat::E57 {
        return export_e57_map_with_images(
            cloud,
            destination,
            None,
            1.0,
            [0.0; 3],
            |ordinal, point| {
                (section.contains(point.xyz) && include(ordinal, &point)).then_some(point)
            },
        );
    }
    export_map_count(cloud, destination, format, None, |ordinal, point| {
        (section.contains(point.xyz) && include(ordinal, &point)).then_some(point)
    })
}

/// Export a full-resolution subset selected by source-point ordinal.
/// `expected_count` is checked so headers cannot silently disagree with data.
pub fn export_where(
    cloud: &PointCloud,
    destination: impl AsRef<Path>,
    format: ExportFormat,
    expected_count: u64,
    mut include: impl FnMut(u64, &Point) -> bool,
) -> Result<(), LoadError> {
    if format == ExportFormat::E57 && source_is_e57(cloud) {
        export_e57_filtered_count(
            cloud,
            destination.as_ref(),
            Some(expected_count),
            1.0,
            [0.0; 3],
            &mut include,
        )?;
        return Ok(());
    }
    if format == ExportFormat::E57 {
        return export_e57_map_with_images(
            cloud,
            destination,
            Some(expected_count),
            1.0,
            [0.0; 3],
            |ordinal, point| include(ordinal, &point).then_some(point),
        )
        .map(|_| ());
    }
    export_map(
        cloud,
        destination,
        format,
        expected_count,
        |ordinal, point| include(ordinal, &point).then_some(point),
    )
}

fn source_is_e57(cloud: &PointCloud) -> bool {
    cloud
        .path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("e57"))
}

/// Apply photo colours to raw E57 records without normalizing unrelated
/// attributes through the viewer's compact Point representation.
pub fn export_e57_colours_where(
    cloud: &PointCloud,
    destination: impl AsRef<Path>,
    expected_count: Option<u64>,
    scale: f64,
    translation: [f64; 3],
    colours: &crate::photo_colour::PointColours,
    mut include: impl FnMut(u64, &Point) -> bool,
) -> Result<Option<u64>, LoadError> {
    if !source_is_e57(cloud) {
        return Ok(None);
    }
    if !scale.is_finite() || scale <= 0.0 || !translation.iter().all(|v| v.is_finite()) {
        return Err(LoadError::InvalidData(
            "invalid E57 photo-colour transform".into(),
        ));
    }
    if colours.total() != cloud.total_points {
        return Err(LoadError::InvalidData(
            "photo colours belong to another source size".into(),
        ));
    }
    cloud.validate_source()?;
    export_e57_filtered_colours_count(
        cloud,
        destination.as_ref(),
        expected_count,
        scale,
        translation,
        &mut include,
        Some(colours),
    )
    .map(Some)
}

/// Preserve E57 scan identities and raw point fields while translating all
/// scanner poses. Returns `None` when a source scan has no pose, so callers
/// can use a coordinate-writing export instead of inventing a station.
pub fn export_e57_translated_where(
    cloud: &PointCloud,
    destination: impl AsRef<Path>,
    expected_count: Option<u64>,
    translation: [f64; 3],
    include: impl FnMut(u64, &Point) -> bool,
) -> Result<Option<u64>, LoadError> {
    export_e57_uniform_affine_where(
        cloud,
        destination,
        expected_count,
        1.0,
        translation,
        include,
    )
}

/// A positive uniform scale commutes with each scan's rigid rotation. Scale
/// local XYZ/range records and scanner translations while retaining all other
/// raw attributes and the original scan orientations.
pub fn export_e57_uniform_affine_where(
    cloud: &PointCloud,
    destination: impl AsRef<Path>,
    expected_count: Option<u64>,
    scale: f64,
    translation: [f64; 3],
    mut include: impl FnMut(u64, &Point) -> bool,
) -> Result<Option<u64>, LoadError> {
    if !source_is_e57(cloud) {
        return Ok(None);
    }
    if !scale.is_finite() || scale <= 0.0 {
        return Err(LoadError::InvalidData(
            "E57 scan-preserving scale must be finite and positive".into(),
        ));
    }
    if !translation.iter().all(|value| value.is_finite()) {
        return Err(LoadError::InvalidData("non-finite E57 translation".into()));
    }
    cloud.validate_source()?;
    let reader = super::e57_points::open_reader(&cloud.path)?;
    if reader
        .pointclouds()
        .iter()
        .any(|scan| scan.transform.is_none())
    {
        return Ok(None);
    }
    export_e57_filtered_count(
        cloud,
        destination.as_ref(),
        expected_count,
        scale,
        translation,
        &mut include,
    )
    .map(Some)
}

/// Keep an evenly distributed, exact percentage of the remaining source stream.
/// The source ordinal filter runs first, so deleted points do not consume a slot.
pub fn export_thin_percent_where(
    cloud: &PointCloud,
    destination: impl AsRef<Path>,
    format: ExportFormat,
    remaining: u64,
    percent: u8,
    mut include: impl FnMut(u64, &Point) -> bool,
) -> Result<u64, LoadError> {
    if !(1..=100).contains(&percent) || remaining > cloud.total_points {
        return Err(LoadError::InvalidData(
            "thin percentage or remaining count is invalid".into(),
        ));
    }
    let target = if remaining == 0 {
        0
    } else {
        u64::try_from((u128::from(remaining) * u128::from(percent) + 50) / 100)
            .unwrap_or(u64::MAX)
            .max(1)
            .min(remaining)
    };
    let mut seen = 0u64;
    export_where(cloud, destination, format, target, |ordinal, point| {
        if !include(ordinal, point) || remaining == 0 {
            return false;
        }
        let before = u128::from(seen) * u128::from(target) / u128::from(remaining);
        seen += 1;
        let after = u128::from(seen) * u128::from(target) / u128::from(remaining);
        after > before
    })?;
    Ok(target)
}

/// Export a transformed or filtered full-resolution stream.
pub fn export_map(
    cloud: &PointCloud,
    destination: impl AsRef<Path>,
    format: ExportFormat,
    expected_count: u64,
    map: impl FnMut(u64, Point) -> Option<Point>,
) -> Result<(), LoadError> {
    export_map_count(cloud, destination, format, Some(expected_count), map).map(|_| ())
}

/// Stream a mapped subset when its exact output count is only known after
/// evaluating the world-space filter. The writer backfills count headers.
pub fn export_map_auto_count(
    cloud: &PointCloud,
    destination: impl AsRef<Path>,
    format: ExportFormat,
    map: impl FnMut(u64, Point) -> Option<Point>,
) -> Result<u64, LoadError> {
    export_map_count(cloud, destination, format, None, map)
}

/// Export mapped E57 points and retain source Images2D. Use this only when
/// mapped coordinates have the supplied positive uniform scale and offset;
/// arbitrary mappings cannot be represented by E57 camera poses.
pub fn export_e57_map_with_images(
    cloud: &PointCloud,
    destination: impl AsRef<Path>,
    expected_count: Option<u64>,
    scale: f64,
    translation: [f64; 3],
    map: impl FnMut(u64, Point) -> Option<Point>,
) -> Result<u64, LoadError> {
    if !scale.is_finite() || scale <= 0.0 || translation.iter().any(|v| !v.is_finite()) {
        return Err(LoadError::InvalidData("invalid E57 photo transform".into()));
    }
    let destination = destination.as_ref();
    if destination == cloud.path
        || fs::canonicalize(destination).ok() == fs::canonicalize(&cloud.path).ok()
    {
        return Err(LoadError::InvalidData(
            "source and destination must differ".into(),
        ));
    }
    let expected_stamp = cloud
        .source_stamp
        .ok_or_else(|| LoadError::InvalidData("source identity is unavailable".into()))?;
    cloud.validate_source()?;
    export_e57_map_count(
        cloud,
        destination,
        expected_count,
        expected_stamp,
        map,
        Some((scale, translation)),
    )
}

fn export_map_count(
    cloud: &PointCloud,
    destination: impl AsRef<Path>,
    format: ExportFormat,
    expected_count: Option<u64>,
    mut map: impl FnMut(u64, Point) -> Option<Point>,
) -> Result<u64, LoadError> {
    export_map_count_inner(
        cloud,
        destination.as_ref(),
        format,
        expected_count,
        &mut map,
    )
}

// This scan is intentionally compiled in the optimized core, including when
// a native desktop callback supplies the edit/selection predicate.
fn export_map_count_inner(
    cloud: &PointCloud,
    destination: &Path,
    format: ExportFormat,
    expected_count: Option<u64>,
    map: &mut dyn FnMut(u64, Point) -> Option<Point>,
) -> Result<u64, LoadError> {
    if destination == cloud.path
        || fs::canonicalize(destination).ok() == fs::canonicalize(&cloud.path).ok()
    {
        return Err(LoadError::InvalidData(
            "source and destination must differ".into(),
        ));
    }
    let expected_stamp = cloud
        .source_stamp
        .ok_or_else(|| LoadError::InvalidData("source identity is unavailable".into()))?;
    if SourceStamp::read(&cloud.path)? != expected_stamp {
        return Err(LoadError::InvalidData(
            "source changed since loading".into(),
        ));
    }
    if matches!(format, ExportFormat::Las | ExportFormat::Laz) {
        return export_las_map_count(
            cloud,
            destination,
            format,
            expected_count,
            expected_stamp,
            map,
        );
    }
    if format == ExportFormat::E57 {
        return export_e57_map_count(
            cloud,
            destination,
            expected_count,
            expected_stamp,
            map,
            None,
        );
    }
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    let mut source_count = 0u64;
    let mut written_count = 0u64;
    let count_placeholder = "00000000000000000000";
    let count_text = expected_count.map_or_else(|| count_placeholder.to_owned(), |n| n.to_string());
    let count_offset = if expected_count.is_none() {
        match format {
            ExportFormat::Pts => Some(0),
            ExportFormat::PlyAscii | ExportFormat::PlyBinary => {
                let encoding = if format == ExportFormat::PlyAscii {
                    "ascii"
                } else {
                    "binary_little_endian"
                };
                Some(format!("ply\nformat {encoding} 1.0\nelement vertex ").len() as u64)
            }
            ExportFormat::Xyz
            | ExportFormat::Csv
            | ExportFormat::Las
            | ExportFormat::Laz
            | ExportFormat::E57 => None,
        }
    } else {
        None
    };
    {
        let mut writer = BufWriter::new(temporary.as_file_mut());
        let mut point_batch = Vec::with_capacity(PARALLEL_FORMAT_BATCH_POINTS);
        match format {
            ExportFormat::Pts => writeln!(writer, "{count_text}")?,
            ExportFormat::Csv => {
                write!(writer, "x,y,z")?;
                if cloud.has_intensity {
                    write!(writer, ",intensity")?;
                }
                if cloud.has_rgb {
                    write!(writer, ",red,green,blue")?;
                }
                if cloud.has_classification {
                    write!(writer, ",classification")?;
                }
                writeln!(writer)?;
            }
            ExportFormat::PlyAscii | ExportFormat::PlyBinary => {
                write_ply_header(&mut writer, cloud, format, &count_text)?
            }
            ExportFormat::Xyz | ExportFormat::Las | ExportFormat::Laz | ExportFormat::E57 => {}
        }

        visit_points(&cloud.path, &mut |point| {
            let ordinal = source_count;
            source_count += 1;
            let Some(point) = map(ordinal, point) else {
                return Ok(());
            };
            if !point.xyz.iter().all(|value| value.is_finite()) {
                return Err(LoadError::InvalidData(
                    "transform produced non-finite coordinates".into(),
                ));
            }
            written_count += 1;
            match format {
                ExportFormat::Xyz
                | ExportFormat::Pts
                | ExportFormat::Csv
                | ExportFormat::PlyAscii
                | ExportFormat::PlyBinary => {
                    point_batch.push(point);
                    if point_batch.len() == PARALLEL_FORMAT_BATCH_POINTS {
                        write_parallel_point_batch(&mut writer, &mut point_batch, cloud, format)?;
                    }
                }
                ExportFormat::Las | ExportFormat::Laz | ExportFormat::E57 => unreachable!(),
            }
            Ok(())
        })?;
        write_parallel_point_batch(&mut writer, &mut point_batch, cloud, format)?;
        writer.flush()?;
    }

    if source_count != cloud.total_points {
        return Err(LoadError::InvalidData(format!(
            "source changed since loading (expected {} points, found {source_count})",
            cloud.total_points
        )));
    }
    if let Some(expected_count) = expected_count {
        if written_count != expected_count {
            return Err(LoadError::InvalidData(format!(
                "selection changed during export (expected {expected_count} points, wrote {written_count})"
            )));
        }
    }
    if let Some(offset) = count_offset {
        temporary.as_file_mut().seek(SeekFrom::Start(offset))?;
        write!(temporary.as_file_mut(), "{written_count:020}")?;
    }
    if SourceStamp::read(&cloud.path)? != expected_stamp {
        return Err(LoadError::InvalidData(
            "source changed during export".into(),
        ));
    }
    temporary
        .persist(destination)
        .map_err(|error| LoadError::Io(error.error))?;
    Ok(written_count)
}

fn write_parallel_point_batch(
    writer: &mut impl Write,
    points: &mut Vec<Point>,
    cloud: &PointCloud,
    format: ExportFormat,
) -> Result<(), LoadError> {
    if points.is_empty() {
        return Ok(());
    }
    let chunks: Result<Vec<Vec<u8>>, LoadError> = points
        .par_chunks(FORMAT_CHUNK_POINTS)
        .map(|chunk| {
            let mut bytes = Vec::with_capacity(chunk.len() * 48);
            for point in chunk {
                match format {
                    ExportFormat::Xyz | ExportFormat::Pts | ExportFormat::Csv => {
                        write_text_point(&mut bytes, *point, cloud, format)?;
                    }
                    ExportFormat::PlyAscii => write_ply_ascii(&mut bytes, *point, cloud)?,
                    ExportFormat::PlyBinary => write_ply_binary(&mut bytes, *point, cloud)?,
                    _ => unreachable!("only point formats use parallel batches"),
                }
            }
            Ok(bytes)
        })
        .collect();
    for bytes in chunks? {
        writer.write_all(&bytes)?;
    }
    points.clear();
    Ok(())
}

fn export_e57_map_count(
    cloud: &PointCloud,
    destination: &Path,
    expected_count: Option<u64>,
    expected_stamp: SourceStamp,
    mut map: impl FnMut(u64, Point) -> Option<Point>,
    image_transform: Option<(f64, [f64; 3])>,
) -> Result<u64, LoadError> {
    use e57::{E57Writer, Record, RecordDataType, RecordName, RecordValue};

    if image_transform.is_none()
        && (!crate::photo_edits::PhotoEdits::load(&cloud.path)?.is_empty()
            || (crate::is_e57(&cloud.path)
                && !super::e57_points::open_reader(&cloud.path)?
                    .images()
                    .is_empty()))
    {
        return Err(LoadError::InvalidData("this E57 edit cannot preserve photo camera poses; use a positive uniform scale and translation".into()));
    }
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temporary = tempfile::NamedTempFile::new_in(parent)?;
    let mut prototype = vec![
        Record::CARTESIAN_X_F64,
        Record::CARTESIAN_Y_F64,
        Record::CARTESIAN_Z_F64,
    ];
    if cloud.has_rgb {
        for name in [
            RecordName::ColorRed,
            RecordName::ColorGreen,
            RecordName::ColorBlue,
        ] {
            prototype.push(Record {
                name,
                data_type: RecordDataType::U8,
            });
        }
    }
    if cloud.has_intensity {
        prototype.push(Record {
            name: RecordName::Intensity,
            data_type: RecordDataType::U16,
        });
    }
    let file_guid = format!("{{{}}}", uuid::Uuid::new_v4().to_string().to_uppercase());
    let scan_guid = format!("{{{}}}", uuid::Uuid::new_v4().to_string().to_uppercase());
    let mut writer = E57Writer::new(temporary.reopen()?, &file_guid)?;
    if image_transform.is_some() && crate::is_e57(&cloud.path) {
        let reader = super::e57_points::open_reader(&cloud.path)?;
        writer.set_creation(reader.creation());
        writer.set_coordinate_metadata(reader.coordinate_metadata().map(str::to_owned));
        for extension in reader.extensions() {
            writer.register_extension(extension)?;
        }
    } else {
        writer.set_coordinate_metadata(crate::scene_export::e57_coordinate_metadata([cloud])?);
    }
    let written_count = if let Some((scale, translation)) =
        image_transform.filter(|_| crate::scene_export::has_scan_blocks(&cloud.path))
    {
        let source = crate::scene_export::SceneSource {
            cloud,
            transform: crate::scene_transform::SceneTransform {
                scale,
                translation,
                ..Default::default()
            },
        };
        crate::scene_export::write_scan_blocks(
            &mut writer,
            &source,
            prototype,
            &scan_guid,
            &mut map,
            &mut |_| Ok(()),
        )?
    } else {
        let mut source_count = 0u64;
        let mut written_count = 0u64;
        let mut scan = writer.add_pointcloud(&scan_guid, prototype)?;
        scan.set_name(Some("Open Pointcloud Studio export".into()));
        visit_points(&cloud.path, &mut |point| {
            let ordinal = source_count;
            source_count += 1;
            let Some(point) = map(ordinal, point) else {
                return Ok(());
            };
            if !point.xyz.iter().all(|value| value.is_finite()) {
                return Err(LoadError::InvalidData(
                    "transform produced non-finite coordinates".into(),
                ));
            }
            let mut values: Vec<RecordValue> =
                point.xyz.into_iter().map(RecordValue::Double).collect();
            if cloud.has_rgb {
                let rgb = point.rgb.unwrap_or([0, 0, 0]);
                values.extend(
                    rgb.into_iter()
                        .map(|value| RecordValue::Integer(i64::from(value))),
                );
            }
            if cloud.has_intensity {
                values.push(RecordValue::Integer(i64::from(
                    point.intensity.unwrap_or(0),
                )));
            }
            scan.add_point(values)?;
            written_count += 1;
            Ok(())
        })?;
        if source_count != cloud.total_points {
            return Err(LoadError::InvalidData(format!(
                "source changed since loading (expected {} points, found {source_count})",
                cloud.total_points
            )));
        }
        scan.finalize()?;
        written_count
    };
    if let Some(expected_count) = expected_count {
        if written_count != expected_count {
            return Err(LoadError::InvalidData(format!(
                "selection changed during export (expected {expected_count} points, wrote {written_count})"
            )));
        }
    }
    if let Some((scale, translation)) = image_transform.filter(|_| crate::is_e57(&cloud.path)) {
        let mut reader = super::e57_points::open_reader(&cloud.path)?;
        let scan_guids = reader
            .pointclouds()
            .iter()
            .filter_map(|scan| {
                scan.guid
                    .as_ref()
                    .map(|guid| (guid.clone(), scan_guid.clone()))
            })
            .collect();
        copy_e57_images_scene(
            &mut reader,
            &mut writer,
            &scan_guids,
            crate::scene_transform::SceneTransform {
                scale,
                translation,
                ..Default::default()
            },
            &crate::photo_edits::PhotoEdits::load(&cloud.path)?,
        )?;
    } else {
        let (scale, translation) = image_transform.unwrap_or((1.0, [0.0; 3]));
        crate::photo_edits::write_added(
            &mut writer,
            &crate::photo_edits::PhotoEdits::load(&cloud.path)?,
            crate::scene_transform::SceneTransform {
                scale,
                translation,
                ..Default::default()
            },
            Some(&scan_guid),
        )?;
    }
    crate::e57_write::finalize(writer, &temporary)?;
    if SourceStamp::read(&cloud.path)? != expected_stamp {
        return Err(LoadError::InvalidData(
            "source changed during export".into(),
        ));
    }
    temporary
        .persist(destination)
        .map_err(|error| LoadError::Io(error.error))?;
    Ok(written_count)
}

/// Keep scan identities and scanner poses when an E57 subset only removes
/// points. Coordinates stay in each scan's original local reference frame.
fn export_e57_filtered_count(
    cloud: &PointCloud,
    destination: &Path,
    expected_count: Option<u64>,
    scale: f64,
    translation: [f64; 3],
    include: &mut dyn FnMut(u64, &Point) -> bool,
) -> Result<u64, LoadError> {
    export_e57_filtered_colours_count(
        cloud,
        destination,
        expected_count,
        scale,
        translation,
        include,
        None,
    )
}

/// A colour override stores the source channel's units and representation.
/// Other records, including floating intensity and scanner grid indices,
/// never pass through an 8/16-bit viewer conversion.
struct E57ColourField {
    index: usize,
    data_type: e57::RecordDataType,
    minimum: f64,
    maximum: f64,
}

impl E57ColourField {
    fn value(&self, channel: u8) -> e57::RecordValue {
        use e57::{RecordDataType, RecordValue};
        let value = self.minimum + (self.maximum - self.minimum) * f64::from(channel) / 255.0;
        match self.data_type {
            RecordDataType::Integer { min, max } => {
                RecordValue::Integer((value.round() as i64).clamp(min, max))
            }
            RecordDataType::ScaledInteger {
                min,
                max,
                scale,
                offset,
            } => RecordValue::ScaledInteger(
                (((value - offset) / scale).round() as i64).clamp(min, max),
            ),
            RecordDataType::Single { .. } => RecordValue::Single(value as f32),
            RecordDataType::Double { .. } => RecordValue::Double(value),
        }
    }
}

fn e57_colour_fields(
    prototype: &mut Vec<e57::Record>,
    limits: Option<&e57::ColorLimits>,
) -> Result<Vec<E57ColourField>, LoadError> {
    use e57::{Record, RecordDataType, RecordName};
    let ranges = limits.map(|v| {
        [
            (&v.red_min, &v.red_max),
            (&v.green_min, &v.green_max),
            (&v.blue_min, &v.blue_max),
        ]
    });
    let mut fields = Vec::new();
    for (channel, name) in [
        RecordName::ColorRed,
        RecordName::ColorGreen,
        RecordName::ColorBlue,
    ]
    .into_iter()
    .enumerate()
    {
        let index = match prototype.iter().position(|record| record.name == name) {
            Some(index) => index,
            None => {
                prototype.push(Record {
                    name,
                    data_type: RecordDataType::Integer { min: 0, max: 255 },
                });
                prototype.len() - 1
            }
        };
        let original = &prototype[index].data_type;
        let (fallback_min, fallback_max) = match *original {
            RecordDataType::Integer { min, max } => (min as f64, max as f64),
            RecordDataType::ScaledInteger {
                min,
                max,
                scale,
                offset,
            } => (min as f64 * scale + offset, max as f64 * scale + offset),
            RecordDataType::Single { min, max } => {
                (f64::from(min.unwrap_or(0.)), f64::from(max.unwrap_or(1.)))
            }
            RecordDataType::Double { min, max } => (min.unwrap_or(0.), max.unwrap_or(1.)),
        };
        let (minimum, maximum) = if let Some(ranges) = &ranges {
            (
                ranges[channel]
                    .0
                    .as_ref()
                    .map(|v| v.to_f64(original))
                    .transpose()?
                    .unwrap_or(fallback_min),
                ranges[channel]
                    .1
                    .as_ref()
                    .map(|v| v.to_f64(original))
                    .transpose()?
                    .unwrap_or(fallback_max),
            )
        } else {
            (fallback_min, fallback_max)
        };
        if !minimum.is_finite() || !maximum.is_finite() || maximum <= minimum {
            return Err(LoadError::InvalidData(
                "E57 RGB channel needs a finite, increasing colour range".into(),
            ));
        }
        let data_type = match *original {
            RecordDataType::Integer { min, max } => RecordDataType::Integer {
                min: min.min(minimum.floor() as i64),
                max: max.max(maximum.ceil() as i64),
            },
            RecordDataType::ScaledInteger {
                min,
                max,
                scale,
                offset,
            } if scale.is_finite() && scale != 0. => {
                let a = (minimum - offset) / scale;
                let b = (maximum - offset) / scale;
                RecordDataType::ScaledInteger {
                    min: min.min(a.min(b).floor() as i64),
                    max: max.max(a.max(b).ceil() as i64),
                    scale,
                    offset,
                }
            }
            RecordDataType::ScaledInteger { .. } => {
                return Err(LoadError::InvalidData("invalid E57 RGB scale".into()))
            }
            RecordDataType::Single { min, max } => RecordDataType::Single {
                min: Some(min.unwrap_or(minimum as f32).min(minimum as f32)),
                max: Some(max.unwrap_or(maximum as f32).max(maximum as f32)),
            },
            RecordDataType::Double { min, max } => RecordDataType::Double {
                min: Some(min.unwrap_or(minimum).min(minimum)),
                max: Some(max.unwrap_or(maximum).max(maximum)),
            },
        };
        prototype[index].data_type = data_type.clone();
        fields.push(E57ColourField {
            index,
            data_type,
            minimum,
            maximum,
        });
    }
    Ok(fields)
}

fn export_e57_filtered_colours_count(
    cloud: &PointCloud,
    destination: &Path,
    expected_count: Option<u64>,
    scale: f64,
    translation: [f64; 3],
    include: &mut dyn FnMut(u64, &Point) -> bool,
    colours: Option<&crate::photo_colour::PointColours>,
) -> Result<u64, LoadError> {
    use e57::{CartesianCoordinate, E57Writer, RecordDataType, RecordName, RecordValue};

    if destination == cloud.path
        || fs::canonicalize(destination).ok() == fs::canonicalize(&cloud.path).ok()
    {
        return Err(LoadError::InvalidData(
            "source and destination must differ".into(),
        ));
    }
    let expected_stamp = cloud
        .source_stamp
        .ok_or_else(|| LoadError::InvalidData("source identity is unavailable".into()))?;
    cloud.validate_source()?;
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temporary = tempfile::NamedTempFile::new_in(parent)?;
    let mut reader = super::e57_points::open_reader(&cloud.path)?;
    let mut raw_reader = super::e57_points::open_reader(&cloud.path)?;
    let file_guid = format!("{{{}}}", uuid::Uuid::new_v4().to_string().to_uppercase());
    let mut writer = E57Writer::new(temporary.reopen()?, &file_guid)?;
    writer.set_creation(reader.creation());
    writer.set_coordinate_metadata(reader.coordinate_metadata().map(str::to_owned));
    for extension in reader.extensions() {
        writer.register_extension(extension)?;
    }
    let mut source_count = 0u64;
    let mut group_sections = crate::e57_groups::GroupSections::default();
    let mut written_count = 0u64;
    let mut scan_guids = HashMap::new();
    let descriptors = crate::e57_groups::descriptors(reader.xml())?;
    for (scan_index, source_scan) in reader.pointclouds().into_iter().enumerate() {
        let mut groups = descriptors
            .get(scan_index)
            .and_then(Option::as_ref)
            .map(|d| d.read(&mut raw_reader, &source_scan))
            .transpose()?;
        let scan_start = written_count;
        let mut prototype = source_scan.prototype.clone();
        let unposed_affine =
            source_scan.transform.is_none() && (scale != 1.0 || translation != [0.0; 3]);
        let colour_fields = if colours.is_some() {
            e57_colour_fields(&mut prototype, source_scan.color_limits.as_ref())?
        } else {
            Vec::new()
        };
        let colour_invalid = if colours.is_some()
            && !source_scan.has_color()
            && !prototype
                .iter()
                .any(|record| record.name == RecordName::IsColorInvalid)
        {
            prototype.push(e57::Record {
                name: RecordName::IsColorInvalid,
                data_type: RecordDataType::Integer { min: 0, max: 1 },
            });
            Some(prototype.len() - 1)
        } else {
            prototype
                .iter()
                .position(|record| record.name == RecordName::IsColorInvalid)
        };
        let field_count = prototype.len();
        if scale != 1.0 || unposed_affine {
            for record in &mut prototype {
                if matches!(
                    record.name,
                    RecordName::CartesianX
                        | RecordName::CartesianY
                        | RecordName::CartesianZ
                        | RecordName::SphericalRange
                ) || (unposed_affine
                    && matches!(
                        record.name,
                        RecordName::SphericalAzimuth | RecordName::SphericalElevation
                    ))
                {
                    record.data_type = RecordDataType::Double {
                        min: None,
                        max: None,
                    };
                }
            }
        }
        let scan_guid = format!("{{{}}}", uuid::Uuid::new_v4().to_string().to_uppercase());
        if let Some(source_guid) = &source_scan.guid {
            scan_guids.insert(source_guid.clone(), scan_guid.clone());
        }
        let mut output_scan = writer.add_pointcloud(&scan_guid, prototype)?;
        output_scan.set_name(source_scan.name.clone());
        output_scan.set_description(source_scan.description.clone());
        output_scan.set_original_guids(source_scan.guid.clone().map(|guid| vec![guid]));
        let transform = source_scan.transform.clone().map(|mut pose| {
            pose.translation.x = pose.translation.x * scale + translation[0];
            pose.translation.y = pose.translation.y * scale + translation[1];
            pose.translation.z = pose.translation.z * scale + translation[2];
            pose
        });
        if transform.as_ref().is_some_and(|pose| {
            ![pose.translation.x, pose.translation.y, pose.translation.z]
                .into_iter()
                .all(f64::is_finite)
        }) {
            return Err(LoadError::InvalidData("non-finite E57 scan pose".into()));
        }
        output_scan.set_transform(transform);
        output_scan.set_acquisition_start(source_scan.acquisition_start.clone());
        output_scan.set_acquisition_end(source_scan.acquisition_end.clone());
        output_scan.set_sensor_vendor(source_scan.sensor_vendor.clone());
        output_scan.set_sensor_model(source_scan.sensor_model.clone());
        output_scan.set_sensor_serial(source_scan.sensor_serial.clone());
        output_scan.set_sensor_sw_version(source_scan.sensor_sw_version.clone());
        output_scan.set_sensor_hw_version(source_scan.sensor_hw_version.clone());
        output_scan.set_sensor_fw_version(source_scan.sensor_fw_version.clone());
        output_scan.set_temperature(source_scan.temperature);
        output_scan.set_humidity(source_scan.humidity);
        output_scan.set_atmospheric_pressure(source_scan.atmospheric_pressure);
        output_scan.set_color_limits(source_scan.color_limits.clone());
        output_scan.set_intensity_limits(source_scan.intensity_limits.clone());

        let mut points = reader.pointcloud_simple(&source_scan)?;
        let mut raw_points = raw_reader.pointcloud_raw(&source_scan)?;
        points.spherical_to_cartesian(true);
        points.intensity_to_color(false);
        points.apply_pose(true);
        for (raw_index, simple) in (0u64..).zip(e57_points::complete_points(points)) {
            let simple = simple?;
            let mut values = raw_points.next().ok_or_else(|| {
                LoadError::InvalidData("E57 raw and decoded streams have different lengths".into())
            })??;
            let CartesianCoordinate::Valid { x, y, z } = &simple.cartesian else {
                continue;
            };
            let xyz = [*x, *y, *z];
            let point = e57_points::simple_point(simple, xyz);
            let ordinal = source_count;
            source_count += 1;
            if !include(ordinal, &point) {
                continue;
            }
            if !point.xyz.iter().all(|value| value.is_finite()) {
                return Err(LoadError::InvalidData("non-finite E57 coordinate".into()));
            }
            if scale != 1.0 || unposed_affine {
                let world = [
                    point.xyz[0] * scale + translation[0],
                    point.xyz[1] * scale + translation[1],
                    point.xyz[2] * scale + translation[2],
                ];
                for (value, record) in values.iter_mut().zip(&source_scan.prototype) {
                    if unposed_affine {
                        let replacement = match record.name {
                            RecordName::CartesianX => Some(world[0]),
                            RecordName::CartesianY => Some(world[1]),
                            RecordName::CartesianZ => Some(world[2]),
                            RecordName::SphericalRange => {
                                Some(world[0].hypot(world[1]).hypot(world[2]))
                            }
                            RecordName::SphericalAzimuth => Some(world[1].atan2(world[0])),
                            RecordName::SphericalElevation => {
                                Some(world[2].atan2(world[0].hypot(world[1])))
                            }
                            _ => None,
                        };
                        if let Some(replacement) = replacement {
                            if !replacement.is_finite() {
                                return Err(LoadError::InvalidData(
                                    "transform produced non-finite E57 coordinate".into(),
                                ));
                            }
                            *value = RecordValue::Double(replacement);
                        }
                        continue;
                    }
                    if matches!(
                        record.name,
                        RecordName::CartesianX
                            | RecordName::CartesianY
                            | RecordName::CartesianZ
                            | RecordName::SphericalRange
                    ) {
                        let scaled = value.to_f64(&record.data_type)? * scale;
                        if !scaled.is_finite() {
                            return Err(LoadError::InvalidData(
                                "scale produced non-finite E57 coordinate".into(),
                            ));
                        }
                        *value = RecordValue::Double(scaled);
                    }
                }
            }
            if let Some(colours) = colours {
                values.resize(field_count, RecordValue::Integer(0));
                if let Some(rgb) = colours.get(ordinal) {
                    for (field, channel) in colour_fields.iter().zip(rgb) {
                        values[field.index] = field.value(channel);
                    }
                    if let Some(index) = colour_invalid {
                        values[index] = RecordValue::Integer(0);
                    }
                } else if !source_scan.has_color() {
                    if let Some(index) = colour_invalid {
                        values[index] = RecordValue::Integer(1);
                    }
                }
            }
            if let Some(group) = &mut groups {
                group.advance(raw_index, written_count - scan_start);
            }
            output_scan.add_point(values)?;
            written_count += 1;
        }
        if raw_points.next().is_some() {
            return Err(LoadError::InvalidData(
                "E57 raw and decoded streams have different lengths".into(),
            ));
        }
        if scale == 1.0 && !unposed_affine && written_count - scan_start == source_scan.records {
            crate::e57_write::keep_local_bounds(&mut output_scan, &source_scan);
        }
        // A filtered scan retains its original row/column coordinate frame.
        output_scan.set_index_bounds(source_scan.index_bounds.clone());
        output_scan.finalize()?;
        if let Some(group) = groups {
            group.write(
                &mut writer,
                scan_guid,
                written_count - scan_start,
                &mut group_sections,
            )?;
        }
    }
    if source_count != cloud.total_points {
        return Err(LoadError::InvalidData(format!(
            "source changed since loading (expected {} points, found {source_count})",
            cloud.total_points
        )));
    }
    if let Some(expected_count) = expected_count {
        if written_count != expected_count {
            return Err(LoadError::InvalidData(format!(
                "selection changed during export (expected {expected_count} points, wrote {written_count})"
            )));
        }
    }
    copy_e57_images_scene(
        &mut reader,
        &mut writer,
        &scan_guids,
        crate::scene_transform::SceneTransform {
            scale,
            translation,
            ..Default::default()
        },
        &crate::photo_edits::PhotoEdits::load(&cloud.path)?,
    )?;
    crate::e57_write::finalize_with_groups(writer, &temporary, &group_sections)?;
    if SourceStamp::read(&cloud.path)? != expected_stamp {
        return Err(LoadError::InvalidData(
            "source changed during export".into(),
        ));
    }
    temporary
        .persist(destination)
        .map_err(|error| LoadError::Io(error.error))?;
    Ok(written_count)
}

/// Carry every Images2D entry into a scan-preserving E57 export. The source
/// blobs are streamed through temporary files so even large panoramas do not
/// have to fit in memory. Image poses follow the same uniform affine edit as
/// scanner poses, and their associations use the new scan GUIDs.
pub(crate) fn copy_e57_images_scene<T: std::io::Read + Seek>(
    source: &mut e57::E57Reader<T>,
    target: &mut e57::E57Writer<fs::File>,
    scan_guids: &HashMap<String, String>,
    transform: crate::scene_transform::SceneTransform,
    edits: &crate::photo_edits::PhotoEdits,
) -> Result<(), LoadError> {
    use e57::{Blob, Projection};
    use std::io::Read;

    fn blob_file<T: Read + Seek>(
        source: &mut e57::E57Reader<T>,
        blob: &Blob,
    ) -> Result<fs::File, LoadError> {
        let mut file = tempfile::tempfile()?;
        let copied = source.blob(blob, &mut file)?;
        if copied != blob.length {
            return Err(LoadError::InvalidData(
                "E57 image blob was truncated".into(),
            ));
        }
        file.seek(SeekFrom::Start(0))?;
        Ok(file)
    }

    fn mask_file<T: Read + Seek>(
        source: &mut e57::E57Reader<T>,
        mask: Option<&Blob>,
    ) -> Result<Option<fs::File>, LoadError> {
        mask.map(|blob| blob_file(source, blob)).transpose()
    }

    for mut image in source.images() {
        let offset = image
            .projection
            .as_ref()
            .map(|projection| match projection {
                Projection::Pinhole(photo) => photo.blob.data.offset,
                Projection::Spherical(photo) => photo.blob.data.offset,
                Projection::Cylindrical(photo) => photo.blob.data.offset,
            });
        if let Some(change) = offset.and_then(|offset| edits.changes.get(&offset)) {
            let Some(photo) = change else {
                continue;
            };
            image.name = photo.name.clone();
            image.transform = Some(crate::photo_edits::photo_pose(photo));
        }
        let guid = format!("{{{}}}", uuid::Uuid::new_v4().to_string().to_uppercase());
        let mut target_image = target.add_image(&guid)?;
        if let Some(name) = image.name {
            target_image.set_name(&name);
        }
        if let Some(description) = image.description {
            target_image.set_description(&description);
        }
        if let Some(guid) = image.pointcloud_guid {
            target_image.set_pointcloud_guid(scan_guids.get(&guid).unwrap_or(&guid));
        }
        if let Some(pose) = image.transform {
            let pose = transform.pose(Some(pose));
            if ![pose.translation.x, pose.translation.y, pose.translation.z]
                .into_iter()
                .all(f64::is_finite)
            {
                return Err(LoadError::InvalidData("non-finite E57 image pose".into()));
            }
            target_image.set_transform(pose);
        }
        if let Some(acquisition) = image.acquisition {
            target_image.set_acquisition(acquisition);
        }
        if let Some(vendor) = image.sensor_vendor {
            target_image.set_sensor_vendor(&vendor);
        }
        if let Some(model) = image.sensor_model {
            target_image.set_sensor_model(&model);
        }
        if let Some(serial) = image.sensor_serial {
            target_image.set_sensor_serial(&serial);
        }
        if let Some(visual) = image.visual_reference {
            let mut data = blob_file(source, &visual.blob.data)?;
            let mut mask = mask_file(source, visual.mask.as_ref())?;
            target_image.add_visual_reference(
                visual.blob.format,
                &mut data,
                visual.properties,
                mask.as_mut().map(|file| file as &mut dyn Read),
            )?;
        }
        if let Some(projection) = image.projection {
            match projection {
                Projection::Pinhole(photo) => {
                    let mut data = blob_file(source, &photo.blob.data)?;
                    let mut mask = mask_file(source, photo.mask.as_ref())?;
                    target_image.add_pinhole(
                        photo.blob.format,
                        &mut data,
                        photo.properties,
                        mask.as_mut().map(|file| file as &mut dyn Read),
                    )?;
                }
                Projection::Spherical(photo) => {
                    let mut data = blob_file(source, &photo.blob.data)?;
                    let mut mask = mask_file(source, photo.mask.as_ref())?;
                    target_image.add_spherical(
                        photo.blob.format,
                        &mut data,
                        photo.properties,
                        mask.as_mut().map(|file| file as &mut dyn Read),
                    )?;
                }
                Projection::Cylindrical(photo) => {
                    let mut data = blob_file(source, &photo.blob.data)?;
                    let mut mask = mask_file(source, photo.mask.as_ref())?;
                    target_image.add_cylindrical(
                        photo.blob.format,
                        &mut data,
                        photo.properties,
                        mask.as_mut().map(|file| file as &mut dyn Read),
                    )?;
                }
            }
        }
        target_image.finalize()?;
    }
    crate::photo_edits::write_added(
        target,
        edits,
        transform,
        scan_guids.values().min().map(String::as_str),
    )?;
    Ok(())
}

/// las 0.9.11 decodes a scaled integer angle to f32 degrees, then truncates
/// degrees / 0.006 on write. Move one float step away from zero to keep the
/// decoded value on the original side of the integer boundary.
fn las_scan_angle_for_write(degrees: f32) -> f32 {
    degrees.abs().next_up().copysign(degrees)
}

fn update_las_record(
    raw_point: &mut las::Point,
    original: Point,
    point: Point,
    transforms: &[las::Transform; 3],
    format: las::point::Format,
) -> Result<(), LoadError> {
    if !point.xyz.iter().all(|value| value.is_finite()) {
        return Err(LoadError::InvalidData(
            "transform produced non-finite coordinates".into(),
        ));
    }
    for (axis, transform) in transforms.iter().enumerate() {
        transform.inverse(point.xyz[axis])?;
    }
    [raw_point.x, raw_point.y, raw_point.z] = point.xyz;
    raw_point.scan_angle = las_scan_angle_for_write(raw_point.scan_angle);
    if point.rgb != original.rgb {
        raw_point.color = point.rgb.map(|rgb| {
            las::Color::new(
                u16::from(rgb[0]) * 257,
                u16::from(rgb[1]) * 257,
                u16::from(rgb[2]) * 257,
            )
        });
    }
    if point.intensity != original.intensity {
        raw_point.intensity = point.intensity.unwrap_or(0);
    }
    if point.classification != original.classification {
        let class_code = point.classification.unwrap_or(1);
        raw_point.is_overlap = class_code == 12 || (format.is_extended && raw_point.is_overlap);
        raw_point.classification =
            las::point::Classification::new(if class_code == 12 { 1 } else { class_code })?;
    }
    Ok(())
}

/// Merge LAS/LAZ sources with matching point layouts and coordinate grids.
/// Original LAS attributes survive unless `map` edits a common point field.
/// The destination is published only after every source and count is verified.
pub fn merge_las_map_count(
    sources: &[&PointCloud],
    destination: impl AsRef<Path>,
    format: ExportFormat,
    expected_count: Option<u64>,
    map: &mut dyn FnMut(usize, u64, Point) -> Option<Point>,
    progress: &mut dyn FnMut(u64, u64, u64) -> Result<(), LoadError>,
) -> Result<u64, LoadError> {
    if sources.len() < 2 || !matches!(format, ExportFormat::Las | ExportFormat::Laz) {
        return Err(LoadError::InvalidData(
            "merge needs at least two LAS/LAZ sources and a LAS/LAZ destination".into(),
        ));
    }
    let destination = destination.as_ref();
    let mut total_points = 0u64;
    let mut headers = Vec::with_capacity(sources.len());
    for source in sources {
        if !source
            .path
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|value| {
                value.eq_ignore_ascii_case("las") || value.eq_ignore_ascii_case("laz")
            })
        {
            return Err(LoadError::InvalidData(
                "merge accepts LAS and LAZ sources only".into(),
            ));
        }
        if destination == source.path
            || fs::canonicalize(destination).ok() == fs::canonicalize(&source.path).ok()
        {
            return Err(LoadError::InvalidData(
                "merge destination must differ from every source".into(),
            ));
        }
        source.validate_source()?;
        total_points = total_points
            .checked_add(source.total_points)
            .ok_or_else(|| LoadError::InvalidData("merged point count overflows".into()))?;
        let reader = las::Reader::from_path(&source.path)?;
        headers.push(crate::las_crs::export_header(
            &source.path,
            reader.header(),
        )?);
    }
    // One header describes the timestamps of every point in the output.
    let mut time_types = headers
        .iter()
        .filter(|header| header.point_format().has_gps_time)
        .map(las::Header::gps_time_type);
    if let Some(first_time) = time_types.next() {
        if time_types.any(|time| time != first_time) {
            return Err(LoadError::InvalidData(
                "LAS/LAZ merge mixes GPS week time and adjusted standard GPS time; convert the source timestamps to one time convention before merging".into(),
            ));
        }
    }
    let first = &headers[0];
    let mut first_format = *first.point_format();
    first_format.is_compressed = false;
    let first_vlrs: Vec<_> = first
        .vlrs()
        .iter()
        .filter(|vlr| {
            !(vlr.record_id == 22204 && vlr.user_id.eq_ignore_ascii_case("laszip encoded"))
        })
        .collect();
    for header in headers.iter().skip(1) {
        let mut point_format = *header.point_format();
        point_format.is_compressed = false;
        let vlrs: Vec<_> = header
            .vlrs()
            .iter()
            .filter(|vlr| {
                !(vlr.record_id == 22204 && vlr.user_id.eq_ignore_ascii_case("laszip encoded"))
            })
            .collect();
        if header.version() != first.version()
            || point_format != first_format
            || header.transforms() != first.transforms()
            || vlrs != first_vlrs
            || header.evlrs() != first.evlrs()
        {
            // Callers may retry incompatible layouts with the common-field scene
            // writer. That writer cannot represent LAS extra dimensions.
            if headers.iter().any(|h| h.point_format().extra_bytes != 0) {
                return Err(LoadError::InvalidData(
                    "LAS/LAZ merge would lose extra dimensions; align the source point formats, coordinate grids and metadata before merging".into(),
                ));
            }
            return Err(LoadError::InvalidData(
                "LAS/LAZ sources have incompatible point formats, coordinate grids or metadata"
                    .into(),
            ));
        }
    }
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temporary = tempfile::NamedTempFile::new_in(parent)?;
    let mut builder = las::Builder::from(first.clone());
    builder.point_format.is_compressed = format == ExportFormat::Laz;
    builder.generating_software = "Open Pointcloud Studio".into();
    builder.vlrs.retain(|vlr| {
        !(vlr.record_id == 22204 && vlr.user_id.eq_ignore_ascii_case("laszip encoded"))
    });
    let transforms = [
        first.transforms().x,
        first.transforms().y,
        first.transforms().z,
    ];
    let options = las::WriterOptions::default().with_laz_parallelism(las::LazParallelism::Yes);
    let mut writer =
        las::Writer::with_options(temporary.reopen()?, builder.into_header()?, options)?;
    let output_limit = if format == ExportFormat::Laz {
        PARALLEL_LAZ_BATCH_POINTS
    } else {
        LAS_BATCH_POINTS
    };
    let mut output = Vec::with_capacity(output_limit);
    let mut processed = 0u64;
    let mut written = 0u64;
    let stream_result = (|| -> Result<(), LoadError> {
        for (source_index, source) in sources.iter().enumerate() {
            let mut reader = las::Reader::from_path(&source.path)?;
            let input_format = *reader.header().point_format();
            let read_limit = if input_format.is_compressed {
                PARALLEL_LAZ_BATCH_POINTS
            } else {
                LAS_BATCH_POINTS
            };
            let mut input = Vec::with_capacity(read_limit);
            let mut ordinal = 0u64;
            loop {
                input.clear();
                if reader.read_points_into(read_limit as u64, &mut input)? == 0 {
                    break;
                }
                for mut raw_point in input.drain(..) {
                    let original = convert_las_point(&raw_point, input_format);
                    if let Some(mapped) = map(source_index, ordinal, original) {
                        update_las_record(
                            &mut raw_point,
                            original,
                            mapped,
                            &transforms,
                            input_format,
                        )?;
                        output.push(raw_point);
                        written += 1;
                        if output.len() == output_limit {
                            writer.write_points(&output)?;
                            output.clear();
                        }
                    }
                    ordinal += 1;
                    processed += 1;
                }
                progress(processed, total_points, written)?;
            }
            if ordinal != source.total_points {
                return Err(LoadError::InvalidData(format!(
                    "{} changed while merging",
                    source.path.display()
                )));
            }
            source.validate_source()?;
        }
        if !output.is_empty() {
            writer.write_points(&output)?;
        }
        if expected_count.is_some_and(|expected| expected != written) {
            return Err(LoadError::InvalidData(
                "merged point count differs from the expected view".into(),
            ));
        }
        for source in sources {
            source.validate_source()?;
        }
        progress(processed, total_points, written)?;
        Ok(())
    })();
    let close_result = finish_las_writer(writer);
    stream_result?;
    close_result?;
    temporary
        .persist(destination)
        .map_err(|error| LoadError::Io(error.error))?;
    Ok(written)
}

fn export_las_map_count(
    cloud: &PointCloud,
    destination: &Path,
    format: ExportFormat,
    expected_count: Option<u64>,
    expected_stamp: SourceStamp,
    mut map: impl FnMut(u64, Point) -> Option<Point>,
) -> Result<u64, LoadError> {
    use las::{point::Format, Builder, Color, Point as LasPoint, Transform, Vector, Writer};

    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temporary = tempfile::NamedTempFile::new_in(parent)?;
    let source_header = cloud
        .path
        .extension()
        .and_then(|extension| extension.to_str())
        .filter(|extension| {
            extension.eq_ignore_ascii_case("las") || extension.eq_ignore_ascii_case("laz")
        })
        .map(|_| {
            let reader = las::Reader::from_path(&cloud.path)?;
            crate::las_crs::export_header(&cloud.path, reader.header())
        })
        .transpose()?;
    let extended = if let Some(header) = &source_header {
        header.point_format().is_extended
    } else if let Some(extended) = preview_extended_las_format(cloud) {
        extended
    } else {
        let mut extended = false;
        visit_points(&cloud.path, &mut |point| {
            extended |= has_extended_class(&point);
            Ok(())
        })?;
        extended
    };
    let mut builder = if let Some(header) = &source_header {
        let mut builder = Builder::from(header.clone());
        builder.vlrs.retain(|vlr| {
            !(vlr.record_id == 22204 && vlr.user_id.eq_ignore_ascii_case("laszip encoded"))
        });
        builder
    } else {
        let mut builder = Builder::from((1, 4));
        builder.generating_software = "Open Pointcloud Studio".into();
        builder.point_format = Format::new(match (extended, cloud.has_rgb) {
            (false, false) => 0,
            (false, true) => 2,
            (true, false) => 6,
            (true, true) => 7,
        })?;
        builder
    };
    builder.point_format.is_compressed = format == ExportFormat::Laz;
    let transforms: [Transform; 3] = if let Some(header) = &source_header {
        let source = header.transforms();
        [source.x, source.y, source.z]
    } else {
        std::array::from_fn(|axis| {
            let min = cloud.bounds.min[axis];
            let extent = cloud.bounds.max[axis] - min;
            Transform {
                scale: 0.001_f64.max(extent / (f64::from(i32::MAX) * 0.9)),
                offset: min,
            }
        })
    };
    builder.transforms = Vector {
        x: transforms[0],
        y: transforms[1],
        z: transforms[2],
    };
    let options = las::WriterOptions::default().with_laz_parallelism(las::LazParallelism::Yes);
    let mut writer = Writer::with_options(temporary.reopen()?, builder.into_header()?, options)?;
    let batch_limit = if format == ExportFormat::Laz {
        PARALLEL_LAZ_BATCH_POINTS
    } else {
        LAS_BATCH_POINTS
    };
    let mut batch = Vec::with_capacity(batch_limit);
    let mut source_count = 0u64;
    let mut written_count = 0u64;
    let stream_result = if source_header.is_some() {
        (|| -> Result<(), LoadError> {
            let mut reader = las::Reader::from_path(&cloud.path)?;
            let input_format = *reader.header().point_format();
            let read_limit = if input_format.is_compressed {
                PARALLEL_LAZ_BATCH_POINTS
            } else {
                LAS_BATCH_POINTS
            };
            let mut read_batch = Vec::with_capacity(read_limit);
            loop {
                read_batch.clear();
                if reader.read_points_into(read_limit as u64, &mut read_batch)? == 0 {
                    break;
                }
                for mut raw_point in read_batch.drain(..) {
                    let original = convert_las_point(&raw_point, input_format);
                    let ordinal = source_count;
                    source_count += 1;
                    let Some(point) = map(ordinal, original) else {
                        continue;
                    };
                    update_las_record(&mut raw_point, original, point, &transforms, input_format)?;
                    batch.push(raw_point);
                    if batch.len() == batch_limit {
                        writer.write_points(&batch)?;
                        batch.clear();
                    }
                    written_count += 1;
                }
            }
            Ok(())
        })()
    } else {
        visit_points(&cloud.path, &mut |point| {
            let ordinal = source_count;
            source_count += 1;
            let Some(point) = map(ordinal, point) else {
                return Ok(());
            };
            if !point.xyz.iter().all(|value| value.is_finite()) {
                return Err(LoadError::InvalidData(
                    "transform produced non-finite coordinates".into(),
                ));
            }
            for (axis, transform) in transforms.iter().enumerate() {
                transform.inverse(point.xyz[axis])?;
            }
            let class_code = point.classification.unwrap_or(1);
            let overlap = class_code == 12;
            let classification =
                las::point::Classification::new(if overlap { 1 } else { class_code })?;
            let color = point.rgb.map(|rgb| {
                Color::new(
                    u16::from(rgb[0]) * 257,
                    u16::from(rgb[1]) * 257,
                    u16::from(rgb[2]) * 257,
                )
            });
            batch.push(LasPoint {
                x: point.xyz[0],
                y: point.xyz[1],
                z: point.xyz[2],
                intensity: point.intensity.unwrap_or(0),
                return_number: 1,
                number_of_returns: 1,
                classification,
                is_overlap: overlap,
                gps_time: extended.then_some(0.0),
                color: if cloud.has_rgb {
                    Some(color.unwrap_or_else(|| Color::new(0, 0, 0)))
                } else {
                    None
                },
                ..LasPoint::default()
            });
            if batch.len() == batch_limit {
                writer.write_points(&batch)?;
                batch.clear();
            }
            written_count += 1;
            Ok(())
        })
    };
    let stream_result = stream_result.and_then(|()| {
        if !batch.is_empty() {
            writer.write_points(&batch)?;
        }
        Ok(())
    });
    let close_result = finish_las_writer(writer);
    stream_result?;
    close_result?;
    if source_count != cloud.total_points {
        return Err(LoadError::InvalidData(format!(
            "source changed since loading (expected {} points, found {source_count})",
            cloud.total_points
        )));
    }
    if let Some(expected) = expected_count {
        if expected != written_count {
            return Err(LoadError::InvalidData(format!(
                "selection changed during export (expected {expected} points, wrote {written_count})"
            )));
        }
    }
    if SourceStamp::read(&cloud.path)? != expected_stamp {
        return Err(LoadError::InvalidData(
            "source changed during export".into(),
        ));
    }
    temporary
        .persist(destination)
        .map_err(|error| LoadError::Io(error.error))?;
    Ok(written_count)
}

/// Transform coordinates around the cloud center, writing a new file.
pub fn export_affine(
    cloud: &PointCloud,
    destination: impl AsRef<Path>,
    format: ExportFormat,
    translation: [f64; 3],
    scale: f64,
) -> Result<(), LoadError> {
    export_affine_where(
        cloud,
        destination,
        format,
        translation,
        scale,
        cloud.total_points,
        |_, _| true,
    )
}

/// Apply an affine transform to an exact full-resolution subset.
pub fn export_affine_where(
    cloud: &PointCloud,
    destination: impl AsRef<Path>,
    format: ExportFormat,
    translation: [f64; 3],
    scale: f64,
    expected_count: u64,
    mut include: impl FnMut(u64, &Point) -> bool,
) -> Result<(), LoadError> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(LoadError::InvalidData(
            "invalid transform parameters".into(),
        ));
    }
    export_affine_axes_where(
        cloud,
        destination,
        format,
        translation,
        [scale; 3],
        expected_count,
        &mut include,
    )
}

/// Transform each coordinate axis independently around the source bounds center.
pub fn export_affine_axes(
    cloud: &PointCloud,
    destination: impl AsRef<Path>,
    format: ExportFormat,
    translation: [f64; 3],
    scale: [f64; 3],
) -> Result<(), LoadError> {
    export_affine_axes_where(
        cloud,
        destination,
        format,
        translation,
        scale,
        cloud.total_points,
        |_, _| true,
    )
}

/// Apply per-axis scale and translation to an exact full-resolution subset.
pub fn export_affine_axes_where(
    cloud: &PointCloud,
    destination: impl AsRef<Path>,
    format: ExportFormat,
    translation: [f64; 3],
    scale: [f64; 3],
    expected_count: u64,
    mut include: impl FnMut(u64, &Point) -> bool,
) -> Result<(), LoadError> {
    if !translation.iter().all(|value| value.is_finite())
        || !scale.iter().all(|value| value.is_finite())
    {
        return Err(LoadError::InvalidData(
            "invalid transform parameters".into(),
        ));
    }
    let center = cloud.bounds.center();
    export_map(
        cloud,
        destination,
        format,
        expected_count,
        |ordinal, mut point| {
            if !include(ordinal, &point) {
                return None;
            }
            for axis in 0..3 {
                point.xyz[axis] = center[axis]
                    + (point.xyz[axis] - center[axis]) * scale[axis]
                    + translation[axis];
            }
            Some(point)
        },
    )
}

fn write_text_point(
    writer: &mut impl Write,
    point: Point,
    cloud: &PointCloud,
    format: ExportFormat,
) -> Result<(), LoadError> {
    let separator = if format == ExportFormat::Csv {
        ','
    } else {
        ' '
    };
    write!(
        writer,
        "{}{}{}{}{}",
        point.xyz[0], separator, point.xyz[1], separator, point.xyz[2]
    )?;
    if cloud.has_intensity {
        let normalized = f64::from(point.intensity.unwrap_or(0)) / 65535.0;
        write!(writer, "{separator}{normalized:.10}")?;
    }
    if cloud.has_rgb {
        let [red, green, blue] = point.rgb.unwrap_or([0, 0, 0]);
        write!(
            writer,
            "{separator}{red}{separator}{green}{separator}{blue}"
        )?;
    }
    if format == ExportFormat::Csv && cloud.has_classification {
        write!(writer, "{separator}{}", point.classification.unwrap_or(0))?;
    }
    writeln!(writer)?;
    Ok(())
}

fn write_ply_header(
    writer: &mut impl Write,
    cloud: &PointCloud,
    format: ExportFormat,
    point_count: &str,
) -> Result<(), LoadError> {
    let encoding = if format == ExportFormat::PlyAscii {
        "ascii"
    } else {
        "binary_little_endian"
    };
    writeln!(
        writer,
        "ply\nformat {encoding} 1.0\nelement vertex {}",
        point_count
    )?;
    writeln!(
        writer,
        "property double x\nproperty double y\nproperty double z"
    )?;
    if cloud.has_rgb {
        writeln!(
            writer,
            "property uchar red\nproperty uchar green\nproperty uchar blue"
        )?;
    }
    if cloud.has_intensity {
        writeln!(writer, "property ushort intensity")?;
    }
    if cloud.has_classification {
        writeln!(writer, "property uchar classification")?;
    }
    writeln!(writer, "end_header")?;
    Ok(())
}

/// The bytes the header of a PLY export of `cloud` takes, with the longest
/// point count it can name. `ops::bytes_per_point` adds it to its bound.
pub(crate) fn ply_header_bytes(cloud: &PointCloud, format: ExportFormat) -> u64 {
    let mut header = Vec::new();
    // Writing into memory cannot fail.
    let _ = write_ply_header(&mut header, cloud, format, "00000000000000000000");
    header.len() as u64
}

/// The bytes `write_ply_binary` writes for one point of `cloud`.
pub(crate) fn ply_binary_point_bytes(cloud: &PointCloud) -> u64 {
    24 + 3 * u64::from(cloud.has_rgb)
        + 2 * u64::from(cloud.has_intensity)
        + u64::from(cloud.has_classification)
}

fn has_extended_class(point: &Point) -> bool {
    point.classification.is_some_and(|code| code > 31)
}

/// A bounded preview can prove that extended records are needed, but only a
/// complete preview can rule them out for a classified source.
fn preview_extended_las_format(cloud: &PointCloud) -> Option<bool> {
    if cloud.total_points > u64::from(u32::MAX) {
        return Some(true);
    }
    if !cloud.has_classification {
        return Some(false);
    }
    if cloud.points.iter().any(has_extended_class) {
        return Some(true);
    }
    (cloud.points.len() as u64 == cloud.total_points).then_some(false)
}

/// Upper bound on the size of an uncompressed LAS or LAZ point record.
/// Preserve the source record length for LAS inputs. Budget for extended
/// records when the preview cannot rule out eight-bit classification.
pub(crate) fn las_point_bytes(cloud: &PointCloud) -> u64 {
    let source_is_las = cloud
        .path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("las") || extension.eq_ignore_ascii_case("laz")
        });
    if source_is_las {
        if let Ok(reader) = las::Reader::from_path(&cloud.path) {
            return u64::from(reader.header().point_format().len());
        }
    }
    let extended = preview_extended_las_format(cloud).unwrap_or(true);
    las::point::Format::new(match (extended, cloud.has_rgb) {
        (false, false) => 0,
        (false, true) => 2,
        (true, false) => 6,
        (true, true) => 7,
    })
    .map_or(36, |format| u64::from(format.len()))
}

/// The bytes of the fields of one point of an E57 export of `cloud` from a
/// source that is not E57, as `export_e57_map_count` lays them out:
/// coordinates as doubles, colours of one byte, an intensity of two.
pub(crate) fn e57_point_bytes(cloud: &PointCloud) -> u64 {
    24 + 3 * u64::from(cloud.has_rgb) + 2 * u64::from(cloud.has_intensity)
}

fn write_ply_ascii(
    writer: &mut impl Write,
    point: Point,
    cloud: &PointCloud,
) -> Result<(), LoadError> {
    write!(writer, "{} {} {}", point.xyz[0], point.xyz[1], point.xyz[2])?;
    if cloud.has_rgb {
        let [red, green, blue] = point.rgb.unwrap_or([0, 0, 0]);
        write!(writer, " {red} {green} {blue}")?;
    }
    if cloud.has_intensity {
        write!(writer, " {}", point.intensity.unwrap_or(0))?;
    }
    if cloud.has_classification {
        write!(writer, " {}", point.classification.unwrap_or(0))?;
    }
    writeln!(writer)?;
    Ok(())
}

fn write_ply_binary(
    writer: &mut impl Write,
    point: Point,
    cloud: &PointCloud,
) -> Result<(), LoadError> {
    for coordinate in point.xyz {
        writer.write_all(&coordinate.to_le_bytes())?;
    }
    if cloud.has_rgb {
        writer.write_all(&point.rgb.unwrap_or([0, 0, 0]))?;
    }
    if cloud.has_intensity {
        writer.write_all(&point.intensity.unwrap_or(0).to_le_bytes())?;
    }
    if cloud.has_classification {
        writer.write_all(&[point.classification.unwrap_or(0)])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{open, Bounds};

    #[test]
    fn edited_ptx_export_keeps_station_frames_and_filtered_blocks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stations.ptx");
        fs::write(&path, crate::ptx::tests::THREE_BLOCKS).unwrap();
        let mut cloud = open(&path, 100).unwrap();
        cloud.has_rgb = true;
        let out = dir.path().join("edited.e57");
        let offset = [100., 200., 300.];
        let map = |ordinal: u64, mut point: Point| {
            point.xyz = std::array::from_fn(|axis| point.xyz[axis] * 2. + offset[axis]);
            point.rgb = Some([12, 34, 56]);
            (ordinal >= 3).then_some(point)
        };
        export_e57_map_with_images(&cloud, &out, Some(3), 2., offset, map).unwrap();
        let scans = crate::e57_points::open_reader(&out).unwrap().pointclouds();
        assert_eq!(
            scans.iter().map(|s| s.records).collect::<Vec<_>>(),
            [0, 2, 1]
        );
        assert!(scans[1].transform.is_none());
        let reopened = open(&out, 100).unwrap();
        assert_eq!(reopened.scan_poses.len(), 2);
        assert_eq!(reopened.scan_poses[0].position, [120., 240., 360.]);
        assert_eq!(reopened.scan_poses[1].position, [180., 300., 420.]);
        for (point, original) in reopened.points.iter().zip(&cloud.points[3..]) {
            assert_eq!(
                point.xyz,
                std::array::from_fn(|axis| 2. * original.xyz[axis] + offset[axis])
            );
            assert_eq!(point.rgb, Some([12, 34, 56]));
            assert_eq!(point.intensity, original.intensity);
        }
        let saved = fs::read(&out).unwrap();
        assert!(export_e57_map_with_images(&cloud, &out, Some(4), 2., offset, map).is_err());
        assert_eq!(fs::read(&out).unwrap(), saved);
    }

    #[test]
    fn parallel_point_export_keeps_order_and_exact_count_across_batches() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("ordered.xyz");
        let mut source_file = BufWriter::new(
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(true)
                .open(&source)
                .unwrap(),
        );
        for ordinal in 0..65_541 {
            writeln!(source_file, "{ordinal} 1 2").unwrap();
        }
        source_file.flush().unwrap();
        let cloud = open(&source, 1).unwrap();
        for format in [
            ExportFormat::Xyz,
            ExportFormat::Pts,
            ExportFormat::Csv,
            ExportFormat::PlyAscii,
            ExportFormat::PlyBinary,
        ] {
            let destination = directory
                .path()
                .join(format!("ordered-{format:?}.{}", format.extension()));
            export_full(&cloud, &destination, format).unwrap();
            let mut count = 0u64;
            visit_points(&destination, &mut |point| {
                assert_eq!(point.xyz, [count as f64, 1.0, 2.0]);
                count += 1;
                Ok(())
            })
            .unwrap();
            assert_eq!(count, 65_541);
        }
    }

    #[test]
    fn classified_csv_uses_the_full_stream_to_choose_las_format() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("classified.csv");
        for (classes, extended) in [([1, 31, 2], false), ([32, 255, 1], true)] {
            let mut csv = String::from("x,y,z,classification\n");
            for (i, class) in classes.iter().enumerate() {
                csv.push_str(&format!("{i},0,1,{class}\n"));
            }
            fs::write(&source, csv).unwrap();
            let cloud = open(&source, 1).unwrap();
            assert_eq!(preview_extended_las_format(&cloud), None);
            for format in [ExportFormat::Las, ExportFormat::Laz] {
                let output = directory.path().join(format!("out.{}", format.extension()));
                export_full(&cloud, &output, format).unwrap();
                let mut reader = las::Reader::from_path(output).unwrap();
                assert_eq!(reader.header().point_format().is_extended, extended);
                assert!(u64::from(reader.header().point_format().len()) <= las_point_bytes(&cloud));
                let actual: Vec<u8> = reader
                    .points()
                    .map(|p| u8::from(p.unwrap().classification))
                    .collect();
                assert_eq!(actual, classes);
            }
        }
    }

    #[test]
    fn exports_full_source_not_sample() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.xyz");
        fs::write(&source, "1 2 3 10 20 30\n4 5 6 40 50 60\n7 8 9 70 80 90\n").unwrap();
        let cloud = open(&source, 1).unwrap();
        assert_eq!(cloud.points.len(), 1);
        for format in [
            ExportFormat::Xyz,
            ExportFormat::Pts,
            ExportFormat::Csv,
            ExportFormat::PlyAscii,
            ExportFormat::PlyBinary,
        ] {
            let destination = dir
                .path()
                .join(format!("output-{format:?}.{}", format.extension()));
            export_full(&cloud, &destination, format).unwrap();
            let reopened = open(&destination, 10).unwrap();
            assert_eq!(reopened.total_points, 3);
            assert_eq!(reopened.bounds, cloud.bounds);
            assert!(reopened.has_rgb);
        }
    }

    #[test]
    fn photo_colours_keep_float_intensity_grid_indices_and_unpainted_16bit_rgb() {
        use e57::{E57Reader, E57Writer, Record, RecordDataType, RecordName, RecordValue};
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("float-intensity.e57");
        let mut writer = E57Writer::new(
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(true)
                .open(&source)
                .unwrap(),
            "source",
        )
        .unwrap();
        let prototype = vec![
            Record::CARTESIAN_X_F64,
            Record::CARTESIAN_Y_F64,
            Record::CARTESIAN_Z_F64,
            Record {
                name: RecordName::Intensity,
                data_type: RecordDataType::Single {
                    min: Some(0.),
                    max: Some(1.),
                },
            },
            Record {
                name: RecordName::RowIndex,
                data_type: RecordDataType::U16,
            },
            Record {
                name: RecordName::ColorRed,
                data_type: RecordDataType::U16,
            },
            Record {
                name: RecordName::ColorGreen,
                data_type: RecordDataType::U16,
            },
            Record {
                name: RecordName::ColorBlue,
                data_type: RecordDataType::U16,
            },
        ];
        let mut scan = writer.add_pointcloud("scan", prototype.clone()).unwrap();
        scan.set_transform(Some(Default::default()));
        let rows: Vec<_> = [0.004455566f32, 0.1234567]
            .into_iter()
            .enumerate()
            .map(|(i, intensity)| {
                vec![
                    RecordValue::Double(i as f64),
                    RecordValue::Double(0.),
                    RecordValue::Double(0.),
                    RecordValue::Single(intensity),
                    RecordValue::Integer(7 + i as i64),
                    RecordValue::Integer(40_000),
                    RecordValue::Integer(32_000),
                    RecordValue::Integer(12_000),
                ]
            })
            .collect();
        for row in &rows {
            scan.add_point(row.clone()).unwrap();
        }
        scan.finalize().unwrap();
        writer.finalize().unwrap();
        drop(writer);
        let cloud = crate::open(&source, 10).unwrap();
        let mut colours = crate::photo_colour::PointColours::new(2);
        colours.set(0, [10, 20, 30]);
        let destination = directory.path().join("coloured.e57");
        assert_eq!(
            export_e57_colours_where(
                &cloud,
                &destination,
                Some(2),
                1.,
                [3., 4., 5.],
                &colours,
                |_, _| true
            )
            .unwrap(),
            Some(2)
        );
        let mut reader = E57Reader::new(fs::File::open(&destination).unwrap()).unwrap();
        let scan = reader.pointclouds()[0].clone();
        assert_eq!(scan.prototype.len(), prototype.len());
        for (actual, expected) in scan.prototype.iter().zip(&prototype) {
            assert_eq!(actual.name, expected.name);
            assert_eq!(
                format!("{:?}", actual.data_type),
                format!("{:?}", expected.data_type)
            );
        }
        assert_eq!(scan.transform.as_ref().unwrap().translation.x, 3.);
        let output: Vec<_> = reader
            .pointcloud_raw(&scan)
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(&output[0][..5], &rows[0][..5]);
        assert_eq!(
            &output[0][5..],
            &[
                RecordValue::Integer(2570),
                RecordValue::Integer(5140),
                RecordValue::Integer(7710)
            ]
        );
        assert_eq!(output[1], rows[1]);
        let subset = directory.path().join("subset.e57");
        export_e57_colours_where(
            &cloud,
            &subset,
            Some(1),
            1.,
            [0.; 3],
            &colours,
            |ordinal, _| ordinal == 1,
        )
        .unwrap()
        .unwrap();
        let mut reader = E57Reader::new(fs::File::open(subset).unwrap()).unwrap();
        let scan = reader.pointclouds()[0].clone();
        let subset: Vec<_> = reader
            .pointcloud_raw(&scan)
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(subset, vec![rows[1].clone()]);
    }

    #[test]
    fn photo_colours_add_rgb_without_losing_intensity_or_inventing_a_station() {
        use e57::{E57Reader, E57Writer, Record, RecordDataType, RecordName, RecordValue};
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("unposed.e57");
        let mut writer = E57Writer::new(
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(true)
                .open(&source)
                .unwrap(),
            "source",
        )
        .unwrap();
        let mut scan = writer
            .add_pointcloud(
                "scan",
                vec![
                    Record::CARTESIAN_X_F64,
                    Record::CARTESIAN_Y_F64,
                    Record::CARTESIAN_Z_F64,
                    Record {
                        name: RecordName::Intensity,
                        data_type: RecordDataType::Single {
                            min: Some(0.),
                            max: Some(1.),
                        },
                    },
                ],
            )
            .unwrap();
        for i in 0..2 {
            scan.add_point(vec![
                RecordValue::Double(i as f64),
                RecordValue::Double(0.),
                RecordValue::Double(0.),
                RecordValue::Single(0.1234567),
            ])
            .unwrap();
        }
        scan.finalize().unwrap();
        writer.finalize().unwrap();
        drop(writer);
        let cloud = crate::open(&source, 10).unwrap();
        let mut colours = crate::photo_colour::PointColours::new(2);
        colours.set(0, [8, 9, 10]);
        let destination = directory.path().join("coloured.e57");
        export_e57_colours_where(
            &cloud,
            &destination,
            Some(2),
            2.,
            [3., 4., 5.],
            &colours,
            |_, _| true,
        )
        .unwrap()
        .unwrap();
        let mut reader = E57Reader::new(fs::File::open(destination).unwrap()).unwrap();
        let scan = reader.pointclouds()[0].clone();
        assert!(scan.transform.is_none());
        let raw: Vec<_> = reader
            .pointcloud_raw(&scan)
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(raw[0][3], RecordValue::Single(0.1234567));
        assert_eq!(raw[1][3], raw[0][3]);
        assert_eq!(
            &raw[0][..3],
            &[
                RecordValue::Double(3.),
                RecordValue::Double(4.),
                RecordValue::Double(5.)
            ]
        );
        assert_eq!(
            &raw[1][..3],
            &[
                RecordValue::Double(5.),
                RecordValue::Double(4.),
                RecordValue::Double(5.)
            ]
        );
        let invalid = scan
            .prototype
            .iter()
            .position(|r| r.name == RecordName::IsColorInvalid)
            .unwrap();
        assert_eq!(raw[0][invalid], RecordValue::Integer(0));
        assert_eq!(raw[1][invalid], RecordValue::Integer(1));
    }

    #[test]
    fn photo_colours_transform_unposed_spherical_coordinates_without_quantizing_intensity() {
        use e57::{E57Reader, E57Writer, Record, RecordDataType, RecordName, RecordValue};
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("spherical.e57");
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&source)
            .unwrap();
        let mut writer = E57Writer::new(file, "source").unwrap();
        let mut scan = writer
            .add_pointcloud(
                "scan",
                vec![
                    Record::SPHERICAL_RANGE_F64,
                    Record::SPHERICAL_AZIMUTH_F64,
                    Record::SPHERICAL_ELEVATION_F64,
                    Record {
                        name: RecordName::Intensity,
                        data_type: RecordDataType::Single {
                            min: Some(0.),
                            max: Some(1.),
                        },
                    },
                ],
            )
            .unwrap();
        scan.add_point(vec![
            RecordValue::Double(2.),
            RecordValue::Double(0.),
            RecordValue::Double(0.),
            RecordValue::Single(0.1234567),
        ])
        .unwrap();
        scan.finalize().unwrap();
        writer.finalize().unwrap();
        drop(writer);
        let cloud = crate::open(&source, 10).unwrap();
        let mut colours = crate::photo_colour::PointColours::new(1);
        colours.set(0, [1, 2, 3]);
        let output = directory.path().join("output.e57");
        export_e57_colours_where(
            &cloud,
            &output,
            Some(1),
            2.,
            [1., 2., 3.],
            &colours,
            |_, _| true,
        )
        .unwrap()
        .unwrap();
        let reopened = crate::open(&output, 10).unwrap();
        for (actual, expected) in reopened.points[0].xyz.into_iter().zip([5., 2., 3.]) {
            assert!((actual - expected).abs() < 1e-12);
        }
        let mut reader = E57Reader::new(fs::File::open(output).unwrap()).unwrap();
        let scan = reader.pointclouds()[0].clone();
        assert!(scan.transform.is_none());
        let row = reader
            .pointcloud_raw(&scan)
            .unwrap()
            .next()
            .unwrap()
            .unwrap();
        assert_eq!(row[3], RecordValue::Single(0.1234567));
    }

    #[test]
    fn filtered_e57_keeps_scan_poses_names_and_per_scan_attributes() {
        use e57::{
            CylindricalImageProperties, E57Reader, E57Writer, ImageFormat, PinholeImageProperties,
            Quaternion, Record, RecordDataType, RecordName, RecordValue, SphericalImageProperties,
            Transform, Translation,
        };

        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("two-scans.e57");
        let mut writer = E57Writer::new(
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(true)
                .open(&source)
                .unwrap(),
            "{00000000-0000-4000-8000-000000000001}",
        )
        .unwrap();
        {
            let mut prototype = vec![
                Record::CARTESIAN_X_F64,
                Record::CARTESIAN_Y_F64,
                Record::CARTESIAN_Z_F64,
            ];
            for name in [
                RecordName::ColorRed,
                RecordName::ColorGreen,
                RecordName::ColorBlue,
            ] {
                prototype.push(Record {
                    name,
                    data_type: RecordDataType::U16,
                });
            }
            prototype.push(Record {
                name: RecordName::Intensity,
                data_type: RecordDataType::U16,
            });
            prototype.push(Record {
                name: RecordName::RowIndex,
                data_type: RecordDataType::U16,
            });
            let mut scan = writer
                .add_pointcloud("{00000000-0000-4000-8000-000000000002}", prototype)
                .unwrap();
            scan.set_name(Some("East station".into()));
            scan.set_transform(Some(Transform {
                rotation: Quaternion::default(),
                translation: Translation {
                    x: 100.0,
                    y: 200.0,
                    z: 10.0,
                },
            }));
            for (row, x) in [1.0, 2.0].into_iter().enumerate() {
                scan.add_point(vec![
                    RecordValue::Double(x),
                    RecordValue::Double(0.0),
                    RecordValue::Double(0.0),
                    RecordValue::Integer(1_000),
                    RecordValue::Integer(2_000),
                    RecordValue::Integer(3_000),
                    RecordValue::Integer(1_000),
                    RecordValue::Integer(row as i64),
                ])
                .unwrap();
            }
            scan.finalize().unwrap();
        }
        {
            let mut scan = writer
                .add_pointcloud(
                    "{00000000-0000-4000-8000-000000000003}",
                    vec![
                        Record::CARTESIAN_X_F64,
                        Record::CARTESIAN_Y_F64,
                        Record::CARTESIAN_Z_F64,
                    ],
                )
                .unwrap();
            scan.set_name(Some("North station".into()));
            scan.set_transform(Some(Transform {
                rotation: Quaternion {
                    w: std::f64::consts::FRAC_1_SQRT_2,
                    x: 0.0,
                    y: 0.0,
                    z: std::f64::consts::FRAC_1_SQRT_2,
                },
                translation: Translation {
                    x: 200.0,
                    y: 300.0,
                    z: 20.0,
                },
            }));
            for (x, y) in [(1.0, 0.0), (0.0, 1.0)] {
                scan.add_point(vec![
                    RecordValue::Double(x),
                    RecordValue::Double(y),
                    RecordValue::Double(0.0),
                ])
                .unwrap();
            }
            scan.finalize().unwrap();
        }
        let image_bytes = b"scanner image bytes";
        {
            let mut image = writer
                .add_image("{00000000-0000-4000-8000-000000000004}")
                .unwrap();
            image.set_name("East photo");
            image.set_pointcloud_guid("{00000000-0000-4000-8000-000000000002}");
            image.set_transform(Transform {
                rotation: Quaternion::default(),
                translation: Translation {
                    x: 100.0,
                    y: 200.0,
                    z: 10.0,
                },
            });
            image
                .add_pinhole(
                    ImageFormat::Jpeg,
                    &mut image_bytes.as_slice(),
                    PinholeImageProperties {
                        width: 32,
                        height: 16,
                        focal_length: 0.02,
                        pixel_width: 0.001,
                        pixel_height: 0.001,
                        principal_x: 15.5,
                        principal_y: 7.5,
                    },
                    None,
                )
                .unwrap();
            image.finalize().unwrap();
        }
        {
            let mut image = writer
                .add_image("{00000000-0000-4000-8000-000000000005}")
                .unwrap();
            image.set_name("North panorama");
            image.set_pointcloud_guid("{00000000-0000-4000-8000-000000000003}");
            image.set_transform(Transform {
                rotation: Quaternion::default(),
                translation: Translation {
                    x: 200.0,
                    y: 300.0,
                    z: 20.0,
                },
            });
            image
                .add_spherical(
                    ImageFormat::Jpeg,
                    &mut image_bytes.as_slice(),
                    SphericalImageProperties {
                        width: 32,
                        height: 16,
                        pixel_width: std::f64::consts::TAU / 32.0,
                        pixel_height: std::f64::consts::PI / 16.0,
                    },
                    None,
                )
                .unwrap();
            image.finalize().unwrap();
        }
        {
            let mut image = writer
                .add_image("{00000000-0000-4000-8000-000000000006}")
                .unwrap();
            image.set_transform(Transform {
                rotation: Quaternion::default(),
                translation: Translation {
                    x: 200.0,
                    y: 300.0,
                    z: 20.0,
                },
            });
            image
                .add_cylindrical(
                    ImageFormat::Jpeg,
                    &mut image_bytes.as_slice(),
                    CylindricalImageProperties {
                        width: 32,
                        height: 16,
                        pixel_width: std::f64::consts::TAU / 32.0,
                        pixel_height: 0.01,
                        radius: 1.0,
                        principal_y: 8.0,
                    },
                    None,
                )
                .unwrap();
            image.finalize().unwrap();
        }
        writer
            .finalize_customized_xml(|xml| {
                Ok(xml
                    .replace("<readius ", "<radius ")
                    .replace("<readius>", "<radius>")
                    .replace("</readius>", "</radius>"))
            })
            .unwrap();

        let cloud = open(&source, 4).unwrap();
        assert_eq!(cloud.total_points, 4);
        let destination = dir.path().join("selected.e57");
        export_where(&cloud, &destination, ExportFormat::E57, 2, |ordinal, _| {
            ordinal == 0 || ordinal == 2
        })
        .unwrap();
        let reopened = open(&destination, 4).unwrap();
        assert_eq!(reopened.total_points, 2);
        let mut exported_images = E57Reader::from_file(&destination).unwrap();
        let image_headers = exported_images.images();
        assert_eq!(image_headers.len(), 3);
        let exported_scans = exported_images.pointclouds();
        assert_eq!(
            image_headers[0].pointcloud_guid.as_ref(),
            exported_scans[0].guid.as_ref()
        );
        assert_eq!(
            image_headers[1].pointcloud_guid.as_ref(),
            exported_scans[1].guid.as_ref()
        );
        for image in &image_headers {
            let blob = match image.projection.as_ref().unwrap() {
                e57::Projection::Pinhole(photo) => &photo.blob.data,
                e57::Projection::Spherical(photo) => &photo.blob.data,
                e57::Projection::Cylindrical(photo) => &photo.blob.data,
            };
            let mut bytes = Vec::new();
            exported_images.blob(blob, &mut bytes).unwrap();
            let mut pages = crate::e57_quick::Source::open(&destination, 1024).unwrap();
            let mut header = Vec::new();
            let logical = crate::e57_quick::logical_offset(blob.offset, 1024);
            pages.read(logical, 16, &mut header).unwrap();
            assert_eq!(
                header[8..],
                (16 + blob.length).next_multiple_of(4).to_le_bytes()
            );
            assert_eq!(bytes, image_bytes);
        }
        assert_eq!(reopened.scan_poses.len(), 2);
        assert_eq!(reopened.scan_poses[0].label, "East station");
        assert_eq!(reopened.scan_poses[1].label, "North station");
        assert!((reopened.points[0].xyz[0] - 101.0).abs() < 1e-9);
        assert!((reopened.points[1].xyz[1] - 301.0).abs() < 1e-9);
        assert_eq!(reopened.points[0].rgb, Some([4, 8, 12]));
        assert_eq!(reopened.points[0].intensity, Some(1_000));
        assert_eq!(reopened.points[1].rgb, None);
        assert_eq!(reopened.points[1].intensity, None);
        let scan_headers = E57Reader::from_file(&destination).unwrap().pointclouds();
        assert_eq!(scan_headers.len(), 2);
        assert_eq!(scan_headers[0].records, 1);
        assert_eq!(scan_headers[1].records, 1);
        let source_headers = E57Reader::from_file(&source).unwrap().pointclouds();
        assert_eq!(
            scan_headers[0].prototype.len(),
            source_headers[0].prototype.len()
        );
        assert_eq!(scan_headers[0].prototype[3].name, RecordName::ColorRed);
        assert!(matches!(
            scan_headers[0].prototype[3].data_type,
            RecordDataType::Integer { min: 0, max: 65535 }
        ));
        assert_eq!(scan_headers[0].prototype[7].name, RecordName::RowIndex);
        let mut source_reader = E57Reader::from_file(&source).unwrap();
        let mut output_reader = E57Reader::from_file(&destination).unwrap();
        for (source_scan, output_scan) in source_headers.iter().zip(&scan_headers) {
            let source_point = source_reader
                .pointcloud_raw(source_scan)
                .unwrap()
                .next()
                .unwrap()
                .unwrap();
            let output_point = output_reader
                .pointcloud_raw(output_scan)
                .unwrap()
                .next()
                .unwrap()
                .unwrap();
            assert_eq!(output_point, source_point);
        }

        let translated = dir.path().join("translated.e57");
        assert_eq!(
            export_e57_translated_where(
                &cloud,
                &translated,
                Some(2),
                [10.0, -5.0, 2.0],
                |ordinal, _| ordinal == 0 || ordinal == 2,
            )
            .unwrap(),
            Some(2)
        );
        let moved = open(&translated, 4).unwrap();
        assert_eq!(moved.scan_poses.len(), 2);
        assert_eq!(moved.scan_poses[0].position, [110.0, 195.0, 12.0]);
        assert_eq!(moved.scan_poses[1].position, [210.0, 295.0, 22.0]);
        assert!((moved.points[0].xyz[0] - 111.0).abs() < 1e-9);
        assert!((moved.points[1].xyz[1] - 296.0).abs() < 1e-9);
        let moved_headers = E57Reader::from_file(&translated).unwrap().pointclouds();
        let mut moved_reader = E57Reader::from_file(&translated).unwrap();
        for (source_scan, moved_scan) in source_headers.iter().zip(&moved_headers) {
            let source_point = source_reader
                .pointcloud_raw(source_scan)
                .unwrap()
                .next()
                .unwrap()
                .unwrap();
            let moved_point = moved_reader
                .pointcloud_raw(moved_scan)
                .unwrap()
                .next()
                .unwrap()
                .unwrap();
            assert_eq!(moved_point, source_point);
        }

        let scaled = dir.path().join("scaled.e57");
        assert_eq!(
            export_e57_uniform_affine_where(
                &cloud,
                &scaled,
                Some(2),
                2.0,
                [10.0, -5.0, 2.0],
                |ordinal, _| ordinal == 0 || ordinal == 2,
            )
            .unwrap(),
            Some(2)
        );
        let resized = open(&scaled, 4).unwrap();
        assert_eq!(resized.scan_poses.len(), 2);
        assert_eq!(resized.scan_poses[0].position, [210.0, 395.0, 22.0]);
        assert_eq!(resized.scan_poses[1].position, [410.0, 595.0, 42.0]);
        assert!((resized.points[0].xyz[0] - 212.0).abs() < 1e-9);
        assert!((resized.points[1].xyz[1] - 597.0).abs() < 1e-9);
        let scaled_headers = E57Reader::from_file(&scaled).unwrap().pointclouds();
        let mut scaled_reader = E57Reader::from_file(&scaled).unwrap();
        for (source_scan, scaled_scan) in source_headers.iter().zip(&scaled_headers) {
            let source_point = source_reader
                .pointcloud_raw(source_scan)
                .unwrap()
                .next()
                .unwrap()
                .unwrap();
            let scaled_point = scaled_reader
                .pointcloud_raw(scaled_scan)
                .unwrap()
                .next()
                .unwrap()
                .unwrap();
            assert_eq!(scaled_point[3..], source_point[3..]);
            assert_eq!(scaled_point[0], RecordValue::Double(2.0));
        }

        let section = dir.path().join("section.e57");
        let written = export_section(
            &cloud,
            &section,
            ExportFormat::E57,
            Bounds {
                min: [199.5, 300.5, 19.5],
                max: [200.5, 301.5, 20.5],
            },
        )
        .unwrap();
        assert_eq!(written, 1);
        assert_eq!(open(&section, 2).unwrap().scan_poses.len(), 2);

        let existing = dir.path().join("existing.e57");
        fs::write(&existing, b"leave this untouched").unwrap();
        assert!(
            export_where(&cloud, &existing, ExportFormat::E57, 3, |ordinal, _| {
                ordinal == 0 || ordinal == 2
            })
            .is_err()
        );
        assert_eq!(fs::read(&existing).unwrap(), b"leave this untouched");

        let coloured = dir.path().join("coloured.e57");
        assert_eq!(
            export_e57_map_with_images(
                &cloud,
                &coloured,
                Some(4),
                1.0,
                [0.0; 3],
                |_, mut point| {
                    point.rgb = Some([20, 40, 60]);
                    Some(point)
                },
            )
            .unwrap(),
            4
        );
        let coloured_reader = E57Reader::from_file(&coloured).unwrap();
        assert_eq!(coloured_reader.images().len(), 3);
        let merged_scan_guid = coloured_reader.pointclouds()[0].guid.clone();
        assert!(coloured_reader.images()[..2]
            .iter()
            .all(|image| image.pointcloud_guid == merged_scan_guid));
        assert_eq!(
            open(&coloured, 4).unwrap().points[0].rgb,
            Some([20, 40, 60])
        );
        let unsupported = dir.path().join("unsupported-photo-edit.e57");
        assert!(
            export_map(&cloud, &unsupported, ExportFormat::E57, 4, |_, point| {
                Some(point)
            })
            .is_err()
        );
        assert!(!unsupported.exists());
    }

    #[test]
    fn e57_export_round_trips_attributes_and_keeps_full_source_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("survey.ply");
        fs::write(
            &source,
            "ply\nformat ascii 1.0\nelement vertex 3\nproperty double x\nproperty double y\nproperty double z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nproperty ushort intensity\nend_header\n207000.001 474000.002 1.234 10 20 30 1234\n207001.003 474001.004 2.345 40 50 60 5678\n207002.005 474002.006 3.456 70 80 90 9012\n",
        )
        .unwrap();
        let cloud = open(&source, 1).unwrap();
        let output = dir.path().join("survey.e57");
        export_full(&cloud, &output, ExportFormat::E57).unwrap();
        let reopened = open(&output, 3).unwrap();
        assert_eq!(reopened.total_points, 3);
        assert_eq!(reopened.bounds, cloud.bounds);
        assert_eq!(reopened.points[1].rgb, Some([40, 50, 60]));
        assert_eq!(reopened.points[1].intensity, Some(5678));
        let no_pose_translation = dir.path().join("no-pose-translation.e57");
        assert_eq!(
            export_e57_translated_where(
                &reopened,
                &no_pose_translation,
                Some(3),
                [1.0, 2.0, 3.0],
                |_, _| true,
            )
            .unwrap(),
            None
        );
        assert!(!no_pose_translation.exists());

        let copy = dir.path().join("copy.e57");
        export_full(&reopened, &copy, ExportFormat::E57).unwrap();
        assert_eq!(fs::read(&copy).unwrap(), fs::read(&output).unwrap());

        let selected = dir.path().join("selected.e57");
        export_where(&reopened, &selected, ExportFormat::E57, 2, |ordinal, _| {
            ordinal != 1
        })
        .unwrap();
        let selected = open(&selected, 2).unwrap();
        assert_eq!(selected.total_points, 2);
        assert_eq!(selected.points[1].xyz, [207002.005, 474002.006, 3.456]);
        assert_eq!(selected.points[1].intensity, Some(9012));

        let moved = dir.path().join("moved.e57");
        export_affine(&reopened, &moved, ExportFormat::E57, [10.0, 0.0, 0.0], 1.0).unwrap();
        let moved = open(&moved, 3).unwrap();
        assert_eq!(moved.total_points, 3);
        assert_eq!(moved.points[0].xyz, [207010.001, 474000.002, 1.234]);

        let section = dir.path().join("section.e57");
        let written = export_section(
            &reopened,
            &section,
            ExportFormat::E57,
            Bounds {
                min: [207001.0, 474001.0, 2.0],
                max: [207003.0, 474003.0, 4.0],
            },
        )
        .unwrap();
        assert_eq!(written, 2);
        assert_eq!(open(&section, 2).unwrap().total_points, 2);
    }

    #[test]
    fn e57_export_round_trips_xyz_only() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("points.xyz");
        fs::write(&source, "1 2 3\n4 5 6\n7 8 9\n").unwrap();
        let cloud = open(&source, 1).unwrap();
        let output = dir.path().join("points.e57");
        export_full(&cloud, &output, ExportFormat::E57).unwrap();
        let reopened = open(&output, 3).unwrap();
        assert_eq!(reopened.total_points, 3);
        assert!(!reopened.has_rgb);
    }

    #[test]
    fn e57_intensity_only_does_not_invent_rgb() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("intensity.ply");
        fs::write(
            &source,
            "ply\nformat ascii 1.0\nelement vertex 2\nproperty double x\nproperty double y\nproperty double z\nproperty ushort intensity\nend_header\n1 2 3 1234\n4 5 6 5678\n",
        )
        .unwrap();
        let cloud = open(&source, 1).unwrap();
        let output = dir.path().join("intensity.e57");
        export_full(&cloud, &output, ExportFormat::E57).unwrap();
        let reopened = open(&output, 2).unwrap();
        assert_eq!(reopened.total_points, 2);
        assert!(!reopened.has_rgb);
        assert_eq!(reopened.points[1].intensity, Some(5678));
    }

    #[test]
    fn las_and_laz_export_stream_full_source_with_attributes_and_selection() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("survey.ply");
        fs::write(
            &source,
            "ply\nformat ascii 1.0\nelement vertex 3\nproperty double x\nproperty double y\nproperty double z\nproperty ushort intensity\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nproperty uchar classification\nend_header\n207000.001 474000.002 1.234 1234 10 20 30 2\n207001.003 474001.004 2.345 5678 40 50 60 6\n207002.005 474002.006 3.456 9012 70 80 90 5\n",
        )
        .unwrap();
        let cloud = open(&source, 1).unwrap();
        assert_eq!(cloud.points.len(), 1);
        for format in [ExportFormat::Las, ExportFormat::Laz] {
            let output = dir.path().join(format!("subset.{}", format.extension()));
            export_where(&cloud, &output, format, 2, |ordinal, _| ordinal != 1).unwrap();
            let reopened = open(&output, 1).unwrap();
            assert_eq!(reopened.total_points, 2);
            assert_eq!(reopened.points.len(), 1);
            let mut points = Vec::new();
            visit_points(&output, &mut |point| {
                points.push(point);
                Ok(())
            })
            .unwrap();
            assert_eq!(points.len(), 2);
            for (actual, expected) in points.iter().zip([
                ([207000.001, 474000.002, 1.234], [10, 20, 30], 1234, 2),
                ([207002.005, 474002.006, 3.456], [70, 80, 90], 9012, 5),
            ]) {
                for axis in 0..3 {
                    assert!((actual.xyz[axis] - expected.0[axis]).abs() < 0.000_01);
                }
                assert_eq!(actual.rgb, Some(expected.1));
                assert_eq!(actual.intensity, Some(expected.2));
                assert_eq!(actual.classification, Some(expected.3));
            }
        }
    }

    #[test]
    fn laz_export_keeps_las_projection_records() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.las");
        let mut builder = las::Builder::from((1, 4));
        builder.point_format = las::point::Format::new(3).unwrap();
        builder.vlrs.push(las::Vlr {
            user_id: "LASF_Projection".into(),
            record_id: 34735,
            description: "GeoKeyDirectoryTag".into(),
            data: vec![1, 0, 1, 0],
        });
        builder.vlrs.push(las::Vlr {
            user_id: "OpenPTS".into(),
            record_id: 65_000,
            description: "Producer metadata".into(),
            data: vec![7, 8, 9],
        });
        let mut writer = las::Writer::new(
            std::fs::File::create(&source).unwrap(),
            builder.into_header().unwrap(),
        )
        .unwrap();
        writer
            .write_point(las::Point {
                x: 1.0,
                y: 2.0,
                z: 3.0,
                return_number: 2,
                number_of_returns: 3,
                gps_time: Some(123.456),
                color: Some(las::Color::new(12_345, 23_456, 34_567)),
                ..las::Point::default()
            })
            .unwrap();
        writer.close().unwrap();
        drop(writer);

        let cloud = open(&source, 1).unwrap();
        let exact_copy = dir.path().join("exact-copy.las");
        export_full(&cloud, &exact_copy, ExportFormat::Las).unwrap();
        assert_eq!(fs::read(&exact_copy).unwrap(), fs::read(&source).unwrap());
        let destination = dir.path().join("converted.laz");
        export_full(&cloud, &destination, ExportFormat::Laz).unwrap();
        let mut output = las::Reader::from_path(&destination).unwrap();
        assert_eq!(output.header().number_of_points(), 1);
        assert!(output
            .header()
            .vlrs()
            .iter()
            .any(|vlr| vlr.user_id == "LASF_Projection"
                && vlr.record_id == 34735
                && vlr.data == [1, 0, 1, 0]));
        let original_point = las::Reader::from_path(&source)
            .unwrap()
            .points()
            .next()
            .unwrap()
            .unwrap();
        let converted_point = output.points().next().unwrap().unwrap();
        assert_eq!(converted_point, original_point);
        let laz_cloud = open(&destination, 1).unwrap();
        let laz_copy = dir.path().join("exact-copy.laz");
        export_full(&laz_cloud, &laz_copy, ExportFormat::Laz).unwrap();
        assert_eq!(
            fs::read(&laz_copy).unwrap(),
            fs::read(&destination).unwrap()
        );
        let restored = dir.path().join("restored.las");
        export_full(&laz_cloud, &restored, ExportFormat::Las).unwrap();
        let restored_point = las::Reader::from_path(&restored)
            .unwrap()
            .points()
            .next()
            .unwrap()
            .unwrap();
        assert_eq!(restored_point, original_point);

        let selected = dir.path().join("selected.laz");
        export_where(&laz_cloud, &selected, ExportFormat::Laz, 1, |_, _| true).unwrap();
        let mut selected_reader = las::Reader::from_path(&selected).unwrap();
        assert_eq!(selected_reader.header().number_of_points(), 1);
        assert!(selected_reader
            .header()
            .vlrs()
            .iter()
            .any(|vlr| vlr.user_id == "LASF_Projection" && vlr.record_id == 34735));
        assert!(selected_reader.header().vlrs().iter().any(|vlr| {
            vlr.user_id == "OpenPTS" && vlr.record_id == 65_000 && vlr.data == [7, 8, 9]
        }));
        assert_eq!(
            selected_reader.points().next().unwrap().unwrap(),
            original_point
        );

        let moved = dir.path().join("moved.laz");
        export_affine(&laz_cloud, &moved, ExportFormat::Laz, [10.0, 0.0, 0.0], 1.0).unwrap();
        let moved_point = las::Reader::from_path(&moved)
            .unwrap()
            .points()
            .next()
            .unwrap()
            .unwrap();
        let mut expected_moved = original_point;
        expected_moved.x += 10.0;
        assert_eq!(moved_point, expected_moved);
    }

    #[test]
    fn overlap_is_a_class_in_legacy_las_and_an_independent_flag_in_extended_las() {
        let dir = tempfile::tempdir().unwrap();
        for (format, source_class, expected_class) in [(3, 1, 12), (7, 2, 2)] {
            let path = dir.path().join(format!("source-{format}.laz"));
            let mut builder = las::Builder::from((1, 4));
            builder.point_format = las::point::Format::new(format).unwrap();
            let mut writer = las::Writer::from_path(&path, builder.into_header().unwrap()).unwrap();
            writer
                .write_point(las::Point {
                    classification: las::point::Classification::new(source_class).unwrap(),
                    is_overlap: true,
                    gps_time: Some(0.),
                    color: Some(las::Color::default()),
                    ..Default::default()
                })
                .unwrap();
            writer.close().unwrap();

            let preview = crate::open_las_preview(&path, 1).unwrap();
            assert_eq!(preview.points[0].classification, Some(expected_class));
            let cloud = open(&path, 1).unwrap();
            assert_eq!(cloud.points[0].classification, Some(expected_class));
            let scene = dir.path().join(format!("scene-{format}.laz"));
            crate::scene_export::write_las_scene(
                &[crate::scene_export::SceneSource {
                    cloud: &cloud,
                    transform: Default::default(),
                }],
                &scene,
                true,
                &mut |_, _, _| true,
                &mut |_, _| Ok(()),
            )
            .unwrap();
            let normalized = las::Reader::from_path(scene)
                .unwrap()
                .read_point()
                .unwrap()
                .unwrap();
            assert_eq!(u8::from(normalized.classification), source_class);
            assert!(normalized.is_overlap);

            let dest = dir.path().join(format!("edited-{format}.las"));
            export_map(&cloud, &dest, ExportFormat::Las, 1, |_, mut point| {
                assert_eq!(point.classification, Some(expected_class));
                point.classification = Some(6);
                Some(point)
            })
            .unwrap();
            let edited = las::Reader::from_path(dest)
                .unwrap()
                .read_point()
                .unwrap()
                .unwrap();
            assert_eq!(u8::from(edited.classification), 6);
            assert_eq!(edited.is_overlap, format == 7);
        }
    }

    #[test]
    fn merge_rejects_mixed_gps_times_before_normalising_different_point_formats() {
        let dir = tempfile::tempdir().unwrap();
        let source = |name: &str, format: u8, time_type, time| {
            let path = dir.path().join(name);
            let mut builder = las::Builder::from((1, 2));
            builder.point_format = las::point::Format::new(format).unwrap();
            builder.gps_time_type = time_type;
            let mut writer = las::Writer::from_path(&path, builder.into_header().unwrap()).unwrap();
            writer
                .write_point(las::Point {
                    gps_time: time,
                    ..Default::default()
                })
                .unwrap();
            writer.close().unwrap();
            crate::open_las_header(path).unwrap()
        };
        let no_time = source("no-time.las", 0, las::GpsTimeType::Week, None);
        let week = source("week.las", 1, las::GpsTimeType::Week, Some(304530.125));
        let adjusted = source(
            "adjusted.laz",
            1,
            las::GpsTimeType::Standard,
            Some(474530000.125),
        );
        let dest = dir.path().join("merged.las");
        std::fs::write(&dest, b"previous output").unwrap();
        for sources in [vec![&week, &adjusted], vec![&no_time, &adjusted, &week]] {
            let err = merge_las_map_count(
                &sources,
                &dest,
                ExportFormat::Las,
                None,
                &mut |_, _, point| Some(point),
                &mut |_, _, _| Ok(()),
            )
            .unwrap_err();
            assert!(err
                .to_string()
                .contains("mixes GPS week time and adjusted standard GPS time"));
            assert_eq!(std::fs::read(&dest).unwrap(), b"previous output");
        }
    }

    #[test]
    fn merged_laz_keeps_attributes_edits_and_atomic_output() {
        let dir = tempfile::tempdir().unwrap();
        let make_source = |name: &str, points: &[las::Point]| {
            let path = dir.path().join(name);
            let mut builder = las::Builder::from((1, 4));
            builder.point_format = las::point::Format::new(7).unwrap();
            builder.point_format.extra_bytes = 4;
            builder.transforms = las::Vector {
                x: las::Transform {
                    scale: 0.001,
                    offset: 0.0,
                },
                y: las::Transform {
                    scale: 0.001,
                    offset: 0.0,
                },
                z: las::Transform {
                    scale: 0.001,
                    offset: 0.0,
                },
            };
            builder.vlrs.push(las::Vlr {
                user_id: "LASF_Projection".into(),
                record_id: 34735,
                description: "GeoKeyDirectoryTag".into(),
                data: vec![1, 0, 1, 0],
            });
            let mut writer = las::Writer::new(
                std::fs::File::create(&path).unwrap(),
                builder.into_header().unwrap(),
            )
            .unwrap();
            for point in points {
                writer.write_point(point.clone()).unwrap();
            }
            writer.close().unwrap();
            path
        };
        let make_point = |x: f64, time: f64| las::Point {
            x,
            y: 474_000.003,
            z: 1.234,
            return_number: 2,
            number_of_returns: 3,
            gps_time: Some(time),
            color: Some(las::Color::new(12_345, 23_456, 34_567)),
            scanner_channel: 2,
            extra_bytes: vec![1, 2, 3, 4],
            ..las::Point::default()
        };
        let first_points = [make_point(207_000.001, 1.25), make_point(207_000.002, 2.5)];
        let second_points = [make_point(208_000.001, 3.75), make_point(208_000.002, 5.0)];
        let first = make_source("first.las", &first_points);
        let second = make_source("second.las", &second_points);
        let first_cloud = crate::open_las_header(&first).unwrap();
        let second_cloud = crate::open_las_header(&second).unwrap();
        let sources = [&first_cloud, &second_cloud];
        let destination = dir.path().join("merged.laz");
        let mut last_progress = (0, 0, 0);
        let written = merge_las_map_count(
            &sources,
            &destination,
            ExportFormat::Laz,
            Some(3),
            &mut |index, ordinal, mut point| {
                if index == 0 && ordinal == 1 {
                    return None;
                }
                if index == 1 && ordinal == 0 {
                    point.xyz[0] += 10.0;
                }
                Some(point)
            },
            &mut |processed, total, written| {
                last_progress = (processed, total, written);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(written, 3);
        assert_eq!(last_progress, (4, 4, 3));
        let mut reader = las::Reader::from_path(&destination).unwrap();
        assert_eq!(reader.header().number_of_points(), 3);
        assert_eq!(
            reader.header().transforms(),
            las::Reader::from_path(&first)
                .unwrap()
                .header()
                .transforms()
        );
        assert!(reader
            .header()
            .vlrs()
            .iter()
            .any(|vlr| vlr.user_id == "LASF_Projection"));
        let points = reader.points().collect::<Result<Vec<_>, _>>().unwrap();
        let first_source_points = las::Reader::from_path(&first)
            .unwrap()
            .points()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let second_source_points = las::Reader::from_path(&second)
            .unwrap()
            .points()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(points[0], first_source_points[0]);
        let mut moved = second_source_points[0].clone();
        moved.x += 10.0;
        assert_eq!(points[1], moved);
        assert_eq!(points[2], second_source_points[1]);

        fs::write(&destination, b"existing output").unwrap();
        let cancelled = merge_las_map_count(
            &sources,
            &destination,
            ExportFormat::Laz,
            None,
            &mut |_, _, point| Some(point),
            &mut |_, _, _| Err(LoadError::Cancelled),
        );
        assert!(matches!(cancelled, Err(LoadError::Cancelled)));
        assert_eq!(fs::read(&destination).unwrap(), b"existing output");
    }

    #[test]
    fn filtered_las_keeps_original_millimeter_grid() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("survey.las");
        let mut builder = las::Builder::from((1, 4));
        builder.transforms = las::Vector {
            x: las::Transform {
                scale: 0.001,
                offset: 207_000.0,
            },
            y: las::Transform {
                scale: 0.001,
                offset: 474_000.0,
            },
            z: las::Transform {
                scale: 0.001,
                offset: 0.0,
            },
        };
        let mut writer = las::Writer::new(
            std::fs::File::create(&source).unwrap(),
            builder.into_header().unwrap(),
        )
        .unwrap();
        for x in [207_000.001, 207_000.002] {
            writer
                .write_point(las::Point {
                    x,
                    y: 474_000.003,
                    z: 1.234,
                    ..las::Point::default()
                })
                .unwrap();
        }
        writer.close().unwrap();
        drop(writer);

        let cloud = open(&source, 1).unwrap();
        let destination = dir.path().join("selected.laz");
        export_where(&cloud, &destination, ExportFormat::Laz, 1, |ordinal, _| {
            ordinal == 0
        })
        .unwrap();
        let mut source_reader = las::Reader::from_path(&source).unwrap();
        let mut output_reader = las::Reader::from_path(&destination).unwrap();
        assert_eq!(output_reader.header().number_of_points(), 1);
        assert_eq!(
            output_reader.header().transforms(),
            source_reader.header().transforms()
        );
        assert_eq!(
            output_reader.points().next().unwrap().unwrap(),
            source_reader.points().next().unwrap().unwrap()
        );
    }

    #[test]
    fn las_bounds_match_stored_points_after_fractional_grid_edits() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("survey.xyz");
        fs::write(&source, "208000 475000 -2\n208001 475001 -1\n").unwrap();
        let cloud = open(&source, 2).unwrap();
        let translate = |mut point: Point| {
            point.xyz[0] += 0.0004;
            point.xyz[1] -= 0.0006;
            point.xyz[2] += 0.0006;
            Some(point)
        };
        let check_bounds = |path: &Path, count| {
            let mut reader = las::Reader::from_path(path).unwrap();
            let reported = reader.header().bounds();
            let mut measured = las::Bounds::default();
            let points = reader.points().collect::<Result<Vec<_>, _>>().unwrap();
            assert_eq!(points.len(), count);
            for point in points {
                measured.grow(&point);
            }
            assert_eq!(reported, measured);
        };
        for format in [ExportFormat::Las, ExportFormat::Laz] {
            let exported = dir.path().join(format!("edited.{}", format.extension()));
            export_map(&cloud, &exported, format, 2, |_, point| translate(point)).unwrap();
            check_bounds(&exported, 2);

            let layer = open(&exported, 2).unwrap();
            let merged = dir.path().join(format!("merged.{}", format.extension()));
            merge_las_map_count(
                &[&layer, &layer],
                &merged,
                format,
                Some(4),
                &mut |index, _, point| {
                    if index == 0 {
                        Some(point)
                    } else {
                        translate(point)
                    }
                },
                &mut |_, _, _| Ok(()),
            )
            .unwrap();
            check_bounds(&merged, 4);
        }
    }

    #[test]
    fn las_export_does_not_publish_unrepresentable_coordinates() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("survey.xyz");
        fs::write(&source, "0 0 0\n1 1 1\n").unwrap();
        let cloud = open(&source, 1).unwrap();
        let destination = dir.path().join("invalid.las");
        let result = export_map(
            &cloud,
            &destination,
            ExportFormat::Las,
            2,
            |_, mut point| {
                point.xyz[0] += 1e12;
                Some(point)
            },
        );
        assert!(result.is_err());
        assert!(!destination.exists());
    }

    #[test]
    fn rewriting_preserves_every_encoded_las_scan_angle() {
        use las::raw::point::ScanAngle;
        for scaled in i16::MIN..=i16::MAX {
            let degrees = f32::from(ScanAngle::Scaled(scaled));
            let written = ScanAngle::from(las_scan_angle_for_write(degrees));
            assert_eq!(i16::from(written), scaled);
        }
        for rank in i8::MIN..=i8::MAX {
            let degrees = f32::from(ScanAngle::Rank(rank));
            let written = ScanAngle::from(las_scan_angle_for_write(degrees));
            assert_eq!(i8::from(written), rank);
        }
    }

    #[test]
    fn full_las_laz_conversion_keeps_signed_scan_angles() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.las");
        let mut builder = las::Builder::from((1, 4));
        builder.point_format = las::point::Format::new(6).unwrap();
        let mut writer = las::Writer::from_path(&source, builder.into_header().unwrap()).unwrap();
        for sign in [1.0, -1.0] {
            writer
                .write_point(las::Point {
                    x: sign,
                    scan_angle: (sign * 12.097) as f32,
                    gps_time: Some(0.0),
                    ..Default::default()
                })
                .unwrap();
        }
        writer.close().unwrap();
        let mut input = source;
        for format in [ExportFormat::Laz, ExportFormat::Las] {
            let destination = dir.path().join(format!("converted.{}", format.extension()));
            let cloud = crate::open_las_header(&input).unwrap();
            export_full(&cloud, &destination, format).unwrap();
            let mut reader = las::Reader::from_path(&destination).unwrap();
            let angles: Vec<_> = reader.points().map(|p| p.unwrap().scan_angle).collect();
            let expected = f32::from(las::raw::point::ScanAngle::Scaled(2016));
            assert_eq!(angles, [expected, -expected]);
            input = destination;
        }
    }

    #[test]
    fn affine_export_transforms_full_source() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.xyz");
        fs::write(&source, "1 2 3\n3 4 5\n").unwrap();
        let cloud = open(&source, 1).unwrap();
        let destination = dir.path().join("moved.ply");
        export_affine(
            &cloud,
            &destination,
            ExportFormat::PlyBinary,
            [10.0, 0.0, -2.0],
            2.0,
        )
        .unwrap();
        let transformed = open(destination, 2).unwrap();
        assert_eq!(transformed.total_points, 2);
        assert_eq!(transformed.bounds.min, [10.0, 1.0, 0.0]);
        assert_eq!(transformed.bounds.max, [14.0, 5.0, 4.0]);
        let filtered = dir.path().join("moved-edited.ply");
        export_affine_where(
            &cloud,
            &filtered,
            ExportFormat::PlyBinary,
            [10.0, 0.0, -2.0],
            2.0,
            1,
            |ordinal, _| ordinal == 1,
        )
        .unwrap();
        let edited = open(filtered, 2).unwrap();
        assert_eq!(edited.total_points, 1);
        assert_eq!(edited.points[0].xyz, [14.0, 5.0, 4.0]);
    }

    #[test]
    fn per_axis_scale_streams_and_filters_full_source() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.xyz");
        fs::write(&source, "1 2 3\n3 4 5\n").unwrap();
        let cloud = open(&source, 1).unwrap();
        let all_path = dir.path().join("scaled.ply");
        export_affine_axes(
            &cloud,
            &all_path,
            ExportFormat::PlyBinary,
            [10.0, 0.0, -2.0],
            [2.0, -1.0, 0.5],
        )
        .unwrap();
        let all = open(&all_path, 2).unwrap();
        assert_eq!(all.total_points, 2);
        assert_eq!(all.bounds.min, [10.0, 2.0, 1.5]);
        assert_eq!(all.bounds.max, [14.0, 4.0, 2.5]);

        let edited_path = dir.path().join("scaled-edited.ply");
        export_affine_axes_where(
            &cloud,
            &edited_path,
            ExportFormat::PlyBinary,
            [10.0, 0.0, -2.0],
            [2.0, -1.0, 0.5],
            1,
            |ordinal, _| ordinal == 1,
        )
        .unwrap();
        let edited = open(edited_path, 2).unwrap();
        assert_eq!(edited.total_points, 1);
        assert_eq!(edited.points[0].xyz, [14.0, 2.0, 2.5]);

        let invalid_path = dir.path().join("invalid.ply");
        assert!(export_affine_axes(
            &cloud,
            &invalid_path,
            ExportFormat::PlyBinary,
            [0.0; 3],
            [1.0, f64::NAN, 1.0],
        )
        .is_err());
        assert!(!invalid_path.exists());
    }

    #[test]
    fn thin_percent_uses_exact_remaining_count_from_full_source() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.xyz");
        fs::write(
            &source,
            (0..10).map(|x| format!("{x} 0 0\n")).collect::<String>(),
        )
        .unwrap();
        let cloud = open(&source, 1).unwrap();

        let output = dir.path().join("thinned.ply");
        let count =
            export_thin_percent_where(&cloud, &output, ExportFormat::PlyBinary, 10, 30, |_, _| {
                true
            })
            .unwrap();
        let thinned = open(&output, 10).unwrap();
        assert_eq!(count, 3);
        assert_eq!(thinned.total_points, 3);
        assert_eq!(
            thinned.points.iter().map(|p| p.xyz[0]).collect::<Vec<_>>(),
            [3.0, 6.0, 9.0]
        );

        let edited_output = dir.path().join("thinned-edited.ply");
        let count = export_thin_percent_where(
            &cloud,
            &edited_output,
            ExportFormat::PlyBinary,
            5,
            40,
            |ordinal, _| ordinal % 2 == 1,
        )
        .unwrap();
        let edited = open(edited_output, 10).unwrap();
        assert_eq!(count, 2);
        assert_eq!(
            edited.points.iter().map(|p| p.xyz[0]).collect::<Vec<_>>(),
            [5.0, 9.0]
        );

        let invalid_output = dir.path().join("invalid.ply");
        assert!(export_thin_percent_where(
            &cloud,
            &invalid_output,
            ExportFormat::PlyBinary,
            10,
            0,
            |_, _| true,
        )
        .is_err());
        assert!(!invalid_output.exists());
    }

    #[test]
    fn refuses_changed_source_without_creating_output() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.xyz");
        let destination = dir.path().join("output.ply");
        fs::write(&source, "1 2 3\n").unwrap();
        let cloud = open(&source, 10).unwrap();
        fs::write(&source, "1 2 3\n4 5 6\n").unwrap();
        assert!(export_full(&cloud, &destination, ExportFormat::PlyBinary).is_err());
        assert!(!destination.exists());
    }

    #[test]
    fn exports_exact_subset_with_matching_header() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.xyz");
        fs::write(&source, "1 2 3\n4 5 6\n7 8 9\n").unwrap();
        let cloud = open(&source, 1).unwrap();
        let destination = dir.path().join("selected.ply");
        export_where(
            &cloud,
            &destination,
            ExportFormat::PlyBinary,
            2,
            |ordinal, _| ordinal != 1,
        )
        .unwrap();
        let selected = open(&destination, 10).unwrap();
        assert_eq!(selected.total_points, 2);
        assert_eq!(selected.bounds.min, [1.0, 2.0, 3.0]);
        assert_eq!(selected.bounds.max, [7.0, 8.0, 9.0]);
    }

    #[test]
    fn section_export_reads_full_source_and_writes_exact_header() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("section.xyz");
        fs::write(&source, "1 2 3\n4 5 6\n7 8 9\n10 11 12\n").unwrap();
        let cloud = open(&source, 1).unwrap();
        let section = Bounds {
            min: [4.0, 5.0, 6.0],
            max: [7.0, 8.0, 9.0],
        };
        for format in ExportFormat::ALL {
            let destination = dir
                .path()
                .join(format!("section-{format:?}.{}", format.extension()));
            assert_eq!(
                export_section(&cloud, &destination, format, section).unwrap(),
                2
            );
            let exported = open(destination, 10).unwrap();
            assert_eq!(exported.total_points, 2);
            assert_eq!(exported.bounds, section);
        }
        let edited = dir.path().join("section-edited.ply");
        assert_eq!(
            export_section_where(
                &cloud,
                &edited,
                ExportFormat::PlyBinary,
                section,
                |ordinal, _| ordinal != 1,
            )
            .unwrap(),
            1
        );
        let reopened = open(edited, 10).unwrap();
        assert_eq!(reopened.total_points, 1);
        assert_eq!(reopened.points[0].xyz, [7.0, 8.0, 9.0]);
    }

    #[test]
    fn section_export_rejects_invalid_bounds_without_output() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("section.xyz");
        let destination = dir.path().join("section.pts");
        fs::write(&source, "1 2 3\n").unwrap();
        let cloud = open(&source, 1).unwrap();
        assert!(export_section(
            &cloud,
            &destination,
            ExportFormat::Pts,
            Bounds {
                min: [2.0, 0.0, 0.0],
                max: [1.0, 9.0, 9.0],
            }
        )
        .is_err());
        assert!(!destination.exists());
        // A turn that is not a number is no box either.
        assert!(export_section(
            &cloud,
            &destination,
            ExportFormat::Pts,
            OrientedBox::new(
                Bounds {
                    min: [0.0; 3],
                    max: [9.0; 3],
                },
                f64::NAN
            )
        )
        .is_err());
        assert!(!destination.exists());
    }

    #[test]
    fn section_export_of_a_turned_box_keeps_the_points_inside_the_turned_box() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("turned.xyz");
        // A wall along a line at 30 degrees through (10, 20), points every
        // 0.5 m from -3 to 3 m along it, at 0.1 m to either side of it and
        // at 1.0 m to one side of it.
        let (sin, cos) = 30f64.to_radians().sin_cos();
        let mut lines = String::new();
        let mut inside = 0;
        for step in -6..=6 {
            let along = f64::from(step) * 0.5;
            for off in [-0.1, 0.1, 1.0] {
                let x = 10.0 + cos * along - sin * off;
                let y = 20.0 + sin * along + cos * off;
                lines.push_str(&format!("{x} {y} 1.5\n"));
                // The box is 4.2 m long and 0.4 m wide along the wall.
                if along.abs() <= 2.0 && off.abs() <= 0.2 {
                    inside += 1;
                }
            }
        }
        fs::write(&source, lines).unwrap();
        let cloud = open(&source, 1).unwrap();
        let section = OrientedBox::new(
            Bounds {
                min: [7.9, 19.8, 1.0],
                max: [12.1, 20.2, 2.0],
            },
            30.0,
        );
        let destination = dir.path().join("turned.ply");
        let count = export_section(&cloud, &destination, ExportFormat::PlyBinary, section).unwrap();
        assert_eq!(count, inside);
        assert_eq!(inside, 18);
        let exported = open(&destination, 100).unwrap();
        assert!(exported
            .points
            .iter()
            .all(|point| section.contains(point.xyz)));
        // The same limits without the turn hold other points.
        let plain = export_section(
            &cloud,
            dir.path().join("plain.ply"),
            ExportFormat::PlyBinary,
            section.bounds,
        )
        .unwrap();
        assert_ne!(plain, count);
    }
}
