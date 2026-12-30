//! The command line program says what will go wrong in an analysis before it runs it.

use opossum_core::{
    analyzers::{AnalyzerType, EnergyConfig},
    error::{OpmResult, OpossumError},
    gain::MonochromaticSmallSignalGain,
    light::lightdata::energy_data_builder::EnergyDataBuilder,
    nodes::{Lens, NodeGroup, SourcePort},
    opm_document::OpmDocument,
};
use std::{
    path::Path,
    process::{Command, Stdio},
};

/// An energy analysis stops with an error at a small signal gain. The log, which the program writes to
/// its standard error output, first warns about it, and then holds the error.
#[test]
fn the_log_warns_before_the_analysis_stops() -> OpmResult<()> {
    let mut scenery = NodeGroup::default();
    let source = scenery.add_node(SourcePort::new("seed"))?;
    let rod = scenery.add_node(Lens::default())?;
    // An energy analysis knows no distances.
    scenery.connect_nodes(source, "output_1", rod, "input_1", Default::default())?;
    let mut document = OpmDocument::new(scenery);
    let scenario = document.add_pump_scenario("pumped");
    document
        .pump_scenario_mut(scenario)
        .expect("the scenario was just added")
        .set_gain_model(rod, MonochromaticSmallSignalGain::default().into());
    let mut config = EnergyConfig::default();
    config.map_source(source, EnergyDataBuilder::default());
    let analyzer = document.add_analyzer(AnalyzerType::Energy(config));
    document
        .analyzer_mut(analyzer)
        .expect("the analyzer was just added")
        .set_pump_scenarios(vec![scenario]);
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let model = directory.join("warnings_before_analysis.opm");
    document.save_to_file(&model)?;

    let output = Command::new(env!("CARGO_BIN_EXE_opossum_cli"))
        .arg("-f")
        .arg(&model)
        .arg("-r")
        .arg(directory)
        .args(["-s", "false"])
        .env_remove("RUST_LOG")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| OpossumError::Other(format!("the program could not be started: {e}")))?;

    let log = String::from_utf8_lossy(&output.stderr);
    let line_with = |level: &str, part: &str| {
        log.lines()
            .position(|line| line.contains(level) && line.contains(part))
    };
    let warning = line_with(
        "WARN",
        "stops with an error when the light of 'seed' reaches",
    );
    let error = line_with("ERROR", "small signal gain");
    assert!(warning.is_some() && warning < error, "{log}");
    assert!(!output.status.success());
    Ok(())
}
