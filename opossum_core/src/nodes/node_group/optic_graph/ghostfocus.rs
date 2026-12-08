#![warn(missing_docs)]

use super::{InvertGraphGuard, OpticGraph};
use crate::{
    analyzers::{GhostFocusConfig, ghostfocus::AnalysisGhostFocus},
    core_optics::PortType,
    error::OpmResult,
    light::{
        LightData, LightRays, Rays,
        light_result::{light_rays_to_light_result, light_result_to_light_rays},
    },
};
use log::warn;

fn filter_ray_limits(light_rays: &mut LightRays, config: &GhostFocusConfig) {
    for lr in light_rays {
        for rays in lr.1 {
            rays.filter_by_nr_of_bounces(config.max_bounces());
        }
    }
}

impl OpticGraph {
    /// Performs a ghost focus analysis on this optical graph.
    ///
    /// Every node takes its light from the light arriving at the inputs of the group and from its
    /// incoming edges. What leaves a node at an output port of the group is handed on; what ends
    /// at a port without a connection joins `ray_collection`.
    ///
    /// # Arguments
    ///
    /// * `incoming_data` - the light arriving at the input ports of the group.
    /// * `config` - the ghost focus configuration.
    /// * `ray_collection` - collects the bundles that end in this group.
    /// * `bounce_lvl` - the number of the pass.
    ///
    /// # Returns
    ///
    /// The light leaving the group at its output ports.
    ///
    /// # Errors
    ///
    /// This function returns an error if various underlying functions fail.
    pub fn analyze_ghostfocus(
        &mut self,
        incoming_data: LightRays,
        config: &GhostFocusConfig,
        ray_collection: &mut Vec<Rays>,
        bounce_lvl: usize,
    ) -> OpmResult<LightRays> {
        let incoming_data = light_rays_to_light_result(incoming_data);
        let mut group_output = LightRays::default();
        let is_inverted = self.is_inverted();

        let mut guard = InvertGraphGuard::new(self, is_inverted)?;

        if !guard.is_single_tree() {
            warn!("group contains unconnected sub-trees. Analysis might not be complete.");
        }

        let sorted = guard.topologically_sorted()?;
        for idx in sorted {
            let node_id = guard.g[idx].uuid();
            let node_info = format!("{}", guard.g[idx]);

            if guard.is_stale_node(node_id)? {
                warn!("graph contains stale (completely unconnected) node {node_info}. Skipping.");
            } else {
                let mut incoming_edges = guard.take_incoming(node_id, &incoming_data)?;
                // Every surface is passed, also where no light arrives, so that the ghosts
                // waiting there leave.
                for port in guard.g[idx].ports().names(&PortType::Input) {
                    incoming_edges
                        .entry(port)
                        .or_insert_with(|| LightData::GhostFocus(Vec::new()));
                }

                // A ghost reflected in a pass through a reference waits for that reference.
                let through_reference = guard.g[idx]
                    .referenced_node_id()
                    .map(|_| config.through_reference(node_id));
                let config = through_reference.as_ref().unwrap_or(config);
                let mut outgoing_edges = guard.evaluate_node_or_reference(idx, |node| {
                    AnalysisGhostFocus::analyze(
                        &mut **node,
                        light_result_to_light_rays(incoming_edges)?,
                        config,
                        ray_collection,
                        bounce_lvl,
                    )
                })?;

                filter_ray_limits(&mut outgoing_edges, config);
                guard.collect_group_output_ports(node_id, &outgoing_edges, &mut group_output)?;

                for (port, data) in light_rays_to_light_result(outgoing_edges) {
                    let leftover = guard.set_outgoing_edge_data(idx, &port, data);
                    if let Some(LightData::GhostFocus(rays)) = leftover
                        && !guard.is_mapped_output_port(node_id, &port)
                    {
                        ray_collection.extend(rays);
                    }
                }
            }
        }

        Ok(group_output)
    }
}
