use clap::Parser;
use std::path::PathBuf;

#[derive(Parser, Debug, Clone, Default)]
#[command(name = "handy", about = "Handy - Speech to Text", version)]
pub struct CliArgs {
    /// Start with the main window hidden
    #[arg(long)]
    pub start_hidden: bool,

    /// Disable the system tray icon
    #[arg(long)]
    pub no_tray: bool,

    /// Toggle transcription on/off (sent to the running instance, or starts
    /// recording once Handy has launched)
    #[arg(long)]
    pub toggle_transcription: bool,

    /// Toggle transcription with post-processing on/off (sent to the running
    /// instance, or starts recording once Handy has launched)
    #[arg(long)]
    pub toggle_post_process: bool,

    /// Cancel the current operation (sent to the running instance; does
    /// nothing if Handy isn't running yet)
    #[arg(long)]
    pub cancel: bool,

    /// Enable debug mode with verbose logging
    #[arg(long)]
    pub debug: bool,

    /// Transcribe this WAV (16 kHz mono) headlessly and exit. Runs the same
    /// batch transcription path as the app — no mic, no silence removal, no
    /// download (the model must already be installed). Long audio is still
    /// chunked at pauses, as in the app.
    #[arg(short = 'f', long, value_name = "WAV")]
    pub transcribe_file: Option<PathBuf>,

    /// Model id to load for --transcribe-file (default: the selected model).
    #[arg(long)]
    pub model: Option<String>,

    /// Hard-select the compute device for --transcribe-file by its registry
    /// index (see --list-devices). Omit to use the persisted accelerator
    /// setting. transcribe-cpp (whisper-family) models only.
    #[arg(long, value_name = "N")]
    pub device_index: Option<usize>,

    /// List the transcribe-cpp compute devices (with indices) and exit.
    #[arg(long)]
    pub list_devices: bool,

    /// List the available models (with ids) and exit. Pass an id to --model.
    /// Honors --json for machine-readable output.
    #[arg(long)]
    pub list_models: bool,

    /// Repeat the transcription N times (best_ms reports the fastest run).
    #[arg(long, value_name = "N")]
    pub repeat: Option<usize>,

    /// Emit --transcribe-file results as JSON.
    #[arg(long)]
    pub json: bool,
}

#[cfg(test)]
mod tests {
    use super::CliArgs;
    use clap::error::ErrorKind;
    use clap::{CommandFactory, Parser};
    use std::fs;
    use std::path::PathBuf;

    fn parse_ok(args: &[&str]) -> CliArgs {
        CliArgs::try_parse_from(args).unwrap_or_else(|err| panic!("expected parse success: {err}"))
    }

    fn parse_err(args: &[&str]) -> clap::Error {
        CliArgs::try_parse_from(args).expect_err("expected parse to exit via clap error")
    }

    fn expected_version_line() -> String {
        format!("handy {}", env!("CARGO_PKG_VERSION"))
    }

    fn rendered(err: &clap::Error) -> String {
        err.to_string()
    }

    #[test]
    fn long_version_prints_name_and_crate_version() {
        let err = parse_err(&["handy", "--version"]);
        assert_eq!(err.kind(), ErrorKind::DisplayVersion);
        assert_eq!(err.exit_code(), 0);
        assert_eq!(rendered(&err).trim_end(), expected_version_line());
    }

    #[test]
    fn short_version_matches_long_version() {
        let long = parse_err(&["handy", "--version"]);
        let short = parse_err(&["handy", "-V"]);
        assert_eq!(short.kind(), ErrorKind::DisplayVersion);
        assert_eq!(short.exit_code(), 0);
        assert_eq!(rendered(&short), rendered(&long));
        assert_eq!(rendered(&short).trim_end(), expected_version_line());
    }

    #[test]
    fn help_keeps_usage_original_flags_and_version() {
        for flag in ["--help", "-h"] {
            let err = parse_err(&["handy", flag]);
            assert_eq!(err.kind(), ErrorKind::DisplayHelp);
            assert_eq!(err.exit_code(), 0);
            let text = rendered(&err);
            assert!(
                text.contains("Usage: handy [OPTIONS]"),
                "missing usage in {flag} help: {text}"
            );
            for needle in [
                "--start-hidden",
                "--no-tray",
                "--toggle-transcription",
                "--toggle-post-process",
                "--cancel",
                "--debug",
                "-f, --transcribe-file",
                "--model",
                "--device-index",
                "--list-devices",
                "--list-models",
                "--repeat",
                "--json",
                "-h, --help",
                "-V, --version",
            ] {
                assert!(
                    text.contains(needle),
                    "{flag} help missing {needle}: {text}"
                );
            }
        }
    }

    #[test]
    fn unknown_flag_is_rejected() {
        let err = parse_err(&["handy", "--unknown-flag-check"]);
        assert_eq!(err.kind(), ErrorKind::UnknownArgument);
        assert_eq!(err.exit_code(), 2);
        let text = rendered(&err);
        assert!(text.contains("--unknown-flag-check"), "{text}");
    }

    #[test]
    fn original_startup_remote_and_headless_flags_still_parse() {
        let start = parse_ok(&["handy", "--start-hidden", "--no-tray", "--debug"]);
        assert!(start.start_hidden);
        assert!(start.no_tray);
        assert!(start.debug);

        assert!(parse_ok(&["handy", "--toggle-transcription"]).toggle_transcription);
        assert!(parse_ok(&["handy", "--toggle-post-process"]).toggle_post_process);
        assert!(parse_ok(&["handy", "--cancel"]).cancel);

        let headless = parse_ok(&[
            "handy",
            "--transcribe-file",
            "clip.wav",
            "--model",
            "small",
            "--device-index",
            "1",
            "--repeat",
            "2",
            "--json",
        ]);
        assert_eq!(
            headless.transcribe_file.as_deref(),
            Some(std::path::Path::new("clip.wav"))
        );
        assert_eq!(headless.model.as_deref(), Some("small"));
        assert_eq!(headless.device_index, Some(1));
        assert_eq!(headless.repeat, Some(2));
        assert!(headless.json);

        let short_file = parse_ok(&["handy", "-f", "clip.wav"]);
        assert_eq!(
            short_file.transcribe_file.as_deref(),
            Some(std::path::Path::new("clip.wav"))
        );

        assert!(parse_ok(&["handy", "--list-devices"]).list_devices);
        assert!(parse_ok(&["handy", "--list-models"]).list_models);
    }

    #[test]
    fn transcribe_worker_flag_is_not_a_cli_option() {
        let err = parse_err(&["handy", "--transcribe-worker"]);
        assert_eq!(err.kind(), ErrorKind::UnknownArgument);
        assert_eq!(crate::engine_supervisor::WORKER_FLAG, "--transcribe-worker");
    }

    #[test]
    fn crate_version_matches_cargo_and_tauri_config() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let cargo_toml = fs::read_to_string(manifest_dir.join("Cargo.toml")).unwrap();
        let cargo_version = cargo_toml
            .lines()
            .find_map(|line| {
                let line = line.trim();
                line.strip_prefix("version = \"")
                    .and_then(|rest| rest.strip_suffix('"'))
            })
            .expect("Cargo.toml version");
        let tauri_conf = fs::read_to_string(manifest_dir.join("tauri.conf.json")).unwrap();
        let tauri_json: serde_json::Value = serde_json::from_str(&tauri_conf).unwrap();
        let tauri_version = tauri_json["version"]
            .as_str()
            .expect("tauri.conf.json version");

        assert_eq!(env!("CARGO_PKG_VERSION"), cargo_version);
        assert_eq!(env!("CARGO_PKG_VERSION"), tauri_version);

        let command_version = CliArgs::command()
            .get_version()
            .expect("clap version is enabled")
            .to_string();
        assert_eq!(command_version, env!("CARGO_PKG_VERSION"));
    }
}
