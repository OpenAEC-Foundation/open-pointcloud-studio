//! What a sheet takes from the shared company style: the primary colour for
//! its two frames and the logo for its title block.
use std::path::Path;
use std::sync::Arc;

use super::plot::INK;

/// A larger file is no logo.
const MAX_LOGO_BYTES: u64 = 25 * 1024 * 1024;

/// The logo as a PNG on white, which the paper and the PDF both draw.
#[derive(Clone, Debug)]
pub(crate) struct Logo {
    pub png: Arc<Vec<u8>>,
    pub pixels: [u32; 2],
}

#[derive(Clone, Debug)]
pub(crate) struct SheetBrand {
    pub name: String,
    pub frame: [u8; 3],
    /// None when the style has no logo, or an unreadable image.
    pub logo: Option<Logo>,
}

/// Render the SVG on paper white. The title block is small even on a large
/// sheet, so its longest edge does not need more than 1024 pixels.
fn svg_logo(bytes: &[u8]) -> Option<Logo> {
    use resvg::{tiny_skia, usvg};

    let mut options = usvg::Options {
        font_family: "Inter".into(),
        ..Default::default()
    };
    // The chosen logo is self-contained. Do not fetch images beside it.
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    options
        .fontdb_mut()
        .load_font_data(crate::fonts::FILES[0].to_vec());
    options.fontdb_mut().set_sans_serif_family("Inter");
    let tree = usvg::Tree::from_str(std::str::from_utf8(bytes).ok()?, &options).ok()?;
    if tree.root().children().is_empty() {
        return None;
    }
    let size = tree.size();
    const LONG_EDGE: f32 = 1024.0;
    let scale = LONG_EDGE / size.width().max(size.height());
    if !scale.is_finite() {
        return None;
    }
    let width = (size.width() * scale).round().clamp(1.0, LONG_EDGE) as u32;
    let height = (size.height() * scale).round().clamp(1.0, LONG_EDGE) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
    pixmap.fill(tiny_skia::Color::WHITE);
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Some(Logo {
        png: Arc::new(pixmap.encode_png().ok()?),
        pixels: [width, height],
    })
}

/// Read a logo and lay it on white: a PDF picture has no transparency.
fn logo(path: &Path) -> Option<Logo> {
    if std::fs::metadata(path).ok()?.len() > MAX_LOGO_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
    {
        return svg_logo(&bytes);
    }
    let picture = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let pixels = [picture.width(), picture.height()];
    if pixels[0] == 0 || pixels[1] == 0 {
        return None;
    }
    let mut flat = image::RgbImage::new(pixels[0], pixels[1]);
    for (from, to) in picture.pixels().zip(flat.pixels_mut()) {
        let alpha = u32::from(from[3]);
        for channel in 0..3 {
            let mixed = (u32::from(from[channel]) * alpha + 255 * (255 - alpha) + 127) / 255;
            to[channel] = mixed as u8;
        }
    }
    let mut png = Vec::new();
    image::DynamicImage::ImageRgb8(flat)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(Logo {
        png: Arc::new(png),
        pixels,
    })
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
            logo: summary.logo.as_deref().and_then(logo),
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

    #[test]
    fn a_shared_svg_logo_keeps_its_proportions_and_colours_on_white() {
        let root = tempfile::tempdir().unwrap();
        let company = tempfile::tempdir().unwrap();
        std::fs::write(
            company.path().join("brand.yaml"),
            "brand: { name: Survey }\nlogos: { main: mark.SVG }\n",
        )
        .unwrap();
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 50">
            <rect width="50" height="50" fill="#0055aa"/>
        </svg>"##;
        std::fs::write(company.path().join("mark.SVG"), svg).unwrap();
        let style = select(root.path(), Some(company.path())).unwrap().unwrap();
        let logo = style.logo.unwrap();
        assert_eq!(logo.pixels, [1024, 512]);
        let flat = image::load_from_memory(&logo.png).unwrap().to_rgb8();
        assert_eq!(flat.get_pixel(256, 256).0, [0, 85, 170]);
        assert_eq!(flat.get_pixel(768, 256).0, [255, 255, 255]);
    }

    #[test]
    fn a_folder_of_the_company_gives_its_logo_on_white() {
        let root = tempfile::tempdir().unwrap();
        let company = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(company.path().join("logos")).unwrap();
        // Two pixels wide: one opaque blue, one wholly transparent.
        let mut picture = image::RgbaImage::new(2, 1);
        picture.put_pixel(0, 0, image::Rgba([0, 85, 170, 255]));
        picture.put_pixel(1, 0, image::Rgba([0, 0, 0, 0]));
        picture
            .save(company.path().join("logos").join("main.png"))
            .unwrap();
        std::fs::write(
            company.path().join("brand.yaml"),
            "brand:\n  name: Jansen Bouw\ncolors:\n  primary: \"#0055aa\"\nlogos:\n  main: logos/main.png\n",
        )
        .unwrap();
        let brand = select(root.path(), Some(company.path())).unwrap().unwrap();
        assert_eq!(brand.name, "Jansen Bouw");
        assert_eq!(brand.frame, [0, 85, 170]);
        let logo = brand.logo.expect("the logo of the folder");
        assert_eq!(logo.pixels, [2, 1]);
        let flat = image::load_from_memory(&logo.png).unwrap().to_rgb8();
        assert_eq!(flat.get_pixel(0, 0).0, [0, 85, 170]);
        assert_eq!(flat.get_pixel(1, 0).0, [255, 255, 255]);
        // The choice is kept for the next start, and taken back with the logo.
        assert!(load(root.path()).unwrap().logo.is_some());
        assert!(select(root.path(), None).unwrap().is_none());
        assert!(load(root.path()).is_none());
        // A style whose logo is no picture this application reads has none.
        std::fs::write(company.path().join("logos").join("main.png"), "<svg/>").unwrap();
        let brand = select(root.path(), Some(company.path())).unwrap().unwrap();
        assert!(brand.logo.is_none());
    }
}
