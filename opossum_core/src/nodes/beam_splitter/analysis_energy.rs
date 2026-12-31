use super::BeamSplitter;
use crate::{
    analyzers::energy::{AnalysisEnergy, EnergyConfig},
    core_optics::NodeAttrExt,
    error::OpmResult,
    light::LightSpectra,
};

impl AnalysisEnergy for BeamSplitter {
    fn analyze(
        &mut self,
        incoming_data: LightSpectra,
        _config: &EnergyConfig,
    ) -> OpmResult<LightSpectra> {
        let (input_port1, input_port2) = if self.passes_inverted() {
            ("out1_trans1_refl2", "out2_trans2_refl1")
        } else {
            ("input_1", "input_2")
        };
        let in1 = incoming_data.get(input_port1);
        let in2 = incoming_data.get(input_port2);
        let (out1_data, out2_data) = self.analyze_energy(in1, in2)?;
        if let Some(out1_data) = out1_data
            && let Some(out2_data) = out2_data
        {
            let (target1, target2) = if self.passes_inverted() {
                ("input_1", "input_2")
            } else {
                ("out1_trans1_refl2", "out2_trans2_refl1")
            };
            Ok(LightSpectra::from([
                (target1.into(), out1_data),
                (target2.into(), out2_data),
            ]))
        } else {
            Ok(LightSpectra::default())
        }
    }
}

#[cfg(test)]
mod test {
    use approx::{AbsDiffEq, assert_abs_diff_eq};

    use crate::{
        analyzers::energy::{AnalysisEnergy, EnergyConfig},
        coatings::SplittingConfigBuilder,
        core_optics::OpticNode,
        error::OpmResult,
        joule,
        light::{LightSpectra, spectrum_helper::create_he_ne_spec},
        nanometer,
        nodes::BeamSplitter,
        percent,
        prelude::{EdgeFilter, EdgeFilterType, EnergyDataBuilder, SpectralFilterBuilder},
    };

    #[test]
    fn analyze_empty_input() -> OpmResult<()> {
        let mut node = BeamSplitter::default();
        let input = LightSpectra::default();
        let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        assert!(output.is_empty());
        Ok(())
    }
    #[test]
    fn analyze_one_input() -> OpmResult<()> {
        let mut node =
            BeamSplitter::new("test", &SplittingConfigBuilder::FixedRatio(percent!(60.0)))?;
        let mut input = LightSpectra::default();
        input.insert("input_1".into(), create_he_ne_spec(1.0)?);
        let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        let energy = output.get("out1_trans1_refl2").unwrap().total_energy();
        assert_eq!(energy, 0.6);
        let energy = output.get("out2_trans2_refl1").unwrap().total_energy();
        assert_eq!(energy, 0.4);
        Ok(())
    }
    #[test]
    fn analyze_two_input_fixed_ratio() -> OpmResult<()> {
        let mut node =
            BeamSplitter::new("test", &SplittingConfigBuilder::FixedRatio(percent!(60.0)))?;
        let mut input = LightSpectra::default();
        input.insert("input_1".into(), create_he_ne_spec(1.0)?);
        input.insert("input_2".into(), create_he_ne_spec(0.5)?);
        let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        let energy_output1 = output.get("out1_trans1_refl2").unwrap().total_energy();
        assert!(energy_output1.abs_diff_eq(&0.8, f64::EPSILON));
        let energy_output2 = output.get("out2_trans2_refl1").unwrap().total_energy();
        assert!(energy_output2.abs_diff_eq(&0.7, f64::EPSILON));
        Ok(())
    }
    #[test]
    fn analyze_one_input_longpass() -> OpmResult<()> {
        let edge_filter = EdgeFilter::new(
            EdgeFilterType::LongPass,
            nanometer!(1000.0),
            percent!(0.0)..percent!(100.0),
            Some(nanometer!(0.4)),
            nanometer!(900.0)..nanometer!(1100.0),
            nanometer!(0.2),
        )?;
        let longpass = SpectralFilterBuilder::EdgeFilter(edge_filter);
        let mut node = BeamSplitter::new("test", &SplittingConfigBuilder::Spectrum(longpass))?;
        let light_data = EnergyDataBuilder::from_laser_lines(
            vec![(nanometer!(1054.0), joule!(100.0))],
            nanometer!(5.0),
        )?;
        let mut input = LightSpectra::default();
        input.insert("input_1".into(), light_data.build()?);
        let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        let s1 = output.get("out1_trans1_refl2").unwrap();
        let s2 = output.get("out2_trans2_refl1").unwrap();
        assert_abs_diff_eq!(s1.total_energy(), 100.0, epsilon = 0.0001);
        assert_abs_diff_eq!(s2.total_energy(), 0.0);
        Ok(())
    }
    #[test]
    fn analyze_inverse() -> OpmResult<()> {
        let mut node =
            BeamSplitter::new("test", &SplittingConfigBuilder::FixedRatio(percent!(60.0)))?;
        node.set_inverted(true)?;
        let mut input = LightSpectra::default();
        input.insert("out1_trans1_refl2".into(), create_he_ne_spec(1.0)?);
        input.insert("out2_trans2_refl1".into(), create_he_ne_spec(0.5)?);
        let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        let energy_output1 = output.get("input_1").unwrap().total_energy();
        let energy_output2 = output.get("input_2").unwrap().total_energy();
        assert_abs_diff_eq!(energy_output1, &0.8);
        assert_abs_diff_eq!(energy_output2, &0.7);
        Ok(())
    }
}
