#[cfg(any(unix, test))]
#[path = "../../../apps/editor/src/features/game_codes/mod.rs"]
mod game_codes;

#[cfg(any(unix, test))]
mod job {
    use std::io::{self, Read, Write};

    use crosshair_showcase::{Error, PresetValidator, ShowcaseCard, ShowcaseRenderer};

    fn read_field(input: &mut impl Read, max: usize) -> io::Result<Vec<u8>> {
        let mut length = [0; 4];
        input.read_exact(&mut length)?;
        let length = u32::from_be_bytes(length) as usize;
        if length > max {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "field too large",
            ));
        }
        let mut bytes = vec![0; length];
        input.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    fn write_field(output: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
        output.write_all(&(bytes.len() as u32).to_be_bytes())?;
        output.write_all(bytes)
    }

    fn rejection(error: Error) -> &'static str {
        match error {
            Error::Format(message) | Error::Unsupported(message) => message,
            Error::LimitExceeded { .. } => "This preset exceeds the showcase rendering limits.",
            Error::Asset { .. } => "An embedded asset is invalid. Export the preset again.",
            Error::EmptyPreset => "The preset has no visible crosshair in its base state.",
            Error::DisplayText(_) => "The preset or display name cannot be drawn.",
            Error::Json(_) | Error::Document(_) => {
                "Upload a valid crosshair-rs preset JSON export."
            }
            _ => "The crosshair preview could not be rendered.",
        }
    }

    struct Preview {
        filename: String,
        png: Vec<u8>,
        generated: Option<Vec<u8>>,
        codes: [Option<String>; 2],
    }

    fn from_code(code: &str) -> Result<Vec<u8>, &'static str> {
        use crosshair_core::{AppState, Profile};
        let preset = super::game_codes::preset(code)
            .map_err(|_| "Enter a valid CS2 or VALORANT code with a visible crosshair.")?;
        let profile = Profile::new("Default", preset.id);
        let state = AppState {
            presets: vec![preset],
            active_profile: profile.id,
            profiles: vec![profile],
            ..Default::default()
        };
        serde_json::to_vec(&serde_json::json!({
            "format": "crosshair-rs", "kind": "preset", "version": state.schema_version,
            "state": state, "assets": []
        }))
        .map_err(|_| "Could not create the preset.")
    }

    fn exports(design: &crosshair_core::Preset, source: Option<&str>) -> [Option<String>; 2] {
        use super::game_codes::{cs2_code, valorant_code, verify_export};
        let mut codes = ["CS", "0"].map(|prefix| {
            source
                .filter(|code| code.starts_with(prefix))
                .map(str::to_owned)
        });
        let Ok(mut renderer) = crosshair_renderer::Renderer::new() else {
            return codes;
        };
        // Discord has no monitor height. Only offer exports that round-trip pixel for pixel.
        for (slot, result) in codes
            .iter_mut()
            .zip([cs2_code(design, 1080), valorant_code(design)])
        {
            if slot.is_none() {
                *slot = result
                    .ok()
                    .filter(|code| verify_export(&mut renderer, design, code).is_ok());
            }
        }
        codes
    }

    fn render(
        input: &mut impl Read,
        renderer: &ShowcaseRenderer<'_>,
    ) -> Result<Preview, &'static str> {
        let author = read_field(input, 1024).map_err(|_| "Invalid submitter name.")?;
        let author = std::str::from_utf8(&author).map_err(|_| "Invalid submitter name.")?;
        let username = read_field(input, 128).map_err(|_| "Invalid username.")?;
        let username = std::str::from_utf8(&username).map_err(|_| "Invalid username.")?;
        let validator = PresetValidator::default();
        let mut kind = [0];
        input
            .read_exact(&mut kind)
            .map_err(|_| "Missing showcase input.")?;
        let limit = match kind[0] {
            0 => validator.limits().max_json_bytes,
            1 => 3500,
            _ => return Err("Invalid showcase input."),
        };
        let data = read_field(input, limit)
            .map_err(|_| "The showcase input is incomplete or too large.")?;
        let source = if kind[0] == 1 {
            Some(
                std::str::from_utf8(&data)
                    .map_err(|_| "Invalid game code.")?
                    .trim(),
            )
        } else {
            None
        };
        let generated = source.map(from_code).transpose()?;
        let preset = validator
            .validate(generated.as_deref().unwrap_or(&data))
            .map_err(rejection)?;
        let png = renderer
            .render_png(ShowcaseCard {
                preset: &preset,
                author: Some(author),
            })
            .map_err(rejection)?;
        Ok(Preview {
            filename: preset.download_filename(username),
            png,
            generated,
            codes: exports(preset.design(), source),
        })
    }

    pub(super) fn handle(
        mut input: impl Read,
        mut output: impl Write,
        renderer: &ShowcaseRenderer<'_>,
    ) -> io::Result<()> {
        match render(&mut input, renderer) {
            Ok(preview) => {
                output.write_all(&[0])?;
                write_field(&mut output, preview.filename.as_bytes())?;
                write_field(&mut output, &preview.png)?;
                write_field(&mut output, &serde_json::to_vec(&preview.codes)?)?;
                if let Some(json) = preview.generated {
                    write_field(&mut output, &json)?;
                }
                Ok(())
            }
            Err(reason) => {
                output.write_all(&[1])?;
                write_field(&mut output, reason.as_bytes())
            }
        }
    }

    #[cfg(test)]
    #[test]
    fn game_codes_produce_downloadable_presets() {
        for (index, code) in [
            (0, "CSGO-Cn37R-YE7vo-pLCAL-aURmZ-z6zkG"),
            (1, "0;P;c;5;h;0;0l;4;0o;2;0a;1;1b;0"),
            (1, "0"),
        ] {
            let json = from_code(code).unwrap();
            let preset = PresetValidator::default().validate(&json).unwrap();
            assert_eq!(
                exports(preset.design(), Some(code))[index].as_deref(),
                Some(code)
            );
        }
        assert!(from_code("invalid").is_err());
    }

    #[cfg(test)]
    #[test]
    fn native_submissions_offer_only_verified_game_exports() {
        use crosshair_core::{Content, Preset};

        let renderer = ShowcaseRenderer::new(include_bytes!("../../assets/Manrope.ttf")).unwrap();
        let mut triangle = Preset::new("Triangle");
        triangle.layers[0].content = Content::Triangle(Default::default());
        for (design, compatible) in [(Preset::new("Cross"), true), (triangle, false)] {
            let code = super::game_codes::native::encode(&design).unwrap();
            let mut request = Vec::new();
            write_field(&mut request, b"Player").unwrap();
            write_field(&mut request, b"Nova").unwrap();
            request.push(1);
            write_field(&mut request, code.as_bytes()).unwrap();
            let preview = render(&mut request.as_slice(), &renderer).unwrap();
            let preset = PresetValidator::default()
                .validate(preview.generated.as_deref().unwrap())
                .unwrap();
            assert_eq!(preset.design().name, design.name);
            assert_eq!(preview.codes, exports(preset.design(), None));
            assert_eq!(
                preview.codes.each_ref().map(Option::is_some),
                [compatible; 2]
            );
        }
    }

    #[cfg(test)]
    #[test]
    fn returns_only_the_preview_and_safe_filename_for_valid_input() {
        let renderer = ShowcaseRenderer::new(include_bytes!("../../assets/Manrope.ttf")).unwrap();
        let mut request = Vec::new();
        write_field(&mut request, b"Player").unwrap();
        write_field(&mut request, b"Nova").unwrap();
        request.push(0);
        write_field(
            &mut request,
            include_bytes!("../tests/fixtures/preset-v1.json"),
        )
        .unwrap();
        let mut response = Vec::new();
        handle(request.as_slice(), &mut response, &renderer).unwrap();
        assert_eq!(response[0], 0);
        let mut fields = &response[1..];
        let filename = String::from_utf8(read_field(&mut fields, 128).unwrap()).unwrap();
        assert_eq!(filename, "nova-shared-training-grid.json");
        assert!(
            read_field(&mut fields, 4 * 1024 * 1024)
                .unwrap()
                .starts_with(b"\x89PNG\r\n\x1a\n")
        );
        assert_eq!(read_field(&mut fields, 4096).unwrap(), b"[null,null]");
        assert!(fields.is_empty());
        response.clear();
        handle(&[0xff; 4][..], &mut response, &renderer).unwrap();
        assert_eq!(response[0], 1);
    }
}

#[cfg(unix)]
fn main() -> anyhow::Result<()> {
    use crosshair_showcase::ShowcaseRenderer;
    use std::{
        fs,
        io::ErrorKind,
        os::unix::{
            fs::{FileTypeExt, PermissionsExt},
            net::{UnixListener, UnixStream},
        },
        sync::mpsc,
        thread,
        time::Duration,
    };

    const SOCKET: &str = "/run/crosshair/showcase.sock";
    let renderer = ShowcaseRenderer::new(include_bytes!("../../assets/Manrope.ttf"))?;
    let listener = match UnixListener::bind(SOCKET) {
        Err(error)
            if error.kind() == ErrorKind::AddrInUse
                && fs::symlink_metadata(SOCKET)?.file_type().is_socket()
                && UnixStream::connect(SOCKET)
                    .is_err_and(|err| err.kind() == ErrorKind::ConnectionRefused) =>
        {
            fs::remove_file(SOCKET)?;
            UnixListener::bind(SOCKET)?
        }
        result => result?,
    };
    fs::set_permissions(SOCKET, fs::Permissions::from_mode(0o600))?;
    for stream in listener.incoming() {
        let stream = stream?;
        let (finished, done) = mpsc::channel::<()>();
        thread::scope(|scope| {
            scope.spawn(move || {
                if let Err(mpsc::RecvTimeoutError::Timeout) =
                    done.recv_timeout(Duration::from_secs(30))
                {
                    eprintln!("showcase render timed out");
                    std::process::exit(1);
                }
            });
            let _ = job::handle(&stream, &stream, &renderer);
            drop(finished);
        });
    }
    Ok(())
}

#[cfg(not(unix))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("Run the showcase worker in its Linux container.")
}
