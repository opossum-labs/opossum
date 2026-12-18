use super::OutlineShapeInput;
use crate::components::node_editor::{
    accordion::AccordionItem,
    inputs::{
        input_components::{LabeledQuantityInput, LabeledSelect, RowedElements},
        select_options_from_enum_iterator,
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use nalgebra::Point2;
use opossum_core::{
    apertures::{Bore, OutlineShape},
    utils::default_from_name::DefaultFromName,
};
use uom::si::f64::{Angle, Length};

const TOOLTIP_OFFSET_X: &str = "Where the axis of the bore crosses the plane of the edge, along x from the \
     axis of the component";
const TOOLTIP_OFFSET_Y: &str = "Where the axis of the bore crosses the plane of the edge, along y from the \
     axis of the component";
const TOOLTIP_ROTATION: &str = "Turn of the cross section of the bore about the axis of the bore; a positive \
     angle turns x towards y";
const TOOLTIP_TILT_DIRECTION: &str = "Direction in the plane of the edge the bore leans towards: 0° = +x, \
     90° = +y, 180° = −x, 270° = −y. It has no effect while the tilt angle is 0°";
const TOOLTIP_TILT_ANGLE: &str = "How far the bore leans from the axis of the component towards the tilt \
     direction, less than 90°; a negative angle leans it the other way.\n\
     To run the bore along the beam: on a mirror turned by a roll of r, \
     direction 90° and angle r; by a pitch of p, direction 180° and angle p";

/// Rebuilds `bore` after mutating its center offset, rotation, or tilt while preserving its shape.
fn update_bore(
    bore: &Bore,
    mutate: impl FnOnce(&mut Point2<Length>, &mut Angle, &mut (Angle, Angle)),
) -> Bore {
    let (mut center, mut rotation, mut tilt) = (bore.center(), bore.rotation(), bore.tilt());
    mutate(&mut center, &mut rotation, &mut tilt);
    Bore::new(bore.shape().clone(), center, rotation).with_tilt(tilt.0, tilt.1)
}

fn bore_input_elements(
    bore: &Bore,
    on_bore_change: EventHandler<Bore>,
    readonly: bool,
) -> Vec<Element> {
    let bore_x = bore.clone();
    let bore_y = bore.clone();
    let bore_rot = bore.clone();
    let bore_tilt_dir = bore.clone();
    let bore_tilt_angle = bore.clone();

    vec![
        rsx! {
            div { title: TOOLTIP_OFFSET_X,
                LabeledQuantityInput::<Length> {
                    id: "boreOffsetXInput".to_string(),
                    label: "Offset x".to_string(),
                    value: bore.center().x,
                    default_unit: "mm",
                    display_mode: UnitDisplayMode::AutoSiPrefix,
                    readonly,
                    onchange: move |val: Length| {
                        on_bore_change.call(update_bore(&bore_x, |center, _, _| center.x = val));
                    },
                }
            }
        },
        rsx! {
            div { title: TOOLTIP_OFFSET_Y,
                LabeledQuantityInput::<Length> {
                    id: "boreOffsetYInput".to_string(),
                    label: "Offset y".to_string(),
                    value: bore.center().y,
                    default_unit: "mm",
                    display_mode: UnitDisplayMode::AutoSiPrefix,
                    readonly,
                    onchange: move |val: Length| {
                        on_bore_change.call(update_bore(&bore_y, |center, _, _| center.y = val));
                    },
                }
            }
        },
        rsx! {
            div { title: TOOLTIP_ROTATION,
                LabeledQuantityInput::<Angle> {
                    id: "boreRotationInput".to_string(),
                    label: "Rotation".to_string(),
                    value: bore.rotation(),
                    default_unit: "°",
                    readonly,
                    onchange: move |val: Angle| {
                        on_bore_change.call(update_bore(&bore_rot, |_, rot, _| *rot = val));
                    },
                }
            }
        },
        rsx! {
            div { title: TOOLTIP_TILT_DIRECTION,
                LabeledQuantityInput::<Angle> {
                    id: "boreTiltDirectionInput".to_string(),
                    label: "Tilt direction".to_string(),
                    value: bore.tilt().0,
                    default_unit: "°",
                    readonly,
                    onchange: move |val: Angle| {
                        on_bore_change.call(update_bore(&bore_tilt_dir, |_, _, tilt| tilt.0 = val));
                    },
                }
            }
        },
        rsx! {
            div { title: TOOLTIP_TILT_ANGLE,
                LabeledQuantityInput::<Angle> {
                    id: "boreTiltAngleInput".to_string(),
                    label: "Tilt angle".to_string(),
                    value: bore.tilt().1,
                    default_unit: "°",
                    readonly,
                    onchange: move |val: Angle| {
                        on_bore_change.call(update_bore(&bore_tilt_angle, |_, _, tilt| tilt.1 = val));
                    },
                }
            }
        },
    ]
}

/// Editor for the bore through a component: a collapsed section with its shape, offset, rotation
/// and tilt. Whether a component has a bore is up to its kind, so the bore can be changed but
/// neither added nor removed.
///
/// Like every other field, an input hands the changed bore on as soon as it is committed (on
/// Enter or when it loses focus); whether the core accepts the outline it makes is up to the
/// caller.
///
/// # Arguments
///
/// * `bore` - the bore shown.
/// * `on_bore_change` - handler receiving the changed bore.
/// * `readonly` - whether the inputs are shown read-only.
#[component]
pub fn BoreEditor(bore: Bore, on_bore_change: EventHandler<Bore>, readonly: bool) -> Element {
    let on_shape_change = EventHandler::new({
        let bore = bore.clone();
        move |shape: OutlineShape| {
            let tilt = bore.tilt();
            on_bore_change
                .call(Bore::new(shape, bore.center(), bore.rotation()).with_tilt(tilt.0, tilt.1));
        }
    });
    let inputs = rsx! {
        LabeledSelect {
            id: "boreShapeSelector",
            label: "Bore",
            options: select_options_from_enum_iterator(bore.shape(), None),
            readonly,
            onchange: move |e: Event<FormData>| {
                if let Some(shape) = OutlineShape::default_from_name(&e.value()) {
                    on_shape_change.call(shape);
                }
            },
        }
        div { class: "accordion-content-wrapper-div border-start",
            OutlineShapeInput {
                shape: bore.shape().clone(),
                on_shape_change,
                readonly,
            }
            RowedElements {
                elements: bore_input_elements(&bore, on_bore_change, readonly),
                num_per_row: 2,
                fixed_cols: true,
            }
        }
    };
    rsx! {
        AccordionItem {
            elements: vec![inputs],
            header: "Bore",
            header_id: "boreEditorHeading",
            parent_id: "boreEditorAccordion",
            content_id: "boreEditorCollapse",
            level: 2,
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use approx::assert_relative_eq;
    use opossum_core::{apertures::CircleShape, degree, meter};
    use uom::si::angle::degree;

    /// Updating offset, rotation, or tilt preserves the bore's shape and all untouched parameters.
    #[test]
    fn a_bore_is_placed_by_its_offset_rotation_and_tilt() {
        let shape = OutlineShape::from(CircleShape::default());
        let bore = Bore::new(shape.clone(), Point2::origin(), degree!(0.0));
        let bore = update_bore(&bore, |center, _, _| center.x = meter!(0.004));
        let bore = update_bore(&bore, |center, _, _| center.y = meter!(-0.003));
        let bore = update_bore(&bore, |_, rotation, _| *rotation = degree!(30.0));
        let bore = update_bore(&bore, |_, _, tilt| tilt.0 = degree!(120.0));
        let bore = update_bore(&bore, |_, _, tilt| tilt.1 = degree!(-10.0));

        assert_eq!(bore.shape(), &shape);
        assert_eq!(bore.center(), meter!(0.004, -0.003));
        assert_relative_eq!(bore.rotation().get::<degree>(), 30.0, max_relative = 1e-12);
        assert_relative_eq!(bore.tilt().0.get::<degree>(), 120.0, max_relative = 1e-12);
        assert_relative_eq!(bore.tilt().1.get::<degree>(), -10.0, max_relative = 1e-12);
    }

    /// Every input of a bore says on hover what it sets: the tilt direction names its angles, the
    /// tilt angle how to run the bore along the beam of a turned mirror.
    #[test]
    fn every_bore_input_says_what_it_sets() {
        for tooltip in [
            TOOLTIP_OFFSET_X,
            TOOLTIP_OFFSET_Y,
            TOOLTIP_ROTATION,
            TOOLTIP_TILT_DIRECTION,
            TOOLTIP_TILT_ANGLE,
        ] {
            assert!(!tooltip.is_empty());
        }
        assert!(TOOLTIP_TILT_DIRECTION.contains("0° = +x"));
        assert!(TOOLTIP_TILT_ANGLE.contains("roll"));
    }
}
