use crate::domain::*;
use egui::{Color32, Pos2, Rect, Vec2};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct GraphView {
    pub positions: BTreeMap<NodeId, Vec2>,
    pub pan: Vec2,
    pub zoom: f32,
}

impl GraphView {
    pub fn ensure_layout(&mut self, manifest: &NetworkManifest) {
        if self.zoom == 0.0 {
            self.zoom = 1.0;
        }
        let count = manifest.nodes.len().max(1) as f32;
        for (index, node) in manifest.nodes.iter().enumerate() {
            self.positions.entry(node.id.clone()).or_insert_with(|| {
                let angle =
                    std::f32::consts::TAU * index as f32 / count - std::f32::consts::FRAC_PI_2;
                Vec2::new(angle.cos() * 190.0, angle.sin() * 190.0)
            });
        }
    }

    pub fn screen_pos(&self, node: &str, rect: Rect) -> Pos2 {
        rect.center() + self.pan + self.positions.get(node).copied().unwrap_or_default() * self.zoom
    }

    pub fn node_color(role: NodeRole, transport: TransportState) -> Color32 {
        match transport {
            TransportState::Disconnected => Color32::from_rgb(71, 85, 105),
            TransportState::Stale => Color32::from_rgb(245, 158, 11),
            _ => match role {
                NodeRole::Validator => Color32::from_rgb(34, 197, 94),
                NodeRole::Rpc => Color32::from_rgb(59, 130, 246),
                NodeRole::Observer => Color32::from_rgb(168, 85, 247),
            },
        }
    }
}
