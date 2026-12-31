//! Integration tests mounting `QuantityInput` and `QuantityDisplay` inside a Dioxus `VirtualDom`.

use dioxus::dioxus_core::{
    AttributeValue, DynamicNode, ElementId, Event as CoreEvent, NoOpMutations, ScopeId,
    TemplateAttribute, TemplateNode, VNode, WriteMutations,
};
use dioxus::html::{
    AnimationData, CancelData, ClipboardData, CompositionData, DragData, FileData, FocusData,
    FormData, FormValue, HasFileData, HasFocusData, HasFormData, HtmlEventConverter, ImageData,
    KeyboardData, MediaData, MountedData, MouseData, PlatformEventData, PointerData, ResizeData,
    ScrollData, SelectionData, ToggleData, TouchData, TransitionData, VisibleData, WheelData,
    set_event_converter,
};
use dioxus::prelude::*;
use dioxus_uom_input::{QuantityDisplay, QuantityInput, UnitDisplayMode};
use std::any::Any;
use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::rc::Rc;
use uom::si::f64::{Length, RadiantExposure};
use uom::si::length::{meter, millimeter};
use uom::si::radiant_exposure::joule_per_square_centimeter;

#[derive(Clone, Default)]
struct TestHandles {
    length: Rc<Cell<Option<Signal<Length>>>>,
    auto_length: Rc<Cell<Option<Signal<Length>>>>,
    fluence: Rc<Cell<Option<Signal<RadiantExposure>>>>,
    readonly: Rc<Cell<Option<Signal<bool>>>>,
}

impl PartialEq for TestHandles {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.length, &other.length)
            && Rc::ptr_eq(&self.auto_length, &other.auto_length)
            && Rc::ptr_eq(&self.fluence, &other.fluence)
            && Rc::ptr_eq(&self.readonly, &other.readonly)
    }
}

#[component]
fn TestHarness(handles: TestHandles) -> Element {
    let mut length = use_signal(|| Length::new::<millimeter>(500.0));
    let mut auto_length = use_signal(|| Length::new::<meter>(2500.0));
    let mut fluence = use_signal(|| RadiantExposure::new::<joule_per_square_centimeter>(2.5));
    let readonly = use_signal(|| false);

    handles.length.set(Some(length));
    handles.auto_length.set(Some(auto_length));
    handles.fluence.set(Some(fluence));
    handles.readonly.set(Some(readonly));

    rsx! {
        div {
            QuantityInput::<Length> {
                id: "len-input".to_string(),
                value: length,
                onchange: move |v| length.set(v),
                default_unit: "mm",
                decimals: Some(3),
                readonly: *readonly.read(),
                class: "form-control".to_string(),
            }
            QuantityInput::<Length> {
                id: "auto-len-input".to_string(),
                value: auto_length,
                onchange: move |v| auto_length.set(v),
                default_unit: "m",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                decimals: Some(3),
            }
            QuantityInput::<RadiantExposure> {
                id: "fluence-input".to_string(),
                value: fluence,
                onchange: move |v| fluence.set(v),
                default_unit: "J/cm²",
                decimals: Some(3),
            }
            QuantityDisplay::<RadiantExposure> { value: fluence, unit: "mJ/mm²", decimals: Some(2) }
        }
    }
}

/// Serializes the rendered `VirtualDom` tree into an HTML string.
fn render_dom_to_html(dom: &VirtualDom) -> String {
    let mut out = String::new();
    let mut next_scope_id = 1usize;
    let root = dom.base_scope().root_node();
    render_vnode(dom, root, &mut next_scope_id, &mut out);
    out
}

fn render_vnode(dom: &VirtualDom, vnode: &VNode, next_scope_id: &mut usize, out: &mut String) {
    for root in vnode.template.roots {
        render_template_node(dom, vnode, root, next_scope_id, out);
    }
}

fn render_template_node(
    dom: &VirtualDom,
    vnode: &VNode,
    node: &TemplateNode,
    next_scope_id: &mut usize,
    out: &mut String,
) {
    match node {
        TemplateNode::Element {
            tag,
            attrs,
            children,
            ..
        } => {
            let _ = write!(out, "<{tag}");
            for attr in *attrs {
                match attr {
                    TemplateAttribute::Static { name, value, .. } => {
                        let _ = write!(out, r#" {name}="{value}""#);
                    }
                    TemplateAttribute::Dynamic { id } => {
                        if let Some(dyn_attrs) = vnode.dynamic_attrs.get(*id) {
                            for dyn_attr in dyn_attrs {
                                match &dyn_attr.value {
                                    AttributeValue::Text(val) => {
                                        let _ = write!(out, r#" {}="{val}""#, dyn_attr.name);
                                    }
                                    AttributeValue::Bool(true) => {
                                        let _ = write!(out, " {}", dyn_attr.name);
                                    }
                                    AttributeValue::Int(val) => {
                                        let _ = write!(out, r#" {}="{val}""#, dyn_attr.name);
                                    }
                                    AttributeValue::Float(val) => {
                                        let _ = write!(out, r#" {}="{val}""#, dyn_attr.name);
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }
            out.push('>');

            if *tag != "input" {
                for child in *children {
                    render_template_node(dom, vnode, child, next_scope_id, out);
                }
                let _ = write!(out, "</{tag}>");
            }
        }
        TemplateNode::Text { text } => out.push_str(text),
        TemplateNode::Dynamic { id } => {
            if let Some(dyn_node) = vnode.dynamic_nodes.get(*id) {
                match dyn_node {
                    DynamicNode::Text(vtext) => out.push_str(&vtext.value),
                    DynamicNode::Component(_) => {
                        let scope_id = ScopeId(*next_scope_id);
                        *next_scope_id += 1;
                        if let Some(scope) = dom.get_scope(scope_id) {
                            render_vnode(dom, scope.root_node(), next_scope_id, out);
                        }
                    }
                    DynamicNode::Fragment(nodes) => {
                        for child in nodes {
                            render_vnode(dom, child, next_scope_id, out);
                        }
                    }
                    DynamicNode::Placeholder(_) => {}
                }
            }
        }
    }
}

#[test]
fn virtual_dom_renders_initial_quantities_and_units() {
    let handles = TestHandles::default();
    let mut dom = VirtualDom::new_with_props(TestHarness, TestHarnessProps { handles });
    dom.rebuild_in_place();
    dom.render_immediate(&mut NoOpMutations);

    let html = render_dom_to_html(&dom);

    assert!(
        html.contains(r#"initial_value="500 mm""#),
        "expected initial length formatted as '500 mm', got: {html}"
    );
    assert!(
        html.contains("uom-input form-control"),
        "expected semantic and custom CSS classes, got: {html}"
    );
    assert!(
        html.contains(r#"initial_value="2.5 km""#),
        "expected AutoSiPrefix to render 2500 m as '2.5 km', got: {html}"
    );
    assert!(
        html.contains(r#"style="text-align: right;""#),
        "expected right-aligned text style on input and display elements, got: {html}"
    );
    assert!(
        html.contains(r#"<span class="uom-display" style="text-align: right;">25 mJ/mm²</span>"#),
        "expected QuantityDisplay to convert 2.5 J/cm² to '25 mJ/mm²', got: {html}"
    );
}

#[test]
fn virtual_dom_reacts_to_external_signal_and_readonly_updates() {
    let handles = TestHandles::default();
    let mut dom = VirtualDom::new_with_props(
        TestHarness,
        TestHarnessProps {
            handles: handles.clone(),
        },
    );
    dom.rebuild_in_place();
    dom.render_immediate(&mut NoOpMutations);

    // 1. Update external Length signal while unfocused
    let mut len_sig = handles.length.get().expect("length signal initialized");
    len_sig.set(Length::new::<millimeter>(125.5));

    // 2. Update external Fluence signal (10 J/cm² == 100 mJ/mm²)
    let mut fluence_sig = handles.fluence.get().expect("fluence signal initialized");
    fluence_sig.set(RadiantExposure::new::<joule_per_square_centimeter>(10.0));

    // 3. Toggle readonly flag dynamically
    let mut ro_sig = handles.readonly.get().expect("readonly signal initialized");
    ro_sig.set(true);

    dom.render_immediate(&mut NoOpMutations);
    let html = render_dom_to_html(&dom);

    assert!(
        html.contains(r#"initial_value="125.5 mm""#),
        "expected updated length '125.5 mm', got: {html}"
    );
    assert!(
        html.contains("uom-input--readonly"),
        "expected readonly modifier class after toggle, got: {html}"
    );
    assert!(
        html.contains(r#"<span class="uom-display" style="text-align: right;">100 mJ/mm²</span>"#),
        "expected updated QuantityDisplay '100 mJ/mm²', got: {html}"
    );
}

/// Captures `set_attribute` mutations and tracks element IDs by `id` attribute.
#[derive(Default)]
struct MutationRecorder {
    element_by_id: HashMap<String, ElementId>,
    set_attributes: Vec<(ElementId, String, String)>,
}

impl WriteMutations for MutationRecorder {
    fn append_children(&mut self, _id: ElementId, _m: usize) {}
    fn assign_node_id(&mut self, _path: &'static [u8], _id: ElementId) {}
    fn create_placeholder(&mut self, _id: ElementId) {}
    fn create_text_node(&mut self, _value: &str, _id: ElementId) {}
    fn load_template(
        &mut self,
        _template: dioxus::dioxus_core::Template,
        _index: usize,
        _id: ElementId,
    ) {
    }
    fn replace_node_with(&mut self, _id: ElementId, _m: usize) {}
    fn replace_placeholder_with_nodes(&mut self, _path: &'static [u8], _m: usize) {}
    fn insert_nodes_after(&mut self, _id: ElementId, _m: usize) {}
    fn insert_nodes_before(&mut self, _id: ElementId, _m: usize) {}
    fn set_attribute(
        &mut self,
        name: &'static str,
        _ns: Option<&'static str>,
        value: &AttributeValue,
        id: ElementId,
    ) {
        if let AttributeValue::Text(text) = value {
            if name == "id" {
                self.element_by_id.insert(text.clone(), id);
            }
            self.set_attributes
                .push((id, name.to_string(), text.clone()));
        }
    }
    fn set_node_text(&mut self, _value: &str, _id: ElementId) {}
    fn create_event_listener(&mut self, _name: &'static str, _id: ElementId) {}
    fn remove_event_listener(&mut self, _name: &'static str, _id: ElementId) {}
    fn remove_node(&mut self, _id: ElementId) {}
    fn push_root(&mut self, _id: ElementId) {}
}

struct MockFormData(String);

impl HasFileData for MockFormData {
    fn files(&self) -> Vec<FileData> {
        Vec::new()
    }
}

impl HasFormData for MockFormData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn value(&self) -> String {
        self.0.clone()
    }

    fn valid(&self) -> bool {
        true
    }

    fn values(&self) -> Vec<(String, FormValue)> {
        Vec::new()
    }
}

struct MockFocusData;

impl HasFocusData for MockFocusData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct TestEventConverter;

impl HtmlEventConverter for TestEventConverter {
    fn convert_animation_data(&self, _: &PlatformEventData) -> AnimationData {
        unreachable!()
    }
    fn convert_cancel_data(&self, _: &PlatformEventData) -> CancelData {
        unreachable!()
    }
    fn convert_clipboard_data(&self, _: &PlatformEventData) -> ClipboardData {
        unreachable!()
    }
    fn convert_composition_data(&self, _: &PlatformEventData) -> CompositionData {
        unreachable!()
    }
    fn convert_drag_data(&self, _: &PlatformEventData) -> DragData {
        unreachable!()
    }
    fn convert_focus_data(&self, _: &PlatformEventData) -> FocusData {
        FocusData::from(MockFocusData)
    }
    fn convert_form_data(&self, event: &PlatformEventData) -> FormData {
        let value = event
            .downcast::<String>()
            .expect("expected String payload for form event")
            .clone();
        FormData::from(MockFormData(value))
    }
    fn convert_image_data(&self, _: &PlatformEventData) -> ImageData {
        unreachable!()
    }
    fn convert_keyboard_data(&self, _: &PlatformEventData) -> KeyboardData {
        unreachable!()
    }
    fn convert_media_data(&self, _: &PlatformEventData) -> MediaData {
        unreachable!()
    }
    fn convert_mounted_data(&self, _: &PlatformEventData) -> MountedData {
        unreachable!()
    }
    fn convert_mouse_data(&self, _: &PlatformEventData) -> MouseData {
        unreachable!()
    }
    fn convert_pointer_data(&self, _: &PlatformEventData) -> PointerData {
        unreachable!()
    }
    fn convert_resize_data(&self, _: &PlatformEventData) -> ResizeData {
        unreachable!()
    }
    fn convert_scroll_data(&self, _: &PlatformEventData) -> ScrollData {
        unreachable!()
    }
    fn convert_selection_data(&self, _: &PlatformEventData) -> SelectionData {
        unreachable!()
    }
    fn convert_toggle_data(&self, _: &PlatformEventData) -> ToggleData {
        unreachable!()
    }
    fn convert_touch_data(&self, _: &PlatformEventData) -> TouchData {
        unreachable!()
    }
    fn convert_transition_data(&self, _: &PlatformEventData) -> TransitionData {
        unreachable!()
    }
    fn convert_visible_data(&self, _: &PlatformEventData) -> VisibleData {
        unreachable!()
    }
    fn convert_wheel_data(&self, _: &PlatformEventData) -> WheelData {
        unreachable!()
    }
}

#[test]
fn oninput_never_emits_value_attribute_mutations() {
    set_event_converter(Box::new(TestEventConverter));
    let handles = TestHandles::default();
    let mut dom = VirtualDom::new_with_props(
        TestHarness,
        TestHarnessProps {
            handles: handles.clone(),
        },
    );
    let mut recorder = MutationRecorder::default();
    dom.rebuild(&mut recorder);
    dom.render_immediate(&mut recorder);

    let input_id = *recorder
        .element_by_id
        .get("len-input")
        .expect("len-input element id should be recorded");

    // Simulate rapid typing before the unit, including an invalid intermediate state.
    for typed in ["501 mm", "5012 mm", "5012 mW", "5012 mm"] {
        recorder.set_attributes.clear();
        let data: Rc<dyn Any> = Rc::new(PlatformEventData::new(Box::new(typed.to_string())));
        let evt = CoreEvent::new(data, true);
        dom.runtime().handle_event("input", evt, input_id);
        dom.render_immediate(&mut recorder);

        let value_mutations: Vec<_> = recorder
            .set_attributes
            .iter()
            .filter(|(id, name, _)| *id == input_id && (name == "value" || name == "initial_value"))
            .collect();
        assert!(
            value_mutations.is_empty(),
            "oninput('{typed}') must not emit DOM value mutations (would jump caret behind unit): {value_mutations:?}"
        );
    }

    // Verify invalid class toggled properly during typing, then cleared when valid again.
    let html = render_dom_to_html(&dom);
    assert!(
        !html.contains("uom-input--invalid"),
        "input should be valid after typing '5012 mm', got: {html}"
    );

    // Committing on blur updates both the parent Length signal and the synced initial_value.
    recorder.set_attributes.clear();
    let blur_data: Rc<dyn Any> = Rc::new(PlatformEventData::new(Box::new(())));
    let blur_evt = CoreEvent::new(blur_data, false);
    dom.runtime().handle_event("blur", blur_evt, input_id);
    dom.render_immediate(&mut recorder);

    let len_sig = handles.length.get().expect("length signal initialized");
    assert!(
        (len_sig.read().get::<millimeter>() - 5012.0).abs() < 1e-9,
        "expected committed length 5012 mm, got {}",
        len_sig.read().get::<millimeter>()
    );
    assert!(
        recorder
            .set_attributes
            .iter()
            .any(|(id, name, val)| *id == input_id && name == "initial_value" && val == "5012 mm"),
        "expected blur commit to update initial_value to '5012 mm', got: {:?}",
        recorder.set_attributes
    );
}
