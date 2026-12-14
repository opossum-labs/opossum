//! Integration tests mounting `QuantityInput` and `QuantityDisplay` inside a Dioxus `VirtualDom`.

use dioxus::dioxus_core::{
    AttributeValue, DynamicNode, NoOpMutations, ScopeId, TemplateAttribute, TemplateNode, VNode,
};
use dioxus::prelude::*;
use dioxus_uom_input::{QuantityDisplay, QuantityInput, UnitDisplayMode};
use std::cell::Cell;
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
            QuantityDisplay::<RadiantExposure> {
                value: fluence,
                unit: "mJ/mm²",
                decimals: Some(2),
            }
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
        html.contains(r#"value="500 mm""#),
        "expected initial length formatted as '500 mm', got: {html}"
    );
    assert!(
        html.contains("uom-input form-control"),
        "expected semantic and custom CSS classes, got: {html}"
    );
    assert!(
        html.contains(r#"value="2.5 km""#),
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
        html.contains(r#"value="125.5 mm""#),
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
