// src/components/menu_bar/menu_bar_component.rs
use dioxus::{document::eval, prelude::*};
use dioxus_free_icons::{
    Icon,
    icons::fa_solid_icons::{FaAngleRight, FaArrowUpRightFromSquare, FaBars, FaWindowMaximize},
};
use opossum_core::prelude::*;
use std::path::PathBuf;

use crate::{
    backend_status::BackendStatus,
    components::{
        menu_bar::{
            file_path_display::FilePathDisplay,
            help::about::About,
            node_menu::{analyzers_menu::AnalyzersMenu, nodes_menu::NodesMenu},
            scene_view_menu::SceneViewMenu,
        },
        short_cuts::{SHORTCUTS, ShortCutAction},
    },
};

#[cfg(feature = "desktop")]
use crate::components::menu_bar::controls::controls_menu::ControlsMenu;

#[allow(clippy::volatile_composites)]
const FAVICON: Asset = asset!("/assets/favicon.ico");

/// URL pointing to the online mdBook documentation of OPOSSUM
const HANDBOOK_URL: &str = "https://opossum-labs.github.io/opossum/";

#[derive(Debug, Clone)]
pub enum AppCommand {
    NewProject,
    OpenTrigger, // start `Open` dialog
    Save,
    SaveAs,
    Refresh,
    AddNode(String),
    AddAnalyzer(Box<AnalyzerType>),
    AutoLayout,
    CenterGraph,
    ZoomToFit,
    Undo,
    Redo,
    Quit,
    Simulate,
    Settings,
    ToggleSceneView,
    OpenMaterialCatalog,
    OpenCatalogSynchronizer,
    OpenOptimization,
}

#[component]
pub fn MenuBar(
    model_file_path: ReadSignal<Option<PathBuf>>,
    model_modified_sig: ReadSignal<bool>,
    on_menu_action: EventHandler<AppCommand>,
    root_tab_open: ReadSignal<bool>,
) -> Element {
    let mut about_window: Signal<bool> = use_signal(|| false);

    // Read backend connectivity status from context
    let backend_status = use_context::<Signal<BackendStatus>>();
    let is_connected = backend_status.read().is_connected();

    let maximize_symbol: Signal<Result<VNode, RenderError>> = use_signal(|| {
        rsx! {
            Icon { width: 22, icon: FaWindowMaximize }
        }
    });

    rsx! {
        nav { class: "navbar navbar-expand-md navbar-dark bg-dark flex-md-nowrap px-2",
            button {
                class: "navbar-toggler flex-shrink-0",
                "data-mdb-target": "#navbarSupportedContent",
                "data-mdb-collapse-init": "",
                Icon { width: 22, icon: FaBars }
            }
            div {
                class: "noselect collapse navbar-collapse align-items-center",
                id: "navbarSupportedContent",
                style: "flex: 0 1 auto; min-width: 0;",
                img {
                    class: "navbar-brand mt-lg-0 flex-shrink-0",
                    src: FAVICON,
                    height: "36",
                }
                ul { class: "navbar-nav flex-shrink-0 mt-lg-0",
                    // --- File Menu ---
                    li { class: "nav-item dropdown",
                        a {
                            "data-mdb-dropdown-init": "",
                            class: "nav-link dropdown-toggle link-secondary hidden-arrow text-nowrap",
                            id: "navbarDropdownFileMenuLink",
                            "data-mdb-toggle": "dropdown",
                            role: "button",
                            "File"
                        }
                        ul { class: "dropdown-menu",
                            MenuListItemShortCut {
                                short_cut_action: ShortCutAction::New,
                                disabled: !is_connected,
                                on_click: move |_| on_menu_action.call(AppCommand::NewProject),
                            }
                            MenuListItemShortCut {
                                short_cut_action: ShortCutAction::Open,
                                disabled: !is_connected,
                                on_click: move |_| on_menu_action.call(AppCommand::OpenTrigger),
                            }
                            MenuListItemShortCut {
                                short_cut_action: ShortCutAction::Save,
                                disabled: !is_connected,
                                on_click: move |_| on_menu_action.call(AppCommand::Save),
                            }
                            MenuListItemShortCut {
                                short_cut_action: ShortCutAction::SaveAs,
                                disabled: !is_connected,
                                on_click: move |_| on_menu_action.call(AppCommand::SaveAs),
                            }
                            MenuListItemShortCut {
                                short_cut_action: ShortCutAction::Refresh,
                                on_click: move |_| on_menu_action.call(AppCommand::Refresh),
                            }
                            MenuListItemShortCut {
                                short_cut_action: ShortCutAction::Settings,
                                on_click: move |_| on_menu_action.call(AppCommand::Settings),
                            }
                            // Render divider and Quit item only for desktop target
                            {
                                if cfg!(feature = "desktop") {
                                    rsx! {
                                        li {
                                            hr { class: "dropdown-divider" }
                                        }
                                        MenuListItemShortCut {
                                            short_cut_action: ShortCutAction::Quit,
                                            on_click: move |_| on_menu_action.call(AppCommand::Quit),
                                        }
                                    }
                                } else {
                                    rsx! {}
                                }
                            }
                        }
                    }
                    // --- Edit Menu ---
                    li { class: "nav-item dropdown",
                        a {
                            "data-mdb-dropdown-init": "",
                            "data-mdb-toggle": "dropdown",
                            class: "nav-link dropdown-toggle link-secondary hidden-arrow text-nowrap",
                            id: "navbarDropdownEditMenuLink",
                            role: "button",
                            "Edit"
                        }
                        ul { class: "dropdown-menu",
                            MenuListItemShortCut {
                                short_cut_action: ShortCutAction::Undo,
                                disabled: !crate::UNDO_HISTORY.read().can_undo(),
                                on_click: move |_| on_menu_action.call(AppCommand::Undo),
                            }
                            MenuListItemShortCut {
                                short_cut_action: ShortCutAction::Redo,
                                disabled: !crate::UNDO_HISTORY.read().can_redo(),
                                on_click: move |_| on_menu_action.call(AppCommand::Redo),
                            }
                        }
                    }
                    // --- Node Menu ---
                    li { class: "nav-item dropdown",
                        a {
                            "data-mdb-dropdown-init": "",
                            "data-mdb-toggle": "dropdown",
                            "data-mdb-auto-close": "outside",
                            class: "nav-link dropdown-toggle link-secondary hidden-arrow text-nowrap",
                            id: "navbarDropdownNodeMenuLink",
                            role: "button",
                            "Node"
                        }
                        ul { class: "dropdown-menu",
                            li { class: "dropdown-submenu",
                                a {
                                    class: if is_connected { "dropdown-item d-flex justify-content-between align-items-center" } else { "dropdown-item d-flex justify-content-between align-items-center disabled pe-none text-muted" },
                                    role: "button",
                                    "aria-disabled": !is_connected,
                                    "Add Node"
                                    Icon { height: 10, icon: FaAngleRight }
                                }
                                if is_connected {
                                    ul { class: "dropdown-menu custom-scroll",
                                        NodesMenu {
                                            on_node_selected: move |node_name| {
                                                on_menu_action.call(AppCommand::AddNode(node_name));
                                                hide_dropdown("navbarDropdownNodeMenuLink");
                                            },
                                        }
                                    }
                                }
                            }
                            {
                                if *root_tab_open.read() {
                                    rsx! {
                                        li { class: "dropdown-submenu",
                                            a {
                                                class: if is_connected { "dropdown-item d-flex justify-content-between align-items-center" }
                                                else { "dropdown-item d-flex justify-content-between align-items-center disabled pe-none text-muted" },
                                                role: "button",
                                                "aria-disabled": !is_connected,
                                                "Add Analyzer"
                                                Icon { height: 10, icon: FaAngleRight }
                                            }
                                            if is_connected {
                                                ul { class: "dropdown-menu custom-scroll",
                                                    AnalyzersMenu {
                                                        on_analyzer_selected: move |analyzer_type| {
                                                            on_menu_action.call(AppCommand::AddAnalyzer(Box::new(analyzer_type)));
                                                            hide_dropdown("navbarDropdownNodeMenuLink");
                                                        },
                                                    }
                                                }
                                            }
                                        }
                                    }
                                } else {
                                    rsx! {}
                                }
                            }
                        }
                    }
                    // --- Layout Menu ---
                    li { class: "nav-item dropdown",
                        a {
                            "data-mdb-dropdown-init": "",
                            "data-mdb-toggle": "dropdown",
                            class: "nav-link dropdown-toggle link-secondary hidden-arrow text-nowrap",
                            id: "navbarDropdownLayoutMenuLink",
                            role: "button",
                            "Layout"
                        }
                        ul { class: "dropdown-menu",
                            MenuListItemShortCut {
                                short_cut_action: ShortCutAction::Center,
                                on_click: move |_| {
                                    on_menu_action.call(AppCommand::CenterGraph);
                                },
                            }
                            MenuListItemShortCut {
                                short_cut_action: ShortCutAction::ZoomToFit,
                                on_click: move |_| {
                                    on_menu_action.call(AppCommand::ZoomToFit);
                                },
                            }
                            MenuListItemShortCut {
                                short_cut_action: ShortCutAction::AutoLayout,
                                disabled: !is_connected,
                                on_click: move |_| on_menu_action.call(AppCommand::AutoLayout),
                            }
                        }
                    }
                    // --- 3D View Menu ---
                    SceneViewMenu { on_menu_action, is_connected }
                    // --- Optimization Menu ---
                    li { class: "nav-item dropdown",
                        a {
                            "data-mdb-dropdown-init": "",
                            "data-mdb-toggle": "dropdown",
                            class: "nav-link dropdown-toggle link-secondary hidden-arrow text-nowrap",
                            id: "navbarDropdownOptimizationMenuLink",
                            role: "button",
                            "Optimize"
                        }
                        ul { class: "dropdown-menu",
                            li {
                                a {
                                    class: if is_connected { "dropdown-item" } else { "dropdown-item disabled pe-none text-muted" },
                                    role: "button",
                                    onclick: move |_| on_menu_action.call(AppCommand::OpenOptimization),
                                    "System Optimization..."
                                }
                            }
                        }
                    }
                    // --- Catalogs Menu ---
                    li { class: "nav-item dropdown",
                        a {
                            "data-mdb-dropdown-init": "",
                            "data-mdb-toggle": "dropdown",
                            class: "nav-link dropdown-toggle link-secondary hidden-arrow text-nowrap",
                            id: "navbarDropdownCatalogsMenuLink",
                            role: "button",
                            "Catalogs"
                        }
                        ul { class: "dropdown-menu",
                            li {
                                a {
                                    class: "dropdown-item",
                                    role: "button",
                                    onclick: move |_| on_menu_action.call(AppCommand::OpenMaterialCatalog),
                                    "Material catalog"
                                }
                            }
                            li {
                                a {
                                    class: "dropdown-item text-muted disabled",
                                    role: "button",
                                    "Coating catalog"
                                }
                            }
                            li {
                                hr { class: "dropdown-divider" }
                            }
                            li {
                                a {
                                    class: "dropdown-item",
                                    role: "button",
                                    onclick: move |_| on_menu_action.call(AppCommand::OpenCatalogSynchronizer),
                                    "Synchronize catalogs..."
                                }
                            }
                        }
                    }
                    // --- Help Menu ---
                    li { class: "nav-item dropdown",
                        a {
                            "data-mdb-dropdown-init": "",
                            "data-mdb-toggle": "dropdown",
                            class: "nav-link dropdown-toggle link-secondary hidden-arrow text-nowrap",
                            id: "navbarDropdownHelpMenuLink",
                            role: "button",
                            "Help"
                        }
                        ul { class: "dropdown-menu",
                            li {
                                a {
                                    class: "dropdown-item d-flex justify-content-between align-items-center",
                                    role: "button",
                                    onclick: move |_| {
                                        // Open the online documentation in the default browser
                                        if let Err(err) = webbrowser::open(HANDBOOK_URL) {
                                            eprintln!("Failed to open handbook URL: {err}");
                                        }
                                    },
                                    "Handbook"
                                    Icon {
                                        height: 12,
                                        icon: FaArrowUpRightFromSquare,
                                        class: "text-muted ms-2",
                                    }
                                }
                            }
                            li {
                                hr { class: "dropdown-divider" }
                            }
                            li {
                                a {
                                    class: "dropdown-item",
                                    role: "button",
                                    onclick: move |_| about_window.set(true),
                                    "About"
                                }
                            }
                        }
                    }
                }
                // Dynamically truncates when horizontal space tightens
                FilePathDisplay { model_file_path, model_modified_sig }
            }
            ExpandOnClick { maximize_symbol }

            // --- Desktop-specific window controls ---
            {
                let simulate_shortcut = SHORTCUTS
                    .get(&ShortCutAction::Simulate)
                    .map_or(String::new(), |s| format!(" ({s})"));
                let title_str = if is_connected {
                    format!("Simulate{simulate_shortcut}")
                } else {
                    "Simulation disabled (no backend connection)".to_string()
                };
                #[cfg(feature = "desktop")]
                rsx! {
                    div { class: "d-flex align-items-center flex-nowrap flex-shrink-0 ms-auto",
                        button {
                            class: if is_connected { "btn btn-success me-3 text-nowrap flex-shrink-0" } else { "btn btn-secondary me-3 text-nowrap flex-shrink-0 disabled pe-none" },
                            disabled: !is_connected,
                            "data-mdb-ripple-init": "",
                            "data-mdb-tooltip-init": title_str.clone(),
                            "data-mdb-original-title": title_str,
                            onclick: move |_| {
                                if is_connected {
                                    on_menu_action.call(AppCommand::Simulate);
                                }
                            },
                            "Simulate"
                        }
                        ControlsMenu {
                            maximize_symbol,
                            on_quit: move |()| {
                                on_menu_action.call(AppCommand::Quit);
                            },
                        }
                    }
                }
            }
        }
        if *about_window.read() {
            About { show_about: about_window }
        }
    }
}

fn hide_dropdown(id: &str) {
    let script = format!(
        r"
        const el = document.getElementById('{id}');
        if (el) {{
            const instance = mdb.Dropdown.getInstance(el);
            if (instance) instance.hide();
        }}
    "
    );
    spawn(async move {
        let _ = eval(&script).await;
    });
}

#[component]
fn MenuListItemShortCut(
    short_cut_action: ShortCutAction,
    on_click: EventHandler<MouseEvent>,
    #[props(default)] disabled: bool,
) -> Element {
    let short_cut_display = SHORTCUTS
        .get(&short_cut_action)
        .map_or(String::new(), ToString::to_string);
    rsx! {
        li {
            a {
                class: if disabled { "dropdown-item d-flex justify-content-between align-items-center disabled pe-none text-muted" } else { "dropdown-item d-flex justify-content-between align-items-center" },
                role: "button",
                "aria-disabled": disabled,
                onclick: move |evt| {
                    if !disabled {
                        on_click.call(evt);
                    }
                },
                {format!("{short_cut_action}")}
                span { class: "text-muted ms-4", {short_cut_display} }
            }
        }
    }
}

#[cfg(feature = "desktop")]
#[component]
fn ExpandOnClick(mut maximize_symbol: Signal<Result<VNode, RenderError>>) -> Element {
    use dioxus::desktop::use_window;
    use dioxus_free_icons::icons::fa_solid_icons::FaWindowRestore;
    use std::time::{Duration, Instant};

    let window = use_window();
    let mut last_click = use_signal(|| Option::<Instant>::None);
    let dc_time = Duration::from_millis(300);

    rsx! {
        div {
            class: "d-flex align-items-center flex-grow-1 mx-2 px-2 rounded align-self-stretch my-n2",
            style: "min-width: 12px;",
            ondragstart: move |e| e.prevent_default(),
            onmousedown: {
                move |_| {
                    let now = Instant::now();
                    let t0_opt = *last_click.read();
                    if t0_opt.is_some_and(|t0| now.duration_since(t0) < dc_time) {
                        if window.is_maximized() {
                            window.set_maximized(false);
                            maximize_symbol.set(rsx! {
                                Icon { width: 22, icon: FaWindowMaximize }
                            });
                        } else {
                            window.set_maximized(true);
                            maximize_symbol.set(rsx! {
                                Icon { width: 22, icon: FaWindowRestore }
                            });
                        }
                        last_click.set(None);
                    } else {
                        window.drag();
                    }
                    last_click.set(Some(now));
                }
            },
        }
    }
}

#[cfg(not(feature = "desktop"))]
#[component]
fn ExpandOnClick(mut maximize_symbol: Signal<Result<VNode, RenderError>>) -> Element {
    rsx! {}
}
