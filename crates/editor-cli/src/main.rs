use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use clap::{Args, Parser};
use editor_core::{Editor, FrameId, ProjectSummary};
use editor_files::{Existing, Failure, FileErrorKind, read, read_file, read_project, write};
use serde::Serialize;

const STANDARD_INPUT: &str = "-";

/// Check, edit and export chiyogami projects. Prints one line of JSON.
#[derive(Parser)]
#[command(name = "chiyogami", version)]
enum Command {
    /// Check a project and print its size, palette, layers and frames
    Validate { project: PathBuf },
    /// Apply every operation of a patch, or none, and write the result as a project
    Apply {
        project: PathBuf,
        /// JSON file with {"operations": [...]}, or - for standard input
        #[arg(long, value_name = "FILE|-")]
        patch: PathBuf,
        #[command(flatten)]
        destination: Destination,
    },
    /// Write the visible layers as a PNG at their original size
    Export {
        project: PathBuf,
        /// Frame ID from validate, required for multiple frames
        #[arg(long, value_name = "UUID")]
        frame: Option<FrameId>,
        #[command(flatten)]
        destination: Destination,
    },
}

impl Command {
    fn run(self) -> Result<Success, Failure> {
        match self {
            Self::Validate { project } => Ok(Success::Valid(Editor::new(read_project(&project)?).summary())),
            Self::Apply { project, patch, destination } => {
                let project = read_project(&project)?;
                let patch = if patch == Path::new(STANDARD_INPUT) { read(io::stdin().lock(), "standard input") } else { read_file(&patch, patch.display()) }?;
                destination.write(project.apply_patch(patch)?.to_json()?.as_bytes())
            }
            Self::Export { project, frame, destination } => {
                let project = read_project(&project)?;
                destination.write(&project.to_png(project.frame_position(frame)?)?)
            }
        }
    }
}

#[derive(Args)]
struct Destination {
    /// File to write
    #[arg(long, value_name = "FILE")]
    output: PathBuf,
    /// Replace the output file if it exists
    #[arg(long)]
    force: bool,
}

impl Destination {
    fn write(&self, contents: &[u8]) -> Result<Success, Failure> {
        let existing = if self.force { Existing::Replace } else { Existing::Refuse };
        write(&self.output, self.output.display(), contents, existing).map_err(|failure| match failure {
            Failure::File { error: error @ FileErrorKind::FileExists, message } => {
                Failure::File { error, message: format!("{message}; pass --force to replace it") }
            }
            other => other,
        })?;
        Ok(Success::Written { output: self.output.display().to_string() })
    }
}

#[derive(Serialize)]
#[serde(untagged)]
enum Success {
    Valid(ProjectSummary),
    Written { output: String },
}

fn main() -> ExitCode {
    let result = Command::parse().run();
    let printed = match &result {
        Ok(success) => print(success),
        Err(failure) => print(failure),
    };
    let reason = match (result, printed) {
        (Err(failure), _) => failure.to_string(),
        (_, Err(error)) => format!("cannot print the result: {error}"),
        _ => return ExitCode::SUCCESS,
    };
    let _ = writeln!(io::stderr(), "error: {}", escape_controls(&reason));
    ExitCode::FAILURE
}

fn print(result: &impl Serialize) -> io::Result<()> {
    writeln!(io::stdout(), "{}", escape_controls(&serde_json::to_string(result)?))
}

fn escape_controls(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { format!("\\u{:04x}", u32::from(c)) } else { c.into() }).collect()
}
