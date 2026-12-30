//! ProcessLens native desktop application (`eframe::App` vertical slice).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use egui::Margin;
use processlens_core::{
    AppSettings, DensitySetting, ExplorerCounts, ProcessKey, ProcessRecord, SystemInspector,
    TableDisplayRow, ThemeSetting, TimestampMs, WhyTarget, apply_diff_to_map,
    pick_initial_selection, project_explorer_rows,
};

use crate::CliArgs;
use crate::a11y::Announcer;
use crate::backend::{Diagnostics, NativeBackend, WorkerResponse};
use crate::os::{
    ClipboardWriter, SystemClipboard, copy_with_feedback, detect_os_reduced_motion,
    detect_system_dark_mode,
};
use crate::persistence::save_to_path;
use crate::theme::{
    apply_theme, ensure_unicode_fallback, load_windows_fonts, resolve_is_dark, tokens_for,
};
use crate::views::explorer::{ExplorerAction, ExplorerState, render_explorer};
use crate::views::explorer_details::{COPIED_FEEDBACK_SECS, CopiedField, SelectionState};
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
    why_target: Option<WhyTarget>,
    announcer: Announcer,
    records_by_id: BTreeMap<String, ProcessRecord>,
    projected_rows: Vec<TableDisplayRow>,
    counts: ExplorerCounts,
    sampled_at_ms: Option<TimestampMs>,
    last_error: Option<String>,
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
            why_target: None,
            announcer: Announcer::new(),
            records_by_id: BTreeMap::new(),
            projected_rows: Vec::new(),
            counts: ExplorerCounts::default(),
            sampled_at_ms: None,
            last_error: None,
            needs_projection: false,
            diagnostics_enabled: cli.diagnostics,
            first_frame_reported: false,
            exit_diagnostics_printed: false,
            first_populated_frame_ms: None,
            bench_exit_after: cli.bench_exit_after,
            started_at: process_started_at,
        };
        app.consume_pending_snapshot(&egui_ctx);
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
        let now_s = ctx.input(|i| i.time);
        if self.selection.expire_copied_feedback(now_s) {
            ctx.request_repaint();
        } else if let Some(until) = self.selection.copied_until {
            ctx.request_repaint_after(Duration::from_secs_f64((until - now_s).max(0.01)));
        }
        if self.needs_projection {
            self.reproject_rows();
        }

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
        let roadmap_label = selected_record.map(|r| r.name.as_str());
        let roadmap_pid = selected_record.map(|r| r.key.pid);

        // TopBar (46 px)
        let top_action = egui::Panel::top("processlens_topbar")
            .exact_size(tokens.topbar_h)
            .frame(
                egui::Frame::new()
                    .fill(tokens.paper_2)
                    .inner_margin(Margin::symmetric(tokens.space_3 as i8, 0)),
            )
            .show(ui, |ui| {
                render_top_bar(ui, &tokens, self.active_view, roadmap_label, roadmap_pid)
            })
            .inner;
        self.handle_top_bar_action(&ctx, top_action, is_dark);

        // StatusBar (28 px) + live polite announcer anchor
        let toggle_sensitive = egui::Panel::bottom("processlens_statusbar")
            .exact_size(tokens.statusbar_h)
            .frame(
                egui::Frame::new()
                    .fill(tokens.paper_2)
                    .inner_margin(Margin::symmetric(tokens.space_3 as i8, 0)),
            )
            .show(ui, |ui| {
                let toggled = render_status_bar(
                    ui,
                    &tokens,
                    self.counts.total_count,
                    self.paused,
                    self.active_interval_ms,
                    self.sampled_at_ms,
                    self.backend.capabilities().is_elevated,
                    self.settings.hide_sensitive_values,
                );
                self.announcer.render_live_region(ui);
                toggled
            })
            .inner;
        if toggle_sensitive {
            self.toggle_hide_sensitive(&ctx);
        }

        // Main workspace panel
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(tokens.paper))
            .show(ui, |ui| {
                let selected_record = self.selection.current_record(&self.records_by_id);
                let explorer_action = render_explorer(
                    ui,
                    &tokens,
                    self.settings.density,
                    &mut self.explorer,
                    &self.projected_rows,
                    self.counts,
                    selected_record,
                    &self.selection,
                    self.active_interval_ms,
                    self.paused,
                    self.last_error.as_deref(),
                    self.settings.hide_sensitive_values,
                );
                self.handle_explorer_action(&ctx, explorer_action);
            });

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

        if let Some(limit) = self.bench_exit_after {
            let elapsed = self.started_at.elapsed();
            if elapsed >= limit {
                if self.diagnostics_enabled && !self.exit_diagnostics_printed {
                    eprintln!("{}", self.diagnostics_summary_with_phase("exit"));
                    self.exit_diagnostics_printed = true;
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ctx.request_repaint_after(limit - elapsed);
            }
        }
    }

    fn consume_pending_snapshot(&mut self, ctx: &egui::Context) {
        if let Some(update) = self.backend.take_pending_snapshot() {
            self.sampled_at_ms = Some(update.sampled_at_ms);
            self.last_error = update.last_error;
            let diff_result = apply_diff_to_map(&mut self.records_by_id, &update.diff);
            if !update.diff.removed.is_empty() {
                let removed_ids: Vec<String> =
                    update.diff.removed.iter().map(|r| r.id.clone()).collect();
                if let Some(msg) = self
                    .selection
                    .handle_process_removed(&removed_ids, update.sampled_at_ms)
                {
                    self.announcer.announce(msg);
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
        }
    }

    fn consume_worker_responses(&mut self, _ctx: &egui::Context) {
        for response in self.backend.drain_worker_responses() {
            match response {
                WorkerResponse::Detail { r#gen, key, result } => {
                    let _ = self.selection.handle_detail_response(r#gen, key, result);
                }
                WorkerResponse::Signature { r#gen, key, result } => {
                    if let Some(msg) = self.selection.handle_signature_response(r#gen, key, result)
                    {
                        self.announcer.announce(msg);
                    }
                }
                WorkerResponse::Roadmap { .. } => {}
            }
        }
    }

    fn reproject_rows(&mut self) {
        let (rows, counts) = project_explorer_rows(
            &self.records_by_id,
            &self.explorer.search_query,
            self.explorer.quick_filter,
            self.explorer.tree_mode,
            self.explorer.sort_column,
            self.explorer.sort_direction,
            &self.explorer.collapsed_groups,
        );
        self.projected_rows = rows;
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
            TopBarAction::NavigateRoadmap => {
                self.announcer
                    .announce("Process Graph view arrives in the next milestone.");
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
                self.announcer
                    .announce("Glossary modal arrives in the next milestone.");
            }
            TopBarAction::OpenShortcuts => {
                self.announcer
                    .announce("Keyboard shortcuts modal arrives in the next milestone.");
            }
            TopBarAction::OpenSettings => {
                self.announcer
                    .announce("Settings drawer arrives in the next milestone.");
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
                let name = record.name.clone();
                if self.selection.selected_key != Some(record.key) {
                    self.select_record(record);
                }
                self.announcer.announce(format!(
                    "Process Graph for {name} arrives in the next milestone."
                ));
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
                self.why_target = Some(target);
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

    fn persist_settings(&self) {
        let _ = save_to_path(&self.settings_path, &self.settings);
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
}
