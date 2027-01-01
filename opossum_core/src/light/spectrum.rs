#![warn(missing_docs)]
//! Module for creation and handling of optical spectra
use crate::{
    coatings::Coating,
    error::{OpmResult, OpossumError},
    generic_validators::{AllNormal, AllNotEmpty, AllPositive, SecondLarger, XNormal, YFinite},
    joule,
    light::{Ray, lightdata::energy_data_builder::EnergyDataBuilder},
    micrometer,
    prelude::EnergyLaserLines,
    properties::Proptype,
    refractive_index::RefractiveIndexType,
    types::schema_helper_types::Tuple2Schema,
    utils::{math_utils::full_width_at_half_maximum, to_f64, try_f64_to_usize},
    validated, validated_type, validated_vec, validated_vec_type,
};
use itertools::Itertools;
use kahan::KahanSummator;
use log::warn;
use nalgebra::Vector3;
use opm_macros_lib::EnsureValidated;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    f64::consts::PI,
    fmt::{Debug, Display},
    fs::File,
    io::{BufRead, BufReader},
    ops::Range,
    path::Path,
};
use uom::{
    fmt::DisplayStyle::Abbreviation,
    si::{
        energy::joule,
        f64::{Energy, Length},
        length::{micrometer, nanometer},
    },
};

/// The share of a slot of a [`Spectrum`] that may lie outside another spectrum by rounding alone.
/// Equal wavelengths err by some 1e-16 µm, 1e-11 of a slot as fine as 0.01 nm.
const SLOT_ROUNDING: f64 = 1e-6;

/// Structure for handling spectral data.
///
/// This structure handles an array of values over a given wavelength range. Although the interface
/// is still limited, the structure is prepared for handling also non-equidistant wavelength slots.  
#[derive(Clone, Serialize, Deserialize, PartialEq, EnsureValidated, JsonSchema)]
pub struct Spectrum {
    #[schemars(with = "Tuple2Schema")]
    data: validated_vec_type!(
        Vec<(f64, f64)>,
        AllPositive && XNormal && YFinite,
        AllNotEmpty
    ), // (wavelength in micrometers, data in 1/micrometers)
}

impl Default for Spectrum {
    fn default() -> Self {
        Self {
            data: validated_vec!(
                vec![(1.054, 1.)],
                AllPositive && XNormal && YFinite,
                AllNotEmpty
            )
            .unwrap(),
        }
    }
}
impl Spectrum {
    /// Create a new (empty) spectrum of a given wavelength range and (equidistant) resolution.
    ///
    /// # Errors
    ///
    /// This function will return an [`OpossumError::Spectrum`] if
    ///   - the wavelength range is not in ascending order
    ///   - the wavelength limits are not both positive
    ///   - the resolution is not positive
    pub fn new(range: Range<Length>, resolution: Length) -> OpmResult<Self> {
        let resolution = Self::validated_resolution(resolution)?;
        let range = Self::validated_range(range)?;
        let Some(number_of_steps) = try_f64_to_usize(
            ((range.get().end - range.get().start) / *resolution.get())
                .value
                .round(),
        ) else {
            return Err(OpossumError::Spectrum(
                "cannot determine number of wavelength slots".into(),
            ));
        };
        let start = range.get().start.get::<micrometer>();
        let step = resolution.get().get::<micrometer>();
        let mut lambdas: Vec<f64> = Vec::new();
        for i in 0..=number_of_steps {
            lambdas.push(to_f64(i).mul_add(step, start));
        }
        let data = lambdas.iter().map(|lambda| (*lambda, 0.0)).collect();
        let mut spec = Self::default();
        spec.set_data(data)?;
        Ok(spec)
    }

    #[allow(clippy::type_complexity)]
    fn validated_resolution(
        resolution: Length,
    ) -> OpmResult<validated_type!(Length, AllNormal && AllPositive)> {
        validated!(resolution, AllNormal && AllPositive)
    }

    #[allow(clippy::type_complexity)]
    fn validated_range(
        range: Range<Length>,
    ) -> OpmResult<validated_type!(Range<Length>, AllNormal && AllPositive && SecondLarger)> {
        validated!(range, AllNormal && AllPositive && SecondLarger)
    }

    /// Set the data Vector of this [`Spectrum`]
    ///
    /// # Errors
    /// Returns an error if validation fails
    pub fn set_data(&mut self, data: Vec<(f64, f64)>) -> OpmResult<()> {
        self.data.set(data)?;
        Ok(())
    }
    /// Create a new [`Spectrum`] from a text-based file (CSV, TSV, or space-separated).
    ///
    /// The file must contain exactly two columns per line. Columns can be separated by
    /// semicolons, commas, tabs, or spaces (even mixed).
    /// Handles UTF-8 BOM characters automatically.
    ///
    /// # Errors
    ///
    /// Returns an [`OpossumError::Spectrum`] if the file cannot be opened, has malformed lines,
    /// or contains invalid floating-point values.
    pub fn from_csv(path: &Path) -> OpmResult<Self> {
        // Convert units: nanometers -> micrometers, percent -> transmission (0.0 to 1.0)
        let datas = read_two_columns(path)?
            .into_iter()
            .map(|(lambda, data)| (lambda * 1.0E-3, data * 0.01))
            .collect();
        let mut spec = Self::default();
        spec.set_data(datas)?;
        Ok(spec)
    }

    ///Normalizes a spectrum such that its maximum value corresponds to 1
    /// # Errors
    /// This function errors if the maximum value is smaller or equal to zero
    pub fn normalize_to_max(&mut self) -> OpmResult<()> {
        let max_value = self
            .data
            .iter()
            .fold(0., |init, (_, val)| if *val > init { *val } else { init });
        if max_value > 0. {
            self.data.for_each(|(_, val)| *val /= max_value)
        } else {
            Err(OpossumError::Other(
                "Cannot normalize spectrum to its maximum value with a maximum value of zero!"
                    .into(),
            ))
        }
    }

    ///Normalizes a spectrum such that its sum corresponds to 1
    /// # Errors
    /// This function errors if the sum is smaller or equal to zero
    pub fn normalize_to_sum(&mut self) -> OpmResult<()> {
        let sum = self.data.iter().fold(0., |init, (_, val)| init + *val);
        if sum > 0. {
            self.data.for_each(|(_, val)| *val /= sum)
        } else {
            Err(OpossumError::Other(
                "Cannot normalize spectrum to its sum value with a sum value of zero!".into(),
            ))
        }
    }

    /// Generate a spectrum from a list of narrow [`EnergyLaserLines`].
    ///
    /// # Errors
    ///
    /// This function will return an error if
    /// - the resolution is not positive
    /// - the wavelength is negative
    /// - the energy is negative
    /// - the list of lines is empty
    pub fn from_laser_lines(lines: &EnergyLaserLines) -> OpmResult<Self> {
        //EnergyLaserLines is already a validated struct, no validation necessary
        let resolution = lines.spectral_resolution();
        let lines = lines.lines();
        let mut min_lambda = lines[0].0;
        let mut max_lambda = lines[0].0;
        for line in &lines {
            if line.0 < min_lambda {
                min_lambda = line.0;
            }
            if line.0 > max_lambda {
                max_lambda = line.0;
            }
        }
        let mut s = Self::new(min_lambda..max_lambda + 2.0 * *resolution, *resolution)?;
        for line in lines {
            s.add_single_peak(line.0, line.1.get::<joule>())?;
        }
        Ok(s)
    }
    /// Creates a [`Spectrum`] from slots of wavelengths, each filled evenly with its energy.
    ///
    /// Where slots overlap, their energies add up, and where there is none, the spectrum is zero.
    ///
    /// # Arguments
    ///
    /// * `slots` - each slot, from its shortest to its longest wavelength, and its energy.
    ///
    /// # Errors
    ///
    /// This function returns an error if there is no slot, or if a wavelength is not positive and
    /// finite.
    pub(crate) fn from_slots(slots: &[(Range<Length>, Energy)]) -> OpmResult<Self> {
        let mut data: Vec<(f64, f64)> = slots
            .iter()
            .flat_map(|(slot, _)| [slot.start, slot.end])
            .map(|edge| edge.get::<micrometer>())
            .sorted_by(f64::total_cmp)
            .dedup()
            .map(|edge| (edge, 0.0))
            .collect();
        for (slot, energy) in slots {
            let (start, end) = (slot.start.get::<micrometer>(), slot.end.get::<micrometer>());
            let index_of = |edge: f64| data.partition_point(|(other, _)| *other < edge);
            let filled = index_of(start)..index_of(end);
            for (_, value) in &mut data[filled] {
                *value += energy.get::<joule>() / (end - start);
            }
        }
        let mut spectrum = Self::default();
        spectrum.set_data(data)?;
        Ok(spectrum)
    }
    /// Get the data vector
    ///
    /// This is a convenience function for testing.
    #[must_use]
    pub const fn data(&self) -> &Vec<(f64, f64)> {
        self.data.get()
    }

    /// Get a 1D vector of all wavelength values.
    #[must_use]
    pub fn lambda_vec(&self) -> Vec<f64> {
        self.data.iter().map(|data| data.0).collect()
    }
    /// Get a 1D vector of all y values.
    ///
    /// This is a convenience function for testing.
    #[must_use]
    pub fn data_vec(&self) -> Vec<f64> {
        self.data.iter().map(|data| data.1).collect()
    }
    /// Returns the wavelength range of this [`Spectrum`].
    ///
    /// # Panics
    ///
    /// This functions panics if the spectrum consists of only one single wavelength.
    #[must_use]
    pub fn range(&self) -> Range<Length> {
        micrometer!(self.data.first().unwrap().0)..micrometer!(self.data.last().unwrap().0)
    }
    /// Returns the average wavelenth resolution of this [`Spectrum`].
    ///
    /// The function estimates the spectral resolution from the bandwidth divided by the number of points.
    #[must_use]
    pub fn average_resolution(&self) -> Length {
        let r = self.range();
        let bandwidth = r.end - r.start;
        bandwidth / (to_f64(self.data.len()) - 1.0)
    }
    /// Add a single peak to the given [`Spectrum`].
    ///
    /// This functions adds a single (resolution limited) peak to the [`Spectrum`] at the given wavelength and
    /// the given energy / intensity. If the given wavelength does not exactly match a spectrum slot the energy is distributed
    /// over neighboring slots such that the total energy matches the given energy.
    ///
    /// # Warnings
    ///
    /// This function emits a warning log entry if the peak wavelenth is not within the spectrum range. In this case the spectrum
    /// is unmodified.
    ///
    /// # Errors
    ///
    /// This function will return an [`OpossumError::Spectrum`] if
    ///   - the wavelength is outside the spectrum range
    ///   - the energy is negative
    pub fn add_single_peak(&mut self, wavelength: Length, value: f64) -> OpmResult<()> {
        let spectrum_range = self.range();
        if !spectrum_range.contains(&wavelength) {
            warn!("peak wavelength is not in spectrum range. Spectrum unmodified.");
            return Ok(());
        }
        if value < 0.0 {
            return Err(OpossumError::Spectrum("energy must be positive".into()));
        }
        let wavelength_in_micrometers = wavelength.get::<micrometer>();
        let lambdas: Vec<f64> = self.lambda_vec();
        if lambdas.len() < 2 {
            return Err(OpossumError::Spectrum("spectrum size is too small".into()));
        }
        let idx = lambdas.iter().position(|w| *w >= wavelength_in_micrometers);
        if let Some(idx) = idx {
            if idx == 0 {
                let delta = lambdas[1] - lambdas[0];
                let mut dat1 = *self.data.get_at_index(idx)?;
                dat1.1 += value / delta;
                self.data.replace(idx, dat1)?;
            } else {
                let lower_lambda = lambdas[idx - 1];
                let upper_lambda = lambdas[idx];
                let delta = upper_lambda - lower_lambda;
                let energy_per_micrometer = value / delta;
                let energy_part =
                    energy_per_micrometer * (wavelength_in_micrometers - lower_lambda) / delta;
                let mut dat1 = *self.data.get_at_index(idx)?;
                dat1.1 += energy_part;
                self.data.replace(idx, dat1)?;
                let mut dat2 = *self.data.get_at_index(idx - 1)?;
                dat2.1 += energy_per_micrometer - energy_part;
                self.data.replace(idx - 1, dat2)?;
            }
            Ok(())
        } else {
            Err(OpossumError::Spectrum("insertion point not found".into()))
        }
    }
    /// Check if the [`Spectrum`] could serve as a transmission spectrum.
    ///
    /// This functions checks if all values are in the range (0.0..=1.0)
    #[must_use]
    pub fn is_transmission_spectrum(&self) -> bool {
        self.data.iter().all(|d| (0.0..=1.0).contains(&d.1))
    }

    /// Check if the [`Spectrum`] values are in a specific range.
    ///
    /// This functions checks if all values are in the range (0.0..=1.0)
    #[must_use]
    pub fn values_are_in_range(&self, min: f64, max: f64) -> bool {
        self.data.iter().all(|d| (min..=max).contains(&d.1))
    }
    /// Returns the iterator of this [`Spectrum`].
    pub fn iter(&self) -> std::slice::Iter<'_, (f64, f64)> {
        self.data.iter()
    }
    /// Adds an emission line to this [`Spectrum`].
    ///
    /// This function adds a laser line (following a [Lorentzian](https://en.wikipedia.org/wiki/Cauchy_distribution) function) with a given
    /// center wavelength, width and energy to the spectrum. **Note**: Due to rounding errors (discrete wavelength bins, upper/lower spectrum
    /// limits) the total energy is not exactly the given value.  
    /// # Errors
    ///
    /// This function will return an [`OpossumError::Spectrum`] if
    ///   - the center wavelength in negative
    ///   - the width is negative
    ///   - the energy is negative
    pub fn add_lorentzian_peak(
        &mut self,
        center: Length,
        width: Length,
        energy: f64,
    ) -> OpmResult<()> {
        if center.is_sign_negative() {
            return Err(OpossumError::Spectrum(
                "center wavelength must be positive".into(),
            ));
        }
        if width.is_sign_negative() {
            return Err(OpossumError::Spectrum("line width must be positive".into()));
        }
        if energy < 0.0 {
            return Err(OpossumError::Spectrum("energy must be positive".into()));
        }
        let wavelength_in_micrometers = center.get::<micrometer>();
        let width_in_micrometers = width.get::<micrometer>();
        self.data.for_each(|data| {
            data.1 = energy.mul_add(
                lorentz(wavelength_in_micrometers, width_in_micrometers, data.0),
                data.1,
            );
        })?;
        Ok(())
    }
    /// Returns the total energy of this [`Spectrum`].
    ///
    /// This function sums the values over all wavelength slots weighted with the individual slot widths. This
    /// way it also works for non-equidistant spectra.
    #[must_use]
    pub fn total_energy(&self) -> f64 {
        let lambda_deltas = self.data.get().windows(2).map(|l| l[1].0 - l[0].0);
        let energies: Vec<f64> = lambda_deltas
            .zip(self.data.iter())
            .map(|d| d.0 * d.1.1)
            .collect();
        let kahan_sum: kahan::KahanSum<f64> = energies.iter().kahan_sum();
        kahan_sum.sum()
    }

    /// Returns the center wavelength of this [`Spectrum`].
    ///
    /// This function calculates the first moment of the spectral distribution.
    /// The calculated value represents the average wavelength and is therefore returned as the "center wavelength" of this [`Spectrum`].
    #[must_use]
    pub fn center_wavelength(&self) -> Length {
        let mut weighted_sum = 0.0;
        let mut total_weight = 0.0;
        for bin in self.data.get().windows(2) {
            let bin_width = bin[1].0 - bin[0].0;
            let bin_center = bin[0].0;
            let bin_weight = bin[0].1 * bin_width;
            weighted_sum = bin_center.mul_add(bin_weight, weighted_sum);
            total_weight += bin_weight;
        }
        micrometer!(weighted_sum / total_weight)
    }
    /// Return the value at a given wavelength.
    ///
    /// This function returns the spectrum value (y value) for a given wavelength. The value will be linear interpolated if the wavelength does not correspond
    /// to a defined wavelength bin. If the wavelength is outside the spectrum range `None` is returned.
    #[must_use]
    pub fn get_value(&self, wavelength: &Length) -> Option<f64> {
        let wvl_in_micrometer = wavelength.get::<micrometer>();
        let last = self.data.last()?;
        #[allow(clippy::float_cmp)]
        if wvl_in_micrometer == last.0 {
            return Some(last.1);
        }

        let spectrum_range = self.range();
        if !spectrum_range.contains(wavelength) {
            return None;
        }
        let idx = self
            .lambda_vec()
            .iter()
            .position(|w| *w >= wvl_in_micrometer);
        idx.map(|idx| {
            let (data_left, data_right) = if idx == 0 {
                (self.data[idx], self.data[idx + 1])
            } else {
                (self.data[idx - 1], self.data[idx])
            };
            let ratio = (wvl_in_micrometer - data_left.0) / (data_right.0 - data_left.0);
            data_left.1.mul_add(1.0 - ratio, data_right.1 * ratio)
        })
    }
    /// Scale the spectrum by a constant factor.
    ///
    /// # Errors
    ///
    /// This function will return an [`OpossumError::Spectrum`] if the scaling factor is < 0.0.
    pub fn scale_vertical(&mut self, factor: &f64) -> OpmResult<()> {
        if factor < &0.0 {
            return Err(OpossumError::Spectrum(
                "scaling factor must be >= 0.0".into(),
            ));
        }
        let spectrum = self
            .data
            .iter()
            .map(|data| (data.0, data.1 * factor))
            .collect::<Vec<(f64, f64)>>();
        self.set_data(spectrum)?;
        Ok(())
    }
    /// Integrate the values of this [`Spectrum`] over a range of wavelengths.
    ///
    /// # Arguments
    ///
    /// * `from`, `to` - the ends of the range in µm.
    ///
    /// # Returns
    ///
    /// The integral, and the width of the part of the range that lies within this spectrum.
    fn integral_within(&self, from: f64, to: f64) -> (f64, f64) {
        let data = self.data.get();
        let first = data
            .partition_point(|(wavelength, _)| *wavelength <= from)
            .saturating_sub(1);
        data[first..]
            .windows(2)
            .take_while(|slot| slot[0].0 < to)
            .fold((0.0, 0.0), |(integral, covered), slot| {
                let width = slot[1].0.min(to) - slot[0].0.max(from);
                (slot[0].1.mul_add(width, integral), covered + width)
            })
    }
    /// Resample a provided [`Spectrum`] to match the given one.
    ///
    /// This function keeps the wavelengths of self and gives each slot the energy the provided
    /// spectrum holds there. All old values are lost: a slot outside the provided spectrum is empty.
    /// The total energy is conserved if the provided spectrum lies within self, peak widths and
    /// positions not necessarily.
    pub fn resample(&mut self, spectrum: &Self) {
        let mut data: Vec<(f64, f64)> = self
            .data
            .get()
            .windows(2)
            .map(|slot| {
                let (from, to) = (slot[0].0, slot[1].0);
                let (integral, _) = spectrum.integral_within(from, to);
                // a wavelength given twice makes a slot without a width, which holds no energy
                let value = if integral > 0.0 {
                    integral / (to - from)
                } else {
                    0.0
                };
                (from, value)
            })
            .collect();
        // the last wavelength only ends the last slot
        data.extend(self.data.last().map(|(wavelength, _)| (*wavelength, 0.0)));
        let _ = self.set_data(data);
    }
    /// Filter the spectrum with another given spectrum: each slot keeps the share that the filter
    /// transmits on average within it.
    ///
    /// # Arguments
    ///
    /// * `filter_spectrum` - the transmission of the filter.
    ///
    /// # Errors
    ///
    /// This function returns an error if there is light outside the range of the filter spectrum,
    /// which does not say how much of it passes.
    pub fn filter(&mut self, filter_spectrum: &Self) -> OpmResult<()> {
        let mut data = self
            .data
            .get()
            .windows(2)
            .map(|slot| {
                let ((from, value), to) = (slot[0], slot[1].0);
                // without light, it does not matter how much the filter transmits
                if value * (to - from) == 0.0 {
                    return Ok((from, 0.0));
                }
                let (integral, covered) = filter_spectrum.integral_within(from, to);
                if covered >= (1.0 - SLOT_ROUNDING) * (to - from) {
                    return Ok((from, value * (integral / covered)));
                }
                let range = filter_spectrum.range();
                let [from, to] = [from, to].map(|wavelength| micrometer!(wavelength));
                let [from, to, start, end] = [from, to, range.start, range.end]
                    .map(|wavelength| wavelength.into_format_args(nanometer, Abbreviation));
                Err(OpossumError::Spectrum(format!(
                    "there is light from {from:.2} to {to:.2}, but the transmission is only given \
                     from {start:.2} to {end:.2}"
                )))
            })
            .collect::<OpmResult<Vec<_>>>()?;
        // the last wavelength only ends the last slot
        data.extend(self.data.last().map(|(wavelength, _)| (*wavelength, 0.0)));
        self.set_data(data)
    }
    /// Filter a spectrum with a given filter type.
    ///
    /// # Errors
    ///
    /// This function returns an error if a constant transmission is negative, or if there is light
    /// outside the range of a filter spectrum (see [`filter`](Self::filter)).
    pub fn filter_with_type(&mut self, filter_type: &crate::nodes::FilterType) -> OpmResult<()> {
        match filter_type {
            crate::nodes::FilterType::Constant(t) => self.scale_vertical(&t.transmission().value),
            crate::nodes::FilterType::Spectrum(s2) => self.filter(s2),
        }
    }
    /// Split this spectrum at a surface with the given coating: this spectrum keeps the
    /// transmitted part, and the reflected part is returned. Each wavelength is split by the
    /// reflectivity of the coating at normal incidence, from the medium in front of the surface
    /// into the one behind it.
    ///
    /// It lets an energy analysis, which knows no angles, apply the coatings of a node's surfaces.
    /// A coating that does not depend on the angle splits so at any angle; an uncoated surface
    /// splits as at normal incidence.
    ///
    /// # Arguments
    ///
    /// * `coating` - the coating of the surface.
    /// * `n1` - the refractive index in front of the surface.
    /// * `n2` - the refractive index behind the surface.
    ///
    /// # Returns
    ///
    /// The reflected part.
    ///
    /// # Errors
    ///
    /// This function returns an error if a refractive index or the reflectivity of the coating is
    /// not defined at a wavelength of the spectrum.
    pub fn split_by_coating(
        &mut self,
        coating: &dyn Coating,
        n1: &RefractiveIndexType,
        n2: &RefractiveIndexType,
    ) -> OpmResult<Self> {
        let mut transmitted = Vec::with_capacity(self.data.len());
        let mut reflected = Vec::with_capacity(self.data.len());
        for &(wavelength, value) in &self.data {
            let wavelength_length = micrometer!(wavelength);
            let mut ray = Ray::origin_along_z(wavelength_length, joule!(1.0))?;
            ray.set_refractive_index(n1)?;
            let n_behind = n2.get_refractive_index(wavelength_length)?;
            let reflectivity = coating
                .calc_reflectivity(&ray, -Vector3::z(), n_behind)?
                .value;
            transmitted.push((wavelength, value * (1.0 - reflectivity)));
            reflected.push((wavelength, value * reflectivity));
        }
        let mut reflected_part = self.clone();
        reflected_part.set_data(reflected)?;
        self.set_data(transmitted)?;
        Ok(reflected_part)
    }
    /// Split this spectrum at a beam splitter: this spectrum keeps the transmitted part, and the
    /// reflected part is returned.
    ///
    /// # Arguments
    ///
    /// * `filter_spectrum` - the transmission of the beam splitter.
    ///
    /// # Returns
    ///
    /// The reflected part, all light that is not transmitted.
    ///
    /// # Errors
    ///
    /// This function returns an error if there is light outside the range of the transmission (see
    /// [`filter`](Self::filter)), or if the transmission is larger than 1.
    pub fn split_by_spectrum(&mut self, filter_spectrum: &Self) -> OpmResult<Self> {
        let mut reflected = self.clone();
        self.filter(filter_spectrum)?;
        let data = reflected
            .data
            .iter()
            .zip(self.data.iter())
            .map(|((wavelength, value), (_, transmitted))| (*wavelength, value - transmitted))
            .collect();
        reflected.set_data(data)?;
        Ok(reflected)
    }
    /// Add a given spectrum.
    ///
    /// The given spectrum might be resampled in order to match self.
    pub fn add(&mut self, spectrum_to_be_added: &Self) {
        let mut resampled_spec = self.clone();
        resampled_spec.resample(spectrum_to_be_added);
        let _ = self.set_data(
            self.data
                .iter()
                .zip(resampled_spec.data.iter())
                .map(|d| (d.0.0, d.0.1 + d.1.1))
                .collect::<Vec<(f64, f64)>>(),
        );
    }
    /// Subtract a given spectrum.
    ///
    /// The given spectrum might be resampled in order to match self. **Note**: Negative values as result from the subtraction will be
    /// clamped to 0.0 (negative spectrum values are not allowed).
    pub fn sub(&mut self, spectrum_to_be_subtracted: &Self) {
        let mut resampled_spec = self.clone();
        resampled_spec.resample(spectrum_to_be_subtracted);
        let _ = self.set_data(
            self.data
                .iter()
                .zip(resampled_spec.data.iter())
                .map(|d| (d.0.0, (d.0.1 - d.1.1).clamp(0.0, f64::abs(d.0.1 - d.1.1))))
                .collect::<Vec<(f64, f64)>>(),
        );
    }
    /// Returns the wavelength corresponding to the maximum spectral intensity.
    ///
    /// Returns `None` if all spectral values are zero or non-positive.
    #[must_use]
    pub fn peak_wavelength(&self) -> Option<Length> {
        let max_entry = self
            .data
            .iter()
            .filter(|(_, val)| *val > 0.0)
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))?;
        Some(micrometer!(max_entry.0))
    }

    /// Returns the spectral bandwidth as root-mean-square (standard deviation about the center wavelength).
    ///
    /// Returns `None` if the total integrated energy is zero or non-finite.
    #[must_use]
    pub fn spectral_bandwidth_rms(&self) -> Option<Length> {
        let mut weighted_sum = 0.0;
        let mut total_weight = 0.0;
        for bin in self.data.get().windows(2) {
            let bin_width = bin[1].0 - bin[0].0;
            let bin_center = bin[0].0;
            let bin_weight = bin[0].1 * bin_width;
            weighted_sum = bin_center.mul_add(bin_weight, weighted_sum);
            total_weight += bin_weight;
        }

        if total_weight <= 0.0 || !total_weight.is_finite() {
            return None;
        }

        let center = weighted_sum / total_weight;
        let mut variance_sum = 0.0;
        for bin in self.data.get().windows(2) {
            let bin_width = bin[1].0 - bin[0].0;
            let bin_center = bin[0].0;
            let bin_weight = bin[0].1 * bin_width;
            let diff = bin_center - center;
            variance_sum = (diff * diff).mul_add(bin_weight, variance_sum);
        }

        let variance = variance_sum / total_weight;
        Some(micrometer!(variance.sqrt()))
    }
    /// Returns the full width at half maximum (FWHM) of the spectrum.
    ///
    /// Returns `None` if no distinct peak exists or if the spectrum has fewer than 2 data points.
    #[must_use]
    pub fn fwhm(&self) -> Option<Length> {
        full_width_at_half_maximum(self.data.get()).map(|width| micrometer!(width))
    }
}

impl<'a> IntoIterator for &'a Spectrum {
    type IntoIter = std::slice::Iter<'a, (f64, f64)>;
    type Item = &'a (f64, f64);
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
impl From<Spectrum> for EnergyDataBuilder {
    fn from(spectrum: Spectrum) -> Self {
        Self::Raw(spectrum)
    }
}

impl From<Spectrum> for Proptype {
    fn from(spectrum: Spectrum) -> Self {
        Self::Spectrum(spectrum)
    }
}

impl Display for Spectrum {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let fmt_length = Length::format_args(nanometer, Abbreviation);
        for value in self.data() {
            writeln!(
                f,
                "{:7.2} -> {}",
                fmt_length.with(micrometer!(value.0)),
                value.1
            )
            .unwrap();
        }
        write!(f, "\nTotal energy: {}", self.total_energy())
    }
}

/// Reads the two columns of a text-based file (CSV, TSV, or space-separated) as numbers, without
/// any unit conversion, so that each caller converts them into the units its columns are in.
///
/// Columns can be separated by semicolons, commas, tabs, or spaces (even mixed). Empty lines and
/// lines starting with `#`, such as a note on the source of the data, are skipped. A leading UTF-8
/// BOM is ignored.
///
/// # Arguments
///
/// * `path` - the file to read.
///
/// # Returns
///
/// The pairs of numbers, one for each data line, in the order of the file.
///
/// # Errors
///
/// Returns an [`OpossumError::Spectrum`] if the file cannot be opened, a data line does not have
/// exactly two columns or holds a value that is no number, or the file has no data line.
pub(crate) fn read_two_columns(path: &Path) -> OpmResult<Vec<(f64, f64)>> {
    let file = File::open(path).map_err(|e| OpossumError::Spectrum(e.to_string()))?;
    let reader = BufReader::new(file);
    let mut pairs: Vec<(f64, f64)> = Vec::new();
    for (index, line_result) in reader.lines().enumerate() {
        let line = line_result.map_err(|e| OpossumError::Spectrum(e.to_string()))?;
        let line = line.trim().trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let tokens: Vec<&str> = line
            .split([';', ',', '\t', ' '])
            .filter(|s| !s.is_empty())
            .collect();
        let [first, second] = tokens[..] else {
            return Err(OpossumError::Spectrum(format!(
                "Invalid format at line {}: expected exactly 2 columns, found {}",
                index + 1,
                tokens.len()
            )));
        };
        let lambda = first.parse::<f64>().map_err(|e| {
            OpossumError::Spectrum(format!(
                "Line {}: Failed to parse wavelength ({e})",
                index + 1
            ))
        })?;
        let data = second.parse::<f64>().map_err(|e| {
            OpossumError::Spectrum(format!(
                "Line {}: Failed to parse data value ({e})",
                index + 1
            ))
        })?;
        pairs.push((lambda, data));
    }
    if pairs.is_empty() {
        return Err(OpossumError::Spectrum(
            "No valid data was found in the file".into(),
        ));
    }
    Ok(pairs)
}

impl Debug for Spectrum {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let fmt_length = Length::format_args(nanometer, Abbreviation);
        for (wavelength, value) in self.data() {
            writeln!(
                f,
                "{:7.2} -> {}",
                fmt_length.with(micrometer!(*wavelength)),
                value
            )?;
        }
        Ok(())
    }
}

fn lorentz(center: f64, width: f64, x: f64) -> f64 {
    0.5 / PI * width / (0.25 * width).mul_add(width, (x - center) * (x - center))
}

/// Helper function for adding two spectra.
///
/// This function allows for adding two (maybe non-existing = None) spectra with different bandwidth.
/// The resulting spectum is created such that both spectra are contained. The resolution corresponds
/// to the highest (average) resolution of both spectra. If one spectrum is `None` the other spectrum is
/// returned respectively. If both spectra a `None` then also `None`is returned.
///
/// # Panics
/// This function panics if a new spectrum cannot be created because of invalid resulting range or other internal errors.
#[must_use]
pub fn merge_spectra(s1: Option<Spectrum>, s2: Option<Spectrum>) -> Option<Spectrum> {
    if s1.is_none() && s2.is_none() {
        None
    } else if s1.is_some() && s2.is_none() {
        s1
    } else if s1.is_none() && s2.is_some() {
        s2
    } else {
        let s1_range = s1.as_ref().unwrap().range();
        let s2_range = s2.as_ref().unwrap().range();
        let minimum = s1_range.start.min(s2_range.start);
        let maximum = s1_range.end.max(s2_range.end);
        let resolution = s1
            .as_ref()
            .unwrap()
            .average_resolution()
            .min(s2.as_ref().unwrap().average_resolution());

        let mut s_out = Spectrum::new(minimum..maximum, resolution).unwrap();

        s_out.resample(&s1.unwrap());
        s_out.add(&s2.unwrap());
        Some(s_out)
    }
}
#[cfg(test)]
mod test {
    use std::io::Write;

    use super::*;
    use crate::coatings::{Fresnel, SplittingConfig};
    use crate::prelude::{EdgeFilter, EdgeFilterType, SpectralFilterBuilder};
    use crate::refractive_index::{RefrIndexConst, refr_index_vaccuum};
    use crate::{joule, nanometer, percent};
    use crate::{
        light::spectrum_helper::{
            create_he_ne_spec, create_nd_glass_spec, create_nir_spec, create_visible_spec,
        },
        utils::test_helper::helper::check_logs,
    };
    use approx::{AbsDiffEq, assert_abs_diff_eq, assert_relative_eq};
    use tempfile::NamedTempFile;
    use testing_logger;
    fn prep() -> OpmResult<Spectrum> {
        Spectrum::new(micrometer!(1.0)..micrometer!(4.0), micrometer!(0.5))
    }
    #[test]
    fn test_merge_spectra() -> OpmResult<()> {
        let mut s1 = Spectrum::new(micrometer!(1.0)..micrometer!(4.0), micrometer!(0.5))?;
        let mut s2 = Spectrum::new(micrometer!(5.0)..micrometer!(8.0), micrometer!(0.5))?;
        s1.add_single_peak(micrometer!(1.), 1.)?;
        s2.add_single_peak(micrometer!(5.), 1.)?;

        let merged = merge_spectra(Some(s1), Some(s2)).unwrap();

        assert_relative_eq!(merged.average_resolution().value, micrometer!(0.5).value);
        assert_relative_eq!(merged.range().start.value, micrometer!(1.).value);
        assert_relative_eq!(merged.range().end.value, micrometer!(8.).value);
        Ok(())
    }
    #[test]
    fn new() -> OpmResult<()> {
        let s = Spectrum::new(micrometer!(1.0)..micrometer!(4.0), micrometer!(0.5));
        assert!(s.is_ok());
        assert_eq!(
            s.as_ref().unwrap().data.get(),
            &vec![
                (1.0, 0.0),
                (1.5, 0.0),
                (2.0, 0.0),
                (2.5, 0.0),
                (3.0, 0.0),
                (3.5, 0.0),
                (4.0, 0.0)
            ]
        );
        Ok(())
    }
    #[test]
    fn from_csv_ok() -> OpmResult<()> {
        let s = Spectrum::from_csv(Path::new(
            "files_for_testing/spectrum/spec_to_csv_test_01.csv",
        ))?;
        let lambdas = s.lambda_vec();
        assert!(
            lambdas
                .into_iter()
                .zip([500.0E-3, 501.0E-3, 502.0E-3, 503.0E-3, 504.0E-3, 505.0E-3].iter())
                .all(|x| x.0.abs_diff_eq(x.1, f64::EPSILON))
        );
        let datas = s.data_vec();
        assert!(
            datas
                .into_iter()
                .zip(
                    [
                        5.0E-01, 4.981E-01, 4.982E-01, 4.984E-01, 4.996E-01, 5.010E-01
                    ]
                    .iter()
                )
                .all(|x| x.0.abs_diff_eq(x.1, f64::EPSILON))
        );
        Ok(())
    }
    #[test]
    fn from_csv_err() {
        assert!(Spectrum::from_csv(Path::new("wrong_path.csv")).is_err());
        assert!(
            Spectrum::from_csv(Path::new(
                "files_for_testing/spectrum/spec_to_csv_test_02.csv"
            ))
            .is_err()
        );
        assert!(
            Spectrum::from_csv(Path::new(
                "files_for_testing/spectrum/spec_to_csv_test_03.csv"
            ))
            .is_err()
        );
        assert!(
            Spectrum::from_csv(Path::new(
                "files_for_testing/spectrum/spec_to_csv_test_04.csv"
            ))
            .is_err()
        );
    }
    // Helper function to create a temporary file populated with test data.
    // The file will be automatically deleted when the returned NamedTempFile goes out of scope.
    fn create_temp_spec_file(content: &str) -> NamedTempFile {
        let mut file = NamedTempFile::new().expect("Failed to create temporary file");
        file.write_all(content.as_bytes())
            .expect("Failed to write to temporary file");
        file
    }

    #[test]
    fn test_from_csv_legacy_semicolon() {
        // Standard semicolon format (regression test)
        let content = "500.0;50.0\n600.0;100.0";
        let file = create_temp_spec_file(content);

        let result = Spectrum::from_csv(file.path());
        assert!(result.is_ok(), "Failed to parse standard semicolon CSV");
    }

    #[test]
    fn test_from_csv_comprehensive_stresstest() {
        // A comprehensive test containing:
        // Line 1: Standard comma with extreme spaces inside
        // Line 2: Tab separator with Windows style line ending (\r\n)
        // Line 3: Mixed delimiters (space and semicolon) with trailing whitespace
        // Line 4: Scientific notation with mixed tabs and spaces
        let content = "500.0                ,         50.0\r\n\
                       600.0\t100.0\n\
                       700.0 ; 85.5   \r\n\
                       8.0E2 \t , \t 9.0e1";

        let file = create_temp_spec_file(content);
        let result = Spectrum::from_csv(file.path());

        assert!(
            result.is_ok(),
            "Failed comprehensive stress test with mixed delimiters, line endings, and whitespace"
        );

        // Verify the content was parsed correctly into 4 distinct data points
        let spec = result.unwrap();
        assert_eq!(spec.data.len(), 4);
    }

    #[test]
    fn test_from_csv_mixed_whitespace_and_empty_lines() {
        // Testing consecutive spaces, mixed delimiters, and trailing empty lines
        let content = "500.0,   50.0\n\n600.0 \t ; 100.0\n   \n";
        let file = create_temp_spec_file(content);

        let result = Spectrum::from_csv(file.path());
        assert!(
            result.is_ok(),
            "Failed to handle mixed whitespace and empty lines gracefully"
        );
    }

    #[test]
    fn test_from_csv_exponential_notation() {
        // Testing scientific/exponential notation for float values
        let content = "5.0E2;5.0E1\n6.0e2;1.0e2";
        let file = create_temp_spec_file(content);

        let result = Spectrum::from_csv(file.path());
        assert!(result.is_ok(), "Failed to parse exponential float notation");
    }

    #[test]
    fn test_from_csv_invalid_columns_fail() {
        // Case 1: Too few columns (only 1)
        let content_too_few = "500.0\n600.0;100.0";
        let file_too_few = create_temp_spec_file(content_too_few);
        let result_too_few = Spectrum::from_csv(file_too_few.path());
        assert!(
            result_too_few.is_err(),
            "Expected error for missing column, but parsed successfully"
        );

        // Case 2: Too many columns (3 columns)
        let content_too_many = "500.0;50.0;extra_token\n600.0;100.0";
        let file_too_many = create_temp_spec_file(content_too_many);
        let result_too_many = Spectrum::from_csv(file_too_many.path());
        assert!(
            result_too_many.is_err(),
            "Expected error for extra column, but parsed successfully"
        );
    }

    #[test]
    fn test_from_csv_invalid_parse_fail() {
        // Testing alphabetical strings that cannot be parsed into f64
        let content = "wavelength;transmission\n500.0;50.0";
        let file = create_temp_spec_file(content);

        let result = Spectrum::from_csv(file.path());
        assert!(
            result.is_err(),
            "Expected parsing error due to text header, but it passed"
        );
    }
    #[test]
    fn from_laser_lines_single() -> OpmResult<()> {
        let s = Spectrum::from_laser_lines(&EnergyLaserLines::new(
            vec![(micrometer!(1.0), joule!(1.0))],
            nanometer!(1.0),
        )?)?;
        assert_eq!(s.total_energy(), 1.0);
        assert_abs_diff_eq!(s.data[0].0, 1.0);
        assert_abs_diff_eq!(s.data[1].0, 1.001);
        assert_abs_diff_eq!(s.data[0].1, 1000.0, epsilon = 1.0E-9);
        assert_abs_diff_eq!(s.data[1].1, 0.0);
        Ok(())
    }
    #[test]
    fn from_laser_lines_double() -> OpmResult<()> {
        let s = Spectrum::from_laser_lines(&EnergyLaserLines::new(
            vec![
                (micrometer!(1.0), joule!(1.0)),
                (micrometer!(1.010), joule!(0.5)),
            ],
            nanometer!(1.0),
        )?)?;
        assert_abs_diff_eq!(s.total_energy(), 1.5, epsilon = 1.0E-9);
        assert_abs_diff_eq!(s.data[0].0, 1.0);
        assert_abs_diff_eq!(s.data[0].1, 1000.0, epsilon = 1.0E-9);
        assert_abs_diff_eq!(s.data[1].0, 1.001);
        assert_abs_diff_eq!(s.data[1].1, 0.0);
        assert_abs_diff_eq!(s.data[2].0, 1.002);
        assert_abs_diff_eq!(s.data[2].1, 0.0);
        assert_abs_diff_eq!(s.data[10].0, 1.010);
        assert_abs_diff_eq!(s.data[10].1, 500.0, epsilon = 1.0E-9);
        assert_abs_diff_eq!(s.data[11].0, 1.011);
        assert_abs_diff_eq!(s.data[11].1, 0.0);
        Ok(())
    }
    #[test]
    fn visible_spectrum() -> OpmResult<()> {
        let s = create_visible_spec()?;
        assert_eq!(s.lambda_vec().first().unwrap(), &0.38);
        assert_abs_diff_eq!(s.lambda_vec().last().unwrap(), &0.750);
        Ok(())
    }
    #[test]
    fn nir_spec() -> OpmResult<()> {
        assert_eq!(create_nir_spec()?.lambda_vec().first().unwrap(), &0.8);
        Ok(())
    }
    #[test]
    fn nd_glass_spec() -> OpmResult<()> {
        let s = create_nd_glass_spec(1.0)?;
        assert_eq!(s.lambda_vec().first().unwrap(), &0.8);
        assert!(create_nd_glass_spec(-1.0).is_err());
        Ok(())
    }
    #[test]
    fn new_negative_resolution() {
        let s = Spectrum::new(micrometer!(1.0)..micrometer!(4.0), micrometer!(-0.5));
        assert!(s.is_err());
    }
    #[test]
    fn new_wrong_range() {
        let s = Spectrum::new(micrometer!(4.0)..micrometer!(1.0), micrometer!(0.5));
        assert!(s.is_err());
    }
    #[test]
    fn new_negative_range() {
        let s = Spectrum::new(micrometer!(-1.0)..micrometer!(4.0), micrometer!(0.5));
        assert!(s.is_err());
    }
    #[test]
    fn range() -> OpmResult<()> {
        let s = prep()?;
        assert_eq!(s.range(), micrometer!(1.0)..micrometer!(4.0));
        Ok(())
    }
    #[test]
    fn estimate_resolution() -> OpmResult<()> {
        assert_eq!(prep()?.average_resolution().get::<micrometer>(), 0.5);
        Ok(())
    }
    #[test]
    fn set_single_peak() -> OpmResult<()> {
        let mut s = prep()?;
        assert!(s.add_single_peak(micrometer!(2.0), 1.0).is_ok());
        assert_eq!(s.data[2].1, 2.0);
        Ok(())
    }
    #[test]
    fn set_single_peak_interpolated() -> OpmResult<()> {
        let mut s = prep()?;
        assert!(s.add_single_peak(micrometer!(2.25), 1.0).is_ok());
        assert_eq!(s.data[2].1, 1.0);
        assert_eq!(s.data[3].1, 1.0);
        Ok(())
    }
    #[test]
    fn set_single_peak_additive() -> OpmResult<()> {
        let mut s = prep()?;
        s.add_single_peak(micrometer!(2.0), 1.0)?;
        s.add_single_peak(micrometer!(2.0), 1.0)?;
        assert_eq!(s.data[2].1, 4.0);
        Ok(())
    }
    #[test]
    fn set_single_peak_interp_additive() -> OpmResult<()> {
        let mut s = prep()?;
        s.add_single_peak(micrometer!(2.0), 1.0)?;
        s.add_single_peak(micrometer!(2.25), 1.0)?;
        assert_eq!(s.data[2].1, 3.0);
        assert_eq!(s.data[3].1, 1.0);
        Ok(())
    }
    #[test]
    fn set_single_peak_lower_bound() -> OpmResult<()> {
        let mut s = prep()?;
        assert!(s.add_single_peak(micrometer!(1.0), 1.0).is_ok());
        assert_eq!(s.data[0].1, 2.0);
        Ok(())
    }
    #[test]
    fn set_single_peak_wrong_params() -> OpmResult<()> {
        testing_logger::setup();
        let mut s = prep()?;
        assert!(s.add_single_peak(micrometer!(0.5), 1.0).is_ok());
        check_logs(
            log::Level::Warn,
            vec!["peak wavelength is not in spectrum range. Spectrum unmodified."],
        );
        assert!(s.add_single_peak(micrometer!(4.0), 1.0).is_ok());
        check_logs(
            log::Level::Warn,
            vec!["peak wavelength is not in spectrum range. Spectrum unmodified."],
        );
        assert!(s.add_single_peak(micrometer!(1.5), -1.0).is_err());
        Ok(())
    }
    #[test]
    fn add_lorentzian() -> OpmResult<()> {
        let mut s = Spectrum::new(micrometer!(1.0)..micrometer!(50.0), micrometer!(0.1))?;
        assert!(
            s.add_lorentzian_peak(micrometer!(25.0), micrometer!(0.5), 2.0)
                .is_ok()
        );
        assert!(s.total_energy().abs_diff_eq(&2.0, 0.1));
        Ok(())
    }
    #[test]
    fn add_lorentzian_wrong_params() -> OpmResult<()> {
        let mut s = prep()?;
        assert!(
            s.add_lorentzian_peak(micrometer!(-5.0), micrometer!(0.5), 2.0)
                .is_err()
        );
        assert!(
            s.add_lorentzian_peak(micrometer!(2.0), micrometer!(-0.5), 2.0)
                .is_err()
        );
        assert!(
            s.add_lorentzian_peak(micrometer!(2.0), micrometer!(0.5), -2.0)
                .is_err()
        );
        Ok(())
    }
    #[test]
    fn total_energy() -> OpmResult<()> {
        let mut s = prep()?;
        s.add_single_peak(micrometer!(2.0), 1.0)?;
        assert_eq!(s.total_energy(), 1.0);
        Ok(())
    }
    #[test]
    fn total_energy_interpolated_peak() -> OpmResult<()> {
        let mut s = Spectrum::new(micrometer!(1.0)..micrometer!(4.0), micrometer!(1.0))?;
        s.add_single_peak(micrometer!(1.5), 1.0)?;
        assert_eq!(s.total_energy(), 1.0);
        Ok(())
    }
    #[test]
    fn get_value() -> OpmResult<()> {
        let mut s = Spectrum::default();
        let data = vec![(1.0, 1.0), (2.0, 2.0), (3.0, 4.0)];
        s.set_data(data)?;
        assert_eq!(s.get_value(&micrometer!(0.9)), None);
        assert_eq!(s.get_value(&micrometer!(1.0)), Some(1.0));
        assert_eq!(s.get_value(&micrometer!(1.2)), Some(1.2));
        assert_eq!(s.get_value(&micrometer!(2.0)), Some(2.0));
        assert_eq!(s.get_value(&micrometer!(2.75)), Some(3.5));
        assert_eq!(s.get_value(&micrometer!(3.0)), Some(4.0));
        assert_eq!(s.get_value(&micrometer!(3.1)), None);
        Ok(())
    }
    #[test]
    fn scale_vertical() -> OpmResult<()> {
        let mut s = Spectrum::new(micrometer!(1.0)..micrometer!(5.0), micrometer!(1.0))?;
        s.add_single_peak(micrometer!(2.5), 1.0)?;
        assert!(s.scale_vertical(&0.5).is_ok());
        assert_eq!(s.data_vec(), vec![0.0, 0.25, 0.25, 0.0, 0.0]);
        Ok(())
    }
    #[test]
    fn scale_vertical2() -> OpmResult<()> {
        let mut s = create_he_ne_spec(1.0)?;
        let s2 = create_he_ne_spec(0.6)?;
        s.scale_vertical(&0.6)?;
        assert_eq!(s.total_energy(), s2.total_energy());
        Ok(())
    }
    #[test]
    fn he_ne_spectrum() -> OpmResult<()> {
        let s = create_he_ne_spec(1.0)?;
        assert_eq!(s.total_energy(), 1.0);
        Ok(())
    }
    #[test]
    fn scale_vertical_negative() -> OpmResult<()> {
        let mut s = prep()?;
        assert!(s.scale_vertical(&-0.5).is_err());
        Ok(())
    }
    /// The integral covers exactly the part of the range that lies within the spectrum, here of a
    /// single slot with the value 0.5.
    #[test]
    fn integral_within() -> OpmResult<()> {
        for ((from, to), (start, end), covered) in [
            ((2.0, 3.0), (4.0, 5.0), 0.0), // range completely to the left
            ((4.0, 5.0), (2.0, 3.0), 0.0), // range completely to the right
            ((2.0, 5.0), (3.0, 4.0), 1.0), // range contains the slot
            ((3.0, 4.0), (1.0, 5.0), 1.0), // range is part of the slot
            ((1.0, 2.0), (1.0, 3.0), 1.0), // range is part of the slot (matching left)
            ((2.0, 3.0), (1.0, 3.0), 1.0), // range is part of the slot (matching right)
            ((1.0, 3.0), (2.0, 4.0), 1.0), // range begins in front of the slot
            ((1.0, 3.0), (2.0, 3.0), 1.0), // range begins in front of the slot (matching right)
            ((3.0, 5.0), (2.0, 4.0), 1.0), // range ends behind the slot
            ((2.0, 5.0), (2.0, 4.0), 2.0), // range ends behind the slot (matching left)
            ((2.0, 3.0), (2.0, 3.0), 1.0), // range matches the slot
        ] {
            let mut spectrum = Spectrum::default();
            spectrum.set_data(vec![(start, 0.5), (end, 0.0)])?;
            let expected = (0.5 * covered, covered);
            assert_eq!(spectrum.integral_within(from, to), expected);
        }
        Ok(())
    }
    #[test]
    fn resample() -> OpmResult<()> {
        let mut s1 = Spectrum::new(micrometer!(1.0)..micrometer!(5.0), micrometer!(1.0))?;
        let mut s2 = Spectrum::new(micrometer!(1.0)..micrometer!(5.0), micrometer!(1.0))?;
        s2.add_single_peak(micrometer!(2.0), 1.0)?;
        s1.resample(&s2);
        assert_eq!(s1.data, s2.data);
        assert_eq!(s1.total_energy(), s2.total_energy());
        Ok(())
    }
    #[test]
    fn resample_delete_old_data() -> OpmResult<()> {
        let mut s1 = Spectrum::new(micrometer!(1.0)..micrometer!(5.0), micrometer!(1.0))?;
        s1.add_single_peak(micrometer!(3.0), 1.0)?;
        let mut s2 = Spectrum::new(micrometer!(1.0)..micrometer!(5.0), micrometer!(1.0))?;
        s2.add_single_peak(micrometer!(2.0), 1.0)?;
        s1.resample(&s2);
        assert_eq!(s1.data, s2.data);
        assert_eq!(s1.total_energy(), s2.total_energy());
        Ok(())
    }
    #[test]
    fn resample_interp() -> OpmResult<()> {
        let mut s1 = Spectrum::new(micrometer!(1.0)..micrometer!(5.0), micrometer!(0.5))?;
        let mut s2 = Spectrum::new(micrometer!(1.0)..micrometer!(6.0), micrometer!(1.0))?;
        s2.add_single_peak(micrometer!(2.0), 1.0)?;
        s1.resample(&s2);
        assert_eq!(s1.total_energy(), s2.total_energy());
        assert!(
            s1.data_vec()
                .iter()
                .zip(vec![0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0])
                .all(|v| (*v.0).abs_diff_eq(&v.1, f64::EPSILON))
        );
        Ok(())
    }
    #[test]
    fn resample_interp2() -> OpmResult<()> {
        let mut s1 = Spectrum::new(micrometer!(1.0)..micrometer!(5.0), micrometer!(1.0))?;
        let mut s2 = Spectrum::new(micrometer!(1.0)..micrometer!(6.0), micrometer!(0.5))?;
        s2.add_single_peak(micrometer!(2.0), 1.0)?;
        s1.resample(&s2);
        assert_eq!(s1.data_vec(), vec![0.0, 1.0, 0.0, 0.0, 0.0]);
        assert_eq!(s1.total_energy(), s2.total_energy());
        Ok(())
    }
    #[test]
    fn resample_right_outside() -> OpmResult<()> {
        let mut s1 = Spectrum::new(micrometer!(1.0)..micrometer!(4.0), micrometer!(1.0))?;
        let mut s2 = Spectrum::new(micrometer!(4.0)..micrometer!(6.0), micrometer!(1.0))?;
        s2.add_single_peak(micrometer!(4.0), 1.0)?;
        s1.resample(&s2);
        assert_eq!(s1.data_vec(), vec![0.0, 0.0, 0.0, 0.0]);
        assert_eq!(s1.total_energy(), 0.0);
        Ok(())
    }
    #[test]
    fn resample_left_outside() -> OpmResult<()> {
        let mut s1 = Spectrum::new(micrometer!(4.0)..micrometer!(6.0), micrometer!(1.0))?;
        let mut s2 = Spectrum::new(micrometer!(1.0)..micrometer!(4.0), micrometer!(1.0))?;
        s2.add_single_peak(micrometer!(2.0), 1.0)?;
        s1.resample(&s2);
        assert_eq!(s1.data_vec(), vec![0.0, 0.0, 0.0]);
        assert_eq!(s1.total_energy(), 0.0);
        Ok(())
    }
    #[test]
    fn add() -> OpmResult<()> {
        let mut s = prep()?;
        s.add_single_peak(micrometer!(1.75), 1.0)?;
        let mut s2 = prep()?;
        s2.add_single_peak(micrometer!(2.25), 0.5)?;
        s.add(&s2);
        assert_eq!(s.data_vec(), vec![0.0, 1.0, 1.5, 0.5, 0.0, 0.0, 0.0]);
        Ok(())
    }
    #[test]
    fn sub() -> OpmResult<()> {
        let mut s = prep()?;
        s.add_single_peak(micrometer!(1.75), 1.0)?;
        let mut s2 = prep()?;
        s2.add_single_peak(micrometer!(2.25), 0.5)?;
        s.sub(&s2);
        assert_eq!(s.data_vec(), vec![0.0, 1.0, 0.5, 0.0, 0.0, 0.0, 0.0]);
        Ok(())
    }
    /// Returns a spectrum of laser lines, given by their wavelengths in nm and their energies in J.
    fn laser_lines(lines: &[(f64, f64)], resolution: f64) -> OpmResult<Spectrum> {
        let lines = lines.iter().map(|(w, e)| (nanometer!(*w), joule!(*e)));
        let lines = EnergyLaserLines::new(lines.collect(), nanometer!(resolution))?;
        Spectrum::from_laser_lines(&lines)
    }
    /// Returns the transmission of a filter with an edge at 600 nm, given from 500 nm to 700 nm.
    ///
    /// # Arguments
    ///
    /// * `edge` - on which side of the edge it transmits more.
    /// * `low`, `high` - its transmission on both sides in percent.
    fn edge_at_600_nm(edge: EdgeFilterType, low: f64, high: f64) -> OpmResult<Spectrum> {
        let filter = EdgeFilter::new(
            edge,
            nanometer!(600.0),
            percent!(low)..percent!(high),
            None,
            nanometer!(500.0)..nanometer!(700.0),
            nanometer!(1.0),
        )?;
        Ok(filter.into())
    }
    /// A slot the provided spectrum does not reach keeps nothing of its old value, on either side.
    #[test]
    fn resample_leaves_nothing_outside_the_provided_spectrum() -> OpmResult<()> {
        let mut s1 = Spectrum::default();
        s1.set_data((1..=6).map(|i| (f64::from(i), 1.0)).collect())?;
        let mut s2 = Spectrum::new(micrometer!(3.0)..micrometer!(4.0), micrometer!(0.5))?;
        s2.add_single_peak(micrometer!(3.0), 1.0)?;
        s1.resample(&s2);
        assert_eq!(s1.data_vec(), vec![0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
        Ok(())
    }
    /// Measured data may hold a wavelength twice. The slot between has no width and so no energy,
    /// whether light is added to it or passes a filter.
    #[test]
    fn a_wavelength_given_twice_holds_no_energy() -> OpmResult<()> {
        let mut twice = Spectrum::default();
        twice.set_data(vec![(0.55, 2.0), (0.56, 1.0), (0.56, 3.0), (0.57, 0.0)])?;
        let energy = twice.total_energy();
        twice.filter(&edge_at_600_nm(EdgeFilterType::ShortPass, 10.0, 90.0)?)?;
        assert_relative_eq!(twice.total_energy(), 0.9 * energy, max_relative = 1e-15);
        twice.add(&laser_lines(&[(560.0, 1.0)], 0.1)?);
        assert_relative_eq!(
            twice.total_energy(),
            0.9f64.mul_add(energy, 1.0),
            max_relative = 3.3e-12
        );
        Ok(())
    }
    /// Two spectra keep their energy when they are merged, whichever of them ends first: one behind
    /// the other, or one within the range of the other and sampled five times finer.
    ///
    /// The common grid may begin a little behind the first line: converting its wavelength to meters
    /// and back rounds it three times by up to 1.1e-16 µm. That is 3.3e-12 of a slot of 1e-4 µm.
    #[test]
    fn merging_keeps_the_energy_of_both_spectra() -> OpmResult<()> {
        let apart = [
            laser_lines(&[(633.0, 1.0)], 0.1)?,
            laser_lines(&[(635.0, 0.5)], 0.1)?,
        ];
        let nested = [
            laser_lines(&[(950.0, 0.3), (1050.0, 0.2)], 0.5)?,
            laser_lines(&[(1020.0, 1.0)], 0.1)?,
        ];
        for [first, second] in [apart, nested] {
            for (a, b) in [(&first, &second), (&second, &first)] {
                let merged = merge_spectra(Some(a.clone()), Some(b.clone())).unwrap();
                assert_relative_eq!(merged.total_energy(), 1.5, max_relative = 3.3e-12);
            }
        }
        Ok(())
    }
    /// A filter does not say how much it transmits outside its range, so light there is an error,
    /// also if only a part of a slot of 0.1 nm lies outside. The light stays as it was then. Slots
    /// without light may lie outside, and the range may end at the very end of a slot.
    #[test]
    fn a_filter_rejects_light_outside_its_range() -> OpmResult<()> {
        let filter = edge_at_600_nm(EdgeFilterType::ShortPass, 10.0, 90.0)?;
        let mut on_a_wide_grid =
            Spectrum::new(nanometer!(400.0)..nanometer!(800.0), nanometer!(0.5))?;
        on_a_wide_grid.add_single_peak(nanometer!(650.0), 1.0)?;
        for (light, transmitted) in [
            (laser_lines(&[(550.0, 1.0), (650.0, 1.0)], 0.1)?, Some(1.0)),
            (laser_lines(&[(500.0, 1.0)], 0.1)?, Some(0.9)),
            (laser_lines(&[(699.9, 1.0)], 0.1)?, Some(0.1)),
            (on_a_wide_grid, Some(0.1)),
            (laser_lines(&[(499.95, 1.0)], 0.1)?, None),
            (laser_lines(&[(699.95, 1.0)], 0.1)?, None),
            (laser_lines(&[(400.0, 1.0), (650.0, 1.0)], 0.1)?, None),
            (laser_lines(&[(650.0, 1.0), (1053.0, 1.0)], 0.1)?, None),
        ] {
            let mut rest = light.clone();
            let reflected = rest.split_by_spectrum(&filter);
            if let Some(transmitted) = transmitted {
                let expected = light.total_energy() - transmitted;
                assert_relative_eq!(rest.total_energy(), transmitted, max_relative = 1e-12);
                assert_relative_eq!(reflected?.total_energy(), expected, max_relative = 1e-12);
            } else {
                let error = reflected.unwrap_err().to_string();
                assert!(error.contains("500.00 nm to 700.00 nm"), "{error}");
                assert_eq!(rest, light);
            }
        }
        Ok(())
    }
    /// Where a beam splitter transmits everything, it reflects nothing at all, not even by rounding.
    /// Any rest would count as light, and a filter behind it would reject it outside its range. Lines
    /// whose slots of 0.01 nm to 1 nm end where the transmission does are no exception, although
    /// rounding puts many of these ends a little behind it.
    #[test]
    fn a_fully_transmitted_line_leaves_no_reflected_light() -> OpmResult<()> {
        let longpass = edge_at_600_nm(EdgeFilterType::LongPass, 0.0, 100.0)?;
        for i in 1..=100 {
            let inside = (610.0 + 0.77 * f64::from(i), 0.1);
            let width = 0.01 * f64::from(i);
            for (wavelength, width) in [inside, (700.0 - width, width)] {
                let mut line = laser_lines(&[(wavelength, 1.0)], width)?;
                let reflected = line.split_by_spectrum(&longpass)?;
                assert_eq!(reflected.total_energy(), 0.0, "{wavelength} nm");
            }
        }
        Ok(())
    }
    #[test]
    fn serialize() -> OpmResult<()> {
        let s = prep()?;
        let s_ron =
            ron::ser::to_string_pretty(&s, ron::ser::PrettyConfig::new().new_line("\n")).unwrap();
        assert_eq!(
            s_ron,
            "(
    data: (
        values: [
            (1.0, 0.0),
            (1.5, 0.0),
            (2.0, 0.0),
            (2.5, 0.0),
            (3.0, 0.0),
            (3.5, 0.0),
            (4.0, 0.0),
        ],
    ),
)"
            .to_string()
        );
        Ok(())
    }
    #[test]
    fn deserialize() {
        let s: Spectrum = ron::from_str(
            "(
    data: (
        values: [
            (1.0, 0.1),
            (1.5, 0.2),
            (2.0, 0.3),
            (2.5, 0.4),
            (3.0, 0.5),
            (3.5, 0.6),
        ],
    ),
)",
        )
        .unwrap();
        assert_eq!(
            s.data.get(),
            &vec![
                (1.0, 0.1),
                (1.5, 0.2),
                (2.0, 0.3),
                (2.5, 0.4),
                (3.0, 0.5),
                (3.5, 0.6)
            ]
        );
    }
    #[test]
    fn debug() -> OpmResult<()> {
        let s = Spectrum::new(micrometer!(1.0)..micrometer!(4.0), micrometer!(1.0))?;
        assert_eq!(
            format!("{:?}", s),
            "1000.00 nm -> 0\n2000.00 nm -> 0\n3000.00 nm -> 0\n4000.00 nm -> 0\n"
        );
        Ok(())
    }
    #[test]
    fn split_by_spectrum() -> OpmResult<()> {
        let edge_filter = EdgeFilter::new(
            EdgeFilterType::LongPass,
            nanometer!(1000.0),
            percent!(0.0)..percent!(100.0),
            Some(nanometer!(0.4)),
            nanometer!(900.0)..nanometer!(1100.0),
            nanometer!(0.2),
        )?;
        let longpass = SpectralFilterBuilder::EdgeFilter(edge_filter).build()?;
        let mut input_laser = Spectrum::from_laser_lines(&EnergyLaserLines::new(
            vec![(nanometer!(1050.0), joule!(100.0))],
            nanometer!(5.0),
        )?)?;
        let split_spectrum = input_laser.split_by_spectrum(&longpass)?;
        assert_abs_diff_eq!(input_laser.total_energy(), 100.0);
        assert_abs_diff_eq!(split_spectrum.total_energy(), 0.0);
        Ok(())
    }
    #[test]
    fn split_by_spectrum_at_longpass_edge() -> OpmResult<()> {
        let edge_filter = EdgeFilter::new(
            EdgeFilterType::LongPass,
            nanometer!(1000.0),
            percent!(0.0)..percent!(100.0),
            Some(nanometer!(1.0)),
            nanometer!(900.0)..nanometer!(1100.0),
            nanometer!(0.2),
        )?;
        let longpass = SpectralFilterBuilder::EdgeFilter(edge_filter).build()?;
        let mut input_laser = Spectrum::from_laser_lines(&EnergyLaserLines::new(
            vec![(nanometer!(1000.0), joule!(100.0))],
            nanometer!(0.2),
        )?)?;
        let split_spectrum = input_laser.split_by_spectrum(&longpass)?;
        assert_abs_diff_eq!(input_laser.total_energy(), 50.0, epsilon = 1.0e-8);
        assert_abs_diff_eq!(split_spectrum.total_energy(), 50.0, epsilon = 1.0e-8);
        Ok(())
    }
    /// A separator transmitting below 1000 nm, between 500 nm and 1500 nm.
    fn short_pass_separator() -> OpmResult<SplittingConfig> {
        Ok(SplittingConfig::Spectrum(
            EdgeFilter::new(
                EdgeFilterType::ShortPass,
                nanometer!(1000.0),
                percent!(0.0)..percent!(100.0),
                None,
                nanometer!(500.0)..nanometer!(1500.0),
                nanometer!(1.0),
            )?
            .into(),
        ))
    }
    /// A coating splits each wavelength by its own reflectivity: a short pass separator reflects
    /// the line above its edge and transmits the one below.
    #[test]
    fn split_by_coating_splits_each_wavelength_by_its_own_reflectivity() -> OpmResult<()> {
        let mut spectrum = Spectrum::from_laser_lines(&EnergyLaserLines::new(
            vec![
                (nanometer!(950.0), joule!(1.0)),
                (nanometer!(1050.0), joule!(1.0)),
            ],
            nanometer!(1.0),
        )?)?;
        let vacuum = refr_index_vaccuum();
        let reflected = spectrum.split_by_coating(&short_pass_separator()?, &vacuum, &vacuum)?;
        for (part, line) in [(&reflected, 1050.0), (&spectrum, 950.0)] {
            assert_abs_diff_eq!(part.total_energy(), 1.0, epsilon = 1.0e-8);
            let peak = part.peak_wavelength().expect("a peak is left");
            assert_abs_diff_eq!(peak.get::<nanometer>(), line, epsilon = 1.0e-6);
        }
        Ok(())
    }
    /// An uncoated surface splits by the Fresnel reflectivity of the indices on its two sides:
    /// 4 % from vacuum into an index of 1.5.
    #[test]
    fn split_by_coating_takes_the_indices_on_both_sides() -> OpmResult<()> {
        let mut spectrum = create_he_ne_spec(1.0)?;
        let glass = RefractiveIndexType::Const(RefrIndexConst::new(1.5)?);
        let reflected = spectrum.split_by_coating(&Fresnel, &refr_index_vaccuum(), &glass)?;
        assert_abs_diff_eq!(reflected.total_energy(), 0.04, epsilon = 1.0e-12);
        assert_abs_diff_eq!(spectrum.total_energy(), 0.96, epsilon = 1.0e-12);
        Ok(())
    }
    /// A coating that states no reflectivity at a wavelength of the spectrum fails.
    #[test]
    fn split_by_coating_fails_where_the_coating_states_no_reflectivity() -> OpmResult<()> {
        let mut spectrum = Spectrum::from_laser_lines(&EnergyLaserLines::new(
            vec![(nanometer!(1600.0), joule!(1.0))],
            nanometer!(1.0),
        )?)?;
        let vacuum = refr_index_vaccuum();
        assert!(
            spectrum
                .split_by_coating(&short_pass_separator()?, &vacuum, &vacuum)
                .is_err()
        );
        Ok(())
    }
}
