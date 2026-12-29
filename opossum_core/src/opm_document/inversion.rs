//! What the inversion of an amplifier in a pump scenario amounts to.
use super::OpmDocument;
use crate::{
    core_optics::NodeAttrExt,
    error::{OpmResult, OpossumError},
    gain::{InversionField, InversionSummary, PumpConfig, inversion_field::CellIndex},
    geometry::Geometry,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};
use uuid::Uuid;

/// A value for each amplifier, by scenario and node, with all it was computed from.
type ValuesByAmplifier<Basis, Value> = HashMap<(Uuid, Uuid), (Basis, Value)>;

/// The last value computed for each amplifier.
///
/// A value counts only while it would be computed from the same again. It therefore never goes
/// stale, and copies of a document may share it.
#[derive(Debug, Clone)]
struct LastKnown<Basis, Value>(Arc<Mutex<ValuesByAmplifier<Basis, Value>>>);

impl<Basis, Value> Default for LastKnown<Basis, Value> {
    fn default() -> Self {
        Self(Arc::default())
    }
}
impl<Basis: PartialEq, Value: Clone> LastKnown<Basis, Value> {
    /// Return the value for an amplifier, computed only if the last one had another basis.
    ///
    /// # Arguments
    ///
    /// * `amplifier` - the scenario and the node.
    /// * `basis` - all the value depends on.
    /// * `compute` - computes the value from it.
    ///
    /// # Errors
    ///
    /// This function returns the error of `compute`. The last value is kept then.
    fn get_or_compute(
        &self,
        amplifier: (Uuid, Uuid),
        basis: Basis,
        compute: impl FnOnce(&Basis) -> OpmResult<Value>,
    ) -> OpmResult<Value> {
        let lock = || self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let known = lock()
            .get(&amplifier)
            .filter(|(known_basis, _)| *known_basis == basis)
            .map(|(_, value)| value.clone());
        if let Some(value) = known {
            return Ok(value);
        }
        let value = compute(&basis)?;
        lock().insert(amplifier, (basis, value.clone()));
        Ok(value)
    }
}

/// What is known of the inversion of each amplifier.
///
/// The same summary is asked for when an edit is checked, when it is shown, and again after edits
/// elsewhere. Most of its time goes into laying a grid over the medium, which an edit of the gain
/// model or the pump leaves as it is, so the grid is kept as well. The geometry includes the
/// material.
#[derive(Debug, Clone, Default)]
pub(super) struct KnownInversions {
    summaries: LastKnown<(PumpConfig, Geometry), Option<InversionSummary>>,
    grids: LastKnown<(Geometry, CellIndex), InversionField>,
}

impl OpmDocument {
    /// State what the inversion of a node's medium amounts to in a pump scenario.
    ///
    /// It follows the current properties of the node and changes nothing in the model. It is also
    /// how an edit is checked: a gain model that cannot build its inversion in this medium, for
    /// instance because the material lacks data or the requested gain would need more excited ions
    /// than there are, fails here.
    ///
    /// # Arguments
    ///
    /// * `scenario_id` - the pump scenario.
    /// * `node_id` - the node, in the scenery or a group nested in it.
    ///
    /// # Returns
    ///
    /// The summary, or `None` if the node encloses no volume, does not amplify in this scenario, or
    /// runs a model that knows no absolute population.
    ///
    /// # Errors
    ///
    /// This function returns an error if the scenario or the node does not exist, the node's
    /// geometry cannot be derived, or the gain model cannot build its inversion; the latter names
    /// the node and the model.
    pub fn inversion_summary(
        &self,
        scenario_id: Uuid,
        node_id: Uuid,
    ) -> OpmResult<Option<InversionSummary>> {
        let scenario = self
            .pump_scenario(scenario_id)
            .ok_or_else(|| OpossumError::OpmDocument("UUID not found in pump scenarios".into()))?;
        let (node, _) = self.scenery.node_recursive(node_id)?;
        let config = scenario.config(node_id);
        let gain_model = config.gain_model();
        let Some(model) = gain_model.as_extraction() else {
            return Ok(None);
        };
        let Some(geometry) = node.create_geometry()? else {
            return Ok(None);
        };
        let amplifier = (scenario_id, node_id);
        let known = &self.known_inversions;
        known
            .summaries
            .get_or_compute(amplifier, (config, geometry), |(config, geometry)| {
                let Some(body) = geometry.kind().as_body() else {
                    return Ok(None);
                };
                let lay_grid = |cells| {
                    known
                        .grids
                        .get_or_compute(amplifier, (geometry.clone(), cells), |_| {
                            InversionField::from_body(body, cells)
                        })
                };
                model
                    .inversion_summary(body, config, &lay_grid)
                    .map_err(|e| {
                        OpossumError::Other(format!(
                            "amplifier '{}' ({}): {e}",
                            node.name(),
                            model.name()
                        ))
                    })
            })
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        analyzers::{AnalyzerType, RayTraceConfig},
        apertures::{CircleShape, OpticShape},
        core_optics::{NodeAttrExt, OpticNode},
        gain::{AnalyticPump, InversionLevel, PumpSource, SpectralGain},
        geometry::body::OPTIC_SHAPE,
        joule,
        material::{CrossSection, MATERIAL, Material, SpectroscopicProperties},
        millimeter, nanometer,
        nodes::{Lens, NodeGroup, SourcePort, round_collimated_ray_builder},
        properties::Proptype,
        refractive_index::RefrIndexConst,
    };
    use approx::assert_relative_eq;
    use std::f64::consts::PI;
    use uom::si::{
        area::square_centimeter,
        f64::{Area, Time, VolumetricNumberDensity},
        time::microsecond,
        volumetric_number_density::per_cubic_centimeter,
    };

    /// A lens of the given center thickness in mm, of a medium with flat cross sections:
    /// σ_e = 2.33·10⁻¹⁹ cm², no reabsorption, 3.33·10¹⁹ ions per cm³.
    fn crystal(thickness: f64) -> OpmResult<Lens> {
        let flat = |cm2: f64| {
            CrossSection::new(&[
                (nanometer!(600.0), Area::new::<square_centimeter>(cm2)),
                (nanometer!(1100.0), Area::new::<square_centimeter>(cm2)),
            ])
        };
        let index = RefrIndexConst::new(1.76)?;
        let mut material = Material::from(index.clone());
        material.spectroscopic = Some(SpectroscopicProperties::new(
            flat(2.33e-19)?,
            flat(0.0)?,
            VolumetricNumberDensity::new::<per_cubic_centimeter>(3.33e19),
            Time::new::<microsecond>(3.15),
        )?);
        let mut lens = Lens::new(
            "crystal",
            millimeter!(1000.0),
            millimeter!(-1000.0),
            millimeter!(thickness),
            index,
        )?;
        lens.set_property(MATERIAL, material.into())?;
        Ok(lens)
    }

    /// The share of excited ions for G₀ = 5 is ln 5/(σ_e·N_tot·L): 10.372 % at L = 2 cm, half of it
    /// at 4 cm. A kept summary, marked here by a value no computation gives, answers as long as
    /// nothing it depends on changed; a new thickness or configuration is computed, and so is the
    /// old thickness once it is back, as only the last summary is kept. Five digits by hand: 10⁻⁴.
    #[test]
    fn a_kept_summary_answers_only_for_what_it_was_computed_from() -> OpmResult<()> {
        let mut document = OpmDocument::default();
        let node = document.scenery_mut().add_node(crystal(20.0)?)?;
        let scenario = document.add_pump_scenario("pumped");
        let set_gain = |document: &mut OpmDocument, gain| -> OpmResult<()> {
            let model = SpectralGain::new(InversionLevel::AxialGain(gain), None, (8, 8, 8))?;
            document
                .pump_scenario_mut(scenario)
                .expect("the scenario was just added")
                .set_config(node, PumpConfig::new(model.into(), PumpSource::Const));
            Ok(())
        };
        let set_thickness = |document: &mut OpmDocument, thickness: f64| {
            document.scenery_mut().with_node_attr_mut(node, |attr| {
                attr.set_property("center thickness", millimeter!(thickness).into())
            })?
        };
        let fraction = |document: &OpmDocument| -> OpmResult<f64> {
            let summary = document.inversion_summary(scenario, node)?;
            Ok(summary.expect("a spectral gain has one").peak_fraction)
        };
        let mark = |document: &OpmDocument| {
            let mut known = document.known_inversions.summaries.0.lock().unwrap();
            let (_, summary) = known.get_mut(&(scenario, node)).expect("it is kept");
            summary.as_mut().expect("it has one").peak_fraction = 7.0;
        };

        set_gain(&mut document, 5.0)?;
        assert_relative_eq!(fraction(&document)?, 0.10372, max_relative = 1e-4);
        mark(&document);
        assert_relative_eq!(fraction(&document)?, 7.0);

        set_thickness(&mut document, 40.0)?;
        assert_relative_eq!(fraction(&document)?, 0.05186, max_relative = 1e-4);
        set_thickness(&mut document, 20.0)?;
        assert_relative_eq!(fraction(&document)?, 0.10372, max_relative = 1e-4);

        mark(&document);
        set_gain(&mut document, 25.0)?;
        assert_relative_eq!(fraction(&document)?, 0.20744, max_relative = 1e-4);
        Ok(())
    }

    /// The report of an analysis states the inversion the editor shows, also for an amplifier in a
    /// group: here two crystals of different thickness, the second of them in a group.
    ///
    /// The editor computes it for the medium in its own frame, the analysis where the medium
    /// stands, so the two differ by rounding: 10⁻¹².
    #[test]
    fn the_report_states_the_inversion_the_editor_shows() -> OpmResult<()> {
        let mut group = NodeGroup::new("second stage");
        let grouped = group.add_node(crystal(40.0)?)?;
        group.map_input_port(grouped, "input_1", "input_1")?;
        group.map_output_port(grouped, "output_1", "output_1")?;
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let first = scenery.add_node(crystal(20.0)?)?;
        let group = scenery.add_node(group)?;
        scenery.connect_nodes(source, "output_1", first, "input_1", millimeter!(100.0))?;
        scenery.connect_nodes(first, "output_1", group, "input_1", millimeter!(100.0))?;
        let mut document = OpmDocument::new(scenery);
        let scenario = document.add_pump_scenario("pumped");
        for (node, gain) in [(first, 5.0), (grouped, 2.0)] {
            let model = SpectralGain::new(InversionLevel::AxialGain(gain), None, (8, 8, 8))?;
            document
                .pump_scenario_mut(scenario)
                .expect("the scenario was just added")
                .set_config(node, PumpConfig::new(model.into(), PumpSource::Const));
        }
        let mut config = RayTraceConfig::default();
        config.map_source(
            source,
            round_collimated_ray_builder(millimeter!(1.0), joule!(1e-3), 1)?,
        );
        let analyzer = document.add_analyzer(AnalyzerType::RayTrace(config));
        document
            .analyzer_mut(analyzer)
            .expect("the analyzer was just added")
            .set_pump_scenarios(vec![scenario]);

        let reports = document.analyze()?;
        let [of_first, of_group] = reports[0].node_reports() else {
            panic!("expected a report of the crystal and one of the group: {reports:?}");
        };
        let Proptype::NodeReport(of_grouped) = of_group.properties().get("crystal")? else {
            panic!("the group reports on the crystal in it");
        };
        for (node, report) in [(first, of_first), (grouped, of_grouped)] {
            let property = report.properties().get("Inversion after pumping")?;
            let Proptype::InversionSummary(reported) = property else {
                panic!("the inversion is reported as {property:?}");
            };
            let shown = document.inversion_summary(scenario, node)?;
            let shown = shown.expect("a spectral gain has one");
            let (reported_axis, shown_axis) = (reported.axis.unwrap(), shown.axis.unwrap());
            for (reported, shown) in [
                (
                    reported.reference_wavelength.value,
                    shown.reference_wavelength.value,
                ),
                (reported.peak_density.value, shown.peak_density.value),
                (reported.peak_fraction, shown.peak_fraction),
                (
                    reported.peak_gain_coefficient.value,
                    shown.peak_gain_coefficient.value,
                ),
                (
                    reported.saturation_fluence.value,
                    shown.saturation_fluence.value,
                ),
                (reported.stored_energy.value, shown.stored_energy.value),
                (reported_axis.gain, shown_axis.gain),
                (
                    reported_axis.stored_fluence.value,
                    shown_axis.stored_fluence.value,
                ),
            ] {
                assert_relative_eq!(reported, shown, epsilon = 0.0, max_relative = 1e-12);
            }
        }
        Ok(())
    }

    /// An edit of the gain model or the pump reuses the grid laid over the medium, one of the
    /// geometry or the number of cells lays a new one.
    ///
    /// The kept grid is marked by one laid over a crystal of half the radius: with the same gain
    /// along the axis, it stores a quarter of the energy. Counting 8 cells across a disk misses the
    /// area by a few percent, far less than the factor of four, so 10 % tell the two apart.
    #[test]
    fn a_kept_grid_serves_every_gain_and_pump_over_the_same_medium() -> OpmResult<()> {
        let mut document = OpmDocument::default();
        let node = document.scenery_mut().add_node(crystal(20.0)?)?;
        let scenario = document.add_pump_scenario("pumped");
        let configure = |document: &mut OpmDocument, gain, cells, pump| -> OpmResult<()> {
            let model = SpectralGain::new(InversionLevel::AxialGain(gain), None, cells)?;
            document
                .pump_scenario_mut(scenario)
                .expect("the scenario was just added")
                .set_config(node, PumpConfig::new(model.into(), pump));
            Ok(())
        };
        // In units of what the whole crystal stores at a gain of e: E = F_sat·ln G₀·A.
        let stored = |document: &OpmDocument, gain: f64| -> OpmResult<f64> {
            let summary = document.inversion_summary(scenario, node)?;
            let summary = summary.expect("a spectral gain has one");
            let area = PI * millimeter!(12.5) * millimeter!(12.5);
            Ok((summary.stored_energy / (summary.saturation_fluence * area)).value / gain.ln())
        };
        let mark = |document: &OpmDocument| -> OpmResult<()> {
            let mut narrow = crystal(20.0)?;
            let half: OpticShape = CircleShape::new(millimeter!(6.25))?.into();
            narrow.set_property(OPTIC_SHAPE, half.into())?;
            let geometry = narrow.create_geometry()?.expect("a lens has a geometry");
            let body = geometry.kind().as_body().expect("a lens has a volume");
            let mut known = document.known_inversions.grids.0.lock().unwrap();
            let (_, grid) = known.get_mut(&(scenario, node)).expect("it is kept");
            *grid = InversionField::from_body(body, grid.dimensions())?;
            Ok(())
        };
        let (coarse, fine) = ((8, 8, 8), (9, 9, 8));
        let flat = PumpSource::Analytic(AnalyticPump::default());

        configure(&mut document, 3.0, coarse, PumpSource::Const)?;
        assert_relative_eq!(stored(&document, 3.0)?, 1.0, max_relative = 0.1);
        mark(&document)?;
        configure(&mut document, 5.0, coarse, PumpSource::Const)?;
        assert_relative_eq!(stored(&document, 5.0)?, 0.25, max_relative = 0.1);
        configure(&mut document, 5.0, coarse, flat)?;
        assert_relative_eq!(stored(&document, 5.0)?, 0.25, max_relative = 0.1);

        configure(&mut document, 5.0, fine, flat)?;
        assert_relative_eq!(stored(&document, 5.0)?, 1.0, max_relative = 0.1);
        mark(&document)?;
        document.scenery_mut().with_node_attr_mut(node, |attr| {
            attr.set_property("center thickness", millimeter!(40.0).into())
        })??;
        assert_relative_eq!(stored(&document, 5.0)?, 1.0, max_relative = 0.1);
        Ok(())
    }
}
