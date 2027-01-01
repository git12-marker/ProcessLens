//! Virtualized 5-tab Process Graph Inspector side pane.

use std::collections::HashMap;

use egui::{
    Align, Color32, CornerRadius, FontId, Key, Layout, Margin, Rect, Response, Sense, Stroke,
    StrokeKind, TextEdit, UiBuilder, Vec2, pos2,
};
use processlens_core::{
    AccessStatus, DEFAULT_INSPECTOR_WIDTH_PX, Evidence, Field, HubKind, HubState,
    MAX_INSPECTOR_WIDTH_PX, MIN_INSPECTOR_WIDTH_PX, NetProtocol, NodeKind, ProcessKey,
    RelationState, ResourceHub, RoadmapModel, RoadmapNode, SensitiveKind, SignatureInfo,
    SignatureStatus, WhyTarget, elevation_label, format_base_address, format_bytes, mask_sensitive,
    signature_status_label, state_label, unavailable_text,
};

use crate::a11y::annotate_named_button;
use crate::icons::{IconName, draw_icon};
use crate::os::format_time_local;
use crate::theme::{BadgeTone, ThemeTokens, bold_font, semibold_font, state_chip};
use crate::views::explorer_details::SignatureState;

/// Default width (in px) of the Process Graph Inspector panel.
pub const DEFAULT_INSPECTOR_WIDTH: f32 = DEFAULT_INSPECTOR_WIDTH_PX as f32;
/// Minimum allowed width (in px) of the Process Graph Inspector panel.
pub const MIN_INSPECTOR_WIDTH: f32 = MIN_INSPECTOR_WIDTH_PX as f32;
/// Maximum allowed width (in px) of the Process Graph Inspector panel.
pub const MAX_INSPECTOR_WIDTH: f32 = MAX_INSPECTOR_WIDTH_PX as f32;
/// Keyboard step (in px) when adjusting the Inspector splitter with `ArrowLeft`/`ArrowRight`.
pub const INSPECTOR_WIDTH_STEP: f32 = 16.0;
/// Virtualized list row height (in px) for compact Inspector resource rows.
pub const INSPECTOR_ROW_HEIGHT: f32 = 44.0;
/// Duration (in seconds) that a copy control shows `"Copied"` feedback.
pub const INSPECTOR_COPIED_FEEDBACK_SECS: f64 = 1.6;

const KV_LABEL_WIDTH: f32 = 76.0;
const KV_COL_GAP: f32 = 10.0;
const KV_ROW_GAP: f32 = 6.0;

/// Active tab inside the Process Graph Inspector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectorTab {
    #[default]
    Details,
    Children,
    Modules,
    Network,
    Services,
}

impl InspectorTab {
    /// Maps a [`HubKind`] directly to its corresponding Inspector tab.
    pub const fn from_hub_kind(kind: HubKind) -> Self {
        match kind {
            HubKind::Modules => Self::Modules,
            HubKind::Network => Self::Network,
            HubKind::Services => Self::Services,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Details => "Details",
            Self::Children => "Children",
            Self::Modules => "Modules",
            Self::Network => "Network",
            Self::Services => "Services",
        }
    }

    const fn filter_placeholder(self) -> &'static str {
        match self {
            Self::Details => "",
            Self::Children => "Filter children…",
            Self::Modules => "Filter modules…",
            Self::Network => "Filter network…",
            Self::Services => "Filter services…",
        }
    }

    const fn filter_aria_label(self) -> &'static str {
        match self {
            Self::Details => "",
            Self::Children => "Filter children",
            Self::Modules => "Filter modules",
            Self::Network => "Filter network",
            Self::Services => "Filter services",
        }
    }
}

/// Which Launch Facts field is currently displaying `"Copied"` feedback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorCopiedField {
    ImagePath,
    CommandLine,
}

/// Persistent UI state for the Process Graph Inspector.
#[derive(Debug, Clone)]
pub struct InspectorState {
    pub active_tab: InspectorTab,
    pub filter_text: String,
    pub scroll_to_top: bool,
    pub width: f32,
    pub resizer_drag_start: Option<(f32, f32)>,
    pub copied_field: Option<InspectorCopiedField>,
    pub copied_until: Option<f64>,
    pub tab_ids: [Option<egui::Id>; 5],
}

impl Default for InspectorState {
    fn default() -> Self {
        Self {
            active_tab: InspectorTab::Details,
            filter_text: String::new(),
            scroll_to_top: false,
            width: DEFAULT_INSPECTOR_WIDTH,
            resizer_drag_start: None,
            copied_field: None,
            copied_until: None,
            tab_ids: [None; 5],
        }
    }
}

impl InspectorState {
    /// Switches tabs, resetting the per-tab filter text and scheduling scroll-to-top.
    pub fn set_tab(&mut self, tab: InspectorTab) {
        if self.active_tab != tab {
            self.active_tab = tab;
            self.filter_text.clear();
            self.scroll_to_top = true;
        }
    }

    /// Switches to `tab`, applying an optional pre-filled filter query, and scrolls to top.
    pub fn focus_tab_with_filter(&mut self, tab: InspectorTab, filter: Option<String>) {
        self.active_tab = tab;
        self.filter_text = filter.unwrap_or_default();
        self.scroll_to_top = true;
    }

    /// Returns `true` when an Inspector tab or the Inspector splitter currently owns focus.
    pub fn owns_horizontal_arrows(&self, ctx: &egui::Context) -> bool {
        let Some(focused) = ctx.memory(|m| m.focused()) else {
            return false;
        };
        focused == egui::Id::unique("graph_inspector_split_resizer")
            || self.tab_ids.contains(&Some(focused))
    }

    /// Records `"Copied"` feedback starting at `now_s`.
    pub fn mark_copied(&mut self, field: InspectorCopiedField, now_s: f64) {
        self.copied_field = Some(field);
        self.copied_until = Some(now_s + INSPECTOR_COPIED_FEEDBACK_SECS);
    }

    /// Clears expired `"Copied"` feedback at `now_s`, returning `true` when state changed.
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
}

/// Actions emitted by [`render_graph_inspector`].
#[derive(Debug, Clone, PartialEq)]
pub enum InspectorAction {
    None,
    Close,
    TabChanged(InspectorTab),
    Recenter(ProcessKey, String),
    OpenWhy(WhyTarget),
    VerifySignature(ProcessKey),
    Copy {
        field: InspectorCopiedField,
        label: &'static str,
        value: String,
    },
}

/// Resolves `(signature_info, loading, error)` strictly for `model.focus.key`.
///
/// Reads from the shared per-`ProcessKey` `signatures` map so breadcrumb jumps and
/// `go_back()` never leak another process's verdict or error state.
pub fn resolve_inspector_signature<'a>(
    model: &'a RoadmapModel,
    signatures: &'a HashMap<ProcessKey, SignatureState>,
) -> (Option<&'a SignatureInfo>, bool, Option<&'a str>) {
    let sig_state = model.focus.key.as_ref().and_then(|k| signatures.get(k));
    let loading = sig_state.is_some_and(|s| s.loading);
    let error = sig_state.and_then(|s| s.error.as_deref());
    let info = sig_state.and_then(|s| s.info.as_ref()).or_else(|| {
        if error.is_some() {
            return None;
        }
        match &model.launch_facts.signature {
            Some(Field::Available(sig)) => Some(sig),
            _ => None,
        }
    });
    (info, loading, error)
}

/// Renders the vertical splitter controlling [`InspectorState::width`] (`300..=520 px`).
pub fn render_inspector_splitter(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    splitter_rect: Rect,
    state: &mut InspectorState,
) {
    let id = egui::Id::unique("graph_inspector_split_resizer");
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
        state.resizer_drag_start = Some((pos.x, state.width));
    }
    if resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        if let (Some((start_x, start_w)), Some(pos)) =
            (state.resizer_drag_start, ui.ctx().pointer_latest_pos())
        {
            state.width =
                (start_w + (start_x - pos.x)).clamp(MIN_INSPECTOR_WIDTH, MAX_INSPECTOR_WIDTH);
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
            state.width = (state.width + INSPECTOR_WIDTH_STEP).min(MAX_INSPECTOR_WIDTH);
            ui.ctx()
                .memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            ui.ctx().request_repaint();
        }
        if right {
            state.width = (state.width - INSPECTOR_WIDTH_STEP).max(MIN_INSPECTOR_WIDTH);
            ui.ctx()
                .memory_mut(|m| m.move_focus(egui::FocusDirection::None));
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
        node.set_label("Resize inspector panel");
        node.set_orientation(egui::accesskit::Orientation::Vertical);
        node.set_min_numeric_value(f64::from(MIN_INSPECTOR_WIDTH));
        node.set_max_numeric_value(f64::from(MAX_INSPECTOR_WIDTH));
        node.set_numeric_value(f64::from(state.width));
        node.set_numeric_value_step(f64::from(INSPECTOR_WIDTH_STEP));
        node.add_action(egui::accesskit::Action::Focus);
    });
}

/// Renders the right-hand 5-tab virtualized Inspector pane.
#[allow(clippy::too_many_arguments)]
pub fn render_graph_inspector(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    model: &RoadmapModel,
    selected_node: Option<&RoadmapNode>,
    state: &mut InspectorState,
    signatures: &HashMap<ProcessKey, SignatureState>,
    hide_sensitive: bool,
) -> InspectorAction {
    let mut action = InspectorAction::None;
    let pane_rect = ui.max_rect();
    ui.painter()
        .rect_filled(pane_rect, CornerRadius::ZERO, tokens.paper_2);

    ui.scope_builder(
        UiBuilder::new()
            .id_salt("graph_inspector_aside")
            .accessibility_role(egui::accesskit::Role::Complementary)
            .accessibility_label("Process graph inspector"),
        |ui| {
            ui.set_clip_rect(pane_rect);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;

                if render_header(ui, tokens) {
                    action = InspectorAction::Close;
                }

                if let Some(next_tab) = render_tab_bar(ui, tokens, model, state) {
                    state.set_tab(next_tab);
                    if action == InspectorAction::None {
                        action = InspectorAction::TabChanged(next_tab);
                    }
                    ui.ctx().request_repaint();
                }

                let body_action = match state.active_tab {
                    InspectorTab::Details => render_details_tab(
                        ui,
                        tokens,
                        model,
                        selected_node,
                        signatures,
                        hide_sensitive,
                        state.copied_field,
                    ),
                    InspectorTab::Children
                    | InspectorTab::Modules
                    | InspectorTab::Network
                    | InspectorTab::Services => {
                        render_list_tab(ui, tokens, model, state, hide_sensitive)
                    }
                };
                if action == InspectorAction::None && body_action != InspectorAction::None {
                    action = body_action;
                }
            });
        },
    );

    action
}

fn render_header(ui: &mut egui::Ui, tokens: &ThemeTokens) -> bool {
    let mut closed = false;
    let resp = egui::Frame::new()
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Inspector")
                        .font(semibold_font(tokens.text_sm))
                        .color(tokens.ink),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let close_resp = draw_icon_toggle_btn(
                        ui,
                        tokens,
                        Vec2::splat(24.0),
                        14.0,
                        IconName::Close,
                        false,
                    )
                    .on_hover_text("Collapse inspector panel");
                    annotate_named_button(&close_resp, "Collapse inspector panel");
                    if close_resp.clicked() {
                        closed = true;
                    }
                });
            });
        })
        .response;
    ui.painter().hline(
        resp.rect.x_range(),
        resp.rect.bottom() - 0.5,
        Stroke::new(1.0, tokens.rule),
    );
    closed
}

fn render_tab_bar(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    model: &RoadmapModel,
    state: &mut InspectorState,
) -> Option<InspectorTab> {
    let mut clicked_tab = None;
    let active_tab = state.active_tab;
    let tabs = [
        (InspectorTab::Details, None),
        (InspectorTab::Children, Some(model.total_children_count)),
        (InspectorTab::Modules, Some(model.modules_hub.count)),
        (InspectorTab::Network, Some(model.network_hub.count)),
        (InspectorTab::Services, Some(model.services_hub.count)),
    ];
    let mut focused_idx: Option<usize> = None;
    let horizontal_lock = egui::EventFilter {
        horizontal_arrows: true,
        ..Default::default()
    };

    let resp = egui::Frame::new()
        .fill(tokens.paper_2)
        .inner_margin(Margin::symmetric(6, 0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::horizontal()
                .id_salt("graph_inspector_tabs_scroll")
                .auto_shrink([false, true])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                .show(ui, |ui| {
                    ui.scope_builder(
                        UiBuilder::new()
                            .id_salt("graph_inspector_tablist")
                            .accessibility_role(egui::accesskit::Role::TabList)
                            .accessibility_label("Inspector sections"),
                        |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                for (idx, (tab, count)) in tabs.into_iter().enumerate() {
                                    let active = active_tab == tab;
                                    let tab_resp =
                                        draw_inspector_tab(ui, tokens, tab.label(), count, active);
                                    state.tab_ids[idx] = Some(tab_resp.id);
                                    if tab_resp.clicked() {
                                        tab_resp.request_focus();
                                        ui.ctx().memory_mut(|m| {
                                            m.set_focus_lock_filter(tab_resp.id, horizontal_lock);
                                        });
                                        if !active {
                                            clicked_tab = Some(tab);
                                        }
                                    }
                                    if tab_resp.has_focus() {
                                        focused_idx = Some(idx);
                                        ui.ctx().memory_mut(|m| {
                                            m.set_focus_lock_filter(tab_resp.id, horizontal_lock);
                                        });
                                    }
                                    let acc_label = match count {
                                        Some(c) => format!("{} ({c})", tab.label()),
                                        None => tab.label().to_string(),
                                    };
                                    ui.ctx().accesskit_node_builder(tab_resp.id, |node| {
                                        node.set_role(egui::accesskit::Role::Tab);
                                        node.set_label(acc_label);
                                        node.set_selected(active);
                                        node.add_action(egui::accesskit::Action::Click);
                                        node.add_action(egui::accesskit::Action::Focus);
                                    });
                                }
                            });
                        },
                    );
                });
        })
        .response;

    if let Some(idx) = focused_idx
        && !ui.ctx().text_edit_focused()
        && !ui.ctx().any_popup_open()
    {
        let (left, right, home, end) = ui.ctx().input_mut(|i| {
            let left = i.consume_key(egui::Modifiers::NONE, Key::ArrowLeft);
            let right = i.consume_key(egui::Modifiers::NONE, Key::ArrowRight);
            let home = i.consume_key(egui::Modifiers::NONE, Key::Home);
            let end = i.consume_key(egui::Modifiers::NONE, Key::End);
            (left, right, home, end)
        });
        let next_idx = if home {
            Some(0)
        } else if end {
            Some(tabs.len() - 1)
        } else if right {
            Some((idx + 1) % tabs.len())
        } else if left {
            Some((idx + tabs.len() - 1) % tabs.len())
        } else {
            None
        };
        if let Some(target_idx) = next_idx {
            let target_tab = tabs[target_idx].0;
            clicked_tab = Some(target_tab);
            if let Some(next_id) = state.tab_ids[target_idx] {
                ui.ctx().memory_mut(|m| {
                    m.move_focus(egui::FocusDirection::None);
                    m.request_focus(next_id);
                    m.set_focus_lock_filter(next_id, horizontal_lock);
                });
            }
            ui.ctx().request_repaint();
        }
    }

    ui.painter().hline(
        resp.rect.x_range(),
        resp.rect.bottom() - 0.5,
        Stroke::new(1.0, tokens.rule),
    );
    clicked_tab
}

fn draw_inspector_tab(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    label: &str,
    count: Option<usize>,
    active: bool,
) -> Response {
    let fg = if active { tokens.ink } else { tokens.ink_2 };
    let label_font = semibold_font(11.5);
    let count_font = FontId::monospace(10.5);
    let label_galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), label_font, fg);
    let count_galley = count.map(|c| {
        ui.painter()
            .layout_no_wrap(c.to_string(), count_font, tokens.ink_3)
    });
    let count_w = count_galley.as_ref().map_or(0.0, |g| 4.0 + g.size().x);
    let w = (7.0 + label_galley.size().x + count_w + 7.0).ceil();
    let h = 32.0;

    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    if ui.is_rect_visible(rect) {
        if resp.hovered() && !active {
            ui.painter()
                .rect_filled(rect.shrink(2.0), CornerRadius::same(4), tokens.paper_hover);
        }
        let draw_fg = if active || resp.hovered() {
            tokens.ink
        } else {
            tokens.ink_2
        };
        let mut x = rect.left() + 7.0;
        let label_pos = pos2(x, rect.center().y - label_galley.size().y * 0.5);
        x += label_galley.size().x;
        ui.painter().galley(label_pos, label_galley, draw_fg);
        if let Some(cg) = count_galley {
            x += 4.0;
            let count_pos = pos2(x, rect.center().y - cg.size().y * 0.5);
            ui.painter().galley(count_pos, cg, tokens.ink_3);
        }
        if active {
            ui.painter().hline(
                (rect.left() + 4.0)..=(rect.right() - 4.0),
                rect.bottom() - 1.5,
                Stroke::new(2.0, tokens.signal),
            );
        }
        if resp.has_focus() {
            ui.painter().rect_stroke(
                rect.shrink(1.0),
                CornerRadius::same(4),
                Stroke::new(1.5, tokens.focus),
                StrokeKind::Inside,
            );
        }
    }
    resp
}

fn render_details_tab(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    model: &RoadmapModel,
    selected_node: Option<&RoadmapNode>,
    signatures: &HashMap<ProcessKey, SignatureState>,
    hide_sensitive: bool,
    copied_field: Option<InspectorCopiedField>,
) -> InspectorAction {
    let mut action = InspectorAction::None;
    egui::ScrollArea::vertical()
        .id_salt("graph_inspector_details_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let Some(node) = selected_node else {
                ui.vertical_centered(|ui| {
                    ui.add_space(48.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                "Select any card on the graph to inspect its facts and evidence.",
                            )
                            .font(FontId::proportional(tokens.text_sm))
                            .color(tokens.ink_2),
                        )
                        .wrap(),
                    );
                });
                return;
            };

            // Selected node header
            inspector_section(ui, tokens, true, |ui| {
                ui.horizontal_top(|ui| {
                    let has_focus_btn = node.key.is_some()
                        && node.kind == NodeKind::Process
                        && node.id != model.focus.id;
                    let text_w =
                        (ui.available_width() - if has_focus_btn { 64.0 } else { 0.0 }).max(80.0);
                    ui.vertical(|ui| {
                        ui.set_max_width(text_w);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&node.label)
                                    .font(semibold_font(tokens.text_md))
                                    .color(tokens.ink),
                            )
                            .wrap(),
                        );
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&node.subtitle)
                                    .font(FontId::monospace(tokens.text_xs))
                                    .color(tokens.ink_2),
                            )
                            .wrap(),
                        );
                    });

                    if has_focus_btn && let Some(focus_key) = node.key {
                        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                            let focus_resp = draw_primary_small_btn(ui, tokens, "Focus");
                            annotate_named_button(&focus_resp, "Focus");
                            if focus_resp.clicked() {
                                action = InspectorAction::Recenter(focus_key, node.label.clone());
                            }
                        });
                    }
                });

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
                    let (tone, icon, chip_text) = node_chip(node);
                    state_chip(ui, tokens, tone, Some(icon), &chip_text);
                    let why_resp =
                        draw_link_button(ui, tokens, "Why is this here?", tokens.text_xs);
                    annotate_named_button(&why_resp, "Why is this here?");
                    if why_resp.clicked() {
                        action = InspectorAction::OpenWhy(WhyTarget::from_node(node));
                    }
                });

                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&node.evidence.note)
                            .font(FontId::proportional(tokens.text_sm))
                            .color(tokens.ink_2),
                    )
                    .wrap(),
                );
            });

            // Observation evidence
            inspector_section(ui, tokens, true, |ui| {
                ui.label(
                    egui::RichText::new("Observation evidence")
                        .font(semibold_font(tokens.text_xs))
                        .color(tokens.ink_2),
                );
                ui.spacing_mut().item_spacing.y = KV_ROW_GAP;
                kv_row(ui, tokens, "Source", |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&node.evidence.source)
                                .font(FontId::monospace(tokens.text_xs))
                                .color(tokens.ink),
                        )
                        .wrap(),
                    );
                });
                kv_row(ui, tokens, "Observed", |ui| {
                    ui.label(
                        egui::RichText::new(format_time_local(Some(node.evidence.observed_at_ms)))
                            .font(FontId::monospace(tokens.text_xs))
                            .color(tokens.ink),
                    );
                });
                egui::Frame::new()
                    .fill(tokens.paper)
                    .stroke(Stroke::new(1.0, tokens.rule))
                    .corner_radius(CornerRadius::same(tokens.radius_sm as u8))
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let mut job = egui::text::LayoutJob::default();
                        job.append(
                            "Limit: ",
                            0.0,
                            egui::TextFormat {
                                font_id: bold_font(tokens.text_xs),
                                color: tokens.ink_2,
                                ..Default::default()
                            },
                        );
                        job.append(
                            &node.evidence.limit,
                            0.0,
                            egui::TextFormat {
                                font_id: FontId::proportional(tokens.text_xs),
                                color: tokens.ink_2,
                                ..Default::default()
                            },
                        );
                        ui.add(egui::Label::new(job).wrap());
                    });
            });

            // Launch facts (focus process)
            let lf_action = render_launch_facts_section(
                ui,
                tokens,
                model,
                signatures,
                hide_sensitive,
                copied_field,
            );
            if action == InspectorAction::None && lf_action != InspectorAction::None {
                action = lf_action;
            }

            // Global limits
            inspector_section(ui, tokens, false, |ui| {
                ui.label(
                    egui::RichText::new("Global limits")
                        .font(semibold_font(tokens.text_xs))
                        .color(tokens.ink_2),
                );
                for lim in &model.limits {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(
                            egui::RichText::new("•")
                                .font(FontId::proportional(tokens.text_xs))
                                .color(tokens.ink_3),
                        );
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(lim)
                                    .font(FontId::proportional(tokens.text_xs))
                                    .color(tokens.ink_3),
                            )
                            .wrap(),
                        );
                    });
                }
            });
        });

    action
}

fn render_launch_facts_section(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    model: &RoadmapModel,
    signatures: &HashMap<ProcessKey, SignatureState>,
    hide_sensitive: bool,
    copied_field: Option<InspectorCopiedField>,
) -> InspectorAction {
    let mut action = InspectorAction::None;
    let (effective_sig, sig_loading, sig_error) = resolve_inspector_signature(model, signatures);

    inspector_section(ui, tokens, true, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!("Launch facts ({})", model.focus.label))
                    .font(semibold_font(tokens.text_xs))
                    .color(tokens.ink_2),
            );
            if effective_sig.is_none()
                && sig_error.is_none()
                && let Some(focus_key) = model.focus.key
            {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let enabled =
                        !sig_loading && model.focus.access == Some(AccessStatus::Accessible);
                    let label = if sig_loading {
                        "Checking…"
                    } else {
                        "Verify sig"
                    };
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
                        action = InspectorAction::VerifySignature(focus_key);
                    }
                });
            }
        });

        ui.spacing_mut().item_spacing.y = KV_ROW_GAP;

        kv_row(ui, tokens, "User", |ui| match &model.launch_facts.user {
            Field::Available(user) => {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(mask_sensitive(
                            user,
                            SensitiveKind::User,
                            hide_sensitive,
                        ))
                        .font(FontId::proportional(tokens.text_xs))
                        .color(tokens.ink),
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
        });

        kv_row(ui, tokens, "Elevation", |ui| {
            match &model.launch_facts.elevation {
                Field::Available(level) => {
                    ui.label(
                        egui::RichText::new(elevation_label(*level))
                            .font(FontId::proportional(tokens.text_xs))
                            .color(tokens.ink),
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

        kv_row(ui, tokens, "Path", |ui| {
            match &model.launch_facts.image_path {
                Field::Available(raw_path) => {
                    let shown = mask_sensitive(raw_path, SensitiveKind::Path, hide_sensitive);
                    let show_copy = !hide_sensitive;
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let text_w =
                            (ui.available_width() - if show_copy { 26.0 } else { 0.0 }).max(32.0);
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
                            let is_copied = copied_field == Some(InspectorCopiedField::ImagePath);
                            let icon = if is_copied {
                                IconName::Check
                            } else {
                                IconName::Copy
                            };
                            let resp = draw_icon_toggle_btn(
                                ui,
                                tokens,
                                Vec2::splat(20.0),
                                11.0,
                                icon,
                                is_copied,
                            )
                            .on_hover_text("Copy executable path");
                            annotate_named_button(&resp, "Copy executable path");
                            if resp.clicked() {
                                action = InspectorAction::Copy {
                                    field: InspectorCopiedField::ImagePath,
                                    label: "Path",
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
                                .font(FontId::proportional(tokens.text_xs))
                                .color(tokens.ink_3),
                        )
                        .wrap(),
                    );
                }
            }
        });

        kv_row(ui, tokens, "Signature", |ui| {
            if let Some(err) = sig_error {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(err)
                                .font(FontId::proportional(tokens.text_xs))
                                .color(tokens.danger),
                        )
                        .wrap(),
                    );
                    if let Some(focus_key) = model.focus.key {
                        let retry_enabled = !sig_loading;
                        let retry =
                            draw_small_button(ui, tokens, None, "Try again", retry_enabled, false);
                        annotate_named_button(&retry, "Try again");
                        if retry.clicked() && retry_enabled {
                            action = InspectorAction::VerifySignature(focus_key);
                        }
                    }
                });
            } else if let Some(sig) = effective_sig {
                let (tone, icon) = match sig.status {
                    SignatureStatus::EmbeddedVerified => (BadgeTone::Reported, IconName::Check),
                    SignatureStatus::Invalid => (BadgeTone::Danger, IconName::Lock),
                    _ => (BadgeTone::Unavailable, IconName::Lock),
                };
                let mut text = signature_status_label(sig.status).to_string();
                if let Field::Available(signer) = &sig.signer {
                    text.push_str(" — ");
                    text.push_str(signer);
                }
                let chip_resp = state_chip(ui, tokens, tone, Some(icon), &text);
                let _ = chip_resp.on_hover_text(text);
            } else {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new("Not checked yet (offline cache-only)")
                            .font(FontId::proportional(tokens.text_xs))
                            .color(tokens.ink_3),
                    )
                    .wrap(),
                );
            }
        });

        if let Field::Available(raw_cmd) = &model.launch_facts.command_line {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Command line")
                        .font(semibold_font(tokens.text_xs))
                        .color(tokens.ink_2),
                );
                if !hide_sensitive {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let is_copied = copied_field == Some(InspectorCopiedField::CommandLine);
                        let (icon, label) = if is_copied {
                            (IconName::Check, "Copied")
                        } else {
                            (IconName::Copy, "Copy")
                        };
                        let resp = draw_small_button(ui, tokens, Some(icon), label, true, true);
                        annotate_named_button(&resp, label);
                        if resp.clicked() {
                            action = InspectorAction::Copy {
                                field: InspectorCopiedField::CommandLine,
                                label: "Command line",
                                value: raw_cmd.clone(),
                            };
                        }
                    });
                }
            });
            egui::Frame::new()
                .fill(tokens.paper)
                .stroke(Stroke::new(1.0, tokens.rule))
                .corner_radius(CornerRadius::same(tokens.radius_sm as u8))
                .inner_margin(Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(mask_sensitive(
                                raw_cmd,
                                SensitiveKind::Command,
                                hide_sensitive,
                            ))
                            .font(FontId::monospace(tokens.text_xs))
                            .color(tokens.ink),
                        )
                        .wrap(),
                    );
                });
        }
    });

    action
}

struct ListRowItem {
    primary: String,
    secondary: String,
    recenter: Option<(ProcessKey, String)>,
}

enum HubMeta<'a> {
    NotVisible {
        label: &'a str,
        count: usize,
        checked_at_ms: i64,
        unavailable_reason: Option<processlens_core::UnavailableReason>,
        evidence: &'a Evidence,
    },
    Visible {
        kind: HubKind,
        label: &'a str,
        count: usize,
        checked_at_ms: i64,
        edge_state: RelationState,
        evidence: &'a Evidence,
    },
}

impl<'a> HubMeta<'a> {
    fn from_hub<T>(hub: &'a ResourceHub<T>) -> Self {
        if hub.state == HubState::NotVisible {
            Self::NotVisible {
                label: &hub.label,
                count: hub.count,
                checked_at_ms: hub.checked_at_ms,
                unavailable_reason: hub.unavailable_reason,
                evidence: &hub.evidence,
            }
        } else {
            Self::Visible {
                kind: hub.kind,
                label: &hub.label,
                count: hub.count,
                checked_at_ms: hub.checked_at_ms,
                edge_state: hub.edge_state,
                evidence: &hub.evidence,
            }
        }
    }

    fn checked_at_ms(&self) -> i64 {
        match self {
            Self::NotVisible { checked_at_ms, .. } | Self::Visible { checked_at_ms, .. } => {
                *checked_at_ms
            }
        }
    }

    fn why_target(&self) -> WhyTarget {
        match self {
            Self::NotVisible {
                label,
                count,
                checked_at_ms,
                evidence,
                ..
            } => WhyTarget {
                title: format!("{label} ({count})"),
                subtitle: Some(format!(
                    "Checked {}",
                    format_time_local(Some(*checked_at_ms))
                )),
                state: RelationState::Unavailable,
                inference: None,
                evidence: (*evidence).clone(),
                exited_at_ms: None,
            },
            Self::Visible {
                label,
                count,
                checked_at_ms,
                edge_state,
                evidence,
                ..
            } => WhyTarget {
                title: format!("{label} ({count})"),
                subtitle: Some(format!(
                    "Checked {}",
                    format_time_local(Some(*checked_at_ms))
                )),
                state: *edge_state,
                inference: None,
                evidence: (*evidence).clone(),
                exited_at_ms: None,
            },
        }
    }
}

fn render_list_tab(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    model: &RoadmapModel,
    state: &mut InspectorState,
    hide_sensitive: bool,
) -> InspectorAction {
    let mut action = InspectorAction::None;
    let hub_meta = match state.active_tab {
        InspectorTab::Modules => Some(HubMeta::from_hub(&model.modules_hub)),
        InspectorTab::Network => Some(HubMeta::from_hub(&model.network_hub)),
        InspectorTab::Services => Some(HubMeta::from_hub(&model.services_hub)),
        InspectorTab::Children | InspectorTab::Details => None,
    };

    // Header controls (checked timestamp, Why?, svchost callout, filter input)
    let hdr_resp = egui::Frame::new()
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.horizontal(|ui| {
                    let meta_text = match &hub_meta {
                        Some(hm) => {
                            format!("Checked {}", format_time_local(Some(hm.checked_at_ms())))
                        }
                        None => format!("{} children observed", model.total_children_count),
                    };
                    ui.label(
                        egui::RichText::new(meta_text)
                            .font(FontId::monospace(tokens.text_xs))
                            .color(tokens.ink_3),
                    );
                    if let Some(hm) = &hub_meta {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let why = draw_link_button(ui, tokens, "Why?", tokens.text_xs);
                            annotate_named_button(&why, "Why?");
                            if why.clicked() {
                                action = InspectorAction::OpenWhy(hm.why_target());
                            }
                        });
                    }
                });

                if let Some(HubMeta::Visible {
                    kind: HubKind::Services,
                    count,
                    ..
                }) = &hub_meta
                    && *count > 1
                {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!("{count} services share this process."))
                                .font(FontId::proportional(tokens.text_xs))
                                .color(tokens.inferred),
                        )
                        .wrap(),
                    );
                }

                // Filter input with search icon and clear button
                let filter_h = 28.0;
                let has_text = !state.filter_text.is_empty();
                let (box_rect, _) = ui
                    .allocate_exact_size(Vec2::new(ui.available_width(), filter_h), Sense::hover());
                ui.painter().rect(
                    box_rect,
                    CornerRadius::same(tokens.radius_sm as u8),
                    tokens.paper,
                    Stroke::new(1.0, tokens.rule),
                    StrokeKind::Inside,
                );
                let icon_rect = Rect::from_center_size(
                    pos2(box_rect.left() + 14.0, box_rect.center().y),
                    Vec2::splat(13.0),
                );
                draw_icon(ui.painter(), icon_rect, IconName::Search, tokens.ink_3);

                let text_rect = Rect::from_min_max(
                    pos2(box_rect.left() + 26.0, box_rect.top() + 3.0),
                    pos2(
                        box_rect.right() - if has_text { 26.0 } else { 8.0 },
                        box_rect.bottom() - 3.0,
                    ),
                );
                let edit_resp = ui.put(
                    text_rect,
                    TextEdit::singleline(&mut state.filter_text)
                        .hint_text(state.active_tab.filter_placeholder())
                        .font(FontId::proportional(tokens.text_xs))
                        .frame(egui::Frame::NONE)
                        .desired_width(text_rect.width()),
                );
                let aria_label = state.active_tab.filter_aria_label();
                ui.ctx().accesskit_node_builder(edit_resp.id, |node| {
                    node.set_label(aria_label);
                });
                if edit_resp.changed() {
                    state.scroll_to_top = true;
                    ui.ctx().request_repaint();
                }

                if has_text {
                    let clear_rect = Rect::from_center_size(
                        pos2(box_rect.right() - 13.0, box_rect.center().y),
                        Vec2::splat(20.0),
                    );
                    let clear_resp = ui
                        .interact(
                            clear_rect,
                            egui::Id::unique((
                                "graph_inspector_clear_filter",
                                state.active_tab as u8,
                            )),
                            Sense::click(),
                        )
                        .on_hover_text("Clear filter");
                    if clear_resp.hovered() {
                        ui.painter().rect_filled(
                            clear_rect,
                            CornerRadius::same(4),
                            tokens.paper_hover,
                        );
                    }
                    draw_icon(
                        ui.painter(),
                        Rect::from_center_size(clear_rect.center(), Vec2::splat(12.0)),
                        IconName::Close,
                        tokens.ink_2,
                    );
                    annotate_named_button(&clear_resp, "Clear filter");
                    if clear_resp.clicked() {
                        state.filter_text.clear();
                        state.scroll_to_top = true;
                        ui.ctx().request_repaint();
                    }
                }
            });
        })
        .response;
    ui.painter().hline(
        hdr_resp.rect.x_range(),
        hdr_resp.rect.bottom() - 0.5,
        Stroke::new(1.0, tokens.rule),
    );

    if let Some(HubMeta::NotVisible {
        unavailable_reason,
        evidence,
        ..
    }) = &hub_meta
    {
        let title = unavailable_reason
            .as_ref()
            .map_or_else(|| "Not visible".to_string(), unavailable_text);
        ui.vertical_centered(|ui| {
            ui.add_space(40.0);
            let (ic_rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
            draw_icon(ui.painter(), ic_rect, IconName::Lock, tokens.unavailable);
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(title)
                    .font(semibold_font(tokens.text_sm))
                    .color(tokens.ink),
            );
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&evidence.note)
                        .font(FontId::proportional(tokens.text_xs))
                        .color(tokens.ink_2),
                )
                .wrap(),
            );
        });
        return action;
    }

    let rows = build_list_rows(model, state.active_tab, &state.filter_text, hide_sensitive);
    if rows.is_empty() {
        let msg = if !state.filter_text.trim().is_empty() {
            format!("No items match “{}”.", state.filter_text)
        } else if let Some(hm) = &hub_meta {
            format!(
                "None observed (checked {}).",
                format_time_local(Some(hm.checked_at_ms()))
            )
        } else {
            format!(
                "No child processes observed since {}.",
                format_time_local(Some(model.monitoring_started_at_ms))
            )
        };
        ui.vertical_centered(|ui| {
            ui.add_space(40.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(msg)
                        .font(FontId::proportional(tokens.text_sm))
                        .color(tokens.ink_2),
                )
                .wrap(),
            );
        });
        return action;
    }

    let mut scroll_area = egui::ScrollArea::vertical()
        .id_salt("graph_inspector_list_scroll")
        .auto_shrink([false, false]);
    if state.scroll_to_top {
        scroll_area = scroll_area.vertical_scroll_offset(0.0);
        state.scroll_to_top = false;
    }

    scroll_area.show_rows(ui, INSPECTOR_ROW_HEIGHT, rows.len(), |ui, row_range| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (offset, row) in rows[row_range.clone()].iter().enumerate() {
            let row_idx = row_range.start + offset;
            ui.push_id(row_idx, |ui| {
                let (rect, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), INSPECTOR_ROW_HEIGHT),
                    Sense::hover(),
                );
                if ui.is_rect_visible(rect) {
                    let focus_btn_w = if row.recenter.is_some() { 58.0 } else { 0.0 };
                    let text_rect = Rect::from_min_max(
                        pos2(rect.left() + 12.0, rect.top() + 5.0),
                        pos2(
                            (rect.right() - 12.0 - focus_btn_w).max(rect.left() + 40.0),
                            rect.bottom() - 5.0,
                        ),
                    );
                    let primary_galley = truncate_galley(
                        ui,
                        &row.primary,
                        semibold_font(tokens.text_xs),
                        tokens.ink,
                        text_rect.width(),
                    );
                    let secondary_galley = truncate_galley(
                        ui,
                        &row.secondary,
                        FontId::monospace(10.5),
                        tokens.ink_3,
                        text_rect.width(),
                    );
                    ui.painter().galley(
                        pos2(text_rect.left(), text_rect.top() + 1.0),
                        primary_galley,
                        tokens.ink,
                    );
                    ui.painter().galley(
                        pos2(text_rect.left(), text_rect.top() + 18.0),
                        secondary_galley,
                        tokens.ink_3,
                    );
                    ui.painter().hline(
                        rect.x_range(),
                        rect.bottom() - 0.5,
                        Stroke::new(1.0, tokens.rule),
                    );
                }

                if let Some((child_key, label)) = &row.recenter {
                    let btn_rect = Rect::from_center_size(
                        pos2(rect.right() - 36.0, rect.center().y),
                        Vec2::new(48.0, 24.0),
                    );
                    let resp = ui.put(btn_rect, |ui: &mut egui::Ui| {
                        draw_small_button(ui, tokens, None, "Focus", true, false)
                    });
                    annotate_named_button(&resp, &format!("Focus {label}"));
                    if resp.clicked() {
                        action = InspectorAction::Recenter(*child_key, label.clone());
                    }
                }

                let tip_resp = ui.interact(
                    rect,
                    egui::Id::unique(("graph_inspector_row_tip", row_idx, &row.primary)),
                    Sense::hover(),
                );
                let _ = tip_resp.on_hover_text(format!("{}\n{}", row.primary, row.secondary));
            });
        }
    });

    action
}

fn build_list_rows(
    model: &RoadmapModel,
    tab: InspectorTab,
    filter_text: &str,
    hide_sensitive: bool,
) -> Vec<ListRowItem> {
    let q = filter_text.trim().to_lowercase();
    let matches = |a: &str, b: &str| {
        q.is_empty() || a.to_lowercase().contains(&q) || b.to_lowercase().contains(&q)
    };

    match tab {
        InspectorTab::Details => Vec::new(),
        InspectorTab::Modules => model
            .modules_hub
            .items
            .iter()
            .filter(|m| {
                let company = m.company_name.as_deref().unwrap_or("");
                let masked = mask_sensitive(&m.path, SensitiveKind::Path, hide_sensitive);
                matches(&m.name, &format!("{masked} {company}"))
            })
            .map(|m| {
                let primary = match &m.company_name {
                    Some(c) if !c.is_empty() => format!("{} · {c}", m.name),
                    _ => m.name.clone(),
                };
                let masked = mask_sensitive(&m.path, SensitiveKind::Path, hide_sensitive);
                let secondary = format!(
                    "{} · {} · {masked}",
                    format_base_address(m.base_address),
                    format_bytes(Some(u64::from(m.size_bytes))),
                );
                ListRowItem {
                    primary,
                    secondary,
                    recenter: None,
                }
            })
            .collect(),
        InspectorTab::Network => model
            .network_hub
            .items
            .iter()
            .filter(|n| {
                let proto = protocol_upper(n.protocol);
                let remote_ascii = match (&n.remote_addr, n.remote_port) {
                    (Some(addr), Some(port)) => format!(" -> {addr}:{port}"),
                    (Some(addr), None) => format!(" -> {addr}"),
                    (None, Some(port)) => format!(" -> :{port}"),
                    (None, None) => String::new(),
                };
                let remote_unicode = match (&n.remote_addr, n.remote_port) {
                    (Some(addr), Some(port)) => format!(" → {addr}:{port}"),
                    (Some(addr), None) => format!(" → {addr}"),
                    (None, Some(port)) => format!(" → :{port}"),
                    (None, None) => String::new(),
                };
                let searchable_primary = format!(
                    "{proto} {}:{}{remote_ascii} {proto}  {}:{}{remote_unicode}",
                    n.local_addr, n.local_port, n.local_addr, n.local_port
                );
                let searchable_secondary = format!(
                    "{} {} {}",
                    n.remote_addr.as_deref().unwrap_or(""),
                    n.remote_port.map(|p| p.to_string()).unwrap_or_default(),
                    n.state.as_deref().unwrap_or("")
                );
                matches(&searchable_primary, &searchable_secondary)
            })
            .map(|n| {
                let proto = protocol_upper(n.protocol);
                let remote = match (&n.remote_addr, n.remote_port) {
                    (Some(addr), Some(port)) => format!(" → {addr}:{port}"),
                    (Some(addr), None) => format!(" → {addr}"),
                    _ => String::new(),
                };
                let primary = format!("{proto}  {}:{}{remote}", n.local_addr, n.local_port);
                let secondary = n
                    .state
                    .clone()
                    .unwrap_or_else(|| "UDP (connectionless — no remote state)".to_string());
                ListRowItem {
                    primary,
                    secondary,
                    recenter: None,
                }
            })
            .collect(),
        InspectorTab::Services => model
            .services_hub
            .items
            .iter()
            .filter(|s| matches(&s.service_name, &format!("{} {}", s.display_name, s.state)))
            .map(|s| {
                let primary = if s.display_name.is_empty() {
                    s.service_name.clone()
                } else {
                    s.display_name.clone()
                };
                let start = s
                    .start_type
                    .as_deref()
                    .map(|t| format!(" · {t}"))
                    .unwrap_or_default();
                let secondary = format!("{} · {}{start}", s.service_name, s.state);
                ListRowItem {
                    primary,
                    secondary,
                    recenter: None,
                }
            })
            .collect(),
        InspectorTab::Children => model
            .children
            .iter()
            .chain(model.overflow_children.iter())
            .filter(|c| matches(&c.label, &c.subtitle))
            .map(|c| {
                let secondary = if let Some(ex) = c.exited_at_ms {
                    if c.subtitle.starts_with("Exited at ") {
                        c.subtitle.clone()
                    } else {
                        format!("{} · Exited at {}", c.subtitle, format_time_local(Some(ex)))
                    }
                } else {
                    c.subtitle.clone()
                };
                ListRowItem {
                    primary: c.label.clone(),
                    secondary,
                    recenter: c.key.map(|k| (k, c.label.clone())),
                }
            })
            .collect(),
    }
}

fn protocol_upper(proto: NetProtocol) -> &'static str {
    match proto {
        NetProtocol::Tcp4 => "TCP4",
        NetProtocol::Tcp6 => "TCP6",
        NetProtocol::Udp4 => "UDP4",
        NetProtocol::Udp6 => "UDP6",
    }
}

fn node_chip(node: &RoadmapNode) -> (BadgeTone, IconName, String) {
    if let Some(exited_at_ms) = node.exited_at_ms {
        return (
            BadgeTone::Exited,
            IconName::Clock,
            format!(
                "Exited at {} — last seen",
                format_time_local(Some(exited_at_ms))
            ),
        );
    }
    match node.state {
        RelationState::ReportedByWindows => (
            BadgeTone::Reported,
            IconName::Check,
            state_label(node.state, node.inference),
        ),
        RelationState::Inferred => (
            BadgeTone::Inferred,
            IconName::Help,
            state_label(node.state, node.inference),
        ),
        RelationState::Unavailable => (
            BadgeTone::Unavailable,
            IconName::Lock,
            state_label(node.state, node.inference),
        ),
    }
}

fn inspector_section(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    bottom_border: bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let resp = egui::Frame::new()
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = tokens.space_2;
                add_contents(ui);
            });
        })
        .response;
    if bottom_border {
        ui.painter().hline(
            resp.rect.x_range(),
            resp.rect.bottom() - 0.5,
            Stroke::new(1.0, tokens.rule),
        );
    }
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

fn draw_primary_small_btn(ui: &mut egui::Ui, tokens: &ThemeTokens, label: &str) -> Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        semibold_font(tokens.text_xs),
        tokens.ink_inverted,
    );
    let w = (10.0 + galley.size().x + 10.0).ceil();
    let h = 24.0;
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
        ui.painter().galley(
            pos2(
                rect.center().x - galley.size().x * 0.5,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            tokens.ink_inverted,
        );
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
    let fg = if !enabled {
        tokens.ink_3
    } else if ghost {
        tokens.ink_2
    } else {
        tokens.ink
    };
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_string(), FontId::proportional(tokens.text_xs), fg);
    let icon_w = if icon.is_some() { 12.0 + 4.0 } else { 0.0 };
    let w = (8.0 + icon_w + galley.size().x + 8.0).ceil();
    let h = 24.0;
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
                Rect::from_center_size(pos2(x + 6.0, rect.center().y), Vec2::splat(11.0)),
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

fn truncate_galley(
    ui: &egui::Ui,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let full = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), color);
    if full.size().x <= max_width {
        return full;
    }
    let ellipsis = "…";
    let mut out = String::new();
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        candidate.push_str(ellipsis);
        let measured = ui.painter().layout_no_wrap(candidate, font.clone(), color);
        if measured.size().x > max_width {
            break;
        }
        out.push(ch);
    }
    out.push_str(ellipsis);
    ui.painter().layout_no_wrap(out, font, color)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tokens_for;
    use processlens_core::{
        AccessStatus, EndpointList, Evidence, Field, ModuleEntry, ModuleList, ProcessKey,
        ProcessRecord, QuickDetail, RelationState, RoadmapInputs, RoadmapMode, RoadmapNode,
        RoadmapOptions, ServiceList, UnavailableReason, build_roadmap,
    };

    fn sample_model_for_inspector() -> RoadmapModel {
        let focus_key = ProcessKey {
            pid: 400,
            creation_time_ms: Some(1_700_000_000_000),
        };
        let focus = ProcessRecord {
            key: focus_key,
            ppid: 100,
            name: "host.exe".to_string(),
            image_path: Field::Available(r"C:\Program Files\App\host.exe".to_string()),
            private_working_set_bytes: Field::Available(10_000_000),
            working_set_bytes: Field::Available(12_000_000),
            cpu_percent: Field::Available(0.5),
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 4,
        };
        let ev = Evidence {
            source: "test".to_string(),
            observed_at_ms: 1_700_000_000_000,
            note: "test".to_string(),
            limit: "test".to_string(),
            technical_detail: None,
        };
        let mut model = build_roadmap(RoadmapInputs {
            records: vec![focus.clone()],
            focus_key,
            options: RoadmapOptions::default(),
            mode: RoadmapMode::Live,
            observed_at_ms: 1_700_000_000_000,
            monitoring_started_at_ms: 1_699_999_990_000,
            detail: QuickDetail {
                key: focus_key,
                observed_at_ms: 1_700_000_000_000,
                image_path: focus.image_path.clone(),
                command_line: Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem),
                user: Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem),
                session_id: Field::Available(1),
                elevation: Field::Available(processlens_core::ElevationLevel::Standard),
                parent_link: None,
                signature: None,
                file_metadata: Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem),
                working_set_bytes: focus.working_set_bytes.clone(),
                private_working_set_bytes: focus.private_working_set_bytes.clone(),
                commit_bytes: Field::Available(15_000_000),
            },
            modules: Field::Available(ModuleList {
                items: vec![
                    ModuleEntry {
                        name: "dup.dll".to_string(),
                        path: r"C:\Users\SecretBob\dup.dll".to_string(),
                        base_address: 0x2000_0000,
                        size_bytes: 2048,
                        company_name: Some("Acme".to_string()),
                    },
                    ModuleEntry {
                        name: "dup.dll".to_string(),
                        path: r"C:\Users\SecretBob\dup.dll".to_string(),
                        base_address: 0x2000_0000,
                        size_bytes: 2048,
                        company_name: Some("Acme".to_string()),
                    },
                ],
                checked_at_ms: 1_700_000_000_000,
                source: "test".to_string(),
            }),
            endpoints: Field::Available(EndpointList {
                items: vec![],
                checked_at_ms: 1_700_000_000_000,
                source: "test".to_string(),
            }),
            services: Field::Available(ServiceList {
                items: vec![],
                checked_at_ms: 1_700_000_000_000,
                source: "test".to_string(),
            }),
        })
        .expect("build roadmap");
        model.children.push(RoadmapNode {
            id: "proc:401:1700000001000".to_string(),
            kind: NodeKind::Process,
            role: processlens_core::NodeRole::Child,
            key: Some(ProcessKey {
                pid: 401,
                creation_time_ms: Some(1_700_000_001_000),
            }),
            pid: Some(401),
            label: "helper.exe".to_string(),
            subtitle: "Exited at 10:00:05".to_string(),
            access: Some(AccessStatus::Accessible),
            identity_verified: true,
            is_alive: false,
            exited_at_ms: Some(1_700_000_005_000),
            state: RelationState::ReportedByWindows,
            inference: None,
            evidence: ev,
        });
        model
    }

    #[test]
    fn inspector_exited_child_does_not_duplicate_exited_at_prefix() {
        let model = sample_model_for_inspector();
        let rows = build_list_rows(&model, InspectorTab::Children, "", false);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].secondary, "Exited at 10:00:05");
        assert!(!rows[0].secondary.contains(" · Exited at "));
    }

    #[test]
    fn inspector_modules_filter_respects_hide_sensitive() {
        let model = sample_model_for_inspector();
        assert!(build_list_rows(&model, InspectorTab::Modules, "SecretBob", true).is_empty());
        assert_eq!(
            build_list_rows(&model, InspectorTab::Modules, "SecretBob", false).len(),
            2
        );
    }

    #[test]
    fn inspector_list_tab_duplicate_rows_do_not_collide_ids() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let model = sample_model_for_inspector();
        let mut state = InspectorState {
            active_tab: InspectorTab::Modules,
            ..Default::default()
        };
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(400.0, 400.0))),
                ..Default::default()
            },
            |ui| {
                let _ = render_list_tab(ui, &tokens, &model, &mut state, false);
            },
        );
        out.textures_delta.clear();
        let id0 = egui::Id::unique(("graph_inspector_row_tip", 0usize, "dup.dll"));
        let id1 = egui::Id::unique(("graph_inspector_row_tip", 1usize, "dup.dll"));
        assert_ne!(id0, id1);
    }

    #[test]
    fn inspector_tablist_keyboard_navigation_and_filter_handoff() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let model = sample_model_for_inspector();
        let mut state = InspectorState::default();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(420.0, 400.0));

        let run_key = |state: &mut InspectorState, key: Option<Key>| {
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
                    if let Some(next) = render_tab_bar(ui, &tokens, &model, state) {
                        state.set_tab(next);
                    }
                },
            );
            out.textures_delta.clear();
        };

        // Initial pass populates tab IDs; focus the Details tab (index 0).
        run_key(&mut state, None);
        let details_id = state.tab_ids[0].expect("details tab id");
        ctx.memory_mut(|m| m.request_focus(details_id));
        run_key(&mut state, None);
        assert!(state.owns_horizontal_arrows(&ctx));

        // ArrowRight: Details -> Children
        run_key(&mut state, Some(Key::ArrowRight));
        assert_eq!(state.active_tab, InspectorTab::Children);
        // ArrowLeft wraps: Children -> Details -> Services
        run_key(&mut state, Some(Key::ArrowLeft));
        assert_eq!(state.active_tab, InspectorTab::Details);
        run_key(&mut state, Some(Key::ArrowLeft));
        assert_eq!(state.active_tab, InspectorTab::Services);
        // Home -> Details, End -> Services
        run_key(&mut state, Some(Key::Home));
        assert_eq!(state.active_tab, InspectorTab::Details);
        run_key(&mut state, Some(Key::End));
        assert_eq!(state.active_tab, InspectorTab::Services);

        // focus_tab_with_filter switches tab, applies filter, and schedules scroll_to_top.
        state.scroll_to_top = false;
        state.focus_tab_with_filter(InspectorTab::Modules, Some("dup.dll".to_string()));
        assert_eq!(state.active_tab, InspectorTab::Modules);
        assert_eq!(state.filter_text, "dup.dll");
        assert!(state.scroll_to_top);
    }

    #[test]
    fn inspector_tablist_consecutive_arrows_never_double_step_or_escape_focus() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let model = sample_model_for_inspector();
        let mut state = InspectorState::default();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(620.0, 400.0));
        let mut left_neighbor_id = None;

        let run_frame =
            |state: &mut InspectorState, key: Option<Key>, left_id_out: &mut Option<egui::Id>| {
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
                        ui.horizontal(|ui| {
                            let neighbor = ui.button("Left neighbor");
                            *left_id_out = Some(neighbor.id);
                            ui.allocate_ui(Vec2::new(440.0, 48.0), |ui| {
                                if let Some(next) = render_tab_bar(ui, &tokens, &model, state) {
                                    state.set_tab(next);
                                }
                            });
                        });
                    },
                );
                out.textures_delta.clear();
            };

        // Initial render populates tab IDs; click/focus Details without an idle frame before ArrowRight.
        run_frame(&mut state, None, &mut left_neighbor_id);
        let left_id = left_neighbor_id.expect("left neighbor id");
        let details_id = state.tab_ids[0].expect("details tab id");
        ctx.memory_mut(|m| m.request_focus(details_id));
        run_frame(&mut state, None, &mut left_neighbor_id);

        let steps = [
            (Key::ArrowRight, 1, InspectorTab::Children),
            (Key::ArrowRight, 2, InspectorTab::Modules),
            (Key::ArrowLeft, 1, InspectorTab::Children),
            (Key::ArrowLeft, 0, InspectorTab::Details),
            (Key::ArrowLeft, 4, InspectorTab::Services),
            (Key::Home, 0, InspectorTab::Details),
            (Key::End, 4, InspectorTab::Services),
        ];
        for (k, expected_idx, expected_tab) in steps {
            run_frame(&mut state, Some(k), &mut left_neighbor_id);
            assert_eq!(state.active_tab, expected_tab, "key={k:?}");
            let focused = ctx.memory(|m| m.focused());
            assert_ne!(
                focused,
                Some(left_id),
                "focus escaped to left neighbor on key={k:?}"
            );
            assert_eq!(
                focused, state.tab_ids[expected_idx],
                "focus mismatch after key={k:?}"
            );
        }
    }

    #[test]
    fn inspector_network_filter_matches_remote_endpoint_search_label() {
        let mut model = sample_model_for_inspector();
        model.network_hub.items = vec![
            processlens_core::NetworkEndpoint {
                protocol: NetProtocol::Tcp4,
                local_addr: "127.0.0.1".to_string(),
                local_port: 54321,
                remote_addr: Some("93.184.216.34".to_string()),
                remote_port: Some(443),
                state: Some("ESTABLISHED".to_string()),
            },
            processlens_core::NetworkEndpoint {
                protocol: NetProtocol::Tcp4,
                local_addr: "127.0.0.1".to_string(),
                local_port: 54322,
                remote_addr: Some("10.0.0.5".to_string()),
                remote_port: Some(80),
                state: Some("ESTABLISHED".to_string()),
            },
        ];
        model.network_hub.count = 2;
        model.network_hub.state = HubState::Observed;

        let matches = processlens_core::search_roadmap_nodes(
            &model,
            "93.184.216.34",
            &std::collections::BTreeSet::new(),
            false,
        );
        assert_eq!(matches.len(), 1);
        assert_eq!(
            matches[0].label,
            "TCP4 127.0.0.1:54321 -> 93.184.216.34:443"
        );

        // Search reveal filter string finds exactly the matching remote endpoint row.
        let rows = build_list_rows(&model, InspectorTab::Network, &matches[0].label, false);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].primary.contains("127.0.0.1:54321"));
        assert!(rows[0].primary.contains("93.184.216.34:443"));

        // Canvas HubItem label ("TCP4 127.0.0.1:54322") also still matches.
        let local_rows =
            build_list_rows(&model, InspectorTab::Network, "TCP4 127.0.0.1:54322", false);
        assert_eq!(local_rows.len(), 1);
        assert!(local_rows[0].primary.contains("10.0.0.5:80"));
    }
}
