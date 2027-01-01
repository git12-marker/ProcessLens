//! Process Graph header, search popover, context strip, and split workspace shell.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

use egui::{
    Align, Area, Color32, CornerRadius, FontId, Key, Layout, Margin, Order, Rect, Response, Sense,
    Stroke, StrokeKind, TextEdit, UiBuilder, Vec2, pos2,
};
use processlens_core::{
    GraphLayoutMode, GraphPreferences, GraphViewMode, LayoutFilters, LayoutRegion,
    MAX_INSPECTOR_WIDTH_PX, MIN_INSPECTOR_WIDTH_PX, NodeSearchMatch, ProcessKey, ProcessRecord,
    RemovedRow, RoadmapMode, RoadmapModel, RoadmapOptions, SnapshotDiff, TimestampMs, WhyTarget,
    apply_tick_to_roadmap, get_node_by_id, search_roadmap_nodes,
};

use crate::a11y::{annotate_named_button, annotate_toggle_button};
use crate::icons::{IconName, draw_icon};
use crate::os::format_time_local;
use crate::theme::{BadgeTone, ThemeTokens, bold_font, pill_badge, semibold_font, toolbar_chip};
use crate::views::explorer_details::SignatureState;
use crate::views::graph_canvas::{
    GraphCanvasAction, GraphCanvasParams, GraphCanvasState, hub_has_preview_items,
    render_graph_canvas,
};
use crate::views::graph_inspector::{
    InspectorAction, InspectorCopiedField, InspectorState, InspectorTab, MAX_INSPECTOR_WIDTH,
    MIN_INSPECTOR_WIDTH, render_graph_inspector, render_inspector_splitter,
};
use crate::views::graph_outline::{OutlineAction, OutlineFilterKey, render_graph_outline};

/// Narrow-window threshold (in px) below which initial ancestor depth is capped.
pub const NARROW_WINDOW_WIDTH_PX: f32 = 1200.0;
/// Maximum initial ancestor depth used when viewport width is below [`NARROW_WINDOW_WIDTH_PX`].
pub const NARROW_DEFAULT_ANCESTOR_DEPTH: usize = 3;
/// Hard ceiling for ancestor traversal depth.
pub const MAX_ANCESTOR_DEPTH: usize = 32;
/// Default number of visible child cards before overflow.
pub const DEFAULT_MAX_CHILDREN: usize = 8;

const SPLITTER_WIDTH: f32 = 5.0;
const MAX_MISSED_TICKS: usize = 64;
const MAX_SEARCH_MATCHES: usize = 40;
/// Maximum number of entries retained in Process Graph `breadcrumb` / `back_stack`.
pub const MAX_HISTORY_LEN: usize = 64;

/// Entry stored in the Process Graph back stack and breadcrumb trail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BreadcrumbEntry {
    pub key: ProcessKey,
    pub label: String,
}

/// Computes effective ancestor traversal depth honoring the narrow-window `< 1200 px` cap.
pub fn effective_ancestor_depth(
    settings_depth: usize,
    override_depth: Option<usize>,
    viewport_width_px: f32,
) -> usize {
    let raw = override_depth.unwrap_or_else(|| {
        if viewport_width_px < NARROW_WINDOW_WIDTH_PX {
            settings_depth.min(NARROW_DEFAULT_ANCESTOR_DEPTH)
        } else {
            settings_depth
        }
    });
    raw.clamp(1, MAX_ANCESTOR_DEPTH)
}

/// Persistent UI and model state for the Process Graph view.
#[derive(Debug, Clone)]
pub struct ProcessGraphState {
    pub model: Option<Arc<RoadmapModel>>,
    pub loading: bool,
    pub error: Option<String>,
    pub pending_gen: u64,
    pub pending_key: Option<ProcessKey>,
    pub focus_key: Option<ProcessKey>,
    pub back_stack: Vec<BreadcrumbEntry>,
    pub breadcrumb: Vec<BreadcrumbEntry>,
    pub selected_node_id: Option<String>,
    pub expanded_hubs: BTreeSet<String>,
    pub filters: LayoutFilters,
    pub view_mode: GraphViewMode,
    pub layout_mode: GraphLayoutMode,
    pub side_panel_open: bool,
    pub inspector: InspectorState,
    pub canvas: GraphCanvasState,
    pub last_why_trigger_id: Option<egui::Id>,
    pub search_query: String,
    pub search_popover_open: bool,
    pub search_popover_rect: Option<Rect>,
    pub search_active_index: usize,
    pub search_scroll_active_into_view: bool,
    pub focus_search_requested: bool,
    pub search_input_id: Option<egui::Id>,
    pub hint_dismissed: bool,
    pub ancestor_depth_override: Option<usize>,
    pub last_reconciled_seq: u64,
    pub missed_ticks: VecDeque<(u64, TimestampMs, SnapshotDiff)>,
    pub missed_ticks_overflowed: bool,
}

impl Default for ProcessGraphState {
    fn default() -> Self {
        Self {
            model: None,
            loading: false,
            error: None,
            pending_gen: 0,
            pending_key: None,
            focus_key: None,
            back_stack: Vec::new(),
            breadcrumb: Vec::new(),
            selected_node_id: None,
            expanded_hubs: BTreeSet::new(),
            filters: LayoutFilters::default(),
            view_mode: GraphViewMode::Canvas,
            layout_mode: GraphLayoutMode::Standard,
            side_panel_open: true,
            inspector: InspectorState::default(),
            canvas: GraphCanvasState::default(),
            last_why_trigger_id: None,
            search_query: String::new(),
            search_popover_open: true,
            search_popover_rect: None,
            search_active_index: 0,
            search_scroll_active_into_view: false,
            focus_search_requested: false,
            search_input_id: None,
            hint_dismissed: false,
            ancestor_depth_override: None,
            last_reconciled_seq: 0,
            missed_ticks: VecDeque::new(),
            missed_ticks_overflowed: false,
        }
    }
}

impl ProcessGraphState {
    /// Seeds a new [`ProcessGraphState`] from persisted [`GraphPreferences`].
    pub fn from_preferences(prefs: GraphPreferences) -> Self {
        let mut st = Self::default();
        st.apply_preferences(prefs);
        st
    }

    /// Applies persisted [`GraphPreferences`] without touching session-transient filters or lock.
    pub fn apply_preferences(&mut self, prefs: GraphPreferences) {
        self.layout_mode = prefs.layout_mode;
        self.view_mode = prefs.view_mode;
        self.canvas.show_minimap = prefs.show_minimap;
        self.side_panel_open = prefs.inspector_open;
        self.inspector.width = f32::from(
            prefs
                .inspector_width_px
                .clamp(MIN_INSPECTOR_WIDTH_PX, MAX_INSPECTOR_WIDTH_PX),
        );
        self.hint_dismissed = prefs.hint_dismissed;
        self.canvas.hint_dismissed = prefs.hint_dismissed;
    }

    /// Snapshots the currently active persistable [`GraphPreferences`].
    pub fn current_preferences(&self) -> GraphPreferences {
        GraphPreferences {
            layout_mode: self.layout_mode,
            view_mode: self.view_mode,
            show_minimap: self.canvas.show_minimap,
            inspector_open: self.side_panel_open,
            inspector_width_px: (self.inspector.width.round() as u16)
                .clamp(MIN_INSPECTOR_WIDTH_PX, MAX_INSPECTOR_WIDTH_PX),
            hint_dismissed: self.hint_dismissed || self.canvas.hint_dismissed,
        }
    }

    /// Returns the sanitized [`RoadmapOptions`] for the current viewport width and override.
    pub fn options(&self, settings_depth: usize, viewport_width_px: f32) -> RoadmapOptions {
        RoadmapOptions {
            ancestor_depth: effective_ancestor_depth(
                settings_depth,
                self.ancestor_depth_override,
                viewport_width_px,
            ),
            max_children: DEFAULT_MAX_CHILDREN,
        }
    }

    /// Transitions focus to `key`, updating `back_stack` and `breadcrumb`.
    pub fn open(&mut self, key: ProcessKey, label: String, push_history: bool) {
        let prev_key = self.focus_key;
        let prev_label = self
            .model
            .as_ref()
            .map(|m| m.focus.label.clone())
            .or_else(|| {
                prev_key.and_then(|pk| {
                    self.breadcrumb
                        .last()
                        .filter(|b| b.key == pk)
                        .map(|b| b.label.clone())
                })
            });

        if push_history
            && let (Some(pk), Some(pl)) = (prev_key, prev_label)
            && pk != key
        {
            if let Some(existing_idx) = self.breadcrumb.iter().position(|b| b.key == key) {
                self.breadcrumb.truncate(existing_idx + 1);
                self.back_stack = self.breadcrumb[..existing_idx].to_vec();
            } else {
                self.back_stack.push(BreadcrumbEntry { key: pk, label: pl });
                self.breadcrumb.push(BreadcrumbEntry { key, label });
                if self.breadcrumb.len() > MAX_HISTORY_LEN {
                    let excess = self.breadcrumb.len() - MAX_HISTORY_LEN;
                    self.breadcrumb.drain(..excess);
                    self.back_stack =
                        self.breadcrumb[..self.breadcrumb.len().saturating_sub(1)].to_vec();
                }
            }
        } else if !push_history || self.breadcrumb.is_empty() {
            self.back_stack.clear();
            self.breadcrumb = vec![BreadcrumbEntry { key, label }];
        }

        self.focus_key = Some(key);
        self.ancestor_depth_override = None;
        self.expanded_hubs.clear();
        self.search_query.clear();
        self.inspector.set_tab(InspectorTab::Details);
        self.loading = true;
        self.error = None;
    }

    /// Pops one entry from `back_stack`, returning its [`ProcessKey`] when available.
    pub fn go_back(&mut self) -> Option<ProcessKey> {
        let prev = self.back_stack.pop()?;
        if self.breadcrumb.len() > 1 {
            self.breadcrumb.pop();
        } else {
            self.breadcrumb = vec![prev.clone()];
        }
        self.focus_key = Some(prev.key);
        self.ancestor_depth_override = None;
        self.expanded_hubs.clear();
        self.search_query.clear();
        self.inspector.set_tab(InspectorTab::Details);
        self.loading = true;
        self.error = None;
        Some(prev.key)
    }

    /// Jumps directly to `breadcrumb[index]`, trimming downstream entries.
    pub fn jump_to_breadcrumb(&mut self, index: usize) -> Option<ProcessKey> {
        let target = self.breadcrumb.get(index)?.clone();
        self.breadcrumb.truncate(index + 1);
        self.back_stack = self.breadcrumb[..index].to_vec();
        self.focus_key = Some(target.key);
        self.ancestor_depth_override = None;
        self.expanded_hubs.clear();
        self.search_query.clear();
        self.inspector.set_tab(InspectorTab::Details);
        self.loading = true;
        self.error = None;
        Some(target.key)
    }

    /// Extends ancestor traversal depth by `+3`, clamped to [`MAX_ANCESTOR_DEPTH`].
    pub fn extend_ancestors(&mut self, settings_depth: usize, viewport_width_px: f32) {
        let current = self
            .options(settings_depth, viewport_width_px)
            .ancestor_depth;
        self.ancestor_depth_override = Some((current + 3).min(MAX_ANCESTOR_DEPTH));
    }

    /// Expands a collapsed resource hub (if any), selects the target (or owning overflow node),
    /// centers off-screen targets on canvas, opens Inspector pre-filtered to hub/overflow items,
    /// and clears search.
    pub fn reveal_match(&mut self, m: &NodeSearchMatch) {
        if let Some(hub_id) = &m.collapsed_hub_id
            && hub_id.starts_with("hub:")
        {
            self.expanded_hubs.insert(hub_id.clone());
        }

        if let Some(tab) = m.inspect_tab {
            self.selected_node_id = Some(m.id.clone());
            self.canvas.pending_center_node_id = Some(m.id.clone());
            let is_hub_header = m.collapsed_hub_id.is_none()
                && self.model.as_ref().is_some_and(|model| {
                    m.id == model.modules_hub.id
                        || m.id == model.network_hub.id
                        || m.id == model.services_hub.id
                })
                && matches!(
                    m.label.as_str(),
                    "modules" | "network endpoints" | "services"
                );
            let filter = (!is_hub_header).then(|| m.label.clone());
            self.inspector
                .focus_tab_with_filter(InspectorTab::from_hub_kind(tab), filter);
        } else if m.region == LayoutRegion::Children
            && let Some(overflow_id) = &m.collapsed_hub_id
        {
            self.selected_node_id = Some(overflow_id.clone());
            self.canvas.pending_center_node_id = Some(overflow_id.clone());
            self.inspector
                .focus_tab_with_filter(InspectorTab::Children, Some(m.label.clone()));
        } else {
            self.selected_node_id = Some(m.id.clone());
            self.canvas.pending_center_node_id = Some(m.id.clone());
            if let Some(model) = &self.model {
                if m.id == model.modules_hub.id {
                    self.inspector
                        .focus_tab_with_filter(InspectorTab::Modules, None);
                } else if m.id == model.network_hub.id {
                    self.inspector
                        .focus_tab_with_filter(InspectorTab::Network, None);
                } else if m.id == model.services_hub.id {
                    self.inspector
                        .focus_tab_with_filter(InspectorTab::Services, None);
                } else if m.id == format!("overflow:{}", model.focus.id) {
                    self.inspector
                        .focus_tab_with_filter(InspectorTab::Children, None);
                } else {
                    self.inspector.set_tab(InspectorTab::Details);
                }
            }
        }
        self.side_panel_open = true;
        self.search_query.clear();
        self.search_active_index = 0;
        self.search_scroll_active_into_view = false;
    }

    /// Returns `true` if a node is selected or hover highlighting is active on the canvas.
    pub fn has_highlight(&self) -> bool {
        self.selected_node_id.is_some() || self.canvas.has_highlight()
    }

    /// Clears node selection and transient canvas hover highlight.
    pub fn clear_highlight(&mut self) {
        self.selected_node_id = None;
        self.canvas.clear_highlight();
    }

    /// Selects a node ID and focuses the corresponding Inspector tab.
    pub fn select_node(&mut self, node_id: String) {
        if let Some(model) = &self.model {
            if node_id == model.modules_hub.id {
                self.inspector.set_tab(InspectorTab::Modules);
            } else if node_id == model.network_hub.id {
                self.inspector.set_tab(InspectorTab::Network);
            } else if node_id == model.services_hub.id {
                self.inspector.set_tab(InspectorTab::Services);
            } else if node_id == format!("overflow:{}", model.focus.id) {
                self.inspector.set_tab(InspectorTab::Children);
            } else {
                self.inspector.set_tab(InspectorTab::Details);
            }
        }
        self.selected_node_id = Some(node_id);
        self.side_panel_open = true;
    }

    /// Applies a `WorkerResponse::Roadmap`, discarding stale generations or mismatched keys.
    ///
    /// Preserves the current selection during same-focus refreshes when the node still
    /// exists; resets to the new focus node when navigating to another process.
    pub fn handle_roadmap_response(
        &mut self,
        generation: u64,
        key: ProcessKey,
        result: Result<RoadmapModel, String>,
    ) -> bool {
        if generation != self.pending_gen || self.focus_key != Some(key) {
            return false;
        }
        self.loading = false;
        match result {
            Ok(model) => {
                let same_focus = self
                    .model
                    .as_ref()
                    .is_some_and(|prev| prev.focus.id == model.focus.id);
                if same_focus {
                    let prev_selected = self.selected_node_id.clone();
                    let keep_selection = prev_selected
                        .as_deref()
                        .is_some_and(|id| selectable_node_exists(&model, id));
                    if prev_selected.is_some() && !keep_selection {
                        let overflow_id = format!("overflow:{}", model.focus.id);
                        if prev_selected.as_deref() == Some(overflow_id.as_str())
                            && model.total_children_count == 0
                        {
                            self.inspector.set_tab(InspectorTab::Details);
                        }
                        self.selected_node_id = Some(model.focus.id.clone());
                    }
                } else {
                    self.selected_node_id = Some(model.focus.id.clone());
                }
                if let Some(last) = self.breadcrumb.last_mut()
                    && last.key == key
                {
                    last.label = model.focus.label.clone();
                }
                self.model = Some(Arc::new(model));
                self.error = None;
            }
            Err(err) => {
                self.error = Some(err);
            }
        }
        true
    }

    /// Synchronizes live/paused badge mode without disturbing historical snapshots.
    pub fn sync_mode(&mut self, paused: bool) {
        let target = if paused {
            RoadmapMode::Paused
        } else {
            RoadmapMode::Live
        };
        if let Some(model) = &mut self.model
            && model.mode != RoadmapMode::Historical
            && model.mode != target
        {
            Arc::make_mut(model).mode = target;
        }
    }

    /// Buffers a snapshot tick diff so it can be replayed immediately upon returning to Graph view.
    pub fn record_snapshot_tick(
        &mut self,
        seq: u64,
        sampled_at_ms: TimestampMs,
        diff: SnapshotDiff,
    ) {
        if seq <= self.last_reconciled_seq {
            return;
        }
        if self.missed_ticks.len() >= MAX_MISSED_TICKS {
            self.missed_ticks.pop_front();
            self.missed_ticks_overflowed = true;
        }
        self.missed_ticks.push_back((seq, sampled_at_ms, diff));
    }

    /// Replays all buffered ticks with `seq > last_reconciled_seq`, returning any focus exit times.
    pub fn reconcile_missed_ticks(
        &mut self,
        show_exited_children: bool,
        format_time: impl Fn(TimestampMs) -> String,
    ) -> Vec<TimestampMs> {
        let mut focus_exits = Vec::new();
        let Some(model_arc) = &mut self.model else {
            return focus_exits;
        };
        while let Some((seq, sampled_at_ms, diff)) = self.missed_ticks.pop_front() {
            if seq <= self.last_reconciled_seq {
                continue;
            }
            let outcome = apply_tick_to_roadmap(
                Arc::make_mut(model_arc),
                &diff,
                sampled_at_ms,
                show_exited_children,
                &format_time,
            );
            if let Some(ts) = outcome.focus_exited_at_ms {
                focus_exits.push(ts);
            }
            self.last_reconciled_seq = seq;
        }
        focus_exits
    }

    /// Safety-net reconciliation against the latest live process map after cache hits or queue overflow.
    pub fn reconcile_against_records(
        &mut self,
        records_by_id: &BTreeMap<String, ProcessRecord>,
        sampled_at_ms: TimestampMs,
        show_exited_children: bool,
        format_time: impl Fn(TimestampMs) -> String,
    ) -> Vec<TimestampMs> {
        self.missed_ticks_overflowed = false;
        let Some(model) = &self.model else {
            return Vec::new();
        };
        if model.mode == RoadmapMode::Historical || records_by_id.is_empty() {
            return Vec::new();
        }
        let mut removed = Vec::new();
        let mut push_if_missing = |id: &str, key: Option<ProcessKey>, name: &str| {
            if !records_by_id.contains_key(id)
                && let Some(k) = key
            {
                removed.push(RemovedRow {
                    id: id.to_string(),
                    key: k,
                    name: name.to_string(),
                });
            }
        };
        push_if_missing(&model.focus.id, model.focus.key, &model.focus.label);
        for anc in &model.ancestors {
            if anc.is_alive && anc.kind == processlens_core::NodeKind::Process {
                push_if_missing(&anc.id, anc.key, &anc.label);
            }
        }
        for child in model.children.iter().chain(model.overflow_children.iter()) {
            if child.is_alive {
                push_if_missing(&child.id, child.key, &child.label);
            }
        }
        if removed.is_empty() {
            return Vec::new();
        }
        let synthetic = SnapshotDiff {
            removed,
            ..SnapshotDiff::default()
        };
        let Some(model_arc) = &mut self.model else {
            return Vec::new();
        };
        let outcome = apply_tick_to_roadmap(
            Arc::make_mut(model_arc),
            &synthetic,
            sampled_at_ms,
            show_exited_children,
            format_time,
        );
        outcome.focus_exited_at_ms.into_iter().collect()
    }
}

/// Actions emitted by [`render_process_graph`].
#[derive(Debug, Clone, PartialEq)]
pub enum ProcessGraphAction {
    None,
    Back,
    BackToExplorer,
    JumpBreadcrumb(usize),
    Refresh,
    Recenter(ProcessKey, String),
    ExtendAncestors,
    OpenWhy(WhyTarget),
    VerifySignature(ProcessKey),
    Copy {
        field: InspectorCopiedField,
        label: &'static str,
        value: String,
    },
}

/// Renders the Process Graph header, context strip, historical banner, left pane, and Inspector.
#[allow(clippy::too_many_arguments)]
pub fn render_process_graph(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    state: &mut ProcessGraphState,
    signatures: &HashMap<ProcessKey, SignatureState>,
    records_by_id: &BTreeMap<String, ProcessRecord>,
    hide_sensitive: bool,
    reduce_motion: bool,
) -> ProcessGraphAction {
    let mut action = ProcessGraphAction::None;

    // Keyboard shortcuts when no text input, modal, or popup owns focus.
    if !ui.ctx().text_edit_focused()
        && !ui.ctx().any_popup_open()
        && !crate::shortcuts::is_modal_open(ui.ctx())
    {
        let (alt_left, slash) = ui.ctx().input(|i| {
            let mut alt_left = false;
            let mut slash = false;
            for ev in &i.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = ev
                {
                    if *key == Key::ArrowLeft && modifiers.alt && !modifiers.ctrl {
                        alt_left = true;
                    } else if *key == Key::Slash
                        && !modifiers.ctrl
                        && !modifiers.alt
                        && !modifiers.command
                        && !modifiers.shift
                    {
                        slash = true;
                    }
                }
            }
            (alt_left, slash)
        });
        if alt_left && !state.back_stack.is_empty() {
            action = ProcessGraphAction::Back;
        } else if slash {
            state.focus_search_requested = true;
            ui.ctx().request_repaint();
        }
    }

    let Some(model_snapshot) = state.model.clone() else {
        if state.loading {
            render_centered_state(
                ui,
                tokens,
                IconName::Map,
                "Building process graph…",
                "Reading origin chain, live children, loaded modules, network endpoints, and hosted services.",
                None,
            );
        } else if let Some(err) = &state.error {
            let mut retry = false;
            let mut back = false;
            render_centered_state(
                ui,
                tokens,
                IconName::Alert,
                "Could not load the process graph.",
                err,
                Some(&mut |ui: &mut egui::Ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let try_resp = draw_primary_btn(ui, tokens, None, "Try again");
                        annotate_named_button(&try_resp, "Try again");
                        if try_resp.clicked() {
                            retry = true;
                        }
                        let back_resp = draw_header_btn(ui, tokens, None, "Back to Explorer", true)
                            .on_hover_text("Back to Explorer (Esc)");
                        annotate_named_button(&back_resp, "Back to Explorer");
                        if back_resp.clicked() {
                            back = true;
                        }
                    });
                }),
            );
            if retry {
                action = ProcessGraphAction::Refresh;
            } else if back {
                action = ProcessGraphAction::BackToExplorer;
            }
        } else {
            let mut back = false;
            render_centered_state(
                ui,
                tokens,
                IconName::Map,
                "No process selected",
                "Choose a process in Explorer to open its Process Graph.",
                Some(&mut |ui: &mut egui::Ui| {
                    let back_resp = draw_header_btn(ui, tokens, None, "Back to Explorer", true)
                        .on_hover_text("Back to Explorer (Esc)");
                    annotate_named_button(&back_resp, "Back to Explorer");
                    if back_resp.clicked() {
                        back = true;
                    }
                }),
            );
            if back {
                action = ProcessGraphAction::BackToExplorer;
            }
        }
        return action;
    };

    ui.scope_builder(
        UiBuilder::new()
            .id_salt("process_graph_section")
            .accessibility_role(egui::accesskit::Role::Region)
            .accessibility_label("Process Graph"),
        |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;

                if model_snapshot.mode == RoadmapMode::Historical
                    && render_historical_banner(ui, tokens, &model_snapshot)
                {
                    action = ProcessGraphAction::BackToExplorer;
                }

                if let Some(err) = state.error.clone()
                    && render_error_banner(ui, tokens, &err)
                    && action == ProcessGraphAction::None
                {
                    action = ProcessGraphAction::Refresh;
                }

                let (header_action, search_popover_rect) =
                    render_two_bar_header(ui, tokens, state, &model_snapshot, hide_sensitive);
                if action == ProcessGraphAction::None && header_action != ProcessGraphAction::None {
                    action = header_action;
                }

                // Body: Left pane (Canvas placeholder slot or Outline) + optional splitter + Inspector
                let body_rect = ui.available_rect_before_wrap();
                let inspector_w = if state.side_panel_open {
                    state
                        .inspector
                        .width
                        .clamp(MIN_INSPECTOR_WIDTH, MAX_INSPECTOR_WIDTH)
                        .min((body_rect.width() - 280.0).max(MIN_INSPECTOR_WIDTH))
                } else {
                    0.0
                };
                let splitter_w = if state.side_panel_open {
                    SPLITTER_WIDTH
                } else {
                    0.0
                };
                let left_w = (body_rect.width() - inspector_w - splitter_w).max(160.0);

                let left_rect =
                    Rect::from_min_size(body_rect.min, Vec2::new(left_w, body_rect.height()));
                let mut left_ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(left_rect)
                        .id_salt("process_graph_left_pane"),
                );
                match state.view_mode {
                    GraphViewMode::Canvas => {
                        state.canvas.hint_dismissed = state.hint_dismissed;
                        let inspector_owns_arrows =
                            state.inspector.owns_horizontal_arrows(left_ui.ctx());
                        let canvas_action = render_graph_canvas(
                            &mut left_ui,
                            tokens,
                            &mut state.canvas,
                            GraphCanvasParams {
                                model: &model_snapshot,
                                selected_node_id: state.selected_node_id.as_deref(),
                                expanded_hubs: &state.expanded_hubs,
                                filters: state.filters,
                                layout_mode: state.layout_mode,
                                search_query: &state.search_query,
                                records_by_id,
                                hide_sensitive,
                                search_popover_rect,
                                inspector_owns_arrows,
                                reduce_motion,
                            },
                        );
                        if action == ProcessGraphAction::None {
                            action = apply_canvas_action(
                                state,
                                &model_snapshot,
                                canvas_action,
                                left_ui.ctx(),
                            );
                        }
                    }
                    GraphViewMode::Outline => {
                        let outline_action = render_graph_outline(
                            &mut left_ui,
                            tokens,
                            &model_snapshot,
                            state.filters,
                            &state.search_query,
                            hide_sensitive,
                        );
                        if action == ProcessGraphAction::None {
                            action = apply_outline_action(state, outline_action);
                        }
                    }
                }

                if state.side_panel_open {
                    let splitter_rect = Rect::from_min_size(
                        pos2(left_rect.right(), body_rect.top()),
                        Vec2::new(SPLITTER_WIDTH, body_rect.height()),
                    );
                    render_inspector_splitter(ui, tokens, splitter_rect, &mut state.inspector);

                    let insp_rect = Rect::from_min_size(
                        pos2(splitter_rect.right(), body_rect.top()),
                        Vec2::new(inspector_w, body_rect.height()),
                    );
                    let mut insp_ui = ui.new_child(
                        UiBuilder::new()
                            .max_rect(insp_rect)
                            .id_salt("process_graph_inspector_pane"),
                    );
                    let selected_id = state
                        .selected_node_id
                        .as_deref()
                        .unwrap_or(model_snapshot.focus.id.as_str());
                    let selected_node = get_node_by_id(&model_snapshot, selected_id, &|ts| {
                        format_time_local(Some(ts))
                    });
                    let insp_action = render_graph_inspector(
                        &mut insp_ui,
                        tokens,
                        &model_snapshot,
                        selected_node.as_ref(),
                        &mut state.inspector,
                        signatures,
                        hide_sensitive,
                    );
                    if action == ProcessGraphAction::None {
                        action = apply_inspector_action(state, insp_action);
                    }
                }
            });
        },
    );

    action
}

fn selectable_node_exists(model: &RoadmapModel, id: &str) -> bool {
    if model.focus.id == id
        || model.modules_hub.id == id
        || model.network_hub.id == id
        || model.services_hub.id == id
    {
        return true;
    }
    if id == format!("overflow:{}", model.focus.id) {
        return !model.overflow_children.is_empty() || model.children.len() > DEFAULT_MAX_CHILDREN;
    }
    model.ancestors.iter().any(|n| n.id == id) || model.children.iter().any(|n| n.id == id)
}

fn apply_canvas_action(
    state: &mut ProcessGraphState,
    model: &RoadmapModel,
    canvas: GraphCanvasAction,
    ctx: &egui::Context,
) -> ProcessGraphAction {
    if canvas != GraphCanvasAction::None {
        ctx.request_repaint();
    }
    match canvas {
        GraphCanvasAction::None => ProcessGraphAction::None,
        GraphCanvasAction::SelectNode(id) => {
            state.select_node(id);
            ProcessGraphAction::None
        }
        GraphCanvasAction::SelectHubItem {
            hub_id,
            filter_query,
        } => {
            let tab = if hub_id == model.modules_hub.id {
                InspectorTab::Modules
            } else if hub_id == model.network_hub.id {
                InspectorTab::Network
            } else if hub_id == model.services_hub.id {
                InspectorTab::Services
            } else {
                InspectorTab::Details
            };
            state.selected_node_id = Some(hub_id);
            state
                .inspector
                .focus_tab_with_filter(tab, Some(filter_query));
            state.side_panel_open = true;
            ProcessGraphAction::None
        }
        GraphCanvasAction::ClearSelection => {
            state.clear_highlight();
            ProcessGraphAction::None
        }
        GraphCanvasAction::ToggleHub(hub_id) => {
            if hub_has_preview_items(model, &hub_id) {
                if !state.expanded_hubs.remove(&hub_id) {
                    state.expanded_hubs.insert(hub_id.clone());
                }
                state.select_node(hub_id);
            } else {
                state.select_node(hub_id);
            }
            ProcessGraphAction::None
        }
        GraphCanvasAction::Recenter(key, label) => ProcessGraphAction::Recenter(key, label),
        GraphCanvasAction::OpenWhy(target, trigger_id) => {
            state.last_why_trigger_id = Some(trigger_id);
            ProcessGraphAction::OpenWhy(target)
        }
        GraphCanvasAction::DismissHint => {
            state.hint_dismissed = true;
            state.canvas.hint_dismissed = true;
            ProcessGraphAction::None
        }
    }
}

fn apply_outline_action(
    state: &mut ProcessGraphState,
    outline: OutlineAction,
) -> ProcessGraphAction {
    match outline {
        OutlineAction::None => ProcessGraphAction::None,
        OutlineAction::Recenter(key, label) => ProcessGraphAction::Recenter(key, label),
        OutlineAction::OpenWhy(target) => ProcessGraphAction::OpenWhy(target),
        OutlineAction::ExtendAncestors => ProcessGraphAction::ExtendAncestors,
        OutlineAction::RestoreFilter(key) => {
            match key {
                OutlineFilterKey::Children => state.filters.children = true,
                OutlineFilterKey::Modules => state.filters.modules = true,
                OutlineFilterKey::Network => state.filters.network = true,
                OutlineFilterKey::Services => state.filters.services = true,
            }
            ProcessGraphAction::None
        }
        OutlineAction::OpenHubTab(tab) => {
            state.inspector.set_tab(tab);
            state.side_panel_open = true;
            ProcessGraphAction::None
        }
        OutlineAction::InspectHub { hub_id, tab } => {
            state.selected_node_id = Some(hub_id);
            state.inspector.set_tab(tab);
            state.side_panel_open = true;
            ProcessGraphAction::None
        }
    }
}

fn apply_inspector_action(
    state: &mut ProcessGraphState,
    insp: InspectorAction,
) -> ProcessGraphAction {
    match insp {
        InspectorAction::None | InspectorAction::TabChanged(_) => ProcessGraphAction::None,
        InspectorAction::Close => {
            state.side_panel_open = false;
            ProcessGraphAction::None
        }
        InspectorAction::Recenter(key, label) => ProcessGraphAction::Recenter(key, label),
        InspectorAction::OpenWhy(target) => ProcessGraphAction::OpenWhy(target),
        InspectorAction::VerifySignature(key) => ProcessGraphAction::VerifySignature(key),
        InspectorAction::Copy {
            field,
            label,
            value,
        } => ProcessGraphAction::Copy {
            field,
            label,
            value,
        },
    }
}

fn render_error_banner(ui: &mut egui::Ui, tokens: &ThemeTokens, error: &str) -> bool {
    let mut retry_clicked = false;
    let frame_resp = egui::Frame::new()
        .fill(tokens.danger_soft)
        .inner_margin(Margin::symmetric(12, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (ic_rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                draw_icon(ui.painter(), ic_rect, IconName::Alert, tokens.danger);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(error)
                            .font(FontId::proportional(tokens.text_xs))
                            .color(tokens.danger),
                    )
                    .wrap(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let btn = draw_header_btn(ui, tokens, None, "Try again", true);
                    annotate_named_button(&btn, "Try again");
                    if btn.clicked() {
                        retry_clicked = true;
                    }
                });
            });
        })
        .response;
    ui.painter().hline(
        frame_resp.rect.x_range(),
        frame_resp.rect.bottom() - 0.5,
        Stroke::new(1.0, tokens.danger_border),
    );
    ui.ctx().accesskit_node_builder(frame_resp.id, |node| {
        node.set_role(egui::accesskit::Role::Alert);
        node.set_label(error.to_string());
    });
    retry_clicked
}

fn render_historical_banner(ui: &mut egui::Ui, tokens: &ThemeTokens, model: &RoadmapModel) -> bool {
    let mut back_clicked = false;
    let time_part = model
        .focus
        .exited_at_ms
        .map(|ts| format!(" at {}", format_time_local(Some(ts))))
        .unwrap_or_default();
    let frame_resp = egui::Frame::new()
        .fill(tokens.exited_soft)
        .inner_margin(Margin::symmetric(12, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    &model.focus.label,
                    0.0,
                    egui::TextFormat {
                        font_id: bold_font(tokens.text_xs),
                        color: tokens.exited,
                        ..Default::default()
                    },
                );
                job.append(
                    &format!(" exited{time_part}. Showing the last known snapshot."),
                    0.0,
                    egui::TextFormat {
                        font_id: FontId::proportional(tokens.text_xs),
                        color: tokens.exited,
                        ..Default::default()
                    },
                );
                ui.add(egui::Label::new(job).wrap());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let btn = draw_header_btn(ui, tokens, None, "Back to Explorer", true)
                        .on_hover_text("Back to Explorer (Esc)");
                    annotate_named_button(&btn, "Back to Explorer");
                    if btn.clicked() {
                        back_clicked = true;
                    }
                });
            });
        })
        .response;
    ui.painter().hline(
        frame_resp.rect.x_range(),
        frame_resp.rect.bottom() - 0.5,
        Stroke::new(1.0, tokens.exited_border),
    );
    ui.ctx().accesskit_node_builder(frame_resp.id, |node| {
        node.set_role(egui::accesskit::Role::Status);
        node.set_label(format!(
            "{} exited{time_part}. Showing the last known snapshot.",
            model.focus.label
        ));
    });
    back_clicked
}

fn render_two_bar_header(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    state: &mut ProcessGraphState,
    model: &RoadmapModel,
    hide_sensitive: bool,
) -> (ProcessGraphAction, Option<Rect>) {
    let mut action = ProcessGraphAction::None;
    let mut search_box_rect = Rect::NOTHING;

    let hdr_resp = egui::Frame::new()
        .fill(tokens.paper_2)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 8.0;

                // Row 1: Back/Explorer + breadcrumb + mode pill | Search + Layout + View + Refresh + Inspector
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    let can_back = !state.back_stack.is_empty();
                    let back_label = if can_back { "Back" } else { "Explorer" };
                    let back_tip = if can_back {
                        "Go back (Alt+Left)"
                    } else {
                        "Back to Explorer (Esc)"
                    };
                    let back_resp = draw_header_btn(
                        ui,
                        tokens,
                        Some(IconName::ChevronLeft),
                        back_label,
                        true,
                    )
                    .on_hover_text(back_tip);
                    annotate_named_button(&back_resp, back_label);
                    if back_resp.clicked() {
                        action = if can_back {
                            ProcessGraphAction::Back
                        } else {
                            ProcessGraphAction::BackToExplorer
                        };
                    }

                    // Mode pill
                    match model.mode {
                        RoadmapMode::Live => {
                            let _ = draw_live_pill(ui, tokens);
                        }
                        RoadmapMode::Paused => {
                            let _ = pill_badge(
                                ui,
                                tokens,
                                BadgeTone::Paused,
                                Some(IconName::Pause),
                                "Paused",
                            );
                        }
                        RoadmapMode::Historical => {
                            let _ = pill_badge(
                                ui,
                                tokens,
                                BadgeTone::Exited,
                                Some(IconName::Clock),
                                "Historical",
                            );
                        }
                    }

                    // Breadcrumb trail (compact horizontal scroll budget so right controls never clip)
                    let crumbs = state.breadcrumb.clone();
                    let right_reserve = 648.0_f32.min(ui.available_width() * 0.7);
                    let crumb_max_w = (ui.available_width() - right_reserve).max(80.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(crumb_max_w, 24.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            egui::ScrollArea::horizontal()
                                .id_salt("pg_breadcrumb_scroll")
                                .auto_shrink([true, false])
                                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                                .show(ui, |ui| {
                                    ui.scope_builder(
                                        UiBuilder::new()
                                            .id_salt("pg_breadcrumb_nav")
                                            .accessibility_role(egui::accesskit::Role::Navigation)
                                            .accessibility_label("Focus trail"),
                                        |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 4.0;
                                                for (idx, crumb) in crumbs.iter().enumerate() {
                                                    if idx > 0 {
                                                        let (chev_rect, _) = ui.allocate_exact_size(
                                                            Vec2::splat(12.0),
                                                            Sense::hover(),
                                                        );
                                                        draw_icon(
                                                            ui.painter(),
                                                            chev_rect,
                                                            IconName::ChevronRight,
                                                            tokens.ink_3,
                                                        );
                                                    }
                                                    let is_current = idx + 1 == crumbs.len();
                                                    let resp = draw_crumb_btn(
                                                        ui,
                                                        tokens,
                                                        &crumb.label,
                                                        is_current,
                                                    );
                                                    ui.ctx().accesskit_node_builder(
                                                        resp.id,
                                                        |node| {
                                                            node.set_role(egui::accesskit::Role::Button);
                                                            node.set_label(crumb.label.clone());
                                                            if is_current {
                                                                node.set_disabled();
                                                                node.set_aria_current(
                                                                    egui::accesskit::AriaCurrent::Location,
                                                                );
                                                                node.remove_action(
                                                                    egui::accesskit::Action::Click,
                                                                );
                                                            } else {
                                                                node.add_action(
                                                                    egui::accesskit::Action::Click,
                                                                );
                                                            }
                                                        },
                                                    );
                                                    if resp.clicked() && !is_current {
                                                        action =
                                                            ProcessGraphAction::JumpBreadcrumb(idx);
                                                    }
                                                }
                                            });
                                        },
                                    );
                                });
                        },
                    );

                    // Right-aligned controls
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;

                        // Inspector toggle
                        let (insp_label, insp_tip) = if state.side_panel_open {
                            ("Hide inspector panel", "Hide inspector")
                        } else {
                            ("Show inspector panel", "Show inspector")
                        };
                        let insp_btn = draw_icon_toggle_btn(
                            ui,
                            tokens,
                            Vec2::splat(28.0),
                            15.0,
                            IconName::Sidebar,
                            state.side_panel_open,
                        )
                        .on_hover_text(insp_tip);
                        annotate_toggle_button(&insp_btn, insp_label, state.side_panel_open);
                        if insp_btn.clicked() {
                            state.side_panel_open = !state.side_panel_open;
                            ui.ctx().request_repaint();
                        }

                        // Refresh button
                        let refresh_label = if state.loading {
                            "Refreshing…"
                        } else {
                            "Refresh"
                        };
                        let refresh_resp = draw_header_btn(
                            ui,
                            tokens,
                            Some(IconName::Refresh),
                            refresh_label,
                            !state.loading,
                        )
                        .on_hover_text("Re-read modules, network endpoints, and services");
                        annotate_named_button(&refresh_resp, refresh_label);
                        if refresh_resp.clicked() && !state.loading {
                            action = ProcessGraphAction::Refresh;
                        }

                        // Canvas | Outline toggle
                        egui::Frame::new()
                            .fill(tokens.paper)
                            .stroke(Stroke::new(1.0, tokens.rule))
                            .corner_radius(CornerRadius::same(tokens.radius_sm as u8))
                            .inner_margin(Margin::same(2))
                            .show(ui, |ui| {
                                ui.scope_builder(
                                    UiBuilder::new()
                                        .id_salt("pg_view_mode_group")
                                        .accessibility_role(egui::accesskit::Role::Group)
                                        .accessibility_label("Graph view mode"),
                                    |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 2.0;
                                            let outline_resp = draw_seg_btn(
                                                ui,
                                                tokens,
                                                Some(IconName::List),
                                                "Outline",
                                                state.view_mode == GraphViewMode::Outline,
                                            );
                                            annotate_toggle_button(
                                                &outline_resp,
                                                "Outline",
                                                state.view_mode == GraphViewMode::Outline,
                                            );
                                            if outline_resp.clicked() {
                                                state.view_mode = GraphViewMode::Outline;
                                                ui.ctx().request_repaint();
                                            }
                                            let canvas_resp = draw_seg_btn(
                                                ui,
                                                tokens,
                                                Some(IconName::Map),
                                                "Canvas",
                                                state.view_mode == GraphViewMode::Canvas,
                                            );
                                            annotate_toggle_button(
                                                &canvas_resp,
                                                "Canvas",
                                                state.view_mode == GraphViewMode::Canvas,
                                            );
                                            if canvas_resp.clicked() {
                                                state.view_mode = GraphViewMode::Canvas;
                                                ui.ctx().request_repaint();
                                            }
                                        });
                                    },
                                );
                            });

                        // Layout Standard | Crescent toggle
                        egui::Frame::new()
                            .fill(tokens.paper)
                            .stroke(Stroke::new(1.0, tokens.rule))
                            .corner_radius(CornerRadius::same(tokens.radius_sm as u8))
                            .inner_margin(Margin::same(2))
                            .show(ui, |ui| {
                                ui.scope_builder(
                                    UiBuilder::new()
                                        .id_salt("pg_layout_mode_group")
                                        .accessibility_role(egui::accesskit::Role::Group)
                                        .accessibility_label("Graph layout"),
                                    |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 2.0;
                                            let cres = draw_seg_btn(
                                                ui,
                                                tokens,
                                                None,
                                                "Crescent",
                                                state.layout_mode == GraphLayoutMode::Crescent,
                                            )
                                            .on_hover_text(
                                                "Arrange expanded hub items along a crescent arc",
                                            );
                                            annotate_toggle_button(
                                                &cres,
                                                "Crescent",
                                                state.layout_mode == GraphLayoutMode::Crescent,
                                            );
                                            if cres.clicked() {
                                                state.layout_mode = GraphLayoutMode::Crescent;
                                                ui.ctx().request_repaint();
                                            }
                                            let std_btn = draw_seg_btn(
                                                ui,
                                                tokens,
                                                None,
                                                "Standard",
                                                state.layout_mode == GraphLayoutMode::Standard,
                                            )
                                            .on_hover_text("Stack hub items in a grid");
                                            annotate_toggle_button(
                                                &std_btn,
                                                "Standard",
                                                state.layout_mode == GraphLayoutMode::Standard,
                                            );
                                            if std_btn.clicked() {
                                                state.layout_mode = GraphLayoutMode::Standard;
                                                ui.ctx().request_repaint();
                                            }
                                        });
                                    },
                                );
                            });

                        ui.label(
                            egui::RichText::new("Layout")
                                .font(FontId::proportional(tokens.text_xs))
                                .color(tokens.ink_3),
                        );

                        // Search box (196 px)
                        search_box_rect = render_search_box(ui, tokens, state, model, hide_sensitive);
                    });
                });

                // Row 2: Context strip (summary sentence + 4 filter chips with counts)
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                    let chip_reserve = 340.0;
                    let summary_w = (ui.available_width() - chip_reserve).max(200.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(summary_w, 0.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&model.summary_sentence)
                                        .font(FontId::proportional(tokens.text_xs))
                                        .color(tokens.ink_2),
                                )
                                .wrap(),
                            );
                        },
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.scope_builder(
                            UiBuilder::new()
                                .id_salt("pg_layer_filters")
                                .accessibility_role(egui::accesskit::Role::Group)
                                .accessibility_label("Toggle graph layers"),
                            |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let svc_chip = toolbar_chip(
                                        ui,
                                        tokens,
                                        None,
                                        "Services",
                                        Some(model.services_hub.count),
                                        state.filters.services,
                                    );
                                    annotate_toggle_button(
                                        &svc_chip,
                                        &format!("Services ({})", model.services_hub.count),
                                        state.filters.services,
                                    );
                                    if svc_chip.clicked() {
                                        state.filters.services = !state.filters.services;
                                        ui.ctx().request_repaint();
                                    }

                                    let net_chip = toolbar_chip(
                                        ui,
                                        tokens,
                                        None,
                                        "Network",
                                        Some(model.network_hub.count),
                                        state.filters.network,
                                    );
                                    annotate_toggle_button(
                                        &net_chip,
                                        &format!("Network ({})", model.network_hub.count),
                                        state.filters.network,
                                    );
                                    if net_chip.clicked() {
                                        state.filters.network = !state.filters.network;
                                        ui.ctx().request_repaint();
                                    }

                                    let mod_chip = toolbar_chip(
                                        ui,
                                        tokens,
                                        None,
                                        "Modules",
                                        Some(model.modules_hub.count),
                                        state.filters.modules,
                                    );
                                    annotate_toggle_button(
                                        &mod_chip,
                                        &format!("Modules ({})", model.modules_hub.count),
                                        state.filters.modules,
                                    );
                                    if mod_chip.clicked() {
                                        state.filters.modules = !state.filters.modules;
                                        ui.ctx().request_repaint();
                                    }

                                    let child_chip = toolbar_chip(
                                        ui,
                                        tokens,
                                        None,
                                        "Children",
                                        Some(model.total_children_count),
                                        state.filters.children,
                                    );
                                    annotate_toggle_button(
                                        &child_chip,
                                        &format!("Children ({})", model.total_children_count),
                                        state.filters.children,
                                    );
                                    if child_chip.clicked() {
                                        state.filters.children = !state.filters.children;
                                        ui.ctx().request_repaint();
                                    }
                                });
                            },
                        );
                    });
                });
            });
        })
        .response;

    ui.painter().hline(
        hdr_resp.rect.x_range(),
        hdr_resp.rect.bottom() - 0.5,
        Stroke::new(1.0, tokens.rule),
    );

    let mut search_popover_rect: Option<Rect> = None;
    let popover_allowed = ui.is_enabled() && !crate::shortcuts::is_modal_open(ui.ctx());
    if popover_allowed
        && state.search_popover_open
        && !state.search_query.trim().is_empty()
        && search_box_rect.is_positive()
    {
        let (primary_pressed, pointer_pos) = ui.ctx().input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()),
            )
        });
        let pop_w = 320.0_f32.max(search_box_rect.width());
        let viewport = ui.ctx().content_rect();
        let pop_x = search_box_rect
            .left()
            .min((viewport.right() - pop_w - 8.0).max(8.0));
        let pop_y = search_box_rect.bottom() + 4.0;
        let fallback_rect = Rect::from_min_size(pos2(pop_x, pop_y), Vec2::new(pop_w, 42.0));
        let hit_rect = state.search_popover_rect.unwrap_or(fallback_rect);
        let outside_click = primary_pressed
            && pointer_pos.is_some_and(|p| !search_box_rect.contains(p) && !hit_rect.contains(p));
        if outside_click {
            state.search_popover_open = false;
            state.search_popover_rect = None;
            ui.ctx().request_repaint();
        } else {
            search_popover_rect =
                render_search_popover(ui, tokens, state, model, search_box_rect, hide_sensitive);
            state.search_popover_rect = search_popover_rect;
        }
    } else {
        state.search_popover_rect = None;
    }

    (action, search_popover_rect)
}

fn render_search_box(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    state: &mut ProcessGraphState,
    model: &RoadmapModel,
    hide_sensitive: bool,
) -> Rect {
    // Handle popover ArrowDown/ArrowUp/Enter BEFORE TextEdit runs so singleline Enter
    // cannot lose focus or reset `search_active_index` prior to revealing the match.
    let pre_focused = state
        .search_input_id
        .is_some_and(|id| ui.ctx().memory(|m| m.has_focus(id)));
    if pre_focused
        && state.search_popover_open
        && !state.search_query.trim().is_empty()
        && !crate::shortcuts::is_modal_open(ui.ctx())
    {
        if let Some(input_id) = state.search_input_id {
            ui.ctx().memory_mut(|m| {
                m.set_focus_lock_filter(
                    input_id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                );
            });
        }
        let matches = search_roadmap_nodes(
            model,
            &state.search_query,
            &state.expanded_hubs,
            hide_sensitive,
        );
        let (down, up, enter) = ui.ctx().input_mut(|i| {
            let down = i.consume_key(egui::Modifiers::NONE, Key::ArrowDown);
            let up = i.consume_key(egui::Modifiers::NONE, Key::ArrowUp);
            let enter = !matches.is_empty() && i.consume_key(egui::Modifiers::NONE, Key::Enter);
            (down, up, enter)
        });
        if down || up {
            ui.ctx()
                .memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
        if !matches.is_empty() {
            if state.search_active_index >= matches.len() {
                state.search_active_index = 0;
            }
            if down {
                state.search_active_index = (state.search_active_index + 1) % matches.len();
                state.search_scroll_active_into_view = true;
                ui.ctx().request_repaint();
            } else if up {
                state.search_active_index =
                    (state.search_active_index + matches.len() - 1) % matches.len();
                state.search_scroll_active_into_view = true;
                ui.ctx().request_repaint();
            } else if enter {
                let active = matches[state.search_active_index].clone();
                state.reveal_match(&active);
                state.search_popover_open = true;
                state.search_popover_rect = None;
                state.search_scroll_active_into_view = false;
                if let Some(input_id) = state.search_input_id {
                    ui.ctx().memory_mut(|m| m.surrender_focus(input_id));
                }
                ui.ctx().request_repaint();
            }
        }
    }

    let width = 196.0;
    let height = 28.0;
    let (box_rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let has_text = !state.search_query.is_empty();

    ui.painter().rect(
        box_rect,
        CornerRadius::same(tokens.radius_sm as u8),
        tokens.paper,
        Stroke::new(1.0, tokens.rule),
        StrokeKind::Inside,
    );
    draw_icon(
        ui.painter(),
        Rect::from_center_size(
            pos2(box_rect.left() + 14.0, box_rect.center().y),
            Vec2::splat(13.0),
        ),
        IconName::Search,
        tokens.ink_3,
    );

    let text_rect = Rect::from_min_max(
        pos2(box_rect.left() + 26.0, box_rect.top() + 3.0),
        pos2(
            box_rect.right() - if has_text { 24.0 } else { 8.0 },
            box_rect.bottom() - 3.0,
        ),
    );
    let edit_resp = ui.put(
        text_rect,
        TextEdit::singleline(&mut state.search_query)
            .hint_text("Find node or item…")
            .font(FontId::proportional(tokens.text_xs))
            .frame(egui::Frame::NONE)
            .desired_width(text_rect.width()),
    );
    ui.ctx().accesskit_node_builder(edit_resp.id, |node| {
        node.set_label("Search process graph nodes");
    });
    state.search_input_id = Some(edit_resp.id);

    let requesting_focus = state.focus_search_requested;
    if requesting_focus {
        edit_resp.request_focus();
        state.search_popover_open = true;
        state.focus_search_requested = false;
    }
    if (edit_resp.has_focus() || edit_resp.gained_focus() || requesting_focus)
        && state.search_popover_open
        && !state.search_query.trim().is_empty()
    {
        ui.ctx().memory_mut(|m| {
            m.set_focus_lock_filter(
                edit_resp.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            );
        });
    }
    if edit_resp.gained_focus() || edit_resp.changed() {
        state.search_popover_open = true;
    }
    if edit_resp.changed() {
        state.search_active_index = 0;
        state.search_scroll_active_into_view = true;
        ui.ctx().request_repaint();
    }

    if has_text {
        let clear_rect = Rect::from_center_size(
            pos2(box_rect.right() - 12.0, box_rect.center().y),
            Vec2::splat(18.0),
        );
        let clear_resp = ui
            .interact(
                clear_rect,
                egui::Id::unique("pg_search_clear"),
                Sense::click(),
            )
            .on_hover_text("Clear search");
        if clear_resp.hovered() {
            ui.painter()
                .rect_filled(clear_rect, CornerRadius::same(4), tokens.paper_hover);
        }
        draw_icon(
            ui.painter(),
            Rect::from_center_size(clear_rect.center(), Vec2::splat(11.0)),
            IconName::Close,
            tokens.ink_2,
        );
        annotate_named_button(&clear_resp, "Clear search");
        if clear_resp.clicked() {
            state.search_query.clear();
            state.search_active_index = 0;
            state.search_scroll_active_into_view = false;
            state.search_popover_open = true;
            state.search_popover_rect = None;
            ui.ctx().request_repaint();
        }
    }

    box_rect
}

fn render_search_popover(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    state: &mut ProcessGraphState,
    model: &RoadmapModel,
    anchor: Rect,
    hide_sensitive: bool,
) -> Option<Rect> {
    let matches = search_roadmap_nodes(
        model,
        &state.search_query,
        &state.expanded_hubs,
        hide_sensitive,
    );
    if matches.is_empty() || state.search_active_index >= matches.len() {
        state.search_active_index = 0;
    }

    let mut chosen: Option<NodeSearchMatch> = None;

    let pop_w = 320.0_f32.max(anchor.width());
    let viewport = ui.ctx().content_rect();
    let x = anchor.left().min((viewport.right() - pop_w - 8.0).max(8.0));
    let y = anchor.bottom() + 4.0;

    let truncated = matches.len() >= MAX_SEARCH_MATCHES;
    let list_h = (matches.len() as f32 * 30.0).clamp(32.0, 300.0);
    let area_resp = Area::new(egui::Id::unique("pg_search_popover"))
        .order(Order::Foreground)
        .fixed_pos(pos2(x, y))
        .default_size(Vec2::new(pop_w, list_h + if truncated { 32.0 } else { 10.0 }))
        .constrain_to(viewport)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(tokens.paper_elevated)
                .stroke(Stroke::new(1.0, tokens.rule_strong))
                .corner_radius(CornerRadius::same(tokens.radius_md as u8))
                .inner_margin(Margin::same(4))
                .show(ui, |ui| {
                    ui.set_width(pop_w - 10.0);
                    ui.scope_builder(
                        UiBuilder::new()
                            .id_salt("pg_search_results_listbox")
                            .accessibility_role(egui::accesskit::Role::ListBox)
                            .accessibility_label("Search matches"),
                        |ui| {
                            if matches.is_empty() {
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new("No matching nodes or items.")
                                        .font(FontId::proportional(tokens.text_xs))
                                        .color(tokens.ink_3),
                                );
                                ui.add_space(4.0);
                                return;
                            }
                            egui::ScrollArea::vertical()
                                .id_salt("pg_search_results_scroll")
                                .min_scrolled_height(list_h)
                                .max_height(300.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    for (idx, m) in matches.iter().enumerate() {
                                        let is_active = idx == state.search_active_index;
                                        let has_reveal = m.collapsed_hub_id.is_some();
                                        let row_h = 28.0;
                                        let (row_rect, row_resp) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width(), row_h),
                                            Sense::click(),
                                        );
                                        if is_active && state.search_scroll_active_into_view {
                                            ui.scroll_to_rect_animation(
                                                row_rect,
                                                None,
                                                egui::style::ScrollAnimation::none(),
                                            );
                                            state.search_scroll_active_into_view = false;
                                        }
                                        if ui.is_rect_visible(row_rect) {
                                            if row_resp.hovered() || is_active {
                                                ui.painter().rect_filled(
                                                    row_rect,
                                                    CornerRadius::same(4),
                                                    if is_active {
                                                        tokens.signal_soft
                                                    } else {
                                                        tokens.paper_hover
                                                    },
                                                );
                                            }
                                            if is_active {
                                                ui.painter().rect_stroke(
                                                    row_rect,
                                                    CornerRadius::same(4),
                                                    Stroke::new(1.0, tokens.signal_border),
                                                    StrokeKind::Inside,
                                                );
                                            }
                                            let badge_w = if has_reveal { 54.0 } else { 0.0 };
                                            let text_w =
                                                (row_rect.width() - 16.0 - badge_w).max(40.0);
                                            let region_txt = region_label(m.region);
                                            let mut job = egui::text::LayoutJob::default();
                                            job.append(
                                                &m.label,
                                                0.0,
                                                egui::TextFormat {
                                                    font_id: bold_font(tokens.text_xs),
                                                    color: tokens.ink,
                                                    ..Default::default()
                                                },
                                            );
                                            job.append(
                                                &format!(" · {region_txt}"),
                                                0.0,
                                                egui::TextFormat {
                                                    font_id: FontId::proportional(tokens.text_xs),
                                                    color: tokens.ink_3,
                                                    ..Default::default()
                                                },
                                            );
                                            job.wrap.max_width = text_w;
                                            job.wrap.max_rows = 1;
                                            job.wrap.break_anywhere = true;
                                            let galley = ui.painter().layout_job(job);
                                            ui.painter().galley(
                                                pos2(
                                                    row_rect.left() + 8.0,
                                                    row_rect.center().y - galley.size().y * 0.5,
                                                ),
                                                galley,
                                                tokens.ink,
                                            );

                                            if has_reveal {
                                                let badge_rect = Rect::from_center_size(
                                                    pos2(
                                                        row_rect.right() - 28.0,
                                                        row_rect.center().y,
                                                    ),
                                                    Vec2::new(46.0, 18.0),
                                                );
                                                ui.painter().rect(
                                                    badge_rect,
                                                    CornerRadius::same(9),
                                                    tokens.signal_soft,
                                                    Stroke::new(1.0, tokens.signal_border),
                                                    StrokeKind::Inside,
                                                );
                                                let rg = ui.painter().layout_no_wrap(
                                                    "Reveal".to_string(),
                                                    semibold_font(10.0),
                                                    tokens.signal,
                                                );
                                                ui.painter().galley(
                                                    pos2(
                                                        badge_rect.center().x - rg.size().x * 0.5,
                                                        badge_rect.center().y - rg.size().y * 0.5,
                                                    ),
                                                    rg,
                                                    tokens.signal,
                                                );
                                            }
                                        }
                                        ui.ctx().accesskit_node_builder(row_resp.id, |node| {
                                            node.set_role(egui::accesskit::Role::ListBoxOption);
                                            let suffix = if has_reveal { " (Reveal)" } else { "" };
                                            node.set_label(format!(
                                                "{} · {}{suffix}",
                                                m.label,
                                                region_label(m.region)
                                            ));
                                            node.set_selected(is_active);
                                            node.add_action(egui::accesskit::Action::Click);
                                        });
                                        if row_resp.clicked() {
                                            state.search_active_index = idx;
                                            chosen = Some(m.clone());
                                        }
                                    }
                                });
                            if truncated {
                                ui.add_space(4.0);
                                ui.painter().hline(
                                    ui.available_rect_before_wrap().x_range(),
                                    ui.cursor().top(),
                                    Stroke::new(1.0, tokens.rule),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Showing up to {MAX_SEARCH_MATCHES} matches — refine search to narrow."
                                    ))
                                    .font(FontId::proportional(10.5))
                                    .color(tokens.ink_3),
                                );
                            }
                        },
                    );
                });
        });
    let pop_rect = area_resp.response.rect;

    if let Some(m) = chosen {
        state.reveal_match(&m);
        state.search_popover_open = true;
        state.search_popover_rect = None;
        ui.ctx().request_repaint();
    }
    Some(pop_rect)
}

fn render_centered_state(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    icon: IconName,
    title: &str,
    description: &str,
    extra: Option<&mut dyn FnMut(&mut egui::Ui)>,
) {
    let avail = ui.available_rect_before_wrap();
    ui.vertical_centered(|ui| {
        ui.add_space((avail.height() * 0.30).max(40.0));
        let (ic_rect, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
        draw_icon(ui.painter(), ic_rect, icon, tokens.ink_3);
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new(title)
                .font(semibold_font(tokens.text_md))
                .color(tokens.ink),
        );
        ui.add_space(6.0);
        ui.allocate_ui_with_layout(
            Vec2::new(460.0_f32.min(avail.width() - 32.0).max(120.0), 0.0),
            Layout::top_down(Align::Center),
            |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(description)
                            .font(FontId::proportional(tokens.text_sm))
                            .color(tokens.ink_2),
                    )
                    .wrap(),
                );
            },
        );
        if let Some(add_extra) = extra {
            ui.add_space(14.0);
            add_extra(ui);
        }
    });
}

fn region_label(region: LayoutRegion) -> &'static str {
    match region {
        LayoutRegion::Origin => "origin",
        LayoutRegion::Focus => "focus",
        LayoutRegion::Children => "children",
        LayoutRegion::Modules => "modules",
        LayoutRegion::Network => "network",
        LayoutRegion::Services => "services",
    }
}

fn draw_live_pill(ui: &mut egui::Ui, tokens: &ThemeTokens) -> Response {
    let galley = ui.painter().layout_no_wrap(
        "Live".to_string(),
        FontId::proportional(tokens.text_xs),
        tokens.reported,
    );
    let w = (9.0 + 6.0 + 6.0 + galley.size().x + 9.0).ceil();
    let h = 22.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().rect(
            rect,
            CornerRadius::same(11),
            tokens.reported_soft,
            Stroke::new(1.0, tokens.reported_border),
            StrokeKind::Inside,
        );
        ui.painter().circle_filled(
            pos2(rect.left() + 12.0, rect.center().y),
            3.0,
            tokens.reported,
        );
        ui.painter().galley(
            pos2(rect.left() + 21.0, rect.center().y - galley.size().y * 0.5),
            galley,
            tokens.reported,
        );
    }
    resp
}

fn draw_header_btn(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    icon: Option<IconName>,
    label: &str,
    enabled: bool,
) -> Response {
    let fg = if enabled { tokens.ink } else { tokens.ink_3 };
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_string(), FontId::proportional(tokens.text_xs), fg);
    let icon_w = if icon.is_some() { 13.0 + 5.0 } else { 0.0 };
    let w = (9.0 + icon_w + galley.size().x + 9.0).ceil();
    let h = 28.0;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), sense);
    if ui.is_rect_visible(rect) {
        let hovered = enabled && resp.hovered();
        let bg = if hovered {
            tokens.paper_hover
        } else {
            tokens.paper_3
        };
        let border = if hovered {
            tokens.rule_strong
        } else {
            tokens.rule
        };
        let radius = CornerRadius::same(tokens.radius_sm as u8);
        ui.painter().rect(
            rect,
            radius,
            bg,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        if resp.has_focus() {
            ui.painter().rect_stroke(
                rect,
                radius,
                Stroke::new(2.0, tokens.focus),
                StrokeKind::Inside,
            );
        }
        let mut x = rect.left() + 9.0;
        if let Some(ic) = icon {
            draw_icon(
                ui.painter(),
                Rect::from_center_size(pos2(x + 6.5, rect.center().y), Vec2::splat(13.0)),
                ic,
                fg,
            );
            x += 18.0;
        }
        ui.painter()
            .galley(pos2(x, rect.center().y - galley.size().y * 0.5), galley, fg);
    }
    resp
}

fn draw_primary_btn(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    icon: Option<IconName>,
    label: &str,
) -> Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        semibold_font(tokens.text_sm),
        tokens.ink_inverted,
    );
    let icon_w = if icon.is_some() { 14.0 + 6.0 } else { 0.0 };
    let w = (12.0 + icon_w + galley.size().x + 12.0).ceil();
    let h = 30.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    if ui.is_rect_visible(rect) {
        let bg = if resp.hovered() {
            tokens.signal_hover
        } else {
            tokens.signal
        };
        let radius = CornerRadius::same(tokens.radius_sm as u8);
        ui.painter().rect_filled(rect, radius, bg);
        if resp.has_focus() {
            ui.painter().rect_stroke(
                rect,
                radius,
                Stroke::new(2.0, tokens.focus),
                StrokeKind::Outside,
            );
        }
        let mut x = rect.left() + 12.0;
        if let Some(ic) = icon {
            draw_icon(
                ui.painter(),
                Rect::from_center_size(pos2(x + 7.0, rect.center().y), Vec2::splat(14.0)),
                ic,
                tokens.ink_inverted,
            );
            x += 20.0;
        }
        ui.painter().galley(
            pos2(x, rect.center().y - galley.size().y * 0.5),
            galley,
            tokens.ink_inverted,
        );
    }
    resp
}

fn draw_seg_btn(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    icon: Option<IconName>,
    label: &str,
    active: bool,
) -> Response {
    let fg = if active { tokens.ink } else { tokens.ink_2 };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), semibold_font(tokens.text_xs), fg);
    let icon_w = if icon.is_some() { 12.0 + 5.0 } else { 0.0 };
    let w = (8.0 + icon_w + galley.size().x + 8.0).ceil();
    let h = 22.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    if ui.is_rect_visible(rect) {
        let bg = if active {
            tokens.paper_3
        } else if resp.hovered() {
            tokens.paper_hover
        } else {
            Color32::TRANSPARENT
        };
        let radius = CornerRadius::same(tokens.radius_xs as u8);
        ui.painter().rect_filled(rect, radius, bg);
        if resp.has_focus() {
            ui.painter().rect_stroke(
                rect,
                radius,
                Stroke::new(1.5, tokens.focus),
                StrokeKind::Inside,
            );
        }
        let draw_fg = if active || resp.hovered() {
            tokens.ink
        } else {
            tokens.ink_2
        };
        let mut x = rect.left() + 8.0;
        if let Some(ic) = icon {
            draw_icon(
                ui.painter(),
                Rect::from_center_size(pos2(x + 6.0, rect.center().y), Vec2::splat(12.0)),
                ic,
                draw_fg,
            );
            x += 17.0;
        }
        ui.painter().galley(
            pos2(x, rect.center().y - galley.size().y * 0.5),
            galley,
            draw_fg,
        );
    }
    resp
}

fn draw_crumb_btn(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    label: &str,
    is_current: bool,
) -> Response {
    let fg = if is_current { tokens.ink } else { tokens.ink_2 };
    let font = if is_current {
        semibold_font(tokens.text_xs)
    } else {
        FontId::proportional(tokens.text_xs)
    };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, fg);
    let sense = if is_current {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new((galley.size().x + 8.0).ceil(), 22.0), sense);
    if ui.is_rect_visible(rect) {
        if !is_current && resp.hovered() {
            ui.painter().rect_filled(
                rect,
                CornerRadius::same(tokens.radius_xs as u8),
                tokens.paper_hover,
            );
        }
        ui.painter().galley(
            pos2(rect.left() + 4.0, rect.center().y - galley.size().y * 0.5),
            galley,
            fg,
        );
    }
    resp
}

fn draw_icon_toggle_btn(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    size: Vec2,
    icon_size: f32,
    icon: IconName,
    active: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let (bg, border, fg) = if active {
            (tokens.signal_soft, tokens.signal_border, tokens.signal)
        } else if hovered {
            (tokens.paper_hover, Color32::TRANSPARENT, tokens.ink)
        } else {
            (Color32::TRANSPARENT, Color32::TRANSPARENT, tokens.ink_2)
        };
        let radius = CornerRadius::same(tokens.radius_sm as u8);
        ui.painter().rect(
            rect,
            radius,
            bg,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        if resp.has_focus() {
            ui.painter().rect_stroke(
                rect,
                radius,
                Stroke::new(2.0, tokens.focus),
                StrokeKind::Inside,
            );
        }
        draw_icon(
            ui.painter(),
            Rect::from_center_size(rect.center(), Vec2::splat(icon_size)),
            icon,
            fg,
        );
    }
    resp
}

#[cfg(test)]
mod tests {
    use egui::accesskit;
    use processlens_core::{
        AccessStatus, ElevationLevel, EndpointList, Field, ModuleEntry, ModuleList, NetProtocol,
        NetworkEndpoint, ProcessRecord, QuickDetail, RoadmapInputs, RoadmapMode, ServiceEntry,
        ServiceList, SignatureInfo, SignatureStatus, UnavailableReason, build_roadmap,
        search_roadmap_nodes,
    };

    use crate::theme::tokens_for;
    use crate::views::explorer_details::SelectionState;
    use crate::views::graph_inspector::{
        INSPECTOR_WIDTH_STEP, InspectorTab, MAX_INSPECTOR_WIDTH, MIN_INSPECTOR_WIDTH,
        resolve_inspector_signature,
    };

    use super::*;

    fn key(pid: u32, started: i64) -> ProcessKey {
        ProcessKey {
            pid,
            creation_time_ms: Some(started),
        }
    }

    fn rec(pid: u32, ppid: u32, started: i64, name: &str) -> ProcessRecord {
        ProcessRecord {
            key: key(pid, started),
            ppid,
            name: name.to_string(),
            image_path: Field::Available(format!(r"C:\Test\{name}")),
            private_working_set_bytes: Field::Available(8 * 1024 * 1024),
            working_set_bytes: Field::Available(16 * 1024 * 1024),
            cpu_percent: Field::Available(1.5),
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 4,
        }
    }

    fn quick_detail(k: ProcessKey, sig: Option<Field<SignatureInfo>>) -> QuickDetail {
        QuickDetail {
            key: k,
            observed_at_ms: 1_700_000_010_000,
            image_path: Field::Available(format!(r"C:\Test\proc-{}.exe", k.pid)),
            command_line: Field::Available(format!("proc-{}.exe --test", k.pid)),
            user: Field::Available(r"HOST\alice".to_string()),
            session_id: Field::Available(1),
            elevation: Field::Available(ElevationLevel::Standard),
            parent_link: None,
            signature: sig,
            file_metadata: Field::Unavailable(UnavailableReason::AccessDenied),
            working_set_bytes: Field::Available(16 * 1024 * 1024),
            private_working_set_bytes: Field::Available(8 * 1024 * 1024),
            commit_bytes: Field::Available(10 * 1024 * 1024),
        }
    }

    fn sample_roadmap_with_scale(
        focus_k: ProcessKey,
        module_count: usize,
        endpoint_count: usize,
        child_count: usize,
    ) -> Arc<RoadmapModel> {
        let mut records = vec![
            rec(100, 0, 1_000, "root.exe"),
            rec(
                focus_k.pid,
                100,
                focus_k.creation_time_ms.unwrap_or(2_000),
                "focus.exe",
            ),
        ];
        for i in 0..child_count {
            records.push(rec(
                10_000 + i as u32,
                focus_k.pid,
                3_000 + i as i64,
                &format!("child-{i:03}.exe"),
            ));
        }

        let modules: Vec<ModuleEntry> = (0..module_count)
            .map(|i| ModuleEntry {
                name: format!("mod_{i:04}.dll"),
                path: format!(r"C:\Modules\mod_{i:04}.dll"),
                base_address: 0x7ffb_0000_0000 + (i as u64) * 0x10_000,
                size_bytes: 64 * 1024,
                company_name: Some("Test Corp".to_string()),
            })
            .collect();

        let endpoints: Vec<NetworkEndpoint> = (0..endpoint_count)
            .map(|i| NetworkEndpoint {
                protocol: if i % 2 == 0 {
                    NetProtocol::Tcp4
                } else {
                    NetProtocol::Udp4
                },
                local_addr: "127.0.0.1".to_string(),
                local_port: 40_000 + (i as u16),
                remote_addr: (i % 2 == 0).then(|| "192.0.2.1".to_string()),
                remote_port: (i % 2 == 0).then_some(443),
                state: (i % 2 == 0).then(|| "ESTABLISHED".to_string()),
            })
            .collect();

        let services = vec![
            ServiceEntry {
                service_name: "SvcA".to_string(),
                display_name: "Service A".to_string(),
                state: "Running".to_string(),
                start_type: Some("Automatic".to_string()),
            },
            ServiceEntry {
                service_name: "SvcB".to_string(),
                display_name: "Service B".to_string(),
                state: "Running".to_string(),
                start_type: Some("Manual".to_string()),
            },
        ];

        Arc::new(
            build_roadmap(RoadmapInputs {
                records,
                focus_key: focus_k,
                options: RoadmapOptions {
                    ancestor_depth: 5,
                    max_children: 8,
                },
                mode: RoadmapMode::Live,
                observed_at_ms: 1_700_000_010_000,
                monitoring_started_at_ms: 1_700_000_000_000,
                detail: quick_detail(focus_k, None),
                modules: Field::Available(ModuleList {
                    items: modules,
                    checked_at_ms: 1_700_000_010_000,
                    source: "test".to_string(),
                }),
                endpoints: Field::Available(EndpointList {
                    items: endpoints,
                    checked_at_ms: 1_700_000_010_000,
                    source: "test".to_string(),
                }),
                services: Field::Available(ServiceList {
                    items: services,
                    checked_at_ms: 1_700_000_010_000,
                    source: "test".to_string(),
                }),
            })
            .expect("build roadmap"),
        )
    }

    #[test]
    fn inspector_signature_is_scoped_per_process_key() {
        let k_a = key(200, 2_000);
        let k_b = key(300, 3_000);
        let mut selection = SelectionState::default();
        let sig_a = SignatureInfo {
            status: SignatureStatus::EmbeddedVerified,
            signer: Field::Available("Signer A".to_string()),
            subject: None,
            issuer: None,
            checked_at_ms: 1_700_000_010_000,
            cache_only: true,
            note: "Verified".to_string(),
            technical_code: Some(0),
        };
        selection.begin_signature_request(k_a, 1);
        let _ = selection.handle_signature_response(1, k_a, Ok(Field::Available(sig_a.clone())));

        let mut graph = ProcessGraphState::default();
        graph.open(k_a, "proc-a.exe".to_string(), true);
        graph.model = Some(sample_roadmap_with_scale(k_a, 4, 1, 0));
        let (shown_a, _, _) =
            resolve_inspector_signature(graph.model.as_ref().unwrap(), &selection.signatures);
        assert_eq!(shown_a, Some(&sig_a));

        // Navigate forward to proc B (unsigned/unchecked): must NEVER show Signer A.
        graph.open(k_b, "proc-b.exe".to_string(), true);
        graph.model = Some(sample_roadmap_with_scale(k_b, 4, 1, 0));
        let (shown_b, _, _) =
            resolve_inspector_signature(graph.model.as_ref().unwrap(), &selection.signatures);
        assert_eq!(shown_b, None);

        // Return via go_back() -> proc A's own signature reappears.
        assert_eq!(graph.go_back(), Some(k_a));
        graph.model = Some(sample_roadmap_with_scale(k_a, 4, 1, 0));
        let (shown_back, _, _) =
            resolve_inspector_signature(graph.model.as_ref().unwrap(), &selection.signatures);
        assert_eq!(shown_back, Some(&sig_a));

        // Jump forward then back via breadcrumb -> still strictly scoped.
        graph.open(k_b, "proc-b.exe".to_string(), true);
        assert_eq!(graph.jump_to_breadcrumb(0), Some(k_a));
        graph.model = Some(sample_roadmap_with_scale(k_a, 4, 1, 0));
        let (shown_crumb_a, _, _) =
            resolve_inspector_signature(graph.model.as_ref().unwrap(), &selection.signatures);
        assert_eq!(shown_crumb_a, Some(&sig_a));
    }

    #[test]
    fn search_reveal_opens_tab_even_for_item_past_preview_cap() {
        let focus_k = key(200, 2_000);
        let model = sample_roadmap_with_scale(focus_k, 30, 0, 0);
        let mut graph = ProcessGraphState {
            model: Some(model.clone()),
            side_panel_open: false,
            search_query: "mod_0020.dll".to_string(),
            ..Default::default()
        };

        let matches =
            search_roadmap_nodes(&model, &graph.search_query, &graph.expanded_hubs, false);
        assert_eq!(matches.len(), 1);
        assert_eq!(
            matches[0].collapsed_hub_id.as_deref(),
            Some(model.modules_hub.id.as_str())
        );

        graph.reveal_match(&matches[0]);
        assert!(graph.expanded_hubs.contains(&model.modules_hub.id));
        assert_eq!(graph.inspector.active_tab, InspectorTab::Modules);
        assert!(graph.side_panel_open);
        assert!(graph.search_query.is_empty());
    }

    #[test]
    fn narrow_window_caps_initial_ancestor_depth_to_three() {
        assert_eq!(effective_ancestor_depth(7, None, 1100.0), 3);
        assert_eq!(effective_ancestor_depth(7, None, 1360.0), 7);
        assert_eq!(effective_ancestor_depth(2, None, 1100.0), 2);

        let mut graph = ProcessGraphState::default();
        assert_eq!(graph.options(7, 1100.0).ancestor_depth, 3);
        assert_eq!(graph.options(7, 1360.0).ancestor_depth, 7);
        graph.extend_ancestors(7, 1100.0);
        assert_eq!(graph.options(7, 1100.0).ancestor_depth, 6);
    }

    #[test]
    fn reentering_graph_tab_reconciles_missed_ticks() {
        let focus_k = key(200, 2_000);
        let child_rec = rec(10_000, 200, 3_000, "child-000.exe");
        let model = sample_roadmap_with_scale(focus_k, 4, 1, 2);

        let mut graph = ProcessGraphState {
            model: Some(model),
            last_reconciled_seq: 1,
            ..Default::default()
        };

        let exit_diff = SnapshotDiff {
            removed: vec![RemovedRow {
                id: child_rec.key.id(),
                key: child_rec.key,
                name: child_rec.name.clone(),
            }],
            ..SnapshotDiff::default()
        };
        graph.record_snapshot_tick(2, 1_700_000_020_000, exit_diff);
        let exits = graph.reconcile_missed_ticks(true, |ts| format!("T{ts}"));
        assert!(exits.is_empty());
        assert_eq!(graph.last_reconciled_seq, 2);
        let child = graph
            .model
            .as_ref()
            .unwrap()
            .children
            .iter()
            .find(|c| c.id == child_rec.key.id())
            .expect("child retained when show_exited_children=true");
        assert!(!child.is_alive);
        assert_eq!(child.exited_at_ms, Some(1_700_000_020_000));

        // Focus exit transitions roadmap to Historical.
        let focus_exit = SnapshotDiff {
            removed: vec![RemovedRow {
                id: focus_k.id(),
                key: focus_k,
                name: "focus.exe".to_string(),
            }],
            ..SnapshotDiff::default()
        };
        graph.record_snapshot_tick(3, 1_700_000_030_000, focus_exit);
        let focus_exits = graph.reconcile_missed_ticks(true, |ts| format!("T{ts}"));
        assert_eq!(focus_exits, vec![1_700_000_030_000]);
        assert_eq!(graph.model.as_ref().unwrap().mode, RoadmapMode::Historical);
    }

    #[test]
    fn outline_and_inspector_render_large_dataset_headlessly() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let model = sample_roadmap_with_scale(key(200, 2_000), 1_250, 320, 260);
        let mut graph = ProcessGraphState {
            view_mode: GraphViewMode::Outline,
            model: Some(model),
            ..Default::default()
        };
        graph.inspector.active_tab = InspectorTab::Modules;
        let sigs = HashMap::new();

        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1360.0, 880.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = render_process_graph(
                    ui,
                    &tokens,
                    &mut graph,
                    &sigs,
                    &BTreeMap::new(),
                    false,
                    false,
                );
            },
        );
        out.textures_delta.clear();
        let update = out
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit update");
        let labels: Vec<&str> = update.nodes.iter().filter_map(|(_, n)| n.label()).collect();
        assert!(
            labels
                .iter()
                .any(|l| l.contains("Accessible process graph outline")),
            "expected Outline region in AccessKit tree"
        );
        assert!(
            labels.iter().any(|l| l.contains("Modules (1250)")),
            "expected Modules (1250) tab count in Inspector"
        );
        assert!(
            labels.iter().any(|l| l.contains("Network (320)")),
            "expected Network (320) tab count in Inspector"
        );
        assert!(
            labels.iter().any(|l| l.contains("Children (260)")),
            "expected Children (260) tab count in Inspector"
        );
    }

    #[test]
    fn inspector_services_callout_tab_reset_and_splitter_bounds() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let model = sample_roadmap_with_scale(key(200, 2_000), 10, 0, 0);
        let mut graph = ProcessGraphState {
            view_mode: GraphViewMode::Outline,
            model: Some(model),
            ..Default::default()
        };
        graph.inspector.set_tab(InspectorTab::Services);
        graph.inspector.filter_text = "SvcA".to_string();
        let sigs = HashMap::new();

        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    pos2(0.0, 0.0),
                    Vec2::new(1360.0, 880.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = render_process_graph(
                    ui,
                    &tokens,
                    &mut graph,
                    &sigs,
                    &BTreeMap::new(),
                    false,
                    false,
                );
            },
        );
        out.textures_delta.clear();
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        let all_texts: Vec<&str> = update
            .nodes
            .iter()
            .flat_map(|(_, n)| [n.label(), n.value()].into_iter().flatten())
            .collect();
        assert!(
            all_texts
                .iter()
                .any(|t| t.contains("2 services share this process.")),
            "expected svchost shared-services callout: {all_texts:?}"
        );

        // Tab switch clears filter text and schedules scroll-to-top.
        graph.inspector.set_tab(InspectorTab::Network);
        assert!(graph.inspector.filter_text.is_empty());
        assert!(graph.inspector.scroll_to_top);

        // Distinct None observed state for Network (0 endpoints)
        let mut out_net = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    pos2(0.0, 0.0),
                    Vec2::new(1360.0, 880.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = render_process_graph(
                    ui,
                    &tokens,
                    &mut graph,
                    &sigs,
                    &BTreeMap::new(),
                    false,
                    false,
                );
            },
        );
        out_net.textures_delta.clear();
        let net_texts: Vec<&str> = out_net
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .flat_map(|(_, n)| [n.label(), n.value()].into_iter().flatten())
            .collect();
        assert!(
            net_texts.iter().any(|t| t.contains("None observed")),
            "expected 'None observed' message on empty Network tab"
        );

        // Splitter reports Role::Splitter and clamps width to 300..=520.
        let splitter = out_net
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::Splitter)
            .map(|(_, n)| n)
            .expect("inspector splitter node");
        assert_eq!(
            splitter.min_numeric_value(),
            Some(f64::from(MIN_INSPECTOR_WIDTH))
        );
        assert_eq!(
            splitter.max_numeric_value(),
            Some(f64::from(MAX_INSPECTOR_WIDTH))
        );
        assert_eq!(
            splitter.numeric_value_step(),
            Some(f64::from(INSPECTOR_WIDTH_STEP))
        );
    }

    #[test]
    fn inspector_not_visible_vs_none_observed_verify_retry_and_masked_copy() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);

        let focus_k = key(3104, 5_000);
        let focus_rec = ProcessRecord {
            key: focus_k,
            ppid: 4,
            name: "MsMpEng.exe".to_string(),
            image_path: Field::Available(r"C:\ProgramData\Defender\MsMpEng.exe".to_string()),
            private_working_set_bytes: Field::Unavailable(UnavailableReason::ProtectedProcess),
            working_set_bytes: Field::Available(200 * 1024 * 1024),
            cpu_percent: Field::Available(1.2),
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 10,
        };
        let model = build_roadmap(RoadmapInputs {
            records: vec![rec(4, 0, 1_000, "System"), focus_rec],
            focus_key: focus_k,
            options: RoadmapOptions {
                ancestor_depth: 5,
                max_children: 8,
            },
            mode: RoadmapMode::Live,
            observed_at_ms: 1_700_000_010_000,
            monitoring_started_at_ms: 1_700_000_000_000,
            detail: quick_detail(focus_k, None),
            modules: Field::Unavailable(UnavailableReason::ProtectedProcess),
            endpoints: Field::Available(EndpointList {
                items: Vec::new(),
                checked_at_ms: 1_700_000_010_000,
                source: "test".to_string(),
            }),
            services: Field::Available(ServiceList {
                items: Vec::new(),
                checked_at_ms: 1_700_000_010_000,
                source: "test".to_string(),
            }),
        })
        .expect("build roadmap");

        let mut graph = ProcessGraphState {
            view_mode: GraphViewMode::Outline,
            model: Some(Arc::new(model)),
            ..Default::default()
        };
        graph.inspector.set_tab(InspectorTab::Modules);
        let mut sigs = HashMap::new();

        // Not visible state on Modules hub
        let mut out_mod = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    pos2(0.0, 0.0),
                    Vec2::new(1360.0, 880.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = render_process_graph(
                    ui,
                    &tokens,
                    &mut graph,
                    &sigs,
                    &BTreeMap::new(),
                    true,
                    false,
                );
            },
        );
        out_mod.textures_delta.clear();
        let mod_texts: Vec<&str> = out_mod
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .flat_map(|(_, n)| [n.label(), n.value()].into_iter().flatten())
            .collect();
        assert!(
            mod_texts
                .iter()
                .any(|t| t.contains("Not visible — protected process")),
            "expected distinct Not visible message: {mod_texts:?}"
        );

        // Details tab with hide_sensitive=true hides Copy buttons and shows Verify sig -> error -> Try again
        graph.inspector.set_tab(InspectorTab::Details);
        let mut out_masked = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    pos2(0.0, 0.0),
                    Vec2::new(1360.0, 880.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = render_process_graph(
                    ui,
                    &tokens,
                    &mut graph,
                    &sigs,
                    &BTreeMap::new(),
                    true,
                    false,
                );
            },
        );
        out_masked.textures_delta.clear();
        let masked_texts: Vec<&str> = out_masked
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .flat_map(|(_, n)| [n.label(), n.value()].into_iter().flatten())
            .collect();
        assert!(
            !masked_texts
                .iter()
                .any(|t| *t == "Copy" || *t == "Copy executable path")
        );
        assert!(masked_texts.contains(&"Verify sig"));

        sigs.insert(
            focus_k,
            SignatureState {
                info: None,
                loading: false,
                error: Some("Offline store busy".to_string()),
                request_gen: 1,
            },
        );
        let mut out_err = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    pos2(0.0, 0.0),
                    Vec2::new(1360.0, 880.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = render_process_graph(
                    ui,
                    &tokens,
                    &mut graph,
                    &sigs,
                    &BTreeMap::new(),
                    false,
                    false,
                );
            },
        );
        out_err.textures_delta.clear();
        let err_texts: Vec<&str> = out_err
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .flat_map(|(_, n)| [n.label(), n.value()].into_iter().flatten())
            .collect();
        assert!(err_texts.iter().any(|t| t.contains("Offline store busy")));
        assert!(err_texts.contains(&"Try again"));
        assert!(err_texts.contains(&"Copy executable path"));
        assert!(err_texts.contains(&"Copy"));

        // Search popover displays Reveal badge for collapsed module match past preview cap
        graph.model = Some(sample_roadmap_with_scale(focus_k, 30, 0, 0));
        graph.search_query = "mod_0020.dll".to_string();
        let mut out_pop = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    pos2(0.0, 0.0),
                    Vec2::new(1360.0, 880.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = render_process_graph(
                    ui,
                    &tokens,
                    &mut graph,
                    &sigs,
                    &BTreeMap::new(),
                    false,
                    false,
                );
            },
        );
        out_pop.textures_delta.clear();
        // Run a second frame in case egui performed an initial Area sizing pass.
        let mut out_pop2 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    pos2(0.0, 0.0),
                    Vec2::new(1360.0, 880.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = render_process_graph(
                    ui,
                    &tokens,
                    &mut graph,
                    &sigs,
                    &BTreeMap::new(),
                    false,
                    false,
                );
            },
        );
        out_pop2.textures_delta.clear();
        let pop_texts: Vec<&str> = out_pop2
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .flat_map(|(_, n)| [n.label(), n.value()].into_iter().flatten())
            .collect();
        assert!(
            pop_texts
                .iter()
                .any(|t| t.contains("mod_0020.dll") && t.contains("(Reveal)")),
            "expected search popover Reveal badge option: {pop_texts:?}"
        );
    }

    #[test]
    fn open_from_explorer_clears_stale_history_and_refocus_keeps_invariant() {
        let k_a = key(100, 1_000);
        let k_b = key(200, 2_000);
        let k_c = key(300, 3_000);

        let mut graph = ProcessGraphState::default();
        // Open A -> B
        graph.open(k_a, "a.exe".to_string(), false);
        graph.model = Some(sample_roadmap_with_scale(k_a, 1, 0, 0));
        graph.open(k_b, "b.exe".to_string(), true);
        graph.model = Some(sample_roadmap_with_scale(k_b, 1, 0, 0));
        assert_eq!(graph.breadcrumb.len(), 2);
        assert_eq!(graph.back_stack.len(), 1);

        // Return from Explorer to a different process C (push_history = false):
        // must wipe stale [A, B] history and prevent Back from jumping to A.
        graph.open(k_c, "c.exe".to_string(), false);
        assert_eq!(graph.breadcrumb.len(), 1);
        assert_eq!(graph.breadcrumb[0].key, k_c);
        assert!(graph.back_stack.is_empty());
        assert_eq!(graph.go_back(), None);

        // A -> B -> refocus A (push_history = true): breadcrumb & back_stack stay in sync.
        graph.open(k_a, "a.exe".to_string(), false);
        graph.model = Some(sample_roadmap_with_scale(k_a, 1, 0, 0));
        graph.open(k_b, "b.exe".to_string(), true);
        graph.model = Some(sample_roadmap_with_scale(k_b, 1, 0, 0));
        graph.open(k_a, "a.exe".to_string(), true);
        assert_eq!(graph.breadcrumb.len(), 1);
        assert_eq!(graph.breadcrumb[0].key, k_a);
        assert!(graph.back_stack.is_empty());
        assert_eq!(graph.go_back(), None);

        // A -> B -> C -> refocus B -> Back must return to A, never C.
        graph.open(k_b, "b.exe".to_string(), true);
        graph.model = Some(sample_roadmap_with_scale(k_b, 1, 0, 0));
        graph.open(k_c, "c.exe".to_string(), true);
        graph.model = Some(sample_roadmap_with_scale(k_c, 1, 0, 0));
        graph.open(k_b, "b.exe".to_string(), true);
        assert_eq!(graph.breadcrumb.len(), 2);
        assert_eq!(graph.back_stack.len(), 1);
        assert_eq!(graph.breadcrumb[1].key, k_b);
        assert_eq!(graph.go_back(), Some(k_a));
        assert_eq!(graph.breadcrumb.len(), 1);
        assert!(graph.back_stack.is_empty());
    }

    #[test]
    fn error_banner_renders_non_destructively_over_existing_model() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let focus_k = key(200, 2_000);
        let mut graph = ProcessGraphState {
            view_mode: GraphViewMode::Outline,
            model: Some(sample_roadmap_with_scale(focus_k, 6, 1, 1)),
            error: Some("Snapshot read failed".to_string()),
            ..Default::default()
        };
        let sigs = HashMap::new();

        let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(1360.0, 880.0));
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let _ = render_process_graph(
                    ui,
                    &tokens,
                    &mut graph,
                    &sigs,
                    &BTreeMap::new(),
                    false,
                    false,
                );
            },
        );
        out.textures_delta.clear();
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        assert!(
            update
                .nodes
                .iter()
                .any(|(_, n)| n.role() == accesskit::Role::Alert
                    && n.label() == Some("Snapshot read failed")),
            "expected Role::Alert error banner"
        );
        assert!(
            update
                .nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Accessible process graph outline")),
            "prior model must remain visible behind the non-destructive error banner"
        );

        let retry_bounds = update
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::Button && n.label() == Some("Try again"))
            .and_then(|(_, n)| n.bounds())
            .expect("Try again button bounds in error banner");
        let pos = pos2(
            ((retry_bounds.x0 + retry_bounds.x1) * 0.5) as f32,
            ((retry_bounds.y0 + retry_bounds.y1) * 0.5) as f32,
        );
        let mut action = ProcessGraphAction::None;
        let mut out_click = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ui| {
                action = render_process_graph(
                    ui,
                    &tokens,
                    &mut graph,
                    &sigs,
                    &BTreeMap::new(),
                    false,
                    false,
                );
            },
        );
        out_click.textures_delta.clear();
        assert_eq!(action, ProcessGraphAction::Refresh);
    }

    #[test]
    fn open_while_loading_preserves_previous_breadcrumb_label() {
        let mut graph = ProcessGraphState::default();
        let k_a = key(100, 1_000);
        let k_b = key(200, 2_000);
        graph.open(k_a, "alpha.exe".to_string(), false);
        assert!(graph.model.is_none());
        graph.open(k_b, "beta.exe".to_string(), true);

        assert_eq!(graph.back_stack.len(), 1);
        assert_eq!(graph.back_stack[0].key, k_a);
        assert_eq!(graph.back_stack[0].label, "alpha.exe");
        assert_eq!(graph.breadcrumb.len(), 2);
        assert_eq!(graph.breadcrumb[0].label, "alpha.exe");
        assert_eq!(graph.breadcrumb[1].label, "beta.exe");
    }

    #[test]
    fn search_box_escape_does_not_clear_query_in_standalone_render() {
        let ctx = egui::Context::default();
        let tokens = tokens_for(true);
        let model = sample_roadmap_with_scale(key(200, 2_000), 1, 0, 0);
        let mut graph = ProcessGraphState {
            search_query: "alpha".to_string(),
            focus_search_requested: true,
            ..Default::default()
        };
        let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(600.0, 100.0));
        let mut out1 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let _ = render_search_box(ui, &tokens, &mut graph, &model, false);
            },
        );
        out1.textures_delta.clear();

        let mut out2 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::Key {
                    key: Key::Escape,
                    physical_key: Some(Key::Escape),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                let _ = render_search_box(ui, &tokens, &mut graph, &model, false);
            },
        );
        out2.textures_delta.clear();
        assert_eq!(
            graph.search_query, "alpha",
            "standalone render_search_box must leave Escape to the 6-level router"
        );
    }

    #[test]
    fn search_popover_hidden_when_modal_open_and_dismisses_on_outside_click() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let focus_k = key(200, 2_000);
        let model = sample_roadmap_with_scale(focus_k, 20, 0, 0);
        let sigs = HashMap::new();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(1360.0, 880.0));
        let mut graph = ProcessGraphState {
            model: Some(model),
            search_query: "mod_0015.dll".to_string(),
            ..Default::default()
        };

        let render_once = |graph: &mut ProcessGraphState, events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let _ = render_process_graph(
                        ui,
                        &tokens,
                        graph,
                        &sigs,
                        &BTreeMap::new(),
                        false,
                        false,
                    );
                },
            );
            out.textures_delta.clear();
            out.platform_output
                .accesskit_update
                .as_ref()
                .map(|u| {
                    u.nodes
                        .iter()
                        .any(|(_, n)| n.role() == egui::accesskit::Role::ListBox)
                })
                .unwrap_or(false)
        };

        // Visible initially.
        let _ = render_once(&mut graph, vec![]);
        assert!(render_once(&mut graph, vec![]));
        assert!(graph.search_popover_rect.is_some());

        // Hidden while a modal is open.
        crate::shortcuts::set_modal_open(&ctx, true);
        assert!(!render_once(&mut graph, vec![]));
        assert!(graph.search_popover_rect.is_none());
        crate::shortcuts::set_modal_open(&ctx, false);

        // Reappears after modal closes.
        assert!(render_once(&mut graph, vec![]));

        // Dismisses on outside primary press.
        let outside = pos2(200.0, 500.0);
        assert!(!render_once(
            &mut graph,
            vec![
                egui::Event::PointerMoved(outside),
                egui::Event::PointerButton {
                    pos: outside,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        ));
        assert!(!graph.search_popover_open);
        assert!(graph.search_popover_rect.is_none());

        // Reopens when focus is requested on the search box.
        graph.focus_search_requested = true;
        assert!(render_once(&mut graph, vec![]));
        assert!(graph.search_popover_open);
    }

    #[test]
    fn roadmap_refresh_preserves_valid_selection_and_navigation_resets_it() {
        let focus_k = key(200, 2_000);
        let other_k = key(100, 1_000);
        let initial = (*sample_roadmap_with_scale(focus_k, 4, 2, 10)).clone();
        let kept_child_id = initial.children[0].id.clone();
        let overflow_id = format!("overflow:{}", initial.focus.id);
        let modules_hub_id = initial.modules_hub.id.clone();

        let mut graph = ProcessGraphState::default();
        graph.open(focus_k, "focus.exe".to_string(), false);
        graph.pending_gen = 1;
        assert!(graph.handle_roadmap_response(1, focus_k, Ok(initial.clone())));
        assert_eq!(
            graph.selected_node_id.as_deref(),
            Some(initial.focus.id.as_str())
        );

        // 1. Same-focus refresh retains selected child when still present.
        graph.selected_node_id = Some(kept_child_id.clone());
        let refreshed_same = (*sample_roadmap_with_scale(focus_k, 4, 2, 10)).clone();
        graph.pending_gen = 2;
        assert!(graph.handle_roadmap_response(2, focus_k, Ok(refreshed_same)));
        assert_eq!(
            graph.selected_node_id.as_deref(),
            Some(kept_child_id.as_str())
        );

        // 2. Same-focus refresh retains selected hub node.
        graph.selected_node_id = Some(modules_hub_id.clone());
        let refreshed_hub = (*sample_roadmap_with_scale(focus_k, 4, 2, 10)).clone();
        graph.pending_gen = 3;
        assert!(graph.handle_roadmap_response(3, focus_k, Ok(refreshed_hub)));
        assert_eq!(
            graph.selected_node_id.as_deref(),
            Some(modules_hub_id.as_str())
        );

        // 3. Same-focus refresh retains None if user cleared selection.
        graph.selected_node_id = None;
        let refreshed_none = (*sample_roadmap_with_scale(focus_k, 4, 2, 10)).clone();
        graph.pending_gen = 4;
        assert!(graph.handle_roadmap_response(4, focus_k, Ok(refreshed_none)));
        assert_eq!(graph.selected_node_id, None);

        // 4. Same-focus refresh falls back to focus when selected child disappears.
        graph.selected_node_id = Some(kept_child_id);
        let refreshed_no_children = (*sample_roadmap_with_scale(focus_k, 4, 2, 0)).clone();
        graph.pending_gen = 5;
        assert!(graph.handle_roadmap_response(5, focus_k, Ok(refreshed_no_children)));
        assert_eq!(
            graph.selected_node_id.as_deref(),
            Some(initial.focus.id.as_str())
        );

        // 5. Same-focus refresh retains overflow when overflow exists, falls back when it disappears.
        let with_overflow = (*sample_roadmap_with_scale(focus_k, 4, 2, 10)).clone();
        graph.pending_gen = 6;
        assert!(graph.handle_roadmap_response(6, focus_k, Ok(with_overflow)));
        graph.selected_node_id = Some(overflow_id.clone());
        let still_overflow = (*sample_roadmap_with_scale(focus_k, 4, 2, 10)).clone();
        graph.pending_gen = 7;
        assert!(graph.handle_roadmap_response(7, focus_k, Ok(still_overflow)));
        assert_eq!(
            graph.selected_node_id.as_deref(),
            Some(overflow_id.as_str())
        );

        let no_overflow = (*sample_roadmap_with_scale(focus_k, 4, 2, 2)).clone();
        graph.pending_gen = 8;
        assert!(graph.handle_roadmap_response(8, focus_k, Ok(no_overflow)));
        assert_eq!(
            graph.selected_node_id.as_deref(),
            Some(initial.focus.id.as_str())
        );

        // 6. Navigating to another process resets selection to the new focus node.
        graph.selected_node_id = Some(modules_hub_id.clone());
        graph.open(other_k, "root.exe".to_string(), true);
        let other_model = (*sample_roadmap_with_scale(other_k, 2, 1, 1)).clone();
        graph.pending_gen = 9;
        assert!(graph.handle_roadmap_response(9, other_k, Ok(other_model.clone())));
        assert_eq!(
            graph.selected_node_id.as_deref(),
            Some(other_model.focus.id.as_str())
        );

        // 7. go_back resets selection to the previous focus node.
        graph.selected_node_id = Some(other_model.modules_hub.id.clone());
        assert_eq!(graph.go_back(), Some(focus_k));
        let back_model = (*sample_roadmap_with_scale(focus_k, 4, 2, 2)).clone();
        graph.pending_gen = 10;
        assert!(graph.handle_roadmap_response(10, focus_k, Ok(back_model.clone())));
        assert_eq!(
            graph.selected_node_id.as_deref(),
            Some(back_model.focus.id.as_str())
        );

        // 8. jump_to_breadcrumb resets selection to the target focus node.
        graph.open(other_k, "root.exe".to_string(), true);
        graph.pending_gen = 11;
        assert!(graph.handle_roadmap_response(11, other_k, Ok(other_model.clone())));
        graph.selected_node_id = Some(other_model.modules_hub.id.clone());
        assert_eq!(graph.jump_to_breadcrumb(0), Some(focus_k));
        let jumped_model = (*sample_roadmap_with_scale(focus_k, 4, 2, 2)).clone();
        graph.pending_gen = 12;
        assert!(graph.handle_roadmap_response(12, focus_k, Ok(jumped_model.clone())));
        assert_eq!(
            graph.selected_node_id.as_deref(),
            Some(jumped_model.focus.id.as_str())
        );
    }

    #[test]
    fn reveal_match_and_hub_item_click_hand_off_filtered_inspector() {
        let focus_k = key(200, 2_000);
        let model = sample_roadmap_with_scale(focus_k, 20, 0, 12);
        let overflow_id = format!("overflow:{}", model.focus.id);
        let modules_hub_id = model.modules_hub.id.clone();
        let mut graph = ProcessGraphState {
            model: Some(Arc::clone(&model)),
            ..Default::default()
        };

        // 1. Revealing a preview-capped module expands hub, selects hub, filters Inspector, queues centering.
        let mod_matches = search_roadmap_nodes(&model, "mod_0015.dll", &graph.expanded_hubs, false);
        assert_eq!(mod_matches.len(), 1);
        graph.reveal_match(&mod_matches[0]);
        assert!(graph.expanded_hubs.contains(&modules_hub_id));
        assert_eq!(
            graph.selected_node_id.as_deref(),
            Some(modules_hub_id.as_str())
        );
        assert_eq!(graph.inspector.active_tab, InspectorTab::Modules);
        assert_eq!(graph.inspector.filter_text, "mod_0015.dll");
        assert_eq!(
            graph.canvas.pending_center_node_id.as_deref(),
            Some(modules_hub_id.as_str())
        );

        // 2. Revealing an overflow child never inserts overflow:* into expanded_hubs and selects overflow node.
        graph.expanded_hubs.clear();
        let over_label = model.overflow_children[0].label.clone();
        let over_matches = search_roadmap_nodes(&model, &over_label, &graph.expanded_hubs, false);
        let over_match = over_matches
            .iter()
            .find(|m| m.collapsed_hub_id.as_deref() == Some(overflow_id.as_str()))
            .expect("overflow child match");
        graph.reveal_match(over_match);
        assert!(!graph.expanded_hubs.contains(&overflow_id));
        assert_eq!(
            graph.selected_node_id.as_deref(),
            Some(overflow_id.as_str())
        );
        assert_eq!(graph.inspector.active_tab, InspectorTab::Children);
        assert_eq!(graph.inspector.filter_text, over_label);
        assert_eq!(
            graph.canvas.pending_center_node_id.as_deref(),
            Some(overflow_id.as_str())
        );

        // 3. Clicking a HubItem card selects owning hub and filters the owning Inspector tab.
        let ctx = egui::Context::default();
        let _ = apply_canvas_action(
            &mut graph,
            &model,
            GraphCanvasAction::SelectHubItem {
                hub_id: modules_hub_id.clone(),
                filter_query: "mod_0001.dll".to_string(),
            },
            &ctx,
        );
        assert_eq!(
            graph.selected_node_id.as_deref(),
            Some(modules_hub_id.as_str())
        );
        assert_eq!(graph.inspector.active_tab, InspectorTab::Modules);
        assert_eq!(graph.inspector.filter_text, "mod_0001.dll");
    }

    #[test]
    fn search_popover_keyboard_arrows_and_enter_reveal_active_match() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let focus_k = key(200, 2_000);
        let model = sample_roadmap_with_scale(focus_k, 10, 0, 0);
        let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(1360.0, 880.0));
        let mut graph = ProcessGraphState {
            model: Some(Arc::clone(&model)),
            search_query: "mod_000".to_string(),
            ..Default::default()
        };
        let expected_matches =
            search_roadmap_nodes(&model, &graph.search_query, &graph.expanded_hubs, false);
        assert!(expected_matches.len() >= 2);
        let second_label = expected_matches[1].label.clone();

        let step = |graph: &mut ProcessGraphState, key: Option<Key>| {
            let events = key
                .map(|k| {
                    vec![egui::Event::Key {
                        key: k,
                        physical_key: Some(k),
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }]
                })
                .unwrap_or_default();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let anchor = render_search_box(ui, &tokens, graph, &model, false);
                    let _ = render_search_popover(ui, &tokens, graph, &model, anchor, false);
                },
            );
            out.textures_delta.clear();
        };

        // Focus search input and render popover.
        graph.focus_search_requested = true;
        step(&mut graph, None);
        assert_eq!(graph.search_active_index, 0);

        // ArrowDown moves active selection to index 1.
        step(&mut graph, Some(Key::ArrowDown));
        assert_eq!(graph.search_active_index, 1);

        // Enter reveals index 1 into Inspector with filter pre-filled.
        step(&mut graph, Some(Key::Enter));
        assert_eq!(graph.inspector.active_tab, InspectorTab::Modules);
        assert_eq!(graph.inspector.filter_text, second_label);
        assert!(graph.search_query.is_empty());
        assert_eq!(graph.search_active_index, 0);
    }

    #[test]
    fn search_popover_scrolls_active_row_beyond_row_10_and_reveals_it() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let focus_k = key(200, 2_000);
        let model = sample_roadmap_with_scale(focus_k, 20, 0, 0);
        let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(1360.0, 880.0));
        let mut graph = ProcessGraphState {
            model: Some(Arc::clone(&model)),
            search_query: "mod_00".to_string(),
            ..Default::default()
        };

        let mut last_rendered_texts = Vec::new();
        let step = |graph: &mut ProcessGraphState, key: Option<Key>, texts: &mut Vec<String>| {
            let events = key
                .map(|k| {
                    vec![egui::Event::Key {
                        key: k,
                        physical_key: Some(k),
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }]
                })
                .unwrap_or_default();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let anchor = render_search_box(ui, &tokens, graph, &model, false);
                    let _ = render_search_popover(ui, &tokens, graph, &model, anchor, false);
                },
            );
            *texts = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                    _ => None,
                })
                .collect();
            out.textures_delta.clear();
        };

        graph.focus_search_requested = true;
        step(&mut graph, None, &mut last_rendered_texts);
        for expected_idx in 1..=14 {
            step(&mut graph, Some(Key::ArrowDown), &mut last_rendered_texts);
            assert_eq!(graph.search_active_index, expected_idx);
            assert_eq!(ctx.memory(|m| m.focused()), graph.search_input_id);
        }
        // Settle scroll frame and confirm row 14 ("mod_0014.dll") is visible inside popover.
        step(&mut graph, None, &mut last_rendered_texts);
        assert!(
            last_rendered_texts
                .iter()
                .any(|t| t.contains("mod_0014.dll")),
            "expected mod_0014.dll to scroll into view, rendered: {last_rendered_texts:?}"
        );

        step(&mut graph, Some(Key::Enter), &mut last_rendered_texts);
        assert_eq!(graph.inspector.active_tab, InspectorTab::Modules);
        assert_eq!(graph.inspector.filter_text, "mod_0014.dll");
    }

    #[test]
    fn search_box_preserves_focus_on_arrows_when_zero_matches() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let focus_k = key(200, 2_000);
        let model = sample_roadmap_with_scale(focus_k, 5, 0, 0);
        let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(1360.0, 880.0));
        let mut graph = ProcessGraphState {
            model: Some(Arc::clone(&model)),
            search_query: "no_match_zzz".to_string(),
            focus_search_requested: true,
            ..Default::default()
        };
        let mut below_btn_id = None;

        let step = |graph: &mut ProcessGraphState,
                    key: Option<Key>,
                    btn_out: &mut Option<egui::Id>| {
            let events = key
                .map(|k| {
                    vec![egui::Event::Key {
                        key: k,
                        physical_key: Some(k),
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }]
                })
                .unwrap_or_default();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.vertical(|ui| {
                        let anchor = render_search_box(ui, &tokens, graph, &model, false);
                        let _ = render_search_popover(ui, &tokens, graph, &model, anchor, false);
                        *btn_out = Some(ui.button("Sibling below").id);
                    });
                },
            );
            out.textures_delta.clear();
        };

        step(&mut graph, None, &mut below_btn_id);
        let search_id = graph.search_input_id.expect("search input id");
        assert_eq!(ctx.memory(|m| m.focused()), Some(search_id));

        for k in [Key::ArrowDown, Key::ArrowUp, Key::ArrowDown] {
            step(&mut graph, Some(k), &mut below_btn_id);
            assert_ne!(
                ctx.memory(|m| m.focused()),
                below_btn_id,
                "focus escaped to sibling button on {k:?}"
            );
            assert_eq!(ctx.memory(|m| m.focused()), Some(search_id));
        }
    }
}
