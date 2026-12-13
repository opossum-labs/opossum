use opossum_core::{analyzers::energy::EnergyConfig, prelude::*};

/// Inverting a lens that is already connected between a source and an energy meter moves its
/// connections along: the model is still placed completely, keeps both connections through saving
/// and loading, and can be analyzed.
#[test]
fn node_inversion_after_connection() -> OpmResult<()> {
    let mut scenery = NodeGroup::new("Node inversion test");
    let i_src = scenery.add_node(SourcePort::default())?;
    let i_lens = scenery.add_node(Lens::default())?;
    let i_energy_meter = scenery.add_node(EnergyMeter::default())?;

    scenery.connect_nodes(i_src, "output_1", i_lens, "input_1", millimeter!(10.0))?;
    scenery.connect_nodes(
        i_lens,
        "output_1",
        i_energy_meter,
        "input_1",
        millimeter!(10.0),
    )?;

    scenery.invert_node(i_lens, true)?;

    let mut doc = OpmDocument::new(scenery);
    assert!(
        doc.run_positioning()?
            .positioned_scenery()?
            .every_node_placed()
    );

    let mut energy_config = EnergyConfig::default();
    energy_config.map_source(
        i_src,
        EnergyDataBuilder::LaserLines(EnergyLaserLines::default()),
    );
    doc.add_analyzer(AnalyzerType::Energy(energy_config));

    let opm_file = doc.to_opm_file_string()?;
    let mut doc = OpmDocument::from_string(&opm_file)?;
    assert_eq!(doc.scenery().connections().len(), 2);
    let _reports = doc.analyze()?;
    Ok(())
}
