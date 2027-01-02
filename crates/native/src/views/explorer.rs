//! Explorer toolbar and virtualized process table view.

use std::collections::BTreeSet;

use egui::{
    Align, Color32, ComboBox, CornerRadius, FontId, Key, Layout, Margin, Modifiers, Rect, Response,
    Sense, Stroke, StrokeKind, TextEdit, UiBuilder, Vec2, pos2,
};
use egui_extras::{Column, TableBuilder, TableRow};
use processlens_core::{
    AccessStatus, DensitySetting, ExplorerCounts, FamilyRollup, Field, ProcessKey,
    ProcessMetricSeries, ProcessRecord, QuickFilter, SensitiveKind, SortColumn, SortDirection,
    TableDisplayRow, TreeRollupMap, WhyTarget, default_sort_direction, format_bytes, format_cpu,
    mask_sensitive,
};

use crate::a11y::{
    annotate_group_row, annotate_named_button, annotate_table_cell, annotate_table_container,
    annotate_table_header, annotate_table_row, annotate_toggle_button, format_process_row_summary,
};
use crate::icons::{IconName, draw_icon};
use crate::os::format_start_time_local;
use crate::theme::{ThemeTokens, semibold_font, toolbar_chip};
use crate::views::explorer_details::{
    CopiedField, ExplorerDetailsAction, SelectionState, render_explorer_details,
};

const STANDARD_INTERVALS_MS: &[u32] = &[500, 1_000, 2_000, 5_000];
const HEADER_HEIGHT: f32 = 32.0;
const CPU_BAR_MIN_THRESHOLD: f32 = 0.05;
const CPU_BAR_HIGH_THRESHOLD: f32 = 20.0;
const TREE_INDENT_STEP: f32 = 18.0;
const SPLITTER_WIDTH: f32 = 5.0;

/// Default width (in px) of the right-hand Explorer Details pane.
pub const DEFAULT_DETAIL_WIDTH: f32 = 364.0;
/// Minimum allowed width (in px) of the Explorer Details pane.
pub const MIN_DETAIL_WIDTH: f32 = 300.0;
/// Maximum allowed width (in px) of the Explorer Details pane.
pub const MAX_DETAIL_WIDTH: f32 = 480.0;
/// Width increment (in px) for `ArrowLeft`/`ArrowRight` on the focused splitter.
pub const DETAIL_WIDTH_STEP: f32 = 16.0;

struct ColumnSpec {
    key: SortColumn,
    label: &'static str,
    right_aligned: bool,
    tooltip: Option<&'static str>,
}

const COLUMNS: &[ColumnSpec] = &[
    ColumnSpec {
        key: SortColumn::Name,
        label: "Name",
        right_aligned: false,
        tooltip: None,
    },
    ColumnSpec {
        key: SortColumn::Pid,
        label: "PID",
        right_aligned: true,
        tooltip: None,
    },
    ColumnSpec {
        key: SortColumn::Ppid,
        label: "PPID",
        right_aligned: true,
        tooltip: None,
    },
    ColumnSpec {
        key: SortColumn::Cpu,
        label: "CPU %",
        right_aligned: true,
        tooltip: Some(
            "CPU is per total logical capacity; Task Manager’s overall CPU uses a different counter basis.",
        ),
    },
    ColumnSpec {
        key: SortColumn::Memory,
        label: "Memory",
        right_aligned: true,
        tooltip: Some("Private working set (falls back to working set when unavailable)."),
    },
    ColumnSpec {
        key: SortColumn::StartTime,
        label: "Start time",
        right_aligned: true,
        tooltip: None,
    },
];

/// Interactive state owned by the Explorer view across frames.
#[derive(Debug, Clone)]
pub struct ExplorerState {
    pub search_query: String,
    pub quick_filter: QuickFilter,
    pub tree_mode: bool,
    pub show_tree_totals: bool,
    pub sort_column: SortColumn,
    pub sort_direction: SortDirection,
    pub collapsed_groups: BTreeSet<String>,
    pub selected_key: Option<ProcessKey>,
    pub active_row_id: Option<String>,
    pub scroll_to_row: Option<usize>,
    pub focus_search_requested: bool,
    pub search_input_id: Option<egui::Id>,
    pub detail_width: f32,
    pub resizer_drag_start: Option<(f32, f32)>,
}

impl Default for ExplorerState {
    fn default() -> Self {
        Self {
            search_query: String::new(),
            quick_filter: QuickFilter::All,
            tree_mode: false,
            show_tree_totals: true,
            sort_column: SortColumn::Cpu,
            sort_direction: SortDirection::Desc,
            collapsed_groups: BTreeSet::new(),
            selected_key: None,
            active_row_id: None,
            scroll_to_row: None,
            focus_search_requested: false,
            search_input_id: None,
            detail_width: DEFAULT_DETAIL_WIDTH,
            resizer_drag_start: None,
        }
    }
}

/// Event produced by the Explorer view for the owning application shell.
#[derive(Debug, Clone, PartialEq)]
pub enum ExplorerAction {
    None,
    ProjectionChanged,
    SetInterval(Option<u32>),
    TogglePause,
    ManualRefresh,
    RetrySample,
    Select(ProcessRecord),
    OpenRoadmap(ProcessRecord),
    ToggleHideSensitive,
    VerifySignature(ProcessKey),
    SelectParent(ProcessKey),
    OpenWhy(WhyTarget),
    RetryDetail,
    Copy {
        field: CopiedField,
        label: &'static str,
        value: String,
    },
    Announce(String),
}

impl From<ExplorerDetailsAction> for ExplorerAction {
    fn from(value: ExplorerDetailsAction) -> Self {
        match value {
            ExplorerDetailsAction::None => ExplorerAction::None,
            ExplorerDetailsAction::OpenRoadmap(rec) => ExplorerAction::OpenRoadmap(rec),
            ExplorerDetailsAction::ToggleHideSensitive => ExplorerAction::ToggleHideSensitive,
            ExplorerDetailsAction::VerifySignature(key) => ExplorerAction::VerifySignature(key),
            ExplorerDetailsAction::SelectParent(key) => ExplorerAction::SelectParent(key),
            ExplorerDetailsAction::OpenWhy(target) => ExplorerAction::OpenWhy(target),
            ExplorerDetailsAction::RetryDetail => ExplorerAction::RetryDetail,
            ExplorerDetailsAction::Copy {
                field,
                label,
                value,
            } => ExplorerAction::Copy {
                field,
                label,
                value,
            },
        }
    }
}

/// Formats the refresh interval dropdown label, preserving custom values outside `{500, 1000, 2000, 5000}`.
pub fn format_interval_label(interval_ms: Option<u32>, paused: bool) -> String {
    if paused {
        return "Paused".to_string();
    }
    let Some(ms) = interval_ms else {
        return "Paused".to_string();
    };
    if ms.is_multiple_of(1_000) {
        format!("Refresh {} s", ms / 1_000)
    } else {
        let secs = ms as f64 / 1_000.0;
        let formatted = format!("{secs:.1}");
        format!("Refresh {} s", formatted.trim_end_matches(".0"))
    }
}

/// Returns the masked hover tooltip text for a process row.
pub fn process_row_tooltip(record: &ProcessRecord, hide_sensitive: bool) -> String {
    match &record.image_path {
        Field::Available(path) => mask_sensitive(path, SensitiveKind::Path, hide_sensitive),
        Field::Unavailable(_) => record.name.clone(),
    }
}

fn toggle_tree_row(state: &mut ExplorerState, id: &str, name: &str) -> ExplorerAction {
    let expanded = toggle_group(&mut state.collapsed_groups, id);
    state.active_row_id = Some(id.to_string());
    ExplorerAction::Announce(format!(
        "{} {name}.",
        if expanded { "Expanded" } else { "Collapsed" }
    ))
}

/// Applies keyboard navigation (`ArrowUp`/`ArrowDown` skipping group rows, `Enter`/`Space` toggling groups).
pub fn handle_explorer_key_nav(
    state: &mut ExplorerState,
    rows: &[TableDisplayRow],
    tree_mode: bool,
    key: Key,
    ctrl_held: bool,
) -> ExplorerAction {
    if rows.is_empty() {
        return ExplorerAction::None;
    }

    let current_idx = state
        .active_row_id
        .as_deref()
        .and_then(|active_id| rows.iter().position(|r| row_id(r) == active_id))
        .or_else(|| {
            state.selected_key.as_ref().and_then(|sel| {
                let sel_id = sel.id();
                rows.iter().position(|r| row_id(r) == sel_id)
            })
        });

    match key {
        Key::ArrowDown => {
            let start = current_idx.map_or(0, |i| (i + 1).min(rows.len() - 1));
            let target = (start..rows.len())
                .find(|&i| matches!(rows[i], TableDisplayRow::Process { .. }))
                .or_else(|| {
                    (0..=start)
                        .rev()
                        .find(|&i| matches!(rows[i], TableDisplayRow::Process { .. }))
                });
            if let Some(idx) = target
                && let TableDisplayRow::Process { id, record, .. } = &rows[idx]
            {
                state.selected_key = Some(record.key);
                state.active_row_id = Some(id.clone());
                state.scroll_to_row = Some(idx);
                return ExplorerAction::Select(record.clone());
            }
            ExplorerAction::None
        }
        Key::ArrowUp => {
            let start = current_idx.map_or(0, |i| i.saturating_sub(1));
            let target = (0..=start)
                .rev()
                .find(|&i| matches!(rows[i], TableDisplayRow::Process { .. }))
                .or_else(|| {
                    (start..rows.len())
                        .find(|&i| matches!(rows[i], TableDisplayRow::Process { .. }))
                });
            if let Some(idx) = target
                && let TableDisplayRow::Process { id, record, .. } = &rows[idx]
            {
                state.selected_key = Some(record.key);
                state.active_row_id = Some(id.clone());
                state.scroll_to_row = Some(idx);
                return ExplorerAction::Select(record.clone());
            }
            ExplorerAction::None
        }
        Key::Enter | Key::Space => {
            let Some(idx) = current_idx else {
                return ExplorerAction::None;
            };
            match &rows[idx] {
                TableDisplayRow::Group { id, label, .. } => {
                    let expanded = toggle_group(&mut state.collapsed_groups, id);
                    ExplorerAction::Announce(format!(
                        "{} {label}.",
                        if expanded { "Expanded" } else { "Collapsed" }
                    ))
                }
                TableDisplayRow::Process {
                    id,
                    has_children,
                    record,
                    ..
                } => {
                    if key == Key::Enter && ctrl_held {
                        ExplorerAction::OpenRoadmap(record.clone())
                    } else if tree_mode && *has_children {
                        toggle_tree_row(state, id, &record.name)
                    } else {
                        state.selected_key = Some(record.key);
                        state.active_row_id = Some(id.clone());
                        ExplorerAction::Select(record.clone())
                    }
                }
            }
        }
        _ => ExplorerAction::None,
    }
}

/// Renders the Explorer toolbar, resizable split (`ProcessTable | splitter | ExplorerDetails`), and banners.
#[allow(clippy::too_many_arguments)]
pub fn render_explorer(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    density: DensitySetting,
    state: &mut ExplorerState,
    rows: &[TableDisplayRow],
    counts: ExplorerCounts,
    selected_record: Option<&ProcessRecord>,
    selection: &SelectionState,
    selected_series: Option<&ProcessMetricSeries>,
    tree_rollups: &TreeRollupMap,
    interval_ms: Option<u32>,
    paused: bool,
    error: Option<&str>,
    hide_sensitive: bool,
) -> ExplorerAction {
    let mut action = ExplorerAction::None;
    let effective_tree_mode = state.tree_mode && state.quick_filter == QuickFilter::All;

    // Keyboard shortcuts when no text input owns focus (non-text focus must not block /, Ctrl+R, or arrows).
    let text_input_focused = ui.ctx().text_edit_focused();
    let popup_open = ui.ctx().any_popup_open();
    let any_widget_focused = ui.ctx().memory(|m| m.focused().is_some());
    if !text_input_focused && !crate::shortcuts::is_modal_open(ui.ctx()) {
        let shortcut_action = handle_shortcuts(
            ui.ctx(),
            state,
            rows,
            effective_tree_mode,
            popup_open,
            any_widget_focused,
        );
        if shortcut_action != ExplorerAction::None {
            action = shortcut_action;
        }
    }

    // Toolbar
    let toolbar_action = render_toolbar(ui, tokens, state, counts, interval_ms, paused);
    if action == ExplorerAction::None && toolbar_action != ExplorerAction::None {
        action = toolbar_action;
    }

    // Tree mode informational strip (flat mode remains completely unchanged).
    if effective_tree_mode {
        let strip_resp = egui::Frame::new()
            .fill(tokens.paper_2)
            .inner_margin(Margin::symmetric(tokens.space_3 as i8, 4))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        let totals_resp =
                            ui.checkbox(&mut state.show_tree_totals, "\u{03a3} Tree totals")
                                .on_hover_text(
                                    "Show subtle \u{03a3} family CPU and memory totals beside parent rows (individual values stay visible).",
                                );
                        annotate_toggle_button(
                            &totals_resp,
                            "Show process family tree totals",
                            state.show_tree_totals,
                        );
                        if totals_resp.changed() {
                            action = ExplorerAction::ProjectionChanged;
                        }
                        if ui.available_width() > 260.0 {
                            ui.label(
                                egui::RichText::new("Sorted inside each group")
                                    .font(FontId::proportional(tokens.text_xs))
                                    .color(tokens.ink_3),
                            );
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let info = if state.show_tree_totals && tree_rollups.is_filtered_subtotal
                            {
                                "Tree mode \u{2014} visible-family subtotals for matching processes."
                            } else {
                                "Tree mode \u{2014} parent links verified using creation times in the same snapshot."
                            };
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(info)
                                        .font(FontId::proportional(tokens.text_xs))
                                        .color(tokens.ink_3),
                                )
                                .truncate(),
                            );
                        });
                    });
                });
            });
        let r = strip_resp.response.rect;
        ui.painter()
            .hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, tokens.rule));
    }

    // Resizable vertical split: ProcessTable | 5px splitter | ExplorerDetails
    let body_rect = ui.available_rect_before_wrap();
    ui.allocate_rect(body_rect, Sense::hover());

    let detail_w = state
        .detail_width
        .clamp(MIN_DETAIL_WIDTH, MAX_DETAIL_WIDTH)
        .min((body_rect.width() - SPLITTER_WIDTH).max(0.0));
    let table_w = (body_rect.width() - SPLITTER_WIDTH - detail_w).max(0.0);
    let table_rect = Rect::from_min_size(body_rect.min, Vec2::new(table_w, body_rect.height()));
    let splitter_rect = Rect::from_min_size(
        pos2(table_rect.right(), body_rect.top()),
        Vec2::new(SPLITTER_WIDTH, body_rect.height()),
    );
    let detail_rect = Rect::from_min_size(
        pos2(splitter_rect.right(), body_rect.top()),
        Vec2::new(detail_w, body_rect.height()),
    );

    // Left pane: error / empty / virtualized process table
    ui.scope_builder(UiBuilder::new().max_rect(table_rect), |ui| {
        ui.set_clip_rect(table_rect);
        if let Some(err) = error
            && rows.is_empty()
        {
            if render_error_state(ui, tokens, err) && action == ExplorerAction::None {
                action = ExplorerAction::RetrySample;
            }
        } else if rows.is_empty() {
            if render_empty_state(ui, tokens, &state.search_query) {
                state.search_query.clear();
                state.quick_filter = QuickFilter::All;
                if action == ExplorerAction::None {
                    action = ExplorerAction::ProjectionChanged;
                }
            }
        } else {
            let table_action = render_table(
                ui,
                tokens,
                density,
                state,
                rows,
                tree_rollups,
                effective_tree_mode,
                hide_sensitive,
            );
            if action == ExplorerAction::None && table_action != ExplorerAction::None {
                action = table_action;
            }
        }
    });

    // Center 5px keyboard-resizable vertical splitter
    render_splitter(ui, tokens, splitter_rect, state);

    // Right pane: Explorer Details
    ui.scope_builder(UiBuilder::new().max_rect(detail_rect), |ui| {
        let details_action = render_explorer_details(
            ui,
            tokens,
            density,
            selected_record,
            selection,
            selected_series,
            paused,
            hide_sensitive,
        );
        if action == ExplorerAction::None && details_action != ExplorerDetailsAction::None {
            action = details_action.into();
        }
    });

    action
}

fn render_splitter(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    splitter_rect: Rect,
    state: &mut ExplorerState,
) {
    let id = egui::Id::unique("explorer_split_resizer");
    let resp = ui
        .interact(splitter_rect, id, Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    let horizontal_lock = egui::EventFilter {
        horizontal_arrows: true,
        ..Default::default()
    };
    if resp.clicked() {
        resp.request_focus();
        ui.ctx()
            .memory_mut(|m| m.set_focus_lock_filter(resp.id, horizontal_lock));
    }

    if resp.drag_started()
        && let Some(pos) = ui.ctx().pointer_latest_pos()
    {
        state.resizer_drag_start = Some((pos.x, state.detail_width));
    }
    if resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        if let (Some((start_x, start_w)), Some(pos)) =
            (state.resizer_drag_start, ui.ctx().pointer_latest_pos())
        {
            state.detail_width =
                (start_w + (start_x - pos.x)).clamp(MIN_DETAIL_WIDTH, MAX_DETAIL_WIDTH);
            ui.ctx().request_repaint();
        }
    }
    if resp.drag_stopped() {
        state.resizer_drag_start = None;
    }

    if resp.has_focus() && !ui.ctx().text_edit_focused() && !ui.ctx().any_popup_open() {
        ui.ctx()
            .memory_mut(|m| m.set_focus_lock_filter(resp.id, horizontal_lock));
        let (left, right) = ui.ctx().input_mut(|i| {
            let left = i.consume_key(egui::Modifiers::NONE, Key::ArrowLeft);
            let right = i.consume_key(egui::Modifiers::NONE, Key::ArrowRight);
            (left, right)
        });
        if left {
            state.detail_width = (state.detail_width + DETAIL_WIDTH_STEP).min(MAX_DETAIL_WIDTH);
            ui.ctx().request_repaint();
        }
        if right {
            state.detail_width = (state.detail_width - DETAIL_WIDTH_STEP).max(MIN_DETAIL_WIDTH);
            ui.ctx().request_repaint();
        }
    }

    if ui.is_rect_visible(splitter_rect) {
        let active = resp.hovered() || resp.dragged() || resp.has_focus();
        let bg = if active { tokens.paper_3 } else { tokens.paper };
        ui.painter()
            .rect_filled(splitter_rect, CornerRadius::ZERO, bg);
        let stroke_color = if resp.has_focus() {
            tokens.focus
        } else if resp.hovered() || resp.dragged() {
            tokens.signal
        } else {
            tokens.rule
        };
        let stroke_w = if active { 2.0 } else { 1.0 };
        ui.painter().vline(
            splitter_rect.center().x,
            splitter_rect.y_range(),
            Stroke::new(stroke_w, stroke_color),
        );
    }

    ui.ctx().accesskit_node_builder(resp.id, |node| {
        node.set_role(egui::accesskit::Role::Splitter);
        node.set_label("Resize details panel");
        node.set_orientation(egui::accesskit::Orientation::Vertical);
        node.set_min_numeric_value(f64::from(MIN_DETAIL_WIDTH));
        node.set_max_numeric_value(f64::from(MAX_DETAIL_WIDTH));
        node.set_numeric_value(f64::from(state.detail_width));
        node.set_numeric_value_step(f64::from(DETAIL_WIDTH_STEP));
        node.add_action(egui::accesskit::Action::Focus);
    });
}

fn handle_shortcuts(
    ctx: &egui::Context,
    state: &mut ExplorerState,
    rows: &[TableDisplayRow],
    effective_tree_mode: bool,
    popup_open: bool,
    any_widget_focused: bool,
) -> ExplorerAction {
    let (slash, ctrl_r, down, up, enter, space, ctrl_held) = ctx.input(|i| {
        let mut slash = false;
        let mut ctrl_r = false;
        let mut down = false;
        let mut up = false;
        let mut enter = false;
        let mut space = false;
        let mut ctrl_held = i.modifiers.ctrl || i.modifiers.command;
        for ev in &i.events {
            if let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = ev
            {
                let ctrl = modifiers.ctrl || modifiers.command;
                match key {
                    Key::Slash if !ctrl && !modifiers.alt && !modifiers.shift && !popup_open => {
                        slash = true;
                    }
                    Key::R if ctrl && !modifiers.alt && !popup_open => ctrl_r = true,
                    Key::ArrowDown => down = true,
                    Key::ArrowUp => up = true,
                    Key::Enter => {
                        enter = true;
                        ctrl_held |= ctrl;
                    }
                    Key::Space => space = true,
                    _ => {}
                }
            }
        }
        (slash, ctrl_r, down, up, enter, space, ctrl_held)
    });

    if ctrl_r {
        return ExplorerAction::TogglePause;
    }
    if slash {
        state.focus_search_requested = true;
        ctx.request_repaint();
        return ExplorerAction::None;
    }
    if popup_open {
        return ExplorerAction::None;
    }
    if down {
        ctx.request_repaint();
        return handle_explorer_key_nav(
            state,
            rows,
            effective_tree_mode,
            Key::ArrowDown,
            ctrl_held,
        );
    }
    if up {
        ctx.request_repaint();
        return handle_explorer_key_nav(state, rows, effective_tree_mode, Key::ArrowUp, ctrl_held);
    }
    // Avoid double-firing Space/Enter when egui already turns them into clicks on a focused control.
    if any_widget_focused {
        return ExplorerAction::None;
    }
    if enter {
        ctx.request_repaint();
        return handle_explorer_key_nav(state, rows, effective_tree_mode, Key::Enter, ctrl_held);
    }
    if space {
        ctx.request_repaint();
        return handle_explorer_key_nav(state, rows, effective_tree_mode, Key::Space, ctrl_held);
    }
    ExplorerAction::None
}

fn measure_filter_chips_width(
    ui: &egui::Ui,
    tokens: &ThemeTokens,
    filters: &[(QuickFilter, &str, Option<IconName>, Option<usize>); 4],
    gap: f32,
) -> f32 {
    let label_font = FontId::proportional(tokens.text_xs);
    let count_font = FontId::monospace(11.0);
    let mut total = 0.0;
    for (idx, &(_, label, icon, count)) in filters.iter().enumerate() {
        if idx > 0 {
            total += gap;
        }
        let label_g =
            ui.painter()
                .layout_no_wrap(label.to_string(), label_font.clone(), tokens.ink_2);
        let count_w = count.map_or(0.0, |c| {
            let g = ui
                .painter()
                .layout_no_wrap(c.to_string(), count_font.clone(), tokens.ink_2);
            5.0 + g.size().x
        });
        let icon_w = if icon.is_some() { 12.0 + 5.0 } else { 0.0 };
        total += (9.0 + icon_w + label_g.size().x + count_w + 9.0).ceil();
    }
    total
}

fn measure_toolbar_right_width(
    ui: &egui::Ui,
    tokens: &ThemeTokens,
    pause_label: &str,
    selected_label: &str,
    gap: f32,
) -> f32 {
    let spacing = ui.spacing();
    let tree_galley = ui.painter().layout_no_wrap(
        "Tree mode".to_string(),
        FontId::proportional(tokens.text_base),
        tokens.ink,
    );
    let tree_w = spacing.icon_width
        + spacing.icon_spacing
        + tree_galley.size().x
        + spacing.button_padding.x * 2.0
        + 4.0;

    let combo_galley = ui.painter().layout_no_wrap(
        selected_label.to_string(),
        FontId::proportional(tokens.text_sm),
        tokens.ink,
    );
    let combo_w = (combo_galley.size().x
        + spacing.icon_width
        + spacing.icon_spacing
        + spacing.button_padding.x * 2.0
        + 8.0)
        .max(124.0);

    let pause_galley = ui.painter().layout_no_wrap(
        pause_label.to_string(),
        semibold_font(tokens.text_sm),
        tokens.ink,
    );
    let pause_w = (10.0 + 13.0 + 6.0 + pause_galley.size().x + 10.0).ceil();
    let refresh_w = 28.0;

    tree_w + gap + combo_w + gap + pause_w + gap + refresh_w
}

fn render_toolbar_left(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    state: &mut ExplorerState,
    filters: &[(QuickFilter, &str, Option<IconName>, Option<usize>); 4],
    search_w: f32,
) -> ExplorerAction {
    let mut action = ExplorerAction::None;

    let search_frame = egui::Frame::new()
        .fill(tokens.paper)
        .stroke(Stroke::new(1.0, tokens.rule))
        .corner_radius(CornerRadius::same(tokens.radius_sm as u8))
        .inner_margin(Margin::symmetric(8, 4));
    search_frame.show(ui, |ui| {
        ui.set_width(search_w);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
            draw_icon(ui.painter(), icon_rect, IconName::Search, tokens.ink_3);

            let has_query = !state.search_query.is_empty();
            let edit_w = (ui.available_width() - if has_query { 22.0 } else { 0.0 }).max(80.0);
            let edit_resp = ui.add(
                TextEdit::singleline(&mut state.search_query)
                    .desired_width(edit_w)
                    .frame(egui::Frame::NONE)
                    .font(FontId::proportional(tokens.text_sm))
                    .hint_text("Search name, PID, path… (/)"),
            );
            ui.ctx().accesskit_node_builder(edit_resp.id, |node| {
                node.set_role(egui::accesskit::Role::SearchInput);
                node.set_label("Search processes");
            });
            state.search_input_id = Some(edit_resp.id);
            if state.focus_search_requested {
                edit_resp.request_focus();
                state.focus_search_requested = false;
            }
            if edit_resp.changed() {
                action = ExplorerAction::ProjectionChanged;
            }

            if has_query {
                let (clear_rect, clear_resp) =
                    ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
                let fg = if clear_resp.hovered() {
                    tokens.ink
                } else {
                    tokens.ink_3
                };
                draw_icon(
                    ui.painter(),
                    Rect::from_center_size(clear_rect.center(), Vec2::splat(12.0)),
                    IconName::Close,
                    fg,
                );
                annotate_named_button(&clear_resp, "Clear search");
                if clear_resp.on_hover_text("Clear search").clicked() {
                    state.search_query.clear();
                    action = ExplorerAction::ProjectionChanged;
                }
            }
        });
    });

    for &(preset, label, icon, count) in filters {
        let active = state.quick_filter == preset;
        let resp = toolbar_chip(ui, tokens, icon, label, count, active);
        annotate_toggle_button(&resp, label, active);
        if resp.clicked() && !active {
            state.quick_filter = preset;
            action = ExplorerAction::ProjectionChanged;
        }
    }

    action
}

fn render_toolbar_right(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    state: &mut ExplorerState,
    interval_ms: Option<u32>,
    paused: bool,
    pause_label: &str,
    selected_label: &str,
) -> ExplorerAction {
    let mut action = ExplorerAction::None;

    // Tree mode checkbox (auto-switches CPU sort -> StartTime Asc when enabled).
    let tree_resp = ui
        .checkbox(&mut state.tree_mode, "Tree mode")
        .on_hover_text(
            "Group processes by verified parent-child links (applies when Quick Filter is All)",
        );
    if tree_resp.changed() {
        if state.tree_mode && state.sort_column == SortColumn::Cpu {
            state.sort_column = SortColumn::StartTime;
            state.sort_direction = SortDirection::Asc;
        }
        action = ExplorerAction::ProjectionChanged;
    }

    // Refresh interval dropdown (including custom value outside {500, 1000, 2000, 5000})
    let combo_resp = ComboBox::from_id_salt("refresh_interval")
        .width(124.0)
        .selected_text(selected_label.to_string())
        .show_ui(ui, |ui| {
            for &ms in STANDARD_INTERVALS_MS {
                let is_selected = !paused && interval_ms == Some(ms);
                if ui
                    .selectable_label(is_selected, format_interval_label(Some(ms), false))
                    .clicked()
                {
                    action = ExplorerAction::SetInterval(Some(ms));
                }
            }
            if let Some(custom_ms) = interval_ms
                && !STANDARD_INTERVALS_MS.contains(&custom_ms)
            {
                let is_selected = !paused;
                if ui
                    .selectable_label(is_selected, format_interval_label(Some(custom_ms), false))
                    .clicked()
                {
                    action = ExplorerAction::SetInterval(Some(custom_ms));
                }
            }
            let is_paused_sel = paused || interval_ms.is_none();
            if ui.selectable_label(is_paused_sel, "Paused").clicked() {
                action = ExplorerAction::SetInterval(None);
            }
        })
        .response;
    ui.ctx().accesskit_node_builder(combo_resp.id, |node| {
        node.set_role(egui::accesskit::Role::ComboBox);
        node.set_label(format!("Refresh interval, {selected_label}"));
    });

    // Pause / Resume button
    let pause_icon = if paused {
        IconName::Play
    } else {
        IconName::Pause
    };
    let pause_tip = if paused {
        "Resume (Ctrl+R)"
    } else {
        "Pause (Ctrl+R)"
    };
    let pause_a11y = if paused {
        "Resume live updates"
    } else {
        "Pause live updates"
    };
    let pause_resp =
        draw_toolbar_button(ui, tokens, pause_icon, pause_label).on_hover_text(pause_tip);
    annotate_named_button(&pause_resp, pause_a11y);
    if pause_resp.clicked() {
        action = ExplorerAction::TogglePause;
    }

    // Manual refresh icon button
    let refresh_resp = draw_toolbar_icon_btn(ui, tokens, IconName::Refresh, "Sample once now");
    annotate_named_button(&refresh_resp, "Refresh process list now");
    if refresh_resp.clicked() {
        action = ExplorerAction::ManualRefresh;
    }

    action
}

fn render_toolbar(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    state: &mut ExplorerState,
    counts: ExplorerCounts,
    interval_ms: Option<u32>,
    paused: bool,
) -> ExplorerAction {
    let mut action = ExplorerAction::None;

    let frame = egui::Frame::new()
        .fill(tokens.paper_2)
        .inner_margin(Margin::symmetric(
            tokens.space_3 as i8,
            tokens.space_2 as i8,
        ));
    let frame_resp = frame.show(ui, |ui| {
        let avail_w = ui.available_width();
        let gap = tokens.space_2;
        let group_gap = tokens.space_3;
        let filters: [(QuickFilter, &str, Option<IconName>, Option<usize>); 4] = [
            (QuickFilter::All, "All", None, Some(counts.total_count)),
            (QuickFilter::ActiveCpu, "Active CPU", None, None),
            (QuickFilter::Inspectable, "Inspectable", None, None),
            (
                QuickFilter::Protected,
                "Protected",
                Some(IconName::Lock),
                (counts.restricted_count > 0).then_some(counts.restricted_count),
            ),
        ];
        let chips_w = measure_filter_chips_width(ui, tokens, &filters, gap);
        let pause_label = if paused { "Resume" } else { "Pause" };
        let selected_label = format_interval_label(interval_ms, paused);
        let right_w = measure_toolbar_right_width(ui, tokens, pause_label, &selected_label, gap);

        let search_frame_chrome = 18.0;
        let single_row_search_w = (avail_w * 0.24).clamp(180.0, 320.0);
        let single_row_left_w = single_row_search_w + search_frame_chrome + gap + chips_w;
        let single_row = single_row_left_w + group_gap + right_w <= avail_w;

        if single_row {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let row_max_x = ui.max_rect().right();
                let left_action =
                    render_toolbar_left(ui, tokens, state, &filters, single_row_search_w);
                if left_action != ExplorerAction::None {
                    action = left_action;
                }

                let min_right_x = ui.cursor().left() + (group_gap - gap).max(0.0);
                let right_start_x = (row_max_x - right_w).max(min_right_x);
                let pad = right_start_x - ui.cursor().left();
                if pad > 0.0 {
                    ui.add_space(pad);
                }

                let right_action = render_toolbar_right(
                    ui,
                    tokens,
                    state,
                    interval_ms,
                    paused,
                    pause_label,
                    &selected_label,
                );
                if action == ExplorerAction::None && right_action != ExplorerAction::None {
                    action = right_action;
                }
            });
        } else {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = gap;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    let max_search = (avail_w - chips_w - gap - search_frame_chrome).max(120.0);
                    let search_w = (avail_w * 0.36).clamp(180.0, 340.0).min(max_search);
                    let left_action = render_toolbar_left(ui, tokens, state, &filters, search_w);
                    if left_action != ExplorerAction::None {
                        action = left_action;
                    }
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    let pad = (avail_w - right_w).max(0.0);
                    if pad > 0.0 {
                        ui.add_space(pad);
                    }
                    let right_action = render_toolbar_right(
                        ui,
                        tokens,
                        state,
                        interval_ms,
                        paused,
                        pause_label,
                        &selected_label,
                    );
                    if action == ExplorerAction::None && right_action != ExplorerAction::None {
                        action = right_action;
                    }
                });
            });
        }
    });

    let rect = frame_resp.response.rect;
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, tokens.rule),
    );
    action
}

#[allow(clippy::too_many_arguments)]
fn render_table(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    density: DensitySetting,
    state: &mut ExplorerState,
    rows: &[TableDisplayRow],
    tree_rollups: &TreeRollupMap,
    effective_tree_mode: bool,
    hide_sensitive: bool,
) -> ExplorerAction {
    let mut action = ExplorerAction::None;
    let row_height = tokens.row_height(density);
    let row_inner_height = (row_height - 1.0).max(20.0);

    let table_scope = ui.scope_builder(
        UiBuilder::new()
            .id_salt("explorer_process_table_root")
            .accessibility_role(egui::accesskit::Role::Table)
            .accessibility_label("Running processes"),
        |ui| {
            let table_node_id = ui.unique_id();
            annotate_table_container(
                ui.ctx(),
                table_node_id,
                "Running processes",
                rows.len(),
                COLUMNS.len(),
            );

            ui.style_mut().visuals.table.striped = false;
            ui.style_mut().visuals.table.header_fill = tokens.paper_2;
            ui.style_mut().visuals.table.hovered_row_fill = Some(tokens.paper_hover);
            ui.style_mut().visuals.table.selected_row_fill = Some(tokens.signal_soft);
            ui.style_mut().visuals.table.row_stroke = Stroke::new(1.0, tokens.rule);
            ui.style_mut().visuals.table.header_stroke = Stroke::new(1.0, tokens.rule);
            ui.style_mut().visuals.table.column_stroke = Stroke::NONE;
            ui.style_mut().visuals.table.outer_stroke = Stroke::NONE;
            ui.style_mut().visuals.table.corner_radius = CornerRadius::ZERO;
            ui.style_mut().visuals.table.cell_margin = Margin::ZERO;

            let mut builder = TableBuilder::new(ui)
                .id_salt("explorer_process_table")
                .striped(false)
                .resizable(false)
                .sense(Sense::click())
                .cell_layout(Layout::left_to_right(Align::Center))
                .column(Column::remainder().at_least(220.0).clip(true))
                .column(Column::exact(74.0).clip(true))
                .column(Column::exact(74.0).clip(true))
                .column(Column::exact(86.0).clip(true))
                .column(Column::exact(96.0).clip(true))
                .column(Column::exact(86.0).clip(true));

            if let Some(target_row) = state.scroll_to_row.take() {
                builder = builder.scroll_to_row(target_row, None);
            }

            builder
                .header(HEADER_HEIGHT, |mut header| {
                    for col in COLUMNS {
                        let sort = (state.sort_column == col.key).then_some(state.sort_direction);
                        let mut hdr_resp = None;
                        let (_, col_resp) = header.col(|ui| {
                            hdr_resp = Some(draw_header_button(ui, tokens, col, sort));
                        });
                        col_resp.ctx.accesskit_node_builder(col_resp.id, |node| {
                            node.remove_action(egui::accesskit::Action::Click);
                        });
                        let resp = hdr_resp.expect("header button response");
                        let resp = if let Some(tip) = col.tooltip {
                            resp.on_hover_text(tip)
                        } else {
                            resp
                        };
                        annotate_table_header(&resp, col.label, sort);
                        if resp.clicked() {
                            if state.sort_column == col.key {
                                state.sort_direction = match state.sort_direction {
                                    SortDirection::Asc => SortDirection::Desc,
                                    SortDirection::Desc => SortDirection::Asc,
                                };
                            } else {
                                state.sort_column = col.key;
                                state.sort_direction = default_sort_direction(col.key);
                            }
                            let dir_text = match state.sort_direction {
                                SortDirection::Asc => "ascending",
                                SortDirection::Desc => "descending",
                            };
                            action = ExplorerAction::Announce(format!(
                                "Sorted by {}, {dir_text}.",
                                col.label
                            ));
                        }
                    }
                })
                .body(|body| {
                    let total_rows = rows.len();
                    body.rows(row_inner_height, total_rows, |mut row| {
                        let row_index = row.index();
                        let display_row = &rows[row_index];
                        let row_action = render_body_row(
                            &mut row,
                            tokens,
                            state,
                            display_row,
                            tree_rollups,
                            row_index,
                            total_rows,
                            effective_tree_mode,
                            hide_sensitive,
                        );
                        if action == ExplorerAction::None && row_action != ExplorerAction::None {
                            action = row_action;
                        }
                    });
                });
        },
    );
    let _ = table_scope;

    action
}

fn draw_header_button(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    col: &ColumnSpec,
    sort: Option<SortDirection>,
) -> Response {
    let rect = ui.max_rect();
    let response = ui.interact(
        rect,
        ui.unique_id().with(("col_hdr", col.label)),
        Sense::click(),
    );
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let active = sort.is_some();
        let bg = if hovered {
            tokens.paper_hover
        } else {
            tokens.paper_2
        };
        let fg = if active {
            tokens.signal
        } else if hovered {
            tokens.ink
        } else {
            tokens.ink_2
        };
        ui.painter().rect_filled(rect, CornerRadius::ZERO, bg);
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::ZERO,
                Stroke::new(2.0, tokens.focus),
                StrokeKind::Inside,
            );
        }

        let font = semibold_font(tokens.text_xs);
        let galley = ui.painter().layout_no_wrap(col.label.to_string(), font, fg);
        let arrow_w = if sort.is_some() { 15.0 } else { 0.0 };
        let content_w = galley.size().x + arrow_w;
        let pad_x = 10.0;
        let start_x = if col.right_aligned {
            (rect.right() - pad_x - content_w).max(rect.left() + 4.0)
        } else {
            rect.left() + pad_x
        };
        ui.painter().galley(
            pos2(start_x, rect.center().y - galley.size().y * 0.5),
            galley.clone(),
            fg,
        );
        if let Some(dir) = sort {
            let icon = match dir {
                SortDirection::Asc => IconName::ArrowUp,
                SortDirection::Desc => IconName::ArrowDown,
            };
            let arrow_rect = Rect::from_center_size(
                pos2(start_x + galley.size().x + 9.0, rect.center().y),
                Vec2::splat(11.0),
            );
            draw_icon(ui.painter(), arrow_rect, icon, fg);
        }
    }
    response
}

#[allow(clippy::too_many_arguments)]
fn render_body_row(
    row: &mut TableRow<'_, '_>,
    tokens: &ThemeTokens,
    state: &mut ExplorerState,
    display_row: &TableDisplayRow,
    tree_rollups: &TreeRollupMap,
    row_index: usize,
    total_rows: usize,
    effective_tree_mode: bool,
    hide_sensitive: bool,
) -> ExplorerAction {
    let mut action = ExplorerAction::None;

    match display_row {
        TableDisplayRow::Group {
            id,
            label,
            count,
            expanded,
        } => {
            let mut toggled = false;
            let (_, first_resp) = row.col(|ui| {
                let rect = ui.max_rect();
                if ui.is_rect_visible(rect) {
                    let bg = if ui.response().hovered() {
                        tokens.paper_hover
                    } else {
                        tokens.paper_2
                    };
                    ui.painter().rect_filled(rect, CornerRadius::ZERO, bg);
                    let mut x = rect.left() + 10.0;
                    let chev = if *expanded {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    };
                    draw_icon(
                        ui.painter(),
                        Rect::from_center_size(pos2(x + 6.5, rect.center().y), Vec2::splat(13.0)),
                        chev,
                        tokens.ink_3,
                    );
                    x += 20.0;
                    draw_icon(
                        ui.painter(),
                        Rect::from_center_size(pos2(x + 6.5, rect.center().y), Vec2::splat(13.0)),
                        IconName::Help,
                        tokens.ink_2,
                    );
                    x += 20.0;
                    let galley = ui.painter().layout_no_wrap(
                        label.clone(),
                        semibold_font(tokens.text_sm),
                        tokens.ink_2,
                    );
                    ui.painter().galley(
                        pos2(x, rect.center().y - galley.size().y * 0.5),
                        galley.clone(),
                        tokens.ink_2,
                    );
                    x += galley.size().x + 8.0;

                    let badge_text = count.to_string();
                    let b_galley = ui.painter().layout_no_wrap(
                        badge_text,
                        FontId::monospace(10.5),
                        tokens.ink_2,
                    );
                    let b_rect = Rect::from_min_size(
                        pos2(x, rect.center().y - 9.0),
                        Vec2::new(b_galley.size().x + 12.0, 18.0),
                    );
                    ui.painter().rect(
                        b_rect,
                        CornerRadius::same(9),
                        tokens.paper_3,
                        Stroke::new(1.0, tokens.rule),
                        StrokeKind::Inside,
                    );
                    ui.painter().galley(
                        pos2(
                            b_rect.left() + 6.0,
                            b_rect.center().y - b_galley.size().y * 0.5,
                        ),
                        b_galley,
                        tokens.ink_2,
                    );
                }
            });
            toggled |= first_resp.clicked();
            for col_idx in 1..COLUMNS.len() {
                let (_, cell_resp) = row.col(|ui| {
                    let rect = ui.max_rect();
                    if ui.is_rect_visible(rect) {
                        ui.painter()
                            .rect_filled(rect, CornerRadius::ZERO, tokens.paper_2);
                    }
                });
                toggled |= cell_resp.clicked();
                annotate_table_cell(&cell_resp, row_index, col_idx, "");
                // Empty spacer cells on group rows must not advertise an unlabeled Click action.
                cell_resp.ctx.accesskit_node_builder(cell_resp.id, |node| {
                    node.remove_action(egui::accesskit::Action::Click);
                });
            }

            let row_resp = row.response();
            annotate_group_row(
                &row_resp,
                row_index,
                total_rows,
                *expanded,
                &format!("{label}, {count} processes"),
            );
            if toggled || row_resp.clicked() {
                state.active_row_id = Some(id.clone());
                let now_expanded = toggle_group(&mut state.collapsed_groups, id);
                action = ExplorerAction::Announce(format!(
                    "{} {label}.",
                    if now_expanded {
                        "Expanded"
                    } else {
                        "Collapsed"
                    }
                ));
            }
        }
        TableDisplayRow::Process {
            id,
            depth,
            has_children,
            expanded,
            record,
        } => {
            let selected = state.selected_key.as_ref().is_some_and(|k| k.id() == *id);
            row.set_selected(selected);

            let cpu_val = match record.cpu_percent {
                Field::Available(v) if v.is_finite() => Some(v),
                _ => None,
            };
            let mem_val = memory_bytes(record);
            let cpu_text = format_cpu(cpu_val);
            let mem_text = format_bytes(mem_val);
            let start_text = format_start_time_local(record.key.creation_time_ms);
            let access_denied = record.access == AccessStatus::AccessDenied;
            let tooltip_text = process_row_tooltip(record, hide_sensitive);
            let family_rollup = (effective_tree_mode && state.show_tree_totals && *has_children)
                .then(|| tree_rollups.get(id))
                .flatten()
                .filter(|r| r.has_descendants());
            let rollup_tooltip = family_rollup.map(format_rollup_tooltip);

            let mut chevron_clicked = false;
            let mut chevron_has_focus = false;
            let mut row_clicked = false;
            let mut row_double_clicked = false;

            // Col 0: Name (+ tree guides, chevron, lock icon, masked hover tooltip)
            // TableRow::col already creates the cell Ui with Sense::click(); paint directly inside
            // ui.max_rect() so no duplicate inner clickable AccessKit node overlaps the row.
            let (_, name_resp) = row.col(|ui| {
                let rect = ui.max_rect();
                if ui.is_rect_visible(rect) {
                    let painter = ui.painter();
                    if selected {
                        let accent =
                            Rect::from_min_size(rect.left_top(), Vec2::new(2.0, rect.height()));
                        painter.rect_filled(accent, CornerRadius::ZERO, tokens.signal);
                    }

                    if effective_tree_mode && *depth > 0 {
                        for lvl in 0..*depth {
                            let gx = rect.left() + 15.0 + lvl as f32 * TREE_INDENT_STEP;
                            painter.vline(gx, rect.y_range(), Stroke::new(1.0, tokens.rule_strong));
                        }
                    }

                    let mut x = rect.left() + 10.0 + *depth as f32 * TREE_INDENT_STEP;
                    if effective_tree_mode {
                        if *has_children {
                            let chev_rect = Rect::from_center_size(
                                pos2(x + 9.0, rect.center().y),
                                Vec2::splat(18.0),
                            );
                            let chev_resp = ui.interact(
                                chev_rect,
                                ui.scope_id().with(("chev", id.as_str())),
                                Sense::click(),
                            );
                            if chev_resp.hovered() {
                                painter.rect_filled(
                                    chev_rect,
                                    CornerRadius::same(tokens.radius_xs as u8),
                                    tokens.paper_3,
                                );
                            }
                            let icon = if *expanded {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            };
                            draw_icon(
                                painter,
                                Rect::from_center_size(chev_rect.center(), Vec2::splat(13.0)),
                                icon,
                                if chev_resp.hovered() {
                                    tokens.ink
                                } else {
                                    tokens.ink_3
                                },
                            );
                            annotate_named_button(
                                &chev_resp,
                                &if *expanded {
                                    format!("Collapse {}", record.name)
                                } else {
                                    format!("Expand {}", record.name)
                                },
                            );
                            chevron_has_focus = chev_resp.has_focus();
                            if chev_resp.clicked() {
                                chevron_clicked = true;
                            }
                        }
                        x += 22.0;
                    }

                    let lock_reserve = if access_denied { 22.0 } else { 0.0 };
                    let avail_after_x = (rect.right() - x - 10.0).max(20.0);
                    let mut badge_reserve = 0.0_f32;
                    let mut badge_galley_opt: Option<(
                        std::sync::Arc<egui::Galley>,
                        Color32,
                        Color32,
                        Color32,
                    )> = None;
                    if let Some(rollup) = family_rollup {
                        let min_name_w = 68.0;
                        let max_badge_w =
                            (avail_after_x - lock_reserve - min_name_w - 8.0).max(0.0);
                        let badge_font = FontId::monospace(10.5);
                        let (fg, bg, border) = if !*expanded {
                            (tokens.ink_2, tokens.paper_3, tokens.rule_strong)
                        } else {
                            (tokens.ink_3, tokens.paper_2, tokens.rule)
                        };
                        for candidate in rollup_badge_candidates(rollup) {
                            let g = painter.layout_no_wrap(candidate, badge_font.clone(), fg);
                            let pill_w = g.size().x + 10.0;
                            if pill_w <= max_badge_w {
                                badge_reserve = pill_w + 8.0;
                                badge_galley_opt = Some((g, fg, bg, border));
                                break;
                            }
                        }
                    }

                    let name_max_w = (avail_after_x - lock_reserve - badge_reserve).max(20.0);
                    let fg = if access_denied {
                        tokens.ink_2
                    } else {
                        tokens.ink
                    };
                    let name_font = semibold_font(tokens.text_sm);
                    let truncated = truncate_name(ui, &record.name, &name_font, name_max_w);
                    let name_galley = painter.layout_no_wrap(truncated, name_font, fg);
                    painter.galley(
                        pos2(x, rect.center().y - name_galley.size().y * 0.5),
                        name_galley.clone(),
                        fg,
                    );
                    if access_denied {
                        let lock_x = (x + name_galley.size().x + 8.0)
                            .min(rect.right() - 16.0 - badge_reserve);
                        let lock_rect = Rect::from_center_size(
                            pos2(lock_x, rect.center().y),
                            Vec2::splat(12.0),
                        );
                        draw_icon(painter, lock_rect, IconName::Lock, tokens.unavailable);
                    }
                    if let Some((b_galley, b_fg, b_bg, b_border)) = badge_galley_opt {
                        let pill_w = b_galley.size().x + 10.0;
                        let pill_rect = Rect::from_min_size(
                            pos2(rect.right() - 8.0 - pill_w, rect.center().y - 8.5),
                            Vec2::new(pill_w, 17.0),
                        );
                        painter.rect(
                            pill_rect,
                            CornerRadius::same(4),
                            b_bg,
                            Stroke::new(1.0, b_border),
                            StrokeKind::Inside,
                        );
                        painter.galley(
                            pos2(
                                pill_rect.left() + 5.0,
                                pill_rect.center().y - b_galley.size().y * 0.5,
                            ),
                            b_galley,
                            b_fg,
                        );
                    }
                }
            });
            let name_tip = {
                let mut t = if access_denied {
                    format!(
                        "{tooltip_text}\nLimited visibility — access denied or protected process"
                    )
                } else {
                    tooltip_text
                };
                if let Some(rtip) = &rollup_tooltip {
                    t.push_str("\n\n");
                    t.push_str(rtip);
                }
                t
            };
            let name_resp = name_resp.on_hover_text(name_tip);
            row_double_clicked |= name_resp.double_clicked();
            row_clicked |= name_resp.clicked();

            // Col 1: PID
            let (_, pid_resp) = row.col(|ui| {
                draw_right_mono_cell(ui, &record.key.pid.to_string(), tokens.ink_3, tokens);
            });
            row_double_clicked |= pid_resp.double_clicked();
            row_clicked |= pid_resp.clicked();
            annotate_table_cell(&pid_resp, row_index, 1, &record.key.pid.to_string());

            // Col 2: PPID
            let (_, ppid_resp) = row.col(|ui| {
                draw_right_mono_cell(ui, &record.ppid.to_string(), tokens.ink_3, tokens);
            });
            row_double_clicked |= ppid_resp.double_clicked();
            row_clicked |= ppid_resp.clicked();
            annotate_table_cell(&ppid_resp, row_index, 2, &record.ppid.to_string());

            // Col 3: CPU % with inline right-anchored bar (> 0.05%, high >= 20%)
            let (_, cpu_resp) = row.col(|ui| {
                let rect = ui.max_rect();
                if ui.is_rect_visible(rect) {
                    if let Some(val) = cpu_val
                        && val > CPU_BAR_MIN_THRESHOLD
                    {
                        let frac = (val / 100.0).clamp(0.0, 1.0);
                        let bar_w = (rect.width() * frac).max(1.0);
                        let bar_rect = Rect::from_min_max(
                            pos2(rect.right() - bar_w, rect.top() + 2.0),
                            pos2(rect.right(), rect.bottom() - 2.0),
                        );
                        let bar_fill = if val >= CPU_BAR_HIGH_THRESHOLD {
                            tokens.cpu_bar_high
                        } else {
                            tokens.cpu_bar
                        };
                        ui.painter().rect_filled(
                            bar_rect,
                            CornerRadius {
                                nw: 2,
                                sw: 2,
                                ne: 0,
                                se: 0,
                            },
                            bar_fill,
                        );
                    }
                    let galley = ui.painter().layout_no_wrap(
                        cpu_text.clone(),
                        FontId::monospace(tokens.text_sm),
                        tokens.ink,
                    );
                    ui.painter().galley(
                        pos2(
                            rect.right() - 10.0 - galley.size().x,
                            rect.center().y - galley.size().y * 0.5,
                        ),
                        galley,
                        tokens.ink,
                    );
                }
            });
            let cpu_tip = match &rollup_tooltip {
                Some(rtip) => format!("CPU is per total logical capacity\n\n{rtip}"),
                None => "CPU is per total logical capacity".to_string(),
            };
            let cpu_resp = cpu_resp.on_hover_text(cpu_tip);
            row_double_clicked |= cpu_resp.double_clicked();
            row_clicked |= cpu_resp.clicked();
            annotate_table_cell(&cpu_resp, row_index, 3, &cpu_text);

            // Col 4: Memory
            let mem_tip = {
                let base = match record.private_working_set_bytes {
                    Field::Available(_) => "Private working set",
                    Field::Unavailable(_) => "Working set",
                };
                match &rollup_tooltip {
                    Some(rtip) => format!("{base}\n\n{rtip}"),
                    None => base.to_string(),
                }
            };
            let (_, mem_resp) = row.col(|ui| {
                draw_right_mono_cell(ui, &mem_text, tokens.ink, tokens);
            });
            let mem_resp = mem_resp.on_hover_text(mem_tip);
            row_double_clicked |= mem_resp.double_clicked();
            row_clicked |= mem_resp.clicked();
            annotate_table_cell(&mem_resp, row_index, 4, &mem_text);

            // Col 5: Start time
            let (_, start_resp) = row.col(|ui| {
                draw_right_mono_cell(ui, &start_text, tokens.ink_3, tokens);
            });
            row_double_clicked |= start_resp.double_clicked();
            row_clicked |= start_resp.clicked();
            annotate_table_cell(&start_resp, row_index, 5, &start_text);

            let row_resp = row.response();
            let mut summary = format_process_row_summary(
                &record.name,
                record.key.pid,
                record.ppid,
                &cpu_text,
                &mem_text,
                &start_text,
                access_denied,
                selected,
            );
            if let Some(rollup) = family_rollup {
                summary.push_str(&format_rollup_a11y_suffix(rollup));
            }
            // TableRow::response() carries column 0's node ID, so patching it as Role::Row
            // keeps the full readable process summary without overwriting it with Role::Cell.
            annotate_table_row(&row_resp, row_index, total_rows, selected, &summary);

            let row_has_focus = row_resp.has_focus()
                || pid_resp.has_focus()
                || ppid_resp.has_focus()
                || cpu_resp.has_focus()
                || mem_resp.has_focus()
                || start_resp.has_focus();
            let row_tree_toggle_key = effective_tree_mode
                && *has_children
                && row_has_focus
                && !chevron_has_focus
                && !row_resp.ctx.text_edit_focused()
                && !crate::shortcuts::is_modal_open(&row_resp.ctx)
                && !row_resp.ctx.any_popup_open()
                && row_resp.ctx.input_mut(|i| {
                    i.consume_key(Modifiers::NONE, Key::Enter)
                        || i.consume_key(Modifiers::NONE, Key::Space)
                });

            if chevron_clicked || row_tree_toggle_key {
                action = toggle_tree_row(state, id, &record.name);
            } else if row_double_clicked {
                state.selected_key = Some(record.key);
                state.active_row_id = Some(id.clone());
                action = ExplorerAction::OpenRoadmap(record.clone());
            } else if row_clicked {
                state.selected_key = Some(record.key);
                state.active_row_id = Some(id.clone());
                action = ExplorerAction::Select(record.clone());
                row_resp.ctx.request_repaint();
            }
        }
    }

    action
}

fn draw_right_mono_cell(ui: &mut egui::Ui, text: &str, color: Color32, tokens: &ThemeTokens) {
    let rect = ui.max_rect();
    if ui.is_rect_visible(rect) {
        let galley =
            ui.painter()
                .layout_no_wrap(text.to_string(), FontId::monospace(tokens.text_sm), color);
        ui.painter().galley(
            pos2(
                rect.right() - 10.0 - galley.size().x,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            color,
        );
    }
}

fn draw_toolbar_button(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    icon: IconName,
    label: &str,
) -> Response {
    let font = semibold_font(tokens.text_sm);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, tokens.ink);
    let w = (10.0 + 13.0 + 6.0 + galley.size().x + 10.0).ceil();
    let h = 28.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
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
        let icon_rect =
            Rect::from_center_size(pos2(rect.left() + 16.5, rect.center().y), Vec2::splat(13.0));
        draw_icon(ui.painter(), icon_rect, icon, tokens.ink);
        ui.painter().galley(
            pos2(rect.left() + 29.0, rect.center().y - galley.size().y * 0.5),
            galley,
            tokens.ink,
        );
    }
    resp
}

fn draw_toolbar_icon_btn(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    icon: IconName,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let bg = if hovered {
            tokens.paper_hover
        } else {
            Color32::TRANSPARENT
        };
        let fg = if hovered { tokens.ink } else { tokens.ink_2 };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(tokens.radius_sm as u8), bg);
        draw_icon(
            ui.painter(),
            Rect::from_center_size(rect.center(), Vec2::splat(15.0)),
            icon,
            fg,
        );
    }
    resp.on_hover_text(tooltip)
}

fn render_error_state(ui: &mut egui::Ui, tokens: &ThemeTokens, error: &str) -> bool {
    let mut retry = false;
    ui.vertical_centered(|ui| {
        ui.add_space(72.0);
        let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
        draw_icon(ui.painter(), icon_rect, IconName::Alert, tokens.danger);
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new("ProcessLens could not read the process list.")
                .font(semibold_font(tokens.text_md))
                .color(tokens.ink),
        );
        ui.label(
            egui::RichText::new(error)
                .font(FontId::proportional(tokens.text_sm))
                .color(tokens.ink_2),
        );
        ui.add_space(8.0);
        if ui.button("Try again").clicked() {
            retry = true;
        }
    });
    retry
}

fn render_empty_state(ui: &mut egui::Ui, tokens: &ThemeTokens, query: &str) -> bool {
    let mut clear = false;
    ui.vertical_centered(|ui| {
        ui.add_space(72.0);
        let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
        draw_icon(ui.painter(), icon_rect, IconName::Search, tokens.ink_3);
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new("No processes match.")
                .font(semibold_font(tokens.text_md))
                .color(tokens.ink),
        );
        if !query.trim().is_empty() {
            ui.label(
                egui::RichText::new(format!("Nothing matched “{}”.", query.trim()))
                    .font(FontId::proportional(tokens.text_sm))
                    .color(tokens.ink_2),
            );
            ui.add_space(8.0);
            if ui.button("Clear search").clicked() {
                clear = true;
            }
        }
    });
    clear
}

fn toggle_group(collapsed: &mut BTreeSet<String>, id: &str) -> bool {
    if collapsed.remove(id) {
        true
    } else {
        collapsed.insert(id.to_string());
        false
    }
}

fn row_id(row: &TableDisplayRow) -> &str {
    match row {
        TableDisplayRow::Process { id, .. } | TableDisplayRow::Group { id, .. } => id.as_str(),
    }
}

fn memory_bytes(record: &ProcessRecord) -> Option<u64> {
    match record.private_working_set_bytes {
        Field::Available(v) => Some(v),
        Field::Unavailable(_) => match record.working_set_bytes {
            Field::Available(v) => Some(v),
            Field::Unavailable(_) => None,
        },
    }
}

fn truncate_name(ui: &egui::Ui, text: &str, font: &FontId, max_width: f32) -> String {
    let full = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE);
    if full.size().x <= max_width {
        return text.to_string();
    }
    let ellipsis = "…";
    let mut out = String::new();
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        candidate.push_str(ellipsis);
        if ui
            .painter()
            .layout_no_wrap(candidate, font.clone(), Color32::WHITE)
            .size()
            .x
            > max_width
        {
            break;
        }
        out.push(ch);
    }
    out.push_str(ellipsis);
    out
}

fn rollup_badge_candidates(r: &FamilyRollup) -> Vec<String> {
    let prefix = if r.is_filtered_subtotal { "vis " } else { "" };
    if r.cpu_available_count == 0
        && r.private_ws_available_count == 0
        && r.working_set_available_count == 0
    {
        return vec![
            format!("\u{03a3} {prefix}{} \u{00b7} unavailable", r.member_count),
            format!("\u{03a3} {prefix}{}*", r.member_count),
        ];
    }
    let cpu_str = if r.cpu_available_count > 0 {
        let star = if r.cpu_incomplete() { "*" } else { "" };
        format!("{}{star}", format_cpu(Some(r.cpu_sum as f32)))
    } else {
        "\u{2014}*".to_string()
    };
    let (mem_basis, mem_str) = if r.private_ws_available_count > 0 {
        let star = if r.private_ws_incomplete() { "*" } else { "" };
        (
            "PWS ",
            format!("{}{star}", format_bytes(Some(r.private_ws_sum_bytes))),
        )
    } else if r.working_set_available_count > 0 {
        let star = if r.working_set_incomplete() { "*" } else { "" };
        (
            "WS ",
            format!("{}{star}", format_bytes(Some(r.working_set_sum_bytes))),
        )
    } else {
        ("", "\u{2014}*".to_string())
    };
    let any_star = if r.any_incomplete() { "*" } else { "" };
    vec![
        format!(
            "\u{03a3} {prefix}{} \u{00b7} {cpu_str} \u{00b7} {mem_basis}{mem_str}",
            r.member_count
        ),
        format!("\u{03a3} {prefix}{cpu_str} \u{00b7} {mem_str}"),
        format!("\u{03a3} {prefix}{}{any_star}", r.member_count),
    ]
}

fn format_rollup_tooltip(r: &FamilyRollup) -> String {
    let heading = if r.is_filtered_subtotal {
        format!(
            "Visible-family subtotal ({} matching: this + {} visible descendants)",
            r.member_count, r.descendant_count
        )
    } else {
        format!(
            "Family total ({} processes: this + {} descendants)",
            r.member_count, r.descendant_count
        )
    };
    let cpu_line = if r.cpu_available_count == 0 {
        format!("CPU: Unavailable ({} processes)", r.cpu_unavailable_count)
    } else if r.cpu_incomplete() {
        format!(
            "CPU: {} ({} unavailable \u{2014} incomplete)",
            format_cpu(Some(r.cpu_sum as f32)),
            r.cpu_unavailable_count
        )
    } else {
        format!("CPU: {}", format_cpu(Some(r.cpu_sum as f32)))
    };
    let pws_line = if r.private_ws_available_count == 0 {
        format!(
            "Private WS: Unavailable ({} processes)",
            r.private_ws_unavailable_count
        )
    } else if r.private_ws_incomplete() {
        format!(
            "Private WS: {} ({} unavailable \u{2014} incomplete)",
            format_bytes(Some(r.private_ws_sum_bytes)),
            r.private_ws_unavailable_count
        )
    } else {
        format!("Private WS: {}", format_bytes(Some(r.private_ws_sum_bytes)))
    };
    let ws_line = if r.working_set_available_count == 0 {
        format!(
            "Working Set: Unavailable ({} processes)",
            r.working_set_unavailable_count
        )
    } else if r.working_set_incomplete() {
        format!(
            "Working Set: {} ({} unavailable \u{2014} incomplete)",
            format_bytes(Some(r.working_set_sum_bytes)),
            r.working_set_unavailable_count
        )
    } else {
        format!(
            "Working Set: {}",
            format_bytes(Some(r.working_set_sum_bytes))
        )
    };
    format!("{heading}\n{cpu_line}\n{pws_line}\n{ws_line}")
}

fn format_rollup_a11y_suffix(r: &FamilyRollup) -> String {
    let kind = if r.is_filtered_subtotal {
        "visible-family subtotal"
    } else {
        "family total"
    };
    let cpu = if r.cpu_available_count > 0 {
        format_cpu(Some(r.cpu_sum as f32))
    } else {
        "unavailable".to_string()
    };
    let mem = if r.private_ws_available_count > 0 {
        format!("Private WS {}", format_bytes(Some(r.private_ws_sum_bytes)))
    } else if r.working_set_available_count > 0 {
        format!(
            "Working Set {}",
            format_bytes(Some(r.working_set_sum_bytes))
        )
    } else {
        "memory unavailable".to_string()
    };
    let inc = if r.any_incomplete() {
        ", incomplete"
    } else {
        ""
    };
    format!(
        ", {kind} {} processes, CPU {cpu}, {mem}{inc}",
        r.member_count
    )
}

#[cfg(test)]
mod tests {
    use egui::accesskit;
    use processlens_core::{ORPHAN_GROUP_ID, UnavailableReason};

    use crate::theme::tokens_for;

    use super::*;

    fn make_proc(pid: u32, ppid: u32, name: &str, path: &str, cpu: f32) -> ProcessRecord {
        ProcessRecord {
            key: ProcessKey {
                pid,
                creation_time_ms: Some(1_700_000_000_000 + i64::from(pid)),
            },
            ppid,
            name: name.to_string(),
            image_path: Field::Available(path.to_string()),
            private_working_set_bytes: Field::Available(32 * 1024 * 1024),
            working_set_bytes: Field::Available(48 * 1024 * 1024),
            cpu_percent: Field::Available(cpu),
            access: if pid == 4 {
                AccessStatus::AccessDenied
            } else {
                AccessStatus::Accessible
            },
            identity_verified: pid != 4,
            thread_count: 8,
        }
    }

    #[test]
    fn explorer_custom_interval_renders_in_dropdown_state() {
        assert_eq!(format_interval_label(Some(10_000), false), "Refresh 10 s");
        assert_eq!(format_interval_label(Some(500), false), "Refresh 0.5 s");
        assert_eq!(format_interval_label(Some(1_000), false), "Refresh 1 s");
        assert_eq!(format_interval_label(Some(2_000), false), "Refresh 2 s");
        assert_eq!(format_interval_label(Some(5_000), false), "Refresh 5 s");
        assert_eq!(format_interval_label(Some(10_000), true), "Paused");
        assert_eq!(format_interval_label(None, false), "Paused");

        // Verify the rendered ComboBox carries the custom label in AccessKit.
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let mut state = ExplorerState::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    pos2(0.0, 0.0),
                    Vec2::new(1360.0, 880.0),
                )),
                ..Default::default()
            },
            |ui| {
                render_explorer(
                    ui,
                    &tokens,
                    DensitySetting::Compact,
                    &mut state,
                    &[],
                    ExplorerCounts::default(),
                    None,
                    &SelectionState::default(),
                    None,
                    &TreeRollupMap::default(),
                    Some(10_000),
                    false,
                    None,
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
        assert!(
            update.nodes.iter().any(|(_, n)| {
                n.role() == accesskit::Role::ComboBox
                    && n.label().is_some_and(|l| l.contains("Refresh 10 s"))
            }),
            "expected ComboBox with 'Refresh 10 s' label in AccessKit tree"
        );
    }

    #[test]
    fn explorer_keyboard_skips_groups_and_toggles_collapse() {
        let p1 = make_proc(100, 0, "init.exe", r"C:\Windows\init.exe", 1.2);
        let p2 = make_proc(200, 9999, "orphan.exe", r"C:\Temp\orphan.exe", 2.5);
        let rows = vec![
            TableDisplayRow::Process {
                id: p1.key.id(),
                depth: 0,
                has_children: false,
                expanded: true,
                record: p1.clone(),
            },
            TableDisplayRow::Group {
                id: ORPHAN_GROUP_ID.to_string(),
                label: "Parent exited or unknown".to_string(),
                count: 1,
                expanded: true,
            },
            TableDisplayRow::Process {
                id: p2.key.id(),
                depth: 1,
                has_children: false,
                expanded: true,
                record: p2.clone(),
            },
        ];

        let mut state = ExplorerState {
            selected_key: Some(p1.key),
            active_row_id: Some(p1.key.id()),
            tree_mode: true,
            ..Default::default()
        };

        handle_explorer_key_nav(&mut state, &rows, true, Key::ArrowDown, false);
        assert_eq!(
            state.selected_key,
            Some(p2.key),
            "ArrowDown must skip group row"
        );
        assert_eq!(state.scroll_to_row, Some(2));

        handle_explorer_key_nav(&mut state, &rows, true, Key::ArrowUp, false);
        assert_eq!(
            state.selected_key,
            Some(p1.key),
            "ArrowUp must skip group row"
        );
        assert_eq!(state.scroll_to_row, Some(0));

        // Focusing a group row and pressing Enter/Space toggles collapse and announces state.
        state.active_row_id = Some(ORPHAN_GROUP_ID.to_string());
        assert_eq!(
            handle_explorer_key_nav(&mut state, &rows, true, Key::Enter, false),
            ExplorerAction::Announce("Collapsed Parent exited or unknown.".to_string())
        );
        assert!(state.collapsed_groups.contains(ORPHAN_GROUP_ID));
        assert_eq!(
            handle_explorer_key_nav(&mut state, &rows, true, Key::Space, false),
            ExplorerAction::Announce("Expanded Parent exited or unknown.".to_string())
        );
        assert!(!state.collapsed_groups.contains(ORPHAN_GROUP_ID));
    }

    #[test]
    fn explorer_masked_tooltip_hides_full_path() {
        let proc_rec = make_proc(
            300,
            4,
            "secret.exe",
            r"C:\Users\alice\Private\secret.exe",
            4.2,
        );
        assert_eq!(
            process_row_tooltip(&proc_rec, false),
            r"C:\Users\alice\Private\secret.exe"
        );
        assert_eq!(process_row_tooltip(&proc_rec, true), r"…\secret.exe");

        let denied = ProcessRecord {
            image_path: Field::Unavailable(UnavailableReason::AccessDenied),
            ..proc_rec
        };
        assert_eq!(process_row_tooltip(&denied, true), "secret.exe");
    }

    #[test]
    fn explorer_table_emits_accesskit_table_headers_and_rows() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let p1 = make_proc(100, 4, "explorer.exe", r"C:\Windows\explorer.exe", 24.5);
        let p2 = make_proc(4, 0, "System", "", 0.3);
        let rows = vec![
            TableDisplayRow::Process {
                id: p1.key.id(),
                depth: 0,
                has_children: false,
                expanded: true,
                record: p1.clone(),
            },
            TableDisplayRow::Process {
                id: p2.key.id(),
                depth: 0,
                has_children: false,
                expanded: true,
                record: p2,
            },
        ];
        let mut state = ExplorerState {
            selected_key: Some(p1.key),
            active_row_id: Some(p1.key.id()),
            ..Default::default()
        };

        let run_frame = |ctx: &egui::Context, state: &mut ExplorerState| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        pos2(0.0, 0.0),
                        Vec2::new(1360.0, 880.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    render_explorer(
                        ui,
                        &tokens,
                        DensitySetting::Compact,
                        state,
                        &rows,
                        ExplorerCounts {
                            total_count: 2,
                            restricted_count: 1,
                        },
                        None,
                        &SelectionState::default(),
                        None,
                        &TreeRollupMap::default(),
                        Some(1_000),
                        false,
                        None,
                        true,
                    );
                },
            );
            out.textures_delta.clear();
            out
        };

        // First pass sizes table columns; second pass has settled widths and full visible rows.
        let _ = run_frame(&ctx, &mut state);
        let out = run_frame(&ctx, &mut state);
        let update = out
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit update");

        assert!(
            update.nodes.iter().any(|(_, n)| {
                n.role() == accesskit::Role::Table
                    && n.label() == Some("Running processes")
                    && n.row_count() == Some(2)
                    && n.column_count() == Some(6)
            }),
            "expected Table node with row_count=2, column_count=6"
        );
        let header_count = update
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == accesskit::Role::ColumnHeader)
            .count();
        assert_eq!(header_count, 6, "expected 6 ColumnHeader nodes");

        let row_count = update
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == accesskit::Role::Row)
            .count();
        assert_eq!(row_count, 2, "expected 2 Row nodes");

        let cell_count = update
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == accesskit::Role::Cell)
            .count();
        assert_eq!(
            cell_count, 10,
            "expected 5 annotated Cell nodes per row (cols 1..=5)"
        );

        // Verify there are no unlabeled duplicate clickable nodes nested under the table.
        let table_node_id = update
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == accesskit::Role::Table && n.label() == Some("Running processes")
            })
            .map(|(id, _)| *id)
            .expect("table node id");
        let node_map: std::collections::HashMap<_, _> =
            update.nodes.iter().map(|(id, n)| (*id, n)).collect();
        let mut stack = vec![table_node_id];
        let mut unlabeled_clickable = Vec::new();
        while let Some(id) = stack.pop() {
            if let Some(node) = node_map.get(&id) {
                if id != table_node_id
                    && node.supports_action(accesskit::Action::Click)
                    && node.label().is_none_or(|l| l.is_empty())
                {
                    unlabeled_clickable.push((id, node.role()));
                }
                for &child_id in node.children() {
                    stack.push(child_id);
                }
            }
        }
        assert!(
            unlabeled_clickable.is_empty(),
            "found unlabeled duplicate clickable nodes under table: {unlabeled_clickable:?}"
        );

        let cpu_hdr = update
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::ColumnHeader && n.label() == Some("CPU %"))
            .map(|(_, n)| n)
            .expect("CPU % header");
        assert_eq!(
            cpu_hdr.sort_direction(),
            Some(accesskit::SortDirection::Descending)
        );

        let selected_row = update
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::Row && n.is_selected() == Some(true))
            .map(|(_, n)| n)
            .expect("selected Row node");
        let summary = selected_row.label().expect("row summary");
        for token in ["explorer.exe", "100", "4", "24.5%"] {
            assert!(
                summary.contains(token),
                "expected row summary '{summary}' to contain '{token}'"
            );
        }
    }

    fn find_bounds_by_label(out: &egui::FullOutput, label_pred: impl Fn(&str) -> bool) -> Rect {
        let update = out
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit update");
        let bounds = update
            .nodes
            .iter()
            .find(|(_, n)| n.label().is_some_and(&label_pred))
            .and_then(|(_, n)| n.bounds())
            .expect("control bounds in accesskit tree");
        Rect::from_min_max(
            pos2(bounds.x0 as f32, bounds.y0 as f32),
            pos2(bounds.x1 as f32, bounds.y1 as f32),
        )
    }

    fn click_events(pos: egui::Pos2) -> Vec<egui::Event> {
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
        ]
    }

    #[test]
    fn shortcuts_work_after_button_focus_not_blocked_by_non_text() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let p1 = make_proc(100, 4, "alpha.exe", r"C:\Windows\alpha.exe", 5.0);
        let p2 = make_proc(200, 4, "beta.exe", r"C:\Windows\beta.exe", 3.0);
        let rows = vec![
            TableDisplayRow::Process {
                id: p1.key.id(),
                depth: 0,
                has_children: false,
                expanded: true,
                record: p1.clone(),
            },
            TableDisplayRow::Process {
                id: p2.key.id(),
                depth: 0,
                has_children: false,
                expanded: true,
                record: p2.clone(),
            },
        ];
        let mut state = ExplorerState {
            selected_key: Some(p1.key),
            active_row_id: Some(p1.key.id()),
            ..Default::default()
        };
        let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(1360.0, 880.0));
        let counts = ExplorerCounts {
            total_count: 2,
            restricted_count: 0,
        };

        let run = |state: &mut ExplorerState, events: Vec<egui::Event>| {
            let mut action = ExplorerAction::None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    action = render_explorer(
                        ui,
                        &tokens,
                        DensitySetting::Compact,
                        state,
                        &rows,
                        counts,
                        None,
                        &SelectionState::default(),
                        None,
                        &TreeRollupMap::default(),
                        Some(1_000),
                        false,
                        None,
                        false,
                    );
                },
            );
            out.textures_delta.clear();
            (action, out)
        };

        // Focus a non-text button widget explicitly (simulating clicking/tabbing onto a button).
        let non_text_id = egui::Id::unique("dummy_non_text_btn");
        ctx.memory_mut(|m| m.request_focus(non_text_id));
        assert!(ctx.egui_wants_keyboard_input());
        assert!(!ctx.text_edit_focused());

        // ArrowDown must still navigate rows while a non-text control is focused.
        let (_, _) = run(
            &mut state,
            vec![egui::Event::Key {
                key: Key::ArrowDown,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(state.selected_key, Some(p2.key));

        // Ctrl+R must still trigger TogglePause while a non-text control is focused.
        let (action, _) = run(
            &mut state,
            vec![egui::Event::Key {
                key: Key::R,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            }],
        );
        assert_eq!(action, ExplorerAction::TogglePause);

        // `/` must still focus the search TextEdit while a non-text control is focused.
        let (_, _) = run(
            &mut state,
            vec![egui::Event::Key {
                key: Key::Slash,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(
            ctx.text_edit_focused(),
            "pressing '/' with non-text focus must focus the search TextEdit"
        );
        // Settle the immediate repaint frame requested by `/` so TextEdit installs its EventFilter.
        let _ = run(&mut state, vec![]);
        assert!(ctx.text_edit_focused());

        // Now that the search TextEdit has focus, Ctrl+R, ArrowDown, and ArrowUp must be suppressed.
        let (action, _) = run(
            &mut state,
            vec![
                egui::Event::Key {
                    key: Key::R,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::CTRL,
                },
                egui::Event::Key {
                    key: Key::ArrowDown,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert_eq!(action, ExplorerAction::None);
        assert!(
            ctx.text_edit_focused(),
            "ArrowDown must not kick focus out of the search TextEdit"
        );
        let (_, _) = run(
            &mut state,
            vec![egui::Event::Key {
                key: Key::ArrowUp,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(
            state.selected_key,
            Some(p2.key),
            "ArrowUp must be suppressed while search TextEdit owns focus"
        );
    }

    #[test]
    fn tree_mode_auto_switches_cpu_sort_to_start_time_asc() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let mut state = ExplorerState::default();
        assert!(!state.tree_mode);
        assert_eq!(state.sort_column, SortColumn::Cpu);
        assert_eq!(state.sort_direction, SortDirection::Desc);

        let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(1360.0, 880.0));
        let run = |state: &mut ExplorerState, events: Vec<egui::Event>| {
            let mut action = ExplorerAction::None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    action = render_explorer(
                        ui,
                        &tokens,
                        DensitySetting::Compact,
                        state,
                        &[],
                        ExplorerCounts::default(),
                        None,
                        &SelectionState::default(),
                        None,
                        &TreeRollupMap::default(),
                        Some(1_000),
                        false,
                        None,
                        false,
                    );
                },
            );
            out.textures_delta.clear();
            (action, out)
        };

        let (_, initial) = run(&mut state, vec![]);
        let tree_rect = find_bounds_by_label(&initial, |l| l == "Tree mode");
        let (action, _) = run(&mut state, click_events(tree_rect.center()));
        assert_eq!(action, ExplorerAction::ProjectionChanged);
        assert!(state.tree_mode);
        assert_eq!(state.sort_column, SortColumn::StartTime);
        assert_eq!(state.sort_direction, SortDirection::Asc);

        // Non-CPU sort must stay unchanged when toggling Tree mode off and back on.
        state.sort_column = SortColumn::Memory;
        state.sort_direction = SortDirection::Desc;
        let _ = run(&mut state, click_events(tree_rect.center()));
        assert!(!state.tree_mode);
        let _ = run(&mut state, click_events(tree_rect.center()));
        assert!(state.tree_mode);
        assert_eq!(state.sort_column, SortColumn::Memory);
        assert_eq!(state.sort_direction, SortDirection::Desc);
    }

    #[test]
    fn toolbar_controls_have_non_overlapping_positive_rects_at_1024_and_1360() {
        for (width, height) in [
            (960.0_f32, 520.0_f32),
            (1024.0_f32, 640.0_f32),
            (1360.0_f32, 880.0_f32),
        ] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let tokens = tokens_for(true);
            let mut state = ExplorerState::default();
            let counts = ExplorerCounts {
                total_count: 248,
                restricted_count: 37,
            };
            let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(width, height));

            let run = |state: &mut ExplorerState, events: Vec<egui::Event>| {
                let mut action = ExplorerAction::None;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        action = render_explorer(
                            ui,
                            &tokens,
                            DensitySetting::Compact,
                            state,
                            &[],
                            counts,
                            None,
                            &SelectionState::default(),
                            None,
                            &TreeRollupMap::default(),
                            Some(1_000),
                            false,
                            None,
                            false,
                        );
                    },
                );
                out.textures_delta.clear();
                (action, out)
            };

            let (_, settled) = run(&mut state, vec![]);
            type LabelCheck = (&'static str, fn(&str) -> bool);
            let labels: [LabelCheck; 9] = [
                ("Search processes", |l| l == "Search processes"),
                ("All", |l| l == "All"),
                ("Active CPU", |l| l == "Active CPU"),
                ("Inspectable", |l| l == "Inspectable"),
                ("Protected", |l| l == "Protected"),
                ("Tree mode", |l| l == "Tree mode"),
                ("Refresh interval", |l| l.starts_with("Refresh interval")),
                ("Pause", |l| l == "Pause live updates"),
                ("Refresh", |l| l == "Refresh process list now"),
            ];

            let mut rects: Vec<(&str, Rect)> = Vec::with_capacity(labels.len());
            for (name, pred) in labels {
                let rect = find_bounds_by_label(&settled, pred);
                assert!(
                    rect.width() > 10.0 && rect.height() > 10.0,
                    "viewport {width}x{height}: '{name}' collapsed to {rect:?}"
                );
                assert!(
                    rect.left() >= 0.0
                        && rect.top() >= 0.0
                        && rect.right() <= width + 0.5
                        && rect.bottom() <= height + 0.5,
                    "viewport {width}x{height}: '{name}' out of bounds {rect:?}"
                );
                rects.push((name, rect));
            }

            for i in 0..rects.len() {
                for j in (i + 1)..rects.len() {
                    let (a_name, a_rect) = rects[i];
                    let (b_name, b_rect) = rects[j];
                    let inter = a_rect.intersect(b_rect);
                    assert!(
                        inter.width() <= 0.0 || inter.height() <= 0.0,
                        "viewport {width}x{height}: '{a_name}' ({a_rect:?}) overlaps '{b_name}' ({b_rect:?})"
                    );
                }
            }

            // Clicking each interactive control triggers its exact expected action.
            let rect_for = |target: &str| rects.iter().find(|(n, _)| *n == target).unwrap().1;
            let (act, _) = run(&mut state, click_events(rect_for("Active CPU").center()));
            assert_eq!(act, ExplorerAction::ProjectionChanged);
            assert_eq!(state.quick_filter, QuickFilter::ActiveCpu);

            let (act, _) = run(&mut state, click_events(rect_for("Inspectable").center()));
            assert_eq!(act, ExplorerAction::ProjectionChanged);
            assert_eq!(state.quick_filter, QuickFilter::Inspectable);

            let (act, _) = run(&mut state, click_events(rect_for("Protected").center()));
            assert_eq!(act, ExplorerAction::ProjectionChanged);
            assert_eq!(state.quick_filter, QuickFilter::Protected);

            let (act, _) = run(&mut state, click_events(rect_for("All").center()));
            assert_eq!(act, ExplorerAction::ProjectionChanged);
            assert_eq!(state.quick_filter, QuickFilter::All);

            let (act, _) = run(&mut state, click_events(rect_for("Tree mode").center()));
            assert_eq!(act, ExplorerAction::ProjectionChanged);
            assert!(state.tree_mode);

            let (act, _) = run(&mut state, click_events(rect_for("Pause").center()));
            assert_eq!(act, ExplorerAction::TogglePause);

            let (act, _) = run(&mut state, click_events(rect_for("Refresh").center()));
            assert_eq!(act, ExplorerAction::ManualRefresh);
        }
    }

    #[test]
    fn group_row_spacer_cells_have_no_empty_click_action() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let p1 = make_proc(200, 9999, "orphan.exe", r"C:\Temp\orphan.exe", 2.5);
        let rows = vec![
            TableDisplayRow::Group {
                id: ORPHAN_GROUP_ID.to_string(),
                label: "Parent exited or unknown".to_string(),
                count: 1,
                expanded: true,
            },
            TableDisplayRow::Process {
                id: p1.key.id(),
                depth: 1,
                has_children: false,
                expanded: true,
                record: p1,
            },
        ];
        let mut state = ExplorerState {
            tree_mode: true,
            ..Default::default()
        };

        let run_frame = |ctx: &egui::Context, state: &mut ExplorerState| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        pos2(0.0, 0.0),
                        Vec2::new(1360.0, 880.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    render_explorer(
                        ui,
                        &tokens,
                        DensitySetting::Compact,
                        state,
                        &rows,
                        ExplorerCounts {
                            total_count: 1,
                            restricted_count: 0,
                        },
                        None,
                        &SelectionState::default(),
                        None,
                        &TreeRollupMap::default(),
                        Some(1_000),
                        false,
                        None,
                        false,
                    );
                },
            );
            out.textures_delta.clear();
            out
        };

        let _ = run_frame(&ctx, &mut state);
        let out = run_frame(&ctx, &mut state);
        let update = out
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit update");

        let spacer_cells: Vec<_> = update
            .nodes
            .iter()
            .filter(|(_, n)| {
                n.role() == accesskit::Role::Cell
                    && n.row_index() == Some(0)
                    && n.column_index().is_some_and(|c| (1..=5).contains(&c))
            })
            .collect();
        assert_eq!(
            spacer_cells.len(),
            5,
            "expected 5 spacer cells on group row"
        );
        for (_, node) in spacer_cells {
            assert!(
                !node.supports_action(accesskit::Action::Click),
                "group row spacer cell col {:?} must not advertise Action::Click",
                node.column_index()
            );
        }

        let empty_clickable: Vec<_> = update
            .nodes
            .iter()
            .filter(|(_, n)| {
                n.role() == accesskit::Role::Cell
                    && n.supports_action(accesskit::Action::Click)
                    && n.label().is_none_or(|l| l.is_empty())
            })
            .collect();
        assert!(
            empty_clickable.is_empty(),
            "found empty-label clickable cell nodes: {empty_clickable:?}"
        );
    }

    #[test]
    fn splitter_keyboard_resizes_and_clamps_detail_width() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let mut state = ExplorerState::default();
        assert_eq!(state.detail_width, 364.0);
        let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(1360.0, 880.0));

        let run = |state: &mut ExplorerState, events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    render_explorer(
                        ui,
                        &tokens,
                        DensitySetting::Compact,
                        state,
                        &[],
                        ExplorerCounts::default(),
                        None,
                        &SelectionState::default(),
                        None,
                        &TreeRollupMap::default(),
                        Some(1_000),
                        false,
                        None,
                        false,
                    );
                },
            );
            out.textures_delta.clear();
            out
        };

        let _ = run(&mut state, vec![]);
        ctx.memory_mut(|m| m.request_focus(egui::Id::unique("explorer_split_resizer")));
        // Settle focus frame so the splitter installs its horizontal-arrow focus lock filter.
        let _ = run(&mut state, vec![]);

        // ArrowLeft widens the details pane by 16 px.
        let _ = run(
            &mut state,
            vec![egui::Event::Key {
                key: Key::ArrowLeft,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(
            state.detail_width,
            380.0,
            "after ArrowLeft focused={:?}",
            ctx.memory(|m| m.focused())
        );

        // ArrowRight narrows by 16 px.
        let _ = run(
            &mut state,
            vec![egui::Event::Key {
                key: Key::ArrowRight,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(
            state.detail_width,
            364.0,
            "after ArrowRight focused={:?} splitter={:?}",
            ctx.memory(|m| m.focused()),
            egui::Id::unique("explorer_split_resizer")
        );

        // Clamp upper bound at 480 px.
        state.detail_width = 472.0;
        let _ = run(
            &mut state,
            vec![egui::Event::Key {
                key: Key::ArrowLeft,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(state.detail_width, 480.0);

        // Clamp lower bound at 300 px.
        state.detail_width = 308.0;
        let _ = run(
            &mut state,
            vec![egui::Event::Key {
                key: Key::ArrowRight,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(state.detail_width, 300.0);
    }

    #[test]
    fn explorer_tree_row_toggle_emits_announcement_and_supports_focused_row_keys() {
        let parent = make_proc(100, 0, "parent.exe", r"C:\App\parent.exe", 1.0);
        let child = make_proc(101, 100, "child.exe", r"C:\App\child.exe", 0.5);
        let rows = vec![
            TableDisplayRow::Process {
                id: parent.key.id(),
                depth: 0,
                has_children: true,
                expanded: true,
                record: parent.clone(),
            },
            TableDisplayRow::Process {
                id: child.key.id(),
                depth: 1,
                has_children: false,
                expanded: true,
                record: child,
            },
        ];

        // 1. Key-nav helper emits Collapsed/Expanded announcement.
        let mut state = ExplorerState {
            tree_mode: true,
            active_row_id: Some(parent.key.id()),
            ..Default::default()
        };
        assert_eq!(
            handle_explorer_key_nav(&mut state, &rows, true, Key::Enter, false),
            ExplorerAction::Announce("Collapsed parent.exe.".to_string())
        );
        assert_eq!(
            handle_explorer_key_nav(&mut state, &rows, true, Key::Space, false),
            ExplorerAction::Announce("Expanded parent.exe.".to_string())
        );

        // 2. Focused Process row toggles once on Enter; focused chevron toggles once (no double toggle).
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let sel = SelectionState::default();
        let counts = ExplorerCounts {
            total_count: 2,
            restricted_count: 0,
        };
        let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(1200.0, 600.0));
        let render = |state: &mut ExplorerState, events: Vec<egui::Event>| {
            let mut action = ExplorerAction::None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    action = render_explorer(
                        ui,
                        &tokens,
                        DensitySetting::Comfortable,
                        state,
                        &rows,
                        counts,
                        None,
                        &sel,
                        None,
                        &TreeRollupMap::default(),
                        Some(1_000),
                        false,
                        None,
                        false,
                    );
                },
            );
            out.textures_delta.clear();
            (action, out)
        };

        let (_, warm) = render(&mut state, vec![]);
        let update = warm.platform_output.accesskit_update.expect("accesskit");
        let row_node_id = update
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == egui::accesskit::Role::Row
                    && n.label().is_some_and(|l| l.starts_with("parent.exe"))
            })
            .map(|(id, _)| *id)
            .expect("parent row node");
        let chev_node_id = update
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Collapse parent.exe"))
            .map(|(id, _)| *id)
            .expect("chevron node");

        // Tab to parent row and press Enter -> toggles once (collapses).
        let tab_event = || {
            vec![egui::Event::Key {
                key: Key::Tab,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]
        };
        let key_event = |key: Key| {
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]
        };
        let mut reached_row = false;
        for _ in 0..40 {
            let (_, out) = render(&mut state, tab_event());
            if out
                .platform_output
                .accesskit_update
                .is_some_and(|u| u.focus == row_node_id)
            {
                reached_row = true;
                break;
            }
        }
        assert!(reached_row, "Tab must reach parent Process row");
        let (enter_act, _) = render(&mut state, key_event(Key::Enter));
        assert_eq!(
            enter_act,
            ExplorerAction::Announce("Collapsed parent.exe.".to_string())
        );
        assert!(state.collapsed_groups.contains(&parent.key.id()));

        // Press Space on focused parent row -> toggles once (expands).
        let (space_act, _) = render(&mut state, key_event(Key::Space));
        assert_eq!(
            space_act,
            ExplorerAction::Announce("Expanded parent.exe.".to_string())
        );
        assert!(!state.collapsed_groups.contains(&parent.key.id()));

        // Tab to chevron button and press Enter -> toggles ONCE (must not double-toggle).
        let mut reached_chev = false;
        for _ in 0..10 {
            let (_, out) = render(&mut state, tab_event());
            if out
                .platform_output
                .accesskit_update
                .is_some_and(|u| u.focus == chev_node_id)
            {
                reached_chev = true;
                break;
            }
        }
        assert!(reached_chev, "Tab must reach parent chevron button");
        let (chev_enter_act, _) = render(&mut state, key_event(Key::Enter));
        assert_eq!(
            chev_enter_act,
            ExplorerAction::Announce("Collapsed parent.exe.".to_string())
        );
        assert!(
            state.collapsed_groups.contains(&parent.key.id()),
            "focused chevron Enter must toggle once, not double-toggle"
        );
    }

    #[test]
    fn explorer_tree_totals_renders_expanded_collapsed_filtered_and_flat_unchanged() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);

        let parent = ProcessRecord {
            key: ProcessKey {
                pid: 100,
                creation_time_ms: Some(1_000),
            },
            ppid: 0,
            name: "parent.exe".to_string(),
            image_path: Field::Available(r"C:\Apps\parent.exe".to_string()),
            private_working_set_bytes: Field::Available(20 * 1_048_576),
            working_set_bytes: Field::Available(30 * 1_048_576),
            cpu_percent: Field::Available(1.5),
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 4,
        };
        let child_ok = ProcessRecord {
            key: ProcessKey {
                pid: 101,
                creation_time_ms: Some(2_000),
            },
            ppid: 100,
            name: "worker.exe".to_string(),
            image_path: Field::Available(r"C:\Apps\worker.exe".to_string()),
            private_working_set_bytes: Field::Available(40 * 1_048_576),
            working_set_bytes: Field::Available(60 * 1_048_576),
            cpu_percent: Field::Available(3.0),
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 4,
        };
        let child_missing = ProcessRecord {
            key: ProcessKey {
                pid: 102,
                creation_time_ms: Some(2_500),
            },
            ppid: 100,
            name: "guard.exe".to_string(),
            image_path: Field::Unavailable(UnavailableReason::AccessDenied),
            private_working_set_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
            working_set_bytes: Field::Available(10 * 1_048_576),
            cpu_percent: Field::Unavailable(UnavailableReason::AccessDenied),
            access: AccessStatus::AccessDenied,
            identity_verified: true,
            thread_count: 2,
        };

        let mut map = std::collections::BTreeMap::new();
        map.insert(parent.key.id(), parent.clone());
        map.insert(child_ok.key.id(), child_ok);
        map.insert(child_missing.key.id(), child_missing);

        let render_mode = |state: &mut ExplorerState, w: f32, h: f32| -> Vec<String> {
            let (rows, counts, rollups) = processlens_core::project_explorer_with_rollups(
                &map,
                &state.search_query,
                state.quick_filter,
                state.tree_mode,
                state.show_tree_totals,
                state.sort_column,
                state.sort_direction,
                &state.collapsed_groups,
            );
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(w, h))),
                    ..Default::default()
                },
                |ui| {
                    render_explorer(
                        ui,
                        &tokens,
                        DensitySetting::Compact,
                        state,
                        &rows,
                        counts,
                        None,
                        &SelectionState::default(),
                        None,
                        &rollups,
                        Some(1_000),
                        false,
                        None,
                        false,
                    );
                },
            );
            out.textures_delta.clear();
            out.platform_output
                .accesskit_update
                .expect("accesskit")
                .nodes
                .into_iter()
                .filter_map(|(_, n)| n.label().map(str::to_string))
                .collect()
        };

        // 1. Flat mode has NO Tree totals toggle and NO family total labels.
        let mut state = ExplorerState::default();
        let flat_labels = render_mode(&mut state, 1360.0, 880.0);
        assert!(
            !flat_labels.iter().any(
                |l| l.contains("family total") || l.contains("Show process family tree totals")
            )
        );

        // 2. Expanded Tree mode shows individual CPU (1.5%) AND family total (3 processes, incomplete).
        state.tree_mode = true;
        state.show_tree_totals = true;
        for (w, h) in [(1360.0_f32, 880.0_f32), (960.0_f32, 520.0_f32)] {
            let labels = render_mode(&mut state, w, h);
            assert!(
                labels
                    .iter()
                    .any(|l| l.contains("Show process family tree totals")),
                "expected Tree totals toggle at {w}x{h}"
            );
            assert!(
                labels.iter().any(|l| {
                    l.contains("parent.exe")
                        && l.contains("1.5%")
                        && l.contains("family total 3 processes")
                        && l.contains("incomplete")
                }),
                "expected individual + incomplete family total summary at {w}x{h}: {labels:?}"
            );
        }

        // 3. Collapsed parent still reports full 3-process subtree summary.
        state.collapsed_groups.insert(parent.key.id());
        let collapsed_labels = render_mode(&mut state, 1360.0, 880.0);
        assert!(collapsed_labels.iter().any(|l| {
            l.contains("parent.exe")
                && l.contains("family total 3 processes")
                && l.contains("CPU 4.5%")
        }));

        // 4. Filtered search marks visible-family subtotal.
        state.collapsed_groups.clear();
        state.search_query = "p".to_string(); // matches "parent.exe" & "C:\Apps\..."
        let filt_labels = render_mode(&mut state, 1360.0, 880.0);
        assert!(
            filt_labels
                .iter()
                .any(|l| l.contains("visible-family subtotal")),
            "expected visible-family subtotal label under search: {filt_labels:?}"
        );

        // 5. Unavailable-only rollup badges stay concise without `—* · —*`.
        let unavail = FamilyRollup {
            member_count: 5,
            descendant_count: 4,
            cpu_unavailable_count: 5,
            private_ws_unavailable_count: 5,
            working_set_unavailable_count: 5,
            ..Default::default()
        };
        assert_eq!(
            rollup_badge_candidates(&unavail),
            vec!["\u{03a3} 5 \u{00b7} unavailable", "\u{03a3} 5*"]
        );

        // 6. Quick filter flattens tree mode and hides Tree-mode strip & family totals.
        state.search_query.clear();
        state.quick_filter = QuickFilter::ActiveCpu;
        let qf_labels = render_mode(&mut state, 1360.0, 880.0);
        assert!(
            !qf_labels.iter().any(
                |l| l.contains("Show process family tree totals") || l.contains("family total")
            ),
            "quick filter must flatten and hide Tree totals: {qf_labels:?}"
        );
    }
}
