//! Open a bounded part of a remote COPC as a reusable local LAZ layer.
use std::path::{Path, PathBuf};
use std::process::Command;

use iced::widget::{column, text};
use iced::{Element, Task};

use crate::i18n::tr;
use crate::{ui_style, Message, Studio};

#[derive(Default)]
pub(super) struct Form {
    url: String,
    bounds: String,
    busy: bool,
    feedback: String,
}

#[derive(Debug, Clone)]
pub(super) enum Action {
    Url(String),
    Bounds(String),
    Save,
    Finished(Result<Option<PathBuf>, String>),
}

fn request(url: &str, bounds: &str) -> Result<(reqwest::Url, String), String> {
    let url = reqwest::Url::parse(url.trim())
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
        .ok_or_else(|| tr("Enter an HTTP or HTTPS survey URL.").to_owned())?;
    let coordinates: Vec<_> = bounds.split(',').map(|s| s.trim().parse::<f64>()).collect();
    if let [Ok(xmin), Ok(ymin), Ok(xmax), Ok(ymax)] = coordinates.as_slice() {
        if [xmin, ymin, xmax, ymax].iter().all(|v| v.is_finite()) && xmin < xmax && ymin < ymax {
            return Ok((url, format!("([{xmin},{xmax}],[{ymin},{ymax}])")));
        }
    }
    Err(
        tr("Enter xmin,ymin,xmax,ymax in survey coordinates, with each minimum below its maximum.")
            .into(),
    )
}

fn download(url: reqwest::Url, bounds: String, destination: &Path) -> Result<(), String> {
    let name = destination
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if !name.ends_with(".laz") || name.ends_with(".copc.laz") {
        return Err(tr("Use a .laz filename for the local window.").into());
    }
    if destination.exists() {
        return Err(tr("Choose a new filename to keep the existing file.").into());
    }

    // Keep the staging file on the same filesystem and close its handle before PDAL opens it.
    let temporary = tempfile::Builder::new()
        .suffix(".laz")
        .tempfile_in(destination.parent().unwrap_or(Path::new(".")))
        .map_err(|e| e.to_string())?
        .into_temp_path();
    let mut pdal = Command::new("pdal");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        pdal.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = pdal
        .arg("translate")
        .arg(url.as_str())
        .arg(&*temporary)
        .arg("--reader=readers.copc")
        .arg(format!("--readers.copc.bounds={bounds}"))
        .args(["--writers.las.forward=all", "--writers.las.extra_dims=all"])
        .output()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                tr("Install PDAL with the COPC reader and put pdal on PATH.").to_owned()
            } else {
                error.to_string()
            }
        })?;
    if !output.status.success() {
        return Err(format!(
            "PDAL ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    pointcloud_core::open_las_header(&*temporary).map_err(|error| error.to_string())?;
    temporary
        .persist_noclobber(destination)
        .map_err(|e| e.error.to_string())
}

impl Studio {
    pub(super) fn copc_form(&self) -> Element<'_, Message> {
        let form = &self.online_copc;
        let mut save = ui_style::primary_button(tr("Save window and open…"));
        if !form.busy {
            save = save.on_press(Message::OnlineCopc(Action::Save));
        }
        column![
            text(tr("Online COPC survey")).size(18),
            text(tr("Paste the survey URL and choose a rectangle in its coordinate system. Requires PDAL on PATH.")),
            ui_style::text_input("https://…", &form.url).on_input(|s| Message::OnlineCopc(Action::Url(s))),
            ui_style::text_input("xmin,ymin,xmax,ymax", &form.bounds).on_input(|s| Message::OnlineCopc(Action::Bounds(s))),
            text(tr("PDAL can change Extra Bytes field types. To keep the original types, export a section from the local source.")),
            save, text(&form.feedback),
        ].spacing(6).max_width(640).into()
    }

    pub(super) fn update_online_copc(&mut self, action: Action) -> Task<Message> {
        let form = &mut self.online_copc;
        match action {
            Action::Url(value) => form.url = value,
            Action::Bounds(value) => form.bounds = value,
            Action::Save if !form.busy => {
                let (url, bounds) = match request(&form.url, &form.bounds) {
                    Ok(request) => request,
                    Err(error) => {
                        form.feedback = error;
                        return Task::none();
                    }
                };
                form.busy = true;
                form.feedback = tr("Preparing the local COPC window…").into();
                return Task::perform(
                    async move {
                        let Some(file) = crate::managed::file_dialog()
                            .add_filter("LAZ", &["laz"])
                            .set_file_name("survey-window.laz")
                            .save_file()
                            .await
                        else {
                            return Ok(None);
                        };
                        let path = file.path().to_owned();
                        tokio::task::spawn_blocking(move || {
                            download(url, bounds, &path).map(|()| Some(path))
                        })
                        .await
                        .map_err(|error| error.to_string())?
                    },
                    |result| Message::OnlineCopc(Action::Finished(result)),
                );
            }
            Action::Save => {}
            Action::Finished(result) => {
                form.busy = false;
                form.feedback.clear();
                match result {
                    Ok(Some(path)) => {
                        self.file_open = false;
                        return self.open_paths(vec![path]);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        self.status = error.clone();
                        form.feedback = error;
                    }
                }
            }
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_uses_survey_axes_and_inclusive_bounds() {
        let (_, bounds) = request("https://example.org/a.copc.laz", " -2, 30, 7, 42 ").unwrap();
        assert_eq!("([-2,7],[30,42])", bounds);
        for bad in ["0,1,2", "0,0,0,2", "2,2,1,1", "0,0,inf,2", "0,0,2,NaN"] {
            assert!(request("https://example.org/a", bad).is_err());
        }
        assert!(request("file:///tmp/a.laz", "0,0,1,1").is_err());
    }

    #[test]
    #[ignore = "requires PDAL on PATH and network access to the public Autzen survey"]
    fn public_autzen_window_opens_with_its_source_classifications() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("autzen-window.laz");
        let (url, bounds) = request(
            "https://s3.amazonaws.com/hobu-lidar/autzen-classified.copc.laz",
            "637200,851150,637300,851250",
        )
        .unwrap();
        download(url, bounds, &destination).unwrap();

        let cloud = pointcloud_core::open(&destination, 10_000).unwrap();
        assert_eq!(cloud.total_points, 5197);
        let mut classes = std::collections::BTreeMap::new();
        for point in cloud.points {
            assert!((637200.0..=637300.0).contains(&point.xyz[0]));
            assert!((851150.0..=851250.0).contains(&point.xyz[1]));
            *classes.entry(point.classification.unwrap()).or_insert(0) += 1;
        }
        assert_eq!(classes, [(2, 5060), (5, 62), (19, 4), (65, 71)].into());
    }

    #[test]
    fn destination_is_a_new_regular_laz() {
        let dir = tempfile::tempdir().unwrap();
        let (url, bounds) = request("https://example.org/a", "0,0,1,1").unwrap();
        let existing = dir.path().join("keep.laz");
        std::fs::write(&existing, b"original").unwrap();
        for path in [
            existing.clone(),
            dir.path().join("wrong.copc.laz"),
            dir.path().join("wrong.e57"),
        ] {
            assert!(download(url.clone(), bounds.clone(), &path).is_err());
        }
        assert_eq!(std::fs::read(existing).unwrap(), b"original");
    }
}
