use anyhow::{Context, Result, bail, ensure};
use crosshair_core::{AssetKind, MAX_ASSET_BYTES};
use crosshair_renderer::{AssetData, Raster, decode_background};
use std::{io::Read, path::Path};

pub fn load(name: &str, path: Option<&Path>) -> Result<Raster> {
    let builtin: &[u8] = match name {
        "Mirage" => include_bytes!("../../../../assets/scenes/mirage.jpg"),
        "Inferno" => include_bytes!("../../../../assets/scenes/inferno.jpg"),
        "Ancient" => include_bytes!("../../../../assets/scenes/ancient.jpg"),
        "Anubis" => include_bytes!("../../../../assets/scenes/anubis.jpg"),
        "Screenshot" => {
            let path = path.context("Choose a screenshot.")?;
            let mut bytes = Vec::new();
            std::fs::File::open(path)
                .context("Cannot open the screenshot.")?
                .take(MAX_ASSET_BYTES + 1)
                .read_to_end(&mut bytes)?;
            ensure!(
                bytes.len() as u64 <= MAX_ASSET_BYTES,
                "Choose a screenshot up to 8 MiB."
            );
            let kind = if bytes.starts_with(b"\x89PNG") {
                AssetKind::Png
            } else {
                AssetKind::Jpeg
            };
            return decode_background(AssetData {
                kind,
                bytes: bytes.into(),
            })
            .context("Choose a valid PNG or JPEG screenshot up to 16 megapixels.");
        }
        _ => bail!("Unknown background."),
    };
    decode_background(AssetData {
        kind: AssetKind::Jpeg,
        bytes: builtin.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scenes_and_local_screenshots_use_the_bounded_decoder() {
        // Preserve the wider framing at the default Designer aspect ratio.
        for (name, dimensions) in [
            ("Mirage", (990, 748)),
            ("Inferno", (628, 474)),
            ("Ancient", (834, 631)),
            ("Anubis", (849, 642)),
        ] {
            let scene = load(name, None).unwrap();
            assert_eq!((scene.width, scene.height), dimensions, "{name}");
        }
        assert!(load("Unknown", None).is_err());
        let pixel = Raster {
            width: 1,
            height: 1,
            origin: [0, 0],
            pixels: vec![42, 123, 241, 255],
        };
        let file = tempfile::NamedTempFile::new().unwrap();
        assert!(load("Screenshot", Some(file.path())).is_err());
        std::fs::write(file.path(), pixel.to_png().unwrap()).unwrap();
        assert_eq!(
            load("Screenshot", Some(file.path())).unwrap().pixels,
            pixel.pixels
        );
        file.as_file().set_len(MAX_ASSET_BYTES + 1).unwrap();
        assert!(load("Screenshot", Some(file.path())).is_err());
        std::fs::write(
            file.path(),
            include_bytes!("../../../../assets/scenes/inferno.jpg"),
        )
        .unwrap();
        assert!(load("Screenshot", Some(file.path())).is_ok());
    }
}
