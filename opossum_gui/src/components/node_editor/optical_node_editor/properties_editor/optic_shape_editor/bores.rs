use super::OutlineShapeInput;
use crate::components::node_editor::{
    accordion::AccordionItem,
    inputs::{
        InputParam, IntoInputData, IntoInputDataStrings, SiQuantityKind,
        input_components::{LabeledSelect, RowedInputs},
        select_options_from_enum_iterator,
    },
};
use dioxus::prelude::*;
use opossum_core::{
    apertures::{Bore, OutlineShape},
    degree, meter,
    utils::default_from_name::DefaultFromName,
};
use strum::EnumIter;
use uom::si::angle::degree;

/// Where a bore lies: its offset from the axis, its rotation about its center and its tilt
/// against the axis, as the direction it leans towards and how far (see [`Bore::with_tilt`]).
#[derive(Clone, Copy, PartialEq, Debug, Eq, EnumIter)]
enum BoreParam {
    X,
    Y,
    Rotation,
    TiltDirection,
    TiltAngle,
}

impl From<BoreParam> for InputParam {
    fn from(value: BoreParam) -> Self {
        match value {
            BoreParam::X => Self::SIUnit("Offset x".into(), SiQuantityKind::length()),
            BoreParam::Y => Self::SIUnit("Offset y".into(), SiQuantityKind::length()),
            BoreParam::Rotation => Self::SIUnit("Rotation".into(), SiQuantityKind::Angle),
            BoreParam::TiltDirection => {
                Self::SIUnit("Tilt direction".into(), SiQuantityKind::Angle)
            }
            BoreParam::TiltAngle => Self::SIUnit("Tilt angle".into(), SiQuantityKind::Angle),
        }
    }
}

impl IntoInputDataStrings<Bore> for BoreParam {
    fn create_id_string(&self) -> String {
        format!("bore{self:?}Input")
    }

    fn create_value_string(&self, bore: &Bore) -> String {
        match self {
            Self::X => format!("{}", bore.center().x.value),
            Self::Y => format!("{}", bore.center().y.value),
            Self::Rotation => format!("{}", bore.rotation().get::<degree>()),
            Self::TiltDirection => format!("{}", bore.tilt().0.get::<degree>()),
            Self::TiltAngle => format!("{}", bore.tilt().1.get::<degree>()),
        }
    }

    fn create_tooltip(&self) -> Option<String> {
        Some(
            match self {
                Self::X => {
                    "Where the axis of the bore crosses the plane of the edge, along x from the \
                     axis of the component"
                }
                Self::Y => {
                    "Where the axis of the bore crosses the plane of the edge, along y from the \
                     axis of the component"
                }
                Self::Rotation => {
                    "Turn of the cross section of the bore about the axis of the bore; a positive \
                     angle turns x towards y"
                }
                Self::TiltDirection => {
                    "Direction in the plane of the edge the bore leans towards: 0° = +x, \
                     90° = +y, 180° = −x, 270° = −y. It has no effect while the tilt angle is 0°"
                }
                Self::TiltAngle => {
                    "How far the bore leans from the axis of the component towards the tilt \
                     direction, less than 90°; a negative angle leans it the other way.\n\
                     To run the bore along the beam: on a mirror turned by a roll of r, \
                     direction 90° and angle r; by a pitch of p, direction 180° and angle p"
                }
            }
            .into(),
        )
    }
}

impl IntoInputData<f64, Bore, Bore> for BoreParam {
    fn setter_from_obj(&self) -> impl FnMut(&mut Bore, f64) {
        let param = *self;
        move |bore: &mut Bore, value: f64| {
            let (mut center, mut rotation, mut tilt) =
                (bore.center(), bore.rotation(), bore.tilt());
            match param {
                Self::X => center.x = meter!(value),
                Self::Y => center.y = meter!(value),
                Self::Rotation => rotation = degree!(value),
                Self::TiltDirection => tilt.0 = degree!(value),
                Self::TiltAngle => tilt.1 = degree!(value),
            }
            *bore = Bore::new(bore.shape().clone(), center, rotation).with_tilt(tilt.0, tilt.1);
        }
    }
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
            RowedInputs { inputs: BoreParam::to_input_data_vec(&bore, on_bore_change, readonly) }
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
    use nalgebra::Point2;
    use opossum_core::apertures::CircleShape;
    use strum::IntoEnumIterator;

    /// A bore is shifted in meters, turned and tilted in degrees, each input leaving the shape and
    /// the other values of the bore as they were; the inputs show the values back in those units.
    #[test]
    fn a_bore_is_placed_by_its_offset_rotation_and_tilt() {
        let shape = OutlineShape::from(CircleShape::default());
        let mut bore = Bore::new(shape.clone(), Point2::origin(), degree!(0.0));
        let values = [
            (BoreParam::X, 0.004),
            (BoreParam::Y, -0.003),
            (BoreParam::Rotation, 30.0),
            (BoreParam::TiltDirection, 120.0),
            (BoreParam::TiltAngle, -10.0),
        ];
        for (param, value) in values {
            let mut set = param.setter_from_obj();
            set(&mut bore, value);
        }
        assert_eq!(bore.shape(), &shape);
        assert_eq!(bore.center(), meter!(0.004, -0.003));
        assert_relative_eq!(bore.rotation().get::<degree>(), 30.0, max_relative = 1e-12);
        assert_relative_eq!(bore.tilt().0.get::<degree>(), 120.0, max_relative = 1e-12);
        assert_relative_eq!(bore.tilt().1.get::<degree>(), -10.0, max_relative = 1e-12);
        for (param, shown) in values {
            let value = param.create_value_string(&bore).parse::<f64>().unwrap();
            assert_relative_eq!(value, shown, max_relative = 1e-12);
        }
    }
    /// Every input of a bore says on hover what it sets: the tilt direction names its angles, the
    /// tilt angle how to run the bore along the beam of a turned mirror.
    #[test]
    fn every_bore_input_says_what_it_sets() {
        let tooltip = |param: BoreParam| param.create_tooltip().unwrap_or_default();
        for param in BoreParam::iter() {
            assert!(!tooltip(param).is_empty(), "{param:?} has no tooltip");
        }
        assert!(tooltip(BoreParam::TiltDirection).contains("0° = +x"));
        assert!(tooltip(BoreParam::TiltAngle).contains("roll"));
    }
}
