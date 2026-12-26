//! The mesh that was made of a scan, in a file of its own beside the project.
//! The file holds the numbers of the mesh exactly as the window has them, so
//! a mesh that is read back is the mesh that was saved.

use std::io::{self, Write};

use pointcloud_core::MeshGeometry;
use sha2::{Digest, Sha256};

const MARK: &[u8; 8] = b"OPSMESH1";
const COLOURS: u8 = 1;
const NORMALS: u8 = 2;
/// The mark, the two counts and the flags.
const HEAD: usize = 8 + 8 + 8 + 1;

/// Write `mesh` as the file holds it.
pub fn write(mesh: &MeshGeometry, to: &mut impl Write) -> io::Result<()> {
    let colours = mesh
        .colors
        .as_ref()
        .filter(|colours| colours.len() == mesh.vertices.len());
    let normals = mesh
        .normals
        .as_ref()
        .filter(|normals| normals.len() == mesh.vertices.len());
    to.write_all(MARK)?;
    to.write_all(&(mesh.vertices.len() as u64).to_le_bytes())?;
    to.write_all(&(mesh.triangles.len() as u64).to_le_bytes())?;
    let flags =
        if colours.is_some() { COLOURS } else { 0 } | if normals.is_some() { NORMALS } else { 0 };
    to.write_all(&[flags])?;
    for value in mesh.vertices.iter().flatten() {
        to.write_all(&value.to_le_bytes())?;
    }
    for corner in mesh.triangles.iter().flatten() {
        to.write_all(&corner.to_le_bytes())?;
    }
    for colour in colours.into_iter().flatten() {
        to.write_all(colour)?;
    }
    for value in normals.into_iter().flatten().flatten() {
        to.write_all(&value.to_le_bytes())?;
    }
    Ok(())
}

struct Hashing(Sha256);

impl Write for Hashing {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn hex(sum: impl AsRef<[u8]>) -> String {
    sum.as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The SHA-256 of the file of `mesh`, without making the file.
pub fn checksum(mesh: &MeshGeometry) -> String {
    let mut hashing = Hashing(Sha256::new());
    // Hashing does not fail.
    let _ = write(mesh, &mut hashing);
    hex(hashing.0.finalize())
}

/// The SHA-256 of what `write` writes, without keeping it.
pub fn checksum_written(write: impl FnOnce(&mut dyn Write) -> io::Result<()>) -> String {
    let mut hashing = Hashing(Sha256::new());
    // Hashing does not fail.
    let _ = write(&mut hashing);
    hex(hashing.0.finalize())
}

/// The SHA-256 of the bytes of a file.
pub fn checksum_of(bytes: &[u8]) -> String {
    hex(Sha256::digest(bytes))
}

fn take<'a>(bytes: &mut &'a [u8], length: usize) -> Result<&'a [u8], String> {
    if bytes.len() < length {
        return Err("the file is shorter than it says".into());
    }
    let (head, rest) = bytes.split_at(length);
    *bytes = rest;
    Ok(head)
}

/// Read a mesh from the bytes of its file.
pub fn read(bytes: &[u8]) -> Result<MeshGeometry, String> {
    if bytes.len() < HEAD || &bytes[..8] != MARK {
        return Err("it is not a mesh of a project".into());
    }
    let count = |at: usize| -> Result<usize, String> {
        let value = u64::from_le_bytes(bytes[at..at + 8].try_into().expect("eight bytes"));
        usize::try_from(value)
            .ok()
            .filter(|value| *value <= u32::MAX as usize)
            .ok_or_else(|| "the mesh is larger than this version reads".to_string())
    };
    let vertices = count(8)?;
    let triangles = count(16)?;
    let flags = bytes[24];
    if flags & !(COLOURS | NORMALS) != 0 {
        return Err("the file has parts this version does not know".into());
    }
    let mut rest = &bytes[HEAD..];
    let mut mesh = MeshGeometry {
        vertices: Vec::new(),
        triangles: Vec::new(),
        colors: None,
        normals: None,
    };
    let (values, _) = take(&mut rest, vertices * 24)?.as_chunks::<8>();
    let (points, _) = values.as_chunks::<3>();
    mesh.vertices = points
        .iter()
        .map(|point| point.map(f64::from_le_bytes))
        .collect();
    if mesh
        .vertices
        .iter()
        .flatten()
        .any(|value| !value.is_finite())
    {
        return Err("the mesh has a vertex without a place".into());
    }
    let (values, _) = take(&mut rest, triangles * 12)?.as_chunks::<4>();
    let (corners, _) = values.as_chunks::<3>();
    mesh.triangles = corners
        .iter()
        .map(|corner| corner.map(u32::from_le_bytes))
        .collect();
    if mesh
        .triangles
        .iter()
        .flatten()
        .any(|corner| *corner as usize >= vertices)
    {
        return Err("a triangle of the mesh names a vertex that is not there".into());
    }
    if flags & COLOURS != 0 {
        let (colours, _) = take(&mut rest, vertices * 3)?.as_chunks::<3>();
        mesh.colors = Some(colours.to_vec());
    }
    if flags & NORMALS != 0 {
        let (values, _) = take(&mut rest, vertices * 12)?.as_chunks::<4>();
        let (normals, _) = values.as_chunks::<3>();
        mesh.normals = Some(
            normals
                .iter()
                .map(|normal| normal.map(f32::from_le_bytes))
                .collect(),
        );
    }
    if !rest.is_empty() {
        return Err("the file is longer than it says".into());
    }
    Ok(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet() -> MeshGeometry {
        MeshGeometry {
            vertices: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.1],
                [1.0, 1.0, 1.0 / 3.0],
                [0.0, 1.0, -2.5e-7],
            ],
            triangles: vec![[0, 1, 2], [0, 2, 3]],
            colors: Some(vec![[1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12]]),
            normals: Some(vec![[0.0, 0.0, 1.0]; 4]),
        }
    }

    fn same(one: &MeshGeometry, other: &MeshGeometry) -> bool {
        one.vertices == other.vertices
            && one.triangles == other.triangles
            && one.colors == other.colors
            && one.normals == other.normals
    }

    fn bytes(mesh: &MeshGeometry) -> Vec<u8> {
        let mut bytes = Vec::new();
        write(mesh, &mut bytes).unwrap();
        bytes
    }

    #[test]
    fn a_mesh_comes_back_as_it_was_written() {
        let mesh = sheet();
        let file = bytes(&mesh);
        assert!(same(&read(&file).unwrap(), &mesh));
        assert_eq!(checksum(&mesh), checksum_of(&file));

        let bare = MeshGeometry {
            colors: None,
            normals: None,
            ..mesh
        };
        let file = bytes(&bare);
        assert!(same(&read(&file).unwrap(), &bare));
        assert_ne!(checksum(&bare), checksum(&sheet()));
    }

    #[test]
    fn a_damaged_file_is_refused() {
        let file = bytes(&sheet());
        assert!(read(&file[..file.len() - 1]).is_err());
        let mut longer = file.clone();
        longer.push(0);
        assert!(read(&longer).is_err());
        let mut other = file.clone();
        other[0] = b'X';
        assert!(read(&other).is_err());
        // The first corner of the first triangle, past the last vertex.
        let mut wrong = file.clone();
        let corner = HEAD + 4 * 24;
        wrong[corner..corner + 4].copy_from_slice(&4u32.to_le_bytes());
        assert!(read(&wrong).is_err());
        let mut nowhere = file;
        nowhere[HEAD..HEAD + 8].copy_from_slice(&f64::NAN.to_le_bytes());
        assert!(read(&nowhere).is_err());
    }
}
