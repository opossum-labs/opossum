//! SI dimensional analysis model for runtime unit validation.

use std::fmt;
use std::ops::{Div, Mul};

/// Represents an SI dimension vector:
/// `[Length, Mass, Time, ElectricCurrent, Temperature, AmountOfSubstance, LuminousIntensity, Angle]`.
///
/// Including plane angle as an explicit 8th exponent allows distinguishing `uom::si::f64::Angle`
/// (`rad`, `deg`) from dimensionless `uom::si::f64::Ratio` (`%`, `ppm`) during runtime parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct SiDimension(pub [i8; 8]);

impl SiDimension {
    /// Dimensionless quantity (`Ratio`, `%`, `ppm`).
    pub const DIMENSIONLESS: Self = Self([0, 0, 0, 0, 0, 0, 0, 0]);
    /// Length (`m`).
    pub const LENGTH: Self = Self([1, 0, 0, 0, 0, 0, 0, 0]);
    /// Mass (`kg`).
    pub const MASS: Self = Self([0, 1, 0, 0, 0, 0, 0, 0]);
    /// Time (`s`).
    pub const TIME: Self = Self([0, 0, 1, 0, 0, 0, 0, 0]);
    /// Electric current (`A`).
    pub const ELECTRIC_CURRENT: Self = Self([0, 0, 0, 1, 0, 0, 0, 0]);
    /// Thermodynamic temperature (`K`).
    pub const TEMPERATURE: Self = Self([0, 0, 0, 0, 1, 0, 0, 0]);
    /// Amount of substance (`mol`).
    pub const AMOUNT_OF_SUBSTANCE: Self = Self([0, 0, 0, 0, 0, 1, 0, 0]);
    /// Luminous intensity (`cd`).
    pub const LUMINOUS_INTENSITY: Self = Self([0, 0, 0, 0, 0, 0, 1, 0]);
    /// Plane angle (`rad`, `deg`).
    pub const ANGLE: Self = Self([0, 0, 0, 0, 0, 0, 0, 1]);
    /// Solid angle (`sr` = `rad^2`).
    pub const SOLID_ANGLE: Self = Self([0, 0, 0, 0, 0, 0, 0, 2]);

    /// Area (`m^2`).
    pub const AREA: Self = Self([2, 0, 0, 0, 0, 0, 0, 0]);
    /// Volume (`m^3`).
    pub const VOLUME: Self = Self([3, 0, 0, 0, 0, 0, 0, 0]);
    /// Velocity (`m/s`).
    pub const VELOCITY: Self = Self([1, 0, -1, 0, 0, 0, 0, 0]);
    /// Acceleration (`m/s^2`).
    pub const ACCELERATION: Self = Self([1, 0, -2, 0, 0, 0, 0, 0]);
    /// Frequency (`Hz` = `s^-1`).
    pub const FREQUENCY: Self = Self([0, 0, -1, 0, 0, 0, 0, 0]);
    /// Force (`N` = `kg*m/s^2`).
    pub const FORCE: Self = Self([1, 1, -2, 0, 0, 0, 0, 0]);
    /// Pressure (`Pa` = `N/m^2`).
    pub const PRESSURE: Self = Self([-1, 1, -2, 0, 0, 0, 0, 0]);
    /// Energy (`J` = `N*m`).
    pub const ENERGY: Self = Self([2, 1, -2, 0, 0, 0, 0, 0]);
    /// Power (`W` = `J/s`).
    pub const POWER: Self = Self([2, 1, -3, 0, 0, 0, 0, 0]);
    /// Radiant exposure / optical fluence (`J/m^2`).
    pub const FLUENCE: Self = Self([0, 1, -2, 0, 0, 0, 0, 0]);
    /// Irradiance / heat flux density (`W/m^2`).
    pub const IRRADIANCE: Self = Self([0, 1, -3, 0, 0, 0, 0, 0]);
    /// Electric charge (`C` = `A*s`).
    pub const ELECTRIC_CHARGE: Self = Self([0, 0, 1, 1, 0, 0, 0, 0]);
    /// Electric potential (`V` = `W/A`).
    pub const ELECTRIC_POTENTIAL: Self = Self([2, 1, -3, -1, 0, 0, 0, 0]);
    /// Electrical resistance (`Ohm` = `V/A`).
    pub const ELECTRICAL_RESISTANCE: Self = Self([2, 1, -3, -2, 0, 0, 0, 0]);
    /// Capacitance (`F` = `C/V`).
    pub const CAPACITANCE: Self = Self([-2, -1, 4, 2, 0, 0, 0, 0]);
    /// Magnetic flux (`Wb` = `V*s`).
    pub const MAGNETIC_FLUX: Self = Self([2, 1, -2, -1, 0, 0, 0, 0]);
    /// Magnetic flux density (`T` = `Wb/m^2`).
    pub const MAGNETIC_FLUX_DENSITY: Self = Self([0, 1, -2, -1, 0, 0, 0, 0]);
    /// Inductance (`H` = `Wb/A`).
    pub const INDUCTANCE: Self = Self([2, 1, -2, -2, 0, 0, 0, 0]);
    /// Linear number density / wavenumber (`m^-1`, e.g., grating line density `1/mm`).
    pub const LINEAR_NUMBER_DENSITY: Self = Self([-1, 0, 0, 0, 0, 0, 0, 0]);
    /// Mass density (`kg/m^3`, e.g., `g/cm³` for optical glasses).
    pub const MASS_DENSITY: Self = Self([-3, 1, 0, 0, 0, 0, 0, 0]);
    /// Thermal conductivity (`W/(m*K)`).
    pub const THERMAL_CONDUCTIVITY: Self = Self([1, 1, -3, 0, -1, 0, 0, 0]);
    /// Linear thermal expansion / temperature coefficient (`K^-1`, e.g., `ppm/K`).
    pub const TEMPERATURE_COEFFICIENT: Self = Self([0, 0, 0, 0, -1, 0, 0, 0]);

    /// Raises all dimension exponents to the integer power `exp`.
    #[must_use]
    pub const fn powi(self, exp: i8) -> Self {
        let mut out = [0i8; 8];
        let mut idx = 0;
        while idx < 8 {
            out[idx] = self.0[idx].saturating_mul(exp);
            idx += 1;
        }
        Self(out)
    }
}

impl Mul for SiDimension {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self::Output {
        let mut out = [0i8; 8];
        for (idx, val) in out.iter_mut().enumerate() {
            *val = self.0[idx].saturating_add(rhs.0[idx]);
        }
        Self(out)
    }
}

impl Div for SiDimension {
    type Output = Self;

    fn div(self, rhs: Self) -> Self::Output {
        let mut out = [0i8; 8];
        for (idx, val) in out.iter_mut().enumerate() {
            *val = self.0[idx].saturating_sub(rhs.0[idx]);
        }
        Self(out)
    }
}

impl fmt::Display for SiDimension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const LABELS: [&str; 8] = ["m", "kg", "s", "A", "K", "mol", "cd", "rad"];
        let mut wrote_any = false;
        for (label, &exp) in LABELS.iter().zip(self.0.iter()) {
            if exp == 0 {
                continue;
            }
            if wrote_any {
                write!(f, " ")?;
            }
            if exp == 1 {
                write!(f, "{label}")?;
            } else {
                write!(f, "{label}^{exp}")?;
            }
            wrote_any = true;
        }
        if !wrote_any {
            write!(f, "1")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimension_arithmetic() {
        let fluence = SiDimension::ENERGY / SiDimension::LENGTH.powi(2);
        assert_eq!(fluence, SiDimension::FLUENCE);

        let irradiance = SiDimension::POWER / SiDimension::AREA;
        assert_eq!(irradiance, SiDimension::IRRADIANCE);

        let force = SiDimension::MASS * SiDimension::ACCELERATION;
        assert_eq!(force, SiDimension::FORCE);
    }

    #[test]
    fn dimension_display() {
        assert_eq!(SiDimension::DIMENSIONLESS.to_string(), "1");
        assert_eq!(SiDimension::FLUENCE.to_string(), "kg s^-2");
        assert_eq!(SiDimension::ANGLE.to_string(), "rad");
    }
}
