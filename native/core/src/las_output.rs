use std::fs::File;
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::sync::{Arc, OnceLock};

use crate::LoadError;

/// las-rs repeats a failed close in Drop and panics if it fails again.
/// Keep the first filesystem error for the export job, while allowing the
/// encoder to finish and release its file and compression buffers.
struct LasFile {
    file: File,
    error: Arc<OnceLock<io::Error>>,
    position: u64,
    length: u64,
}

impl Write for LasFile {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let mut count = data.len();
        if self.error.get().is_none() {
            match self.file.write(data) {
                Ok(0) if !data.is_empty() => {
                    self.error.get_or_init(|| io::ErrorKind::WriteZero.into());
                }
                Ok(n) => count = n,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => return Err(err),
                Err(err) => {
                    self.error.set(err).ok();
                }
            }
        }
        self.position += count as u64;
        self.length = self.length.max(self.position);
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.error.get().is_none() {
            if let Err(err) = self.file.flush() {
                self.error.set(err).ok();
            }
        }
        Ok(())
    }
}

impl Seek for LasFile {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        if self.error.get().is_none() {
            match self.file.seek(from) {
                Ok(position) => {
                    self.position = position;
                    return Ok(position);
                }
                Err(err) => {
                    self.error.set(err).ok();
                }
            }
        }
        // Compression backpatches offsets even after the output is discarded.
        self.position = match from {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.position.checked_add_signed(n),
            SeekFrom::End(n) => self.length.checked_add_signed(n),
        }
        .ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.position)
    }
}

fn check_io(error: &OnceLock<io::Error>) -> io::Result<()> {
    if let Some(err) = error.get() {
        return Err(match err.raw_os_error() {
            Some(code) => io::Error::from_raw_os_error(code),
            None => io::Error::new(err.kind(), err.to_string()),
        });
    }
    Ok(())
}

pub(crate) struct LasOutput {
    writer: las::Writer<BufWriter<LasFile>>,
    error: Arc<OnceLock<io::Error>>,
}

impl LasOutput {
    pub(crate) fn new(file: File, header: las::Header) -> Result<Self, LoadError> {
        let error = Arc::new(OnceLock::new());
        let target = LasFile {
            file,
            error: Arc::clone(&error),
            position: 0,
            length: 0,
        };
        let options = las::WriterOptions::default().with_laz_parallelism(las::LazParallelism::Yes);
        // las-rs writes uncompressed point records one field at a time.
        let writer = las::Writer::with_options(BufWriter::new(target), header, options)?;
        let output = Self { writer, error };
        check_io(&output.error)?;
        Ok(output)
    }

    pub(crate) fn write_points(&mut self, points: &[las::Point]) -> Result<(), LoadError> {
        self.writer.write_points(points)?;
        check_io(&self.error)?;
        Ok(())
    }

    /// Finalize with the extrema a reader gets from the stored records.
    pub(crate) fn finish(mut self) -> Result<(), LoadError> {
        if let Err(error) = self.writer.close() {
            // An encoder/metadata error can still make las-rs panic in Drop.
            std::mem::forget(self.writer);
            return Err(error.into());
        }
        check_io(&self.error)?;
        let empty = self.writer.header().number_of_points() == 0;
        // las-rs rounds the header outwards but records to the nearest grid.
        let bounds = self.writer.header().bounds();
        let grid = *self.writer.header().transforms();
        let stored = |coordinate, transform: las::Transform| -> Result<f64, las::Error> {
            Ok(transform.direct(transform.inverse(coordinate)?))
        };
        let buffer = self.writer.into_inner()?;
        let mut file = buffer
            .into_inner()
            .map_err(|error| error.into_error())?
            .file;
        check_io(&self.error)?;
        if empty {
            return Ok(());
        }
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn buffered_output_reports_write_errors_even_for_an_empty_cloud() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("previous.las");
        std::fs::write(&path, b"prior").unwrap();
        for points in [vec![], vec![las::Point::default()]] {
            let result = LasOutput::new(File::open(&path).unwrap(), las::Header::default())
                .and_then(|mut output| {
                    output.write_points(&points)?;
                    output.finish()
                });
            assert!(matches!(result, Err(LoadError::Io(_))), "{result:?}");
            assert_eq!(std::fs::read(&path).unwrap(), b"prior");
        }
    }

    #[test]
    fn failed_file_accepts_encoder_cleanup_and_keeps_the_first_error() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("previous.las");
        std::fs::write(&path, b"prior").unwrap();
        let error = Arc::new(OnceLock::new());
        let mut output = LasFile {
            file: File::open(&path).unwrap(),
            error: Arc::clone(&error),
            position: 0,
            length: 0,
        };

        // A real error on the read-only handle must reach the export caller.
        output.write_all(b"point data").unwrap();
        let first = check_io(&error).unwrap_err();
        assert_eq!(output.seek(SeekFrom::End(0)).unwrap(), 10);
        output.rewind().unwrap();
        output.write_all(b"header").unwrap();
        assert_eq!(output.stream_position().unwrap(), 6);
        assert_eq!(check_io(&error).unwrap_err().kind(), first.kind());
        assert_eq!(std::fs::read(path).unwrap(), b"prior");
    }
}
