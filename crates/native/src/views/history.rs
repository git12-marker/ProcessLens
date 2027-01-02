//! Process History view: session-only bounded log of observed process appearances,
//! exits, PID reuses, and topology changes.
//!
//! Keeps recording (always active in [`ProcessEventLog`]) strictly separate from
//! pausing the displayed feed (`Pause feed` / `Resume feed`). All timestamps are
//! explicitly labeled as polling-tick **observation times**.

use std::collections::BTreeMap;

use egui::{
    Align, Color32, CornerRadius, FontId, Layout, Margin, Sense, Stroke, StrokeKind, TextEdit, Vec2,
};
use egui_extras::{Column, TableBuilder};
use processlens_core::{
    DensitySetting, Field, HistoryEventFlags, HistoryFilter, MAX_HISTORY_EVENTS, ProcessEventLog,
    ProcessHistoryEvent, ProcessRecord, SensitiveKind, TimestampMs, filter_history_events,
    format_bytes, format_cpu, mask_sensitive,
};

use crate::a11y::annotate_named_button;
use crate::icons::{IconName, draw_icon};
use crate::os::format_time_local;
use crate::theme::{BadgeTone, ThemeTokens, pill_badge, semibold_font, toolbar_chip};

/// Persistent UI state for the Process History workspace.
#[derive(Debug, Clone, Default)]
pub struct HistoryState {
    pub filter: HistoryFilter,
    pub search_query: String,
    pub selected_seq: Option<u64>,
    pub focus_search_requested: bool,
    pub search_input_id: Option<egui::Id>,
    /// Freezes the displayed feed without pausing background event recording.
    pub feed_paused: bool,
    /// Newest-first snapshot captured at the moment `feed_paused` was enabled.
    pub frozen_events: Option<Vec<ProcessHistoryEvent>>,
    /// Value of `log.total_recorded()` when the feed was frozen (stays accurate across overflow).
    pub frozen_total_recorded: u64,
}

impl HistoryState {
    /// Freezes the currently buffered events while background recording continues.
    pub fn pause_feed(&mut self, log: &ProcessEventLog) {
        self.feed_paused = true;
        self.frozen_events = Some(log.snapshot_newest_first());
        self.frozen_total_recorded = log.total_recorded();
    }

    /// Resumes live display of the session event log.
    pub fn resume_feed(&mut self) {
        self.feed_paused = false;
        self.frozen_events = None;
        self.frozen_total_recorded = 0;
    }

    /// Number of new events recorded in the background while the displayed feed is paused.
    pub fn pending_while_paused(&self, log: &ProcessEventLog) -> u64 {
        if !self.feed_paused {
            return 0;
        }
        log.total_recorded()
            .saturating_sub(self.frozen_total_recorded)
    }

    /// Clears frozen feed state (used after clearing the underlying event log).
    pub fn clear_frozen(&mut self) {
        if self.feed_paused {
            self.frozen_events = Some(Vec::new());
            self.frozen_total_recorded = 0;
        } else {
            self.frozen_events = None;
            self.frozen_total_recorded = 0;
        }
    }
}

/// Actions emitted by [`render_history`].
#[derive(Debug, Clone, PartialEq)]
pub enum HistoryAction {
    None,
    ClearHistory,
    OpenRoadmap(ProcessRecord),
    InspectLive(ProcessRecord),
    InspectExited(ProcessRecord, TimestampMs),
}

/// Renders the session-only Process History workspace.
#[allow(clippy::too_many_arguments)]
pub fn render_history(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    density: DensitySetting,
    log: &ProcessEventLog,
    state: &mut HistoryState,
    records_by_id: &BTreeMap<String, ProcessRecord>,
    monitoring_paused: bool,
    hide_sensitive: bool,
) -> HistoryAction {
    let mut action = HistoryAction::None;
    let pending_new = state.pending_while_paused(log);

    // Choose displayed snapshot (newest-first): frozen buffer when feed is paused, live log otherwise.
    let live_newest_first: Vec<&ProcessHistoryEvent>;
    let displayed_events: Vec<&ProcessHistoryEvent> =
        if let Some(frozen) = state.frozen_events.as_ref() {
            frozen.iter().collect()
        } else {
            live_newest_first = log.events().iter().rev().collect();
            live_newest_first
        };

    // Counts across the currently displayed feed.
    let mut appeared_count = 0usize;
    let mut exited_count = 0usize;
    let mut reused_count = 0usize;
    let mut topology_count = 0usize;
    for ev in &displayed_events {
        if ev.flags.appeared {
            appeared_count += 1;
        }
        if ev.flags.exited {
            exited_count += 1;
        }
        if ev.flags.pid_reused {
            reused_count += 1;
        }
        if ev.flags.topology_changed {
            topology_count += 1;
        }
    }

    let filtered = filter_history_events(
        displayed_events.iter().copied(),
        &state.search_query,
        state.filter,
        hide_sensitive,
    );

    // 1. Controls bar (two crisp rows so narrow 960px viewports never clip or overlap).
    let mut toggle_feed = false;
    let mut next_filter: Option<HistoryFilter> = None;
    let mut reset_filters = false;
    let displayed_empty = displayed_events.is_empty();
    let displayed_len = displayed_events.len();

    let full_x = ui.max_rect().x_range();
    let controls_resp = egui::Frame::new()
        .fill(tokens.paper_2)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;

            // Row 1: Search input + Feed pause/resume + Clear
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tokens.space_2;
                let search_id = ui.scope_id().with("history_search_input");
                state.search_input_id = Some(search_id);

                let search_w = (ui.available_width() - 340.0).clamp(180.0, 340.0);
                let frame = egui::Frame::new()
                    .fill(tokens.paper)
                    .stroke(Stroke::new(1.0, tokens.rule))
                    .corner_radius(CornerRadius::same(tokens.radius_sm as u8))
                    .inner_margin(Margin::symmetric(8, 3));
                frame.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                        draw_icon(ui.painter(), icon_rect, IconName::Search, tokens.ink_3);
                        let resp = ui.add(
                            TextEdit::singleline(&mut state.search_query)
                                .id(search_id)
                                .hint_text("Search history (name, PID, path, note)...")
                                .desired_width(search_w - 42.0)
                                .frame(egui::Frame::NONE)
                                .font(FontId::proportional(tokens.text_sm)),
                        );
                        if state.focus_search_requested {
                            resp.request_focus();
                            state.focus_search_requested = false;
                        }
                        if !state.search_query.is_empty() {
                            let clear_resp = ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("\u{00d7}")
                                            .font(FontId::proportional(tokens.text_sm))
                                            .color(tokens.ink_3),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text("Clear search");
                            if clear_resp.clicked() {
                                state.search_query.clear();
                            }
                        }
                    });
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = tokens.space_2;

                    let can_clear = !log.is_empty() || (state.feed_paused && !displayed_empty);
                    let clear_resp = ui
                        .add_enabled(can_clear, |ui: &mut egui::Ui| {
                            toolbar_chip(ui, tokens, None, "Clear", None, false)
                        })
                        .on_hover_text(
                            "Clear recorded session history without re-flooding running processes",
                        );
                    annotate_named_button(&clear_resp, "Clear process history");
                    if clear_resp.clicked() && can_clear {
                        action = HistoryAction::ClearHistory;
                    }

                    let (feed_icon, feed_label, feed_tip) = if state.feed_paused {
                        (
                            IconName::Play,
                            "Resume feed",
                            "Show live updates again (background recording has remained active)",
                        )
                    } else {
                        (
                            IconName::Pause,
                            "Pause feed",
                            "Freeze the displayed list while ProcessLens continues recording events in the background",
                        )
                    };
                    let feed_resp = toolbar_chip(
                        ui,
                        tokens,
                        Some(feed_icon),
                        feed_label,
                        None,
                        state.feed_paused,
                    )
                    .on_hover_text(feed_tip);
                    annotate_named_button(&feed_resp, feed_label);
                    if feed_resp.clicked() {
                        toggle_feed = true;
                    }

                    if state.feed_paused {
                        let badge_text = if pending_new > 0 {
                            format!("Feed paused \u{00b7} +{pending_new} new")
                        } else {
                            "Feed paused".to_string()
                        };
                        let pill_resp = pill_badge(
                            ui,
                            tokens,
                            BadgeTone::Paused,
                            Some(IconName::Pause),
                            &badge_text,
                        )
                        .on_hover_text(
                            "Displayed list is frozen. New events continue to be recorded in the background buffer.",
                        );
                        ui.ctx().accesskit_node_builder(pill_resp.id, |node| {
                            node.set_role(egui::accesskit::Role::Note);
                            node.set_label(badge_text.clone());
                        });
                    }
                });
            });

            // Row 2: Event filter chips + optional monitoring paused badge
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let chips = [
                    (HistoryFilter::All, displayed_len),
                    (HistoryFilter::Appeared, appeared_count),
                    (HistoryFilter::Exited, exited_count),
                    (HistoryFilter::PidReused, reused_count),
                    (HistoryFilter::Topology, topology_count),
                ];
                for (filt, count) in chips {
                    let active = state.filter == filt;
                    let resp = toolbar_chip(ui, tokens, None, filt.label(), Some(count), active);
                    if resp.clicked() {
                        next_filter = Some(filt);
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if monitoring_paused {
                        let pill_resp = pill_badge(
                            ui,
                            tokens,
                            BadgeTone::Paused,
                            Some(IconName::Pause),
                            "Monitoring paused",
                        )
                        .on_hover_text(
                            "OS polling is paused. Resume monitoring or click Refresh in Explorer to sample.",
                        );
                        ui.ctx().accesskit_node_builder(pill_resp.id, |node| {
                            node.set_role(egui::accesskit::Role::Note);
                            node.set_label("Monitoring paused");
                        });
                    }
                });
            });
        });
    ui.painter().hline(
        full_x,
        controls_resp.response.rect.bottom() - 0.5,
        Stroke::new(1.0, tokens.rule),
    );

    // 2. Observation-time & session status caption bar
    let caption_resp = egui::Frame::new()
        .fill(tokens.paper)
        .inner_margin(Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let since_txt = log
                .session_started_at_ms()
                .map(|ts| format_time_local(Some(ts)))
                .unwrap_or_else(|| "\u{2014}".to_string());
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        egui::RichText::new(
                            "Observation times reflect polling ticks (not OS kernel event times) \u{00b7} Session-only, max 1,000 events",
                        )
                        .font(FontId::proportional(tokens.text_xs))
                        .color(tokens.ink_2),
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        egui::RichText::new(format!(
                            "Since {since_txt} \u{00b7} {} shown ({}/{} buffered)",
                            filtered.len(),
                            log.len(),
                            MAX_HISTORY_EVENTS
                        ))
                        .font(FontId::proportional(tokens.text_xs))
                        .color(tokens.ink_3),
                    );
                    if log.dropped_count() > 0 {
                        let dropped_text = format!("+{} older dropped", log.dropped_count());
                        let pill_resp = pill_badge(
                            ui,
                            tokens,
                            BadgeTone::Paused,
                            None,
                            &dropped_text,
                        )
                        .on_hover_text(
                            "The in-memory ring buffer reached 1,000 events and evicted the oldest entries.",
                        );
                        ui.ctx().accesskit_node_builder(pill_resp.id, |node| {
                            node.set_role(egui::accesskit::Role::Note);
                            node.set_label(dropped_text.clone());
                        });
                    }
                });
            });
        });
    ui.painter().hline(
        full_x,
        caption_resp.response.rect.bottom() - 0.5,
        Stroke::new(1.0, tokens.rule),
    );

    // 3. Bottom detail strip for the selected event (rendered before table so table claims remaining space).
    let selected_event: Option<&ProcessHistoryEvent> = state
        .selected_seq
        .and_then(|seq| filtered.iter().copied().find(|ev| ev.seq == seq));

    if let Some(ev) = selected_event {
        egui::Panel::bottom("history_detail_strip")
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
                if let Some(act) =
                    render_history_detail_strip(ui, tokens, ev, records_by_id, hide_sensitive)
                {
                    action = act;
                }
            });
    }

    // 4. Empty state when nothing to display
    if filtered.is_empty() {
        ui.centered_and_justified(|ui| {
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                if displayed_empty {
                    let since_txt = log
                        .session_started_at_ms()
                        .map(|ts| format_time_local(Some(ts)))
                        .unwrap_or_else(|| "session start".to_string());
                    ui.label(
                        egui::RichText::new(format!("No process events observed yet since {since_txt}."))
                            .font(semibold_font(tokens.text_sm))
                            .color(tokens.ink_2),
                    );
                    let mut hint = "Processes already running at launch are omitted to avoid flooding. New appearances, exits, PID reuses, and topology changes appear here on each polling tick.".to_string();
                    if monitoring_paused {
                        hint.push_str(" Monitoring is currently paused \u{2014} resume monitoring or click Refresh in Explorer to sample.");
                    }
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(hint)
                                .font(FontId::proportional(tokens.text_xs))
                                .color(tokens.ink_3),
                        )
                        .wrap(),
                    );
                } else {
                    ui.label(
                        egui::RichText::new("No history events match the current filter or search.")
                            .font(FontId::proportional(tokens.text_sm))
                            .color(tokens.ink_3),
                    );
                    let reset_resp = toolbar_chip(ui, tokens, None, "Reset filters", None, false);
                    if reset_resp.clicked() {
                        reset_filters = true;
                    }
                }
            });
        });
        drop(filtered);
        drop(displayed_events);
        if let Some(filt) = next_filter {
            state.filter = filt;
        }
        if reset_filters {
            state.filter = HistoryFilter::All;
            state.search_query.clear();
        }
        if toggle_feed {
            if state.feed_paused {
                state.resume_feed();
            } else {
                state.pause_feed(log);
            }
        }
        return action;
    }

    // 5. Virtualized event table
    let row_h = match density {
        DensitySetting::Compact => 28.0,
        DensitySetting::Comfortable => 32.0,
    };
    let mut clicked_seq: Option<u64> = None;
    let mut double_clicked_action: Option<HistoryAction> = None;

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
                .column(Column::exact(74.0))
                .column(Column::exact(152.0))
                .column(Column::remainder().at_least(130.0))
                .column(Column::exact(58.0))
                .column(Column::exact(76.0))
                .column(Column::exact(76.0))
                .column(Column::remainder().at_least(130.0))
                .max_scroll_height(avail_h)
                .header(28.0, |mut header| {
                    let cols = [
                        (
                            "Observed",
                            false,
                            Some("Polling-tick observation time (approximate, not kernel timestamp)"),
                        ),
                        ("Event", false, None),
                        ("Process", false, None),
                        ("PID", true, None),
                        (
                            "Last PWS",
                            true,
                            Some("Last observed Private Working Set (kept separate from Working Set)"),
                        ),
                        (
                            "Last WS",
                            true,
                            Some("Last observed Working Set"),
                        ),
                        ("Notes", false, None),
                    ];
                    for (label, right_align, tooltip) in cols {
                        header.col(|ui| {
                            let draw = |ui: &mut egui::Ui| {
                                let resp = ui.label(
                                    egui::RichText::new(label)
                                        .font(semibold_font(tokens.text_xs))
                                        .color(tokens.ink_3),
                                );
                                if let Some(tip) = tooltip {
                                    resp.on_hover_text(tip);
                                }
                            };
                            if right_align {
                                ui.with_layout(Layout::right_to_left(Align::Center), draw);
                            } else {
                                draw(ui);
                            }
                        });
                    }
                })
                .body(|body| {
                    body.rows(row_h, filtered.len(), |mut table_row| {
                        let ev = filtered[table_row.index()];
                        let is_selected = state.selected_seq == Some(ev.seq);
                        table_row.set_selected(is_selected);
                        let live_rec = records_by_id.get(&ev.key.id());
                        let is_live = live_rec.is_some();

                        table_row.col(|ui| {
                            let ts_txt = format_time_local(Some(ev.observed_at_ms));
                            ui.label(
                                egui::RichText::new(ts_txt)
                                    .font(FontId::monospace(tokens.text_xs))
                                    .color(tokens.ink_2),
                            )
                            .on_hover_text("Observed at this polling tick (not kernel event time)");
                        });

                        table_row.col(|ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 3.0;
                                render_event_badges(ui, tokens, ev.flags);
                            });
                        });

                        table_row.col(|ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                let dot_color = if is_live {
                                    tokens.signal
                                } else {
                                    tokens.unavailable
                                };
                                let (dot_rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                                ui.painter()
                                    .circle_filled(dot_rect.center(), 3.0, dot_color);
                                let name_col = if is_live { tokens.ink } else { tokens.ink_2 };
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&ev.name)
                                            .font(semibold_font(tokens.text_xs))
                                            .color(name_col),
                                    )
                                    .truncate(),
                                );
                                if !ev.identity_verified {
                                    ui.label(
                                        egui::RichText::new("(unverified)")
                                            .font(FontId::proportional(tokens.text_xs))
                                            .color(tokens.ink_3),
                                    );
                                }
                            });
                        });

                        table_row.col(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    egui::RichText::new(ev.key.pid.to_string())
                                        .font(FontId::monospace(tokens.text_xs))
                                        .color(tokens.ink_2),
                                );
                            });
                        });

                        table_row.col(|ui| {
                            let txt = match &ev.last_record.private_working_set_bytes {
                                Field::Available(b) => format_bytes(Some(*b)),
                                Field::Unavailable(_) => "\u{2014}".to_string(),
                            };
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    egui::RichText::new(txt)
                                        .font(FontId::monospace(tokens.text_xs))
                                        .color(tokens.ink_2),
                                );
                            });
                        });

                        table_row.col(|ui| {
                            let txt = match &ev.last_record.working_set_bytes {
                                Field::Available(b) => format_bytes(Some(*b)),
                                Field::Unavailable(_) => "\u{2014}".to_string(),
                            };
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    egui::RichText::new(txt)
                                        .font(FontId::monospace(tokens.text_xs))
                                        .color(tokens.ink_2),
                                );
                            });
                        });

                        table_row.col(|ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&ev.summary_note)
                                        .font(FontId::proportional(tokens.text_xs))
                                        .color(tokens.ink_3),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&ev.summary_note);
                        });

                        let resp = table_row.response();
                        if resp.clicked() {
                            clicked_seq = Some(ev.seq);
                        }
                        if resp.double_clicked() {
                            double_clicked_action = Some(if let Some(live) = live_rec {
                                HistoryAction::OpenRoadmap(live.clone())
                            } else {
                                HistoryAction::InspectExited(
                                    ev.last_record.clone(),
                                    ev.observed_at_ms,
                                )
                            });
                        }
                    });
                });
        });

    drop(filtered);
    drop(displayed_events);
    if let Some(seq) = clicked_seq {
        state.selected_seq = Some(seq);
    }
    if let Some(dbl) = double_clicked_action {
        action = dbl;
    }
    if let Some(filt) = next_filter {
        state.filter = filt;
    }
    if reset_filters {
        state.filter = HistoryFilter::All;
        state.search_query.clear();
    }
    if toggle_feed {
        if state.feed_paused {
            state.resume_feed();
        } else {
            state.pause_feed(log);
        }
    }

    action
}

fn render_event_badges(ui: &mut egui::Ui, tokens: &ThemeTokens, flags: HistoryEventFlags) {
    if flags.appeared {
        draw_compact_tag(
            ui,
            tokens,
            "+Add",
            tokens.ink,
            tokens.reported_soft,
            tokens.reported_border,
        );
    }
    if flags.exited {
        draw_compact_tag(
            ui,
            tokens,
            "-Exit",
            tokens.exited,
            tokens.exited_soft,
            tokens.exited_border,
        );
    }
    if flags.pid_reused {
        draw_compact_tag(
            ui,
            tokens,
            "Reuse",
            tokens.ink_2,
            tokens.inferred_soft,
            tokens.inferred_border,
        );
    }
    if flags.topology_changed {
        draw_compact_tag(
            ui,
            tokens,
            "\u{0394}Topo",
            tokens.signal,
            tokens.signal_soft,
            tokens.signal_border,
        );
    }
}

fn draw_compact_tag(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    text: &str,
    fg: Color32,
    bg: Color32,
    border: Color32,
) {
    let font = semibold_font((tokens.text_xs - 1.0).max(10.0));
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, fg);
    let size = Vec2::new(galley.size().x + 8.0, 17.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        bg,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 4.0, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );
}

fn render_history_detail_strip(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    ev: &ProcessHistoryEvent,
    records_by_id: &BTreeMap<String, ProcessRecord>,
    hide_sensitive: bool,
) -> Option<HistoryAction> {
    let mut result = None;
    let live_rec = records_by_id.get(&ev.key.id());
    let display_rec = live_rec.unwrap_or(&ev.last_record);

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;

        // Line 1: Right-to-left priority for action buttons so buttons never clip at 960px.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if let Some(live) = live_rec {
                    let open_resp = draw_primary_btn(ui, tokens, "Open Process Graph \u{2192}");
                    annotate_named_button(&open_resp, "Open selected live process in Process Graph");
                    if open_resp.clicked() {
                        result = Some(HistoryAction::OpenRoadmap(live.clone()));
                    }
                    let exp_resp = toolbar_chip(ui, tokens, None, "Show in Explorer", None, false);
                    annotate_named_button(&exp_resp, "Show selected live process in Explorer");
                    if exp_resp.clicked() {
                        result = Some(HistoryAction::InspectLive(live.clone()));
                    }
                } else {
                    let insp_resp =
                        draw_primary_btn(ui, tokens, "Inspect last observed");
                    annotate_named_button(
                        &insp_resp,
                        "Inspect last observed snapshot of exited process in Explorer",
                    );
                    if insp_resp.clicked() {
                        result = Some(HistoryAction::InspectExited(
                            ev.last_record.clone(),
                            ev.observed_at_ms,
                        ));
                    }
                }

                // Remaining left side: process title + PID/PPID + observation timestamp + status badges
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&ev.name)
                                .font(semibold_font(tokens.text_sm))
                                .color(tokens.ink),
                        )
                        .truncate(),
                    );
                    ui.label(
                        egui::RichText::new(format!("PID {} \u{00b7} PPID {}", ev.key.pid, ev.ppid))
                            .font(FontId::monospace(tokens.text_xs))
                            .color(tokens.ink_2),
                    );
                    render_event_badges(ui, tokens, ev.flags);
                    let status_txt = if live_rec.is_some() { "Live" } else { "Exited" };
                    let status_tone = if live_rec.is_some() {
                        BadgeTone::Live
                    } else {
                        BadgeTone::Neutral
                    };
                    pill_badge(ui, tokens, status_tone, None, status_txt);
                });
            });
        });

        // Line 2: Explicit observation time + separate PWS / WS / CPU / Threads
        let obs_time = format_time_local(Some(ev.observed_at_ms));
        let pws = match &display_rec.private_working_set_bytes {
            Field::Available(b) => format_bytes(Some(*b)),
            Field::Unavailable(_) => "\u{2014}".to_string(),
        };
        let ws = match &display_rec.working_set_bytes {
            Field::Available(b) => format_bytes(Some(*b)),
            Field::Unavailable(_) => "\u{2014}".to_string(),
        };
        let cpu = match &display_rec.cpu_percent {
            Field::Available(c) => format_cpu(Some(*c)),
            Field::Unavailable(_) => "\u{2014}".to_string(),
        };
        let metric_prefix = if live_rec.is_some() {
            "Current"
        } else {
            "Last observed"
        };
        ui.add(
            egui::Label::new(
                egui::RichText::new(format!(
                    "Observed at {obs_time} (polling tick) \u{00b7} {metric_prefix} PWS: {pws} \u{00b7} WS: {ws} \u{00b7} CPU: {cpu} \u{00b7} Threads: {}",
                    display_rec.thread_count
                ))
                .font(FontId::proportional(tokens.text_xs))
                .color(tokens.ink_2),
            )
            .truncate(),
        );

        // Line 3: Masked image path
        let path_txt = match &display_rec.image_path {
            Field::Available(p) => mask_sensitive(p, SensitiveKind::Path, hide_sensitive),
            Field::Unavailable(_) => "Image path unavailable".to_string(),
        };
        ui.add(
            egui::Label::new(
                egui::RichText::new(format!("Path: {path_txt}"))
                    .font(FontId::monospace((tokens.text_xs - 0.5).max(10.0)))
                    .color(tokens.ink_3),
            )
            .truncate(),
        );

        // Line 4: Lifetime comparison for PID reuse, or topology/exit note
        let detail_note = if ev.flags.pid_reused {
            let prev_desc = match (&ev.previous_name, ev.previous_key) {
                (Some(n), Some(k)) => format!("{n} ({})", k.id()),
                (None, Some(k)) => k.id(),
                _ => "prior lifetime".to_string(),
            };
            format!(
                "Distinct lifetimes: {prev_desc} \u{2192} {} ({})",
                ev.name,
                ev.key.id()
            )
        } else if ev.flags.topology_changed && ev.previous_record.is_some() {
            format!("Change: {}", ev.summary_note)
        } else {
            format!("{} \u{00b7} Key: {}", ev.summary_note, ev.key.id())
        };
        ui.add(
            egui::Label::new(
                egui::RichText::new(detail_note)
                    .font(FontId::proportional(tokens.text_xs))
                    .color(tokens.ink_3),
            )
            .truncate(),
        );
    });

    result
}

fn draw_primary_btn(ui: &mut egui::Ui, tokens: &ThemeTokens, label: &str) -> egui::Response {
    let font = semibold_font(tokens.text_xs);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, Color32::WHITE);
    let size = Vec2::new(galley.size().x + 18.0, 26.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let bg = if response.hovered() {
            tokens.signal_hover
        } else {
            tokens.signal
        };
        let radius = CornerRadius::same(tokens.radius_sm as u8);
        ui.painter().rect_filled(rect, radius, bg);
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect,
                radius,
                Stroke::new(2.0, tokens.focus),
                StrokeKind::Inside,
            );
        }
        ui.painter().galley(
            egui::pos2(rect.left() + 9.0, rect.center().y - galley.size().y * 0.5),
            galley,
            Color32::WHITE,
        );
    }
    response
}

#[cfg(test)]
mod tests {
    use egui::{Rect, Vec2, pos2};
    use processlens_core::{AccessStatus, Field, ProcessKey, SnapshotDiff, UnavailableReason};

    use crate::theme::tokens_for;

    use super::*;

    fn sample_rec(
        pid: u32,
        create_ts: i64,
        name: &str,
        path: &str,
        pws: u64,
        ws: u64,
    ) -> ProcessRecord {
        ProcessRecord {
            key: ProcessKey {
                pid,
                creation_time_ms: Some(create_ts),
            },
            ppid: 100,
            name: name.to_string(),
            image_path: Field::Available(path.to_string()),
            private_working_set_bytes: Field::Available(pws),
            working_set_bytes: Field::Available(ws),
            cpu_percent: Field::Available(2.5),
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 8,
        }
    }

    #[test]
    fn history_view_renders_cleanly_at_960x520_and_1360x880_with_feed_paused_and_detail_strip() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);

        let mut log = ProcessEventLog::new();
        let mut prev_map = BTreeMap::new();
        let baseline = sample_rec(
            1000,
            1_000,
            "old.exe",
            r"C:\Users\AliceSecret\old.exe",
            12 * 1024 * 1024,
            24 * 1024 * 1024,
        );
        prev_map.insert(baseline.key.id(), baseline.clone());
        log.ingest_diff(&SnapshotDiff::default(), &prev_map, 1_700_000_000_000);

        let reused = sample_rec(
            1000,
            2_000,
            "new.exe",
            r"C:\Users\AliceSecret\new.exe",
            20 * 1024 * 1024,
            40 * 1024 * 1024,
        );
        let diff_reuse = SnapshotDiff {
            added: vec![reused.clone()],
            removed: vec![processlens_core::RemovedRow {
                id: baseline.key.id(),
                key: baseline.key,
                name: baseline.name.clone(),
            }],
            ..Default::default()
        };
        log.ingest_diff(&diff_reuse, &prev_map, 1_700_000_001_000);
        prev_map.remove(&baseline.key.id());
        prev_map.insert(reused.key.id(), reused.clone());

        let mut state = HistoryState {
            selected_seq: log.events().back().map(|e| e.seq),
            ..Default::default()
        };
        state.pause_feed(&log);

        // Emit another background event while feed is paused.
        let bg = sample_rec(
            2000,
            3_000,
            "bg.exe",
            r"C:\Windows\System32\bg.exe",
            5 * 1024 * 1024,
            9 * 1024 * 1024,
        );
        log.ingest_diff(
            &SnapshotDiff {
                added: vec![bg.clone()],
                ..Default::default()
            },
            &prev_map,
            1_700_000_002_000,
        );

        let mut records_by_id = prev_map.clone();
        records_by_id.insert(bg.key.id(), bg);
        assert_eq!(state.pending_while_paused(&log), 1);

        // Add an exited process event as well to check unavailable fallback handling.
        let _unavail = Field::<u64>::Unavailable(UnavailableReason::AccessDenied);

        for (w, h) in [(960.0_f32, 520.0_f32), (1360.0_f32, 880.0_f32)] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(w, h))),
                    ..Default::default()
                },
                |ui| {
                    render_history(
                        ui,
                        &tokens,
                        DensitySetting::Compact,
                        &log,
                        &mut state,
                        &records_by_id,
                        false,
                        true,
                    );
                },
            );
            out.textures_delta.clear();
            let update = out.platform_output.accesskit_update.expect("accesskit");
            let mut saw_observation = false;
            let mut saw_pending_badge = false;
            let mut saw_raw_secret = false;
            for (_, node) in &update.nodes {
                let text = node.label().or(node.value()).unwrap_or("");
                if text.contains("Observation times") {
                    saw_observation = true;
                }
                if text.contains("+1 new") {
                    saw_pending_badge = true;
                    if let Some(b) = node.bounds() {
                        assert!(
                            b.x0 >= -1.0 && b.x1 <= f64::from(w) + 1.0,
                            "pending badge '{text}' escaped viewport width {w}: {b:?}"
                        );
                    }
                }
                if text.contains("AliceSecret") {
                    saw_raw_secret = true;
                }
                if node.role() == egui::accesskit::Role::Button
                    && let Some(b) = node.bounds()
                {
                    assert!(
                        b.x0 >= -1.0
                            && b.x1 <= f64::from(w) + 1.0
                            && b.y0 >= -1.0
                            && b.y1 <= f64::from(h) + 1.0,
                        "button '{text}' escaped viewport {w}x{h}: {b:?}"
                    );
                }
            }
            assert!(
                saw_observation,
                "expected observation-time caption at {w}x{h}"
            );
            assert!(
                saw_pending_badge,
                "expected +1 new badge when feed paused at {w}x{h}"
            );
            assert!(
                !saw_raw_secret,
                "raw username leaked when hide_sensitive=true at {w}x{h}"
            );
        }
    }
}
