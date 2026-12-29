//! Migration from OPM file format version 1 to version 2.
//!
//! Uses [`super::migrate_top_level_field`] and [`super::migrate_node_props`] to deserialize only
//! the changed fields into typed legacy `serde` structs (with `#[serde(deny_unknown_fields)]`),
//! convert on the data level, and re-serialize while leaving every untouched field and node
//! byte-for-byte intact.
//!
//! Changes covered by v1 -> v2:
//! - Optional `placing_pass_inverted` field on nodes (`#[serde(default)]`, no rewrite needed).
//! - Unified `EnergyDataBuilder`: legacy `LaserLines` and `FromFile` variants inside
//!   `AnalyzerType::Energy` are converted to `SpectralDist`.
//! - Unified `IdealFilter`: legacy `"filter type builder"` property is folded into `"surface"`
//!   as `CoatingType::Separator(SplittingConfigBuilder)` (preserving any existing `lidt`).

use super::{migrate_node_props, migrate_top_level_field, opm_ron_extensions, raw_field};
use crate::error::{OpmResult, OpossumError};
use indexmap::IndexMap;
use ron::value::RawValue;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

const DEFAULT_ENERGY_FROM_FILE_TOTAL_J: f64 = 1.0;
const DEFAULT_ENERGY_FROM_FILE_RESOLUTION_M: f64 = 1.0e-10;

// ---------------------------------------------------------------------------
// Legacy / target serde types for `analyzers` (`EnergyDataBuilder` unification)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnalyzerInfoV1 {
    analyzer_type: Box<RawValue>,
    #[serde(default, with = "raw_field")]
    name: Option<Box<RawValue>>,
    #[serde(default, with = "raw_field")]
    gui_position: Option<Box<RawValue>>,
    #[serde(default, with = "raw_field")]
    pump_scenarios: Option<Box<RawValue>>,
}

#[derive(Serialize)]
struct AnalyzerInfoV2 {
    analyzer_type: AnalyzerTypeOut,
    #[serde(skip_serializing_if = "Option::is_none", with = "raw_field")]
    name: Option<Box<RawValue>>,
    #[serde(skip_serializing_if = "Option::is_none", with = "raw_field")]
    gui_position: Option<Box<RawValue>>,
    #[serde(skip_serializing_if = "Option::is_none", with = "raw_field")]
    pump_scenarios: Option<Box<RawValue>>,
}

/// Output representation of `analyzer_type`: migrated `Energy` is serialized typed, while
/// untouched analyzer variants (`RayTrace`, `GhostFocus`, etc.) pass through verbatim as raw RON.
#[derive(Serialize)]
#[serde(untagged)]
enum AnalyzerTypeOut {
    Migrated(EnergyAnalyzerV2),
    Untouched(Box<RawValue>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
enum EnergyAnalyzerV1 {
    Energy(EnergyConfigV1),
}

#[derive(Serialize)]
enum EnergyAnalyzerV2 {
    Energy(EnergyConfigV2),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EnergyConfigV1 {
    #[serde(default)]
    source_map: IndexMap<Uuid, EnergyDataBuilderV1>,
}

#[derive(Serialize)]
struct EnergyConfigV2 {
    source_map: IndexMap<Uuid, EnergyDataBuilderV2>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
enum EnergyDataBuilderV1 {
    Raw { data: Box<RawValue> },
    FromFile(SpectrumFileV1),
    LaserLines(EnergyLaserLinesV1),
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SpectrumFileV1 {
    f_path: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EnergyLaserLinesV1 {
    lines: ValidatedVecV1,
    spectral_resolution: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ValidatedVecV1 {
    values: Vec<(f64, f64)>,
}

#[derive(Serialize)]
enum EnergyDataBuilderV2 {
    Raw { data: Box<RawValue> },
    SpectralDist(EnergySpectralDistV2),
}

#[derive(Serialize)]
struct EnergySpectralDistV2 {
    spect_dist: SpecDistTypeV2,
    total_energy: f64,
    spectral_resolution: f64,
}

#[derive(Serialize)]
enum SpecDistTypeV2 {
    LaserLines(Vec<(f64, f64)>),
    FromFile(SpectrumFileV1),
}

// ---------------------------------------------------------------------------
// Legacy / target serde types for `"ideal filter"` props
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
enum FilterTypeBuilderPropV1 {
    FilterTypeBuilder(FilterTypeBuilderV1),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
enum FilterTypeBuilderV1 {
    Constant(FilterConstV1),
    Spectrum(Box<RawValue>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FilterConstV1 {
    transmission: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
enum SurfaceConfigPropV1 {
    SurfaceConfig(SurfaceConfigV1),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SurfaceConfigV1 {
    #[serde(default, with = "raw_field")]
    #[allow(dead_code)]
    coating: Option<Box<RawValue>>,
    #[serde(default, with = "raw_field")]
    lidt: Option<Box<RawValue>>,
}

#[derive(Serialize)]
enum SurfaceConfigPropV2 {
    SurfaceConfig(SurfaceConfigV2),
}

#[derive(Serialize)]
struct SurfaceConfigV2 {
    coating: SeparatorCoatingV2,
    #[serde(skip_serializing_if = "Option::is_none", with = "raw_field")]
    lidt: Option<Box<RawValue>>,
}

#[derive(Serialize)]
enum SeparatorCoatingV2 {
    Separator(SplittingConfigBuilderV2),
}

#[derive(Serialize)]
enum SplittingConfigBuilderV2 {
    FixedRatio(f64),
    Spectrum(Box<RawValue>),
}

#[derive(Serialize)]
#[serde(untagged)]
enum PropValueOut {
    MigratedSurface(SurfaceConfigPropV2),
    Untouched(Box<RawValue>),
}

fn migrate_energy_builder(builder: EnergyDataBuilderV1) -> OpmResult<EnergyDataBuilderV2> {
    match builder {
        EnergyDataBuilderV1::Raw { data } => Ok(EnergyDataBuilderV2::Raw { data }),
        EnergyDataBuilderV1::FromFile(spec_file) => Ok(EnergyDataBuilderV2::SpectralDist(
            EnergySpectralDistV2 {
                spect_dist: SpecDistTypeV2::FromFile(spec_file),
                total_energy: DEFAULT_ENERGY_FROM_FILE_TOTAL_J,
                spectral_resolution: DEFAULT_ENERGY_FROM_FILE_RESOLUTION_M,
            },
        )),
        EnergyDataBuilderV1::LaserLines(ll) => {
            if ll.lines.values.is_empty() {
                return Err(OpossumError::OpmDocument(
                    "Legacy Energy LaserLines entry has an empty `values` list".into(),
                ));
            }
            let total_energy: f64 = ll.lines.values.iter().map(|(_, energy)| *energy).sum();
            Ok(EnergyDataBuilderV2::SpectralDist(EnergySpectralDistV2 {
                spect_dist: SpecDistTypeV2::LaserLines(ll.lines.values),
                total_energy,
                spectral_resolution: ll.spectral_resolution,
            }))
        }
    }
}

fn migrate_analyzer_type(raw: Box<RawValue>) -> OpmResult<AnalyzerTypeOut> {
    let trimmed = raw.get_ron().trim_start();
    // Only open `Energy(...)` variants; all other analyzer variants pass through untouched.
    if !trimmed.starts_with("Energy")
        || trimmed["Energy".len()..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Ok(AnalyzerTypeOut::Untouched(raw));
    }

    let options = ron::Options::default().with_default_extension(opm_ron_extensions());
    let EnergyAnalyzerV1::Energy(config_v1) =
        options.from_str::<EnergyAnalyzerV1>(trimmed).map_err(|e| {
            OpossumError::OpmDocument(format!("failed to parse legacy Energy analyzer: {e}"))
        })?;

    let mut migrated_map = IndexMap::with_capacity(config_v1.source_map.len());
    for (uuid, builder_v1) in config_v1.source_map {
        migrated_map.insert(uuid, migrate_energy_builder(builder_v1)?);
    }

    Ok(AnalyzerTypeOut::Migrated(EnergyAnalyzerV2::Energy(
        EnergyConfigV2 {
            source_map: migrated_map,
        },
    )))
}

fn migrate_ideal_filter_props(
    mut props: IndexMap<String, Box<RawValue>>,
) -> OpmResult<IndexMap<String, PropValueOut>> {
    let Some(ftb_raw) = props.shift_remove("filter type builder") else {
        return Ok(props
            .into_iter()
            .map(|(k, v)| (k, PropValueOut::Untouched(v)))
            .collect());
    };

    let options = ron::Options::default().with_default_extension(opm_ron_extensions());
    let FilterTypeBuilderPropV1::FilterTypeBuilder(ftb_v1) = options
        .from_str::<FilterTypeBuilderPropV1>(ftb_raw.get_ron())
        .map_err(|e| {
            OpossumError::OpmDocument(format!(
                "failed to parse legacy `filter type builder` property: {e}"
            ))
        })?;

    let splitting_v2 = match ftb_v1 {
        FilterTypeBuilderV1::Constant(c) => SplittingConfigBuilderV2::FixedRatio(c.transmission),
        FilterTypeBuilderV1::Spectrum(s) => SplittingConfigBuilderV2::Spectrum(s),
    };

    // Preserve any LIDT from an existing `"surface"` property.
    let existing_lidt = if let Some(surface_raw) = props.shift_remove("surface") {
        let SurfaceConfigPropV1::SurfaceConfig(sc) = options
            .from_str::<SurfaceConfigPropV1>(surface_raw.get_ron())
            .map_err(|e| {
                OpossumError::OpmDocument(format!(
                    "failed to parse legacy ideal filter `surface` property: {e}"
                ))
            })?;
        sc.lidt
    } else {
        None
    };

    let mut out: IndexMap<String, PropValueOut> = props
        .into_iter()
        .map(|(k, v)| (k, PropValueOut::Untouched(v)))
        .collect();
    out.insert(
        "surface".into(),
        PropValueOut::MigratedSurface(SurfaceConfigPropV2::SurfaceConfig(SurfaceConfigV2 {
            coating: SeparatorCoatingV2::Separator(splitting_v2),
            lidt: existing_lidt,
        })),
    );
    Ok(out)
}

pub fn migrate(file_string: &str) -> OpmResult<String> {
    let migrated_analyzers =
        migrate_top_level_field::<IndexMap<Uuid, AnalyzerInfoV1>, IndexMap<Uuid, AnalyzerInfoV2>>(
            file_string,
            "analyzers",
            |analyzers_v1| {
                let mut analyzers_v2 = IndexMap::with_capacity(analyzers_v1.len());
                for (uuid, info_v1) in analyzers_v1 {
                    analyzers_v2.insert(
                        uuid,
                        AnalyzerInfoV2 {
                            analyzer_type: migrate_analyzer_type(info_v1.analyzer_type)?,
                            name: info_v1.name,
                            gui_position: info_v1.gui_position,
                            pump_scenarios: info_v1.pump_scenarios,
                        },
                    );
                }
                Ok(analyzers_v2)
            },
        )?;

    migrate_node_props::<IndexMap<String, Box<RawValue>>, IndexMap<String, PropValueOut>>(
        &migrated_analyzers,
        "ideal filter",
        migrate_ideal_filter_props,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyzers::AnalyzerType;
    use crate::coatings::{CoatingType, SplittingConfigBuilder};
    use crate::core_optics::OpticNodeExt;
    use crate::distributions::spectral::SpecDistType;
    use crate::geometry::SurfaceGeometry;
    use crate::light::lightdata::energy_data_builder::EnergyDataBuilder;
    use crate::opm_document::OpmDocument;
    use crate::{J_per_cm2, percent};
    use approx::assert_abs_diff_eq;
    use uom::si::{energy::joule, length::nanometer};

    #[test]
    fn migrates_energy_laser_lines_without_touching_raytrace() -> OpmResult<()> {
        let src_id = Uuid::new_v4();
        let energy_id = Uuid::new_v4();
        let raytrace_id = Uuid::new_v4();
        let v1 = format!(
            r#"#![enable(implicit_some)]
#![enable(unwrap_variant_newtypes)]
(
    opm_file_version: 1,
    analyzers: {{
        "{energy_id}": (
            analyzer_type: Energy(
                source_map: {{
                    "{src_id}": LaserLines(
                        lines: (
                            values: [
                                (1.054e-6, 0.5),
                                (5.27e-7, 1.5),
                            ],
                        ),
                        spectral_resolution: 1.0e-10,
                    ),
                }},
            ),
        ),
        "{raytrace_id}": (
            analyzer_type: RayTrace(
                min_energy_per_ray: 1e-12,
                missed_surface_strategy: Stop,
                source_map: {{}},
            ),
        ),
    }},
)"#
        );

        let doc = OpmDocument::from_string(&v1)?;
        assert_eq!(doc.opm_file_version(), 2);

        let analyzers = doc.analyzers();
        let AnalyzerType::Energy(energy_cfg) = analyzers.get(&energy_id).unwrap().analyzer_type()
        else {
            panic!("expected Energy analyzer");
        };
        let EnergyDataBuilder::SpectralDist(dist) = energy_cfg.get_source(&src_id).unwrap() else {
            panic!("expected SpectralDist");
        };
        assert_abs_diff_eq!(dist.total_energy().get::<joule>(), 2.0, epsilon = 1e-12);
        assert_abs_diff_eq!(
            dist.spectral_resolution().get::<nanometer>(),
            0.1,
            epsilon = 1e-12
        );
        assert!(matches!(dist.spect_dist(), SpecDistType::LaserLines(_)));

        assert!(matches!(
            analyzers.get(&raytrace_id).unwrap().analyzer_type(),
            AnalyzerType::RayTrace(_)
        ));
        Ok(())
    }

    #[test]
    fn migrates_energy_from_file_and_preserves_raw() -> OpmResult<()> {
        let src_file_id = Uuid::new_v4();
        let src_raw_id = Uuid::new_v4();
        let energy_id = Uuid::new_v4();
        let v1 = format!(
            r#"#![enable(implicit_some)]
#![enable(unwrap_variant_newtypes)]
(
    opm_file_version: 1,
    analyzers: {{
        "{energy_id}": (
            analyzer_type: Energy(
                source_map: {{
                    "{src_file_id}": FromFile(
                        f_path: "my_spectrum.csv",
                    ),
                    "{src_raw_id}": Raw(
                        data: (
                            values: [
                                (1.054, 1.0),
                            ],
                        ),
                    ),
                }},
            ),
        ),
    }},
)"#
        );

        let doc = OpmDocument::from_string(&v1)?;
        let analyzers = doc.analyzers();
        let AnalyzerType::Energy(energy_cfg) = analyzers.get(&energy_id).unwrap().analyzer_type()
        else {
            panic!("expected Energy analyzer");
        };
        let EnergyDataBuilder::SpectralDist(dist) = energy_cfg.get_source(&src_file_id).unwrap()
        else {
            panic!("expected SpectralDist for FromFile");
        };
        assert!(matches!(dist.spect_dist(), SpecDistType::FromFile(_)));
        assert!(matches!(
            energy_cfg.get_source(&src_raw_id).unwrap(),
            EnergyDataBuilder::Raw(_)
        ));
        Ok(())
    }

    #[test]
    fn migrates_ideal_filter_constant_and_spectral_and_preserves_lidt() -> OpmResult<()> {
        let group_id = Uuid::new_v4();
        let const_filter_id = Uuid::new_v4();
        let spec_filter_id = Uuid::new_v4();
        let v1 = format!(
            r#"#![enable(implicit_some)]
#![enable(unwrap_variant_newtypes)]
(
    opm_file_version: 1,
    scenery: (
        node_type: "group",
        name: "root",
        uuid: "{group_id}",
        graph: (
            nodes: [
                (
                    node_type: "ideal filter",
                    name: "const filter",
                    uuid: "{const_filter_id}",
                    props: {{
                        "filter type builder": FilterTypeBuilder(Constant(
                            transmission: 0.42,
                        )),
                        "optic shape": OpticShape(Bounded(
                            shape: Circle(radius: 0.0125),
                        )),
                        "surface": SurfaceConfig(
                            coating: IdealAR,
                            lidt: 25000.0,
                        ),
                    }},
                ),
                (
                    node_type: "ideal filter",
                    name: "spectral filter",
                    uuid: "{spec_filter_id}",
                    props: {{
                        "filter type builder": FilterTypeBuilder(Spectrum(FromFile("./files_for_testing/spectrum/test_filter.csv"))),
                        "optic shape": OpticShape(Bounded(
                            shape: Circle(radius: 0.0125),
                        )),
                        "surface": SurfaceConfig(
                            coating: IdealAR,
                        ),
                    }},
                ),
            ],
            edges: [],
        ),
    ),
)"#
        );

        let doc = OpmDocument::from_string(&v1)?;
        let const_node = doc.scenery().node(const_filter_id)?;
        let surface_name = const_node.face_name(SurfaceGeometry::FACE)?;
        let sc = const_node.surface_config(&surface_name)?;
        assert_eq!(
            sc.coating(),
            &CoatingType::Separator(SplittingConfigBuilder::FixedRatio(percent!(42.0)))
        );
        assert_eq!(sc.lidt(), J_per_cm2!(2.5));

        let spec_node = doc.scenery().node(spec_filter_id)?;
        let spec_sc = spec_node.surface_config(&spec_node.face_name(SurfaceGeometry::FACE)?)?;
        assert!(matches!(
            spec_sc.coating(),
            CoatingType::Separator(SplittingConfigBuilder::Spectrum(_))
        ));
        Ok(())
    }

    #[test]
    fn rejects_unknown_analyzer_info_field_instead_of_silently_dropping_it() {
        let energy_id = Uuid::new_v4();
        let v1_with_extra = format!(
            r#"#![enable(implicit_some)]
#![enable(unwrap_variant_newtypes)]
(
    opm_file_version: 1,
    analyzers: {{
        "{energy_id}": (
            analyzer_type: Energy(source_map: {{}}),
            unknown_field: 42,
        ),
    }},
)"#
        );
        let err = migrate(&v1_with_extra).unwrap_err().to_string();
        assert!(err.contains("unknown_field"), "unexpected error: {err}");
    }
}
