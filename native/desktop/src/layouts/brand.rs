//! The two sheet frames use the primary colour of the shared company style.
use std::path::Path;

use super::plot::INK;

#[derive(Clone, Debug)]
pub(crate) struct SheetBrand {
    pub name: String,
    pub frame: [u8; 3],
}

impl From<openaec_huisstijl::Installed> for SheetBrand {
    fn from(style: openaec_huisstijl::Installed) -> Self {
        let summary = style.summary;
        let frame = summary
            .color("primary")
            .and_then(|hex| hex.strip_prefix('#'))
            .filter(|hex| hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .map(|rgb| {
                let [_, r, g, b] = rgb.to_be_bytes();
                [r, g, b]
            })
            .unwrap_or(INK);
        Self {
            name: summary.brand,
            frame,
        }
    }
}

pub(super) fn load(root: &Path) -> Option<SheetBrand> {
    openaec_huisstijl::active(root).map(Into::into)
}

pub(super) fn select(root: &Path, folder: Option<&Path>) -> Result<Option<SheetBrand>, String> {
    match folder {
        Some(dir) => openaec_huisstijl::open_folder(root, dir).map(|style| Some(style.into())),
        None => openaec_huisstijl::clear_active(root).map(|()| None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_shared_choice_previously_installed_from_a_cloud_environment() {
        let root = tempfile::tempdir().unwrap();
        let source = openaec_huisstijl::Source::new("example.invalid", "");
        let data = json!({
            "schema": "huisstijl/1",
            "handelsnaam": {"naam": "Survey"},
            "merk": {"naam": "Survey Field"},
            "kleuren": {"primary": {"hex": "#123ABC"}}
        });
        let installed = openaec_huisstijl::install(&source, &data, root.path()).unwrap();
        openaec_huisstijl::set_active(root.path(), &installed).unwrap();
        let brand = load(root.path()).unwrap();
        assert_eq!(brand.name, "Survey Field");
        assert_eq!(brand.frame, [18, 58, 188]);
    }
}
