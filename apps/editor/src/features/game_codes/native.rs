//! CRS1: unpadded base64url of one checksummed zlib stream containing
//! [name, layers] in the v1 JSON schema. Library identity is never shared.
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use crosshair_core::{Id, Layer, Preset, validation};
use flate2::{Compression, Decompress, FlushDecompress, Status, write::ZlibEncoder};
use std::io::Write;

const PREFIX: &str = "CRS1-";
pub const MAX_CODE: usize = 16_384;
const MAX_JSON: usize = 256 * 1024;
const TOO_LARGE: &str =
    "This design is too large for a code. Share it as an editable preset (.json).";
const INVALID: &str = "Incomplete or damaged Crosshair-RS code. Copy the full code again.";

pub fn encode(draft: &Preset) -> Result<String> {
    ensure!(
        draft.layers.iter().all(|l| l.content.asset_id().is_none()),
        "Images need their source files. Share this design as an editable preset (.json)."
    );
    validation::validate_preset(draft, &Default::default())?;
    let mut layers = draft.layers.clone();
    for layer in &mut layers {
        layer.id = Id::nil();
    }
    let json = serde_json::to_vec(&(&draft.name, &layers))?;
    ensure!(json.len() <= MAX_JSON, TOO_LARGE);
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(&json)?;
    let code = format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(encoder.finish()?));
    ensure!(code.len() <= MAX_CODE, TOO_LARGE);
    let mut imported = decode(&code)?;
    for layer in &mut imported.layers {
        layer.id = Id::nil();
    }
    ensure!(
        imported.name == draft.name && imported.layers == layers,
        "Cannot preserve all edits in this code. Share an editable preset (.json)."
    );
    Ok(code)
}

pub(super) fn decode(code: &str) -> Result<Preset> {
    ensure!(
        code.len() <= MAX_CODE,
        "Crosshair-RS code exceeds the import limit."
    );
    let payload = code
        .strip_prefix(PREFIX)
        .context("Unsupported Crosshair-RS code version. Check for an update.")?;
    let bytes = URL_SAFE_NO_PAD.decode(payload).context(INVALID)?;
    // Require the end marker and checksum, and reject partial or concatenated streams.
    let mut decoder = Decompress::new(true);
    let mut json = vec![0; MAX_JSON + 1];
    let status = decoder
        .decompress(&bytes, &mut json, FlushDecompress::Finish)
        .context(INVALID)?;
    ensure!(
        status == Status::StreamEnd
            && decoder.total_in() == bytes.len() as u64
            && decoder.total_out() <= MAX_JSON as u64,
        INVALID
    );
    let (name, mut layers): (String, Vec<Layer>) =
        serde_json::from_slice(&json[..decoder.total_out() as usize]).context(INVALID)?;
    for layer in &mut layers {
        layer.id = Id::new_v4();
    }
    let preset = Preset {
        id: Id::new_v4(),
        name,
        layers,
        revision: 0,
        modified_order: 0,
        favorite: false,
    };
    validation::validate_preset(&preset, &Default::default())?;
    Ok(preset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosshair_core::{Animation, Content, Image};

    // Frozen, independently encoded fixture. Keep reading it across app releases.
    #[test]
    fn reads_original_v1_crosshair() {
        let copy = decode("CRS1-eJyVUctqwzAQ_Jc5qxCb5FBdC_2JEIosr20RWTKrTWgI-vci5YFTeqkOc1h2ZmdGe3w6TgK1v8L10Njc39sf8HhQCGYmaHxwTGkyjqFwdsl1nqCFT6Tgoz1SDz0Yn0hB2IQ0RJ6hr_iG3ihcKiZrCqlR4ChGXAx1bIKdIkPDUhBiZIW4GOvkUndpGMhKKmKdP3GlxJN4F6jMKJjOr67b6IvYFbfNsWJ3OwTd7nZZQSZnj4FSqgfuqjkXchAKUuhyWUpsu4q9cFyIxVE1Y3hO0Fv1cPB1G-xrJ69wUPAURpmgm83L-VZhNEuVeelknaLdvtccTbOrSdp2FeVZSZpMMfw0zmTFhNFT6bOPNdPvru4cWMfWExR6Z2Yqf1CM_ddDzjkfDj_2Sbxw").unwrap();
        assert_eq!(copy.name, "First");
        assert_eq!(copy.layers.len(), 1);
        assert_eq!(copy.layers[0].name, "Crosshair");
        let Content::Crosshair(c) = &copy.layers[0].content else {
            panic!("expected arms")
        };
        assert_eq!((c.length, c.thickness, c.gap), (10.0, 2.0, 4.0));
    }

    #[test]
    fn library_and_animated_drafts_round_trip_without_local_identity() {
        let mut animated = Preset::new("Orbit ✦");
        animated.layers[0].animations.push(Animation::default());
        animated.favorite = true;
        animated.revision = 8;
        animated.modified_order = 19;
        for original in crosshair_core::browse::presets()
            .into_iter()
            .chain([animated])
        {
            let code = encode(&original).unwrap();
            eprintln!("{}: {} characters", original.name, code.len());
            assert!(code.starts_with("CRS1-") && code.len() < 2000);
            let copy = super::super::preset(&format!("  {code}\n")).unwrap();
            assert_ne!(copy.id, original.id);
            assert_ne!(copy.layers[0].id, original.layers[0].id);
            assert!(!copy.favorite && copy.revision == 0 && copy.modified_order == 0);
            assert_eq!(encode(&copy).unwrap(), code);
        }
    }

    #[test]
    fn rejects_damaged_unknown_oversized_and_asset_dependent_codes() {
        let mut draft = Preset::new("Test");
        let code = encode(&draft).unwrap();
        assert!(decode(&code.replace("CRS1-", "CRS2-")).is_err());
        assert!(decode(&code[..code.len() - 4]).is_err());
        assert!(decode(&(code.clone() + "AAAA")).is_err());
        assert!(decode(&"A".repeat(MAX_CODE + 1)).is_err());
        let mut bytes = URL_SAFE_NO_PAD.decode(&code[PREFIX.len()..]).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        assert!(decode(&format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes))).is_err());
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(&vec![b' '; MAX_JSON + 1]).unwrap();
        assert!(
            decode(&format!(
                "{PREFIX}{}",
                URL_SAFE_NO_PAD.encode(encoder.finish().unwrap())
            ))
            .is_err()
        );
        draft.layers[0].content = Content::Image(Image::new(Id::new_v4(), 1.0, 1.0));
        assert!(encode(&draft).unwrap_err().to_string().contains(".json"));
    }
}
