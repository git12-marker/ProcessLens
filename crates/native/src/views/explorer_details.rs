//! Explorer Details side pane showing process metadata, parent link, and signature checks.

use std::collections::{BTreeMap, HashMap};

use egui::{
    Align, Color32, CornerRadius, FontId, Layout, Margin, Rect, Response, Sense, Stroke,
    StrokeKind, UiBuilder, Vec2, pos2,
};
use processlens_core::{
    AccessStatus, DensitySetting, Field, ParentLinkSummary, ProcessKey, ProcessMetricSeries,
    ProcessRecord, QuickDetail, RelationState, SensitiveKind, SignatureInfo, SignatureStatus,
    TimestampMs, WhyTarget, elevation_label, format_bytes, format_cpu, mask_sensitive,
    signature_status_label, state_label, unavailable_text,
};

use crate::a11y::{annotate_named_button, annotate_toggle_button};
use crate::icons::{IconName, draw_icon};
use crate::os::{format_date_time_local, format_time_local};
use crate::theme::{BadgeTone, ThemeTokens, bold_font, semibold_font, state_chip};

/// Duration (in seconds) that a copy control shows `"Copied"` feedback.
pub const COPIED_FEEDBACK_SECS: f64 = 1.6;

const KV_LABEL_WIDTH: f32 = 92.0;
const KV_COL_GAP: f32 = 10.0;
const KV_ROW_GAP: f32 = 6.0;

/// Which detail field is currently showing `"Copied"` feedback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopiedField {
    ImagePath,
    CommandLine,
}

/// Hard upper bound on cached per-process signature states retained in memory.
pub const MAX_SIGNATURE_STATES: usize = 512;

/// Offline Authenticode signature verification state for a single [`ProcessKey`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SignatureState {
    pub info: Option<SignatureInfo>,
    pub loading: bool,
    pub error: Option<String>,
    pub request_gen: u64,
}

/// Explorer selection, quick-detail loading, exited-process pinning, and per-key signatures.
#[derive(Debug, Clone, Default)]
pub struct SelectionState {
    pub selected_id: Option<String>,
    pub selected_key: Option<ProcessKey>,
    pub pinned_record: Option<ProcessRecord>,
    pub exited_at_ms: Option<TimestampMs>,
    pub detail: Option<QuickDetail>,
    pub detail_loading: bool,
    pub detail_error: Option<String>,
    pub detail_gen: u64,
    pub signatures: HashMap<ProcessKey, SignatureState>,
    pub copied_field: Option<CopiedField>,
    pub copied_until: Option<f64>,
}

impl SelectionState {
    /// Returns the live record if still present, otherwise the frozen `pinned_record`.
    pub fn current_record<'a>(
        &'a self,
        records_by_id: &'a BTreeMap<String, ProcessRecord>,
    ) -> Option<&'a ProcessRecord> {
        let id = self.selected_id.as_deref()?;
        records_by_id.get(id).or(self.pinned_record.as_ref())
    }

    /// Selects `record`, resetting transient detail/exit state. Returns `true` if a fresh detail fetch is needed.
    pub fn select(&mut self, record: ProcessRecord) -> bool {
        let id = record.key.id();
        if self.selected_id.as_deref() == Some(id.as_str()) && self.exited_at_ms.is_none() {
            return false;
        }
        self.selected_id = Some(id);
        self.selected_key = Some(record.key);
        self.pinned_record = Some(record);
        self.exited_at_ms = None;
        self.detail = None;
        self.detail_loading = true;
        self.detail_error = None;
        self.copied_field = None;
        self.copied_until = None;
        true
    }

    /// Pins an exited process's last-observed record in Explorer Details without
    /// triggering a live detail fetch.
    pub fn select_exited(&mut self, record: ProcessRecord, exited_at_ms: TimestampMs) {
        let key = record.key;
        self.selected_id = Some(key.id());
        self.selected_key = Some(key);
        self.pinned_record = Some(record);
        self.detail = None;
        self.detail_loading = false;
        self.detail_error = None;
        self.exited_at_ms = Some(exited_at_ms);
        self.copied_field = None;
        self.copied_until = None;
    }

    /// Matches a parent link strictly by exact [`ProcessKey`] (never falls back to bare `pid`).
    pub fn select_parent(
        &mut self,
        parent_key: ProcessKey,
        records_by_id: &BTreeMap<String, ProcessRecord>,
    ) -> Option<ProcessKey> {
        let id = parent_key.id();
        let parent = records_by_id.get(&id)?;
        if parent.key != parent_key {
            return None;
        }
        if self.select(parent.clone()) {
            Some(parent.key)
        } else {
            None
        }
    }

    /// Updates `pinned_record` from the latest snapshot while the selected process is still alive.
    pub fn sync_pinned_snapshot(&mut self, records_by_id: &BTreeMap<String, ProcessRecord>) {
        if self.exited_at_ms.is_some() {
            return;
        }
        let Some(id) = self.selected_id.as_deref() else {
            return;
        };
        if let Some(live) = records_by_id.get(id) {
            self.pinned_record = Some(live.clone());
        }
    }

    /// Pins the selected process when its exact ID appears in `removed_ids`, returning a polite announcement.
    pub fn handle_process_removed(
        &mut self,
        removed_ids: &[String],
        removed_at_ms: TimestampMs,
    ) -> Option<String> {
        let selected_id = self.selected_id.as_deref()?;
        if self.exited_at_ms.is_some() || !removed_ids.iter().any(|id| id == selected_id) {
            return None;
        }
        self.exited_at_ms = Some(removed_at_ms);
        let name = self
            .pinned_record
            .as_ref()
            .map(|r| r.name.clone())
            .or_else(|| self.selected_key.map(|k| format!("PID {}", k.pid)))
            .unwrap_or_else(|| "Selected process".to_string());
        Some(format!(
            "{name} exited at {}.",
            format_time_local(Some(removed_at_ms))
        ))
    }

    /// Applies a `WorkerResponse::Detail`, discarding stale generations or mismatched keys.
    pub fn handle_detail_response(
        &mut self,
        generation: u64,
        key: ProcessKey,
        result: Result<QuickDetail, String>,
    ) -> bool {
        if generation != self.detail_gen || self.selected_key != Some(key) {
            return false;
        }
        self.detail_loading = false;
        match result {
            Ok(detail) => {
                if let Some(Field::Available(sig)) = &detail.signature {
                    let entry = self.signatures.entry(key).or_default();
                    if !entry.loading && entry.info.is_none() && entry.error.is_none() {
                        entry.info = Some(sig.clone());
                    }
                }
                self.detail = Some(detail);
                self.detail_error = None;
            }
            Err(err) => {
                self.detail_error = Some(err);
            }
        }
        true
    }

    /// Marks offline signature verification in flight for `key`.
    ///
    /// Clears `loading` on any other key because `NativeBackend` supersedes earlier
    /// queued signature jobs under a single generation counter without emitting a response.
    pub fn begin_signature_request(&mut self, key: ProcessKey, request_gen: u64) {
        for (existing_key, state) in &mut self.signatures {
            if *existing_key != key {
                state.loading = false;
            }
        }
        let entry = self.signatures.entry(key).or_default();
        entry.loading = true;
        entry.error = None;
        entry.request_gen = request_gen;
    }

    /// Applies a `WorkerResponse::Signature` strictly to `signatures[key]`.
    pub fn handle_signature_response(
        &mut self,
        generation: u64,
        key: ProcessKey,
        result: Result<Field<SignatureInfo>, String>,
    ) -> Option<String> {
        let entry = self.signatures.get_mut(&key)?;
        if entry.request_gen != generation {
            return None;
        }
        entry.loading = false;
        match result {
            Ok(Field::Available(info)) => {
                entry.info = Some(info);
                entry.error = None;
            }
            Ok(Field::Unavailable(reason)) => {
                entry.info = None;
                entry.error = Some(unavailable_text(&reason));
            }
            Err(err) => {
                entry.error = Some(err);
            }
        }
        (self.selected_key == Some(key)).then(|| "Signature check completed.".to_string())
    }

    /// Prunes exited signature states while keeping live keys, active selection, and `keep_extra`.
    ///
    /// Also enforces [`MAX_SIGNATURE_STATES`] by dropping non-loading, unpinned entries.
    pub fn retain_keys(
        &mut self,
        live_keys: &std::collections::BTreeSet<ProcessKey>,
        keep_extra: &[ProcessKey],
    ) {
        let selected = self.selected_key;
        self.signatures.retain(|k, st| {
            st.loading || Some(*k) == selected || keep_extra.contains(k) || live_keys.contains(k)
        });
        if self.signatures.len() > MAX_SIGNATURE_STATES {
            let excess = self.signatures.len() - MAX_SIGNATURE_STATES;
            let to_drop: Vec<ProcessKey> = self
                .signatures
                .iter()
                .filter(|(k, st)| !st.loading && Some(**k) != selected && !keep_extra.contains(*k))
                .take(excess)
                .map(|(k, _)| *k)
                .collect();
            for key in to_drop {
                self.signatures.remove(&key);
            }
        }
    }

    /// Returns the signature state for the currently selected key, if any.
    pub fn selected_signature(&self) -> Option<&SignatureState> {
        self.selected_key
            .as_ref()
            .and_then(|key| self.signatures.get(key))
    }

    /// Clears expired `"Copied"` feedback at `now_s` (egui time in seconds).
    pub fn expire_copied_feedback(&mut self, now_s: f64) -> bool {
        if let Some(until) = self.copied_until
            && now_s >= until
        {
            self.copied_field = None;
            self.copied_until = None;
            return true;
        }
        false
    }

    /// Records `"Copied"` feedback starting at `now_s` for [`COPIED_FEEDBACK_SECS`].
    pub fn mark_copied(&mut self, field: CopiedField, now_s: f64) {
        self.copied_field = Some(field);
        self.copied_until = Some(now_s + COPIED_FEEDBACK_SECS);
    }
}

/// Actions emitted by [`render_explorer_details`].
#[derive(Debug, Clone, PartialEq)]
pub enum ExplorerDetailsAction {
    None,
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
}

/// Renders the right-hand Explorer Details pane for the currently selected (or exited) process.
#[allow(clippy::too_many_arguments)]
pub fn render_explorer_details(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    density: DensitySetting,
    record: Option<&ProcessRecord>,
    selection: &SelectionState,
    series: Option<&ProcessMetricSeries>,
    monitoring_paused: bool,
    hide_sensitive: bool,
) -> ExplorerDetailsAction {
    let mut action = ExplorerDetailsAction::None;
    let pane_rect = ui.max_rect();
    ui.painter()
        .rect_filled(pane_rect, CornerRadius::ZERO, tokens.paper_2);

    ui.scope_builder(
        UiBuilder::new()
            .id_salt("explorer_details_aside")
            .accessibility_role(egui::accesskit::Role::Complementary)
            .accessibility_label("Selected process details"),
        |ui| {
            ui.set_clip_rect(pane_rect);
            let Some(record) = record else {
                render_empty_selection(ui, tokens);
                return;
            };

            egui::ScrollArea::vertical()
                .id_salt("explorer_details_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let pad = tokens.panel_padding(density);

                    if let Some(exited_at_ms) = selection.exited_at_ms {
                        render_exited_banner(ui, tokens, &record.name, exited_at_ms);
                    }

                    let header_action = render_header(ui, tokens, pad, record, hide_sensitive);
                    if header_action != ExplorerDetailsAction::None {
                        action = header_action;
                    }

                    render_metrics_section(
                        ui,
                        tokens,
                        pad,
                        record,
                        selection.detail.as_ref(),
                        series,
                        monitoring_paused,
                        selection.exited_at_ms.is_some(),
                    );

                    if selection.detail_loading && selection.detail.is_none() {
                        render_detail_skeleton(ui, tokens, pad);
                    } else if let Some(err) = &selection.detail_error
                        && selection.detail.is_none()
                    {
                        if render_detail_error(ui, tokens, pad, err) {
                            action = ExplorerDetailsAction::RetryDetail;
                        }
                    } else if let Some(detail) = &selection.detail {
                        let identity_action = render_identity_section(
                            ui,
                            tokens,
                            pad,
                            record,
                            detail,
                            hide_sensitive,
                            selection.copied_field,
                        );
                        if action == ExplorerDetailsAction::None
                            && identity_action != ExplorerDetailsAction::None
                        {
                            action = identity_action;
                        }

                        let cmd_action = render_command_section(
                            ui,
                            tokens,
                            pad,
                            detail,
                            hide_sensitive,
                            selection.copied_field,
                        );
                        if action == ExplorerDetailsAction::None
                            && cmd_action != ExplorerDetailsAction::None
                        {
                            action = cmd_action;
                        }

                        let sig_action = render_signature_section(
                            ui,
                            tokens,
                            pad,
                            record,
                            detail,
                            selection.selected_signature(),
                        );
                        if action == ExplorerDetailsAction::None
                            && sig_action != ExplorerDetailsAction::None
                        {
                            action = sig_action;
                        }

                        render_footer_note(ui, tokens, pad);
                    }
                });
        },
    );

    action
}

fn render_empty_selection(ui: &mut egui::Ui, tokens: &ThemeTokens) {
    let rect = ui.available_rect_before_wrap();
    ui.vertical_centered(|ui| {
        ui.add_space((rect.height() * 0.34).max(48.0));
        let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
        draw_icon(ui.painter(), icon_rect, IconName::Map, tokens.ink_3);
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new("Select a process")
                .font(semibold_font(tokens.text_md))
                .color(tokens.ink),
        );
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(
                    "Choose any row in the list to inspect quick facts, parent evidence, and open its Process Graph.",
                )
                .font(FontId::proportional(tokens.text_sm))
                .color(tokens.ink_2),
            )
            .wrap(),
        );
    });
}

fn render_exited_banner(ui: &mut egui::Ui, tokens: &ThemeTokens, name: &str, exited_at_ms: i64) {
    let time_str = format_time_local(Some(exited_at_ms));
    let frame_resp = egui::Frame::new()
        .fill(tokens.exited_soft)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut job = egui::text::LayoutJob::default();
            job.append(
                name,
                0.0,
                egui::TextFormat {
                    font_id: bold_font(tokens.text_xs),
                    color: tokens.exited,
                    ..Default::default()
                },
            );
            job.append(
                " exited at ",
                0.0,
                egui::TextFormat {
                    font_id: FontId::proportional(tokens.text_xs),
                    color: tokens.exited,
                    ..Default::default()
                },
            );
            job.append(
                &time_str,
                0.0,
                egui::TextFormat {
                    font_id: FontId::monospace(tokens.text_xs),
                    color: tokens.exited,
                    ..Default::default()
                },
            );
            job.append(
                ". Showing last observed values.",
                0.0,
                egui::TextFormat {
                    font_id: FontId::proportional(tokens.text_xs),
                    color: tokens.exited,
                    ..Default::default()
                },
            );
            ui.add(egui::Label::new(job).wrap());
        });
    let r = frame_resp.response.rect;
    ui.painter().hline(
        r.x_range(),
        r.bottom() - 0.5,
        Stroke::new(1.0, tokens.exited_border),
    );
    ui.ctx()
        .accesskit_node_builder(frame_resp.response.id, |node| {
            node.set_role(egui::accesskit::Role::Status);
            node.set_label(format!(
                "{name} exited at {time_str}. Showing last observed values."
            ));
        });
}

fn detail_section(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    pad: f32,
    bottom_border: bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let margin = pad.round() as i8;
    let resp = egui::Frame::new()
        .inner_margin(Margin::same(margin))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = tokens.space_2;
                add_contents(ui);
            });
        })
        .response;
    if bottom_border {
        let r = resp.rect;
        ui.painter()
            .hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, tokens.rule));
    }
}

fn render_header(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    pad: f32,
    record: &ProcessRecord,
    hide_sensitive: bool,
) -> ExplorerDetailsAction {
    let mut action = ExplorerDetailsAction::None;
    detail_section(ui, tokens, pad, true, |ui| {
        ui.horizontal_top(|ui| {
            let text_w = (ui.available_width() - 36.0).max(80.0);
            ui.vertical(|ui| {
                ui.set_max_width(text_w);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&record.name)
                            .font(semibold_font(tokens.text_lg))
                            .color(tokens.ink),
                    )
                    .wrap(),
                );
                let started = format_date_time_local(record.key.creation_time_ms);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!(
                            "PID {}  ·  Started {started}",
                            record.key.pid
                        ))
                        .font(FontId::monospace(tokens.text_xs))
                        .color(tokens.ink_2),
                    )
                    .wrap(),
                );
            });

            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                let (icon, label) = if hide_sensitive {
                    (IconName::EyeOff, "Show sensitive values")
                } else {
                    (IconName::Eye, "Hide sensitive values")
                };
                let eye_resp =
                    draw_icon_toggle_btn(ui, tokens, Vec2::splat(28.0), 15.0, icon, hide_sensitive)
                        .on_hover_text(label);
                annotate_toggle_button(&eye_resp, label, hide_sensitive);
                if eye_resp.clicked() {
                    action = ExplorerDetailsAction::ToggleHideSensitive;
                }
            });
        });

        let open_resp = draw_primary_button(
            ui,
            tokens,
            IconName::Map,
            "Open Process Graph",
            Some(IconName::ArrowRight),
        );
        annotate_named_button(&open_resp, "Open Process Graph");
        if open_resp.clicked() {
            action = ExplorerDetailsAction::OpenRoadmap(record.clone());
        }
    });
    action
}

#[allow(clippy::too_many_arguments)]
fn render_metrics_section(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    pad: f32,
    record: &ProcessRecord,
    detail: Option<&QuickDetail>,
    series: Option<&ProcessMetricSeries>,
    monitoring_paused: bool,
    is_exited: bool,
) {
    let cpu_text = match record.cpu_percent {
        Field::Available(v) => format_cpu(Some(v)),
        Field::Unavailable(_) => "—".to_string(),
    };
    // Private WS strictly never falls back to working_set_bytes.
    let private_ws_text = match record.private_working_set_bytes {
        Field::Available(v) => format_bytes(Some(v)),
        Field::Unavailable(_) => "—".to_string(),
    };
    let commit_text = match detail.map(|d| &d.commit_bytes) {
        Some(Field::Available(v)) => format_bytes(Some(*v)),
        _ => "—".to_string(),
    };

    detail_section(ui, tokens, pad, true, |ui| {
        let gap = tokens.space_2;
        let card_w = ((ui.available_width() - gap * 2.0) / 3.0).max(52.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            draw_metric_card(ui, tokens, card_w, "CPU", &cpu_text);
            draw_metric_card(ui, tokens, card_w, "Private WS", &private_ws_text);
            draw_metric_card(ui, tokens, card_w, "Commit", &commit_text);
        });
        crate::views::sparkline::render_detail_sparklines(
            ui,
            tokens,
            series,
            monitoring_paused,
            is_exited,
        );
    });
}

fn draw_metric_card(ui: &mut egui::Ui, tokens: &ThemeTokens, width: f32, label: &str, value: &str) {
    let resp = egui::Frame::new()
        .fill(tokens.paper)
        .stroke(Stroke::new(1.0, tokens.rule))
        .corner_radius(CornerRadius::same(tokens.radius_sm as u8))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width((width - 18.0).max(30.0));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    egui::RichText::new(label)
                        .font(FontId::proportional(tokens.text_xs))
                        .color(tokens.ink_3),
                );
                ui.label(
                    egui::RichText::new(value)
                        .font(FontId::monospace(tokens.text_sm))
                        .color(tokens.ink),
                );
            });
        })
        .response;
    ui.ctx().accesskit_node_builder(resp.id, |node| {
        node.set_role(egui::accesskit::Role::Group);
        node.set_label(format!("{label}: {value}"));
    });
}

fn render_detail_skeleton(ui: &mut egui::Ui, tokens: &ThemeTokens, pad: f32) {
    detail_section(ui, tokens, pad, false, |ui| {
        let avail_w = ui.available_width();
        for frac in [0.60_f32, 0.90, 0.75] {
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new((avail_w * frac).max(40.0), 12.0), Sense::hover());
            if ui.is_rect_visible(rect) {
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::same(tokens.radius_xs as u8),
                    tokens.paper_3,
                );
            }
        }
    });
}

fn render_detail_error(ui: &mut egui::Ui, tokens: &ThemeTokens, pad: f32, error: &str) -> bool {
    let mut retry = false;
    detail_section(ui, tokens, pad, false, |ui| {
        ui.add(
            egui::Label::new(
                egui::RichText::new(error)
                    .font(FontId::proportional(tokens.text_xs))
                    .color(tokens.danger),
            )
            .wrap(),
        );
        let resp = draw_small_button(ui, tokens, None, "Try again", true, false);
        annotate_named_button(&resp, "Try again");
        if resp.clicked() {
            retry = true;
        }
    });
    retry
}

#[allow(clippy::too_many_arguments)]
fn render_identity_section(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    pad: f32,
    record: &ProcessRecord,
    detail: &QuickDetail,
    hide_sensitive: bool,
    copied_field: Option<CopiedField>,
) -> ExplorerDetailsAction {
    let mut action = ExplorerDetailsAction::None;
    detail_section(ui, tokens, pad, true, |ui| {
        ui.label(
            egui::RichText::new("Identity & origin")
                .font(semibold_font(tokens.text_xs))
                .color(tokens.ink_2),
        );
        ui.spacing_mut().item_spacing.y = KV_ROW_GAP;

        // Parent
        kv_row(ui, tokens, "Parent", |ui| {
            if let Some(parent_link) = &detail.parent_link {
                let p_action = render_parent_link(ui, tokens, record, parent_link);
                if p_action != ExplorerDetailsAction::None {
                    action = p_action;
                }
            } else {
                ui.label(
                    egui::RichText::new("None (root process)")
                        .font(FontId::proportional(tokens.text_sm))
                        .color(tokens.ink_3),
                );
            }
        });

        // User
        kv_row(ui, tokens, "User", |ui| match &detail.user {
            Field::Available(user) => {
                let shown = mask_sensitive(user, SensitiveKind::User, hide_sensitive);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(shown)
                            .font(FontId::proportional(tokens.text_sm))
                            .color(tokens.ink),
                    )
                    .wrap(),
                );
            }
            Field::Unavailable(reason) => {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(unavailable_text(reason))
                            .font(FontId::proportional(tokens.text_sm))
                            .color(tokens.ink_3),
                    )
                    .wrap(),
                );
            }
        });

        // Elevation
        kv_row(ui, tokens, "Elevation", |ui| match &detail.elevation {
            Field::Available(level) => {
                ui.label(
                    egui::RichText::new(elevation_label(*level))
                        .font(FontId::proportional(tokens.text_sm))
                        .color(tokens.ink),
                );
            }
            Field::Unavailable(reason) => {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(unavailable_text(reason))
                            .font(FontId::proportional(tokens.text_sm))
                            .color(tokens.ink_3),
                    )
                    .wrap(),
                );
            }
        });

        // Session
        kv_row(ui, tokens, "Session", |ui| match detail.session_id {
            Field::Available(sid) => {
                ui.label(
                    egui::RichText::new(sid.to_string())
                        .font(FontId::monospace(tokens.text_sm))
                        .color(tokens.ink),
                );
            }
            Field::Unavailable(_) => {
                ui.label(
                    egui::RichText::new("—")
                        .font(FontId::monospace(tokens.text_sm))
                        .color(tokens.ink_3),
                );
            }
        });

        // Image path (+ Copy icon hidden when masked)
        kv_row(ui, tokens, "Image path", |ui| match &detail.image_path {
            Field::Available(raw_path) => {
                let shown = mask_sensitive(raw_path, SensitiveKind::Path, hide_sensitive);
                let show_copy = !hide_sensitive;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let text_w =
                        (ui.available_width() - if show_copy { 28.0 } else { 0.0 }).max(32.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(text_w, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(shown)
                                        .font(FontId::monospace(tokens.text_xs))
                                        .color(tokens.ink),
                                )
                                .wrap(),
                            );
                        },
                    );
                    if show_copy {
                        let is_copied = copied_field == Some(CopiedField::ImagePath);
                        let icon = if is_copied {
                            IconName::Check
                        } else {
                            IconName::Copy
                        };
                        let resp = draw_icon_toggle_btn(
                            ui,
                            tokens,
                            Vec2::splat(22.0),
                            12.0,
                            icon,
                            is_copied,
                        )
                        .on_hover_text("Copy image path");
                        annotate_named_button(&resp, "Copy image path");
                        if resp.clicked() {
                            action = ExplorerDetailsAction::Copy {
                                field: CopiedField::ImagePath,
                                label: "Image path",
                                value: raw_path.clone(),
                            };
                        }
                    }
                });
            }
            Field::Unavailable(reason) => {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(unavailable_text(reason))
                            .font(FontId::proportional(tokens.text_sm))
                            .color(tokens.ink_3),
                    )
                    .wrap(),
                );
            }
        });
    });
    action
}

fn render_parent_link(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    record: &ProcessRecord,
    parent_link: &ParentLinkSummary,
) -> ExplorerDetailsAction {
    let mut action = ExplorerDetailsAction::None;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        if let (Some(parent_key), Some(parent_name)) =
            (parent_link.parent_key, parent_link.parent_name.as_deref())
        {
            let link_text = format!("{parent_name} ({})", parent_link.reported_ppid);
            let resp = draw_link_button(ui, tokens, &link_text, tokens.text_sm);
            annotate_named_button(&resp, &link_text);
            if resp.clicked() {
                action = ExplorerDetailsAction::SelectParent(parent_key);
            }
        } else {
            ui.label(
                egui::RichText::new(format!("PID {}", parent_link.reported_ppid))
                    .font(FontId::monospace(tokens.text_sm))
                    .color(tokens.ink),
            );
        }

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
            let (tone, icon) = match parent_link.state {
                RelationState::ReportedByWindows => (BadgeTone::Reported, IconName::Check),
                RelationState::Inferred => (BadgeTone::Inferred, IconName::Help),
                RelationState::Unavailable => (BadgeTone::Unavailable, IconName::Help),
            };
            let chip_label = state_label(parent_link.state, parent_link.inference);
            state_chip(ui, tokens, tone, Some(icon), &chip_label);

            let why_resp = draw_link_button(ui, tokens, "Why?", tokens.text_xs);
            annotate_named_button(&why_resp, "Why?");
            if why_resp.clicked() {
                action = ExplorerDetailsAction::OpenWhy(WhyTarget {
                    title: format!("Parent link for {}", record.name),
                    subtitle: Some(format!("Reported PPID {}", parent_link.reported_ppid)),
                    state: parent_link.state,
                    inference: parent_link.inference,
                    evidence: parent_link.evidence.clone(),
                    exited_at_ms: None,
                });
            }
        });
    });
    action
}

fn render_command_section(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    pad: f32,
    detail: &QuickDetail,
    hide_sensitive: bool,
    copied_field: Option<CopiedField>,
) -> ExplorerDetailsAction {
    let mut action = ExplorerDetailsAction::None;
    detail_section(ui, tokens, pad, true, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Command line")
                    .font(semibold_font(tokens.text_xs))
                    .color(tokens.ink_2),
            );
            if let Field::Available(raw_cmd) = &detail.command_line
                && !hide_sensitive
            {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let is_copied = copied_field == Some(CopiedField::CommandLine);
                    let (icon, label) = if is_copied {
                        (IconName::Check, "Copied")
                    } else {
                        (IconName::Copy, "Copy")
                    };
                    let resp = draw_small_button(ui, tokens, Some(icon), label, true, true);
                    annotate_named_button(&resp, label);
                    if resp.clicked() {
                        action = ExplorerDetailsAction::Copy {
                            field: CopiedField::CommandLine,
                            label: "Command line",
                            value: raw_cmd.clone(),
                        };
                    }
                });
            }
        });

        match &detail.command_line {
            Field::Available(raw_cmd) => {
                let shown = mask_sensitive(raw_cmd, SensitiveKind::Command, hide_sensitive);
                egui::Frame::new()
                    .fill(tokens.paper)
                    .stroke(Stroke::new(1.0, tokens.rule))
                    .corner_radius(CornerRadius::same(tokens.radius_sm as u8))
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(shown)
                                    .font(FontId::monospace(tokens.text_xs))
                                    .color(tokens.ink),
                            )
                            .wrap(),
                        );
                    });
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(
                            "Best effort from process memory; a process can alter its own command line string.",
                        )
                        .font(FontId::proportional(tokens.text_xs))
                        .color(tokens.ink_3),
                    )
                    .wrap(),
                );
            }
            Field::Unavailable(reason) => {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(unavailable_text(reason))
                            .font(FontId::proportional(tokens.text_xs))
                            .color(tokens.ink_3),
                    )
                    .wrap(),
                );
            }
        }
    });
    action
}

fn render_signature_section(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    pad: f32,
    record: &ProcessRecord,
    detail: &QuickDetail,
    sig_state: Option<&SignatureState>,
) -> ExplorerDetailsAction {
    let mut action = ExplorerDetailsAction::None;
    let sig_info = sig_state.and_then(|s| s.info.as_ref());
    let sig_loading = sig_state.is_some_and(|s| s.loading);
    let sig_error = sig_state.and_then(|s| s.error.as_deref());

    detail_section(ui, tokens, pad, true, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Signature (offline)")
                    .font(semibold_font(tokens.text_xs))
                    .color(tokens.ink_2),
            );
            if sig_info.is_none() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let enabled = !sig_loading && record.access == AccessStatus::Accessible;
                    let label = if sig_loading { "Checking…" } else { "Verify" };
                    let resp = draw_small_button(ui, tokens, None, label, enabled, false);
                    ui.ctx().accesskit_node_builder(resp.id, |node| {
                        node.set_role(egui::accesskit::Role::Button);
                        node.set_label(label);
                        if enabled {
                            node.add_action(egui::accesskit::Action::Click);
                        } else {
                            node.set_disabled();
                            node.remove_action(egui::accesskit::Action::Click);
                        }
                    });
                    if resp.clicked() && enabled {
                        action = ExplorerDetailsAction::VerifySignature(record.key);
                    }
                });
            }
        });

        if let Some(err) = sig_error {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(err)
                        .font(FontId::proportional(tokens.text_xs))
                        .color(tokens.danger),
                )
                .wrap(),
            );
            let retry_resp = draw_small_button(ui, tokens, None, "Try again", !sig_loading, false);
            annotate_named_button(&retry_resp, "Try again");
            if retry_resp.clicked() && !sig_loading {
                action = ExplorerDetailsAction::VerifySignature(record.key);
            }
        } else if let Some(sig) = sig_info {
            let (tone, icon) = match sig.status {
                SignatureStatus::EmbeddedVerified => (BadgeTone::Reported, IconName::Check),
                SignatureStatus::Invalid => (BadgeTone::Danger, IconName::Lock),
                _ => (BadgeTone::Unavailable, IconName::Lock),
            };
            let mut chip_text = signature_status_label(sig.status).to_string();
            if let Field::Available(signer) = &sig.signer {
                chip_text.push_str(" — ");
                chip_text.push_str(signer);
            }
            let chip_resp = state_chip(ui, tokens, tone, Some(icon), &chip_text);
            let _ = chip_resp.on_hover_text(chip_text);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&sig.note)
                        .font(FontId::proportional(tokens.text_xs))
                        .color(tokens.ink_3),
                )
                .wrap(),
            );
        } else {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(
                        "Checks embedded Authenticode signatures offline using cached certificates only.",
                    )
                    .font(FontId::proportional(tokens.text_xs))
                    .color(tokens.ink_3),
                )
                .wrap(),
            );
        }

        ui.add_space(6.0);
        ui.label(
            egui::RichText::new("File metadata (unverified)")
                .font(semibold_font(tokens.text_xs))
                .color(tokens.ink_2),
        );
        match &detail.file_metadata {
            Field::Available(meta) => {
                ui.spacing_mut().item_spacing.y = KV_ROW_GAP;
                kv_row(ui, tokens, "Company", |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(meta.company_name.as_deref().unwrap_or("—"))
                                .font(FontId::proportional(tokens.text_sm))
                                .color(tokens.ink),
                        )
                        .wrap(),
                    );
                });
                kv_row(ui, tokens, "Product", |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(meta.product_name.as_deref().unwrap_or("—"))
                                .font(FontId::proportional(tokens.text_sm))
                                .color(tokens.ink),
                        )
                        .wrap(),
                    );
                });
                kv_row(ui, tokens, "Version", |ui| {
                    ui.label(
                        egui::RichText::new(meta.file_version.as_deref().unwrap_or("—"))
                            .font(FontId::monospace(tokens.text_sm))
                            .color(tokens.ink),
                    );
                });
            }
            Field::Unavailable(reason) => {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(unavailable_text(reason))
                            .font(FontId::proportional(tokens.text_xs))
                            .color(tokens.ink_3),
                    )
                    .wrap(),
                );
            }
        }
    });
    action
}

fn render_footer_note(ui: &mut egui::Ui, tokens: &ThemeTokens, pad: f32) {
    detail_section(ui, tokens, pad, false, |ui| {
        let mut job = egui::text::LayoutJob::default();
        job.append(
            "Modules, network endpoints, and hosted services are loaded on demand in ",
            0.0,
            egui::TextFormat {
                font_id: FontId::proportional(tokens.text_xs),
                color: tokens.ink_3,
                ..Default::default()
            },
        );
        job.append(
            "Process Graph",
            0.0,
            egui::TextFormat {
                font_id: bold_font(tokens.text_xs),
                color: tokens.ink_3,
                ..Default::default()
            },
        );
        job.append(
            " to keep live monitoring lightweight.",
            0.0,
            egui::TextFormat {
                font_id: FontId::proportional(tokens.text_xs),
                color: tokens.ink_3,
                ..Default::default()
            },
        );
        ui.add(egui::Label::new(job).wrap());
    });
}

fn kv_row(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    label: &str,
    value_ui: impl FnOnce(&mut egui::Ui),
) {
    let total_w = ui.available_width();
    let val_w = (total_w - KV_LABEL_WIDTH - KV_COL_GAP).max(40.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = KV_COL_GAP;
        ui.allocate_ui_with_layout(
            Vec2::new(KV_LABEL_WIDTH, 0.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.add_space(1.0);
                ui.label(
                    egui::RichText::new(label)
                        .font(FontId::proportional(tokens.text_xs))
                        .color(tokens.ink_3),
                );
            },
        );
        ui.allocate_ui_with_layout(
            Vec2::new(val_w, 0.0),
            Layout::top_down(Align::Min),
            value_ui,
        );
    });
}

fn draw_primary_button(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    leading_icon: IconName,
    label: &str,
    trailing_icon: Option<IconName>,
) -> Response {
    let font = semibold_font(tokens.text_sm);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, tokens.ink_inverted);
    let trailing_w = if trailing_icon.is_some() {
        6.0 + 13.0
    } else {
        0.0
    };
    let w = (11.0 + 14.0 + 6.0 + galley.size().x + trailing_w + 11.0).ceil();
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
        let mut x = rect.left() + 11.0;
        draw_icon(
            ui.painter(),
            Rect::from_center_size(pos2(x + 7.0, rect.center().y), Vec2::splat(14.0)),
            leading_icon,
            tokens.ink_inverted,
        );
        x += 20.0;
        ui.painter().galley(
            pos2(x, rect.center().y - galley.size().y * 0.5),
            galley.clone(),
            tokens.ink_inverted,
        );
        if let Some(trail) = trailing_icon {
            x += galley.size().x + 6.0;
            draw_icon(
                ui.painter(),
                Rect::from_center_size(pos2(x + 6.5, rect.center().y), Vec2::splat(13.0)),
                trail,
                tokens.ink_inverted,
            );
        }
    }
    resp
}

fn draw_small_button(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    icon: Option<IconName>,
    label: &str,
    enabled: bool,
    ghost: bool,
) -> Response {
    let font = FontId::proportional(tokens.text_xs);
    let fg = if !enabled {
        tokens.ink_3
    } else if ghost {
        tokens.ink_2
    } else {
        tokens.ink
    };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, fg);
    let icon_w = if icon.is_some() { 12.0 + 4.0 } else { 0.0 };
    let w = (8.0 + icon_w + galley.size().x + 8.0).ceil();
    let h = 26.0;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), sense);
    let resp = if enabled {
        resp
    } else {
        resp.on_hover_cursor(egui::CursorIcon::NotAllowed)
    };
    if ui.is_rect_visible(rect) {
        let hovered = enabled && resp.hovered();
        let (bg, border, draw_fg) = if ghost {
            if hovered {
                (tokens.paper_hover, Color32::TRANSPARENT, tokens.ink)
            } else {
                (Color32::TRANSPARENT, Color32::TRANSPARENT, fg)
            }
        } else if hovered {
            (tokens.paper_hover, tokens.rule_strong, tokens.ink)
        } else {
            (tokens.paper_3, tokens.rule, fg)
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
        let mut x = rect.left() + 8.0;
        if let Some(ic) = icon {
            draw_icon(
                ui.painter(),
                Rect::from_center_size(pos2(x + 6.0, rect.center().y), Vec2::splat(12.0)),
                ic,
                draw_fg,
            );
            x += 16.0;
        }
        ui.painter().galley(
            pos2(x, rect.center().y - galley.size().y * 0.5),
            galley,
            draw_fg,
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

fn draw_link_button(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    text: &str,
    font_size: f32,
) -> Response {
    let fg = tokens.signal;
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), semibold_font(font_size), fg);
    let (rect, resp) = ui.allocate_exact_size(galley.size(), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let draw_fg = if resp.hovered() {
            tokens.signal_hover
        } else {
            fg
        };
        ui.painter().galley(rect.min, galley, draw_fg);
        if resp.hovered() {
            ui.painter().hline(
                rect.x_range(),
                rect.bottom() - 0.5,
                Stroke::new(1.0, draw_fg),
            );
        }
        if resp.has_focus() {
            ui.painter().rect_stroke(
                rect.expand(2.0),
                CornerRadius::same(tokens.radius_xs as u8),
                Stroke::new(1.5, tokens.focus),
                StrokeKind::Outside,
            );
        }
    }
    resp
}

#[cfg(test)]
mod tests {
    use egui::{Rect, Vec2, accesskit, pos2};
    use processlens_core::{
        AccessStatus, ElevationLevel, Evidence, FileMetadata, ParentLinkSummary, RelationState,
        SignatureStatus, UnavailableReason,
    };

    use crate::os::format_time_local;
    use crate::theme::tokens_for;

    use super::*;

    fn make_record(
        pid: u32,
        creation_time_ms: i64,
        name: &str,
        priv_ws: Field<u64>,
        ws: Field<u64>,
        access: AccessStatus,
    ) -> ProcessRecord {
        ProcessRecord {
            key: ProcessKey {
                pid,
                creation_time_ms: Some(creation_time_ms),
            },
            ppid: 4,
            name: name.to_string(),
            image_path: Field::Available(format!(r"C:\Users\alice\bin\{name}")),
            private_working_set_bytes: priv_ws,
            working_set_bytes: ws,
            cpu_percent: Field::Available(3.5),
            access,
            identity_verified: true,
            thread_count: 6,
        }
    }

    fn make_detail(key: ProcessKey) -> QuickDetail {
        QuickDetail {
            key,
            observed_at_ms: 1_700_000_005_000,
            image_path: Field::Available(r"C:\Users\alice\bin\app.exe".to_string()),
            command_line: Field::Available(r"app.exe --secret=abc".to_string()),
            user: Field::Available(r"WORKSTATION\alice".to_string()),
            session_id: Field::Available(1),
            elevation: Field::Available(ElevationLevel::Standard),
            parent_link: Some(ParentLinkSummary {
                reported_ppid: 100,
                parent_key: Some(ProcessKey {
                    pid: 100,
                    creation_time_ms: Some(500),
                }),
                parent_name: Some("parent.exe".to_string()),
                state: RelationState::ReportedByWindows,
                inference: None,
                evidence: Evidence {
                    source: "Toolhelp32".to_string(),
                    observed_at_ms: 1_700_000_005_000,
                    note: "PPID matched".to_string(),
                    limit: "Snapshot only".to_string(),
                    technical_detail: None,
                },
            }),
            signature: None,
            file_metadata: Field::Available(FileMetadata {
                company_name: Some("Acme Corp".to_string()),
                product_name: Some("Acme App".to_string()),
                file_description: Some("Sample app".to_string()),
                file_version: Some("1.2.3".to_string()),
            }),
            working_set_bytes: Field::Available(48 * 1024 * 1024),
            private_working_set_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
            commit_bytes: Field::Available(64 * 1024 * 1024),
        }
    }

    fn run_details_frame(
        ctx: &egui::Context,
        record: Option<&ProcessRecord>,
        selection: &SelectionState,
        hide_sensitive: bool,
        events: Vec<egui::Event>,
    ) -> (ExplorerDetailsAction, egui::FullOutput) {
        let tokens = tokens_for(true);
        let mut action = ExplorerDetailsAction::None;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(364.0, 820.0))),
                events,
                ..Default::default()
            },
            |ui| {
                action = render_explorer_details(
                    ui,
                    &tokens,
                    DensitySetting::Compact,
                    record,
                    selection,
                    None,
                    false,
                    hide_sensitive,
                );
            },
        );
        out.textures_delta.clear();
        (action, out)
    }

    fn click_label(
        ctx: &egui::Context,
        record: Option<&ProcessRecord>,
        selection: &SelectionState,
        hide_sensitive: bool,
        label: &str,
    ) -> ExplorerDetailsAction {
        let (_, settled) = run_details_frame(ctx, record, selection, hide_sensitive, vec![]);
        let bounds = settled
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(label))
            .and_then(|(_, n)| n.bounds())
            .unwrap_or_else(|| panic!("missing node labeled '{label}'"));
        let pos = pos2(
            ((bounds.x0 + bounds.x1) * 0.5) as f32,
            ((bounds.y0 + bounds.y1) * 0.5) as f32,
        );
        let events = vec![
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
        ];
        run_details_frame(ctx, record, selection, hide_sensitive, events).0
    }

    #[test]
    fn selected_process_exit_pins_last_record_and_announces() {
        let mut selection = SelectionState::default();
        let rec = make_record(
            555,
            1_000,
            "transient.exe",
            Field::Available(12 * 1024 * 1024),
            Field::Available(20 * 1024 * 1024),
            AccessStatus::Accessible,
        );
        let other = make_record(
            777,
            2_000,
            "survivor.exe",
            Field::Available(8 * 1024 * 1024),
            Field::Available(16 * 1024 * 1024),
            AccessStatus::Accessible,
        );

        assert!(selection.select(rec.clone()));
        let mut map = BTreeMap::new();
        map.insert(rec.key.id(), rec.clone());
        map.insert(other.key.id(), other.clone());

        // Simulate exit of 555:1000
        map.remove(&rec.key.id());
        let exit_ts = 1_700_000_010_000;
        let announcement = selection
            .handle_process_removed(&[rec.key.id()], exit_ts)
            .expect("exit announcement");
        let expected_time = format_time_local(Some(exit_ts));
        assert_eq!(
            announcement,
            format!("transient.exe exited at {expected_time}.")
        );
        assert_eq!(selection.exited_at_ms, Some(exit_ts));
        assert_eq!(selection.pinned_record, Some(rec.clone()));
        assert_eq!(selection.current_record(&map), Some(&rec));

        // Repeated removal notification must not overwrite exited_at_ms or re-announce.
        assert!(
            selection
                .handle_process_removed(&[rec.key.id()], exit_ts + 5_000)
                .is_none()
        );
        assert_eq!(selection.exited_at_ms, Some(exit_ts));

        // Selecting another row clears pinned exit state cleanly.
        assert!(selection.select(other.clone()));
        assert_eq!(selection.exited_at_ms, None);
        assert_eq!(selection.selected_key, Some(other.key));
        assert_eq!(selection.pinned_record, Some(other.clone()));
    }

    #[test]
    fn parent_jump_ignores_bare_pid_on_reuse() {
        let mut selection = SelectionState::default();
        let child = make_record(
            200,
            1_000,
            "child.exe",
            Field::Available(8 * 1024 * 1024),
            Field::Available(16 * 1024 * 1024),
            AccessStatus::Accessible,
        );
        let reused_parent = make_record(
            100,
            9_000,
            "reused.exe",
            Field::Available(4 * 1024 * 1024),
            Field::Available(8 * 1024 * 1024),
            AccessStatus::Accessible,
        );
        let mut map = BTreeMap::new();
        map.insert(child.key.id(), child.clone());
        map.insert(reused_parent.key.id(), reused_parent.clone());

        assert!(selection.select(child.clone()));
        let missing_parent_key = ProcessKey {
            pid: 100,
            creation_time_ms: Some(500),
        };
        assert_eq!(
            selection.select_parent(missing_parent_key, &map),
            None,
            "must NOT fall back to bare PID 100 (100:9000)"
        );
        assert_eq!(selection.selected_key, Some(child.key));

        // Exact ProcessKey match succeeds.
        assert_eq!(
            selection.select_parent(reused_parent.key, &map),
            Some(reused_parent.key)
        );
        assert_eq!(selection.selected_key, Some(reused_parent.key));
    }

    #[test]
    fn details_private_ws_never_falls_back_to_working_set() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();

        let rec = make_record(
            420,
            1_000,
            "app.exe",
            Field::Unavailable(UnavailableReason::AccessDenied),
            Field::Available(48 * 1024 * 1024),
            AccessStatus::Accessible,
        );
        let mut selection = SelectionState::default();
        assert!(selection.select(rec.clone()));
        selection.detail = Some(make_detail(rec.key));
        selection.detail_loading = false;

        let (_, out) = run_details_frame(&ctx, Some(&rec), &selection, false, vec![]);
        let update = out
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit update");
        let labels: Vec<&str> = update.nodes.iter().filter_map(|(_, n)| n.label()).collect();
        assert!(
            labels
                .iter()
                .any(|l| l.contains("Private WS") && l.contains('—')),
            "expected Private WS metric card to display '—', labels={labels:?}"
        );
        assert!(
            !labels
                .iter()
                .any(|l| l.contains("Private WS") && l.contains("48")),
            "Private WS must NEVER fall back to working_set_bytes (48 MB), labels={labels:?}"
        );
    }

    #[test]
    fn copy_buttons_hidden_when_masked_and_signature_state_isolated_per_key() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();

        let k1 = ProcessKey {
            pid: 10,
            creation_time_ms: Some(1_000),
        };
        let k2 = ProcessKey {
            pid: 10,
            creation_time_ms: Some(2_000),
        };
        let rec1 = make_record(
            10,
            1_000,
            "one.exe",
            Field::Available(4 * 1024 * 1024),
            Field::Available(8 * 1024 * 1024),
            AccessStatus::Accessible,
        );
        let mut selection = SelectionState::default();
        assert!(selection.select(rec1.clone()));
        selection.detail = Some(make_detail(k1));
        selection.detail_loading = false;

        // Masked mode hides both Copy buttons and masks values.
        let (_, masked_out) = run_details_frame(&ctx, Some(&rec1), &selection, true, vec![]);
        let masked_texts: Vec<String> = masked_out
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .flat_map(|(_, n)| {
                [n.label(), n.value()]
                    .into_iter()
                    .flatten()
                    .map(str::to_owned)
            })
            .collect();
        assert!(
            !masked_texts
                .iter()
                .any(|l| l == "Copy image path" || l == "Copy"),
            "copy buttons must be hidden when hide_sensitive=true: {masked_texts:?}"
        );
        assert!(
            masked_texts
                .iter()
                .any(|l| l.contains("[hidden — Hide sensitive values is on]")),
            "expected masked command line text in AccessKit tree: {masked_texts:?}"
        );

        // Unmasked mode shows both Copy buttons.
        let (_, unmasked_out) = run_details_frame(&ctx, Some(&rec1), &selection, false, vec![]);
        let unmasked_update = unmasked_out
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap();
        assert!(
            unmasked_update
                .nodes
                .iter()
                .any(|(_, n)| n.role() == accesskit::Role::Button
                    && n.label() == Some("Copy image path"))
        );
        assert!(
            unmasked_update
                .nodes
                .iter()
                .any(|(_, n)| n.role() == accesskit::Role::Button && n.label() == Some("Copy"))
        );

        // Signature state is strictly isolated per ProcessKey even when PID matches,
        // and superseding k1 with k2 clears k1.loading so it never sticks on "Checking…".
        selection.begin_signature_request(k1, 1);
        assert!(selection.signatures.get(&k1).unwrap().loading);
        selection.begin_signature_request(k2, 2);
        assert!(
            !selection.signatures.get(&k1).unwrap().loading,
            "superseded signature request k1 must clear loading"
        );
        assert!(selection.signatures.get(&k2).unwrap().loading);
        let sig_k2 = SignatureInfo {
            status: SignatureStatus::EmbeddedVerified,
            signer: Field::Available("Signer K2".to_string()),
            subject: None,
            issuer: None,
            checked_at_ms: 1_700_000_010_000,
            cache_only: true,
            note: "Cached".to_string(),
            technical_code: Some(0),
        };
        assert_eq!(
            selection.handle_signature_response(2, k2, Ok(Field::Available(sig_k2.clone()))),
            None,
            "completing k2 must not announce while k1 is selected"
        );
        assert!(selection.signatures.get(&k1).unwrap().info.is_none());
        assert_eq!(
            selection.signatures.get(&k2).unwrap().info.as_ref(),
            Some(&sig_k2)
        );
        // Stale gen for k1 is ignored and leaves k1 non-loading with no verdict/error.
        assert_eq!(
            selection.handle_signature_response(
                99,
                k1,
                Ok(Field::Unavailable(UnavailableReason::AccessDenied))
            ),
            None
        );
        assert!(!selection.signatures.get(&k1).unwrap().loading);
        assert!(selection.signatures.get(&k1).unwrap().info.is_none());
        assert!(selection.signatures.get(&k1).unwrap().error.is_none());

        // Parent relation and signature verdict state_chips expose AccessKit Role::Label text.
        selection.begin_signature_request(k1, 3);
        let sig_k1 = SignatureInfo {
            status: SignatureStatus::EmbeddedVerified,
            signer: Field::Available("Signer K1".to_string()),
            subject: None,
            issuer: None,
            checked_at_ms: 1_700_000_010_000,
            cache_only: true,
            note: "Cached".to_string(),
            technical_code: Some(0),
        };
        assert_eq!(
            selection.handle_signature_response(3, k1, Ok(Field::Available(sig_k1))),
            Some("Signature check completed.".to_string())
        );
        let (_, chip_out) = run_details_frame(&ctx, Some(&rec1), &selection, false, vec![]);
        let chip_update = chip_out.platform_output.accesskit_update.as_ref().unwrap();
        assert!(
            chip_update.nodes.iter().any(|(_, n)| {
                n.role() == accesskit::Role::Label && n.label() == Some("Reported by Windows")
            }),
            "expected parent relation state_chip with AccessKit Role::Label 'Reported by Windows'"
        );
        assert!(
            chip_update.nodes.iter().any(|(_, n)| {
                n.role() == accesskit::Role::Label
                    && n.label() == Some("Signed (embedded) — Signer K1")
            }),
            "expected signature verdict state_chip with AccessKit Role::Label 'Signed (embedded) — Signer K1'"
        );

        // Copied feedback expires after 1.6s.
        selection.copied_field = Some(CopiedField::CommandLine);
        selection.copied_until = Some(10.0 + COPIED_FEEDBACK_SECS);
        assert!(!selection.expire_copied_feedback(11.5));
        assert_eq!(selection.copied_field, Some(CopiedField::CommandLine));
        assert!(selection.expire_copied_feedback(11.6));
        assert_eq!(selection.copied_field, None);
    }

    #[test]
    fn details_actions_empty_error_retry_and_verify_states() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();

        // Empty state
        let (_, empty_out) =
            run_details_frame(&ctx, None, &SelectionState::default(), false, vec![]);
        let empty_texts: Vec<&str> = empty_out
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .flat_map(|(_, n)| [n.label(), n.value()].into_iter().flatten())
            .collect();
        assert!(
            empty_texts.contains(&"Select a process"),
            "expected 'Select a process' in AccessKit tree: {empty_texts:?}"
        );

        // Error state + RetryDetail
        let rec = make_record(
            42,
            1_000,
            "worker.exe",
            Field::Available(4 * 1024 * 1024),
            Field::Available(8 * 1024 * 1024),
            AccessStatus::Accessible,
        );
        let mut selection = SelectionState::default();
        assert!(selection.select(rec.clone()));
        selection.detail_loading = false;
        selection.detail_error = Some("Read failed".to_string());
        assert_eq!(
            click_label(&ctx, Some(&rec), &selection, false, "Try again"),
            ExplorerDetailsAction::RetryDetail
        );

        // Loaded state actions: Open Process Graph, Why?, Parent link, Verify, Copy
        selection.detail_error = None;
        selection.detail = Some(make_detail(rec.key));
        selection.exited_at_ms = Some(1_700_000_010_000);
        assert_eq!(
            click_label(&ctx, Some(&rec), &selection, false, "Open Process Graph"),
            ExplorerDetailsAction::OpenRoadmap(rec.clone())
        );
        assert_eq!(
            click_label(&ctx, Some(&rec), &selection, false, "parent.exe (100)"),
            ExplorerDetailsAction::SelectParent(ProcessKey {
                pid: 100,
                creation_time_ms: Some(500),
            })
        );
        assert!(matches!(
            click_label(&ctx, Some(&rec), &selection, false, "Why?"),
            ExplorerDetailsAction::OpenWhy(t) if t.title == "Parent link for worker.exe"
        ));
        assert_eq!(
            click_label(&ctx, Some(&rec), &selection, false, "Verify"),
            ExplorerDetailsAction::VerifySignature(rec.key)
        );
        assert_eq!(
            click_label(&ctx, Some(&rec), &selection, false, "Hide sensitive values"),
            ExplorerDetailsAction::ToggleHideSensitive
        );

        // Signature error shows Try again button.
        selection.begin_signature_request(rec.key, 7);
        let _ = selection.handle_signature_response(7, rec.key, Err("offline err".to_string()));
        assert_eq!(
            click_label(&ctx, Some(&rec), &selection, false, "Try again"),
            ExplorerDetailsAction::VerifySignature(rec.key)
        );
    }

    #[test]
    fn verify_button_disabled_for_inaccessible_process() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();

        let rec = make_record(
            3104,
            1_000,
            "MsMpEng.exe",
            Field::Unavailable(UnavailableReason::ProtectedProcess),
            Field::Available(200 * 1024 * 1024),
            AccessStatus::AccessDenied,
        );
        let mut selection = SelectionState::default();
        assert!(selection.select(rec.clone()));
        selection.detail = Some(make_detail(rec.key));
        selection.detail_loading = false;

        let (_, out) = run_details_frame(&ctx, Some(&rec), &selection, false, vec![]);
        let verify_node = out
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::Button && n.label() == Some("Verify"))
            .map(|(_, n)| n)
            .expect("Verify button node");
        assert!(verify_node.is_disabled());
        assert!(!verify_node.supports_action(accesskit::Action::Click));
    }

    #[test]
    fn stale_detail_response_discarded() {
        let k1 = ProcessKey {
            pid: 1,
            creation_time_ms: Some(10),
        };
        let k2 = ProcessKey {
            pid: 2,
            creation_time_ms: Some(20),
        };
        let r1 = make_record(
            1,
            10,
            "a.exe",
            Field::Available(1024),
            Field::Available(2048),
            AccessStatus::Accessible,
        );
        let r2 = make_record(
            2,
            20,
            "b.exe",
            Field::Available(1024),
            Field::Available(2048),
            AccessStatus::Accessible,
        );
        let mut selection = SelectionState::default();
        assert!(selection.select(r1));
        selection.detail_gen = 1;
        assert!(selection.select(r2));
        selection.detail_gen = 2;

        // Stale response for gen 1 / k1 ignored.
        assert!(!selection.handle_detail_response(1, k1, Ok(make_detail(k1))));
        assert!(selection.detail.is_none());
        assert!(selection.detail_loading);

        // Current response for gen 2 / k2 accepted.
        assert!(selection.handle_detail_response(2, k2, Ok(make_detail(k2))));
        assert_eq!(selection.detail.as_ref().map(|d| d.key), Some(k2));
        assert!(!selection.detail_loading);
    }
}
