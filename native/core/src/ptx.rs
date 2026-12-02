//! Streaming reader for PTX scans, including multiple scan blocks.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use super::{LoadError, Point, ScanPose};

pub fn read(
    path: &Path,
    push: &mut impl FnMut(Point) -> Result<(), LoadError>,
    scan_begin: &mut impl FnMut(Option<ScanPose>),
) -> Result<(), LoadError> {
    let mut input = BufReader::new(File::open(path)?);
    let utf8_bom = "\u{feff}".as_bytes();
    if input.fill_buf()?.starts_with(utf8_bom) {
        input.consume(utf8_bom.len());
    }
    let mut lines = input.lines();
    let mut scan = 0usize;
    while let Some(columns_line) = next_line(&mut lines)? {
        scan += 1;
        let columns = columns_line
            .parse::<usize>()
            .map_err(|_| LoadError::InvalidData(format!("invalid PTX columns in scan {scan}")))?;
        let rows = next_line(&mut lines)?
            .and_then(|value| value.parse::<usize>().ok())
            .ok_or_else(|| LoadError::InvalidData(format!("invalid PTX rows in scan {scan}")))?;
        let count = columns
            .checked_mul(rows)
            .filter(|value| *value > 0)
            .ok_or_else(|| LoadError::InvalidData(format!("invalid PTX size in scan {scan}")))?;
        // Scanner position and local basis are followed by the world transform.
        let scanner_line = next_line(&mut lines)?
            .ok_or_else(|| LoadError::InvalidData("truncated PTX scanner position".into()))?;
        let scanner = parse_values(&scanner_line, 3)?;
        let mut axes = [[0.0f64; 3]; 3];
        for axis in &mut axes {
            let basis_line = next_line(&mut lines)?
                .ok_or_else(|| LoadError::InvalidData("truncated PTX basis".into()))?;
            let values = parse_values(&basis_line, 3)?;
            axis.copy_from_slice(&values[..3]);
        }
        let axes = axes.map(|axis| {
            let norm = axis.iter().map(|value| value * value).sum::<f64>().sqrt();
            (norm.is_finite() && norm > f64::EPSILON).then(|| axis.map(|value| value / norm))
        });
        let axes = axes
            .iter()
            .all(Option::is_some)
            .then(|| axes.map(Option::unwrap));
        let mut transform = [[0.0f64; 4]; 4];
        for (index, row) in transform.iter_mut().enumerate() {
            let line = next_line(&mut lines)?
                .ok_or_else(|| LoadError::InvalidData("truncated PTX transform".into()))?;
            let values = parse_values(&line, 4)?;
            row.copy_from_slice(&values[..4]);
            if !row.iter().all(|value| value.is_finite()) {
                return Err(LoadError::InvalidData(format!(
                    "non-finite PTX transform in scan {scan}, row {}",
                    index + 1
                )));
            }
        }
        // PTX's scanner position is already registered. The reference producer writes a
        // row-vector matrix with translation in the last row; also accept the
        // last-column variant emitted by some other producers.
        let scanner_position = [scanner[0], scanner[1], scanner[2]];
        let row_translation = transform[3][..3].iter().any(|value| value.abs() >= 1e-12);
        let column_translation = (0..3).any(|axis| transform[axis][3].abs() >= 1e-12);
        if (row_translation && column_translation) || (transform[3][3] - 1.0).abs() >= 1e-12 {
            return Err(LoadError::InvalidData(format!(
                "non-affine PTX transform in scan {scan}: expected [0, 0, 0, 1] in the last row or last column"
            )));
        }
        if !preserves_three_dimensions(&transform) {
            return Err(LoadError::InvalidData(format!(
                "singular PTX transform in scan {scan}: the registration collapses a spatial axis"
            )));
        }
        // Every block is reported, also one whose station is unusable, so
        // that its points are not taken for those of the block before it.
        scan_begin(
            scanner_position
                .iter()
                .all(|value| value.is_finite())
                .then(|| ScanPose {
                    label: format!("Scan {scan}"),
                    position: scanner_position,
                    axes,
                }),
        );
        for point in 1..=count {
            let line = next_line(&mut lines)?.ok_or_else(|| {
                LoadError::InvalidData(format!(
                    "truncated PTX point data in scan {scan}: missing point {point} of {count}"
                ))
            })?;
            let values = parse_values(&line, 3)?;
            if matches!(values.len(), 5 | 6) {
                let channels = values.len() - 4;
                return Err(LoadError::InvalidData(format!(
                    "incomplete PTX color in scan {scan}, point {point} of {count}: found {channels} of 3 RGB values"
                )));
            }
            if values[0] == 0.0 && values[1] == 0.0 && values[2] == 0.0 {
                continue;
            }
            let xyz = std::array::from_fn(|axis| {
                if column_translation {
                    transform[axis][0] * values[0]
                        + transform[axis][1] * values[1]
                        + transform[axis][2] * values[2]
                        + transform[axis][3]
                } else {
                    transform[0][axis] * values[0]
                        + transform[1][axis] * values[1]
                        + transform[2][axis] * values[2]
                        + transform[3][axis]
                }
            });
            let intensity = values.get(3).map(|value| {
                let normalized = if *value < 0.0 {
                    (*value + 2048.0) / 4095.0
                } else if *value <= 1.0 {
                    *value
                } else {
                    *value / 255.0
                };
                (normalized.clamp(0.0, 1.0) * 65535.0).round() as u16
            });
            let rgb = if values.len() >= 7 {
                Some(std::array::from_fn(|axis| {
                    values[axis + 4].clamp(0.0, 255.0) as u8
                }))
            } else {
                None
            };
            push(Point {
                xyz,
                rgb,
                intensity,
                classification: None,
            })?;
        }
    }
    if scan == 0 {
        return Err(LoadError::InvalidData("PTX file has no scans".into()));
    }
    Ok(())
}

/// Test the directions independently of their units. Scaling each row first
/// avoids overflow and underflow for large or small registration coefficients.
fn preserves_three_dimensions(transform: &[[f64; 4]; 4]) -> bool {
    let mut directions = [[0.0; 3]; 3];
    for (axis, row) in directions.iter_mut().zip(transform) {
        let scale = row[..3].iter().fold(0.0_f64, |max, x| max.max(x.abs()));
        if scale == 0.0 {
            return false;
        }
        *axis = std::array::from_fn(|i| row[i] / scale);
    }
    // Each component is at most one in magnitude. Coplanar directions can
    // leave a few rounding errors in their scalar triple product.
    let [a, b, c] = directions;
    crate::local_fit::dot(a, crate::local_fit::cross(b, c)).abs() > 8.0 * f64::EPSILON
}

fn next_line(
    lines: &mut impl Iterator<Item = std::io::Result<String>>,
) -> Result<Option<String>, LoadError> {
    for line in lines {
        let line = line?;
        let line = line.trim();
        if !line.is_empty() {
            return Ok(Some(line.to_owned()));
        }
    }
    Ok(None)
}

fn parse_values(line: &str, minimum: usize) -> Result<Vec<f64>, LoadError> {
    let values: Vec<f64> = line
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()
        .map_err(|_| LoadError::InvalidData("invalid PTX number".into()))?;
    if values.len() < minimum {
        return Err(LoadError::InvalidData("PTX line has too few values".into()));
    }
    Ok(values)
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::ScanRange;

    /// Three scan blocks: three points seen from (10, 20, 30) after a row
    /// that holds no point, two points of a block whose station is not a
    /// position, and one point seen from (40, 50, 60).
    pub(crate) const THREE_BLOCKS: &str = concat!(
        "2\n2\n10 20 30\n1 0 0\n0 1 0\n0 0 1\n",
        "1 0 0 0\n0 1 0 0\n0 0 1 0\n10 20 30 1\n",
        "0 0 0 0\n1 0 0 0.5\n2 0 0 0.5\n3 0 0 0.5\n",
        "1\n2\nnan nan nan\n1 0 0\n0 1 0\n0 0 1\n",
        "1 0 0 0\n0 1 0 0\n0 0 1 0\n20 20 30 1\n",
        "1 0 0 0.5\n2 0 0 0.5\n",
        "1\n1\n40 50 60\n1 0 0\n0 1 0\n0 0 1\n",
        "1 0 0 0\n0 1 0 0\n0 0 1 0\n40 50 60 1\n",
        "1 0 0 0.5\n",
    );

    /// The ranges a full pass over `THREE_BLOCKS` records.
    pub(crate) fn three_block_ranges() -> Vec<ScanRange> {
        [(0, Some(0)), (3, None), (5, Some(1))]
            .map(|(first_ordinal, station)| ScanRange {
                first_ordinal,
                station,
            })
            .to_vec()
    }

    #[test]
    fn utf8_signature_before_the_first_scan_preserves_points_and_stations() {
        let directory = tempfile::tempdir().unwrap();
        let plain = directory.path().join("plain.ptx");
        let encoded = directory.path().join("utf8.ptx");
        std::fs::write(&plain, THREE_BLOCKS).unwrap();
        let crlf = THREE_BLOCKS.replace('\n', "\r\n");
        std::fs::write(&encoded, format!("\u{feff}{crlf}")).unwrap();

        let expected = crate::open(&plain, 100).unwrap();
        let actual = crate::open(&encoded, 100).unwrap();
        let fields = |p: &crate::Point| (p.xyz, p.intensity, p.rgb, p.classification);
        assert!(actual
            .points
            .iter()
            .map(fields)
            .eq(expected.points.iter().map(fields)));
        assert_eq!(actual.scan_poses, expected.scan_poses);
        assert_eq!(actual.scan_ranges, expected.scan_ranges);
    }

    #[test]
    fn every_scan_block_begins_a_scan_range() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("three-blocks.ptx");
        std::fs::write(&path, THREE_BLOCKS).unwrap();
        let cloud = super::super::open(&path, 10).unwrap();
        assert_eq!(cloud.total_points, 6);
        assert_eq!(cloud.scan_poses.len(), 2);
        assert_eq!(cloud.scan_ranges, three_block_ranges());
        assert_eq!(cloud.point_ordinals, [0, 1, 2, 3, 4, 5]);
        // Every point lies along X from the origin of its own block.
        for (point, ordinal) in cloud.points.iter().zip(&cloud.point_ordinals) {
            let station = cloud.station_pose(*ordinal).map(|pose| pose.position);
            let expected = match point.xyz[0] {
                x if x < 15.0 => Some([10.0, 20.0, 30.0]),
                x if x < 25.0 => None,
                _ => Some([40.0, 50.0, 60.0]),
            };
            assert_eq!(station, expected, "ordinal {ordinal}");
        }
        assert!(cloud.station_pose(6).is_none());
    }

    #[test]
    fn rejects_non_finite_registration_before_starting_the_affected_scan() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("registration.ptx");
        let header = "1\n1\n0 0 0\n1 0 0\n0 1 0\n0 0 1\n";
        let matrix = "1 0 0 0\n0 1 0 0\n0 0 1 0\n0 0 0 1\n";
        let first = format!("{header}{matrix}1 2 3 0.5\n");
        for (index, replacement) in ["NaN 0 0 0", "0 1 0 inf", "0 0 -inf 0", "0 0 0 NaN"]
            .into_iter()
            .enumerate()
        {
            let mut rows = matrix.lines().collect::<Vec<_>>();
            rows[index] = replacement;
            let second_matrix = rows.join("\n");
            std::fs::write(
                &path,
                format!("{first}{header}{second_matrix}\n4 5 6 0.5\n"),
            )
            .unwrap();

            let mut stations = 0;
            let mut points = Vec::new();
            let error = super::read(
                &path,
                &mut |p| {
                    points.push(p.xyz);
                    Ok(())
                },
                &mut |_| stations += 1,
            )
            .unwrap_err();
            assert!(error.to_string().contains(&format!(
                "non-finite PTX transform in scan 2, row {}",
                index + 1
            )));
            assert_eq!(stations, 1);
            assert_eq!(points, [[1.0, 2.0, 3.0]]);
        }
    }

    #[test]
    fn rejects_non_affine_registration_before_reporting_the_block() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("non-affine.ptx");
        let header = "1\n1\n0 0 0\n1 0 0\n0 1 0\n0 0 1\n";
        let first = format!("{header}1 0 0 0\n0 1 0 0\n0 0 1 0\n10 20 30 1\n1 2 3 .5\n");
        for matrix in [
            "1 0 0 25\n0 1 0 0\n0 0 1 0\n10 20 30 1",
            "1 0 0 0\n0 1 0 0\n0 0 1 0\n10 20 30 0",
            "1 0 0 10\n0 1 0 20\n0 0 1 30\n0 0 0 2",
        ] {
            std::fs::write(&path, format!("{first}{header}{matrix}\n4 5 6 .5\n")).unwrap();
            let mut stations = 0;
            let mut points = Vec::new();
            let error = super::read(
                &path,
                &mut |point| {
                    points.push(point.xyz);
                    Ok(())
                },
                &mut |_| stations += 1,
            )
            .unwrap_err();
            assert!(error
                .to_string()
                .contains("non-affine PTX transform in scan 2"));
            assert_eq!(stations, 1);
            assert_eq!(points, [[11.0, 22.0, 33.0]]);
        }
    }

    #[test]
    fn rejects_collapsed_registrations_before_any_points_of_the_block() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("collapsed.ptx");
        let header = "1\n1\n10 20 30\n1 0 0\n0 1 0\n0 0 1\n";
        let first = format!("{header}1 0 0 0\n0 1 0 0\n0 0 1 0\n10 20 30 1\n1 2 3 .5\n");
        for matrix in [
            "1 0 0 0\n0 1 0 0\n0 0 0 0\n10 20 30 1",
            "1 2 3 10\n2 4 6 20\n0 0 1 30\n0 0 0 1",
            "1 2 3 0\n3 1 2 0\n4 3 5 0\n0 0 0 1",
        ] {
            std::fs::write(&path, format!("{first}{header}{matrix}\n4 5 6 .5\n")).unwrap();
            let mut stations = 0;
            let mut points = Vec::new();
            let error = super::read(
                &path,
                &mut |point| {
                    points.push(point.xyz);
                    Ok(())
                },
                &mut |_| stations += 1,
            )
            .unwrap_err();
            assert!(error
                .to_string()
                .contains("singular PTX transform in scan 2"));
            assert_eq!(stations, 1);
            assert_eq!(points, [[11.0, 22.0, 33.0]]);
        }
    }

    #[test]
    fn keeps_reflections_and_independently_scaled_registration_axes() {
        for scales in [[1e-150; 3], [1e150; 3], [1e-150, 2.0, 1e150]] {
            let [x, y, z] = scales;
            assert!(super::preserves_three_dimensions(&[
                [0.0, -x, 0.0, 0.0],
                [-y, 0.0, 0.0, 0.0],
                [0.0, 0.0, z, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ]));
        }
    }

    #[test]
    fn incomplete_point_colors_identify_the_scan_and_grid_position() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("colors.ptx");
        let header = "1\n2\n0 0 0\n1 0 0\n0 1 0\n0 0 1\n1 0 0 0\n0 1 0 0\n0 0 1 0\n0 0 0 1\n";
        // An empty grid cell still counts towards the scanner's dimensions.
        let prefix = format!("{header}1 1 1\n2 2 2 0.5\n{header}0 0 0 0\n");
        for (row, error) in [
            (
                "3 3 3 0.5 10",
                "incomplete PTX color in scan 2, point 2 of 2: found 1 of 3 RGB values",
            ),
            (
                "3 3 3 0.5 10 20",
                "incomplete PTX color in scan 2, point 2 of 2: found 2 of 3 RGB values",
            ),
            (
                "",
                "truncated PTX point data in scan 2: missing point 2 of 2",
            ),
        ] {
            std::fs::write(&path, format!("{prefix}{row}")).unwrap();
            let err = crate::open(&path, 10).unwrap_err();
            assert!(err.to_string().contains(error), "{err}");
        }
        std::fs::write(&path, format!("{prefix}3 3 3 0.5 10 20 30")).unwrap();
        let cloud = crate::open(&path, 10).unwrap();
        assert_eq!(cloud.total_points, 3);
        assert_eq!(cloud.points[2].rgb, Some([10, 20, 30]));
    }

    #[test]
    fn reads_multiple_transformed_scans() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("multi.ptx");
        let standard = "1\n2\n10 20 30\n0 1 0\n-1 0 0\n0 0 1\n0 1 0 0\n-1 0 0 0\n0 0 1 0\n10 20 30 1\n0 0 0 0\n1 2 3 0.5 10 20 30\n";
        let legacy = "1\n2\n10 20 30\n1 0 0\n0 1 0\n0 0 1\n1 0 0 10\n0 1 0 20\n0 0 1 30\n0 0 0 1\n0 0 0 0\n1 2 3 0.5 10 20 30\n";
        std::fs::write(&path, format!("{standard}{legacy}")).unwrap();
        let cloud = super::super::open(&path, 10).unwrap();
        assert_eq!(cloud.total_points, 2);
        assert_eq!(cloud.points[0].xyz, [8.0, 21.0, 33.0]);
        assert_eq!(cloud.points[1].xyz, [11.0, 22.0, 33.0]);
        assert_eq!(cloud.points[0].rgb, Some([10, 20, 30]));
        assert_eq!(cloud.scan_poses.len(), 2);
        assert_eq!(cloud.scan_poses[0].position, [10.0, 20.0, 30.0]);
        assert_eq!(cloud.scan_poses[1].position, [10.0, 20.0, 30.0]);
        assert_eq!(
            cloud.scan_poses[0].axes,
            Some([[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]])
        );
        assert_eq!(
            cloud.scan_poses[1].axes,
            Some([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
        );
    }
}
