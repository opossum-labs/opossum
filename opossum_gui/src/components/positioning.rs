//! What the positioning of the model found, kept up to date for the whole GUI.

use std::collections::{HashMap, HashSet};

use dioxus::prelude::*;
use opossum_core::types::api_types::{
    NodeMark, NodePlacement, PositioningMark, PositioningSummary,
};
use uuid::Uuid;

use crate::{
    CONNECTIONS_PLACING_BY_DISTANCE, NODE_PLACEMENTS, OPOSSUM_UI_LOGS, POSITIONING_MARKS,
    SCENE_REVISION, api, api::eval_action_run, utils::debounce,
};

/// Fetch what the positioning of the model found whenever the model changes, and hand it to the
/// globals that show it.
///
/// The backend positions the model once per change, whether a 3D view is open or not, so the
/// editor knows the placement from the start: which distances into references place something
/// (see [`CONNECTIONS_PLACING_BY_DISTANCE`]), where each node stands (see [`NODE_PLACEMENTS`]),
/// what to highlight (see [`POSITIONING_MARKS`]), and why the positioning stops and what it warned
/// about, logged once each time the reason or the warnings change. A burst of edits is fetched
/// once, after it settles, as the 3D view does.
///
/// Called once, by the layout that is mounted for as long as the app runs.
pub fn use_positioning() {
    let mut fetches = use_signal(|| 0_usize);
    let mut stop_reason = use_signal(|| None::<String>);
    let mut warnings = use_signal(Vec::<String>::new);
    let summary = use_resource(move || async move {
        SCENE_REVISION();
        if *fetches.peek() > 0 {
            debounce().await;
        }
        api::get_positioning_summary().await
    });
    use_effect(move || {
        if let Some(fetched) = &*summary.read() {
            eval_action_run(
                fetched.clone(),
                Some(move |fetched: PositioningSummary| {
                    *fetches.write() += 1;
                    // Written only when it differs, so the edges re-render only then.
                    let placing = fetched.connections_placing_by_distance.map(|connections| {
                        connections
                            .iter()
                            .map(|c| (c.src_uuid(), c.src_port().to_owned()))
                            .collect::<HashSet<(Uuid, String)>>()
                    });
                    if *CONNECTIONS_PLACING_BY_DISTANCE.peek() != placing {
                        *CONNECTIONS_PLACING_BY_DISTANCE.write() = placing;
                    }
                    let placements: HashMap<Uuid, NodePlacement> = fetched
                        .placements
                        .iter()
                        .map(|placed| (placed.uid, placed.clone()))
                        .collect();
                    if *NODE_PLACEMENTS.peek() != placements {
                        *NODE_PLACEMENTS.write() = placements;
                    }
                    let marks: HashMap<Uuid, NodeMark> = fetched
                        .marks
                        .iter()
                        .map(|marked| (marked.uid, marked.clone()))
                        .collect();
                    if *POSITIONING_MARKS.peek() != marks {
                        *POSITIONING_MARKS.write() = marks;
                    }
                    if *stop_reason.peek() != fetched.stop_reason {
                        if let Some(reason) = &fetched.stop_reason {
                            OPOSSUM_UI_LOGS
                                .write()
                                .add_log(&format!("The model cannot be placed: {reason}"));
                        }
                        stop_reason.set(fetched.stop_reason);
                    }
                    if *warnings.peek() != fetched.warnings {
                        for warning in &fetched.warnings {
                            OPOSSUM_UI_LOGS.write().add_log(warning);
                        }
                        warnings.set(fetched.warnings);
                    }
                }),
            );
        }
    });
}

/// Forget what the positioning of the model found, as the document it belongs to is gone; the
/// positioning of the next one is fetched as soon as it is there.
pub fn forget_positioning() {
    *CONNECTIONS_PLACING_BY_DISTANCE.write() = None;
    NODE_PLACEMENTS.write().clear();
    POSITIONING_MARKS.write().clear();
}

/// How the GUI shows a [`NodeMark`] on a node and on the tab of a graph.
#[derive(Clone)]
pub struct MarkLook {
    /// The CSS class that colors it.
    pub class: &'static str,
    /// The tooltip that explains it: for a stop, the reason the positioning gave.
    pub title: String,
}

impl From<&NodeMark> for MarkLook {
    fn from(marked: &NodeMark) -> Self {
        match marked.mark {
            PositioningMark::Stopped => Self {
                class: "positioning-stopped",
                title: marked.reason.as_deref().map_or_else(
                    || "The optical axis ends here".to_owned(),
                    |reason| format!("The optical axis ends here: {reason}"),
                ),
            },
            PositioningMark::Unplaced => Self {
                class: "positioning-unplaced",
                title: "Not everything here is placed by the positioning".to_owned(),
            },
        }
    }
}

/// Returns how the mark of the node or group `uid` is shown, or `None` if the positioning left
/// nothing wrong there.
///
/// Reading it subscribes the caller to [`POSITIONING_MARKS`].
pub fn mark_look(uid: Uuid) -> Option<MarkLook> {
    POSITIONING_MARKS.read().get(&uid).map(MarkLook::from)
}

/// A dot on the tab of the graph `graph_id`, colored by what the positioning left wrong in it;
/// nothing if it left nothing wrong. It shows a problem inside a group while another graph is open.
#[component]
pub fn PositioningBadge(graph_id: Uuid) -> Element {
    rsx! {
        if let Some(look) = mark_look(graph_id) {
            div { class: "positioning-badge {look.class}", title: look.title }
        }
    }
}
