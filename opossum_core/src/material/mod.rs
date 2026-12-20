//! Material management and definitions
//!
//! This module defines the composite [`Material`] struct as well as individual property
//! subsets: optical, thermal, mechanical, and spectroscopic properties.

pub mod mechanical;
pub mod optical;
pub mod spectroscopic;
pub mod thermal;

pub use mechanical::MechanicalProperties;
pub use optical::OpticalProperties;
use schemars::JsonSchema;
pub use spectroscopic::{CrossSection, SpectroscopicProperties};
pub use thermal::ThermalProperties;

use serde::{Deserialize, Serialize};
use uom::si::{
    f64::{Length, MassDensity, Pressure, TemperatureCoefficient, ThermalConductivity},
    mass_density::kilogram_per_cubic_meter,
    pressure::pascal,
    temperature_coefficient::per_kelvin,
    thermal_conductivity::watt_per_meter_kelvin,
};
use uuid::Uuid;

use crate::{
    absorption::absorption_model::AbsorptionModel, light::Spectrum, micrometer, millimeter,
};
pub use crate::{
    asset::AssetHeader,
    error::OpmResult,
    refractive_index::{
        RefrIndexAir, RefrIndexConrady, RefrIndexConst, RefrIndexSchott, RefrIndexSellmeier1,
        RefractiveIndexType, refr_index_vaccuum,
    },
};

/// Name of the property that carries the [`Material`] of a node with a volume.
///
/// Same purpose as [`OPTIC_SHAPE`](crate::geometry::body::OPTIC_SHAPE) for the transversal
/// extent: the node declarations and every reader refer to the property by this constant rather
/// than by a literal.
pub const MATERIAL: &str = "material";

/// The wavelength a material is characterised at when nothing else is given.
///
/// A refractive index is only a number once a wavelength is named, and some readers need one
/// without an analysis to take it from — a drawing of a setup has to pick some colour of light to
/// render its glass at. 1053 nm is the design wavelength of the laser systems OPOSSUM is built
/// around, so it is the one at which the numbers mean what their users expect.
///
/// # Returns
///
/// 1053 nm.
#[must_use]
pub fn default_reference_wavelength() -> Length {
    crate::nanometer!(1053.0)
}

/// Represents a complete material embedded in an OPOSSUM scenery or stored in the registry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Material {
    /// Shared metadata header (UUID, versioning, name, vendor).
    pub header: AssetHeader,

    /// Primary optical properties.
    pub optical: OpticalProperties,

    /// Optional thermal properties block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thermal: Option<ThermalProperties>,

    /// Optional mechanical properties block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mechanical: Option<MechanicalProperties>,

    /// Optional spectroscopic properties, which only a laser medium needs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spectroscopic: Option<SpectroscopicProperties>,
}

impl Material {
    /// Creates a new material draft with a random UUID and version 0.
    ///
    /// Version 0 indicates that this material is a local draft and has not yet
    /// been published to the registry.
    #[must_use]
    pub fn new_draft(
        name: impl Into<String>,
        manufacturer: Option<String>,
        description: Option<String>,
        refractive_index: RefractiveIndexType,
    ) -> Self {
        Self {
            header: AssetHeader::new(Uuid::new_v4(), 0, name, manufacturer, description),
            optical: OpticalProperties::new(refractive_index),
            thermal: None,
            mechanical: None,
            spectroscopic: None,
        }
    }

    /// Creates a new draft based on an existing material (for updates).
    ///
    /// Keeps the identical UUID to maintain identity, but resets the version to 0
    /// so the registry loader knows it must assign the next available version number upon publishing.
    #[must_use]
    pub fn new_draft_from(&self) -> Self {
        let mut draft = self.clone();
        draft.header.version = 0;
        draft
    }

    /// Creates a [`Material`] representing vacuum with standard refractive index 1.0.
    #[must_use]
    pub fn vacuum() -> Self {
        let mut material = Self::new_draft("vacuum", None, None, refr_index_vaccuum());
        material.header.id = Uuid::nil();
        material
    }

    /// Creates a [`Material`] representing standard air.
    #[must_use]
    pub fn air() -> Self {
        let mut material: Self = RefractiveIndexType::Air(RefrIndexAir::default()).into();
        material.header.name = "air".to_string();
        material
    }

    /// Creates a [`Material`] representing Schott N-BK7 matching catalog version 1.
    ///
    /// Keeps the official catalog UUID (`2728135b-faef-40e4-bf55-1f2f9d1f7504`) and
    /// version `1` so catalog updates can be matched against embedded default lenses.
    ///
    /// # Panics
    ///
    /// This function might theoretically panic because of illegal default values.
    #[must_use]
    pub fn n_bk7() -> Self {
        const N_BK7_CATALOG_ID: Uuid = Uuid::from_u128(0x2728_135b_faef_40e4_bf55_1f2f_9d1f_7504);

        let mut transmittance_spectrum =
            Spectrum::new(micrometer!(0.29)..micrometer!(2.5), micrometer!(0.01))
                .expect("valid N-BK7 transmittance wavelength range");
        transmittance_spectrum
            .set_data(vec![
                (0.29, 0.063),
                (0.3, 0.292),
                (0.31, 0.574),
                (0.32, 0.77),
                (0.334, 0.905),
                (0.35, 0.967),
                (0.365, 0.988),
                (0.37, 0.991),
                (0.38, 0.993),
                (0.39, 0.996),
                (0.4, 0.997),
                (0.405, 0.997),
                (0.42, 0.997),
                (0.436, 0.997),
                (0.46, 0.997),
                (0.5, 0.998),
                (0.546, 0.998),
                (0.58, 0.998),
                (0.62, 0.998),
                (0.66, 0.998),
                (0.7, 0.998),
                (1.06, 0.999),
                (1.53, 0.992),
                (1.97, 0.933),
                (2.325, 0.793),
                (2.5, 0.665),
            ])
            .expect("valid N-BK7 transmittance spectrum data");

        let absorption =
            AbsorptionModel::new_catalog_transmittance(millimeter!(10.0), transmittance_spectrum)
                .expect("valid N-BK7 reference thickness");

        Self {
            header: AssetHeader::new(
                N_BK7_CATALOG_ID,
                1,
                "N-BK7",
                Some("Schott".to_string()),
                Some("Optical glass imported from Schott catalog".to_string()),
            ),
            optical: OpticalProperties::with_absorption(
                RefrIndexSellmeier1::default().into(),
                absorption,
            ),
            thermal: Some(ThermalProperties::new(
                Some(ThermalConductivity::new::<watt_per_meter_kelvin>(1.114)),
                Some(TemperatureCoefficient::new::<per_kelvin>(7.1e-6)),
            )),
            mechanical: Some(MechanicalProperties::new(
                Some(MassDensity::new::<kilogram_per_cubic_meter>(2510.0)),
                Some(Pressure::new::<pascal>(82.0e9)),
            )),
            spectroscopic: None,
        }
    }
    /// Creates an independent ad-hoc copy with a new random UUID and version 0.
    ///
    /// This detaches the material from any catalog identity.
    #[must_use]
    pub fn clone_as_adhoc(&self) -> Self {
        let mut adhoc = self.clone();
        adhoc.header.id = Uuid::new_v4();
        adhoc.header.version = 0;
        adhoc
    }

    /// Calculates the refractive index for a given wavelength.
    ///
    /// # Errors
    ///
    /// Returns an [`OpmResult::Err`] if the dispersion model calculation fails or the
    /// wavelength is outside the valid model boundaries.
    pub fn refractive_index(&self, wavelength: Length) -> OpmResult<f64> {
        self.optical
            .refractive_index
            .get_refractive_index(wavelength)
    }

    /// Calculates the internal optical transmission for a given wavelength and path length.
    ///
    /// # Errors
    ///
    /// Returns an [`OpmResult::Err`] if the absorption model fails to evaluate transmission.
    pub fn transmission(&self, wavelength: Length, path_length: Length) -> OpmResult<f64> {
        self.optical
            .absorption
            .transmittance(wavelength, path_length)
    }

    /// For testing purposes only: Creates a material with a specific UUID and version.
    #[cfg(test)]
    pub fn new_for_test(
        id: Uuid,
        version: u32,
        name: impl Into<String>,
        refractive_index: RefractiveIndexType,
    ) -> Self {
        Self {
            header: AssetHeader::new(id, version, name, None, None),
            optical: OpticalProperties::new(refractive_index),
            thermal: None,
            mechanical: None,
            spectroscopic: None,
        }
    }

    /// Returns the unique ID of the material.
    #[must_use]
    pub const fn id(&self) -> Uuid {
        self.header.id
    }

    /// Returns the version number of the material.
    #[must_use]
    pub const fn version(&self) -> u32 {
        self.header.version
    }

    /// Returns the name of the material.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.header.name
    }

    /// Returns a reference to the refractive index type of this [`Material`].
    #[must_use]
    pub const fn refractive_index_type(&self) -> &RefractiveIndexType {
        &self.optical.refractive_index
    }
}

impl Default for Material {
    fn default() -> Self {
        Self::new_draft(
            "Default Glass",
            None,
            None,
            RefrIndexConst::new(1.5).unwrap().into(),
        )
    }
}

// --- From implementations for RefractiveIndexType ---

impl From<RefractiveIndexType> for Material {
    fn from(refr: RefractiveIndexType) -> Self {
        Self::new_draft("Custom Material", None, None, refr)
    }
}

impl From<&RefractiveIndexType> for Material {
    fn from(refr: &RefractiveIndexType) -> Self {
        Self::new_draft("Custom Material", None, None, refr.clone())
    }
}

// --- From implementations for RefrIndexConst ---

impl From<RefrIndexConst> for Material {
    fn from(refr: RefrIndexConst) -> Self {
        Self::new_draft("Custom Material", None, None, refr.into())
    }
}

impl From<&RefrIndexConst> for Material {
    fn from(refr: &RefrIndexConst) -> Self {
        Self::new_draft("Custom Material", None, None, (*refr).into())
    }
}

// --- From implementations for dispersion models ---

impl From<RefrIndexSellmeier1> for Material {
    fn from(refr: RefrIndexSellmeier1) -> Self {
        Self::new_draft("Custom Material", None, None, refr.into())
    }
}

impl From<&RefrIndexSellmeier1> for Material {
    fn from(refr: &RefrIndexSellmeier1) -> Self {
        Self::new_draft("Custom Material", None, None, refr.clone().into())
    }
}

impl From<RefrIndexSchott> for Material {
    fn from(refr: RefrIndexSchott) -> Self {
        Self::new_draft("Custom Material", None, None, refr.into())
    }
}

impl From<&RefrIndexSchott> for Material {
    fn from(refr: &RefrIndexSchott) -> Self {
        Self::new_draft("Custom Material", None, None, refr.clone().into())
    }
}

impl From<RefrIndexConrady> for Material {
    fn from(refr: RefrIndexConrady) -> Self {
        Self::new_draft("Custom Material", None, None, refr.into())
    }
}

impl From<&RefrIndexConrady> for Material {
    fn from(refr: &RefrIndexConrady) -> Self {
        Self::new_draft("Custom Material", None, None, refr.clone().into())
    }
}

impl From<RefrIndexAir> for Material {
    fn from(refr: RefrIndexAir) -> Self {
        Self::new_draft("Custom Material", None, None, refr.into())
    }
}

impl From<&RefrIndexAir> for Material {
    fn from(refr: &RefrIndexAir) -> Self {
        Self::new_draft("Custom Material", None, None, refr.clone().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{millimeter, nanometer};

    #[test]
    fn test_custom_material_creation() -> OpmResult<()> {
        let const_refr = RefrIndexConst::new(1.5)?;
        let material = Material::new_draft("Test Glass", None, None, const_refr.into());

        assert_eq!(material.name(), "Test Glass");
        assert_eq!(material.version(), 0);

        let wvl = nanometer!(550.0);
        let n = material.refractive_index(wvl)?;
        assert!((n - 1.5).abs() < 1e-12);

        Ok(())
    }

    #[test]
    fn test_vacuum_and_air_constructors() -> OpmResult<()> {
        let vacuum = Material::vacuum();
        assert_eq!(vacuum.id(), Uuid::nil());
        assert_eq!(vacuum.name(), "vacuum");

        let air = Material::air();
        assert_eq!(air.name(), "air");

        let wvl = nanometer!(589.3);
        assert!((vacuum.refractive_index(wvl)? - 1.0).abs() < 1e-12);

        Ok(())
    }

    #[test]
    fn test_draft_and_adhoc_cloning() {
        let const_refr = RefrIndexConst::new(1.5).unwrap();
        let original =
            Material::new_for_test(Uuid::new_v4(), 3, "Catalog Material", const_refr.into());

        // Verifies version getter returns the actual non-zero version (kills `version -> 0`)
        assert_eq!(original.version(), 3);

        let draft = original.new_draft_from();
        assert_eq!(draft.id(), original.id());
        assert_eq!(draft.version(), 0);
        assert_eq!(draft.name(), original.name());

        let adhoc = original.clone_as_adhoc();
        assert_ne!(adhoc.id(), original.id());
        assert_eq!(adhoc.version(), 0);
        // Distinguishes from Material::default() (kills `clone_as_adhoc -> Default::default()`)
        assert_eq!(adhoc.name(), "Catalog Material");
        assert_eq!(adhoc.optical, original.optical);
        assert_ne!(adhoc.name(), Material::default().name());
    }

    #[test]
    fn test_default_transmission() -> OpmResult<()> {
        let material = Material::default();
        let wvl = nanometer!(550.0);
        let path = millimeter!(10.0);

        let t = material.transmission(wvl, path)?;
        assert_eq!(t, 1.0);

        Ok(())
    }
    #[test]
    fn test_material_getters_and_metadata() {
        let const_refr = RefrIndexConst::new(1.5).unwrap();
        let material = Material::new_draft(
            "Crown Glass",
            Some("Schott".to_string()),
            Some("Standard optical glass".to_string()),
            const_refr.into(),
        );

        assert_eq!(material.name(), "Crown Glass");
        assert_eq!(material.version(), 0);
        assert!(matches!(
            material.refractive_index_type(),
            RefractiveIndexType::Const(_)
        ));
    }

    #[test]
    fn test_material_default() {
        let material = Material::default();
        assert_eq!(material.name(), "Default Glass");
        assert_eq!(material.version(), 0);
        assert!(material.thermal.is_none());
        assert!(material.mechanical.is_none());
    }
    #[test]
    fn test_n_bk7_catalog_constructor() -> OpmResult<()> {
        let bk7 = Material::n_bk7();

        assert_eq!(
            bk7.id(),
            Uuid::parse_str("2728135b-faef-40e4-bf55-1f2f9d1f7504").unwrap()
        );
        assert_eq!(bk7.version(), 1);
        assert_eq!(bk7.name(), "N-BK7");
        assert_eq!(bk7.header.manufacturer.as_deref(), Some("Schott"));
        assert_eq!(
            bk7.header.description.as_deref(),
            Some("Optical glass imported from Schott catalog")
        );

        // Verify dispersion and internal transmittance at 1060 nm / 10 mm
        let n_1060 = bk7.refractive_index(nanometer!(1060.0))?;
        assert!((n_1060 - 1.506_69).abs() < 1e-4);

        let t_1060 = bk7.transmission(nanometer!(1060.0), millimeter!(10.0))?;
        assert!((t_1060 - 0.999).abs() < 1e-12);

        // Verify thermal and mechanical properties
        let thermal = bk7.thermal.as_ref().expect("thermal properties present");
        assert_eq!(
            thermal.thermal_conductivity,
            Some(ThermalConductivity::new::<watt_per_meter_kelvin>(1.114))
        );
        assert_eq!(
            thermal.expansion_coefficient,
            Some(TemperatureCoefficient::new::<per_kelvin>(7.1e-6))
        );

        let mechanical = bk7
            .mechanical
            .as_ref()
            .expect("mechanical properties present");
        assert_eq!(
            mechanical.density,
            Some(MassDensity::new::<kilogram_per_cubic_meter>(2510.0))
        );
        assert_eq!(
            mechanical.youngs_modulus,
            Some(Pressure::new::<pascal>(82.0e9))
        );

        Ok(())
    }
    #[test]
    fn test_from_conversions_all_models() {
        // 1. RefractiveIndexType & &RefractiveIndexType
        let enum_refr: RefractiveIndexType = RefrIndexConst::new(1.52).unwrap().into();
        let mat_enum_val = Material::from(enum_refr.clone());
        let mat_enum_ref = Material::from(&enum_refr);
        assert_eq!(mat_enum_val.name(), "Custom Material");
        assert_eq!(mat_enum_ref.name(), "Custom Material");

        // 2. RefrIndexConst & &RefrIndexConst
        let const_refr = RefrIndexConst::new(1.5).unwrap();
        let mat_const_val = Material::from(const_refr);
        let mat_const_ref = Material::from(&const_refr);
        assert_eq!(mat_const_val.name(), "Custom Material");
        assert_eq!(mat_const_ref.name(), "Custom Material");

        // 3. RefrIndexSellmeier1 & &RefrIndexSellmeier1
        let sellmeier = RefrIndexSellmeier1::default();
        let mat_sell_val = Material::from(sellmeier.clone());
        let mat_sell_ref = Material::from(&sellmeier);
        assert_eq!(mat_sell_val.name(), "Custom Material");
        assert_eq!(mat_sell_ref.name(), "Custom Material");

        // 4. RefrIndexSchott & &RefrIndexSchott
        let schott = RefrIndexSchott::default();
        let mat_schott_val = Material::from(schott.clone());
        let mat_schott_ref = Material::from(&schott);
        assert_eq!(mat_schott_val.name(), "Custom Material");
        assert_eq!(mat_schott_ref.name(), "Custom Material");

        // 5. RefrIndexConrady & &RefrIndexConrady
        let conrady = RefrIndexConrady::default();
        let mat_conrady_val = Material::from(conrady.clone());
        let mat_conrady_ref = Material::from(&conrady);
        assert_eq!(mat_conrady_val.name(), "Custom Material");
        assert_eq!(mat_conrady_ref.name(), "Custom Material");

        // 6. RefrIndexAir & &RefrIndexAir
        let air = RefrIndexAir::default();
        let mat_air_val = Material::from(air.clone());
        let mat_air_ref = Material::from(&air);
        assert_eq!(mat_air_val.name(), "Custom Material");
        assert_eq!(mat_air_ref.name(), "Custom Material");
    }

    #[test]
    fn test_material_serde_roundtrip() {
        // Test with optional thermal and mechanical blocks present
        let material = Material {
            thermal: Some(ThermalProperties::default()),
            mechanical: Some(MechanicalProperties::default()),
            ..Default::default()
        };

        let ron = ron::to_string(&material).expect("serialization failed");
        let deserialized: Material = ron::from_str(&ron).expect("deserialization failed");

        assert_eq!(material, deserialized);
        assert!(deserialized.thermal.is_some());
        assert!(deserialized.mechanical.is_some());

        // Test without optional blocks
        let bare_material = Material::default();
        let bare_ron = ron::to_string(&bare_material).expect("serialization failed");
        let bare_deserialized: Material = ron::from_str(&bare_ron).expect("deserialization failed");

        assert_eq!(bare_material, bare_deserialized);
        assert!(bare_deserialized.thermal.is_none());
        assert!(bare_deserialized.mechanical.is_none());
    }

    /// The spectroscopic section travels with the material; a material without it is written as
    /// before, so files and catalog entries of passive materials do not change.
    #[test]
    fn spectroscopic_properties_survive_a_roundtrip_and_are_left_out_when_missing() -> OpmResult<()>
    {
        use uom::si::{
            area::square_meter,
            f64::{Area, Time, VolumetricNumberDensity},
            time::microsecond,
            volumetric_number_density::per_cubic_meter,
        };
        let sigma = CrossSection::new(&[
            (nanometer!(700.0), Area::new::<square_meter>(1e-23)),
            (nanometer!(900.0), Area::new::<square_meter>(2e-23)),
        ])?;
        let material = Material {
            spectroscopic: Some(SpectroscopicProperties::new(
                sigma.clone(),
                sigma,
                VolumetricNumberDensity::new::<per_cubic_meter>(3.3e25),
                Time::new::<microsecond>(3.2),
            )?),
            ..Default::default()
        };
        let written = ron::to_string(&material).expect("serialization failed");
        assert!(written.contains("spectroscopic"));
        let read: Material = ron::from_str(&written).expect("deserialization failed");
        assert_eq!(read, material);

        let passive = ron::to_string(&Material::n_bk7()).expect("serialization failed");
        assert!(!passive.contains("spectroscopic"), "{passive}");
        Ok(())
    }
}
