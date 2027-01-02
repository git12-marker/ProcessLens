//! ProcessLens native desktop application (`eframe::App` vertical slice).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use egui::Margin;
use processlens_core::{
    AppSettings, CompareTarget, DensitySetting, ExplorerCounts, MetricSeriesStore, ProcessEventLog,
    ProcessKey, ProcessRecord, RemovedRow, RoadmapMode, SnapshotDiff, SnapshotSource,
    SnapshotStore, SystemInspector, TableDisplayRow, ThemeSetting, TimestampMs, TreeRollupMap,
    WhyTarget, apply_diff_to_map, apply_tick_to_roadmap, get_node_by_id, pick_initial_selection,
    project_explorer_with_rollups,
};

use crate::CliArgs;
use crate::a11y::Announcer;
use crate::backend::{Diagnostics, NativeBackend, WorkerResponse};
use crate::os::{
    ClipboardWriter, SystemClipboard, copy_with_feedback, detect_os_reduced_motion,
    detect_system_dark_mode, format_time_local,
};
use crate::persistence::save_to_path;
use crate::shortcuts::{
    ShortcutAction, ShortcutContext, route_escape, route_shortcut, set_modal_open,
};
use crate::theme::{
    apply_theme, ensure_unicode_fallback, load_windows_fonts, resolve_is_dark, tokens_for,
};
use crate::views::compare::{CompareAction, CompareState, render_compare};
use crate::views::explorer::{ExplorerAction, ExplorerState, render_explorer};
use crate::views::explorer_details::{COPIED_FEEDBACK_SECS, CopiedField, SelectionState};
use crate::views::graph_inspector::INSPECTOR_COPIED_FEEDBACK_SECS;
use crate::views::history::{HistoryAction, HistoryState, render_history};
use crate::views::overlays::{
    GlossaryDrawerState, SettingsModalAction, SettingsTransaction, render_glossary_drawer,
    render_settings_modal, render_shortcuts_modal, render_why_modal,
};
use crate::views::process_graph::{ProcessGraphAction, ProcessGraphState, render_process_graph};
use crate::views::status_bar::render_status_bar;
use crate::views::top_bar::{ActiveView, TopBarAction, render_top_bar};

/// Root `eframe::App` owning the reactive backend, persisted settings, view state, and announcer.
pub struct ProcessLensApp {
    backend: NativeBackend,
    settings_path: PathBuf,
    settings: AppSettings,
    active_interval_ms: Option<u32>,
    paused: bool,
    use_warp: bool,
    adapter_label: Option<String>,
    system_dark: bool,
    os_reduced_motion: bool,
    last_window_focused: bool,
    last_applied_dark: Option<bool>,
    last_applied_density: Option<DensitySetting>,
    active_view: ActiveView,
    explorer: ExplorerState,
    selection: SelectionState,
    process_graph: ProcessGraphState,
    snapshot_store: SnapshotStore,
    compare: CompareState,
    history_log: ProcessEventLog,
    history: HistoryState,
    metric_series: MetricSeriesStore,
    launch_baseline_captured: bool,
    next_snapshot_num: u64,
    why_target: Option<WhyTarget>,
    why_focus_init: bool,
    why_return_focus_id: Option<egui::Id>,
    settings_tx: Option<SettingsTransaction>,
    glossary_open: bool,
    glossary_state: GlossaryDrawerState,
    shortcuts_open: bool,
    shortcuts_focus_init: bool,
    last_focused_id: Option<egui::Id>,
    announcer: Announcer,
    records_by_id: BTreeMap<String, ProcessRecord>,
    projected_rows: Vec<TableDisplayRow>,
    tree_rollups: TreeRollupMap,
    counts: ExplorerCounts,
    latest_snapshot_seq: u64,
    monitoring_started_at_ms: TimestampMs,
    last_viewport_width: f32,
    sampled_at_ms: Option<TimestampMs>,
    last_error: Option<String>,
    settings_save_error: Option<String>,
    needs_projection: bool,
    diagnostics_enabled: bool,
    first_frame_reported: bool,
    exit_diagnostics_printed: bool,
    first_populated_frame_ms: Option<f64>,
    bench_exit_after: Option<Duration>,
    started_at: Instant,
}

impl ProcessLensApp {
    /// Creates a new `ProcessLensApp`, loading static fonts and consuming the baseline snapshot.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        inspector: Arc<dyn SystemInspector>,
        use_warp: bool,
        adapter_label: Option<String>,
        process_started_at: Instant,
        settings: AppSettings,
        settings_path: PathBuf,
        cli: CliArgs,
        egui_ctx: egui::Context,
    ) -> Self {
        let wake_ctx = egui_ctx.clone();
        Self::new_with_wake(
            inspector,
            use_warp,
            adapter_label,
            process_started_at,
            settings,
            settings_path,
            cli,
            egui_ctx,
            Arc::new(move || wake_ctx.request_repaint()),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new_with_wake(
        inspector: Arc<dyn SystemInspector>,
        use_warp: bool,
        adapter_label: Option<String>,
        process_started_at: Instant,
        settings: AppSettings,
        settings_path: PathBuf,
        cli: CliArgs,
        egui_ctx: egui::Context,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        load_windows_fonts(&egui_ctx);
        let system_dark = detect_system_dark_mode();
        let os_reduced_motion = detect_os_reduced_motion();
        let is_dark = resolve_is_dark(settings.theme, system_dark);
        let tokens = tokens_for(is_dark);
        apply_theme(&egui_ctx, &tokens, settings.density);

        let backend = NativeBackend::new(
            inspector,
            settings.refresh_interval_ms,
            settings.start_paused,
            wake,
        );
        let paused = settings.start_paused || settings.refresh_interval_ms.is_none();
        let active_interval_ms = settings.refresh_interval_ms;
        let initial_density = settings.density;
        let initial_graph = ProcessGraphState::from_preferences(settings.graph);

        let mut app = Self {
            backend,
            settings_path,
            settings,
            active_interval_ms,
            paused,
            use_warp,
            adapter_label,
            system_dark,
            os_reduced_motion,
            last_window_focused: true,
            last_applied_dark: Some(is_dark),
            last_applied_density: Some(initial_density),
            active_view: ActiveView::Explorer,
            explorer: ExplorerState::default(),
            selection: SelectionState::default(),
            process_graph: initial_graph,
            snapshot_store: SnapshotStore::new(),
            compare: CompareState::default(),
            history_log: ProcessEventLog::new(),
            history: HistoryState::default(),
            metric_series: MetricSeriesStore::new(),
            launch_baseline_captured: false,
            next_snapshot_num: 1,
            why_target: None,
            why_focus_init: false,
            why_return_focus_id: None,
            settings_tx: None,
            glossary_open: false,
            glossary_state: GlossaryDrawerState::default(),
            shortcuts_open: false,
            shortcuts_focus_init: false,
            last_focused_id: None,
            announcer: Announcer::new(),
            records_by_id: BTreeMap::new(),
            projected_rows: Vec::new(),
            tree_rollups: TreeRollupMap::default(),
            counts: ExplorerCounts::default(),
            latest_snapshot_seq: 0,
            monitoring_started_at_ms: 0,
            last_viewport_width: 1360.0,
            sampled_at_ms: None,
            last_error: None,
            settings_save_error: None,
            needs_projection: false,
            diagnostics_enabled: cli.diagnostics,
            first_frame_reported: false,
            exit_diagnostics_printed: false,
            first_populated_frame_ms: None,
            bench_exit_after: cli.bench_exit_after,
            started_at: process_started_at,
        };
        app.consume_pending_snapshot(&egui_ctx);
        if let Some(limit) = app.bench_exit_after {
            egui_ctx.request_repaint_after(limit);
        }
        app
    }

    pub fn diagnostics(&self) -> &Arc<Diagnostics> {
        self.backend.diagnostics()
    }

    /// Returns whether reduced motion is enabled by either user preference or the OS.
    pub fn reduced_motion(&self) -> bool {
        self.settings.reduce_motion || self.os_reduced_motion
    }

    /// Returns the active `Why?` evidence target queued for the provenance modal.
    pub fn why_target(&self) -> Option<&WhyTarget> {
        self.why_target.as_ref()
    }

    /// Returns whether any modal dialog or drawer is currently open.
    pub fn any_overlay_open(&self) -> bool {
        self.why_target.is_some()
            || self.settings_tx.is_some()
            || self.glossary_open
            || self.shortcuts_open
    }

    /// Opens the transactional `SettingsModal` without touching disk.
    pub fn open_settings(&mut self, ctx: &egui::Context) {
        self.process_graph.canvas.close_context_menu();
        self.why_target = None;
        self.why_focus_init = false;
        self.why_return_focus_id = None;
        self.process_graph.last_why_trigger_id = None;
        self.glossary_open = false;
        self.glossary_state.focus_initialized = false;
        self.shortcuts_open = false;
        self.shortcuts_focus_init = false;
        self.settings_tx = Some(SettingsTransaction::begin(&self.settings));
        ctx.request_repaint();
    }

    /// Opens the right-side `GlossaryDrawer`.
    pub fn open_glossary(&mut self, ctx: &egui::Context) {
        self.process_graph.canvas.close_context_menu();
        self.why_target = None;
        self.why_focus_init = false;
        self.why_return_focus_id = None;
        self.process_graph.last_why_trigger_id = None;
        if let Some(tx) = self.settings_tx.take() {
            self.settings = tx.cancel();
            self.sync_theme_immediately(ctx);
        }
        self.shortcuts_open = false;
        self.shortcuts_focus_init = false;
        self.glossary_open = true;
        self.glossary_state.focus_initialized = false;
        ctx.request_repaint();
    }

    /// Opens the `Keyboard shortcuts` modal.
    pub fn open_shortcuts(&mut self, ctx: &egui::Context) {
        self.process_graph.canvas.close_context_menu();
        self.why_target = None;
        self.why_focus_init = false;
        self.why_return_focus_id = None;
        self.process_graph.last_why_trigger_id = None;
        if let Some(tx) = self.settings_tx.take() {
            self.settings = tx.cancel();
            self.sync_theme_immediately(ctx);
        }
        self.glossary_open = false;
        self.glossary_state.focus_initialized = false;
        self.shortcuts_open = true;
        self.shortcuts_focus_init = false;
        ctx.request_repaint();
    }

    /// Cancels `SettingsModal`, rolling back live visual preview with zero disk write.
    pub fn cancel_settings(&mut self, ctx: &egui::Context) {
        if let Some(tx) = self.settings_tx.take() {
            self.settings = tx.cancel();
            self.sync_theme_immediately(ctx);
            ctx.request_repaint();
        }
    }

    /// Validates, atomically persists, and applies `SettingsModal` changes live.
    pub fn save_settings(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let draft = {
            let Some(tx) = self.settings_tx.as_mut() else {
                return Ok(());
            };
            match crate::views::overlays::validate_ancestor_depth_text(&tx.depth_text) {
                Ok(parsed) => {
                    tx.draft.ancestor_depth = parsed;
                    tx.depth_text = parsed.to_string();
                }
                Err(msg) => {
                    tx.error = Some(msg.clone());
                    ctx.request_repaint();
                    return Err(msg);
                }
            }
            tx.draft.clone()
        };
        if let Err(err) = draft.validate() {
            let msg = err.to_string();
            if let Some(tx) = &mut self.settings_tx {
                tx.error = Some(msg.clone());
            }
            ctx.request_repaint();
            return Err(msg);
        }
        match save_to_path(&self.settings_path, &draft) {
            Ok(saved) => {
                let baseline = self
                    .settings_tx
                    .take()
                    .map(|tx| tx.baseline)
                    .unwrap_or_else(|| self.settings.clone());
                self.apply_saved_settings(ctx, &baseline, saved);
                self.settings_save_error = None;
                self.announcer.announce("Settings saved.");
                ctx.request_repaint();
                Ok(())
            }
            Err(err) => {
                if let Some(tx) = &mut self.settings_tx {
                    tx.error = Some(err.clone());
                }
                ctx.request_repaint();
                Err(err)
            }
        }
    }

    fn reset_settings_defaults(&mut self, ctx: &egui::Context) {
        let defaults = AppSettings::default();
        if let Some(tx) = &mut self.settings_tx {
            tx.reset_draft_to(&defaults);
        }
        self.apply_preview_from_draft(ctx);
        self.announcer
            .announce("Defaults staged. Save to apply or Cancel to keep current settings.");
        ctx.request_repaint();
    }

    fn apply_preview_from_draft(&mut self, ctx: &egui::Context) {
        if let Some(tx) = &self.settings_tx {
            self.settings.theme = tx.draft.theme;
            self.settings.density = tx.draft.density;
            self.settings.reduce_motion = tx.draft.reduce_motion;
            self.settings.hide_sensitive_values = tx.draft.hide_sensitive_values;
            self.sync_theme_immediately(ctx);
            ctx.request_repaint();
        }
    }

    fn apply_saved_settings(
        &mut self,
        ctx: &egui::Context,
        prev: &AppSettings,
        saved: AppSettings,
    ) {
        self.settings = saved.clone();
        self.sync_theme_immediately(ctx);

        // Live refresh interval (start_paused never alters the active paused state).
        if saved.refresh_interval_ms != prev.refresh_interval_ms {
            match saved.refresh_interval_ms {
                Some(ms) => {
                    self.active_interval_ms = Some(ms);
                    if prev.refresh_interval_ms.is_none() {
                        self.paused = false;
                    }
                    self.backend.set_monitoring(Some(ms), self.paused);
                }
                None => {
                    self.active_interval_ms = None;
                    self.paused = true;
                    self.backend.set_monitoring(None, true);
                }
            }
        }

        // Live ancestor depth update on any open roadmap.
        if saved.ancestor_depth != prev.ancestor_depth
            && let Some(key) = self.process_graph.focus_key
        {
            self.process_graph.ancestor_depth_override = None;
            self.dispatch_roadmap_request(key, false);
        }

        // Live exited-child visibility update on any open non-Historical roadmap.
        if saved.show_exited_children != prev.show_exited_children {
            if !saved.show_exited_children {
                let sampled_at = self.sampled_at_ms.unwrap_or(self.monitoring_started_at_ms);
                if let Some(model_arc) = &mut self.process_graph.model
                    && model_arc.mode != RoadmapMode::Historical
                {
                    let dead_rows: Vec<RemovedRow> = model_arc
                        .children
                        .iter()
                        .chain(model_arc.overflow_children.iter())
                        .filter(|c| !c.is_alive)
                        .map(|c| RemovedRow {
                            id: c.id.clone(),
                            key: c.key.unwrap_or(ProcessKey {
                                pid: c.pid.unwrap_or(0),
                                creation_time_ms: None,
                            }),
                            name: c.label.clone(),
                        })
                        .collect();
                    if !dead_rows.is_empty() {
                        let synthetic = SnapshotDiff {
                            removed: dead_rows,
                            ..SnapshotDiff::default()
                        };
                        apply_tick_to_roadmap(
                            Arc::make_mut(model_arc),
                            &synthetic,
                            sampled_at,
                            false,
                            |ts| format_time_local(Some(ts)),
                        );
                    }
                }
            } else if self
                .process_graph
                .model
                .as_ref()
                .is_some_and(|m| m.mode != RoadmapMode::Historical)
                && let Some(key) = self.process_graph.focus_key
            {
                self.dispatch_roadmap_request(key, false);
            }
        }

        // Sync persisted Process Graph workspace preferences when Settings Save/Reset changed them.
        if saved.graph != prev.graph {
            self.process_graph.apply_preferences(saved.graph);
        }
    }

    fn sync_theme_immediately(&mut self, ctx: &egui::Context) {
        let is_dark = resolve_is_dark(self.settings.theme, self.system_dark);
        let tokens = tokens_for(is_dark);
        apply_theme(ctx, &tokens, self.settings.density);
        self.last_applied_dark = Some(is_dark);
        self.last_applied_density = Some(self.settings.density);
    }

    fn close_why_modal(&mut self, ctx: &egui::Context) {
        self.why_target = None;
        self.why_focus_init = false;
        let saved_return = self.why_return_focus_id.take();
        let pg_trigger = self.process_graph.last_why_trigger_id.take();
        let restore_id = saved_return.or(pg_trigger);
        if self.any_overlay_open() {
            // Re-seed focus inside whichever underlying modal/drawer remains visible.
            if let Some(tx) = &mut self.settings_tx {
                tx.focus_initialized = false;
            } else if self.glossary_open {
                self.glossary_state.focus_initialized = false;
            } else if self.shortcuts_open {
                self.shortcuts_focus_init = false;
            }
        } else if let Some(id) = restore_id {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        ctx.request_repaint();
    }

    fn shortcut_context(&self, ctx: &egui::Context, esc_pressed: bool) -> ShortcutContext {
        // egui::Memory::begin_pass clears `focused()` on Escape before render_ui runs,
        // so fall back to `last_focused_id` from the end of the prior frame when Escape arrived.
        let focused_id = ctx
            .memory(|m| m.focused())
            .or_else(|| esc_pressed.then_some(self.last_focused_id).flatten());
        let search_focused = (self.active_view == ActiveView::Explorer
            && self.explorer.search_input_id.is_some()
            && focused_id == self.explorer.search_input_id)
            || (self.active_view == ActiveView::Roadmap
                && self.process_graph.search_input_id.is_some()
                && focused_id == self.process_graph.search_input_id)
            || (self.active_view == ActiveView::Compare
                && self.compare.search_input_id.is_some()
                && focused_id == self.compare.search_input_id)
            || (self.active_view == ActiveView::History
                && self.history.search_input_id.is_some()
                && focused_id == self.history.search_input_id);
        let rename_focused = self.active_view == ActiveView::Compare
            && self.compare.rename_input_id.is_some()
            && focused_id == self.compare.rename_input_id;
        let text_input_focused = ctx.text_edit_focused() || search_focused || rename_focused;
        ShortcutContext {
            active_view: self.active_view,
            context_menu_open: self.process_graph.canvas.context_menu.is_some(),
            why_open: self.why_target.is_some(),
            settings_open: self.settings_tx.is_some(),
            glossary_open: self.glossary_open,
            shortcuts_open: self.shortcuts_open,
            search_focused,
            text_input_focused,
            has_graph_highlight: self.process_graph.has_highlight(),
            can_go_back: !self.process_graph.back_stack.is_empty(),
        }
    }

    fn intercept_pre_widget_keys(&mut self, ctx: &egui::Context) {
        let popup_open = ctx.any_popup_open();
        let esc_pressed = !popup_open
            && ctx.input(|i| {
                i.events.iter().any(|ev| {
                    matches!(
                        ev,
                        egui::Event::Key {
                            key: egui::Key::Escape,
                            pressed: true,
                            modifiers,
                            ..
                        } if !modifiers.ctrl && !modifiers.alt && !modifiers.command
                    )
                })
            });
        let sc = self.shortcut_context(ctx, esc_pressed);

        // 1. Pre-TextEdit Escape interception (6-level precedence).
        if esc_pressed
            && self.active_view == ActiveView::Compare
            && !self.any_overlay_open()
            && self.compare.renaming_id.is_some()
        {
            ctx.input_mut(|i| {
                if let Some(idx) = i.events.iter().position(|ev| {
                    matches!(
                        ev,
                        egui::Event::Key {
                            key: egui::Key::Escape,
                            pressed: true,
                            modifiers,
                            ..
                        } if !modifiers.ctrl && !modifiers.alt && !modifiers.command
                    )
                }) {
                    i.events.remove(idx);
                }
            });
            if let Some(id) = self.compare.rename_input_id {
                ctx.memory_mut(|m| m.surrender_focus(id));
            }
            self.compare.cancel_rename();
            return;
        }
        if esc_pressed {
            let esc_action = route_escape(&sc);
            let esc_consumed = esc_action.is_some()
                && ctx.input_mut(|i| {
                    let idx = i.events.iter().position(|ev| {
                        matches!(
                            ev,
                            egui::Event::Key {
                                key: egui::Key::Escape,
                                pressed: true,
                                modifiers,
                                ..
                            } if !modifiers.ctrl && !modifiers.alt && !modifiers.command
                        )
                    });
                    if let Some(idx) = idx {
                        i.events.remove(idx);
                        true
                    } else {
                        false
                    }
                });
            if esc_consumed && let Some(esc_action) = esc_action {
                match esc_action {
                    ShortcutAction::CloseContextMenu => {
                        self.process_graph.canvas.close_context_menu();
                    }
                    ShortcutAction::CloseWhy => {
                        self.close_why_modal(ctx);
                    }
                    ShortcutAction::CloseSettings => {
                        self.cancel_settings(ctx);
                    }
                    ShortcutAction::CloseGlossary => {
                        self.glossary_open = false;
                        self.glossary_state.focus_initialized = false;
                    }
                    ShortcutAction::CloseShortcuts => {
                        self.shortcuts_open = false;
                        self.shortcuts_focus_init = false;
                    }
                    ShortcutAction::BlurSearch => {
                        if let Some(id) = ctx.memory(|m| m.focused()).or(self.last_focused_id) {
                            ctx.memory_mut(|m| m.surrender_focus(id));
                        }
                        self.last_focused_id = None;
                    }
                    ShortcutAction::ClearGraphHighlight => {
                        self.process_graph.clear_highlight();
                    }
                    ShortcutAction::ReturnToExplorer => {
                        self.active_view = ActiveView::Explorer;
                    }
                    _ => {}
                }
                ctx.request_repaint();
                return;
            }
        }

        // 2. Suppress all global/view shortcuts while any modal dialog or drawer is open.
        if sc.any_modal_open() || popup_open {
            return;
        }

        let has_selected = self.selection.current_record(&self.records_by_id).is_some();
        let mut matched_actions = Vec::new();
        let mut drop_question_text = false;
        ctx.input_mut(|i| {
            let mut idx = 0;
            while idx < i.events.len() {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = i.events[idx]
                    && let Some(action) =
                        route_shortcut(&sc, key, modifiers, has_selected, popup_open)
                    && matches!(
                        action,
                        ShortcutAction::FocusSearch
                            | ShortcutAction::TogglePause
                            | ShortcutAction::OpenRoadmapForSelected
                            | ShortcutAction::OpenWhyForSelected
                            | ShortcutAction::GoBack
                            | ShortcutAction::ToggleShortcuts
                    )
                {
                    if action == ShortcutAction::ToggleShortcuts {
                        drop_question_text = true;
                    }
                    i.events.remove(idx);
                    matched_actions.push(action);
                    continue;
                }
                idx += 1;
            }
            if drop_question_text {
                i.events
                    .retain(|ev| !matches!(ev, egui::Event::Text(t) if t == "?"));
            }
        });

        for action in matched_actions {
            match action {
                ShortcutAction::FocusSearch => match self.active_view {
                    ActiveView::Explorer => self.explorer.focus_search_requested = true,
                    ActiveView::Roadmap => self.process_graph.focus_search_requested = true,
                    ActiveView::Compare => self.compare.focus_search_requested = true,
                    ActiveView::History => self.history.focus_search_requested = true,
                },
                ShortcutAction::TogglePause => {
                    self.handle_explorer_action(ctx, ExplorerAction::TogglePause);
                }
                ShortcutAction::OpenRoadmapForSelected => {
                    if let Some(rec) = self.selection.current_record(&self.records_by_id).cloned() {
                        self.handle_explorer_action(ctx, ExplorerAction::OpenRoadmap(rec));
                    }
                }
                ShortcutAction::OpenWhyForSelected => {
                    if let Some(model) = &self.process_graph.model {
                        let target_id = self
                            .process_graph
                            .selected_node_id
                            .as_deref()
                            .unwrap_or(model.focus.id.as_str());
                        if let Some(node) =
                            get_node_by_id(model, target_id, &|ts| format_time_local(Some(ts)))
                        {
                            self.process_graph.canvas.close_context_menu();
                            self.why_return_focus_id = self
                                .process_graph
                                .last_why_trigger_id
                                .take()
                                .or_else(|| ctx.memory(|m| m.focused()));
                            self.why_target = Some(WhyTarget::from_node(&node));
                            self.why_focus_init = false;
                        }
                    }
                }
                ShortcutAction::GoBack => {
                    self.handle_process_graph_action(ctx, ProcessGraphAction::Back);
                }
                ShortcutAction::ToggleShortcuts => {
                    self.open_shortcuts(ctx);
                }
                _ => {}
            }
            ctx.request_repaint();
        }
    }

    #[cfg(test)]
    pub(crate) fn settings(&self) -> &AppSettings {
        &self.settings
    }

    #[cfg(test)]
    pub(crate) fn active_interval_ms(&self) -> Option<u32> {
        self.active_interval_ms
    }

    #[cfg(test)]
    pub(crate) fn is_paused(&self) -> bool {
        self.paused
    }

    #[cfg(test)]
    pub(crate) fn has_roadmap_model(&self) -> bool {
        self.process_graph.model.is_some()
    }

    #[cfg(test)]
    pub(crate) fn find_record_by_name(&self, name: &str) -> Option<ProcessRecord> {
        self.records_by_id
            .values()
            .find(|r| r.name == name)
            .cloned()
    }

    #[cfg(test)]
    pub(crate) fn open_roadmap_for_test(&mut self, ctx: &egui::Context, rec: ProcessRecord) {
        self.handle_explorer_action(ctx, ExplorerAction::OpenRoadmap(rec));
    }

    #[cfg(test)]
    pub(crate) fn preview_settings_visual(
        &mut self,
        ctx: &egui::Context,
        theme: ThemeSetting,
        density: DensitySetting,
        reduce_motion: bool,
        hide_sensitive_values: bool,
    ) {
        if let Some(tx) = &mut self.settings_tx {
            tx.draft.theme = theme;
            tx.draft.density = density;
            tx.draft.reduce_motion = reduce_motion;
            tx.draft.hide_sensitive_values = hide_sensitive_values;
        }
        self.apply_preview_from_draft(ctx);
    }

    #[cfg(test)]
    pub(crate) fn edit_settings_draft(&mut self, f: impl FnOnce(&mut AppSettings)) {
        if let Some(tx) = &mut self.settings_tx {
            f(&mut tx.draft);
            tx.depth_text = tx.draft.ancestor_depth.to_string();
        }
    }

    #[cfg(test)]
    pub(crate) fn reset_settings_defaults_for_test(&mut self, ctx: &egui::Context) {
        self.reset_settings_defaults(ctx);
    }

    #[cfg(test)]
    pub(crate) fn effective_roadmap_depth(&self) -> usize {
        self.process_graph
            .options(self.settings.ancestor_depth, self.last_viewport_width)
            .ancestor_depth
    }

    #[cfg(test)]
    pub(crate) fn simulate_first_child_exited_for_test(&mut self, ts: TimestampMs) -> bool {
        let Some(model_arc) = &mut self.process_graph.model else {
            return false;
        };
        let Some(first_child) = model_arc.children.first().cloned() else {
            return false;
        };
        let diff = SnapshotDiff {
            removed: vec![RemovedRow {
                id: first_child.id,
                key: first_child.key.unwrap_or(ProcessKey {
                    pid: first_child.pid.unwrap_or(0),
                    creation_time_ms: None,
                }),
                name: first_child.label,
            }],
            ..SnapshotDiff::default()
        };
        apply_tick_to_roadmap(
            Arc::make_mut(model_arc),
            &diff,
            ts,
            self.settings.show_exited_children,
            |t| format_time_local(Some(t)),
        );
        true
    }

    #[cfg(test)]
    pub(crate) fn roadmap_has_exited_children(&self) -> bool {
        self.process_graph.model.as_ref().is_some_and(|m| {
            m.children
                .iter()
                .chain(m.overflow_children.iter())
                .any(|c| !c.is_alive)
        })
    }

    #[cfg(test)]
    pub(crate) fn pending_roadmap_gen(&self) -> u64 {
        self.process_graph.pending_gen
    }

    #[cfg(test)]
    pub(crate) fn is_roadmap_loading(&self) -> bool {
        self.process_graph.loading
    }

    #[cfg(test)]
    pub(crate) fn mark_roadmap_historical_for_test(&mut self) -> bool {
        let Some(model_arc) = &mut self.process_graph.model else {
            return false;
        };
        Arc::make_mut(model_arc).mode = RoadmapMode::Historical;
        true
    }

    /// Formats a structured single-line diagnostics summary for `--diagnostics` / benchmarks.
    pub fn diagnostics_summary(&self) -> String {
        self.diagnostics_summary_with_phase("summary")
    }

    /// Formats a structured single-line diagnostics summary tagged with `phase`.
    pub fn diagnostics_summary_with_phase(&self, phase: &str) -> String {
        let diag = self.backend.diagnostics();
        let cold_start_ms = self
            .first_populated_frame_ms
            .unwrap_or_else(|| self.started_at.elapsed().as_secs_f64() * 1_000.0);
        let adapter = self.adapter_label.as_deref().unwrap_or(if self.use_warp {
            "WARP"
        } else if cfg!(windows) {
            "DX12"
        } else {
            "Vulkan"
        });
        format!(
            "ProcessLens diagnostics [{phase}]: cold_start_ms={cold_start_ms:.1} adapter=\"{adapter}\" processes={} repaints={} ticks={} polls={} last_sample_us={} worker_skipped={}",
            self.counts.total_count,
            diag.repaint_count.load(Ordering::Relaxed),
            diag.tick_count.load(Ordering::Relaxed),
            diag.poll_count.load(Ordering::Relaxed),
            diag.last_sample_duration_us.load(Ordering::Relaxed),
            diag.worker_skipped_jobs.load(Ordering::Relaxed),
        )
    }

    /// Renders the full vertical-slice UI without requiring an `eframe::Frame` handle.
    pub fn render_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let window_focused = ctx.input(|i| i.focused);
        if window_focused && !self.last_window_focused {
            self.system_dark = detect_system_dark_mode();
            self.os_reduced_motion = detect_os_reduced_motion();
        }
        self.last_window_focused = window_focused;

        self.consume_pending_snapshot(&ctx);
        self.consume_worker_responses(&ctx);
        let vp_w = ctx.content_rect().width();
        if vp_w.is_finite() && vp_w > 0.0 {
            self.last_viewport_width = vp_w;
        }
        let now_s = ctx.input(|i| i.time);
        if self.selection.expire_copied_feedback(now_s) {
            ctx.request_repaint();
        } else if let Some(until) = self.selection.copied_until {
            ctx.request_repaint_after(Duration::from_secs_f64((until - now_s).max(0.01)));
        }
        if self.process_graph.inspector.expire_copied_feedback(now_s) {
            ctx.request_repaint();
        } else if let Some(until) = self.process_graph.inspector.copied_until {
            ctx.request_repaint_after(Duration::from_secs_f64((until - now_s).max(0.01)));
        }
        self.process_graph.sync_mode(self.paused);
        if self.needs_projection {
            self.reproject_rows();
        }

        // Intercept Escape and global shortcuts BEFORE any widget or TextEdit consumes them.
        self.intercept_pre_widget_keys(&ctx);
        let overlay_open = self.any_overlay_open();
        set_modal_open(&ctx, overlay_open);

        let is_dark = resolve_is_dark(self.settings.theme, self.system_dark);
        let tokens = tokens_for(is_dark);
        if self.last_applied_dark != Some(is_dark)
            || self.last_applied_density != Some(self.settings.density)
        {
            apply_theme(&ctx, &tokens, self.settings.density);
            self.last_applied_dark = Some(is_dark);
            self.last_applied_density = Some(self.settings.density);
        }

        let selected_record = self.selection.current_record(&self.records_by_id);
        let (roadmap_label, roadmap_pid) = match self.active_view {
            ActiveView::Roadmap => {
                if let Some(model) = &self.process_graph.model {
                    (Some(model.focus.label.as_str()), model.focus.pid)
                } else if let Some(crumb) = self.process_graph.breadcrumb.last() {
                    (Some(crumb.label.as_str()), Some(crumb.key.pid))
                } else {
                    (
                        selected_record.map(|r| r.name.as_str()),
                        selected_record.map(|r| r.key.pid),
                    )
                }
            }
            ActiveView::Explorer | ActiveView::Compare | ActiveView::History => (
                selected_record.map(|r| r.name.as_str()),
                selected_record.map(|r| r.key.pid),
            ),
        };

        // TopBar (46 px)
        let top_action = egui::Panel::top("processlens_topbar")
            .exact_size(tokens.topbar_h)
            .frame(
                egui::Frame::new()
                    .fill(tokens.paper_2)
                    .inner_margin(Margin::symmetric(tokens.space_3 as i8, 0)),
            )
            .show(ui, |ui| {
                if overlay_open {
                    ui.disable();
                }
                render_top_bar(ui, &tokens, self.active_view, roadmap_label, roadmap_pid)
            })
            .inner;
        if !overlay_open {
            self.handle_top_bar_action(&ctx, top_action, is_dark);
        }

        // StatusBar (28 px) + live polite announcer anchor
        let toggle_sensitive = egui::Panel::bottom("processlens_statusbar")
            .exact_size(tokens.statusbar_h)
            .frame(
                egui::Frame::new()
                    .fill(tokens.paper_2)
                    .inner_margin(Margin::symmetric(tokens.space_3 as i8, 0)),
            )
            .show(ui, |ui| {
                if overlay_open {
                    ui.disable();
                }
                let toggled = render_status_bar(
                    ui,
                    &tokens,
                    self.counts.total_count,
                    self.paused,
                    self.active_interval_ms,
                    self.sampled_at_ms,
                    self.backend.capabilities().is_elevated,
                    self.settings.hide_sensitive_values,
                    self.settings_save_error.as_deref(),
                );
                self.announcer.render_live_region(ui);
                toggled
            })
            .inner;
        if !overlay_open && toggle_sensitive {
            self.toggle_hide_sensitive(&ctx);
        }

        // Main workspace panel
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(tokens.paper))
            .show(ui, |ui| {
                if overlay_open {
                    ui.disable();
                }
                match self.active_view {
                    ActiveView::Explorer => {
                        let selected_record = self.selection.current_record(&self.records_by_id);
                        let selected_series =
                            selected_record.and_then(|r| self.metric_series.get(&r.key.id()));
                        let explorer_action = render_explorer(
                            ui,
                            &tokens,
                            self.settings.density,
                            &mut self.explorer,
                            &self.projected_rows,
                            self.counts,
                            selected_record,
                            &self.selection,
                            selected_series,
                            &self.tree_rollups,
                            self.active_interval_ms,
                            self.paused,
                            self.last_error.as_deref(),
                            self.settings.hide_sensitive_values,
                        );
                        if !overlay_open {
                            self.handle_explorer_action(&ctx, explorer_action);
                        }
                    }
                    ActiveView::Roadmap => {
                        let reduce_motion = self.reduced_motion();
                        let graph_action = render_process_graph(
                            ui,
                            &tokens,
                            &mut self.process_graph,
                            &self.selection.signatures,
                            &self.records_by_id,
                            self.settings.hide_sensitive_values,
                            reduce_motion,
                        );
                        if !overlay_open {
                            self.handle_process_graph_action(&ctx, graph_action);
                            if self.process_graph.inspector.resizer_drag_start.is_none() {
                                let next_prefs = self.process_graph.current_preferences();
                                if next_prefs != self.settings.graph {
                                    self.settings.graph = next_prefs;
                                    self.persist_settings();
                                }
                            }
                        }
                    }
                    ActiveView::Compare => {
                        let live_at_ms =
                            self.sampled_at_ms.unwrap_or(self.monitoring_started_at_ms);
                        let cmp_action = render_compare(
                            ui,
                            &tokens,
                            self.settings.density,
                            &self.snapshot_store,
                            &mut self.compare,
                            &self.records_by_id,
                            live_at_ms,
                            self.settings.hide_sensitive_values,
                        );
                        if !overlay_open {
                            self.handle_compare_action(&ctx, cmp_action);
                        }
                    }
                    ActiveView::History => {
                        let hist_action = render_history(
                            ui,
                            &tokens,
                            self.settings.density,
                            &self.history_log,
                            &mut self.history,
                            &self.records_by_id,
                            self.paused,
                            self.settings.hide_sensitive_values,
                        );
                        if !overlay_open {
                            self.handle_history_action(&ctx, hist_action);
                        }
                    }
                }
            });

        // Active overlay layer (highest Escape-precedence dialog rendered above inert backdrop)
        if let Some(target) = self.why_target.clone() {
            let has_underlying_overlay =
                self.settings_tx.is_some() || self.glossary_open || self.shortcuts_open;
            let restore_id = (!has_underlying_overlay)
                .then(|| {
                    self.why_return_focus_id
                        .or(self.process_graph.last_why_trigger_id)
                })
                .flatten();
            if render_why_modal(ui, &tokens, &target, restore_id, &mut self.why_focus_init) {
                self.close_why_modal(&ctx);
            }
        } else if let Some(tx) = self.settings_tx.as_mut() {
            let modal_action = render_settings_modal(ui, &tokens, tx);
            match modal_action {
                SettingsModalAction::None => {}
                SettingsModalAction::PreviewChanged => {
                    self.apply_preview_from_draft(&ctx);
                }
                SettingsModalAction::Save => {
                    let _ = self.save_settings(&ctx);
                }
                SettingsModalAction::Cancel => {
                    self.cancel_settings(&ctx);
                }
                SettingsModalAction::ResetDefaults => {
                    self.reset_settings_defaults(&ctx);
                }
            }
        } else if self.glossary_open {
            if render_glossary_drawer(ui, &tokens, &mut self.glossary_state) {
                self.glossary_open = false;
                self.glossary_state.focus_initialized = false;
                ctx.request_repaint();
            }
        } else if self.shortcuts_open
            && render_shortcuts_modal(ui, &tokens, &mut self.shortcuts_focus_init)
        {
            self.shortcuts_open = false;
            self.shortcuts_focus_init = false;
            ctx.request_repaint();
        }

        self.last_focused_id = ctx.memory(|m| m.focused());

        self.backend
            .diagnostics()
            .repaint_count
            .fetch_add(1, Ordering::Relaxed);

        if self.first_populated_frame_ms.is_none() && self.counts.total_count > 0 {
            self.first_populated_frame_ms = Some(self.started_at.elapsed().as_secs_f64() * 1_000.0);
            if self.diagnostics_enabled && !self.first_frame_reported {
                eprintln!(
                    "{}",
                    self.diagnostics_summary_with_phase("first_populated_frame")
                );
                self.first_frame_reported = true;
            }
        }

        self.tick_bench_exit(&ctx);
    }

    pub(crate) fn tick_bench_exit(&mut self, ctx: &egui::Context) {
        if let Some(limit) = self.bench_exit_after {
            let elapsed = self.started_at.elapsed();
            if elapsed >= limit {
                if self.diagnostics_enabled && !self.exit_diagnostics_printed {
                    eprintln!("{}", self.diagnostics_summary_with_phase("exit"));
                    self.exit_diagnostics_printed = true;
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                // `ViewportCommand::Close` queues `ViewportEvent::Close` for the next
                // pass; request a repaint so minimized/paused windows wake to exit.
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(limit - elapsed);
            }
        }
    }

    fn consume_pending_snapshot(&mut self, ctx: &egui::Context) {
        if let Some(update) = self.backend.take_pending_snapshot() {
            self.latest_snapshot_seq = update.seq;
            self.sampled_at_ms = Some(update.sampled_at_ms);
            self.monitoring_started_at_ms = update.monitoring_started_at_ms;
            self.last_error = update.last_error;
            // Ingest history and sparkline samples BEFORE mutating `records_by_id` so
            // removed/changed rows keep their pre-diff records and unchanged ticks are recorded.
            if self.last_error.is_none() || !update.rows.is_empty() {
                self.history_log.ingest_diff(
                    &update.diff,
                    &self.records_by_id,
                    update.sampled_at_ms,
                );
                let focus_id = self.process_graph.focus_key.map(|k| k.id());
                let mut protected_ids: Vec<&str> = Vec::with_capacity(2);
                if let Some(sel_id) = self.selection.selected_id.as_deref() {
                    protected_ids.push(sel_id);
                }
                if let Some(fid) = focus_id.as_deref()
                    && !protected_ids.contains(&fid)
                {
                    protected_ids.push(fid);
                }
                self.metric_series.record_snapshot(
                    &update.rows,
                    update.sampled_at_ms,
                    &protected_ids,
                );
            }
            let diff_result = apply_diff_to_map(&mut self.records_by_id, &update.diff);
            let mut selection_announced_exit_key: Option<ProcessKey> = None;
            if !update.diff.removed.is_empty() {
                let removed_ids: Vec<String> =
                    update.diff.removed.iter().map(|r| r.id.clone()).collect();
                for id in &removed_ids {
                    if id != processlens_core::ORPHAN_GROUP_ID {
                        self.explorer.collapsed_groups.remove(id);
                    }
                }
                let live_keys: std::collections::BTreeSet<ProcessKey> =
                    self.records_by_id.values().map(|r| r.key).collect();
                let mut keep_extra: Vec<ProcessKey> = self
                    .process_graph
                    .breadcrumb
                    .iter()
                    .map(|b| b.key)
                    .collect();
                if let Some(fk) = self.process_graph.focus_key {
                    keep_extra.push(fk);
                }
                self.selection.retain_keys(&live_keys, &keep_extra);
                if let Some(msg) = self
                    .selection
                    .handle_process_removed(&removed_ids, update.sampled_at_ms)
                {
                    selection_announced_exit_key = self.selection.selected_key;
                    self.announcer.announce(msg);
                }
            }
            if self.process_graph.model.is_some() {
                self.process_graph.record_snapshot_tick(
                    update.seq,
                    update.sampled_at_ms,
                    update.diff.clone(),
                );
                if self.active_view == ActiveView::Roadmap {
                    self.reconcile_process_graph(ctx, selection_announced_exit_key);
                }
            }
            self.selection.sync_pinned_snapshot(&self.records_by_id);
            if diff_result.topology_changed
                || diff_result.metrics_changed
                || self.projected_rows.is_empty()
            {
                for rec in &update.diff.added {
                    ensure_unicode_fallback(ctx, &rec.name);
                    if let processlens_core::Field::Available(path) = &rec.image_path {
                        ensure_unicode_fallback(ctx, path);
                    }
                }
                self.needs_projection = true;
            }
            if self.needs_projection {
                self.reproject_rows();
            }
            if !self.launch_baseline_captured && !self.records_by_id.is_empty() {
                let records: Vec<ProcessRecord> = self.records_by_id.values().cloned().collect();
                let count = records.len();
                if let Ok((id, _)) = self.snapshot_store.capture(
                    "Launch".to_string(),
                    update.sampled_at_ms,
                    SnapshotSource::LaunchBaseline,
                    records,
                    self.compare.baseline_id,
                    match self.compare.target {
                        Some(CompareTarget::Snapshot(b)) => Some(b),
                        _ => None,
                    },
                ) {
                    self.launch_baseline_captured = true;
                    if self.compare.baseline_id.is_none() {
                        self.compare.baseline_id = Some(id);
                    }
                    if self.compare.target.is_none() {
                        self.compare.target = Some(CompareTarget::Live);
                    }
                } else if count > 0 {
                    // Mark attempted so huge (> MAX_TOTAL_SNAPSHOT_RECORDS) baselines do not retry every tick.
                    self.launch_baseline_captured = true;
                }
            }
        }
    }

    fn consume_worker_responses(&mut self, ctx: &egui::Context) {
        for response in self.backend.drain_worker_responses() {
            match response {
                WorkerResponse::Detail { r#gen, key, result } => {
                    if self.selection.handle_detail_response(r#gen, key, result) {
                        ctx.request_repaint();
                    }
                }
                WorkerResponse::Signature { r#gen, key, result } => {
                    let matched_gen = self
                        .selection
                        .signatures
                        .get(&key)
                        .is_some_and(|s| s.request_gen == r#gen);
                    if let Some(msg) = self.selection.handle_signature_response(r#gen, key, result)
                    {
                        self.announcer.announce(msg);
                        ctx.request_repaint();
                    } else if matched_gen
                        && self.active_view == ActiveView::Roadmap
                        && self.process_graph.focus_key == Some(key)
                    {
                        self.announcer.announce("Signature check completed.");
                        ctx.request_repaint();
                    }
                }
                WorkerResponse::Roadmap { r#gen, key, result } => {
                    if r#gen == self.process_graph.pending_gen
                        && self.process_graph.focus_key == Some(key)
                        && let Ok(model) = &result
                        && let Some(processlens_core::Field::Available(sig)) =
                            &model.launch_facts.signature
                    {
                        let entry = self.selection.signatures.entry(key).or_default();
                        if !entry.loading && entry.info.is_none() && entry.error.is_none() {
                            entry.info = Some(sig.clone());
                        }
                    }
                    if self
                        .process_graph
                        .handle_roadmap_response(r#gen, key, result)
                    {
                        self.reconcile_process_graph(ctx, None);
                        self.process_graph.sync_mode(self.paused);
                        ctx.request_repaint();
                    }
                }
            }
        }
    }

    fn reconcile_process_graph(
        &mut self,
        ctx: &egui::Context,
        skip_exit_announce_key: Option<ProcessKey>,
    ) {
        let mut focus_exits = self
            .process_graph
            .reconcile_missed_ticks(self.settings.show_exited_children, |ts| {
                format_time_local(Some(ts))
            });
        let sampled_at = self.sampled_at_ms.unwrap_or(self.monitoring_started_at_ms);
        focus_exits.extend(self.process_graph.reconcile_against_records(
            &self.records_by_id,
            sampled_at,
            self.settings.show_exited_children,
            |ts| format_time_local(Some(ts)),
        ));
        if let Some(ts) = focus_exits.into_iter().next() {
            let already_announced = skip_exit_announce_key.is_some()
                && skip_exit_announce_key == self.process_graph.focus_key;
            if !already_announced {
                let label = self
                    .process_graph
                    .model
                    .as_ref()
                    .map(|m| m.focus.label.clone())
                    .unwrap_or_else(|| "Process".to_string());
                self.announcer.announce(format!(
                    "{label} exited at {}.",
                    format_time_local(Some(ts))
                ));
            }
            ctx.request_repaint();
        }
    }

    fn open_roadmap_for(
        &mut self,
        key: ProcessKey,
        label: String,
        push_history: bool,
        ctx: &egui::Context,
    ) {
        self.process_graph.open(key, label, push_history);
        self.dispatch_roadmap_request(key, false);
        ctx.request_repaint();
    }

    fn dispatch_roadmap_request(&mut self, key: ProcessKey, refresh: bool) {
        let options = self
            .process_graph
            .options(self.settings.ancestor_depth, self.last_viewport_width);
        let is_historical = (self.selection.selected_key == Some(key)
            && self.selection.exited_at_ms.is_some())
            || !self.records_by_id.contains_key(&key.id());
        let mode = if is_historical {
            processlens_core::RoadmapMode::Historical
        } else if self.paused {
            processlens_core::RoadmapMode::Paused
        } else {
            processlens_core::RoadmapMode::Live
        };
        let sampled_at = self.sampled_at_ms.unwrap_or(self.monitoring_started_at_ms);
        self.process_graph.missed_ticks.clear();
        self.process_graph.missed_ticks_overflowed = false;
        self.process_graph.last_reconciled_seq = self.latest_snapshot_seq;
        self.process_graph.pending_gen = self.backend.request_roadmap(
            key,
            options,
            mode,
            refresh,
            sampled_at,
            self.monitoring_started_at_ms,
        );
        self.process_graph.pending_key = Some(key);
        self.process_graph.loading = true;
        self.process_graph.error = None;
    }

    fn sync_selection_for_key(&mut self, key: ProcessKey) {
        if let Some(live) = self.records_by_id.get(&key.id()).cloned() {
            self.select_record(live);
        }
    }

    fn reproject_rows(&mut self) {
        let (rows, counts, rollups) = project_explorer_with_rollups(
            &self.records_by_id,
            &self.explorer.search_query,
            self.explorer.quick_filter,
            self.explorer.tree_mode,
            self.explorer.show_tree_totals,
            self.explorer.sort_column,
            self.explorer.sort_direction,
            &self.explorer.collapsed_groups,
        );
        self.projected_rows = rows;
        self.tree_rollups = rollups;
        self.counts = counts;
        self.needs_projection = false;

        if self.selection.selected_key.is_none()
            && let Some(initial) = pick_initial_selection(&self.projected_rows)
            && let Some(record) = self.records_by_id.get(&initial.id()).cloned()
        {
            self.select_record(record);
        }
    }

    fn select_record(&mut self, record: ProcessRecord) {
        let key = record.key;
        self.explorer.selected_key = Some(key);
        self.explorer.active_row_id = Some(key.id());
        if self.selection.select(record) {
            self.selection.detail_gen = self.backend.request_detail(key);
        }
    }

    fn toggle_hide_sensitive(&mut self, ctx: &egui::Context) {
        self.settings.hide_sensitive_values = !self.settings.hide_sensitive_values;
        self.persist_settings();
        self.announcer
            .announce(if self.settings.hide_sensitive_values {
                "Sensitive values hidden."
            } else {
                "Sensitive values shown."
            });
        ctx.request_repaint();
    }

    fn copy_with_writer(
        &mut self,
        ctx: &egui::Context,
        writer: &mut dyn ClipboardWriter,
        field: CopiedField,
        label: &'static str,
        value: &str,
    ) {
        let (ok, msg) = copy_with_feedback(writer, label, value);
        if ok {
            let now_s = ctx.input(|i| i.time);
            self.selection.mark_copied(field, now_s);
            ctx.request_repaint_after(Duration::from_secs_f64(COPIED_FEEDBACK_SECS));
        }
        self.announcer.announce(msg);
        ctx.request_repaint();
    }

    fn select_parent_exact(&mut self, parent_key: ProcessKey) -> bool {
        let Some(matched_key) = self
            .selection
            .select_parent(parent_key, &self.records_by_id)
        else {
            return false;
        };
        let matched_id = matched_key.id();
        self.explorer.selected_key = Some(matched_key);
        self.explorer.active_row_id = Some(matched_id.clone());
        self.explorer.scroll_to_row = self.projected_rows.iter().position(|row| match row {
            TableDisplayRow::Process { id, .. } => id == &matched_id,
            TableDisplayRow::Group { .. } => false,
        });
        self.selection.detail_gen = self.backend.request_detail(matched_key);
        true
    }

    fn handle_top_bar_action(
        &mut self,
        ctx: &egui::Context,
        action: TopBarAction,
        currently_dark: bool,
    ) {
        if action == TopBarAction::None {
            return;
        }
        match action {
            TopBarAction::None => unreachable!(),
            TopBarAction::NavigateExplorer => {
                self.active_view = ActiveView::Explorer;
            }
            TopBarAction::NavigateCompare => {
                self.active_view = ActiveView::Compare;
                self.compare.ensure_valid_selection(&self.snapshot_store);
            }
            TopBarAction::NavigateHistory => {
                self.active_view = ActiveView::History;
            }
            TopBarAction::NavigateRoadmap => {
                self.active_view = ActiveView::Roadmap;
                let selected = self
                    .selection
                    .current_record(&self.records_by_id)
                    .map(|r| (r.key, r.name.clone()));
                let keep_existing = self.process_graph.model.is_some()
                    && (selected.is_none()
                        || selected.as_ref().map(|(k, _)| *k) == self.process_graph.focus_key);
                if keep_existing {
                    self.reconcile_process_graph(ctx, None);
                    self.process_graph.sync_mode(self.paused);
                } else if let Some((key, label)) = selected {
                    self.open_roadmap_for(key, label, false, ctx);
                }
            }
            TopBarAction::ToggleTheme => {
                self.settings.theme = if currently_dark {
                    ThemeSetting::Light
                } else {
                    ThemeSetting::Dark
                };
                self.persist_settings();
                self.announcer.announce(if currently_dark {
                    "Switched to light theme."
                } else {
                    "Switched to dark theme."
                });
            }
            TopBarAction::OpenGlossary => {
                self.open_glossary(ctx);
                return;
            }
            TopBarAction::OpenShortcuts => {
                self.open_shortcuts(ctx);
                return;
            }
            TopBarAction::OpenSettings => {
                self.open_settings(ctx);
                return;
            }
        }
        ctx.request_repaint();
    }

    fn handle_explorer_action(&mut self, ctx: &egui::Context, action: ExplorerAction) {
        if action == ExplorerAction::None {
            return;
        }
        match action {
            ExplorerAction::None => unreachable!(),
            ExplorerAction::ProjectionChanged => {
                self.needs_projection = true;
            }
            ExplorerAction::SetInterval(next_ms) => match next_ms {
                Some(ms) => {
                    self.settings.refresh_interval_ms = Some(ms);
                    self.active_interval_ms = Some(ms);
                    self.paused = false;
                    self.backend.set_monitoring(Some(ms), false);
                    self.persist_settings();
                    self.announcer.announce(format!(
                        "Refresh interval set to {}.",
                        crate::views::explorer::format_interval_label(Some(ms), false)
                    ));
                }
                None => {
                    self.paused = true;
                    self.backend.set_monitoring(self.active_interval_ms, true);
                    self.announcer.announce("Monitoring paused.");
                }
            },
            ExplorerAction::TogglePause => {
                if self.paused {
                    let resume_ms = self
                        .active_interval_ms
                        .or(self.settings.refresh_interval_ms)
                        .unwrap_or(1_000);
                    self.active_interval_ms = Some(resume_ms);
                    self.paused = false;
                    self.backend.set_monitoring(Some(resume_ms), false);
                    self.announcer.announce("Monitoring resumed.");
                } else {
                    self.paused = true;
                    self.backend.set_monitoring(self.active_interval_ms, true);
                    self.announcer.announce("Monitoring paused.");
                }
            }
            ExplorerAction::ManualRefresh | ExplorerAction::RetrySample => {
                self.backend.trigger_manual_sample();
                self.announcer.announce("Sampling processes.");
            }
            ExplorerAction::Select(record) => {
                self.select_record(record);
            }
            ExplorerAction::OpenRoadmap(record) => {
                let key = record.key;
                let name = record.name.clone();
                if self.selection.selected_key != Some(key) {
                    self.select_record(record);
                }
                self.active_view = ActiveView::Roadmap;
                if self.process_graph.model.is_some() && self.process_graph.focus_key == Some(key) {
                    self.reconcile_process_graph(ctx, None);
                    self.process_graph.sync_mode(self.paused);
                } else {
                    self.open_roadmap_for(key, name, false, ctx);
                }
            }
            ExplorerAction::ToggleHideSensitive => {
                self.toggle_hide_sensitive(ctx);
                return;
            }
            ExplorerAction::VerifySignature(key) => {
                let request_gen = self.backend.request_signature(key);
                self.selection.begin_signature_request(key, request_gen);
            }
            ExplorerAction::SelectParent(parent_key) => {
                let _ = self.select_parent_exact(parent_key);
            }
            ExplorerAction::OpenWhy(target) => {
                self.process_graph.canvas.close_context_menu();
                self.process_graph.last_why_trigger_id = None;
                self.why_return_focus_id = ctx.memory(|m| m.focused());
                self.why_target = Some(target);
                self.why_focus_init = false;
            }
            ExplorerAction::RetryDetail => {
                if let Some(key) = self.selection.selected_key {
                    self.selection.detail_loading = true;
                    self.selection.detail_error = None;
                    self.selection.detail_gen = self.backend.request_detail(key);
                }
            }
            ExplorerAction::Copy {
                field,
                label,
                value,
            } => {
                let mut clipboard = SystemClipboard;
                self.copy_with_writer(ctx, &mut clipboard, field, label, &value);
                return;
            }
            ExplorerAction::Announce(msg) => {
                self.needs_projection = true;
                self.announcer.announce(msg);
            }
        }
        ctx.request_repaint();
    }

    fn handle_process_graph_action(&mut self, ctx: &egui::Context, action: ProcessGraphAction) {
        if action == ProcessGraphAction::None {
            return;
        }
        match action {
            ProcessGraphAction::None => unreachable!(),
            ProcessGraphAction::Back => {
                if let Some(prev_key) = self.process_graph.go_back() {
                    self.sync_selection_for_key(prev_key);
                    self.dispatch_roadmap_request(prev_key, false);
                }
            }
            ProcessGraphAction::BackToExplorer => {
                self.active_view = ActiveView::Explorer;
            }
            ProcessGraphAction::JumpBreadcrumb(idx) => {
                if let Some(key) = self.process_graph.jump_to_breadcrumb(idx) {
                    self.sync_selection_for_key(key);
                    self.dispatch_roadmap_request(key, false);
                }
            }
            ProcessGraphAction::Refresh => {
                if let Some(key) = self.process_graph.focus_key {
                    self.dispatch_roadmap_request(key, true);
                    self.announcer.announce("Details refreshed.");
                }
            }
            ProcessGraphAction::Recenter(key, label) => {
                self.sync_selection_for_key(key);
                self.open_roadmap_for(key, label, true, ctx);
                return;
            }
            ProcessGraphAction::ExtendAncestors => {
                self.process_graph
                    .extend_ancestors(self.settings.ancestor_depth, self.last_viewport_width);
                if let Some(key) = self.process_graph.focus_key {
                    self.dispatch_roadmap_request(key, false);
                }
            }
            ProcessGraphAction::OpenWhy(target) => {
                self.process_graph.canvas.close_context_menu();
                self.why_return_focus_id = self
                    .process_graph
                    .last_why_trigger_id
                    .take()
                    .or_else(|| ctx.memory(|m| m.focused()));
                self.why_target = Some(target);
                self.why_focus_init = false;
            }
            ProcessGraphAction::VerifySignature(key) => {
                let request_gen = self.backend.request_signature(key);
                self.selection.begin_signature_request(key, request_gen);
            }
            ProcessGraphAction::Copy {
                field,
                label,
                value,
            } => {
                let mut clipboard = SystemClipboard;
                let (ok, msg) = copy_with_feedback(&mut clipboard, label, &value);
                if ok {
                    let now_s = ctx.input(|i| i.time);
                    self.process_graph.inspector.mark_copied(field, now_s);
                    ctx.request_repaint_after(Duration::from_secs_f64(
                        INSPECTOR_COPIED_FEEDBACK_SECS,
                    ));
                }
                self.announcer.announce(msg);
            }
        }
        ctx.request_repaint();
    }

    fn handle_compare_action(&mut self, ctx: &egui::Context, action: CompareAction) {
        if action == CompareAction::None {
            return;
        }
        match action {
            CompareAction::None => unreachable!(),
            CompareAction::CaptureSnapshot => {
                let records: Vec<ProcessRecord> = self.records_by_id.values().cloned().collect();
                let count = records.len();
                let source = if self.paused {
                    SnapshotSource::Paused
                } else {
                    SnapshotSource::Live
                };
                let label = format!("Snapshot #{}", self.next_snapshot_num);
                let captured_at_ms = self.sampled_at_ms.unwrap_or(self.monitoring_started_at_ms);
                let pinned_b = match self.compare.target {
                    Some(CompareTarget::Snapshot(id)) => Some(id),
                    _ => None,
                };
                match self.snapshot_store.capture(
                    label.clone(),
                    captured_at_ms,
                    source,
                    records,
                    self.compare.baseline_id,
                    pinned_b,
                ) {
                    Ok((id, evicted)) => {
                        self.next_snapshot_num += 1;
                        self.compare.last_error = None;
                        if self.compare.baseline_id.is_none() {
                            self.compare.baseline_id = Some(id);
                            self.compare.target = Some(CompareTarget::Live);
                        } else {
                            self.compare.target = Some(CompareTarget::Snapshot(id));
                        }
                        if evicted.is_empty() {
                            self.announcer
                                .announce(format!("Captured {label} ({count} processes)."));
                        } else {
                            self.announcer.announce(format!(
                                "Captured {label} ({count} processes); evicted {} older snapshot(s).",
                                evicted.len()
                            ));
                        }
                    }
                    Err(err) => {
                        let msg = err.to_string();
                        self.compare.last_error = Some(msg.clone());
                        self.announcer.announce(msg);
                    }
                }
            }
            CompareAction::RenameSnapshot(id, new_label) => {
                match self.snapshot_store.rename(id, new_label) {
                    Ok(true) => {
                        self.compare.last_error = None;
                        self.compare.cancel_rename();
                        self.announcer.announce("Renamed snapshot.");
                    }
                    Ok(false) => {
                        self.compare.cancel_rename();
                    }
                    Err(err) => {
                        let msg = err.to_string();
                        self.compare.last_error = Some(msg.clone());
                        self.announcer.announce(msg);
                    }
                }
            }
            CompareAction::DeleteSnapshot(id) => {
                if self.snapshot_store.delete(id) {
                    if self.compare.renaming_id == Some(id) {
                        self.compare.cancel_rename();
                    }
                    self.compare.last_error = None;
                    self.compare.selected_row_id = None;
                    self.compare.ensure_valid_selection(&self.snapshot_store);
                    self.announcer.announce("Deleted snapshot.");
                }
            }
            CompareAction::ClearUnpinned => {
                let pinned_b = match self.compare.target {
                    Some(CompareTarget::Snapshot(id)) => Some(id),
                    _ => None,
                };
                let removed = self
                    .snapshot_store
                    .clear_unpinned(self.compare.baseline_id, pinned_b);
                self.compare.last_error = None;
                self.announcer
                    .announce(format!("Cleared {removed} unpinned snapshot(s)."));
            }
            CompareAction::OpenRoadmap(record) => {
                let key = record.key;
                let name = record.name.clone();
                if self.selection.selected_key != Some(key) {
                    self.select_record(record);
                }
                self.active_view = ActiveView::Roadmap;
                if self.process_graph.model.is_some() && self.process_graph.focus_key == Some(key) {
                    self.reconcile_process_graph(ctx, None);
                    self.process_graph.sync_mode(self.paused);
                } else {
                    self.open_roadmap_for(key, name, false, ctx);
                }
            }
        }
        ctx.request_repaint();
    }

    fn handle_history_action(&mut self, ctx: &egui::Context, action: HistoryAction) {
        if action == HistoryAction::None {
            return;
        }
        match action {
            HistoryAction::None => unreachable!(),
            HistoryAction::ClearHistory => {
                self.history_log.clear(self.sampled_at_ms);
                self.history.clear_frozen();
                self.history.selected_seq = None;
                self.announcer.announce("Cleared process history.");
            }
            HistoryAction::OpenRoadmap(record) => {
                let key = record.key;
                let name = record.name.clone();
                if self.selection.selected_key != Some(key) {
                    self.select_record(record);
                }
                self.active_view = ActiveView::Roadmap;
                if self.process_graph.model.is_some() && self.process_graph.focus_key == Some(key) {
                    self.reconcile_process_graph(ctx, None);
                    self.process_graph.sync_mode(self.paused);
                } else {
                    self.open_roadmap_for(key, name, false, ctx);
                }
            }
            HistoryAction::InspectLive(record) => {
                let id = record.key.id();
                self.active_view = ActiveView::Explorer;
                self.select_record(record);
                self.explorer.scroll_to_row =
                    self.projected_rows.iter().position(|row| match row {
                        TableDisplayRow::Process { id: row_id, .. } => row_id == &id,
                        TableDisplayRow::Group { .. } => false,
                    });
            }
            HistoryAction::InspectExited(record, exited_at_ms) => {
                let key = record.key;
                self.active_view = ActiveView::Explorer;
                self.explorer.selected_key = Some(key);
                self.explorer.active_row_id = Some(key.id());
                // Bump detail_gen so any previously queued live detail response is ignored.
                self.selection.detail_gen = self.selection.detail_gen.wrapping_add(1);
                self.selection.select_exited(record, exited_at_ms);
                self.announcer.announce(format!(
                    "Showing last observed snapshot for exited PID {}.",
                    key.pid
                ));
            }
        }
        ctx.request_repaint();
    }

    fn persist_settings(&mut self) {
        match save_to_path(&self.settings_path, &self.settings) {
            Ok(_) => {
                self.settings_save_error = None;
            }
            Err(err) => {
                eprintln!("ProcessLens: failed to save settings: {err}");
                self.settings_save_error = Some(err.clone());
                self.announcer
                    .announce(format!("Could not save settings: {err}"));
            }
        }
    }
}

impl Drop for ProcessLensApp {
    fn drop(&mut self) {
        if self.diagnostics_enabled && !self.exit_diagnostics_printed {
            eprintln!("{}", self.diagnostics_summary_with_phase("exit"));
            self.exit_diagnostics_printed = true;
        }
        self.backend.shutdown(Duration::from_millis(250));
    }
}

impl eframe::App for ProcessLensApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick_bench_exit(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.render_ui(ui);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU64;

    use crate::demo_mock::DemoMockInspector;

    use super::*;

    #[test]
    fn app_paused_idle_requests_zero_repaints() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();

        let wake_count = Arc::new(AtomicU64::new(0));
        let wake_counter = Arc::clone(&wake_count);
        let settings = AppSettings {
            start_paused: true,
            ..AppSettings::default()
        };
        let mut app = ProcessLensApp::new_with_wake(
            Arc::new(DemoMockInspector::with_now_ms(1_700_000_000_000)),
            false,
            None,
            Instant::now(),
            settings,
            std::env::temp_dir().join("processlens_unused_settings_task8.json"),
            CliArgs::default(),
            ctx.clone(),
            Arc::new(move || {
                wake_counter.fetch_add(1, Ordering::AcqRel);
            }),
        );

        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1360.0, 880.0));
        // Settle initial startup passes including the one-shot startup quick_detail fetch.
        let mut settle_t = 0.0_f64;
        for _ in 0..40 {
            let mut warm = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(settle_t),
                    ..Default::default()
                },
                |ui| app.render_ui(ui),
            );
            warm.textures_delta.clear();
            let delay = warm
                .viewport_output
                .get(&egui::ViewportId::ROOT)
                .map(|v| v.repaint_delay)
                .unwrap_or(Duration::ZERO);
            if app.selection.detail.is_some() && delay == Duration::MAX {
                break;
            }
            settle_t += 0.1;
            std::thread::sleep(Duration::from_millis(5));
        }
        let baseline_repaints = app.diagnostics().repaint_count.load(Ordering::Relaxed);
        let baseline_wakes = wake_count.load(Ordering::Acquire);

        // Run 3 idle frames after startup with paused monitoring.
        for idle_offset in [1.0, 2.0, 3.0] {
            let idle_t = settle_t + idle_offset;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(idle_t),
                    ..Default::default()
                },
                |ui| app.render_ui(ui),
            );
            out.textures_delta.clear();
            let delay = out
                .viewport_output
                .get(&egui::ViewportId::ROOT)
                .map(|v| v.repaint_delay)
                .unwrap_or(Duration::ZERO);
            assert_eq!(
                delay,
                Duration::MAX,
                "expected no app-scheduled repaint while paused; causes={:?}",
                ctx.repaint_causes()
            );
        }

        assert_eq!(
            wake_count.load(Ordering::Acquire),
            baseline_wakes,
            "expected zero background wake repaints while paused"
        );
        assert_eq!(
            app.diagnostics().repaint_count.load(Ordering::Relaxed),
            baseline_repaints + 3,
            "expected exactly the 3 harness-driven frames and zero extra repaints"
        );
        assert_eq!(
            app.diagnostics().poll_count.load(Ordering::Relaxed),
            1,
            "expected only the single startup baseline sample while paused"
        );
        assert!(
            app.first_populated_frame_ms.is_some(),
            "expected first_populated_frame_ms to be recorded once mock processes painted"
        );
        assert!(
            app.diagnostics_summary().contains("cold_start_ms="),
            "expected structured diagnostics summary"
        );
    }

    #[test]
    fn app_resume_from_none_interval_uses_1000ms_without_mutating_settings() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();

        let settings = AppSettings {
            refresh_interval_ms: None,
            start_paused: true,
            ..AppSettings::default()
        };
        let mut app = ProcessLensApp::new_with_wake(
            Arc::new(DemoMockInspector::with_now_ms(1_700_000_000_000)),
            false,
            Some("Intel Graphics (Dx12/IntegratedGpu)".to_string()),
            Instant::now(),
            settings,
            std::env::temp_dir().join("processlens_unused_resume_none_task8.json"),
            CliArgs {
                diagnostics: true,
                ..CliArgs::default()
            },
            ctx.clone(),
            Arc::new(|| {}),
        );

        assert!(app.paused);
        assert_eq!(app.active_interval_ms, None);
        assert_eq!(app.settings.refresh_interval_ms, None);

        app.handle_explorer_action(&ctx, ExplorerAction::TogglePause);
        assert!(!app.paused);
        assert_eq!(app.active_interval_ms, Some(1_000));
        assert_eq!(
            app.settings.refresh_interval_ms, None,
            "persisted settings.refresh_interval_ms must remain None until user selects an interval"
        );

        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1360.0, 880.0));
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| app.render_ui(ui),
        );
        out.textures_delta.clear();
        let update = out
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit update");
        assert!(
            update.nodes.iter().any(|(_, n)| {
                n.role() == egui::accesskit::Role::ComboBox
                    && n.label().is_some_and(|l| l.contains("Refresh 1 s"))
            }),
            "expected Explorer dropdown to reflect 1000 ms resume interval"
        );
        assert!(
            update
                .nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Live · 1/s")),
            "expected StatusBar to reflect Live · 1/s after resuming from None"
        );
        assert!(
            app.diagnostics_summary_with_phase("exit")
                .contains("adapter=\"Intel Graphics (Dx12/IntegratedGpu)\""),
            "expected diagnostics summary to report real adapter metadata"
        );
        assert!(app.first_frame_reported);
        assert!(
            !app.exit_diagnostics_printed,
            "first_populated_frame log must not suppress final exit summary"
        );
    }

    #[test]
    fn action_requests_immediate_repaint() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();

        let settings = AppSettings {
            start_paused: true,
            ..AppSettings::default()
        };
        let mut app = ProcessLensApp::new_with_wake(
            Arc::new(DemoMockInspector::with_now_ms(1_700_000_000_000)),
            false,
            None,
            Instant::now(),
            settings,
            std::env::temp_dir().join("processlens_unused_repaint_action_phase1.json"),
            CliArgs::default(),
            ctx.clone(),
            Arc::new(|| {}),
        );

        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1360.0, 880.0));
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(0.0),
                ..Default::default()
            },
            |ui| app.render_ui(ui),
        );
        out.textures_delta.clear();
        let settle_pause = |ctx: &egui::Context, app: &mut ProcessLensApp, t: f64| {
            let mut o = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(t),
                    ..Default::default()
                },
                |ui| app.render_ui(ui),
            );
            o.textures_delta.clear();
            o
        };
        let mut settle_t = 0.0_f64;
        let mut idle = settle_pause(&ctx, &mut app, settle_t);
        for _ in 0..40 {
            let delay = idle
                .viewport_output
                .get(&egui::ViewportId::ROOT)
                .map(|v| v.repaint_delay)
                .unwrap_or(Duration::ZERO);
            if app.selection.detail.is_some() && delay == Duration::MAX {
                break;
            }
            settle_t += 0.1;
            std::thread::sleep(Duration::from_millis(5));
            idle = settle_pause(&ctx, &mut app, settle_t);
        }
        assert_eq!(
            idle.viewport_output
                .get(&egui::ViewportId::ROOT)
                .map(|v| v.repaint_delay),
            Some(Duration::MAX),
            "app must be idle before action; causes={:?}",
            ctx.repaint_causes()
        );

        // Explorer Pause toggle while paused must request an immediate follow-up frame.
        let mut out_pause = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(settle_t + 1.0),
                ..Default::default()
            },
            |ui| {
                app.handle_explorer_action(ui.ctx(), ExplorerAction::TogglePause);
            },
        );
        out_pause.textures_delta.clear();
        assert_eq!(
            out_pause
                .viewport_output
                .get(&egui::ViewportId::ROOT)
                .map(|v| v.repaint_delay),
            Some(Duration::ZERO),
            "TogglePause must schedule immediate repaint"
        );
        assert!(!app.paused);

        // Pause again, then verify filter/projection action requests immediate repaint.
        app.paused = true;
        let mut out_filter = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(settle_t + 1.1),
                ..Default::default()
            },
            |ui| {
                app.handle_explorer_action(ui.ctx(), ExplorerAction::ProjectionChanged);
            },
        );
        out_filter.textures_delta.clear();
        assert_eq!(
            out_filter
                .viewport_output
                .get(&egui::ViewportId::ROOT)
                .map(|v| v.repaint_delay),
            Some(Duration::ZERO),
            "ProjectionChanged must schedule immediate repaint"
        );
        assert!(app.needs_projection);

        // Clicking "Hide sensitive values" in StatusBar while paused must request immediate repaint.
        let _ = settle_pause(&ctx, &mut app, settle_t + 1.2);
        let a11y_frame = settle_pause(&ctx, &mut app, settle_t + 1.5);
        let sensitive_rect = a11y_frame
            .platform_output
            .accesskit_update
            .as_ref()
            .and_then(|u| {
                u.nodes
                    .iter()
                    .find(|(_, n)| n.label() == Some("Hide sensitive values"))
                    .and_then(|(_, n)| n.bounds())
            })
            .expect("Hide sensitive values button bounds");
        let click_pos = egui::pos2(
            ((sensitive_rect.x0 + sensitive_rect.x1) * 0.5) as f32,
            ((sensitive_rect.y0 + sensitive_rect.y1) * 0.5) as f32,
        );
        let mut out_click = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(settle_t + 2.0),
                events: vec![
                    egui::Event::PointerMoved(click_pos),
                    egui::Event::PointerButton {
                        pos: click_pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: click_pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ui| app.render_ui(ui),
        );
        out_click.textures_delta.clear();
        assert!(app.settings.hide_sensitive_values);
        assert_eq!(
            out_click
                .viewport_output
                .get(&egui::ViewportId::ROOT)
                .map(|v| v.repaint_delay),
            Some(Duration::ZERO),
            "toggling Hide sensitive values while paused must schedule immediate repaint"
        );
    }

    #[test]
    fn app_wires_why_target_copy_feedback_and_reduced_motion() {
        struct StubClipboard(Result<(), String>);
        impl ClipboardWriter for StubClipboard {
            fn write_text(&mut self, _text: &str) -> Result<(), String> {
                self.0.clone()
            }
        }

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let settings = AppSettings {
            start_paused: true,
            reduce_motion: false,
            ..AppSettings::default()
        };
        let mut app = ProcessLensApp::new_with_wake(
            Arc::new(DemoMockInspector::with_now_ms(1_700_000_000_000)),
            false,
            None,
            Instant::now(),
            settings,
            std::env::temp_dir().join("processlens_unused_task9_app.json"),
            CliArgs::default(),
            ctx.clone(),
            Arc::new(|| {}),
        );

        let _ = app.reduced_motion();
        let target = WhyTarget {
            title: "Parent link for test.exe".to_string(),
            subtitle: Some("Reported PPID 4".to_string()),
            state: processlens_core::RelationState::ReportedByWindows,
            inference: None,
            evidence: processlens_core::Evidence {
                source: "Toolhelp32".to_string(),
                observed_at_ms: 1_700_000_000_000,
                note: "matched".to_string(),
                limit: "snapshot".to_string(),
                technical_detail: None,
            },
            exited_at_ms: None,
        };
        app.handle_explorer_action(&ctx, ExplorerAction::OpenWhy(target.clone()));
        assert_eq!(app.why_target(), Some(&target));

        let mut fail_clip = StubClipboard(Err("busy".to_string()));
        app.copy_with_writer(
            &ctx,
            &mut fail_clip,
            CopiedField::ImagePath,
            "Image path",
            r"C:\Windows\notepad.exe",
        );
        assert_eq!(app.selection.copied_field, None);
        assert_eq!(app.announcer.last_message(), "Could not copy Image path.");

        let mut ok_clip = StubClipboard(Ok(()));
        app.copy_with_writer(
            &ctx,
            &mut ok_clip,
            CopiedField::CommandLine,
            "Command line",
            "notepad.exe",
        );
        assert_eq!(app.selection.copied_field, Some(CopiedField::CommandLine));
        assert_eq!(app.announcer.last_message(), "Command line copied.");

        // Missing parent with reused PID must not jump in ProcessLensApp either.
        let before = app.selection.selected_key;
        let reused_pid = before.expect("initial selection").pid;
        assert!(!app.select_parent_exact(ProcessKey {
            pid: reused_pid,
            creation_time_ms: Some(123),
        }));
        assert_eq!(app.selection.selected_key, before);
    }

    #[test]
    fn open_roadmap_preserves_pinned_exit_state_and_detail() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let settings = AppSettings {
            start_paused: true,
            ..AppSettings::default()
        };
        let mut app = ProcessLensApp::new_with_wake(
            Arc::new(DemoMockInspector::with_now_ms(1_700_000_000_000)),
            false,
            None,
            Instant::now(),
            settings,
            std::env::temp_dir().join("processlens_unused_task9_open_roadmap.json"),
            CliArgs::default(),
            ctx.clone(),
            Arc::new(|| {}),
        );

        let initial_rec = app
            .selection
            .current_record(&app.records_by_id)
            .expect("initial selected record")
            .clone();
        let detail = processlens_core::QuickDetail {
            key: initial_rec.key,
            observed_at_ms: 1_700_000_005_000,
            image_path: initial_rec.image_path.clone(),
            command_line: processlens_core::Field::Available("test.exe --flag".to_string()),
            user: processlens_core::Field::Unavailable(
                processlens_core::UnavailableReason::AccessDenied,
            ),
            session_id: processlens_core::Field::Available(1),
            elevation: processlens_core::Field::Available(
                processlens_core::ElevationLevel::Standard,
            ),
            parent_link: None,
            signature: None,
            file_metadata: processlens_core::Field::Unavailable(
                processlens_core::UnavailableReason::AccessDenied,
            ),
            working_set_bytes: initial_rec.working_set_bytes.clone(),
            private_working_set_bytes: initial_rec.private_working_set_bytes.clone(),
            commit_bytes: processlens_core::Field::Available(42 * 1024 * 1024),
        };
        app.selection.detail = Some(detail.clone());
        app.selection.detail_loading = false;
        let gen_before = app.selection.detail_gen;

        // Simulate exit of the selected process.
        app.records_by_id.remove(&initial_rec.key.id());
        let exit_ts = 1_700_000_010_000;
        assert!(
            app.selection
                .handle_process_removed(&[initial_rec.key.id()], exit_ts)
                .is_some()
        );

        app.handle_explorer_action(&ctx, ExplorerAction::OpenRoadmap(initial_rec.clone()));
        assert_eq!(app.selection.exited_at_ms, Some(exit_ts));
        assert_eq!(app.selection.pinned_record.as_ref(), Some(&initial_rec));
        assert_eq!(app.selection.detail.as_ref(), Some(&detail));
        assert!(!app.selection.detail_loading);
        assert_eq!(app.selection.detail_gen, gen_before);
    }

    #[test]
    fn app_opens_roadmap_and_reconciles_missed_ticks_on_reentry() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();

        let inspector = Arc::new(DemoMockInspector::with_now_ms(1_700_000_000_000));
        let settings = AppSettings {
            start_paused: true,
            ..AppSettings::default()
        };
        let mut app = ProcessLensApp::new_with_wake(
            inspector,
            false,
            None,
            Instant::now(),
            settings,
            std::env::temp_dir().join("processlens_unused_task10_app.json"),
            CliArgs::default(),
            ctx.clone(),
            Arc::new(|| {}),
        );

        let code_rec = app
            .records_by_id
            .values()
            .find(|r| r.name == "Code.exe" && r.key.pid == 6240)
            .expect("Code.exe (6240) in mock data")
            .clone();
        let child_rec = app
            .records_by_id
            .values()
            .find(|r| r.ppid == 6240)
            .expect("child of Code.exe")
            .clone();

        app.handle_explorer_action(&ctx, ExplorerAction::OpenRoadmap(code_rec.clone()));
        assert_eq!(app.active_view, ActiveView::Roadmap);

        // Settle worker roadmap build.
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1360.0, 880.0));
        for step in 0..40 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(step as f64 * 0.05),
                    ..Default::default()
                },
                |ui| app.render_ui(ui),
            );
            out.textures_delta.clear();
            if app.process_graph.model.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            app.process_graph
                .model
                .as_ref()
                .expect("roadmap built")
                .focus
                .key,
            Some(code_rec.key)
        );

        // Return to Explorer, record a tick where a child exited while away from Graph tab.
        app.handle_top_bar_action(&ctx, TopBarAction::NavigateExplorer, true);
        assert_eq!(app.active_view, ActiveView::Explorer);
        let next_seq = app.latest_snapshot_seq + 1;
        app.latest_snapshot_seq = next_seq;
        app.records_by_id.remove(&child_rec.key.id());
        app.process_graph.record_snapshot_tick(
            next_seq,
            1_700_000_050_000,
            processlens_core::SnapshotDiff {
                removed: vec![processlens_core::RemovedRow {
                    id: child_rec.key.id(),
                    key: child_rec.key,
                    name: child_rec.name.clone(),
                }],
                ..processlens_core::SnapshotDiff::default()
            },
        );
        // Missed tick not yet applied while on Explorer.
        assert!(
            app.process_graph
                .model
                .as_ref()
                .unwrap()
                .children
                .iter()
                .find(|c| c.id == child_rec.key.id())
                .unwrap()
                .is_alive
        );

        // Switching back to Graph tab reconciles the missed exit immediately.
        app.handle_top_bar_action(&ctx, TopBarAction::NavigateRoadmap, true);
        assert_eq!(app.active_view, ActiveView::Roadmap);
        assert_eq!(app.process_graph.last_reconciled_seq, next_seq);
        let reconciled_child = app
            .process_graph
            .model
            .as_ref()
            .unwrap()
            .children
            .iter()
            .find(|c| c.id == child_rec.key.id())
            .expect("child retained when show_exited_children=true");
        assert!(!reconciled_child.is_alive);
        assert_eq!(reconciled_child.exited_at_ms, Some(1_700_000_050_000));
    }

    #[test]
    fn every_button_and_overlay_works_end_to_end() {
        let dir =
            std::env::temp_dir().join(format!("processlens_task12_e2e_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create e2e temp dir");
        let settings_path = dir.join("settings.json");

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let initial = AppSettings {
            start_paused: true,
            ..AppSettings::default()
        };
        crate::persistence::save_to_path(&settings_path, &initial).expect("seed settings");

        let mut app = ProcessLensApp::new_with_wake(
            Arc::new(DemoMockInspector::with_now_ms(1_700_000_000_000)),
            false,
            None,
            Instant::now(),
            initial.clone(),
            settings_path.clone(),
            CliArgs::default(),
            ctx.clone(),
            Arc::new(|| {}),
        );

        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1360.0, 880.0));
        let mut t = 0.0_f64;

        let run_frame = |ctx: &egui::Context,
                         app: &mut ProcessLensApp,
                         t: &mut f64,
                         events: Vec<egui::Event>|
         -> egui::FullOutput {
            *t += 0.05;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(*t),
                    events,
                    ..Default::default()
                },
                |ui| app.render_ui(ui),
            );
            out.textures_delta.clear();
            assert!(
                !app.announcer.last_message().contains("next milestone"),
                "unexpected stub announcement: {}",
                app.announcer.last_message()
            );
            out
        };

        let find_center =
            |out: &egui::FullOutput, pred: &dyn Fn(&egui::accesskit::Node) -> bool| {
                let update = out
                    .platform_output
                    .accesskit_update
                    .as_ref()
                    .expect("accesskit update");
                update
                    .nodes
                    .iter()
                    .find(|(_, n)| pred(n))
                    .and_then(|(_, n)| n.bounds())
                    .map(|b| egui::pos2(((b.x0 + b.x1) * 0.5) as f32, ((b.y0 + b.y1) * 0.5) as f32))
            };

        let click_at = |ctx: &egui::Context,
                        app: &mut ProcessLensApp,
                        t: &mut f64,
                        pos: egui::Pos2|
         -> egui::FullOutput {
            let _ = run_frame(ctx, app, t, vec![egui::Event::PointerMoved(pos)]);
            let _ = run_frame(
                ctx,
                app,
                t,
                vec![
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
            );
            run_frame(ctx, app, t, Vec::new())
        };

        let click_label =
            |ctx: &egui::Context, app: &mut ProcessLensApp, t: &mut f64, label: &str| {
                let frame = run_frame(ctx, app, t, Vec::new());
                let pos = find_center(&frame, &|n| n.label() == Some(label))
                    .unwrap_or_else(|| panic!("could not find AccessKit node labeled {label:?}"));
                click_at(ctx, app, t, pos)
            };

        let click_prefix = |ctx: &egui::Context,
                            app: &mut ProcessLensApp,
                            t: &mut f64,
                            prefix: &str| {
            let frame = run_frame(ctx, app, t, Vec::new());
            let pos = find_center(&frame, &|n| {
                n.label().is_some_and(|l| l.starts_with(prefix))
            })
            .unwrap_or_else(|| panic!("could not find AccessKit node starting with {prefix:?}"));
            click_at(ctx, app, t, pos)
        };

        let press_key = |ctx: &egui::Context,
                         app: &mut ProcessLensApp,
                         t: &mut f64,
                         key: egui::Key,
                         modifiers: egui::Modifiers| {
            let _ = run_frame(
                ctx,
                app,
                t,
                vec![egui::Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
            );
            run_frame(ctx, app, t, Vec::new())
        };

        let click_button_prefix = |ctx: &egui::Context,
                                   app: &mut ProcessLensApp,
                                   t: &mut f64,
                                   prefix: &str| {
            let frame = run_frame(ctx, app, t, Vec::new());
            let pos = find_center(&frame, &|n| {
                n.role() == egui::accesskit::Role::Button
                    && n.label().is_some_and(|l| l.starts_with(prefix))
            })
            .unwrap_or_else(|| panic!("could not find AccessKit button starting with {prefix:?}"));
            click_at(ctx, app, t, pos)
        };

        let click_tab_prefix =
            |ctx: &egui::Context, app: &mut ProcessLensApp, t: &mut f64, prefix: &str| {
                let frame = run_frame(ctx, app, t, Vec::new());
                let pos = find_center(&frame, &|n| {
                    n.role() == egui::accesskit::Role::Tab
                        && n.label().is_some_and(|l| l.starts_with(prefix))
                })
                .unwrap_or_else(|| panic!("could not find AccessKit tab starting with {prefix:?}"));
                click_at(ctx, app, t, pos)
            };

        let assert_idle =
            |ctx: &egui::Context, app: &mut ProcessLensApp, t: &mut f64, label: &str| {
                let mut last_delay = Duration::ZERO;
                for _ in 0..6 {
                    *t += 0.05;
                    let out = run_frame(ctx, app, t, Vec::new());
                    last_delay = out
                        .viewport_output
                        .get(&egui::ViewportId::ROOT)
                        .map(|v| v.repaint_delay)
                        .unwrap_or(Duration::ZERO);
                    if last_delay == Duration::MAX {
                        break;
                    }
                }
                assert_eq!(
                    last_delay,
                    Duration::MAX,
                    "expected zero leaked continuous repaints when idle ({label}); causes={:?}",
                    ctx.repaint_causes()
                );
            };

        // Wait for initial quick_detail load on Explorer.
        for _ in 0..40 {
            let out = run_frame(&ctx, &mut app, &mut t, Vec::new());
            if app.selection.detail.is_some()
                && out
                    .viewport_output
                    .get(&egui::ViewportId::ROOT)
                    .map(|v| v.repaint_delay)
                    == Some(Duration::MAX)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.selection.detail.is_some());

        // 1. TopBar: Theme toggle, Glossary, Shortcuts, Settings (Cancel & Save & Reset)
        click_label(&ctx, &mut app, &mut t, "Switch to light theme");
        assert_eq!(app.settings.theme, ThemeSetting::Light);
        click_label(&ctx, &mut app, &mut t, "Switch to dark theme");
        assert_eq!(app.settings.theme, ThemeSetting::Dark);

        // Glossary drawer: open -> filter -> clear -> idle check -> close
        let _ = click_label(&ctx, &mut app, &mut t, "Open glossary");
        assert!(app.glossary_open);
        assert_idle(&ctx, &mut app, &mut t, "glossary open");
        app.glossary_state.query = "svchost".to_string();
        click_label(&ctx, &mut app, &mut t, "Clear glossary search");
        assert!(app.glossary_state.query.is_empty());
        click_label(&ctx, &mut app, &mut t, "Close glossary");
        assert!(!app.glossary_open);

        // Shortcuts modal via TopBar button -> Tab -> Close shortcuts button -> backdrop dismiss -> `?`
        click_label(&ctx, &mut app, &mut t, "Open keyboard shortcuts");
        assert!(app.shortcuts_open);
        assert_idle(&ctx, &mut app, &mut t, "shortcuts open (topbar)");
        click_label(&ctx, &mut app, &mut t, "Close shortcuts");
        assert!(!app.shortcuts_open);

        // Backdrop click dismisses Glossary drawer.
        let _ = click_label(&ctx, &mut app, &mut t, "Open glossary");
        assert!(app.glossary_open);
        let _ = click_at(&ctx, &mut app, &mut t, egui::pos2(120.0, 200.0));
        assert!(
            !app.glossary_open,
            "clicking backdrop must close GlossaryDrawer"
        );

        let shift = egui::Modifiers {
            shift: true,
            ..Default::default()
        };
        let _ = press_key(&ctx, &mut app, &mut t, egui::Key::Slash, shift);
        assert!(app.shortcuts_open);
        assert_idle(&ctx, &mut app, &mut t, "shortcuts open");
        // Verify `?` does NOT close or leak while ShortcutsModal is open.
        let _ = press_key(&ctx, &mut app, &mut t, egui::Key::Slash, shift);
        assert!(app.shortcuts_open);
        // Tab stays inside ShortcutsModal.
        let before_focus = ctx.memory(|m| m.focused());
        let _ = press_key(
            &ctx,
            &mut app,
            &mut t,
            egui::Key::Tab,
            egui::Modifiers::NONE,
        );
        let after_focus = ctx.memory(|m| m.focused());
        assert_ne!(before_focus, after_focus, "Tab should cycle inside modal");
        click_label(&ctx, &mut app, &mut t, "Done");
        assert!(!app.shortcuts_open);

        // Settings modal: live preview -> Cancel rollback -> depth +/- & TextEdit -> checkboxes -> Save -> Reset deletes file -> Close
        let before_disk = std::fs::read_to_string(&settings_path).expect("read before");
        let _ = click_label(&ctx, &mut app, &mut t, "Open settings");
        assert!(app.settings_tx.is_some());
        assert_idle(&ctx, &mut app, &mut t, "settings open");
        click_label(&ctx, &mut app, &mut t, "Reduce motion");
        assert!(app.settings.reduce_motion);
        click_label(&ctx, &mut app, &mut t, "Hide sensitive values");
        assert!(app.settings.hide_sensitive_values);
        assert_eq!(
            std::fs::read_to_string(&settings_path).expect("read during preview"),
            before_disk
        );
        click_label(&ctx, &mut app, &mut t, "Cancel");
        assert!(app.settings_tx.is_none());
        assert!(!app.settings.reduce_motion);
        assert!(!app.settings.hide_sensitive_values);
        assert_eq!(
            std::fs::read_to_string(&settings_path).expect("read after cancel"),
            before_disk
        );

        click_label(&ctx, &mut app, &mut t, "Open settings");
        click_label(&ctx, &mut app, &mut t, "Increase ancestor depth");
        assert_eq!(app.settings_tx.as_ref().unwrap().draft.ancestor_depth, 6);
        click_label(&ctx, &mut app, &mut t, "Decrease ancestor depth");
        assert_eq!(app.settings_tx.as_ref().unwrap().draft.ancestor_depth, 5);
        let depth_edit_frame = click_label(&ctx, &mut app, &mut t, "Default ancestor depth");
        let _ = depth_edit_frame;
        let _ = press_key(
            &ctx,
            &mut app,
            &mut t,
            egui::Key::A,
            egui::Modifiers {
                ctrl: true,
                command: true,
                ..Default::default()
            },
        );
        let _ = run_frame(
            &ctx,
            &mut app,
            &mut t,
            vec![egui::Event::Text("7".to_string())],
        );
        assert_eq!(app.settings_tx.as_ref().unwrap().draft.ancestor_depth, 7);
        click_label(&ctx, &mut app, &mut t, "Start paused");
        assert!(!app.settings_tx.as_ref().unwrap().draft.start_paused);
        click_label(&ctx, &mut app, &mut t, "Show exited children");
        assert!(!app.settings_tx.as_ref().unwrap().draft.show_exited_children);
        click_label(&ctx, &mut app, &mut t, "Save");
        assert!(app.settings_tx.is_none());
        let saved_disk = crate::persistence::load_from_path(&settings_path);
        assert_eq!(saved_disk.ancestor_depth, 7);
        assert!(!saved_disk.start_paused);
        assert!(!saved_disk.show_exited_children);
        click_label(&ctx, &mut app, &mut t, "Open settings");
        click_label(&ctx, &mut app, &mut t, "Reset defaults");
        assert_eq!(
            app.settings_tx.as_ref().unwrap().draft,
            AppSettings::default()
        );
        assert_eq!(
            crate::persistence::load_from_path(&settings_path),
            saved_disk,
            "Reset defaults must not modify settings.json before Save"
        );
        click_label(&ctx, &mut app, &mut t, "Close settings");
        assert!(app.settings_tx.is_none());
        assert_eq!(app.settings, saved_disk);
        assert_eq!(
            crate::persistence::load_from_path(&settings_path),
            saved_disk
        );
        click_label(&ctx, &mut app, &mut t, "Open settings");
        click_label(&ctx, &mut app, &mut t, "Reset defaults");
        click_label(&ctx, &mut app, &mut t, "Save");
        assert!(app.settings_tx.is_none());
        assert_eq!(app.settings, AppSettings::default());
        assert_eq!(
            crate::persistence::load_from_path(&settings_path),
            AppSettings::default()
        );

        // 2. StatusBar: Hide sensitive values toggle
        click_label(&ctx, &mut app, &mut t, "Hide sensitive values");
        assert!(app.settings.hide_sensitive_values);
        click_label(&ctx, &mut app, &mut t, "Sensitive hidden");
        assert!(!app.settings.hide_sensitive_values);

        // 3. Explorer toolbar, filters, Tree mode, pause/resume, manual refresh, search blur, Details Why?
        click_label(&ctx, &mut app, &mut t, "Active CPU");
        assert_eq!(
            app.explorer.quick_filter,
            processlens_core::QuickFilter::ActiveCpu
        );
        click_label(&ctx, &mut app, &mut t, "Inspectable");
        assert_eq!(
            app.explorer.quick_filter,
            processlens_core::QuickFilter::Inspectable
        );
        click_label(&ctx, &mut app, &mut t, "Protected");
        assert_eq!(
            app.explorer.quick_filter,
            processlens_core::QuickFilter::Protected
        );
        click_label(&ctx, &mut app, &mut t, "All");
        assert_eq!(
            app.explorer.quick_filter,
            processlens_core::QuickFilter::All
        );

        click_label(&ctx, &mut app, &mut t, "Tree mode");
        assert!(app.explorer.tree_mode);
        click_label(&ctx, &mut app, &mut t, "Tree mode");
        assert!(!app.explorer.tree_mode);

        // Pause / Resume / Refresh
        let was_paused = app.paused;
        let pause_btn = if was_paused {
            "Resume live updates"
        } else {
            "Pause live updates"
        };
        click_label(&ctx, &mut app, &mut t, pause_btn);
        assert_eq!(app.paused, !was_paused);
        let pause_btn_2 = if app.paused {
            "Resume live updates"
        } else {
            "Pause live updates"
        };
        click_label(&ctx, &mut app, &mut t, pause_btn_2);
        assert_eq!(app.paused, was_paused);
        click_label(&ctx, &mut app, &mut t, "Refresh process list now");
        assert_eq!(app.announcer.last_message(), "Sampling processes.");

        // Search focus via `/` + Esc blur (Level 4)
        let _ = press_key(
            &ctx,
            &mut app,
            &mut t,
            egui::Key::Slash,
            egui::Modifiers::NONE,
        );
        let _ = run_frame(&ctx, &mut app, &mut t, Vec::new());
        assert_eq!(ctx.memory(|m| m.focused()), app.explorer.search_input_id);
        app.explorer.search_query = "Code".to_string();
        let _ = press_key(
            &ctx,
            &mut app,
            &mut t,
            egui::Key::Escape,
            egui::Modifiers::NONE,
        );
        assert_ne!(ctx.memory(|m| m.focused()), app.explorer.search_input_id);
        assert_eq!(app.explorer.search_query, "Code");
        click_label(&ctx, &mut app, &mut t, "Clear search");
        assert!(app.explorer.search_query.is_empty());

        // Select Code.exe so Process Graph has rich children, modules, network, services & overflow.
        let code_rec = app.find_record_by_name("Code.exe").expect("Code.exe");
        app.select_record(code_rec);
        for _ in 0..40 {
            let _ = run_frame(&ctx, &mut app, &mut t, Vec::new());
            if app.selection.detail.is_some()
                && app.selection.detail.as_ref().unwrap().parent_link.is_some()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }

        // Explorer column sort header click (PID).
        let pid_hdr_frame = run_frame(&ctx, &mut app, &mut t, Vec::new());
        let pid_hdr_bounds = pid_hdr_frame
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit update")
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == egui::accesskit::Role::ColumnHeader && n.label() == Some("PID")
            })
            .and_then(|(_, n)| n.bounds())
            .expect("PID column header bounds");
        let pid_hdr_pos = if pid_hdr_bounds.x0.is_finite()
            && pid_hdr_bounds.x1.is_finite()
            && pid_hdr_bounds.y0.is_finite()
            && pid_hdr_bounds.y1.is_finite()
        {
            egui::pos2(
                ((pid_hdr_bounds.x0 + pid_hdr_bounds.x1) * 0.5) as f32,
                ((pid_hdr_bounds.y0 + pid_hdr_bounds.y1) * 0.5) as f32,
            )
        } else {
            panic!("non-finite PID column header bounds: {pid_hdr_bounds:?}");
        };
        click_at(&ctx, &mut app, &mut t, pid_hdr_pos);
        assert_eq!(app.explorer.sort_column, processlens_core::SortColumn::Pid);

        // Details Why? button -> opens Why modal -> Esc closes & restores focus
        let _ = click_label(&ctx, &mut app, &mut t, "Why?");
        assert!(app.why_target.is_some());
        assert_idle(&ctx, &mut app, &mut t, "why modal open");
        let _ = press_key(
            &ctx,
            &mut app,
            &mut t,
            egui::Key::Escape,
            egui::Modifiers::NONE,
        );
        assert!(app.why_target.is_none());

        // 4. Open Process Graph via Explorer Details button
        click_label(&ctx, &mut app, &mut t, "Open Process Graph");
        assert_eq!(app.active_view, ActiveView::Roadmap);
        for _ in 0..40 {
            let _ = run_frame(&ctx, &mut app, &mut t, Vec::new());
            if app.process_graph.model.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.process_graph.model.is_some());

        // Process Graph header controls: Layout Standard/Crescent, View Outline/Canvas, Layers, Refresh, Inspector toggle
        click_label(&ctx, &mut app, &mut t, "Crescent");
        assert_eq!(
            app.process_graph.layout_mode,
            processlens_core::GraphLayoutMode::Crescent
        );
        click_label(&ctx, &mut app, &mut t, "Standard");
        assert_eq!(
            app.process_graph.layout_mode,
            processlens_core::GraphLayoutMode::Standard
        );

        click_label(&ctx, &mut app, &mut t, "Outline");
        assert_eq!(
            app.process_graph.view_mode,
            processlens_core::GraphViewMode::Outline
        );
        // Outline Why? button opens Why modal
        click_prefix(&ctx, &mut app, &mut t, "Why? Code.exe");
        assert!(app.why_target.is_some());
        click_label(&ctx, &mut app, &mut t, "Close");
        assert!(app.why_target.is_none());
        click_label(&ctx, &mut app, &mut t, "Canvas");
        assert_eq!(
            app.process_graph.view_mode,
            processlens_core::GraphViewMode::Canvas
        );

        click_button_prefix(&ctx, &mut app, &mut t, "Modules (");
        assert!(!app.process_graph.filters.modules);
        click_button_prefix(&ctx, &mut app, &mut t, "Modules (");
        assert!(app.process_graph.filters.modules);
        click_button_prefix(&ctx, &mut app, &mut t, "Network (");
        assert!(!app.process_graph.filters.network);
        click_button_prefix(&ctx, &mut app, &mut t, "Network (");
        assert!(app.process_graph.filters.network);
        click_button_prefix(&ctx, &mut app, &mut t, "Services (");
        assert!(!app.process_graph.filters.services);
        click_button_prefix(&ctx, &mut app, &mut t, "Services (");
        assert!(app.process_graph.filters.services);
        click_button_prefix(&ctx, &mut app, &mut t, "Children (");
        assert!(!app.process_graph.filters.children);
        click_button_prefix(&ctx, &mut app, &mut t, "Children (");
        assert!(app.process_graph.filters.children);

        // Inspector tabs + Why is this here? + collapse/expand
        click_label(&ctx, &mut app, &mut t, "Why is this here?");
        assert!(app.why_target.is_some());
        click_label(&ctx, &mut app, &mut t, "Close");
        assert!(app.why_target.is_none());
        click_tab_prefix(&ctx, &mut app, &mut t, "Children");
        assert_eq!(
            app.process_graph.inspector.active_tab,
            crate::views::graph_inspector::InspectorTab::Children
        );
        click_tab_prefix(&ctx, &mut app, &mut t, "Modules");
        assert_eq!(
            app.process_graph.inspector.active_tab,
            crate::views::graph_inspector::InspectorTab::Modules
        );
        click_tab_prefix(&ctx, &mut app, &mut t, "Network");
        assert_eq!(
            app.process_graph.inspector.active_tab,
            crate::views::graph_inspector::InspectorTab::Network
        );
        click_tab_prefix(&ctx, &mut app, &mut t, "Services");
        assert_eq!(
            app.process_graph.inspector.active_tab,
            crate::views::graph_inspector::InspectorTab::Services
        );
        click_label(&ctx, &mut app, &mut t, "Details");
        assert_eq!(
            app.process_graph.inspector.active_tab,
            crate::views::graph_inspector::InspectorTab::Details
        );
        click_label(&ctx, &mut app, &mut t, "Hide inspector panel");
        assert!(!app.process_graph.side_panel_open);
        click_label(&ctx, &mut app, &mut t, "Show inspector panel");
        assert!(app.process_graph.side_panel_open);

        click_label(&ctx, &mut app, &mut t, "Refresh");
        assert_eq!(app.announcer.last_message(), "Details refreshed.");

        // Opening Settings/Glossary/Shortcuts closes any open graph context menu so first Esc closes the visible modal.
        let focus_id = app.process_graph.model.as_ref().unwrap().focus.id.clone();
        for (open_btn, expected_closed) in [
            ("Open settings", "settings"),
            ("Open glossary", "glossary"),
            ("Open keyboard shortcuts", "shortcuts"),
        ] {
            app.process_graph.canvas.context_menu =
                Some(crate::views::graph_canvas::GraphContextMenu {
                    node_id: focus_id.clone(),
                    x: 80.0,
                    y: 80.0,
                });
            click_label(&ctx, &mut app, &mut t, open_btn);
            assert!(
                app.process_graph.canvas.context_menu.is_none(),
                "opening {expected_closed} must close hidden graph context menu"
            );
            let _ = press_key(
                &ctx,
                &mut app,
                &mut t,
                egui::Key::Escape,
                egui::Modifiers::NONE,
            );
            assert!(
                !app.any_overlay_open(),
                "first Esc must close {expected_closed} directly"
            );
        }

        // Clicking a live Why? button while it holds focus restores focus to that button on Esc.
        let real_trigger_id = app
            .process_graph
            .search_input_id
            .expect("live search input id");
        app.why_return_focus_id = Some(real_trigger_id);
        app.why_target = Some(processlens_core::WhyTarget::from_node(
            &app.process_graph.model.as_ref().unwrap().focus,
        ));
        app.why_focus_init = false;
        let _ = run_frame(&ctx, &mut app, &mut t, Vec::new());
        let _ = press_key(
            &ctx,
            &mut app,
            &mut t,
            egui::Key::Escape,
            egui::Modifiers::NONE,
        );
        assert!(app.why_target.is_none());
        assert_eq!(ctx.memory(|m| m.focused()), Some(real_trigger_id));
        // Blur the restored search input so the stacked test starts cleanly.
        let _ = press_key(
            &ctx,
            &mut app,
            &mut t,
            egui::Key::Escape,
            egui::Modifiers::NONE,
        );
        assert_eq!(
            app.active_view,
            ActiveView::Roadmap,
            "after blur restored search"
        );

        // Stacked Why? over SettingsModal: both Esc AND Close click keep focus inside SettingsModal (never None or outside).
        let sentinel_outside_id = real_trigger_id;
        app.open_settings(&ctx);
        app.why_return_focus_id = Some(sentinel_outside_id);
        app.why_target = Some(processlens_core::WhyTarget::from_node(
            &app.process_graph.model.as_ref().unwrap().focus,
        ));
        app.why_focus_init = false;
        let _ = run_frame(&ctx, &mut app, &mut t, Vec::new());
        let esc2_frame = press_key(
            &ctx,
            &mut app,
            &mut t,
            egui::Key::Escape,
            egui::Modifiers::NONE,
        );
        assert!(app.why_target.is_none());
        assert!(app.settings_tx.is_some());
        let focused_after_esc2 = ctx.memory(|m| m.focused());
        assert!(
            focused_after_esc2.is_some(),
            "focus must return inside SettingsModal after Esc closes stacked Why? (must not be None)"
        );
        assert_ne!(
            focused_after_esc2,
            Some(sentinel_outside_id),
            "focus must not leak outside SettingsModal when Why? closes over SettingsModal"
        );
        let esc2_update = esc2_frame
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit update");
        let close_settings_id = esc2_update
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Close settings"))
            .map(|(id, _)| *id);
        assert_eq!(
            close_settings_id,
            Some(esc2_update.focus),
            "expected focus to land on Close settings inside SettingsModal after Esc 2"
        );

        // Repeat with clicking Why? Close button over SettingsModal.
        app.why_return_focus_id = Some(sentinel_outside_id);
        app.why_target = Some(processlens_core::WhyTarget::from_node(
            &app.process_graph.model.as_ref().unwrap().focus,
        ));
        app.why_focus_init = false;
        let _ = run_frame(&ctx, &mut app, &mut t, Vec::new());
        let click_close_frame = click_label(&ctx, &mut app, &mut t, "Close");
        assert!(app.why_target.is_none());
        assert!(app.settings_tx.is_some());
        assert_ne!(
            ctx.memory(|m| m.focused()),
            Some(sentinel_outside_id),
            "clicking Why? Close over SettingsModal must not restore focus outside SettingsModal"
        );
        assert!(
            ctx.memory(|m| m.focused()).is_some(),
            "clicking Why? Close over SettingsModal must keep focus inside SettingsModal"
        );
        let click_close_update = click_close_frame
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit update");
        assert!(
            click_close_update
                .nodes
                .iter()
                .any(|(id, n)| *id == click_close_update.focus
                    && n.label() == Some("Close settings")),
            "expected focus inside SettingsModal after clicking stacked Why? Close"
        );

        // Close Settings (Esc 3) -> focus search -> Esc 4 (blur) -> Esc 5 (clear highlight) -> Esc 6 (return to Explorer).
        let _ = press_key(
            &ctx,
            &mut app,
            &mut t,
            egui::Key::Escape,
            egui::Modifiers::NONE,
        );
        assert!(app.settings_tx.is_none());
        assert_eq!(app.active_view, ActiveView::Roadmap, "after Esc 3");
        // Test Graph Back button after recentering onto a child node.
        let child_node = app
            .process_graph
            .model
            .as_ref()
            .unwrap()
            .children
            .first()
            .expect("Code.exe has children")
            .clone();
        if let Some(child_key) = child_node.key {
            app.handle_process_graph_action(
                &ctx,
                ProcessGraphAction::Recenter(child_key, child_node.label.clone()),
            );
            for _ in 0..40 {
                let _ = run_frame(&ctx, &mut app, &mut t, Vec::new());
                if app.process_graph.focus_key == Some(child_key)
                    && app
                        .process_graph
                        .model
                        .as_ref()
                        .is_some_and(|m| m.focus.key == Some(child_key))
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(!app.process_graph.back_stack.is_empty());
            click_label(&ctx, &mut app, &mut t, "Back");
            for _ in 0..40 {
                let _ = run_frame(&ctx, &mut app, &mut t, Vec::new());
                if app
                    .process_graph
                    .model
                    .as_ref()
                    .is_some_and(|m| m.focus.id == focus_id)
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(app.process_graph.model.as_ref().unwrap().focus.id, focus_id);
        }
        // Focus Graph search input, then Esc 4: blurs search without clearing text
        let _ = press_key(
            &ctx,
            &mut app,
            &mut t,
            egui::Key::Slash,
            egui::Modifiers::NONE,
        );
        let _ = run_frame(&ctx, &mut app, &mut t, Vec::new());
        assert_eq!(
            ctx.memory(|m| m.focused()),
            app.process_graph.search_input_id
        );
        let _ = press_key(
            &ctx,
            &mut app,
            &mut t,
            egui::Key::Escape,
            egui::Modifiers::NONE,
        );
        assert_ne!(
            ctx.memory(|m| m.focused()),
            app.process_graph.search_input_id
        );
        assert_eq!(app.active_view, ActiveView::Roadmap, "after Esc 4");
        // Ensure highlight exists, Esc 5: clears highlight
        app.process_graph.selected_node_id = Some(focus_id);
        let _ = press_key(
            &ctx,
            &mut app,
            &mut t,
            egui::Key::Escape,
            egui::Modifiers::NONE,
        );
        assert!(
            !app.process_graph.has_highlight(),
            "sel={:?} hov_n={:?} hov_e={:?} menu={:?} overlay={} popup={} focused={:?} search={:?} view={:?}",
            app.process_graph.selected_node_id,
            app.process_graph.canvas.hovered_node_id,
            app.process_graph.canvas.hovered_edge_id,
            app.process_graph.canvas.context_menu,
            app.any_overlay_open(),
            ctx.any_popup_open(),
            ctx.memory(|m| m.focused()),
            app.process_graph.search_input_id,
            app.active_view,
        );
        assert_eq!(app.active_view, ActiveView::Roadmap);
        // Esc 6: returns to Explorer
        let _ = press_key(
            &ctx,
            &mut app,
            &mut t,
            egui::Key::Escape,
            egui::Modifiers::NONE,
        );
        assert_eq!(app.active_view, ActiveView::Explorer);

        // TopBar Graph tab navigates back to Roadmap and Explorer tab navigates back.
        click_prefix(&ctx, &mut app, &mut t, "Graph: ");
        assert_eq!(app.active_view, ActiveView::Roadmap);
        click_label(&ctx, &mut app, &mut t, "Explorer");
        assert_eq!(app.active_view, ActiveView::Explorer);

        // Open Why? via `W` shortcut on Process Graph.
        let _ = press_key(
            &ctx,
            &mut app,
            &mut t,
            egui::Key::Enter,
            egui::Modifiers {
                ctrl: true,
                command: true,
                ..Default::default()
            },
        );
        assert_eq!(app.active_view, ActiveView::Roadmap);
        let _ = press_key(&ctx, &mut app, &mut t, egui::Key::W, egui::Modifiers::NONE);
        assert!(app.why_target.is_some());
        let _ = press_key(
            &ctx,
            &mut app,
            &mut t,
            egui::Key::Escape,
            egui::Modifiers::NONE,
        );
        assert!(app.why_target.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_overlays_and_close_why_clear_stale_why_return_focus_ids() {
        let ctx = egui::Context::default();
        let dir =
            std::env::temp_dir().join(format!("processlens_fixwave_why_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut app = ProcessLensApp::new_with_wake(
            Arc::new(DemoMockInspector::with_now_ms(1_700_000_000_000)),
            false,
            None,
            Instant::now(),
            AppSettings::default(),
            dir.join("settings.json"),
            CliArgs::default(),
            ctx.clone(),
            Arc::new(|| {}),
        );
        let id_a = egui::Id::unique("why_trigger_a");
        let id_b = egui::Id::unique("why_trigger_b");

        app.why_return_focus_id = Some(id_a);
        app.process_graph.last_why_trigger_id = Some(id_b);
        app.open_settings(&ctx);
        assert!(app.why_return_focus_id.is_none());
        assert!(app.process_graph.last_why_trigger_id.is_none());

        app.why_return_focus_id = Some(id_a);
        app.process_graph.last_why_trigger_id = Some(id_b);
        app.open_glossary(&ctx);
        assert!(app.why_return_focus_id.is_none());
        assert!(app.process_graph.last_why_trigger_id.is_none());

        app.why_return_focus_id = Some(id_a);
        app.process_graph.last_why_trigger_id = Some(id_b);
        app.open_shortcuts(&ctx);
        assert!(app.why_return_focus_id.is_none());
        assert!(app.process_graph.last_why_trigger_id.is_none());

        // close_why_modal must unconditionally clear last_why_trigger_id even when why_return_focus_id is Some.
        app.why_return_focus_id = Some(id_a);
        app.process_graph.last_why_trigger_id = Some(id_b);
        app.close_why_modal(&ctx);
        assert!(app.why_return_focus_id.is_none());
        assert!(app.process_graph.last_why_trigger_id.is_none());

        // ExplorerAction::OpenWhy clears stale Process Graph trigger ID.
        app.process_graph.last_why_trigger_id = Some(id_b);
        let target = WhyTarget {
            title: "Test".to_string(),
            subtitle: None,
            exited_at_ms: None,
            state: processlens_core::RelationState::ReportedByWindows,
            inference: None,
            evidence: processlens_core::Evidence {
                source: "test".to_string(),
                observed_at_ms: 1_700_000_000_000,
                note: "test".to_string(),
                limit: "test".to_string(),
                technical_detail: None,
            },
        };
        app.handle_explorer_action(&ctx, ExplorerAction::OpenWhy(target));
        assert!(app.process_graph.last_why_trigger_id.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exit_announcement_deduplicated_when_focus_equals_selected_in_graph_view() {
        let ctx = egui::Context::default();
        let dir =
            std::env::temp_dir().join(format!("processlens_fixwave_dedup_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut app = ProcessLensApp::new_with_wake(
            Arc::new(DemoMockInspector::with_now_ms(1_700_000_000_000)),
            false,
            None,
            Instant::now(),
            AppSettings::default(),
            dir.join("settings.json"),
            CliArgs::default(),
            ctx.clone(),
            Arc::new(|| {}),
        );

        let rec = app
            .selection
            .current_record(&app.records_by_id)
            .expect("selected record")
            .clone();
        app.active_view = ActiveView::Roadmap;
        app.open_roadmap_for(rec.key, rec.name.clone(), false, &ctx);
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1360.0, 880.0));
        for step in 0..40 {
            let mut o = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(step as f64 * 0.05),
                    ..Default::default()
                },
                |ui| app.render_ui(ui),
            );
            o.textures_delta.clear();
            if app.has_roadmap_model() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.has_roadmap_model());
        assert_eq!(app.selection.selected_key, app.process_graph.focus_key);

        let nonce_before = app.announcer.nonce();
        let exit_ts = 1_700_000_050_000;
        let removed_id = rec.key.id();
        app.records_by_id.remove(&removed_id);
        let msg = app
            .selection
            .handle_process_removed(&[removed_id], exit_ts)
            .expect("selection exit message");
        app.announcer.announce(msg);
        app.reconcile_process_graph(&ctx, app.selection.selected_key);
        assert_eq!(
            app.announcer.nonce(),
            nonce_before + 1,
            "focus == selected exit must announce exactly once"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn persist_settings_announces_error_on_save_failure() {
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!(
            "processlens_fixwave_persist_err_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        // Point settings_path directly at an existing directory so atomic write/rename fails.
        let mut app = ProcessLensApp::new_with_wake(
            Arc::new(DemoMockInspector::with_now_ms(1_700_000_000_000)),
            false,
            None,
            Instant::now(),
            AppSettings::default(),
            dir.clone(),
            CliArgs::default(),
            ctx,
            Arc::new(|| {}),
        );
        app.persist_settings();
        assert!(app.settings_save_error.is_some());
        assert!(
            app.announcer
                .last_message()
                .starts_with("Could not save settings:"),
            "expected error announcement, got {:?}",
            app.announcer.last_message()
        );
        // Recovery to a writable path clears the visible save error.
        app.settings_path = dir.join("settings.json");
        app.persist_settings();
        assert!(app.settings_save_error.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extended_churn_keeps_signatures_collapsed_groups_and_history_bounded() {
        let ctx = egui::Context::default();
        let dir =
            std::env::temp_dir().join(format!("processlens_phase1_soak_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut app = ProcessLensApp::new_with_wake(
            Arc::new(DemoMockInspector::with_now_ms(1_700_000_000_000)),
            false,
            None,
            Instant::now(),
            AppSettings::default(),
            dir.join("settings.json"),
            CliArgs {
                mock_mode: true,
                ..CliArgs::default()
            },
            ctx,
            Arc::new(|| {}),
        );

        app.explorer
            .collapsed_groups
            .insert(processlens_core::ORPHAN_GROUP_ID.to_string());
        let pinned_key = ProcessKey {
            pid: 9999,
            creation_time_ms: Some(1_000),
        };
        app.selection.selected_key = Some(pinned_key);
        app.selection.signatures.insert(
            pinned_key,
            crate::views::explorer_details::SignatureState::default(),
        );

        // Simulate 2,000 ephemeral processes churned through signature cache, collapsed groups, and graph history.
        let mut live_keys = std::collections::BTreeSet::new();
        for i in 0_u32..2_000 {
            let k = ProcessKey {
                pid: 20_000 + i,
                creation_time_ms: Some(2_000 + i64::from(i)),
            };
            app.selection
                .signatures
                .insert(k, crate::views::explorer_details::SignatureState::default());
            app.explorer.collapsed_groups.insert(k.id());
            app.process_graph.open(k, format!("proc_{i}.exe"), true);
            app.explorer.collapsed_groups.remove(&k.id());
            if i % 100 == 0 {
                app.selection.retain_keys(&live_keys, &[]);
            }
        }
        live_keys.clear();
        app.selection.retain_keys(&live_keys, &[]);

        assert!(
            app.selection.signatures.len() <= crate::views::explorer_details::MAX_SIGNATURE_STATES
        );
        assert!(app.selection.signatures.contains_key(&pinned_key));
        assert!(
            app.explorer
                .collapsed_groups
                .contains(processlens_core::ORPHAN_GROUP_ID)
        );
        assert_eq!(app.explorer.collapsed_groups.len(), 1);
        assert!(app.process_graph.breadcrumb.len() <= crate::views::process_graph::MAX_HISTORY_LEN);
        assert_eq!(
            app.process_graph.breadcrumb.len(),
            app.process_graph.back_stack.len() + 1
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn graph_preferences_persist_restore_defer_during_drag_and_reset_reversibly() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let dir = std::env::temp_dir().join(format!(
            "processlens_beta3_graph_prefs_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("settings.json");

        let mut app = ProcessLensApp::new_with_wake(
            Arc::new(DemoMockInspector::with_now_ms(1_700_000_000_000)),
            false,
            None,
            Instant::now(),
            AppSettings::default(),
            path.clone(),
            CliArgs {
                mock_mode: true,
                ..CliArgs::default()
            },
            ctx.clone(),
            Arc::new(|| {}),
        );

        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1360.0, 880.0));
        let mut t = 0.0_f64;
        let run = |app: &mut ProcessLensApp, t: &mut f64| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(*t),
                    ..Default::default()
                },
                |ui| app.render_ui(ui),
            );
            out.textures_delta.clear();
            *t += 0.05;
        };

        run(&mut app, &mut t);
        app.active_view = ActiveView::Roadmap;
        app.process_graph.layout_mode = processlens_core::GraphLayoutMode::Crescent;
        app.process_graph.view_mode = processlens_core::GraphViewMode::Outline;
        app.process_graph.canvas.show_minimap = false;
        app.process_graph.side_panel_open = false;
        app.process_graph.inspector.width = 440.0;
        app.process_graph.hint_dismissed = true;
        // Simulate active splitter drag: must NOT persist mid-drag.
        app.process_graph.inspector.resizer_drag_start = Some((900.0, 380.0));
        run(&mut app, &mut t);
        assert!(
            !path.exists(),
            "graph preferences must not write to disk mid-drag"
        );

        // Release drag: persists all graph preferences once.
        app.process_graph.inspector.resizer_drag_start = None;
        run(&mut app, &mut t);
        let saved = crate::persistence::load_from_path(&path);
        assert_eq!(
            saved.graph.layout_mode,
            processlens_core::GraphLayoutMode::Crescent
        );
        assert_eq!(
            saved.graph.view_mode,
            processlens_core::GraphViewMode::Outline
        );
        assert!(!saved.graph.show_minimap);
        assert!(!saved.graph.inspector_open);
        assert_eq!(saved.graph.inspector_width_px, 440);
        assert!(saved.graph.hint_dismissed);

        // A freshly constructed app restores all persisted graph preferences.
        let mut restarted = ProcessLensApp::new_with_wake(
            Arc::new(DemoMockInspector::with_now_ms(1_700_000_000_000)),
            false,
            None,
            Instant::now(),
            saved.clone(),
            path.clone(),
            CliArgs {
                mock_mode: true,
                ..CliArgs::default()
            },
            ctx.clone(),
            Arc::new(|| {}),
        );
        assert_eq!(
            restarted.process_graph.layout_mode,
            processlens_core::GraphLayoutMode::Crescent
        );
        assert_eq!(
            restarted.process_graph.view_mode,
            processlens_core::GraphViewMode::Outline
        );
        assert!(!restarted.process_graph.canvas.show_minimap);
        assert!(!restarted.process_graph.side_panel_open);
        assert!((restarted.process_graph.inspector.width - 440.0).abs() < 0.5);
        assert!(restarted.process_graph.hint_dismissed);

        // Reset defaults -> Cancel preserves graph preferences.
        restarted.open_settings(&ctx);
        restarted.reset_settings_defaults_for_test(&ctx);
        restarted.cancel_settings(&ctx);
        assert_eq!(restarted.settings.graph, saved.graph);
        assert_eq!(restarted.process_graph.current_preferences(), saved.graph);

        // Reset defaults -> Save restores default graph preferences both in-memory and on disk.
        restarted.open_settings(&ctx);
        restarted.reset_settings_defaults_for_test(&ctx);
        assert!(restarted.save_settings(&ctx).is_ok());
        assert_eq!(
            restarted.process_graph.current_preferences(),
            processlens_core::GraphPreferences::default()
        );
        assert_eq!(
            crate::persistence::load_from_path(&path).graph,
            processlens_core::GraphPreferences::default()
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn high_dpi_scaled_viewports_render_explorer_graph_and_modals_without_overflow() {
        let cases = [
            ("125%", 1536.0_f32, 888.0_f32, 1.25_f32),
            ("150%", 1280.0_f32, 688.0_f32, 1.5_f32),
            ("200%", 960.0_f32, 520.0_f32, 2.0_f32),
        ];

        for (label, width, height, scale) in cases {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            ctx.set_pixels_per_point(scale);
            let dir = std::env::temp_dir().join(format!(
                "processlens_high_dpi_{}_{}",
                std::process::id(),
                label.trim_end_matches('%')
            ));
            let _ = std::fs::remove_dir_all(&dir);

            let mut app = ProcessLensApp::new_with_wake(
                Arc::new(DemoMockInspector::with_now_ms(1_700_000_000_000)),
                false,
                None,
                Instant::now(),
                AppSettings::default(),
                dir.join("settings.json"),
                CliArgs {
                    mock_mode: true,
                    ..CliArgs::default()
                },
                ctx.clone(),
                Arc::new(|| {}),
            );

            let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(width, height));
            let mut t = 0.0_f64;
            let mut run_frame = |app: &mut ProcessLensApp, phase: &str| {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        time: Some(t),
                        ..Default::default()
                    },
                    |ui| app.render_ui(ui),
                );
                out.textures_delta.clear();
                t += 0.05;

                for s in &out.shapes {
                    if let egui::Shape::Text(text) = &s.shape
                        && !text.galley.job.text.is_empty()
                    {
                        let raw = text.visual_bounding_rect();
                        assert!(
                            raw.left().is_finite()
                                && raw.top().is_finite()
                                && raw.right().is_finite()
                                && raw.bottom().is_finite(),
                            "[{label} {phase}] non-finite text rect for '{}': {raw:?}",
                            text.galley.job.text
                        );
                        let visible = raw.intersect(s.clip_rect);
                        if visible.is_positive() {
                            assert!(
                                visible.left() >= -1.0
                                    && visible.top() >= -1.0
                                    && visible.right() <= width + 1.0
                                    && visible.bottom() <= height + 1.0,
                                "[{label} {phase}] visible text '{}' rect {visible:?} escaped {width}x{height}",
                                text.galley.job.text
                            );
                        }
                    }
                }
                out
            };

            // 1. Explorer view
            let _ = run_frame(&mut app, "explorer-warm");
            let explorer_out = run_frame(&mut app, "explorer");
            assert!(
                explorer_out.shapes.iter().any(|s| matches!(
                    &s.shape,
                    egui::Shape::Text(txt) if !txt.galley.job.text.is_empty()
                )),
                "[{label}] Explorer produced no rendered text"
            );

            // 2. Process Graph view with Inspector open
            app.active_view = ActiveView::Roadmap;
            app.process_graph.side_panel_open = true;
            let _ = run_frame(&mut app, "graph-warm");
            let graph_out = run_frame(&mut app, "graph");
            assert!(
                graph_out.shapes.iter().any(|s| matches!(
                    &s.shape,
                    egui::Shape::Text(txt) if !txt.galley.job.text.is_empty()
                )),
                "[{label}] Process Graph produced no rendered text"
            );

            // 3. Settings modal (Save button must be visible and unclipped within viewport)
            app.open_settings(&ctx);
            let _ = run_frame(&mut app, "settings-warm");
            let settings_out = run_frame(&mut app, "settings");
            let save_rect = settings_out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(txt) if txt.galley.job.text == "Save" => {
                        Some(txt.visual_bounding_rect().intersect(s.clip_rect))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("[{label}] Settings Save button missing"));
            assert!(
                save_rect.is_positive()
                    && save_rect.left() >= -1.0
                    && save_rect.top() >= -1.0
                    && save_rect.right() <= width + 1.0
                    && save_rect.bottom() <= height + 1.0,
                "[{label}] Settings Save rect {save_rect:?} escaped {width}x{height}"
            );
            app.cancel_settings(&ctx);

            // 4. Shortcuts modal (Done button must be visible and unclipped within viewport)
            app.open_shortcuts(&ctx);
            let _ = run_frame(&mut app, "shortcuts-warm");
            let shortcuts_out = run_frame(&mut app, "shortcuts");
            let done_rect = shortcuts_out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(txt) if txt.galley.job.text == "Done" => {
                        Some(txt.visual_bounding_rect().intersect(s.clip_rect))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("[{label}] Shortcuts Done button missing"));
            assert!(
                done_rect.is_positive()
                    && done_rect.left() >= -1.0
                    && done_rect.top() >= -1.0
                    && done_rect.right() <= width + 1.0
                    && done_rect.bottom() <= height + 1.0,
                "[{label}] Shortcuts Done rect {done_rect:?} escaped {width}x{height}"
            );

            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn bench_exit_after_triggers_in_logic_only_pass_when_minimized_or_paused() {
        let ctx = egui::Context::default();
        let delays = Arc::new(std::sync::Mutex::new(Vec::<Duration>::new()));
        let delays_cb = Arc::clone(&delays);
        ctx.set_repaint_observer(move |info| {
            delays_cb
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(info.delay);
        });

        let dir = std::env::temp_dir().join(format!(
            "processlens_bench_exit_logic_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);

        let settings = AppSettings {
            start_paused: true,
            ..AppSettings::default()
        };
        let mut app = ProcessLensApp::new_with_wake(
            Arc::new(DemoMockInspector::with_now_ms(1_700_000_000_000)),
            false,
            None,
            Instant::now(),
            settings,
            dir.join("settings.json"),
            CliArgs {
                mock_mode: true,
                diagnostics: true,
                bench_exit_after: Some(Duration::from_secs(5)),
                ..CliArgs::default()
            },
            ctx.clone(),
            Arc::new(|| {}),
        );

        // Before deadline: logic-only pass schedules a delayed repaint and does not close.
        delays.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let before = ctx.run_logic(&egui::RawInput::default(), |ctx| {
            app.tick_bench_exit(ctx);
        });
        assert!(
            before
                .viewport_commands
                .get(&egui::ViewportId::ROOT)
                .is_none_or(|cmds| !cmds.contains(&egui::ViewportCommand::Close)),
            "must not emit Close before bench deadline"
        );
        assert!(!app.exit_diagnostics_printed);
        assert!(
            delays
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .any(|d| *d > Duration::ZERO),
            "expected a delayed repaint before bench deadline"
        );

        // After deadline: logic-only pass emits Close, marks exit diagnostics printed,
        // and requests an immediate repaint so minimized/paused windows wake to consume Close.
        app.started_at = Instant::now() - Duration::from_secs(6);
        delays.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let after = ctx.run_logic(&egui::RawInput::default(), |ctx| {
            app.tick_bench_exit(ctx);
        });
        assert!(
            after
                .viewport_commands
                .get(&egui::ViewportId::ROOT)
                .is_some_and(|cmds| cmds.contains(&egui::ViewportCommand::Close)),
            "expected Close command in logic-only pass after deadline"
        );
        assert!(app.exit_diagnostics_printed);
        assert!(
            delays
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .any(|d| d.is_zero()),
            "expected immediate repaint after emitting Close so paused/minimized windows wake"
        );

        // Repeating logic-only pass stays idempotent.
        let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
            app.tick_bench_exit(ctx);
        });
        assert!(app.exit_diagnostics_printed);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn compare_end_to_end_capture_rename_swap_immutability_capacity_and_open_graph() {
        use processlens_core::{
            AccessStatus, Capabilities, EndpointList, Field, ModuleList, QuickDetail, ServiceList,
            SignatureInfo, UnavailableReason,
        };
        use std::sync::Mutex;

        struct MutableInspector {
            rows: Arc<Mutex<Vec<ProcessRecord>>>,
        }

        impl SystemInspector for MutableInspector {
            fn capabilities(&self) -> Capabilities {
                Capabilities::default()
            }
            fn sample_processes(&self) -> Result<Vec<ProcessRecord>, String> {
                Ok(self.rows.lock().unwrap_or_else(|e| e.into_inner()).clone())
            }
            fn quick_detail(&self, key: &ProcessKey) -> QuickDetail {
                QuickDetail {
                    key: *key,
                    observed_at_ms: 1_000,
                    image_path: Field::Unavailable(UnavailableReason::AccessDenied),
                    command_line: Field::Unavailable(UnavailableReason::AccessDenied),
                    user: Field::Unavailable(UnavailableReason::AccessDenied),
                    session_id: Field::Unavailable(UnavailableReason::AccessDenied),
                    elevation: Field::Available(processlens_core::ElevationLevel::Standard),
                    parent_link: None,
                    signature: Some(Field::Unavailable(UnavailableReason::ChainNotCached)),
                    file_metadata: Field::Unavailable(UnavailableReason::AccessDenied),
                    working_set_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
                    private_working_set_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
                    commit_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
                }
            }
            fn modules(&self, _key: &ProcessKey, _refresh: bool) -> Field<ModuleList> {
                Field::Unavailable(UnavailableReason::AccessDenied)
            }
            fn network_endpoints(&self, _key: &ProcessKey, _refresh: bool) -> Field<EndpointList> {
                Field::Unavailable(UnavailableReason::AccessDenied)
            }
            fn services(&self, _key: &ProcessKey, _refresh: bool) -> Field<ServiceList> {
                Field::Unavailable(UnavailableReason::AccessDenied)
            }
            fn verify_signature(&self, _key: &ProcessKey) -> Field<SignatureInfo> {
                Field::Unavailable(UnavailableReason::ChainNotCached)
            }
        }

        let make = |pid: u32, start_ms: i64, name: &str, cpu: f32, pws_mb: u64| ProcessRecord {
            key: ProcessKey {
                pid,
                creation_time_ms: Some(start_ms),
            },
            ppid: 4,
            name: name.to_string(),
            image_path: Field::Available(format!(r"C:\Apps\{name}")),
            private_working_set_bytes: Field::Available(pws_mb * 1_048_576),
            working_set_bytes: Field::Available((pws_mb + 10) * 1_048_576),
            cpu_percent: Field::Available(cpu),
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 4,
        };

        let shared_rows = Arc::new(Mutex::new(vec![
            make(100, 1_000, "alpha.exe", 1.0, 50),
            make(200, 1_000, "beta.exe", 0.5, 20),
        ]));
        let inspector = Arc::new(MutableInspector {
            rows: Arc::clone(&shared_rows),
        });
        let ctx = egui::Context::default();
        let dir =
            std::env::temp_dir().join(format!("processlens_compare_e2e_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let settings = AppSettings {
            start_paused: true,
            ..AppSettings::default()
        };
        let mut app = ProcessLensApp::new_with_wake(
            inspector,
            false,
            None,
            Instant::now(),
            settings,
            dir.join("settings.json"),
            CliArgs::default(),
            ctx.clone(),
            Arc::new(|| {}),
        );

        // 1. Launch baseline auto-captured on startup.
        assert_eq!(app.snapshot_store.len(), 1);
        let launch_id = app.compare.baseline_id.expect("launch baseline id");
        assert_eq!(app.snapshot_store.get(launch_id).unwrap().label, "Launch");
        assert_eq!(app.compare.target, Some(CompareTarget::Live));
        let original_alpha_pws = app.snapshot_store.get(launch_id).unwrap().records[0]
            .private_working_set_bytes
            .clone();

        // 2. Mutate live rows (alpha shrinks, beta exits, gamma starts) and refresh.
        *shared_rows.lock().unwrap_or_else(|e| e.into_inner()) = vec![
            make(100, 1_000, "alpha.exe", 4.0, 30),
            make(300, 2_000, "gamma.exe", 2.0, 40),
        ];
        let prev_ticks = app.backend.diagnostics().tick_count.load(Ordering::Acquire);
        app.backend.trigger_manual_sample();
        let deadline = Instant::now() + Duration::from_secs(2);
        while app.backend.diagnostics().tick_count.load(Ordering::Acquire) <= prev_ticks {
            assert!(Instant::now() < deadline, "manual sample timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
        app.consume_pending_snapshot(&ctx);

        // Launch snapshot MUST remain immutable!
        let frozen_launch = app.snapshot_store.get(launch_id).unwrap();
        assert_eq!(frozen_launch.record_count(), 2);
        assert_eq!(
            frozen_launch.records[0].private_working_set_bytes,
            original_alpha_pws
        );
        let cmp_live = crate::views::compare::build_active_comparison(
            &app.snapshot_store,
            &app.compare,
            &app.records_by_id,
            2_000,
            false,
        )
        .expect("compare vs live");
        assert_eq!(cmp_live.summary.added_count, 1);
        assert_eq!(cmp_live.summary.removed_count, 1);
        assert_eq!(cmp_live.summary.metrics_changed_count, 1);
        assert_eq!(cmp_live.summary.private_ws.net_delta_bytes, -20 * 1_048_576);

        // 3. Capture Snapshot #1 -> target switches to Snapshot #1.
        app.handle_compare_action(&ctx, CompareAction::CaptureSnapshot);
        assert_eq!(app.snapshot_store.len(), 2);
        let Some(CompareTarget::Snapshot(snap1_id)) = app.compare.target else {
            panic!("expected target switched to Snapshot #1");
        };
        assert_eq!(
            app.snapshot_store.get(snap1_id).unwrap().label,
            "Snapshot #1"
        );

        // 4. Rename: reject empty label, then rename Launch -> "Before Build".
        app.handle_compare_action(&ctx, CompareAction::RenameSnapshot(launch_id, "   ".into()));
        assert!(app.compare.last_error.is_some());
        assert_eq!(app.snapshot_store.get(launch_id).unwrap().label, "Launch");

        app.handle_compare_action(
            &ctx,
            CompareAction::RenameSnapshot(launch_id, "  Before Build  ".into()),
        );
        assert!(app.compare.last_error.is_none());
        assert_eq!(
            app.snapshot_store.get(launch_id).unwrap().label,
            "Before Build"
        );

        // 5. Swap A <-> B.
        app.compare.swap_ab();
        assert_eq!(app.compare.baseline_id, Some(snap1_id));
        assert_eq!(app.compare.target, Some(CompareTarget::Snapshot(launch_id)));

        // 6. Capacity pinning error surfaces cleanly without mutating pinned snapshots.
        let big = (0..1_800)
            .map(|i| make(5_000 + i, 3_000, "big.exe", 0.1, 1))
            .collect::<Vec<_>>();
        let err = app
            .snapshot_store
            .capture(
                "Big1".into(),
                3_000,
                SnapshotSource::Live,
                big.clone(),
                Some(snap1_id),
                Some(launch_id),
            )
            .expect("big1 fits");
        assert_eq!(err.1.len(), 0);
        // Second 1,800-row snapshot fits (total = 3,604), third fails unless unpinned.
        let _ = app
            .snapshot_store
            .capture(
                "Big2".into(),
                4_000,
                SnapshotSource::Live,
                big.clone(),
                Some(snap1_id),
                Some(launch_id),
            )
            .expect("big2 fits");
        // Verify pinned snapshots survived eviction when Big3 hits cap.
        let big3_err = app.snapshot_store.capture(
            "Big3".into(),
            5_000,
            SnapshotSource::Live,
            vec![make(9_999, 5_000, "tiny.exe", 0.1, 1); 1_000],
            Some(err.0),
            Some(launch_id),
        );
        assert!(big3_err.is_ok(), "evicts unpinned Big2 and snap1");
        assert!(app.snapshot_store.get(launch_id).is_some());
        assert!(app.snapshot_store.get(err.0).is_some());

        // 7. Delete snapshot clears state and recovers valid selection.
        app.handle_compare_action(&ctx, CompareAction::DeleteSnapshot(err.0));
        assert!(app.snapshot_store.get(err.0).is_none());

        // 8. Compare -> Open Process Graph switches view and focuses selected process.
        let gamma = make(300, 2_000, "gamma.exe", 2.0, 40);
        let gamma_key = gamma.key;
        app.handle_compare_action(&ctx, CompareAction::OpenRoadmap(gamma));
        assert_eq!(app.active_view, ActiveView::Roadmap);
        assert_eq!(app.process_graph.focus_key, Some(gamma_key));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_end_to_end_paused_feed_paused_monitoring_clear_open_graph_and_inspect_exited() {
        use std::sync::Mutex;

        use processlens_core::{
            AccessStatus, EndpointList, Field, ModuleList, QuickDetail, ServiceList, SignatureInfo,
            UnavailableReason,
        };

        struct MutableInspector {
            rows: Arc<Mutex<Vec<ProcessRecord>>>,
        }
        impl SystemInspector for MutableInspector {
            fn capabilities(&self) -> processlens_core::Capabilities {
                processlens_core::Capabilities::default()
            }
            fn sample_processes(&self) -> Result<Vec<ProcessRecord>, String> {
                Ok(self.rows.lock().unwrap_or_else(|e| e.into_inner()).clone())
            }
            fn quick_detail(&self, key: &ProcessKey) -> QuickDetail {
                QuickDetail {
                    key: *key,
                    observed_at_ms: 1_000,
                    image_path: Field::Unavailable(UnavailableReason::AccessDenied),
                    command_line: Field::Unavailable(UnavailableReason::AccessDenied),
                    user: Field::Unavailable(UnavailableReason::AccessDenied),
                    session_id: Field::Unavailable(UnavailableReason::AccessDenied),
                    elevation: Field::Available(processlens_core::ElevationLevel::Standard),
                    parent_link: None,
                    signature: Some(Field::Unavailable(UnavailableReason::ChainNotCached)),
                    file_metadata: Field::Unavailable(UnavailableReason::AccessDenied),
                    working_set_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
                    private_working_set_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
                    commit_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
                }
            }
            fn modules(&self, _key: &ProcessKey, _refresh: bool) -> Field<ModuleList> {
                Field::Unavailable(UnavailableReason::AccessDenied)
            }
            fn network_endpoints(&self, _key: &ProcessKey, _refresh: bool) -> Field<EndpointList> {
                Field::Unavailable(UnavailableReason::AccessDenied)
            }
            fn services(&self, _key: &ProcessKey, _refresh: bool) -> Field<ServiceList> {
                Field::Unavailable(UnavailableReason::AccessDenied)
            }
            fn verify_signature(&self, _key: &ProcessKey) -> Field<SignatureInfo> {
                Field::Unavailable(UnavailableReason::ChainNotCached)
            }
        }

        let make = |pid: u32, start_ms: i64, ppid: u32, name: &str, pws_mb: u64| ProcessRecord {
            key: ProcessKey {
                pid,
                creation_time_ms: Some(start_ms),
            },
            ppid,
            name: name.to_string(),
            image_path: Field::Available(format!(r"C:\Apps\{name}")),
            private_working_set_bytes: Field::Available(pws_mb * 1_048_576),
            working_set_bytes: Field::Available((pws_mb + 12) * 1_048_576),
            cpu_percent: Field::Available(1.5),
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 5,
        };

        let shared_rows = Arc::new(Mutex::new(vec![
            make(100, 1_000, 4, "alpha.exe", 50),
            make(200, 1_000, 4, "beta.exe", 25),
        ]));
        let inspector = Arc::new(MutableInspector {
            rows: Arc::clone(&shared_rows),
        });
        let ctx = egui::Context::default();
        let dir =
            std::env::temp_dir().join(format!("processlens_history_e2e_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let settings = AppSettings {
            start_paused: true,
            ..AppSettings::default()
        };
        let mut app = ProcessLensApp::new_with_wake(
            inspector,
            false,
            None,
            Instant::now(),
            settings,
            dir.join("settings.json"),
            CliArgs::default(),
            ctx.clone(),
            Arc::new(|| {}),
        );

        let wait_manual_tick = |app: &mut ProcessLensApp| {
            let prev_ticks = app.backend.diagnostics().tick_count.load(Ordering::Acquire);
            app.backend.trigger_manual_sample();
            let deadline = Instant::now() + Duration::from_secs(2);
            while app.backend.diagnostics().tick_count.load(Ordering::Acquire) <= prev_ticks {
                assert!(Instant::now() < deadline, "manual sample timed out");
                std::thread::sleep(Duration::from_millis(5));
            }
            app.consume_pending_snapshot(&ctx);
        };

        // 1. Startup baseline produces ZERO history events.
        assert!(app.history_log.is_baseline_initialized());
        assert!(app.history_log.is_empty());

        // 2. Monitoring paused while idle records ZERO events.
        assert!(app.paused);
        std::thread::sleep(Duration::from_millis(30));
        app.consume_pending_snapshot(&ctx);
        assert!(app.history_log.is_empty());

        // 3. Manual refresh records appeared, exited (with preserved PWS/WS), and topology change.
        *shared_rows.lock().unwrap_or_else(|e| e.into_inner()) = vec![
            make(100, 1_000, 40, "alpha.exe", 50),
            make(300, 2_000, 100, "gamma.exe", 33),
        ];
        wait_manual_tick(&mut app);
        assert_eq!(app.history_log.len(), 3);
        let beta_exit = app
            .history_log
            .events()
            .iter()
            .find(|e| e.name == "beta.exe" && e.flags.exited)
            .cloned()
            .expect("beta exit recorded with last-observed metrics");
        assert_eq!(
            beta_exit.last_record.private_working_set_bytes,
            Field::Available(25 * 1_048_576)
        );
        assert_eq!(
            beta_exit.last_record.working_set_bytes,
            Field::Available(37 * 1_048_576)
        );

        // 4. Pause DISPLAYED feed while background recording stays active!
        app.history.pause_feed(&app.history_log);
        assert!(app.history.feed_paused);
        assert_eq!(app.history.frozen_events.as_ref().unwrap().len(), 3);

        *shared_rows.lock().unwrap_or_else(|e| e.into_inner()) = vec![
            make(100, 1_000, 40, "alpha.exe", 50),
            make(300, 2_000, 100, "gamma.exe", 33),
            make(400, 3_000, 100, "delta.exe", 12),
        ];
        wait_manual_tick(&mut app);

        assert_eq!(
            app.history_log.len(),
            4,
            "background log must keep recording"
        );
        assert_eq!(app.history_log.total_recorded(), 4);
        assert_eq!(
            app.history.frozen_events.as_ref().unwrap().len(),
            3,
            "frozen displayed feed must stay unchanged"
        );
        assert_eq!(app.history.pending_while_paused(&app.history_log), 1);

        // Resuming feed exposes all recorded events.
        app.history.resume_feed();
        assert!(!app.history.feed_paused);
        assert!(app.history.frozen_events.is_none());
        assert_eq!(app.history_log.len(), 4);

        // 5. InspectExited switches to Explorer and pins exited process cleanly without live loading.
        app.active_view = ActiveView::History;
        app.handle_history_action(
            &ctx,
            HistoryAction::InspectExited(beta_exit.last_record.clone(), beta_exit.observed_at_ms),
        );
        assert_eq!(app.active_view, ActiveView::Explorer);
        assert_eq!(app.selection.selected_key, Some(beta_exit.key));
        assert_eq!(app.selection.exited_at_ms, Some(beta_exit.observed_at_ms));
        assert_eq!(app.selection.pinned_record, Some(beta_exit.last_record));
        assert!(!app.selection.detail_loading);

        // 6. OpenRoadmap for live process focuses Process Graph on it.
        let gamma = make(300, 2_000, 100, "gamma.exe", 33);
        let gamma_key = gamma.key;
        app.handle_history_action(&ctx, HistoryAction::OpenRoadmap(gamma));
        assert_eq!(app.active_view, ActiveView::Roadmap);
        assert_eq!(app.process_graph.focus_key, Some(gamma_key));

        // 7. ClearHistory clears buffered events without re-flooding live processes on next tick.
        app.handle_history_action(&ctx, HistoryAction::ClearHistory);
        assert!(app.history_log.is_empty());
        assert_eq!(app.history_log.total_recorded(), 0);
        wait_manual_tick(&mut app);
        assert!(
            app.history_log.is_empty(),
            "unchanged tick after clear must not re-flood live processes"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sparklines_end_to_end_paused_monitoring_interval_change_and_exited_retention() {
        use std::sync::Mutex;

        use processlens_core::{
            AccessStatus, EndpointList, Field, ModuleList, QuickDetail, ServiceList, SignatureInfo,
            UnavailableReason,
        };

        struct MutableInspector {
            rows: Arc<Mutex<Vec<ProcessRecord>>>,
            sample_calls: Arc<AtomicU64>,
        }
        impl SystemInspector for MutableInspector {
            fn capabilities(&self) -> processlens_core::Capabilities {
                processlens_core::Capabilities::default()
            }
            fn sample_processes(&self) -> Result<Vec<ProcessRecord>, String> {
                self.sample_calls.fetch_add(1, Ordering::AcqRel);
                Ok(self.rows.lock().unwrap_or_else(|e| e.into_inner()).clone())
            }
            fn quick_detail(&self, key: &ProcessKey) -> QuickDetail {
                QuickDetail {
                    key: *key,
                    observed_at_ms: 1_000,
                    image_path: Field::Unavailable(UnavailableReason::AccessDenied),
                    command_line: Field::Unavailable(UnavailableReason::AccessDenied),
                    user: Field::Unavailable(UnavailableReason::AccessDenied),
                    session_id: Field::Unavailable(UnavailableReason::AccessDenied),
                    elevation: Field::Available(processlens_core::ElevationLevel::Standard),
                    parent_link: None,
                    signature: Some(Field::Unavailable(UnavailableReason::ChainNotCached)),
                    file_metadata: Field::Unavailable(UnavailableReason::AccessDenied),
                    working_set_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
                    private_working_set_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
                    commit_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
                }
            }
            fn modules(&self, _key: &ProcessKey, _refresh: bool) -> Field<ModuleList> {
                Field::Unavailable(UnavailableReason::AccessDenied)
            }
            fn network_endpoints(&self, _key: &ProcessKey, _refresh: bool) -> Field<EndpointList> {
                Field::Unavailable(UnavailableReason::AccessDenied)
            }
            fn services(&self, _key: &ProcessKey, _refresh: bool) -> Field<ServiceList> {
                Field::Unavailable(UnavailableReason::AccessDenied)
            }
            fn verify_signature(&self, _key: &ProcessKey) -> Field<SignatureInfo> {
                Field::Unavailable(UnavailableReason::ChainNotCached)
            }
        }

        let make = |pid: u32, start_ms: i64, name: &str, cpu: f32, pws_mb: u64| ProcessRecord {
            key: ProcessKey {
                pid,
                creation_time_ms: Some(start_ms),
            },
            ppid: 4,
            name: name.to_string(),
            image_path: Field::Available(format!(r"C:\Apps\{name}")),
            private_working_set_bytes: Field::Available(pws_mb * 1_048_576),
            working_set_bytes: Field::Available((pws_mb + 12) * 1_048_576),
            cpu_percent: Field::Available(cpu),
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 5,
        };

        let alpha = make(100, 1_000, "alpha.exe", 2.0, 40);
        let alpha_id = alpha.key.id();
        let beta = make(200, 1_000, "beta.exe", 1.0, 25);
        let shared_rows = Arc::new(Mutex::new(vec![alpha.clone(), beta.clone()]));
        let sample_calls = Arc::new(AtomicU64::new(0));
        let inspector = Arc::new(MutableInspector {
            rows: Arc::clone(&shared_rows),
            sample_calls: Arc::clone(&sample_calls),
        });

        let repaints = Arc::new(AtomicU64::new(0));
        let repaints_wake = Arc::clone(&repaints);
        let ctx = egui::Context::default();
        let dir =
            std::env::temp_dir().join(format!("processlens_sparkline_e2e_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let settings = AppSettings {
            start_paused: true,
            ..AppSettings::default()
        };
        let mut app = ProcessLensApp::new_with_wake(
            inspector,
            false,
            None,
            Instant::now(),
            settings,
            dir.join("settings.json"),
            CliArgs::default(),
            ctx.clone(),
            Arc::new(move || {
                repaints_wake.fetch_add(1, Ordering::AcqRel);
            }),
        );

        let wait_manual_tick = |app: &mut ProcessLensApp| {
            let prev_ticks = app.backend.diagnostics().tick_count.load(Ordering::Acquire);
            app.backend.trigger_manual_sample();
            let deadline = Instant::now() + Duration::from_secs(2);
            while app.backend.diagnostics().tick_count.load(Ordering::Acquire) <= prev_ticks {
                assert!(Instant::now() < deadline, "manual sample timed out");
                std::thread::sleep(Duration::from_millis(5));
            }
            app.consume_pending_snapshot(&ctx);
        };

        // 1. Baseline snapshot records sample #1 -> still Collecting…
        assert_eq!(app.metric_series.live_len(), 2);
        assert!(app.metric_series.get(&alpha_id).unwrap().is_collecting());
        assert_eq!(app.metric_series.get(&alpha_id).unwrap().sample_count(), 1);

        // 2. While paused idle (after the initial async detail lookup settles), zero extra
        //    samples and zero extra wake repaints fire.
        let settle_deadline = Instant::now() + Duration::from_secs(1);
        while app.selection.detail_loading && Instant::now() < settle_deadline {
            app.consume_worker_responses(&ctx);
            std::thread::sleep(Duration::from_millis(5));
        }
        let calls_before = sample_calls.load(Ordering::Acquire);
        let wakes_before = repaints.load(Ordering::Acquire);
        std::thread::sleep(Duration::from_millis(40));
        app.consume_pending_snapshot(&ctx);
        assert_eq!(sample_calls.load(Ordering::Acquire), calls_before);
        assert_eq!(repaints.load(Ordering::Acquire), wakes_before);
        assert_eq!(app.metric_series.get(&alpha_id).unwrap().sample_count(), 1);

        // 3. Manual refresh with UNCHANGED metrics records sample #2 -> no longer Collecting…
        wait_manual_tick(&mut app);
        let s2 = app.metric_series.get(&alpha_id).unwrap();
        assert_eq!(s2.sample_count(), 2);
        assert!(!s2.is_collecting());

        // 4. Select alpha, resume monitoring at 2_000ms, then change interval to 5_000ms:
        //    existing samples stay intact and changing between active intervals forces no extra sample.
        app.select_record(alpha.clone());
        app.handle_explorer_action(&ctx, ExplorerAction::SetInterval(Some(2_000)));
        wait_manual_tick(&mut app);
        let samples_before_change = app.metric_series.get(&alpha_id).unwrap().sample_count();
        let calls_before_change = sample_calls.load(Ordering::Acquire);
        app.handle_explorer_action(&ctx, ExplorerAction::SetInterval(Some(5_000)));
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(
            sample_calls.load(Ordering::Acquire),
            calls_before_change,
            "switching active intervals must not force an extra sample"
        );
        assert_eq!(
            app.metric_series.get(&alpha_id).unwrap().sample_count(),
            samples_before_change
        );

        // 5. Remove selected alpha -> series moves to exited and remains protected & retained.
        *shared_rows.lock().unwrap_or_else(|e| e.into_inner()) = vec![beta];
        wait_manual_tick(&mut app);
        let exited = app
            .metric_series
            .get_exited(&alpha_id)
            .expect("selected exited process series must be retained");
        assert!(exited.exited_at_ms.is_some());
        assert_eq!(exited.sample_count(), samples_before_change);
        assert!(app.metric_series.get(&alpha_id).is_some());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tree_totals_computed_on_projection_not_repeated_during_render() {
        use processlens_core::{
            AccessStatus, EndpointList, Field, ModuleList, QuickDetail, ServiceList, SignatureInfo,
            UnavailableReason,
        };

        struct TreeInspector {
            rows: Vec<ProcessRecord>,
        }
        impl SystemInspector for TreeInspector {
            fn capabilities(&self) -> processlens_core::Capabilities {
                processlens_core::Capabilities::default()
            }
            fn sample_processes(&self) -> Result<Vec<ProcessRecord>, String> {
                Ok(self.rows.clone())
            }
            fn quick_detail(&self, key: &ProcessKey) -> QuickDetail {
                QuickDetail {
                    key: *key,
                    observed_at_ms: 1_000,
                    image_path: Field::Unavailable(UnavailableReason::AccessDenied),
                    command_line: Field::Unavailable(UnavailableReason::AccessDenied),
                    user: Field::Unavailable(UnavailableReason::AccessDenied),
                    session_id: Field::Unavailable(UnavailableReason::AccessDenied),
                    elevation: Field::Available(processlens_core::ElevationLevel::Standard),
                    parent_link: None,
                    signature: Some(Field::Unavailable(UnavailableReason::ChainNotCached)),
                    file_metadata: Field::Unavailable(UnavailableReason::AccessDenied),
                    working_set_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
                    private_working_set_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
                    commit_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
                }
            }
            fn modules(&self, _key: &ProcessKey, _refresh: bool) -> Field<ModuleList> {
                Field::Unavailable(UnavailableReason::AccessDenied)
            }
            fn network_endpoints(&self, _key: &ProcessKey, _refresh: bool) -> Field<EndpointList> {
                Field::Unavailable(UnavailableReason::AccessDenied)
            }
            fn services(&self, _key: &ProcessKey, _refresh: bool) -> Field<ServiceList> {
                Field::Unavailable(UnavailableReason::AccessDenied)
            }
            fn verify_signature(&self, _key: &ProcessKey) -> Field<SignatureInfo> {
                Field::Unavailable(UnavailableReason::ChainNotCached)
            }
        }

        let make =
            |pid: u32, ppid: u32, start_ms: i64, name: &str, cpu: f32, pws_mb: u64| ProcessRecord {
                key: ProcessKey {
                    pid,
                    creation_time_ms: Some(start_ms),
                },
                ppid,
                name: name.to_string(),
                image_path: Field::Available(format!(r"C:\Apps\{name}")),
                private_working_set_bytes: Field::Available(pws_mb * 1_048_576),
                working_set_bytes: Field::Available((pws_mb + 10) * 1_048_576),
                cpu_percent: Field::Available(cpu),
                access: AccessStatus::Accessible,
                identity_verified: true,
                thread_count: 4,
            };

        let inspector = Arc::new(TreeInspector {
            rows: vec![
                make(100, 0, 1_000, "alpha_root.exe", 1.0, 20),
                make(101, 100, 2_000, "alpha_child.exe", 2.5, 35),
                make(102, 100, 2_000, "beta_child.exe", 3.0, 45),
            ],
        });
        let ctx = egui::Context::default();
        let dir =
            std::env::temp_dir().join(format!("processlens_treetotals_e2e_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let settings = AppSettings {
            start_paused: true,
            ..AppSettings::default()
        };
        let mut app = ProcessLensApp::new_with_wake(
            inspector,
            false,
            None,
            Instant::now(),
            settings,
            dir.join("settings.json"),
            CliArgs::default(),
            ctx.clone(),
            Arc::new(|| {}),
        );

        // 1. Flat mode leaves cached rollups empty.
        assert!(!app.explorer.tree_mode);
        assert!(app.tree_rollups.is_empty());

        // 2. Enabling Tree mode computes rollups once on projection.
        app.explorer.tree_mode = true;
        app.needs_projection = true;
        app.reproject_rows();
        assert!(!app.needs_projection);
        assert!(!app.tree_rollups.is_empty());
        let root_r = app.tree_rollups.get("100:1000").expect("root rollup");
        assert_eq!(root_r.member_count, 3);
        assert!((root_r.cpu_sum - 6.5).abs() < 1e-6);
        assert_eq!(root_r.private_ws_sum_bytes, 100 * 1_048_576);
        assert_eq!(root_r.working_set_sum_bytes, 130 * 1_048_576);

        // 3. Repeated render frames reuse cached rollups without triggering reprojection.
        for _ in 0..3 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::Vec2::new(1360.0, 880.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    app.render_ui(ui);
                },
            );
            out.textures_delta.clear();
            assert!(!app.needs_projection);
        }

        // 4. Search filter marks visible-family subtotal on reprojection.
        app.explorer.search_query = "alpha".to_string();
        app.reproject_rows();
        assert!(app.tree_rollups.is_filtered_subtotal);
        assert_eq!(app.tree_rollups.get("100:1000").unwrap().member_count, 2);

        // 5. Turning Tree totals off clears cached rollups cleanly.
        app.explorer.show_tree_totals = false;
        app.reproject_rows();
        assert!(app.tree_rollups.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn v020_cross_feature_integration_and_bounded_churn_soak() {
        use std::sync::Mutex;

        use processlens_core::{
            AccessStatus, EndpointList, Field, MAX_EXITED_SERIES, MAX_HISTORY_EVENTS,
            MAX_LIVE_SERIES, MAX_SNAPSHOTS, MAX_TOTAL_SNAPSHOT_RECORDS, ModuleList, QuickDetail,
            QuickFilter, SPARKLINE_WINDOW, ServiceList, SignatureInfo, UnavailableReason,
        };

        struct SoakInspector {
            rows: Arc<Mutex<Vec<ProcessRecord>>>,
        }
        impl SystemInspector for SoakInspector {
            fn capabilities(&self) -> processlens_core::Capabilities {
                processlens_core::Capabilities::default()
            }
            fn sample_processes(&self) -> Result<Vec<ProcessRecord>, String> {
                Ok(self.rows.lock().unwrap_or_else(|e| e.into_inner()).clone())
            }
            fn quick_detail(&self, key: &ProcessKey) -> QuickDetail {
                QuickDetail {
                    key: *key,
                    observed_at_ms: 1_000,
                    image_path: Field::Unavailable(UnavailableReason::AccessDenied),
                    command_line: Field::Unavailable(UnavailableReason::AccessDenied),
                    user: Field::Unavailable(UnavailableReason::AccessDenied),
                    session_id: Field::Unavailable(UnavailableReason::AccessDenied),
                    elevation: Field::Available(processlens_core::ElevationLevel::Standard),
                    parent_link: None,
                    signature: Some(Field::Unavailable(UnavailableReason::ChainNotCached)),
                    file_metadata: Field::Unavailable(UnavailableReason::AccessDenied),
                    working_set_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
                    private_working_set_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
                    commit_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
                }
            }
            fn modules(&self, _key: &ProcessKey, _refresh: bool) -> Field<ModuleList> {
                Field::Unavailable(UnavailableReason::AccessDenied)
            }
            fn network_endpoints(&self, _key: &ProcessKey, _refresh: bool) -> Field<EndpointList> {
                Field::Unavailable(UnavailableReason::AccessDenied)
            }
            fn services(&self, _key: &ProcessKey, _refresh: bool) -> Field<ServiceList> {
                Field::Unavailable(UnavailableReason::AccessDenied)
            }
            fn verify_signature(&self, _key: &ProcessKey) -> Field<SignatureInfo> {
                Field::Unavailable(UnavailableReason::ChainNotCached)
            }
        }

        let make =
            |pid: u32, ppid: u32, start_ms: i64, name: &str, cpu: f32, pws_mb: u64| ProcessRecord {
                key: ProcessKey {
                    pid,
                    creation_time_ms: Some(start_ms),
                },
                ppid,
                name: name.to_string(),
                image_path: Field::Available(format!(r"C:\Apps\{name}")),
                private_working_set_bytes: Field::Available(pws_mb * 1_048_576),
                working_set_bytes: Field::Available((pws_mb + 8) * 1_048_576),
                cpu_percent: Field::Available(cpu),
                access: AccessStatus::Accessible,
                identity_verified: true,
                thread_count: 4,
            };

        let root = make(100, 0, 1_000, "alpha_root.exe", 1.5, 40);
        let child = make(101, 100, 2_000, "alpha_worker.exe", 2.5, 30);
        let early_exit = make(102, 100, 2_000, "short_lived.exe", 0.5, 10);
        let early_exit_id = early_exit.key.id();

        let shared_rows = Arc::new(Mutex::new(vec![
            root.clone(),
            child.clone(),
            early_exit.clone(),
        ]));
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let dir =
            std::env::temp_dir().join(format!("processlens_v020_soak_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let settings = AppSettings {
            start_paused: true,
            ..AppSettings::default()
        };
        let mut app = ProcessLensApp::new_with_wake(
            Arc::new(SoakInspector {
                rows: Arc::clone(&shared_rows),
            }),
            false,
            None,
            Instant::now(),
            settings,
            dir.join("settings.json"),
            CliArgs::default(),
            ctx.clone(),
            Arc::new(|| {}),
        );

        let wait_manual_tick = |app: &mut ProcessLensApp| {
            let prev = app.backend.diagnostics().tick_count.load(Ordering::Acquire);
            app.backend.trigger_manual_sample();
            let deadline = Instant::now() + Duration::from_secs(3);
            while app.backend.diagnostics().tick_count.load(Ordering::Acquire) <= prev {
                assert!(Instant::now() < deadline, "manual sample timed out");
                std::thread::sleep(Duration::from_millis(2));
            }
            app.consume_pending_snapshot(&ctx);
        };

        // 1. Baseline invariants across all stores.
        assert_eq!(app.snapshot_store.len(), 1);
        assert!(app.history_log.is_empty());
        assert!(
            app.metric_series
                .get(&root.key.id())
                .unwrap()
                .is_collecting()
        );
        assert!(app.tree_rollups.is_empty());

        // 2. Tree Totals vs QuickFilter vs search filter.
        app.explorer.tree_mode = true;
        app.explorer.show_tree_totals = true;
        app.reproject_rows();
        assert_eq!(
            app.tree_rollups.get(&root.key.id()).unwrap().member_count,
            3
        );
        app.explorer.quick_filter = QuickFilter::ActiveCpu;
        app.reproject_rows();
        assert!(app.tree_rollups.is_empty());
        app.explorer.quick_filter = QuickFilter::All;
        app.explorer.search_query = "alpha".to_string();
        app.reproject_rows();
        assert!(app.tree_rollups.is_filtered_subtotal);
        assert_eq!(
            app.tree_rollups.get(&root.key.id()).unwrap().member_count,
            2
        );
        app.explorer.search_query.clear();
        app.reproject_rows();
        assert!(!app.tree_rollups.is_filtered_subtotal);
        assert_eq!(
            app.tree_rollups.get(&root.key.id()).unwrap().member_count,
            3
        );

        // 3. Remove early_exit and inspect it from History (pinning it in Explorer).
        *shared_rows.lock().unwrap_or_else(|e| e.into_inner()) = vec![root.clone(), child.clone()];
        wait_manual_tick(&mut app);
        let exited_ev = app
            .history_log
            .events()
            .iter()
            .find(|e| e.key == early_exit.key && e.flags.exited)
            .cloned()
            .expect("early exit event");
        app.handle_history_action(
            &ctx,
            HistoryAction::InspectExited(exited_ev.last_record, exited_ev.observed_at_ms),
        );
        assert_eq!(
            app.selection.selected_id.as_deref(),
            Some(early_exit_id.as_str())
        );
        assert!(app.selection.exited_at_ms.is_some());

        // 4. High churn soak: 1,400+ short-lived processes across waves + repeated snapshot captures.
        //    All bounded stores must stay strictly within hard caps while preserving the pinned exited series.
        let mut next_pid = 20_000_u32;
        for wave in 0..7_u32 {
            let mut wave_rows = vec![root.clone(), child.clone()];
            for _ in 0..200_u32 {
                let p = next_pid;
                next_pid += 1;
                wave_rows.push(make(p, 100, 10_000 + i64::from(p), "churn.exe", 0.1, 2));
            }
            *shared_rows.lock().unwrap_or_else(|e| e.into_inner()) = wave_rows;
            wait_manual_tick(&mut app);
            if wave % 2 == 0 {
                app.handle_compare_action(&ctx, CompareAction::CaptureSnapshot);
            }
            *shared_rows.lock().unwrap_or_else(|e| e.into_inner()) =
                vec![root.clone(), child.clone()];
            wait_manual_tick(&mut app);
        }

        assert_eq!(app.history_log.len(), MAX_HISTORY_EVENTS);
        assert!(app.history_log.dropped_count() > 0);
        assert!(app.metric_series.live_len() <= MAX_LIVE_SERIES);
        assert!(app.metric_series.exited_len() <= MAX_EXITED_SERIES);
        assert!(
            app.metric_series
                .get(&root.key.id())
                .unwrap()
                .sample_count()
                <= SPARKLINE_WINDOW
        );
        assert!(
            app.metric_series.get_exited(&early_exit_id).is_some(),
            "inspected exited series must survive high-churn eviction"
        );
        assert!(app.snapshot_store.len() <= MAX_SNAPSHOTS);
        assert!(app.snapshot_store.total_records() <= MAX_TOTAL_SNAPSHOT_RECORDS);

        // 5. Render all primary tabs at both normal (1360x880) and minimum (960x520) sizes.
        for view in [
            ActiveView::Explorer,
            ActiveView::Compare,
            ActiveView::History,
        ] {
            app.active_view = view;
            for (w, h) in [(1360.0_f32, 880.0_f32), (960.0_f32, 520.0_f32)] {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::pos2(0.0, 0.0),
                            egui::Vec2::new(w, h),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        app.render_ui(ui);
                    },
                );
                out.textures_delta.clear();
            }
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
