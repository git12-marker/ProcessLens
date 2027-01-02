//! Snapshot Comparison view: capture bounded in-memory snapshots and compare
//! any two moments (or a baseline against Live) with signed deltas, simultaneous
//! change flags, and strictly separate Private WS / Working Set bases.

use std::collections::BTreeMap;

use egui::{
    Align, Color32, ComboBox, CornerRadius, FontId, Layout, Margin, Rect, Sense, Stroke,
    StrokeKind, TextEdit, Vec2,
};
use egui_extras::{Column, TableBuilder};
use processlens_core::{
    ByteDelta, CompareFilter, CompareSortColumn, CompareSortDirection, CompareTarget,
    ComparisonRow, CpuDelta, DensitySetting, Field, MAX_SNAPSHOTS, MAX_TOTAL_SNAPSHOT_RECORDS,
    ProcessRecord, SnapshotComparison, SnapshotId, SnapshotStore, compare_snapshots,
    filter_and_sort_comparison_rows, format_bytes, format_cpu, format_signed_bytes,
    format_signed_cpu,
};

use crate::a11y::annotate_named_button;
use crate::icons::{IconName, draw_icon};
use crate::os::format_time_local;
use crate::theme::{BadgeTone, ThemeTokens, pill_badge, semibold_font, toolbar_chip};

/// Persistent UI state for the Snapshot Comparison workspace.
#[derive(Debug, Clone, Default)]
pub struct CompareState {
    pub baseline_id: Option<SnapshotId>,
    pub target: Option<CompareTarget>,
    pub filter: CompareFilter,
    pub search_query: String,
    pub sort_col: CompareSortColumn,
    pub sort_dir: CompareSortDirection,
    pub selected_row_id: Option<String>,
    pub focus_search_requested: bool,
    pub search_input_id: Option<egui::Id>,
    pub renaming_id: Option<SnapshotId>,
    pub rename_draft: String,
    pub rename_input_id: Option<egui::Id>,
    pub focus_rename_requested: bool,
    pub last_error: Option<String>,
}

impl CompareState {
    /// Ensures `baseline_id` and `target` always reference valid entries when snapshots exist.
    pub fn ensure_valid_selection(&mut self, store: &SnapshotStore) {
        if let Some(id) = self.baseline_id
            && store.get(id).is_none()
        {
            self.baseline_id = None;
        }
        if self.baseline_id.is_none() {
            self.baseline_id = store.snapshots().first().map(|s| s.id);
        }
        if let Some(rid) = self.renaming_id
            && store.get(rid).is_none()
        {
            self.cancel_rename();
        }
        match self.target {
            Some(CompareTarget::Snapshot(id)) if store.get(id).is_none() => {
                self.target = Some(CompareTarget::Live);
            }
            None => {
                self.target = Some(CompareTarget::Live);
            }
            _ => {}
        }
    }

    /// Cancels any active inline rename draft.
    pub fn cancel_rename(&mut self) {
        self.renaming_id = None;
        self.rename_draft.clear();
        self.rename_input_id = None;
        self.focus_rename_requested = false;
    }

    /// Swaps baseline `A` and target `B` when `target` is a distinct captured snapshot.
    pub fn swap_ab(&mut self) {
        if let (Some(a), Some(CompareTarget::Snapshot(b))) = (self.baseline_id, self.target)
            && a != b
        {
            self.baseline_id = Some(b);
            self.target = Some(CompareTarget::Snapshot(a));
        }
    }
}

/// Actions emitted by [`render_compare`].
#[derive(Debug, Clone, PartialEq)]
pub enum CompareAction {
    None,
    CaptureSnapshot,
    RenameSnapshot(SnapshotId, String),
    DeleteSnapshot(SnapshotId),
    ClearUnpinned,
    OpenRoadmap(ProcessRecord),
}

/// Computes the active [`SnapshotComparison`] from `store` and live `records_by_id`.
pub fn build_active_comparison(
    store: &SnapshotStore,
    state: &CompareState,
    records_by_id: &BTreeMap<String, ProcessRecord>,
    live_at_ms: i64,
    hide_sensitive: bool,
) -> Option<SnapshotComparison> {
    let baseline = state.baseline_id.and_then(|id| store.get(id))?;
    match state.target.unwrap_or(CompareTarget::Live) {
        CompareTarget::Live => {
            let live_vec: Vec<ProcessRecord> = records_by_id.values().cloned().collect();
            Some(compare_snapshots(
                baseline,
                "Live".to_string(),
                live_at_ms,
                &live_vec,
                hide_sensitive,
            ))
        }
        CompareTarget::Snapshot(target_id) => {
            let target = store.get(target_id)?;
            Some(compare_snapshots(
                baseline,
                target.label.clone(),
                target.captured_at_ms,
                &target.records,
                hide_sensitive,
            ))
        }
    }
}

/// Renders the full Snapshot Comparison view.
#[allow(clippy::too_many_arguments)]
pub fn render_compare(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    density: DensitySetting,
    store: &SnapshotStore,
    state: &mut CompareState,
    records_by_id: &BTreeMap<String, ProcessRecord>,
    live_at_ms: i64,
    hide_sensitive: bool,
) -> CompareAction {
    let mut action = CompareAction::None;
    state.ensure_valid_selection(store);

    let row_h = match density {
        DensitySetting::Compact => 28.0,
        DensitySetting::Comfortable => 34.0,
    };

    // 1. Controls bar: A/B selectors, Capture, Swap, Delete, Clear unpinned, capacity meter
    egui::Frame::new()
        .fill(tokens.paper_2)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let bar_rect = ui.max_rect();
            ui.painter().hline(
                bar_rect.x_range(),
                bar_rect.bottom() - 0.5,
                Stroke::new(1.0, tokens.rule),
            );

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);

                // Baseline (A) picker
                ui.label(
                    egui::RichText::new("Baseline (A)")
                        .font(FontId::proportional(tokens.text_xs))
                        .color(tokens.ink_3),
                );
                let a_label = state
                    .baseline_id
                    .and_then(|id| store.get(id))
                    .map(|s| format!("{} ({})", s.label, s.record_count()))
                    .unwrap_or_else(|| "No snapshot".to_string());
                ComboBox::from_id_salt("compare_baseline_picker")
                    .selected_text(a_label)
                    .width(190.0)
                    .show_ui(ui, |ui| {
                        for snap in store.snapshots() {
                            let label = format!(
                                "{} · {} ({})",
                                snap.label,
                                format_time_local(Some(snap.captured_at_ms)),
                                snap.record_count()
                            );
                            if ui
                                .selectable_label(state.baseline_id == Some(snap.id), label)
                                .clicked()
                            {
                                state.baseline_id = Some(snap.id);
                                state.selected_row_id = None;
                            }
                        }
                    });

                // Swap button (enabled only when comparing two distinct captured snapshots)
                let can_swap = matches!(
                    (state.baseline_id, state.target),
                    (Some(a), Some(CompareTarget::Snapshot(b))) if a != b
                );
                let swap_resp = ui.add_enabled(can_swap, |ui: &mut egui::Ui| {
                    toolbar_chip(ui, tokens, None, "Swap A/B", None, false)
                });
                annotate_named_button(&swap_resp, "Swap baseline and target snapshots");
                if swap_resp.clicked() && can_swap {
                    state.swap_ab();
                    state.selected_row_id = None;
                }

                // Target (B) picker
                ui.label(
                    egui::RichText::new("Target (B)")
                        .font(FontId::proportional(tokens.text_xs))
                        .color(tokens.ink_3),
                );
                let b_label = match state.target.unwrap_or(CompareTarget::Live) {
                    CompareTarget::Live => format!("Live ({})", records_by_id.len()),
                    CompareTarget::Snapshot(id) => store
                        .get(id)
                        .map(|s| format!("{} ({})", s.label, s.record_count()))
                        .unwrap_or_else(|| format!("Live ({})", records_by_id.len())),
                };
                ComboBox::from_id_salt("compare_target_picker")
                    .selected_text(b_label)
                    .width(190.0)
                    .show_ui(ui, |ui| {
                        let live_selected =
                            matches!(state.target, None | Some(CompareTarget::Live));
                        if ui
                            .selectable_label(
                                live_selected,
                                format!("Live ({})", records_by_id.len()),
                            )
                            .clicked()
                        {
                            state.target = Some(CompareTarget::Live);
                            state.selected_row_id = None;
                        }
                        for snap in store.snapshots() {
                            let label = format!(
                                "{} · {} ({})",
                                snap.label,
                                format_time_local(Some(snap.captured_at_ms)),
                                snap.record_count()
                            );
                            if ui
                                .selectable_label(
                                    state.target == Some(CompareTarget::Snapshot(snap.id)),
                                    label,
                                )
                                .clicked()
                            {
                                state.target = Some(CompareTarget::Snapshot(snap.id));
                                state.selected_row_id = None;
                            }
                        }
                    });

                // Capture snapshot button
                let cap_btn = draw_accent_button(ui, tokens, IconName::Plus, "Capture snapshot");
                annotate_named_button(&cap_btn, "Capture current process snapshot");
                if cap_btn.clicked() {
                    action = CompareAction::CaptureSnapshot;
                }

                // Rename A / inline editor
                if let Some(a_id) = state.baseline_id {
                    if state.renaming_id == Some(a_id) {
                        let edit = TextEdit::singleline(&mut state.rename_draft)
                            .hint_text("Snapshot name…")
                            .desired_width(140.0);
                        let resp = ui.add(edit);
                        state.rename_input_id = Some(resp.id);
                        if state.focus_rename_requested {
                            resp.request_focus();
                            state.focus_rename_requested = false;
                        }
                        let enter_commit =
                            resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let esc_cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
                        let save_r = toolbar_chip(ui, tokens, None, "Save", None, true);
                        annotate_named_button(&save_r, "Save snapshot name");
                        let cancel_r = toolbar_chip(ui, tokens, None, "Cancel", None, false);
                        annotate_named_button(&cancel_r, "Cancel renaming snapshot");
                        if esc_cancel || cancel_r.clicked() {
                            state.cancel_rename();
                        } else if enter_commit || save_r.clicked() {
                            action =
                                CompareAction::RenameSnapshot(a_id, state.rename_draft.clone());
                        }
                    } else {
                        let ren_resp = toolbar_chip(ui, tokens, None, "Rename A", None, false);
                        annotate_named_button(&ren_resp, "Rename baseline snapshot");
                        if ren_resp.clicked() {
                            state.renaming_id = Some(a_id);
                            state.rename_draft = store
                                .get(a_id)
                                .map(|s| s.label.clone())
                                .unwrap_or_default();
                            state.focus_rename_requested = true;
                        }
                    }
                }

                // Delete baseline button
                if let Some(a_id) = state.baseline_id {
                    let del_resp = toolbar_chip(ui, tokens, None, "Delete A", None, false);
                    annotate_named_button(&del_resp, "Delete baseline snapshot");
                    if del_resp.clicked() {
                        action = CompareAction::DeleteSnapshot(a_id);
                    }
                }

                // Delete target snapshot button when distinct from baseline
                if let Some(CompareTarget::Snapshot(b_id)) = state.target
                    && Some(b_id) != state.baseline_id
                {
                    let del_b_resp = toolbar_chip(ui, tokens, None, "Delete B", None, false);
                    annotate_named_button(&del_b_resp, "Delete target snapshot");
                    if del_b_resp.clicked() {
                        action = CompareAction::DeleteSnapshot(b_id);
                    }
                }

                // Clear unpinned button (only enabled when unpinned snapshots exist)
                let pinned_b = match state.target {
                    Some(CompareTarget::Snapshot(id)) => Some(id),
                    _ => None,
                };
                let unpinned_count = store
                    .snapshots()
                    .iter()
                    .filter(|s| Some(s.id) != state.baseline_id && Some(s.id) != pinned_b)
                    .count();
                if unpinned_count > 0 {
                    let clr_resp = toolbar_chip(ui, tokens, None, "Clear unpinned", None, false);
                    annotate_named_button(&clr_resp, "Clear unpinned snapshots");
                    if clr_resp.clicked() {
                        action = CompareAction::ClearUnpinned;
                    }
                }
            });

            // Dedicated non-overlapping row for the capacity meter
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "Session memory: {}/{} snapshots · {}/{} rows",
                        store.len(),
                        MAX_SNAPSHOTS,
                        store.total_records(),
                        MAX_TOTAL_SNAPSHOT_RECORDS
                    ))
                    .font(FontId::monospace(11.0))
                    .color(tokens.ink_3),
                )
                .on_hover_text(
                    "Session-only in-memory storage, bounded by both snapshot count and total process rows.",
                );
            });
        });

    // Error banner if snapshot capture hit bounds/pinned limit
    if let Some(err) = state.last_error.clone() {
        egui::Frame::new()
            .fill(tokens.danger_soft)
            .inner_margin(Margin::symmetric(12, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(err)
                            .font(FontId::proportional(tokens.text_sm))
                            .color(tokens.danger),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let close_r = ui.small_button("Dismiss");
                        if close_r.clicked() {
                            state.last_error = None;
                        }
                    });
                });
            });
    }

    let Some(comparison) =
        build_active_comparison(store, state, records_by_id, live_at_ms, hide_sensitive)
    else {
        ui.centered_and_justified(|ui| {
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new("No baseline snapshot captured yet")
                        .font(semibold_font(tokens.text_md))
                        .color(tokens.ink),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(
                        "Click \"Capture snapshot\" to freeze the current process list in memory.",
                    )
                    .font(FontId::proportional(tokens.text_sm))
                    .color(tokens.ink_3),
                );
            });
        });
        return action;
    };

    // 2. Summary bar with separate explicit Private WS and Working Set paired deltas
    egui::Frame::new()
        .fill(tokens.paper)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let sum_rect = ui.max_rect();
            ui.painter().hline(
                sum_rect.x_range(),
                sum_rect.bottom() - 0.5,
                Stroke::new(1.0, tokens.rule),
            );
            let s = comparison.summary;
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(
                    egui::RichText::new(format!(
                        "+{} Added · -{} Removed · {} PID reused · {} Topology · {} Metrics · {} Unchanged",
                        s.added_count,
                        s.removed_count,
                        s.pid_reused_count,
                        s.topology_changed_count,
                        s.metrics_changed_count,
                        s.unchanged_count
                    ))
                    .font(FontId::proportional(tokens.text_xs))
                    .color(tokens.ink_2),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(14.0, 2.0);
                    let pws_text = format!(
                        "Net Δ Private WS ({} paired): {} ({} excluded)",
                        s.private_ws.paired_count,
                        format_signed_bytes(s.private_ws.net_delta_bytes),
                        s.private_ws.excluded_unavailable_count
                    );
                    ui.label(
                        egui::RichText::new(pws_text)
                            .font(FontId::monospace(11.0))
                            .color(delta_color(tokens, s.private_ws.net_delta_bytes)),
                    )
                    .on_hover_text(
                        "Summed strictly over same-instance rows where Private Working Set is available on both sides.",
                    );
                    let ws_text = format!(
                        "Net Δ Working Set ({} paired): {} ({} excluded)",
                        s.working_set.paired_count,
                        format_signed_bytes(s.working_set.net_delta_bytes),
                        s.working_set.excluded_unavailable_count
                    );
                    ui.label(
                        egui::RichText::new(ws_text)
                            .font(FontId::monospace(11.0))
                            .color(delta_color(tokens, s.working_set.net_delta_bytes)),
                    )
                    .on_hover_text(
                        "Summed strictly over same-instance rows where Working Set is available on both sides.",
                    );
                });
            });
        });

    // 3. Search & simultaneous-category filter bar
    egui::Frame::new()
        .fill(tokens.paper)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let f_rect = ui.max_rect();
            ui.painter().hline(
                f_rect.x_range(),
                f_rect.bottom() - 0.5,
                Stroke::new(1.0, tokens.rule),
            );
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                let search_edit = TextEdit::singleline(&mut state.search_query)
                    .hint_text("Search name, PID, path, change… (/)")
                    .desired_width(240.0);
                let sr = ui.add(search_edit);
                state.search_input_id = Some(sr.id);
                if state.focus_search_requested {
                    sr.request_focus();
                    state.focus_search_requested = false;
                }

                let sum = comparison.summary;
                let chips = [
                    (CompareFilter::All, "All", sum.total_changed_rows),
                    (CompareFilter::Added, "Added", sum.added_count),
                    (CompareFilter::Removed, "Removed", sum.removed_count),
                    (CompareFilter::PidReused, "PID reuse", sum.pid_reused_count),
                    (
                        CompareFilter::Topology,
                        "Topology",
                        sum.topology_changed_count,
                    ),
                    (CompareFilter::Metrics, "Metrics", sum.metrics_changed_count),
                ];
                for (filt, label, count) in chips {
                    let active = state.filter == filt;
                    let resp = toolbar_chip(ui, tokens, None, label, Some(count), active);
                    if resp.clicked() {
                        state.filter = filt;
                    }
                }
            });
        });

    let filtered = filter_and_sort_comparison_rows(
        &comparison,
        &state.search_query,
        state.filter,
        state.sort_col,
        state.sort_dir,
    );

    // 4. Table + optional side-by-side detail strip at bottom for selected row
    let selected_row: Option<&ComparisonRow> = state
        .selected_row_id
        .as_deref()
        .and_then(|id| filtered.iter().copied().find(|r| r.row_id == id));

    if let Some(row) = selected_row {
        egui::Panel::bottom("compare_detail_strip")
            .resizable(false)
            .exact_size(138.0)
            .frame(
                egui::Frame::new()
                    .fill(tokens.paper_2)
                    .inner_margin(Margin::symmetric(12, 8)),
            )
            .show(ui, |ui| {
                let d_rect = ui.max_rect();
                ui.painter().hline(
                    d_rect.x_range(),
                    d_rect.top() + 0.5,
                    Stroke::new(1.0, tokens.rule),
                );
                if let Some(open_rec) = render_compare_detail_strip(
                    ui,
                    tokens,
                    row,
                    records_by_id,
                    &comparison.baseline_label,
                    &comparison.target_label,
                ) {
                    action = CompareAction::OpenRoadmap(open_rec);
                }
            });
    }

    if filtered.is_empty() {
        ui.centered_and_justified(|ui| {
            let msg = if comparison.rows.is_empty() {
                "No differences detected between these two moments."
            } else {
                "No comparison rows match the current filter."
            };
            ui.label(
                egui::RichText::new(msg)
                    .font(FontId::proportional(tokens.text_sm))
                    .color(tokens.ink_3),
            );
        });
        return action;
    }

    let mut next_sort: Option<CompareSortColumn> = None;
    let mut clicked_row_id: Option<String> = None;

    egui::Frame::new()
        .fill(tokens.paper)
        .inner_margin(Margin::symmetric(8, 0))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let avail_h = ui.available_height().max(80.0);
            TableBuilder::new(ui)
                .striped(false)
                .resizable(false)
                .sense(Sense::click())
                .cell_layout(Layout::left_to_right(Align::Center))
                .column(Column::remainder().at_least(200.0))
                .column(Column::exact(68.0))
                .column(Column::exact(148.0))
                .column(Column::exact(102.0))
                .column(Column::exact(102.0))
                .column(Column::remainder().at_least(100.0))
                .max_scroll_height(avail_h)
                .header(28.0, |mut header| {
                    let cols = [
                        (Some(CompareSortColumn::Name), "Process / Changes", false),
                        (Some(CompareSortColumn::Pid), "PID", true),
                        (Some(CompareSortColumn::CpuDelta), "CPU A→B", true),
                        (Some(CompareSortColumn::PrivateWsDelta), "PWS Δ", true),
                        (Some(CompareSortColumn::WorkingSetDelta), "WS Δ", true),
                        (None, "Notes", false),
                    ];
                    for (sort_opt, label, right_align) in cols {
                        header.col(|ui| {
                            let arrow = if sort_opt == Some(state.sort_col) {
                                if state.sort_dir == CompareSortDirection::Asc {
                                    " ↑"
                                } else {
                                    " ↓"
                                }
                            } else {
                                ""
                            };
                            let text = format!("{label}{arrow}");
                            let layout = if right_align {
                                Layout::right_to_left(Align::Center)
                            } else {
                                Layout::left_to_right(Align::Center)
                            };
                            ui.with_layout(layout, |ui| {
                                if let Some(col) = sort_opt {
                                    let r = ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(text)
                                                .font(semibold_font(tokens.text_xs))
                                                .color(if state.sort_col == col {
                                                    tokens.ink
                                                } else {
                                                    tokens.ink_3
                                                }),
                                        )
                                        .sense(Sense::click()),
                                    );
                                    if r.clicked() {
                                        next_sort = Some(col);
                                    }
                                } else {
                                    ui.label(
                                        egui::RichText::new(text)
                                            .font(semibold_font(tokens.text_xs))
                                            .color(tokens.ink_3),
                                    );
                                }
                            });
                        });
                    }
                })
                .body(|body| {
                    body.rows(row_h, filtered.len(), |mut table_row| {
                        let row = filtered[table_row.index()];
                        let is_selected = state.selected_row_id.as_deref() == Some(&row.row_id);
                        table_row.set_selected(is_selected);

                        table_row.col(|ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&row.name)
                                            .font(FontId::monospace(tokens.text_sm))
                                            .color(tokens.ink),
                                    )
                                    .truncate(),
                                );
                                // Preserve ALL simultaneous change badges!
                                if row.flags.pid_reused {
                                    mini_flag_chip(ui, tokens, "Reuse", BadgeTone::Inferred);
                                }
                                if row.flags.added {
                                    mini_flag_chip(ui, tokens, "+Add", BadgeTone::Reported);
                                }
                                if row.flags.removed {
                                    mini_flag_chip(ui, tokens, "-Rem", BadgeTone::Danger);
                                }
                                if row.flags.topology_changed && !row.flags.pid_reused {
                                    mini_flag_chip(ui, tokens, "ΔTopo", BadgeTone::Signal);
                                }
                                if row.flags.metrics_changed {
                                    mini_flag_chip(ui, tokens, "~Met", BadgeTone::Neutral);
                                }
                            });
                        });

                        table_row.col(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    egui::RichText::new(row.key.pid.to_string())
                                        .font(FontId::monospace(tokens.text_sm))
                                        .color(tokens.ink_2),
                                );
                            });
                        });

                        table_row.col(|ui| {
                            let (txt, col) = format_cpu_delta(tokens, &row.cpu_delta);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    egui::RichText::new(txt)
                                        .font(FontId::monospace(tokens.text_xs))
                                        .color(col),
                                );
                            });
                        });

                        table_row.col(|ui| {
                            let (txt, col) = format_byte_delta(tokens, &row.private_ws_delta);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    egui::RichText::new(txt)
                                        .font(FontId::monospace(tokens.text_xs))
                                        .color(col),
                                );
                            });
                        });

                        table_row.col(|ui| {
                            let (txt, col) = format_byte_delta(tokens, &row.working_set_delta);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    egui::RichText::new(txt)
                                        .font(FontId::monospace(tokens.text_xs))
                                        .color(col),
                                );
                            });
                        });

                        table_row.col(|ui| {
                            let mut note = row.topology_note.clone().unwrap_or_default();
                            if !row.identity_verified {
                                if !note.is_empty() {
                                    note.push_str(" · ");
                                }
                                note.push_str("Unverified ID");
                            }
                            if note.is_empty() {
                                if row.flags.added {
                                    note = "New process".to_string();
                                } else if row.flags.removed {
                                    note = "Exited".to_string();
                                } else if let Some(td) = row.thread_delta
                                    && td != 0
                                {
                                    note = if td > 0 {
                                        format!("+{td} threads")
                                    } else {
                                        format!("{td} threads")
                                    };
                                }
                            }
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(note)
                                        .font(FontId::proportional(tokens.text_xs))
                                        .color(tokens.ink_3),
                                )
                                .truncate(),
                            );
                        });

                        if table_row.response().clicked() {
                            clicked_row_id = Some(row.row_id.clone());
                        }
                    });
                });
        });

    if let Some(col) = next_sort {
        if state.sort_col == col {
            state.sort_dir = match state.sort_dir {
                CompareSortDirection::Asc => CompareSortDirection::Desc,
                CompareSortDirection::Desc => CompareSortDirection::Asc,
            };
        } else {
            state.sort_col = col;
            state.sort_dir = match col {
                CompareSortColumn::Name | CompareSortColumn::Pid => CompareSortDirection::Asc,
                _ => CompareSortDirection::Desc,
            };
        }
    }
    if let Some(id) = clicked_row_id {
        state.selected_row_id = Some(id);
    }

    action
}

fn render_compare_detail_strip(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    row: &ComparisonRow,
    records_by_id: &BTreeMap<String, ProcessRecord>,
    baseline_label: &str,
    target_label: &str,
) -> Option<ProcessRecord> {
    let mut open_record = None;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let live_rec = records_by_id.get(&row.key.id()).cloned();
        if let Some(live) = live_rec {
            let btn = toolbar_chip(ui, tokens, None, "Open Process Graph →", None, false);
            annotate_named_button(&btn, "Open selected process in Process Graph");
            if btn.clicked() {
                open_record = Some(live);
            }
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.label(
                egui::RichText::new(format!("{} (PID {})", row.name, row.key.pid))
                    .font(semibold_font(tokens.text_sm))
                    .color(tokens.ink),
            );
            if let Some(path) = &row.image_path_display {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(path)
                            .font(FontId::monospace(11.0))
                            .color(tokens.ink_3),
                    )
                    .truncate(),
                );
            }
        });
    });
    ui.add_space(6.0);
    let col_w = ((ui.available_width() - 12.0) * 0.5).max(180.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        render_side_card(ui, tokens, col_w, baseline_label, row.prev.as_ref());
        render_side_card(ui, tokens, col_w, target_label, row.next.as_ref());
    });
    open_record
}

fn render_side_card(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    width: f32,
    heading: &str,
    rec: Option<&ProcessRecord>,
) {
    egui::Frame::new()
        .fill(tokens.paper)
        .stroke(Stroke::new(1.0, tokens.rule))
        .corner_radius(CornerRadius::same(tokens.radius_sm as u8))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width((width - 22.0).max(140.0));
            ui.add(
                egui::Label::new(
                    egui::RichText::new(heading)
                        .font(semibold_font(tokens.text_xs))
                        .color(tokens.ink_3),
                )
                .truncate(),
            );
            if let Some(r) = rec {
                let cpu = match r.cpu_percent {
                    Field::Available(v) => format_cpu(Some(v)),
                    Field::Unavailable(_) => "—".to_string(),
                };
                let pws = match r.private_working_set_bytes {
                    Field::Available(v) => format_bytes(Some(v)),
                    Field::Unavailable(_) => "—".to_string(),
                };
                let ws = match r.working_set_bytes {
                    Field::Available(v) => format_bytes(Some(v)),
                    Field::Unavailable(_) => "—".to_string(),
                };
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!(
                            "{} · PPID {} · {} thr",
                            r.name, r.ppid, r.thread_count
                        ))
                        .font(FontId::monospace(11.0))
                        .color(tokens.ink),
                    )
                    .truncate(),
                );
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!("CPU {cpu} · PWS {pws} · WS {ws}"))
                            .font(FontId::monospace(11.0))
                            .color(tokens.ink_2),
                    )
                    .truncate(),
                );
            } else {
                ui.label(
                    egui::RichText::new("Not present in this snapshot")
                        .font(FontId::proportional(tokens.text_xs))
                        .color(tokens.ink_3),
                );
            }
        });
}

fn mini_flag_chip(ui: &mut egui::Ui, tokens: &ThemeTokens, label: &str, tone: BadgeTone) {
    let _ = pill_badge(ui, tokens, tone, None, label);
}

fn draw_accent_button(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    icon: IconName,
    label: &str,
) -> egui::Response {
    let font = semibold_font(tokens.text_xs);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, Color32::WHITE);
    let w = (10.0 + 13.0 + 5.0 + galley.size().x + 10.0).ceil();
    let h = 26.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    if ui.is_rect_visible(rect) {
        let bg = if resp.hovered() {
            tokens.signal_hover
        } else {
            tokens.signal
        };
        let r = CornerRadius::same(tokens.radius_sm as u8);
        ui.painter().rect_filled(rect, r, bg);
        if resp.has_focus() {
            ui.painter()
                .rect_stroke(rect, r, Stroke::new(2.0, tokens.focus), StrokeKind::Outside);
        }
        let icon_rect = Rect::from_center_size(
            egui::pos2(rect.left() + 14.0, rect.center().y),
            Vec2::splat(12.0),
        );
        draw_icon(ui.painter(), icon_rect, icon, Color32::WHITE);
        ui.painter().galley(
            egui::pos2(rect.left() + 25.0, rect.center().y - galley.size().y * 0.5),
            galley,
            Color32::WHITE,
        );
    }
    resp
}

fn delta_color(tokens: &ThemeTokens, delta: i128) -> Color32 {
    if delta > 0 {
        tokens.inferred
    } else if delta < 0 {
        tokens.reported
    } else {
        tokens.ink_3
    }
}

fn format_cpu_delta(tokens: &ThemeTokens, d: &CpuDelta) -> (String, Color32) {
    match d {
        CpuDelta::Paired {
            before,
            after,
            delta,
        } => {
            let col = if *delta > 0.05 {
                tokens.inferred
            } else if *delta < -0.05 {
                tokens.reported
            } else {
                tokens.ink_2
            };
            (
                format!("{before:.1}→{after:.1}% ({})", format_signed_cpu(*delta)),
                col,
            )
        }
        CpuDelta::BecameAvailable(v) => (format!("— → {v:.1}%"), tokens.ink_2),
        CpuDelta::BecameUnavailable(v) => (format!("{v:.1}% → —"), tokens.ink_3),
        CpuDelta::BothUnavailable(_) => ("—".to_string(), tokens.ink_3),
    }
}

fn format_byte_delta(tokens: &ThemeTokens, d: &ByteDelta) -> (String, Color32) {
    match d {
        ByteDelta::Paired { delta, .. } => {
            (format_signed_bytes(*delta), delta_color(tokens, *delta))
        }
        ByteDelta::BecameAvailable(v) => (format!("+{}*", format_bytes(Some(*v))), tokens.ink_2),
        ByteDelta::BecameUnavailable(v) => (format!("-{}*", format_bytes(Some(*v))), tokens.ink_3),
        ByteDelta::BothUnavailable(_) => ("—".to_string(), tokens.ink_3),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tokens_for;
    use processlens_core::{AccessStatus, ProcessKey, UnavailableReason};

    fn make_rec(pid: u32, start_ms: i64, name: &str, cpu: f32, pws: u64, ws: u64) -> ProcessRecord {
        ProcessRecord {
            key: ProcessKey {
                pid,
                creation_time_ms: Some(start_ms),
            },
            ppid: 4,
            name: name.to_string(),
            image_path: Field::Available(format!(r"C:\Users\alice\bin\{name}")),
            private_working_set_bytes: Field::Available(pws),
            working_set_bytes: Field::Available(ws),
            cpu_percent: Field::Available(cpu),
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 4,
        }
    }

    #[test]
    fn compare_view_renders_simultaneous_badges_masks_paths_and_fits_960x520() {
        let mut store = SnapshotStore::new();
        let a_recs = vec![make_rec(
            100,
            1_000,
            "svc.exe",
            1.0,
            50 * 1_024 * 1_024,
            80 * 1_024 * 1_024,
        )];
        let (a_id, _) = store
            .capture(
                "Launch".to_string(),
                1_000,
                processlens_core::SnapshotSource::LaunchBaseline,
                a_recs,
                None,
                None,
            )
            .expect("capture baseline");

        let mut b_rec = make_rec(
            100,
            1_000,
            "svc.exe",
            5.5,
            30 * 1_024 * 1_024,
            60 * 1_024 * 1_024,
        );
        b_rec.access = AccessStatus::AccessDenied;
        let mut live = BTreeMap::new();
        live.insert(b_rec.key.id(), b_rec.clone());

        let mut state = CompareState {
            baseline_id: Some(a_id),
            target: Some(CompareTarget::Live),
            ..CompareState::default()
        };
        let cmp = build_active_comparison(&store, &state, &live, 2_000, true).expect("comparison");
        assert_eq!(cmp.rows.len(), 1);
        assert!(cmp.rows[0].flags.topology_changed);
        assert!(cmp.rows[0].flags.metrics_changed);
        assert!(
            cmp.rows[0]
                .image_path_display
                .as_deref()
                .is_some_and(|p| !p.contains("alice")),
            "expected masked path, got {:?}",
            cmp.rows[0].image_path_display
        );

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let mut out = egui::FullOutput::default();
        for (width, height) in [(960.0_f32, 520.0_f32), (1360.0_f32, 880.0_f32)] {
            let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(width, height));
            state.selected_row_id = Some(cmp.rows[0].row_id.clone());
            state.renaming_id = Some(a_id);
            state.rename_draft = "Before Build".to_string();
            state.last_error = Some("Snapshot limit reached.".to_string());
            out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    let _ = render_compare(
                        ui,
                        &tokens,
                        DensitySetting::Compact,
                        &store,
                        &mut state,
                        &live,
                        2_000,
                        true,
                    );
                },
            );
            out.textures_delta.clear();
            for s in &out.shapes {
                if let egui::Shape::Text(t) = &s.shape
                    && !t.galley.job.text.is_empty()
                {
                    let visible = t.visual_bounding_rect().intersect(s.clip_rect);
                    if visible.is_positive() {
                        assert!(
                            visible.left() >= -1.0
                                && visible.top() >= -1.0
                                && visible.right() <= width + 1.0
                                && visible.bottom() <= height + 1.0,
                            "[{width}x{height}] text '{}' rect {visible:?} escaped viewport",
                            t.galley.job.text
                        );
                    }
                }
            }
            assert!(
                out.shapes.iter().any(|s| matches!(
                    &s.shape,
                    egui::Shape::Text(t) if t.galley.job.text.contains("Open Process Graph")
                )),
                "[{width}x{height}] expected Open Process Graph button visible"
            );
            assert!(
                out.shapes.iter().any(|s| matches!(
                    &s.shape,
                    egui::Shape::Text(t) if t.galley.job.text.contains("Save")
                )),
                "[{width}x{height}] expected inline rename Save button visible"
            );
        }
        let texts: Vec<&str> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if !t.galley.job.text.is_empty() => {
                    Some(t.galley.job.text.as_str())
                }
                _ => None,
            })
            .collect();
        assert!(
            texts.iter().any(|t| t.contains("ΔTopo")),
            "expected topology badge, got {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t.contains("~Met")),
            "expected metrics badge, got {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t.contains("-20.0 MB")),
            "expected signed negative PWS delta, got {texts:?}"
        );
        assert!(
            !texts.iter().any(|t| t.contains("alice")),
            "hide_sensitive must mask username in Compare view"
        );

        // Verify Win10 < 19041 missing PWS displays '—' while WS remains visible.
        let mut ws_only_a = make_rec(200, 1_000, "win10.exe", 1.0, 0, 100 * 1_024 * 1_024);
        ws_only_a.private_working_set_bytes =
            Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem);
        let mut ws_only_b = make_rec(200, 1_000, "win10.exe", 1.0, 0, 120 * 1_024 * 1_024);
        ws_only_b.private_working_set_bytes =
            Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem);
        let mut s2 = SnapshotStore::new();
        let (id2, _) = s2
            .capture(
                "A".into(),
                1_000,
                processlens_core::SnapshotSource::Live,
                vec![ws_only_a],
                None,
                None,
            )
            .expect("cap");
        let mut live2 = BTreeMap::new();
        live2.insert(ws_only_b.key.id(), ws_only_b);
        let st2 = CompareState {
            baseline_id: Some(id2),
            target: Some(CompareTarget::Live),
            ..CompareState::default()
        };
        let c2 = build_active_comparison(&s2, &st2, &live2, 2_000, false).expect("c2");
        assert_eq!(c2.summary.private_ws.paired_count, 0);
        assert_eq!(c2.summary.private_ws.excluded_unavailable_count, 1);
        assert_eq!(c2.summary.working_set.paired_count, 1);
        assert_eq!(c2.summary.working_set.net_delta_bytes, 20 * 1_024 * 1_024);
    }
}
