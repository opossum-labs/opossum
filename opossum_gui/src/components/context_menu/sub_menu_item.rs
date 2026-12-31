use dioxus::prelude::*;

#[component]
pub fn MenuItem(
    // Optional, in case no custom CSS class is needed
    #[props(default = "context-menu-item".to_string())] class: String,
    // EventHandler is often more convenient than Option<Callback>
    onclick: EventHandler<MouseEvent>,
    // Allows icons or formatted markup instead of plain strings
    children: Element,
) -> Element {
    rsx! {
        a { class: "{class}", onclick: move |e| onclick.call(e), {children} }
    }
}
