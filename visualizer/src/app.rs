use crate::{
    collector::CollectorClient, domain::*, graph::GraphView, reducer::NetworkState, rpc::RpcFleet,
};
use eframe::egui;
use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, TextStyle, Vec2};
use std::sync::{Arc, Mutex};
use web_time::Instant;

type ManifestResult = Result<NetworkManifest, String>;

struct Runtime {
    state: NetworkState,
    fleet: RpcFleet,
    collector: CollectorClient,
    graph: GraphView,
    selected: Option<NodeId>,
    paused: bool,
    filter: String,
    snapshot_pending: bool,
    snapshot_retry_at: f64,
    collector_error: Option<String>,
}

pub struct VisualizerApp {
    started: Instant,
    manifest_result: Arc<Mutex<Option<ManifestResult>>>,
    runtime: Option<Runtime>,
    snapshot_result: Arc<Mutex<Option<Result<String, String>>>>,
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
            snapshot_result: Arc::new(Mutex::new(None)),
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
                collector: CollectorClient::new(&manifest),
                state: NetworkState::new(manifest),
                graph,
                selected: None,
                paused: false,
                filter: String::new(),
                snapshot_pending: false,
                snapshot_retry_at: 0.0,
                collector_error: None,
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
        let snapshot_slot = self.snapshot_result.clone();
        let Some(runtime) = &mut self.runtime else {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
            return;
        };

        if runtime.collector.needs_snapshot
            && !runtime.snapshot_pending
            && now >= runtime.snapshot_retry_at
        {
            runtime.snapshot_pending = true;
            request_collector_snapshot(ctx.clone(), snapshot_slot.clone());
        }
        if let Some(result) = snapshot_slot
            .lock()
            .expect("snapshot result poisoned")
            .take()
        {
            runtime.snapshot_pending = false;
            match result {
                Ok(text) => match runtime.collector.apply_snapshot(&text, now) {
                    Ok(observations) => {
                        for observation in observations {
                            runtime.state.apply(observation);
                        }
                        runtime.collector_error = None;
                        runtime.snapshot_retry_at = 0.0;
                    }
                    Err(error) => {
                        runtime.collector_error = Some(error);
                        runtime.snapshot_retry_at = now + 5.0;
                    }
                },
                Err(error) => {
                    runtime.collector_error = Some(error);
                    runtime.snapshot_retry_at = now + 5.0;
                }
            }
        }
        runtime.state.observer_gap = runtime.collector.needs_snapshot;

        if !runtime.paused {
            for observation in runtime.fleet.tick(now) {
                runtime.state.apply(observation);
            }
            for observation in runtime.collector.tick(now) {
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
        // Slightly larger baseline typography improves readability on projected demos.
        let mut style = (**ui.style()).clone();
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(16.0));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(16.0));
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(14.0));
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(24.0));
        ui.set_style(style);
        let now = self.now();
        let Some(runtime) = &mut self.runtime else {
            show_manifest_status(ui, &self.manifest_result);
            return;
        };
        top_bar(ui, runtime, now);
        activity_panel(ui, runtime);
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

fn request_collector_snapshot(
    ctx: egui::Context,
    slot: Arc<Mutex<Option<Result<String, String>>>>,
) {
    ehttp::fetch(
        ehttp::Request::get("/collector/api/v1/snapshot"),
        move |result| {
            let parsed = result
                .map_err(|error| format!("collector snapshot unavailable: {error}"))
                .and_then(|response| {
                    response
                        .text()
                        .map(str::to_owned)
                        .ok_or_else(|| "collector snapshot was not UTF-8".to_owned())
                });
            *slot.lock().expect("snapshot result poisoned") = Some(parsed);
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
                runtime.collector.reconnect(now);
            }
            let observer_status = if runtime.collector.needs_snapshot {
                "observer reconciling"
            } else if runtime.collector.connected() {
                "observer live"
            } else {
                "observer reconnecting"
            };
            ui.label(observer_status);
            if runtime.state.observer_gap {
                ui.colored_label(Color32::YELLOW, "observer gap");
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

fn activity_panel(ctx: &mut egui::Ui, runtime: &Runtime) {
    egui::Panel::left("activity").default_size(190.0).resizable(true).show(ctx, |ui| {
        ui.heading("Live activity");
        let messages = runtime.state.timeline.iter().filter(|entry| matches!(entry.observation.kind, ObservationKind::PeerMessageReceived { .. })).count();
        ui.label(format!("{} received messages", messages));
        ui.label(format!("queue {} · dropped {}", runtime.state.observer_queue_depth, runtime.state.observer_dropped));
        if let Some(error) = &runtime.collector_error {
            ui.colored_label(Color32::YELLOW, format!("observer: {error}"));
        }
        ui.separator();
        ui.strong("Message colors");
        ui.colored_label(Color32::from_rgb(34, 211, 238), "PROPOSAL");
        ui.colored_label(Color32::from_rgb(251, 191, 36), "PREPARE");
        ui.colored_label(Color32::from_rgb(74, 222, 128), "COMMIT");
        ui.colored_label(Color32::from_rgb(232, 121, 249), "ROUNDCHANGE");
        ui.separator();
        ui.small("Bright wire pulses show an observed sender → receiver edge. Topology remains sampled RPC state.");
        ui.colored_label(Color32::from_rgb(250, 204, 21), "LOCAL BLOCK / TX = no peer provenance");
        ui.small("A missing proposal or propagation edge means evidence was not observed; it is not inferred.");
    });
}

fn inspector(ctx: &mut egui::Ui, runtime: &Runtime) {
    egui::Panel::right("inspector").default_size(320.0).min_size(320.0).show(ctx, |ui| {
        ui.heading("Inspector");
        let Some(selected) = &runtime.selected else { ui.label("Select a node."); return };
        let Some(definition) = runtime.state.manifest.nodes.iter().find(|node| &node.id == selected) else { return };
        let snapshot = &runtime.state.nodes[selected];
        ui.strong(&definition.id);
        if let Some(proposer) = &runtime.state.latest_observed_proposer { ui.label(format!("latest observed proposer: {proposer}")); ui.small("Observed Proposal evidence; not an absolute election result when decoding is incomplete."); }
        ui.label(format!("role: {:?}", definition.role));
        ui.label(format!("transport: {:?}", snapshot.transport));
        if let Some(detail) = &snapshot.transport_detail { ui.colored_label(Color32::YELLOW, detail); }
        if let Some((number, hash)) = &snapshot.latest_head { ui.label(format!("head: #{number}")); ui.monospace(abbreviate(hash)); }
        ui.separator(); ui.label("Observed peers");
        if snapshot.peers.is_empty() { ui.label("No current peer observations"); }
        for peer in &snapshot.peers { ui.monospace(peer); }
        ui.separator();
        ui.strong("Recent received messages");
        let mut shown = 0;
        for entry in runtime.state.timeline.iter().rev() {
            if &entry.observation.observer_node != selected { continue; }
            if let ObservationKind::PeerMessageReceived { sender_peer, message_type, message_code, payload_size, payload_hash, decoding, height, round, .. } = &entry.observation.kind {
                ui.label(format!("IN {} from {}", message_type.to_ascii_uppercase(), resolve_peer_id(&runtime.state.manifest, sender_peer)));
                ui.small(format!("code {message_code} · {payload_size} bytes · {} · h={height:?} r={round:?}", abbreviate(payload_hash)));
                ui.small(format!("decoding: {decoding}"));
                shown += 1;
                if shown == 6 { break; }
            }
        }
        if shown == 0 { ui.small("No received peer messages yet"); }
        ui.separator();
        ui.small("Topology is sampled RPC state. Bright wires represent observed received messages only.");
        ui.small("Block proposer and transaction/block sender are unknown unless a matching peer message was observed.");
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
        painter.line_segment([a, b], Stroke::new(2.0, Color32::from_rgb(51, 65, 85)));
        let midpoint = a.lerp(b, 0.5);
        painter.circle_filled(midpoint, 3.0, Color32::GRAY);
        let hover = Rect::from_center_size(midpoint, Vec2::splat(20.0));
        ui.interact(
            hover,
            ui.id().with(("edge-observers", &left, &right)),
            Sense::hover(),
        )
        .on_hover_text(format!(
            "{} observers report this sampled peer connection; this is not message traffic",
            observers.len()
        ));
    }

    for (animation_index, animation) in runtime.state.animations.iter().enumerate() {
        // Older bursts get a small visual age penalty so simultaneous events
        // remain readable without changing their recorded order.
        let lane = runtime
            .state
            .animations
            .iter()
            .enumerate()
            .filter(|(_, a)| a.node == animation.node && a.peer.is_some())
            .rev()
            .position(|(idx, _)| idx == animation_index)
            .unwrap_or(0) as f32;
        let visual_lane = lane.min(8.0);
        let lifetime = if matches!(animation.kind, AnimationKind::PeerMessage) {
            3.0
        } else {
            1.8
        };
        let progress = ((now - animation.started_at) / lifetime + (visual_lane as f64) * 0.025)
            .clamp(0.0, 1.0) as f32;
        let alpha = ((1.0 - progress) * 255.0 * (1.0 - visual_lane * 0.035).max(0.65)) as u8;
        if let Some(peer) = &animation.peer {
            let peer_id = resolve_peer_id(&runtime.state.manifest, peer);
            if !runtime.graph.positions.contains_key(&peer_id)
                || !runtime.graph.positions.contains_key(&animation.node)
            {
                continue;
            }
            let receiver = runtime.graph.screen_pos(&animation.node, rect);
            let sender = runtime.graph.screen_pos(&peer_id, rect);
            let color = animation_color(&animation.kind, animation.label.as_deref(), alpha);
            let head = sender.lerp(receiver, progress.min(1.0));
            let tail = sender.lerp(receiver, (progress - 0.24).max(0.0));
            painter.line_segment(
                [tail, head],
                Stroke::new(7.0 * (1.0 - progress).max(0.25), color),
            );
            painter.circle_filled(head, 5.0 * (1.0 - progress).max(0.35), color);
            if matches!(animation.kind, AnimationKind::PeerMessage) {
                // Stack active labels in deterministic per-node lanes. Newer
                // animations are closest to the node; older ones drift upward.
                let toast_pos =
                    receiver + Vec2::new(0.0, -48.0 - 30.0 * progress - lane.min(8.0) * 24.0);
                let toast_alpha = ((1.0 - progress) * 220.0) as u8;
                let label = animation.label.as_deref().unwrap_or("IN MESSAGE");
                painter.rect_filled(
                    Rect::from_center_size(toast_pos, Vec2::new(132.0, 22.0)),
                    6.0,
                    Color32::from_rgba_unmultiplied(15, 23, 42, toast_alpha),
                );
                painter.text(
                    toast_pos,
                    Align2::CENTER_CENTER,
                    label,
                    FontId::monospace(11.0),
                    color,
                );
            }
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
            FontId::proportional(14.0),
            Color32::WHITE,
        );
        for animation in runtime
            .state
            .animations
            .iter()
            .filter(|animation| animation.node == definition.id && animation.peer.is_none())
        {
            let lifetime = if matches!(animation.kind, AnimationKind::PeerMessage) {
                3.0
            } else {
                1.8
            };
            let progress = ((now - animation.started_at) / lifetime).clamp(0.0, 1.0) as f32;
            let radius = 32.0 + progress * 24.0;
            let alpha = ((1.0 - progress) * 230.0) as u8;
            let (shape, color) = match animation.kind {
                AnimationKind::LocalBlock => {
                    ("□", Color32::from_rgba_unmultiplied(96, 165, 250, alpha))
                }
                AnimationKind::DroppedTx => {
                    ("◇", Color32::from_rgba_unmultiplied(239, 68, 68, alpha))
                }
                _ => ("◇", Color32::from_rgba_unmultiplied(250, 204, 21, alpha)),
            };
            painter.text(
                position + Vec2::new(radius, -radius),
                Align2::CENTER_CENTER,
                shape,
                FontId::proportional(26.0),
                color,
            );
            let label = match animation.kind {
                AnimationKind::PeerMessage => "IN MESSAGE",
                AnimationKind::PeerAdded => "IN CONNECT",
                AnimationKind::PeerRemoved => "IN DISCONNECT",
                AnimationKind::LocalTx => "LOCAL TX",
                AnimationKind::DroppedTx => "IN DROP",
                AnimationKind::LocalBlock => "LOCAL BLOCK",
                AnimationKind::ProposerObserved => "PROPOSER OBSERVED",
            };
            let toast_pos = position + Vec2::new(0.0, -52.0 - 34.0 * progress);
            let toast_alpha = ((1.0 - progress) * 220.0) as u8;
            painter.rect_filled(
                Rect::from_center_size(toast_pos, Vec2::new(108.0, 22.0)),
                6.0,
                Color32::from_rgba_unmultiplied(15, 23, 42, toast_alpha),
            );
            painter.text(
                toast_pos,
                Align2::CENTER_CENTER,
                label,
                FontId::monospace(11.0),
                color,
            );
        }
    }
}

fn animation_color(kind: &AnimationKind, label: Option<&str>, alpha: u8) -> Color32 {
    let (r, g, b) = if matches!(kind, AnimationKind::PeerMessage) {
        let label = label.unwrap_or("");
        if label.contains("PROPOSAL") {
            (34, 211, 238)
        } else if label.contains("PREPARE") {
            (251, 191, 36)
        } else if label.contains("COMMIT") {
            (74, 222, 128)
        } else if label.contains("ROUND") {
            (232, 121, 249)
        } else {
            (148, 163, 184)
        }
    } else {
        match kind {
            AnimationKind::PeerAdded => (34, 197, 94),
            AnimationKind::PeerRemoved => (239, 68, 68),
            _ => (251, 191, 36),
        }
    };
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

fn resolve_peer_id(manifest: &NetworkManifest, peer: &str) -> NodeId {
    let key = peer
        .strip_prefix("enode://")
        .unwrap_or(peer)
        .split("@")
        .next()
        .unwrap_or(peer)
        .to_ascii_lowercase();
    manifest
        .nodes
        .iter()
        .find(|n| {
            n.id == peer
                || n.enode_id
                    .as_deref()
                    .map(|e| e.to_ascii_lowercase().contains(&key))
                    .unwrap_or(false)
        })
        .map(|n| n.id.clone())
        .unwrap_or_else(|| peer.to_owned())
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
