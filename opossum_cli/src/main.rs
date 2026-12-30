//! Main function of Opossum
#![warn(missing_docs)]
use clap::Parser;
use env_logger::Env;
use log::{error, info, warn};
use opossum_core::{
    error::{OpmResult, OpossumError},
    opm_document::OpmDocument,
};
use std::{env, path::Path, process::ExitCode};
mod console;
use crate::console::{Args, PartialArgs};

fn read_and_parse_model(path: &Path) -> OpmResult<OpmDocument> {
    info!("Reading model...");
    OpmDocument::from_file(path)
}

fn opossum() -> Result<(), Box<dyn std::error::Error>> {
    // by default, log everything from level `info` and up.
    env_logger::Builder::from_env(Env::default().default_filter_or("info")).init();
    info!(
        "Current work dir: {}",
        env::current_dir()
            .map_err(|e| OpossumError::Console(format!("Error getting work directory: {e}")))?
            .display()
    );

    // parse CLI arguments
    let opossum_args = Args::try_from(PartialArgs::parse())?;

    // read scenery model from file and deserialize it
    let mut document = read_and_parse_model(&opossum_args.file_path)?;

    // create the dot file of the scenery (non-critical: only logs a warning on failure)
    opossum_reporter::create_scenery_svg(document.scenery(), &opossum_args.report_directory)
        .unwrap_or_else(|e| warn!("{e}"));

    for warning in document.warnings_before_analysis() {
        warn!("{warning}");
    }
    let reports = document.analyze()?;
    for (report_nr, report) in reports.iter().enumerate() {
        opossum_reporter::save_report(report, &opossum_args.report_directory, report_nr)?;
    }
    Ok(())
}

/// OPOSSUM main function
///
/// This function wraps `opossum()`, logs any top-level error,
/// and returns an exit code indicating success or failure.
fn main() -> ExitCode {
    if let Err(e) = opossum() {
        error!("{e}");
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
