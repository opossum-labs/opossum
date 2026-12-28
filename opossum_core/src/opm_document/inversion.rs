//! What the inversion of an amplifier in a pump scenario amounts to.
use super::OpmDocument;
use crate::{
    core_optics::NodeAttrExt,
    error::{OpmResult, OpossumError},
    gain::{InversionSummary, PumpConfig},
    geometry::Geometry,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};
use uuid::Uuid;

/// The last summary computed for an amplifier, with all it was computed from.
#[derive(Debug)]
struct KnownInversion {
    config: PumpConfig,
    geometry: Geometry,
    summary: Option<InversionSummary>,
}

/// The last known summary of each amplifier, by scenario and node.
///
/// Laying a fine grid over a medium takes long, and the same summary is asked for when an edit is
/// checked, when it is shown, and again after edits elsewhere. An entry counts only while the
/// configuration and the geometry, which includes the material, are those it was computed from.
/// It therefore never goes stale, and copies of a document may share it.
#[derive(Debug, Clone, Default)]
pub(super) struct KnownInversions(Arc<Mutex<HashMap<(Uuid, Uuid), KnownInversion>>>);

impl KnownInversions {
    /// Return the summary known for this very configuration and geometry, if there is one.
    fn get(
        &self,
        amplifier: (Uuid, Uuid),
        config: &PumpConfig,
        geometry: &Geometry,
    ) -> Option<Option<InversionSummary>> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&amplifier)
            .filter(|known| known.config == *config && known.geometry == *geometry)
            .map(|known| known.summary)
    }
    /// Keep a summary in place of the last one of the amplifier.
    fn insert(&self, amplifier: (Uuid, Uuid), known: KnownInversion) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(amplifier, known);
    }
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
        let Some(body) = geometry.kind().as_body() else {
            return Ok(None);
        };
        let amplifier = (scenario_id, node_id);
        if let Some(summary) = self.known_inversions.get(amplifier, &config, &geometry) {
            return Ok(summary);
        }
        let summary = model.inversion_summary(body, &config).map_err(|e| {
            OpossumError::Other(format!(
                "amplifier '{}' ({}): {e}",
                node.name(),
                model.name()
            ))
        })?;
        self.known_inversions.insert(
            amplifier,
            KnownInversion {
                config,
                geometry,
                summary,
            },
        );
        Ok(summary)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        core_optics::NodeAttrExt,
        gain::{InversionLevel, PumpSource, SpectralGain},
        material::{CrossSection, MATERIAL, Material, SpectroscopicProperties},
        millimeter, nanometer,
        nodes::Lens,
        refractive_index::RefrIndexConst,
    };
    use approx::assert_relative_eq;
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
            let mut known = document.known_inversions.0.lock().unwrap();
            let entry = known.get_mut(&(scenario, node)).expect("it is kept");
            entry.summary.as_mut().expect("it has one").peak_fraction = 7.0;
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
}
