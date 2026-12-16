use super::{
    dialogs::{AddOperandDialog, AddVariableDialog, CouplingDialog},
    live_monitor_panel::LiveMonitorPanel,
    merit_designer_panel::MeritDesignerPanel,
    state::{OptimizationModel, ValidationSeverity},
    variables_panel::VariablesPanel,
};
use crate::components::primitives::{
    alert_dialog::{AlertDialog, AlertDialogActions, AlertDialogCancel, AlertDialogDescription},
    button::{Button, ButtonSize, ButtonVariant},
    card::{Card, CardAction, CardContent, CardHeader, CardTitle},
};
use opossum_core::opm_document::delta::DeltaDirection;

use crate::{
    api::{
        apply_document_delta, eval_action_run, get_optimization_schema, post_abort_optimization,
        post_save_optimization_config, post_start_optimization, subscribe_optimization_events,
    },
    components::scenery_editor::NodeEditorCommand,
    undo_history::HistoryEntry,
};
use dioxus::prelude::*;
use dioxus_free_icons::{
    Icon,
    icons::fa_solid_icons::{
        FaBullseye, FaCube, FaPlay, FaRotateLeft, FaStop, FaTriangleExclamation,
        FaWandMagicSparkles,
    },
};
use opossum_core::opm_document::optimization::{
    ModelOptimizationSchema, OptimizationProgressEvent,
};

#[component]
#[component]
pub fn OptimizationModal(
    open: Signal<bool>,
    node_editor_command_handler: EventHandler<Option<NodeEditorCommand>>,
) -> Element {
    let mut model = use_signal(OptimizationModel::default);
    let mut is_running = use_signal(|| false);
    let mut current_iteration = use_signal(|| 0_u64);
    let mut current_cost = use_signal(|| 0.0_f64);
    let mut initial_cost = use_signal(|| 0.0_f64);
    let mut show_issue_drawer = use_signal(|| false);
    let mut show_assistants = use_signal(|| false);
    let mut steps_without_improvement = use_signal(|| 0_u64);
    let mut best_cost = use_signal(|| f64::INFINITY);
    let mut reset_run_progress = move || {
        current_iteration.set(0);
        current_cost.set(0.0);
        initial_cost.set(0.0);
        steps_without_improvement.set(0);
        best_cost.set(f64::INFINITY);
    };

    // Dialog state signals managed at the root level to prevent table stacking context clipping
    let mut show_add_var_dialog = use_signal(|| false);
    let mut show_coupling_dialog = use_signal(|| false);
    let mut show_add_operand_dialog = use_signal(|| false);

    // Initial schema retrieval when the modal dialog is opened
    use_effect(move || {
        if open() {
            reset_run_progress();
            spawn(async move {
                let res = get_optimization_schema().await;
                eval_action_run(
                    res,
                    Some(move |schema: ModelOptimizationSchema| {
                        model.write().populate_from_schema(schema);
                    }),
                );
            });
        }
    });

    // Start optimization job and dispatch SSE stream into the coroutine channel
    let mut start_optimization = move || {
        let config = match model.read().build_optimization_config() {
            Ok(cfg) => cfg,
            Err(err) => {
                log::error!("Cannot start optimization: {err}");
                return;
            }
        };

        // Close any open sub-dialogs or dropdown menus before locking the UI
        show_assistants.set(false);
        show_add_var_dialog.set(false);
        show_coupling_dialog.set(false);
        show_add_operand_dialog.set(false);

        reset_run_progress();
        is_running.set(true);

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<OptimizationProgressEvent>();

        // 1. UI-Thread Task: Updates Dioxus state upon receiving events
        spawn(async move {
            while let Some(event) = rx.recv().await {
                match event {
                    OptimizationProgressEvent::Started { initial_cost: cost } => {
                        initial_cost.set(cost);
                        current_cost.set(cost);
                        best_cost.set(cost);
                        steps_without_improvement.set(0);
                    }
                    OptimizationProgressEvent::Iteration {
                        iteration,
                        best_cost: new_best,
                    } => {
                        current_iteration.set(iteration);
                        current_cost.set(new_best);
                        let prev = *best_cost.read();
                        let min_improvement = prev.abs().max(1e-12) * 1e-6;
                        if (prev - new_best) > min_improvement {
                            best_cost.set(new_best);
                            steps_without_improvement.set(0);
                        } else {
                            *steps_without_improvement.write() += 1;
                        }
                    }
                    OptimizationProgressEvent::Finished {
                        final_cost,
                        optimized_parameters,
                        delta,
                    } => {
                        current_cost.set(final_cost);
                        is_running.set(false);
                        model.write().update_values(&optimized_parameters);
                        crate::UNDO_HISTORY.write().push_document_delta(delta);
                        node_editor_command_handler.call(Some(NodeEditorCommand::Refresh {
                            preserve_undo: true,
                        }));
                    }
                    OptimizationProgressEvent::Aborted {
                        last_cost,
                        best_parameters,
                        delta,
                    } => {
                        if !last_cost.is_nan() {
                            current_cost.set(last_cost);
                        }
                        is_running.set(false);
                        if !best_parameters.is_empty() {
                            model.write().update_values(&best_parameters);
                        }
                        crate::UNDO_HISTORY.write().push_document_delta(delta);
                        node_editor_command_handler.call(Some(NodeEditorCommand::Refresh {
                            preserve_undo: true,
                        }));
                    }
                    OptimizationProgressEvent::Failed { error } => {
                        log::error!("Optimization failed: {error}");
                        is_running.set(false);
                    }
                }
            }
        });

        // 2. Background Task: Ensures SSE receiver is connected BEFORE sending /start
        spawn(async move {
            let sse_tx = tx.clone();
            let sse_fail_tx = tx.clone();
            let (ready_tx, ready_rx) = tokio::sync::oneshot::channel::<()>();

            spawn(async move {
                if let Err(err) = subscribe_optimization_events(Some(ready_tx), move |event| {
                    let _ = sse_tx.send(event);
                })
                .await
                {
                    log::error!("SSE stream error: {err}");
                    let _ = sse_fail_tx.send(OptimizationProgressEvent::Failed {
                        error: format!("SSE stream failed: {err}"),
                    });
                }
            });

            if ready_rx.await.is_err() {
                log::error!("Failed to establish SSE connection before start.");
                is_running.set(false);
                return;
            }

            let res = post_start_optimization(config).await;
            if let Err(err) = res {
                log::error!("Failed to start optimization: {err}");
                is_running.set(false);
            }
        });
    };

    // Immediate abort reaction
    let mut abort_optimization = move || {
        is_running.set(false);
        spawn(async move {
            let res = post_abort_optimization().await;
            eval_action_run(res, Some(|msg| log::info!("{msg}")));
        });
    };

    let can_start = model.read().can_start_optimization();

    // Revert to initial baseline via frontend undo history
    let revert_to_baseline = move || {
        spawn(async move {
            let entry = crate::UNDO_HISTORY.write().pop_undo();
            match entry {
                Some(HistoryEntry::Document(delta)) => {
                    let res = apply_document_delta(delta.clone(), DeltaDirection::Undo).await;
                    match res {
                        Ok(r) => {
                            crate::UNDO_HISTORY
                                .write()
                                .push_redo(HistoryEntry::Document(r.updated_delta));
                            eval_action_run(
                                Ok(()),
                                Some(move |()| {
                                    node_editor_command_handler.call(Some(
                                        NodeEditorCommand::Refresh {
                                            preserve_undo: true,
                                        },
                                    ));
                                }),
                            );
                        }
                        Err(err) => {
                            crate::UNDO_HISTORY
                                .write()
                                .restore_undo_on_failure(HistoryEntry::Document(delta));
                            eval_action_run(Err::<(), _>(err), None::<fn(())>);
                        }
                    }
                }
                Some(other) => {
                    crate::UNDO_HISTORY.write().restore_undo_on_failure(other);
                }
                None => {}
            }
            let schema_res = get_optimization_schema().await;
            eval_action_run(
                schema_res,
                Some(move |schema| {
                    let mut m = model.write();
                    m.schema = Some(schema);
                    m.reset_to_initial_baseline();
                }),
            );
        });
    };

    let sync_config_to_backend = move || {
        let config = model.read().to_optimization_config();
        spawn(async move {
            let _ = post_save_optimization_config(config).await;
        });
    };

    let mut request_close = move || {
        if is_running() {
            log::warn!("Cannot close optimization window while a run is active. Abort first.");
            return;
        }
        sync_config_to_backend();
        open.set(false);
    };

    rsx! {
        AlertDialog {
            open: open(),
            on_open_change: move |v: bool| {
                if v {
                    open.set(true);
                } else {
                    request_close();
                }
            },
            max_width: "90rem".to_string(),
            AlertDialogDescription {
                Card {
                    CardHeader {
                        CardTitle {
                            span { class: "d-flex align-items-center gap-2 text-white",
                                Icon { icon: FaBullseye }
                                "System Optimization"
                            }
                        }
                        CardAction {
                            div { class: "d-flex align-items-center gap-2 flex-wrap",
                                // Subsystem Scope Selector
                                div { class: "d-flex align-items-center gap-1",
                                    span { class: "text-muted small",
                                        Icon { icon: FaCube }
                                    }
                                    select {
                                        class: "form-select form-select-sm bg-black text-light border-secondary font-monospace py-0 px-2",
                                        style: "width: 15.5rem; height: 30px; font-size: 11px;",
                                        disabled: is_running(),
                                        value: model.read().scope_group_id.map_or_else(|| "all".to_string(), |id| id.to_string()),
                                        onchange: move |e| {
                                            let val = e.value();
                                            if val == "all" {
                                                model.write().set_scope(None);
                                            } else if let Ok(parsed_id) = uuid::Uuid::parse_str(&val) {
                                                model.write().set_scope(Some(parsed_id));
                                            }
                                        },
                                        option { value: "all", "Entire Optical Setup" }
                                        for (group_id, group_name) in model.read().available_groups() {
                                            option { value: "{group_id}", "{group_name}" }
                                        }
                                    }
                                }
                                // Rule Assistants Menu
                                div { class: "dropdown position-relative",
                                    button {
                                        class: "btn btn-outline-info btn-sm dropdown-toggle d-flex align-items-center gap-1",
                                        style: "height: 30px; font-size: 11px;",
                                        r#type: "button",
                                        disabled: is_running(),
                                        onclick: move |e: MouseEvent| {
                                            e.stop_propagation();
                                            if !is_running() {
                                                show_assistants.set(!show_assistants());
                                            }
                                        },
                                        Icon { icon: FaWandMagicSparkles }
                                        "Rule Assistants"
                                    }
                                    if show_assistants() && !is_running() {
                                        div {
                                            style: "position: fixed; inset: 0; z-index: 999;",
                                            onclick: move |_| show_assistants.set(false),
                                        }
                                        ul {
                                            class: "dropdown-menu dropdown-menu-dark shadow small show position-absolute",
                                            style: "z-index: 1000; top: 100%; left: 0; display: block; min-width: 14rem;",
                                            li {
                                                a {
                                                    class: "dropdown-item",
                                                    href: "#",
                                                    onclick: move |e| {
                                                        e.prevent_default();
                                                        model.write().apply_default_bounds(0.2);
                                                        show_assistants.set(false);
                                                    },
                                                    "Add Default Box Bounds (±20%)"
                                                }
                                            }
                                            li {
                                                a {
                                                    class: "dropdown-item",
                                                    href: "#",
                                                    onclick: move |e| {
                                                        e.prevent_default();
                                                        model.write().apply_default_bounds(0.5);
                                                        show_assistants.set(false);
                                                    },
                                                    "Add Wide Box Bounds (±50%)"
                                                }
                                            }
                                        }
                                    }
                                }
                                // Run / Abort Control
                                Button {
                                    variant: if is_running() { ButtonVariant::Destructive } else { ButtonVariant::Primary },
                                    size: ButtonSize::Sm,
                                    disabled: !is_running() && !can_start,
                                    onclick: move |_| {
                                        if is_running() {
                                            abort_optimization();
                                        } else {
                                            start_optimization();
                                        }
                                    },
                                    if is_running() {
                                        Icon { icon: FaStop }
                                        "Abort"
                                    } else {
                                        Icon { icon: FaPlay }
                                        "Run Optimization"
                                    }
                                }
                                // Undo baseline restoration
                                Button {
                                    variant: ButtonVariant::Outline,
                                    size: ButtonSize::Sm,
                                    disabled: is_running(),
                                    onclick: move |_| revert_to_baseline(),
                                    Icon { icon: FaRotateLeft }
                                    "Undo Optimization"
                                }
                            }
                        }
                    }
                    CardContent {
                        // Pre-Flight Sanity Warning Drawer
                        if !model.read().validation_issues.is_empty() {
                            div { class: "mb-3 rounded border border-warning bg-warning bg-opacity-10 p-2",
                                div { class: "d-flex justify-content-between align-items-center",
                                    div { class: "d-flex align-items-center gap-2 text-warning fw-bold small",
                                        Icon { icon: FaTriangleExclamation }
                                        "Pre-Flight Sanity Check: {model.read().validation_issues.len()} Issue(s)"
                                    }
                                    button {
                                        class: "btn btn-outline-warning btn-sm py-0 px-2 small",
                                        onclick: move |_| show_issue_drawer.set(!show_issue_drawer()),
                                        if show_issue_drawer() {
                                            "Hide Details"
                                        } else {
                                            "Review & Fix"
                                        }
                                    }
                                }
                                if show_issue_drawer() {
                                    div { class: "mt-2 pt-2 border-top border-warning border-opacity-25 d-flex flex-column gap-1",
                                        for issue in model.read().validation_issues.iter() {
                                            div { class: "d-flex justify-content-between align-items-center small py-1 px-2 rounded bg-black bg-opacity-25",
                                                span { class: if issue.severity == ValidationSeverity::Error { "text-danger fw-bold" } else { "text-warning" },
                                                    "{issue.message}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        // 3-Column Layout with Root Signals
                        div { class: "row g-3",
                            div { class: "col-lg-5 col-md-12",
                                VariablesPanel {
                                    model,
                                    is_running: is_running(),
                                    show_add_dialog: show_add_var_dialog,
                                    show_coupling_dialog,
                                }
                            }
                            div { class: "col-lg-4 col-md-12",
                                MeritDesignerPanel {
                                    model,
                                    is_running: is_running(),
                                    show_add_dialog: show_add_operand_dialog,
                                }
                            }
                            div { class: "col-lg-3 col-md-12",
                                LiveMonitorPanel {
                                    model,
                                    is_running: is_running(),
                                    iteration: current_iteration(),
                                    current_cost: current_cost(),
                                    initial_cost: initial_cost(),
                                    steps_without_improvement: steps_without_improvement(),
                                }
                            }
                        }
                    }
                }
            }
            AlertDialogActions {
                AlertDialogCancel {
                    on_click: move |_| {
                        request_close();
                    },
                    if is_running() {
                        "Running (Abort to Close)"
                    } else {
                        "Close Window"
                    }
                }
            }
        }
        // Root-level sub-dialogs
        if show_add_var_dialog() {
            AddVariableDialog { model, open: show_add_var_dialog }
        }
        if show_coupling_dialog() {
            CouplingDialog { model, open: show_coupling_dialog }
        }
        if show_add_operand_dialog() {
            AddOperandDialog { model, open: show_add_operand_dialog }
        }
    }
}
