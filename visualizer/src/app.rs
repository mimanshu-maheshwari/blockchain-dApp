use crate::{domain::*, graph::GraphView, reducer::NetworkState, rpc::RpcFleet};
use eframe::egui;
use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, Vec2};
use std::sync::{Arc, Mutex};
use web_time::Instant;

type ManifestResult = Result<NetworkManifest, String>;

struct Runtime {
    state: NetworkState,
    fleet: RpcFleet,
    graph: GraphView,
    selected: Option<NodeId>,
    paused: bool,
    filter: String,
}

pub struct VisualizerApp {
    started: Instant,
    manifest_result: Arc<Mutex<Option<ManifestResult>>>,
    runtime: Option<Runtime>,
}

impl VisualizerApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_style(&cc.egui_ctx);
        let result = Arc::new(Mutex::new(None));
        request_manifest(cc.egui_ctx.clone(), result.clone());
        Self {
            started: Instant::now(),
            manifest_result: result,
            runtime: None,
        }
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    fn initialize_if_ready(&mut self) {
        if self.runtime.is_some() {
            return;
        }
        let result = self
            .manifest_result
            .lock()
            .expect("manifest result poisoned")
            .take();
        if let Some(Ok(manifest)) = result {
            let mut graph = GraphView::default();
            graph.ensure_layout(&manifest);
            self.runtime = Some(Runtime {
                fleet: RpcFleet::new(&manifest),
                state: NetworkState::new(manifest),
                graph,
                selected: None,
                paused: false,
                filter: String::new(),
            });
        } else if let Some(Err(error)) = result {
            *self
                .manifest_result
                .lock()
                .expect("manifest result poisoned") = Some(Err(error));
        }
    }
}

impl eframe::App for VisualizerApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.initialize_if_ready();
        let now = self.now();
        let Some(runtime) = &mut self.runtime else {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
            return;
        };

        if !runtime.paused {
            for observation in runtime.fleet.tick(now) {
                runtime.state.apply(observation);
            }
            runtime.state.tick(now);
        }

        if !runtime.state.animations.is_empty() {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let now = self.now();
        let Some(runtime) = &mut self.runtime else {
            show_manifest_status(ui, &self.manifest_result);
            return;
        };
        top_bar(ui, runtime, now);
        inspector(ui, runtime);
        timeline(ui, runtime);
        egui::CentralPanel::default().show(ui, |ui| paint_graph(ui, runtime, now));
    }
}

fn request_manifest(ctx: egui::Context, slot: Arc<Mutex<Option<ManifestResult>>>) {
    ehttp::fetch(
        ehttp::Request::get("/network-manifest.json"),
        move |result| {
            let parsed = result
                .map_err(|error| format!("could not load /network-manifest.json: {error}"))
                .and_then(|response| {
                    let text = response
                        .text()
                        .ok_or_else(|| "network manifest was not UTF-8".to_owned())?;
                    serde_json::from_str::<NetworkManifest>(text)
                        .map_err(|error| format!("invalid network manifest: {error}"))
                })
                .and_then(validate_manifest);
            *slot.lock().expect("manifest result poisoned") = Some(parsed);
            ctx.request_repaint();
        },
    );
}

fn validate_manifest(manifest: NetworkManifest) -> ManifestResult {
    if manifest.nodes.is_empty() {
        return Err("network manifest contains no nodes".into());
    }
    if manifest.nodes.len() > 16 {
        return Err("network manifest exceeds the supported 16-node limit".into());
    }
    for node in &manifest.nodes {
        if node.id.is_empty() || node.ws_url.is_empty() {
            return Err("every node needs a non-empty id and ws_url".into());
        }
    }
    Ok(manifest)
}

fn show_manifest_status(ctx: &mut egui::Ui, result: &Arc<Mutex<Option<ManifestResult>>>) {
    egui::CentralPanel::default().show(ctx, |ui| {
        ui.centered_and_justified(|ui| {
            let guard = result.lock().expect("manifest result poisoned");
            if let Some(Err(error)) = guard.as_ref() {
                ui.vertical_centered(|ui| {
                    ui.colored_label(Color32::LIGHT_RED, "Network manifest unavailable");
                    ui.label(error);
                    ui.label("Run ./setup.sh to generate config/network-manifest.json, then rebuild with Trunk.");
                });
            } else { ui.spinner(); ui.label("Loading network manifest…"); }
        });
    });
}

fn top_bar(ctx: &mut egui::Ui, runtime: &mut Runtime, now: f64) {
    egui::Panel::top("status").show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.heading("Besu QBFT Explorer");
            ui.separator();
            ui.label(format!("chain {}", runtime.state.manifest.chain_id));
            let live = runtime
                .state
                .nodes
                .values()
                .filter(|node| node.transport == TransportState::Live)
                .count();
            ui.label(format!("{live}/{} live", runtime.state.nodes.len()));
            if let Some((number, _, count)) = &runtime.state.latest_block {
                ui.label(format!("block #{number} · {count} tx"));
            }
            ui.separator();
            if ui
                .button(if runtime.paused { "Resume" } else { "Pause" })
                .clicked()
            {
                runtime.paused = !runtime.paused;
            }
            if ui.button("Reconnect").clicked() {
                runtime.fleet.reconnect_all(now);
            }
            if ui.button("Clear history").clicked() {
                runtime.state.clear_history();
            }
            if runtime.state.dropped_local_events > 0 {
                ui.colored_label(
                    Color32::YELLOW,
                    format!(
                        "{} local events evicted",
                        runtime.state.dropped_local_events
                    ),
                );
            }
        });
    });
}

fn inspector(ctx: &mut egui::Ui, runtime: &Runtime) {
    egui::Panel::right("inspector").default_size(260.0).show(ctx, |ui| {
        ui.heading("Inspector");
        let Some(selected) = &runtime.selected else { ui.label("Select a node."); return };
        let Some(definition) = runtime.state.manifest.nodes.iter().find(|node| &node.id == selected) else { return };
        let snapshot = &runtime.state.nodes[selected];
        ui.strong(&definition.id);
        ui.label(format!("role: {:?}", definition.role));
        ui.label(format!("transport: {:?}", snapshot.transport));
        if let Some(detail) = &snapshot.transport_detail { ui.colored_label(Color32::YELLOW, detail); }
        if let Some((number, hash)) = &snapshot.latest_head { ui.label(format!("head: #{number}")); ui.monospace(abbreviate(hash)); }
        ui.separator(); ui.label("Observed peers");
        if snapshot.peers.is_empty() { ui.label("No current peer observations"); }
        for peer in &snapshot.peers { ui.monospace(peer); }
        ui.separator();
        ui.small("Topology is a sampled RPC observation. It does not prove message paths or network propagation order.");
    });
}

fn timeline(ctx: &mut egui::Ui, runtime: &mut Runtime) {
    egui::Panel::bottom("timeline")
        .resizable(true)
        .default_size(160.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Observed events");
                ui.text_edit_singleline(&mut runtime.filter);
            });
            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for entry in runtime.state.timeline.iter().rev().take(250).rev() {
                        let label = entry.observation.kind.label();
                        if !runtime.filter.is_empty()
                            && !label.contains(&runtime.filter)
                            && !entry.observation.observer_node.contains(&runtime.filter)
                        {
                            continue;
                        }
                        ui.horizontal(|ui| {
                            ui.monospace(format!("{:05}", entry.sequence));
                            ui.label(&entry.observation.observer_node);
                            ui.label(label);
                            ui.weak(format!("{:?}", entry.observation.provenance));
                        });
                    }
                });
        });
}

fn paint_graph(ui: &mut egui::Ui, runtime: &mut Runtime, now: f64) {
    let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    let rect = response.rect;
    if response.dragged_by(egui::PointerButton::Middle) {
        runtime.graph.pan += response.drag_delta();
    }
    if response.hovered() {
        let zoom = ui.ctx().input(|input| input.zoom_delta());
        runtime.graph.zoom = (runtime.graph.zoom * zoom).clamp(0.4, 2.5);
    }

    painter.rect_filled(rect, 0.0, Color32::from_rgb(11, 16, 32));
    for ((left, right), observers) in runtime.state.observed_edges() {
        let a = runtime.graph.screen_pos(&left, rect);
        let b = runtime.graph.screen_pos(&right, rect);
        painter.line_segment([a, b], Stroke::new(2.0, Color32::from_rgb(71, 85, 105)));
        painter.text(
            a.lerp(b, 0.5),
            Align2::CENTER_CENTER,
            observers.len().to_string(),
            FontId::monospace(10.0),
            Color32::GRAY,
        );
    }

    for animation in &runtime.state.animations {
        let progress = ((now - animation.started_at) / 1.8).clamp(0.0, 1.0) as f32;
        let alpha = ((1.0 - progress) * 255.0) as u8;
        if let Some(peer) = &animation.peer {
            let a = runtime.graph.screen_pos(&animation.node, rect);
            let b = runtime.graph.screen_pos(peer, rect);
            let color = match animation.kind {
                AnimationKind::PeerAdded => Color32::from_rgba_unmultiplied(34, 197, 94, alpha),
                _ => Color32::from_rgba_unmultiplied(239, 68, 68, alpha),
            };
            painter.line_segment([a, b], Stroke::new(5.0 * (1.0 - progress), color));
        }
    }

    let definitions = runtime.state.manifest.nodes.clone();
    for definition in definitions {
        let position = runtime.graph.screen_pos(&definition.id, rect);
        let node_rect = Rect::from_center_size(position, Vec2::splat(58.0));
        let node_response = ui.interact(
            node_rect,
            ui.id().with(&definition.id),
            Sense::click_and_drag(),
        );
        if node_response.dragged() {
            *runtime
                .graph
                .positions
                .entry(definition.id.clone())
                .or_default() += node_response.drag_delta() / runtime.graph.zoom;
        }
        if node_response.clicked() {
            runtime.selected = Some(definition.id.clone());
        }
        let snapshot = &runtime.state.nodes[&definition.id];
        let color = GraphView::node_color(definition.role, snapshot.transport);
        painter.circle_filled(position, 27.0, color);
        if runtime.selected.as_ref() == Some(&definition.id) {
            painter.circle_stroke(position, 31.0, Stroke::new(2.0, Color32::WHITE));
        }
        painter.text(
            position + Vec2::new(0.0, 39.0),
            Align2::CENTER_CENTER,
            &definition.id,
            FontId::proportional(13.0),
            Color32::WHITE,
        );
        for animation in runtime
            .state
            .animations
            .iter()
            .filter(|animation| animation.node == definition.id && animation.peer.is_none())
        {
            let progress = ((now - animation.started_at) / 1.8).clamp(0.0, 1.0) as f32;
            let radius = 32.0 + progress * 24.0;
            let alpha = ((1.0 - progress) * 230.0) as u8;
            let (shape, color) = match animation.kind {
                AnimationKind::Block => ("□", Color32::from_rgba_unmultiplied(96, 165, 250, alpha)),
                AnimationKind::DroppedTx => {
                    ("◇", Color32::from_rgba_unmultiplied(239, 68, 68, alpha))
                }
                _ => ("◇", Color32::from_rgba_unmultiplied(250, 204, 21, alpha)),
            };
            painter.text(
                position + Vec2::new(radius, -radius),
                Align2::CENTER_CENTER,
                shape,
                FontId::proportional(24.0),
                color,
            );
        }
    }
}

fn abbreviate(value: &str) -> String {
    if value.len() <= 18 {
        value.into()
    } else {
        format!("{}…{}", &value[..10], &value[value.len() - 6..])
    }
}

fn configure_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = Color32::from_rgb(15, 23, 42);
    ctx.set_visuals(visuals);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_empty_manifest() {
        assert!(
            validate_manifest(NetworkManifest {
                chain_id: 1,
                nodes: vec![]
            })
            .is_err()
        );
    }
    #[test]
    fn abbreviates_hash_without_losing_ends() {
        assert_eq!(abbreviate("0x1234567890abcdef1234"), "0x12345678…ef1234");
    }
}
