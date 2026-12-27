//! The photo texture of the mesh that was made of a scan, in a file of its
//! own beside the project: where each triangle lies on the pages, what the
//! export reported and the pixels the window shows. The pixels are packed;
//! everything else is written as it is.

use std::io::{self, Read, Write};
use std::sync::Arc;

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use pointcloud_core::{AtlasReport, MeshGeometry, PhotoTextureCoverage};

use crate::mesh_texture_preview::{AtlasPixels, BakedTexture};

const MARK: &[u8; 8] = b"OPSTEX01";
const MIRRORED: u8 = 1;
const COVERAGE: u8 = 2;
/// The most a file may say it holds of pages, and the widest page.
const MAX_PAGES: u32 = 512;
const MAX_SIDE: u32 = 4096;

/// The bytes of the pixels of pages of this size.
fn pixel_bytes(side: u32, layers: u32) -> usize {
    side as usize * side as usize * 2 * layers as usize * 4
}

/// Write `texture` as the file holds it.
pub fn write(texture: &BakedTexture, to: &mut impl Write) -> io::Result<()> {
    let report = texture.report;
    to.write_all(MARK)?;
    let flags = if texture.mirrored { MIRRORED } else { 0 }
        | if texture.coverage.is_some() {
            COVERAGE
        } else {
            0
        };
    to.write_all(&[flags])?;
    to.write_all(&(report.triangles as u64).to_le_bytes())?;
    to.write_all(&report.pages.to_le_bytes())?;
    to.write_all(&(report.resolution_limited as u64).to_le_bytes())?;
    to.write_all(&report.texel_size.to_le_bytes())?;
    to.write_all(&report.max_resolution.to_le_bytes())?;
    if let Some(coverage) = &texture.coverage {
        for value in [
            coverage.photograph_texels,
            coverage.point_colour_texels,
            coverage.unobserved_texels,
            coverage.measured_point_texels,
            coverage.vertex_colour_texels,
            coverage.sampled_points as u64,
            u64::from(coverage.point_sampling_limited),
            coverage.photos_failed as u64,
            coverage.photos_used.len() as u64,
        ] {
            to.write_all(&value.to_le_bytes())?;
        }
        for photo in &coverage.photos_used {
            to.write_all(&(*photo as u64).to_le_bytes())?;
        }
    }
    to.write_all(&(texture.charts.len() as u64).to_le_bytes())?;
    for value in texture.charts.iter().flatten() {
        to.write_all(&value.to_le_bytes())?;
    }
    to.write_all(&texture.pixels.side.to_le_bytes())?;
    to.write_all(&texture.pixels.layers.to_le_bytes())?;
    let mut packed = ZlibEncoder::new(to, Compression::fast());
    packed.write_all(&texture.pixels.rgba)?;
    packed.finish()?;
    Ok(())
}

/// What is left of a file while it is read.
struct Rest<'a>(&'a [u8]);

impl Rest<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let (head, rest) = self
            .0
            .split_first_chunk::<N>()
            .ok_or("the file ends too soon")?;
        self.0 = rest;
        Ok(*head)
    }

    fn u32(&mut self) -> Result<u32, String> {
        self.take().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Result<u64, String> {
        self.take().map(u64::from_le_bytes)
    }

    fn count(&mut self) -> Result<usize, String> {
        usize::try_from(self.u64()?).map_err(|_| "a count is too large".into())
    }
}

/// The texture in a file, on `mesh`.
pub fn read(bytes: &[u8], mesh: Arc<MeshGeometry>) -> Result<BakedTexture, String> {
    let mut rest = Rest(bytes);
    if &rest.take::<8>()? != MARK {
        return Err("it is not a texture of this application".into());
    }
    let [flags] = rest.take::<1>()?;
    let report = AtlasReport {
        triangles: rest.count()?,
        pages: rest.u32()?,
        resolution_limited: rest.count()?,
        texel_size: f64::from_le_bytes(rest.take()?),
        max_resolution: rest.u32()?,
    };
    if !(1..=MAX_PAGES).contains(&report.pages)
        || !(256..=MAX_SIDE).contains(&report.max_resolution)
        || !report.texel_size.is_finite()
    {
        return Err("the pages have a size that cannot be".into());
    }
    let coverage = if flags & COVERAGE != 0 {
        let mut coverage = PhotoTextureCoverage {
            photograph_texels: rest.u64()?,
            point_colour_texels: rest.u64()?,
            unobserved_texels: rest.u64()?,
            measured_point_texels: rest.u64()?,
            vertex_colour_texels: rest.u64()?,
            sampled_points: rest.count()?,
            point_sampling_limited: rest.u64()? != 0,
            photos_failed: rest.count()?,
            photos_used: Vec::new(),
        };
        let used = rest.count()?;
        if used > rest.0.len() / 8 {
            return Err("the file ends too soon".into());
        }
        for _ in 0..used {
            coverage.photos_used.push(rest.count()?);
        }
        Some(coverage)
    } else {
        None
    };
    let count = rest.count()?;
    if count != mesh.triangles.len() || count > rest.0.len() / 16 {
        return Err("it is for a mesh with another number of triangles".into());
    }
    let mut charts = Vec::with_capacity(count);
    for _ in 0..count {
        let chart = [rest.u32()?, rest.u32()?, rest.u32()?, rest.u32()?];
        let [page, x, y, side] = chart;
        let fits = |start: u32| {
            start
                .checked_add(side.saturating_add(2))
                .is_some_and(|end| end <= report.max_resolution)
        };
        if page >= report.pages || side < 2 || !fits(x) || !fits(y) {
            return Err("a triangle lies outside the pages".into());
        }
        charts.push(chart);
    }
    let (side, layers) = (rest.u32()?, rest.u32()?);
    if !(1..=report.max_resolution).contains(&side) || layers != report.pages.div_ceil(2) {
        return Err("the pixels have a size that cannot be".into());
    }
    let size = pixel_bytes(side, layers);
    let mut rgba = Vec::new();
    ZlibDecoder::new(rest.0)
        .take(size as u64 + 1)
        .read_to_end(&mut rgba)
        .map_err(|error| error.to_string())?;
    if rgba.len() != size {
        return Err("it has another number of pixels than it says".into());
    }
    Ok(BakedTexture {
        mesh,
        charts,
        report,
        pixels: AtlasPixels { side, layers, rgba },
        coverage,
        mirrored: flags & MIRRORED != 0,
    })
}

/// The same texture with pages no wider than `most`, for a graphics device
/// that takes no wider ones: every second pixel, as often as needed.
pub fn fitted(texture: &BakedTexture, most: u32) -> BakedTexture {
    let layers = texture.pixels.layers;
    let (mut side, mut rgba) = (texture.pixels.side, texture.pixels.rgba.clone());
    while side > most.max(1) && side % 2 == 0 {
        let width = side as usize * 2;
        let rows = side as usize * layers as usize;
        let mut smaller = Vec::with_capacity(pixel_bytes(side / 2, layers));
        for row in (0..rows).step_by(2) {
            for column in (0..width).step_by(2) {
                let at = (row * width + column) * 4;
                smaller.extend_from_slice(&rgba[at..at + 4]);
            }
        }
        (side, rgba) = (side / 2, smaller);
    }
    BakedTexture {
        mesh: Arc::clone(&texture.mesh),
        charts: texture.charts.clone(),
        report: texture.report,
        pixels: AtlasPixels { side, layers, rgba },
        coverage: texture.coverage.clone(),
        mirrored: texture.mirrored,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A texture of three pages on `mesh`, with pixels that differ.
    pub(crate) fn sample(mesh: Arc<MeshGeometry>) -> BakedTexture {
        let (side, layers) = (256, 2);
        BakedTexture {
            charts: vec![[2, 4, 8, 16]; mesh.triangles.len()],
            report: AtlasReport {
                triangles: mesh.triangles.len(),
                pages: 3,
                resolution_limited: 1,
                texel_size: 0.1 + 0.2,
                max_resolution: 512,
            },
            pixels: AtlasPixels {
                side,
                layers,
                rgba: (0..pixel_bytes(side, layers))
                    .map(|at| (at % 251) as u8)
                    .collect(),
            },
            coverage: Some(PhotoTextureCoverage {
                photograph_texels: 7,
                point_colour_texels: 6,
                unobserved_texels: 5,
                measured_point_texels: 4,
                vertex_colour_texels: 3,
                sampled_points: 2,
                point_sampling_limited: true,
                photos_used: vec![0, 4],
                photos_failed: 1,
            }),
            mirrored: true,
            mesh,
        }
    }

    /// Whether two textures are the same but for the mesh they lie on.
    pub(crate) fn same(one: &BakedTexture, other: &BakedTexture) -> bool {
        one.charts == other.charts
            && one.report == other.report
            && one.mirrored == other.mirrored
            && (one.pixels.side, one.pixels.layers) == (other.pixels.side, other.pixels.layers)
            && one.pixels.rgba == other.pixels.rgba
            && format!("{:?}", one.coverage) == format!("{:?}", other.coverage)
    }

    fn mesh() -> Arc<MeshGeometry> {
        Arc::new(MeshGeometry {
            vertices: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            triangles: vec![[0, 1, 2]],
            colors: None,
            normals: None,
        })
    }

    #[test]
    fn a_texture_comes_back_from_its_file() {
        let texture = sample(mesh());
        let mut bytes = Vec::new();
        write(&texture, &mut bytes).unwrap();
        assert!(bytes.len() < texture.pixels.rgba.len());
        let back = read(&bytes, mesh()).unwrap();
        assert!(same(&back, &texture));
        // Without the figures of the photos.
        let mut plain = sample(mesh());
        plain.coverage = None;
        plain.mirrored = false;
        let mut written = Vec::new();
        write(&plain, &mut written).unwrap();
        assert!(same(&read(&written, mesh()).unwrap(), &plain));

        // A file that is cut short, or for another mesh, is refused.
        for end in [0, 7, 40, 150, bytes.len() - 1] {
            assert!(read(&bytes[..end], mesh()).is_err(), "{end}");
        }
        let two = Arc::new(MeshGeometry {
            vertices: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            triangles: vec![[0, 1, 2]; 2],
            colors: None,
            normals: None,
        });
        assert!(read(&bytes, two).unwrap_err().contains("another number"));

        // Narrower pages for a device that takes no wider ones.
        let narrow = fitted(&back, 100);
        assert_eq!((narrow.pixels.side, narrow.pixels.layers), (64, 2));
        assert_eq!(narrow.pixels.rgba.len(), pixel_bytes(64, 2));
        assert_eq!(narrow.pixels.rgba[..4], texture.pixels.rgba[..4]);
        assert_eq!(narrow.pixels.rgba[4..8], texture.pixels.rgba[16..20]);
    }
}
