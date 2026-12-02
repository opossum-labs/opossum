use opossum_core::prelude::*;
use opossum_core::{light::Spectrum, light::spectrum_helper::create_visible_spec};
use opossum_reporter::ReporterResult;
use opossum_reporter::plotting::{Plottable, PltBackEnd};
use std::path::Path;

fn main() -> ReporterResult<()> {
    let mut s = Spectrum::new(nanometer!(400.0)..nanometer!(450.0), nanometer!(0.1))?;
    s.add_lorentzian_peak(nanometer!(415.0), nanometer!(3.2), 2.0)?;

    let mut s2 = Spectrum::new(nanometer!(400.0)..nanometer!(450.0), nanometer!(2.1))?;
    s2.add_lorentzian_peak(nanometer!(430.0), nanometer!(1.2), 0.5)?;
    s.add(&s2);

    let mut s3 = Spectrum::new(nanometer!(400.0)..nanometer!(450.0), nanometer!(0.05))?;
    s3.add_lorentzian_peak(nanometer!(420.0), nanometer!(0.3), 0.02)?;
    s.sub(&s3);
    s.to_plot(
        Path::new("./opossum_core/playground"),
        "spectrum",
        PltBackEnd::SVG,
    )?;

    let s4 = Spectrum::from_csv(Path::new(
        "./opossum_core/files_for_testing/spectrum/NE03B.csv",
    ))?;
    s4.to_plot(
        Path::new("./opossum_core/playground"),
        "ne03b_raw",
        PltBackEnd::SVG,
    )?;
    let mut s5 = create_visible_spec()?;
    s5.resample(&s4);
    s5.to_plot(
        Path::new("./opossum_core/playground"),
        "ne03b",
        PltBackEnd::SVG,
    )?;
    Ok(())
}
