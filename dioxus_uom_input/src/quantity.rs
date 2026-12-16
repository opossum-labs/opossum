//! Bridge trait connecting runtime unit parsing to compile-time `uom` quantity types.
use crate::dimension::SiDimension;

/// Trait implemented by `uom` quantity types that can be edited or displayed via `dioxus_uom_input`.
pub trait UnitQuantity: Clone + PartialEq + 'static {
    /// Expected SI dimension vector used to validate parsed units at runtime.
    const DIMENSION: SiDimension;

    /// Creates a typed `uom` quantity from a raw value expressed in SI base units.
    fn from_si_value(value: f64) -> Self;

    /// Extracts the raw value expressed in SI base units.
    fn to_si_value(&self) -> f64;
}

/// Implements [`UnitQuantity`] for a `uom::si::f64` quantity type using its canonical SI base unit.
///
/// # Example
/// ```rust
/// use dioxus_uom_input::{impl_unit_quantity, SiDimension};
/// use uom::si::f64::Velocity;
/// use uom::si::velocity::meter_per_second;
///
/// // Already implemented by default, shown here for custom ISQ quantities:
/// // impl_unit_quantity!(MyCustomQuantity, SiDimension::LENGTH, my_module::meter);
/// ```
#[macro_export]
macro_rules! impl_unit_quantity {
    ($qty_type:ty, $dimension:expr, $si_base_unit:path) => {
        impl $crate::UnitQuantity for $qty_type {
            const DIMENSION: $crate::SiDimension = $dimension;

            #[inline]
            fn from_si_value(value: f64) -> Self {
                <$qty_type>::new::<$si_base_unit>(value)
            }

            #[inline]
            fn to_si_value(&self) -> f64 {
                self.get::<$si_base_unit>()
            }
        }
    };
}

use uom::si::f64::ReciprocalLength;
// Re-export standard `uom::si::f64` quantities for convenience.
pub use uom::si::f64::{
    Acceleration, AmountOfSubstance, Angle, Area, Capacitance, ElectricCharge, ElectricCurrent,
    ElectricPotential, ElectricalResistance, Energy, Force, Frequency, HeatFluxDensity, Inductance,
    Length, LinearNumberDensity, LuminousIntensity, Mass, MassDensity, MagneticFlux,
    MagneticFluxDensity, Power, Pressure, RadiantExposure, Ratio, SolidAngle,
    TemperatureCoefficient, ThermalConductivity, ThermodynamicTemperature, Time, Velocity, Volume,
};

impl_unit_quantity!(Length, SiDimension::LENGTH, uom::si::length::meter);
impl_unit_quantity!(Mass, SiDimension::MASS, uom::si::mass::kilogram);
impl_unit_quantity!(Time, SiDimension::TIME, uom::si::time::second);
impl_unit_quantity!(
    ElectricCurrent,
    SiDimension::ELECTRIC_CURRENT,
    uom::si::electric_current::ampere
);
impl_unit_quantity!(
    ThermodynamicTemperature,
    SiDimension::TEMPERATURE,
    uom::si::thermodynamic_temperature::kelvin
);
impl_unit_quantity!(
    AmountOfSubstance,
    SiDimension::AMOUNT_OF_SUBSTANCE,
    uom::si::amount_of_substance::mole
);
impl_unit_quantity!(
    LuminousIntensity,
    SiDimension::LUMINOUS_INTENSITY,
    uom::si::luminous_intensity::candela
);
impl_unit_quantity!(Angle, SiDimension::ANGLE, uom::si::angle::radian);
impl_unit_quantity!(
    SolidAngle,
    SiDimension::SOLID_ANGLE,
    uom::si::solid_angle::steradian
);
impl_unit_quantity!(Area, SiDimension::AREA, uom::si::area::square_meter);
impl_unit_quantity!(Volume, SiDimension::VOLUME, uom::si::volume::cubic_meter);
impl_unit_quantity!(
    Velocity,
    SiDimension::VELOCITY,
    uom::si::velocity::meter_per_second
);
impl_unit_quantity!(
    Acceleration,
    SiDimension::ACCELERATION,
    uom::si::acceleration::meter_per_second_squared
);
impl_unit_quantity!(Frequency, SiDimension::FREQUENCY, uom::si::frequency::hertz);
impl_unit_quantity!(Force, SiDimension::FORCE, uom::si::force::newton);
impl_unit_quantity!(Pressure, SiDimension::PRESSURE, uom::si::pressure::pascal);
impl_unit_quantity!(Energy, SiDimension::ENERGY, uom::si::energy::joule);
impl_unit_quantity!(Power, SiDimension::POWER, uom::si::power::watt);
impl_unit_quantity!(
    RadiantExposure,
    SiDimension::FLUENCE,
    uom::si::radiant_exposure::joule_per_square_meter
);
impl_unit_quantity!(
    HeatFluxDensity,
    SiDimension::IRRADIANCE,
    uom::si::heat_flux_density::watt_per_square_meter
);
impl_unit_quantity!(
    ElectricCharge,
    SiDimension::ELECTRIC_CHARGE,
    uom::si::electric_charge::coulomb
);
impl_unit_quantity!(
    ElectricPotential,
    SiDimension::ELECTRIC_POTENTIAL,
    uom::si::electric_potential::volt
);
impl_unit_quantity!(
    ElectricalResistance,
    SiDimension::ELECTRICAL_RESISTANCE,
    uom::si::electrical_resistance::ohm
);
impl_unit_quantity!(
    Capacitance,
    SiDimension::CAPACITANCE,
    uom::si::capacitance::farad
);
impl_unit_quantity!(
    MagneticFlux,
    SiDimension::MAGNETIC_FLUX,
    uom::si::magnetic_flux::weber
);
impl_unit_quantity!(
    MagneticFluxDensity,
    SiDimension::MAGNETIC_FLUX_DENSITY,
    uom::si::magnetic_flux_density::tesla
);
impl_unit_quantity!(
    Inductance,
    SiDimension::INDUCTANCE,
    uom::si::inductance::henry
);
impl_unit_quantity!(Ratio, SiDimension::DIMENSIONLESS, uom::si::ratio::ratio);
impl_unit_quantity!(
    LinearNumberDensity,
    SiDimension::LINEAR_NUMBER_DENSITY,
    uom::si::linear_number_density::per_meter
);
impl_unit_quantity!(
    MassDensity,
    SiDimension::MASS_DENSITY,
    uom::si::mass_density::kilogram_per_cubic_meter
);
impl_unit_quantity!(
    ThermalConductivity,
    SiDimension::THERMAL_CONDUCTIVITY,
    uom::si::thermal_conductivity::watt_per_meter_kelvin
);
impl_unit_quantity!(
    TemperatureCoefficient,
    SiDimension::TEMPERATURE_COEFFICIENT,
    uom::si::temperature_coefficient::per_kelvin
);
impl_unit_quantity!(
    ReciprocalLength,
    SiDimension::LINEAR_NUMBER_DENSITY,
    uom::si::reciprocal_length::reciprocal_meter
);
#[cfg(test)]
mod tests {
    use super::*;
    use uom::si::energy::millijoule;
    use uom::si::length::millimeter;
    use uom::si::radiant_exposure::joule_per_square_centimeter;

    #[test]
    fn uom_roundtrip_conversions() {
        let len = Length::new::<millimeter>(500.0);
        let si = len.to_si_value();
        assert!((si - 0.5).abs() < 1e-12);
        assert_eq!(Length::from_si_value(si), len);

        let energy = Energy::new::<millijoule>(25.0);
        assert!((energy.to_si_value() - 0.025).abs() < 1e-12);

        let fluence = RadiantExposure::new::<joule_per_square_centimeter>(2.5);
        assert!((fluence.to_si_value() - 25_000.0).abs() < 1e-9);
    }
}
