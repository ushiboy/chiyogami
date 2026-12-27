use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use clap::{Args, Parser};
use editor_core::{Editor, FrameId, ImageId, ProjectSummary, Sheet};
use editor_files::{Existing, Failure, FileErrorKind, Place, read, read_file, read_project, write, write_sheet};
use serde::Serialize;

const STANDARD_INPUT: &str = "-";

/// Check, edit and export chiyogami projects. Prints one line of JSON.
#[derive(Parser)]
#[command(name = "chiyogami", version)]
enum Command {
    /// Check a project and print its images with their size, palette, layers, frames and tiles, and its maps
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
    /// Write the visible layers of one frame as a PNG at their original size
    Export {
        project: PathBuf,
        /// Image ID from validate, required for multiple images unless --frame is given
        #[arg(long, value_name = "UUID")]
        image: Option<ImageId>,
        /// Frame ID from validate, required for multiple frames
        #[arg(long, value_name = "UUID")]
        frame: Option<FrameId>,
        #[command(flatten)]
        destination: Destination,
    },
    /// Write all frames of an image as one PNG, and where each is as JSON beside it (walk.png and walk.json)
    ExportSheet {
        project: PathBuf,
        /// Image ID from validate, required for multiple images
        #[arg(long, value_name = "UUID")]
        image: Option<ImageId>,
        /// Frames in a row, chosen to fit when left out
        #[arg(long, value_name = "N")]
        columns: Option<u32>,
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
            Self::Export { project, image, frame, destination } => {
                let project = read_project(&project)?;
                let (image, frame) = project.frame_position(image, frame)?;
                destination.write(&project.images()[image].to_png(frame)?)
            }
            Self::ExportSheet { project, image, columns, destination } => {
                let project = read_project(&project)?;
                destination.write_sheet(&project.images()[project.image_position(image)?].sheet(columns)?)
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
        write(&self.output, self.output.display(), contents, self.existing()).map_err(suggest_force)?;
        Ok(Success::Written { output: self.output.display().to_string(), json: None })
    }

    fn write_sheet(&self, sheet: &Sheet) -> Result<Success, Failure> {
        let png = Place { path: self.output.clone(), name: self.output.clone() };
        let json = write_sheet(&png, sheet, self.existing()).map_err(suggest_force)?;
        Ok(Success::Written { output: self.output.display().to_string(), json: Some(json.display().to_string()) })
    }

    fn existing(&self) -> Existing {
        if self.force { Existing::Replace } else { Existing::Refuse }
    }
}

#[derive(Serialize)]
#[serde(untagged)]
enum Success {
    Valid(ProjectSummary),
    Written {
        output: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        json: Option<String>,
    },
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

fn suggest_force(failure: Failure) -> Failure {
    match failure {
        Failure::File { error: error @ FileErrorKind::FileExists, message } => {
            Failure::File { error, message: format!("{message}; pass --force to overwrite") }
        }
        other => other,
    }
}

fn print(result: &impl Serialize) -> io::Result<()> {
    writeln!(io::stdout(), "{}", escape_controls(&serde_json::to_string(result)?))
}

fn escape_controls(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { format!("\\u{:04x}", u32::from(c)) } else { c.into() }).collect()
}
