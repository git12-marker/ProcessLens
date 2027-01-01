//! Accessible card-based Process Graph Outline view.

use std::collections::BTreeSet;

use egui::{
    Align, CornerRadius, FontId, Layout, Margin, Response, Sense, Stroke, StrokeKind, UiBuilder,
    Vec2, pos2,
};
use processlens_core::{
    HubState, LayoutFilters, NodeKind, ProcessKey, RelationState, ResourceHub, RoadmapModel,
    WhyTarget, search_roadmap_nodes, state_label, unavailable_text,
};

use crate::a11y::annotate_named_button;
use crate::icons::{IconName, draw_icon};
use crate::os::format_time_local;
use crate::theme::{BadgeTone, ThemeTokens, pill_badge, semibold_font, state_chip};
use crate::views::graph_inspector::InspectorTab;

/// Which dependency filter layer can be restored from an Outline card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutlineFilterKey {
    Children,
    Modules,
    Network,
    Services,
}

/// Actions emitted by [`render_graph_outline`].
#[derive(Debug, Clone, PartialEq)]
pub enum OutlineAction {
    None,
    Recenter(ProcessKey, String),
    OpenWhy(WhyTarget),
    ExtendAncestors,
    RestoreFilter(OutlineFilterKey),
    OpenHubTab(InspectorTab),
    InspectHub { hub_id: String, tab: InspectorTab },
}

/// Renders the accessible card-based Outline view.
pub fn render_graph_outline(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    model: &RoadmapModel,
    filters: LayoutFilters,
    search_query: &str,
    hide_sensitive: bool,
) -> OutlineAction {
    let mut action = OutlineAction::None;
    let search_hits = compute_outline_search_hits(model, search_query, hide_sensitive);
    ui.scope_builder(
        UiBuilder::new()
            .id_salt("graph_outline_region")
            .accessibility_role(egui::accesskit::Role::Region)
            .accessibility_label("Accessible process graph outline"),
        |ui| {
            egui::ScrollArea::vertical()
                .id_salt("graph_outline_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(Margin::same(16))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 12.0;

                                // Focus card
                                let focus_action =
                                    render_focus_card(ui, tokens, model, &search_hits);
                                if action == OutlineAction::None
                                    && focus_action != OutlineAction::None
                                {
                                    action = focus_action;
                                }

                                // Origin (ancestors) card
                                let anc_action =
                                    render_ancestors_card(ui, tokens, model, &search_hits);
                                if action == OutlineAction::None
                                    && anc_action != OutlineAction::None
                                {
                                    action = anc_action;
                                }

                                // Children card
                                let child_action = render_children_card(
                                    ui,
                                    tokens,
                                    model,
                                    filters.children,
                                    &search_hits,
                                );
                                if action == OutlineAction::None
                                    && child_action != OutlineAction::None
                                {
                                    action = child_action;
                                }

                                // Hubs: Modules, Network, Services
                                let hubs: [(_, _, _, _, _); 3] = [
                                    (
                                        IconName::Layers,
                                        &model.modules_hub.id,
                                        &model.modules_hub.label,
                                        hub_summary_data(&model.modules_hub),
                                        (
                                            filters.modules,
                                            OutlineFilterKey::Modules,
                                            InspectorTab::Modules,
                                        ),
                                    ),
                                    (
                                        IconName::Globe,
                                        &model.network_hub.id,
                                        &model.network_hub.label,
                                        hub_summary_data(&model.network_hub),
                                        (
                                            filters.network,
                                            OutlineFilterKey::Network,
                                            InspectorTab::Network,
                                        ),
                                    ),
                                    (
                                        IconName::Server,
                                        &model.services_hub.id,
                                        &model.services_hub.label,
                                        hub_summary_data(&model.services_hub),
                                        (
                                            filters.services,
                                            OutlineFilterKey::Services,
                                            InspectorTab::Services,
                                        ),
                                    ),
                                ];
                                for (icon, hub_id, label, data, (visible, filter_key, tab)) in hubs
                                {
                                    let hub_action = render_hub_card(
                                        ui,
                                        tokens,
                                        icon,
                                        hub_id,
                                        label,
                                        data,
                                        visible,
                                        filter_key,
                                        tab,
                                        search_hits.contains(hub_id),
                                    );
                                    if action == OutlineAction::None
                                        && hub_action != OutlineAction::None
                                    {
                                        action = hub_action;
                                    }
                                }

                                // Observation limits card
                                render_limits_card(ui, tokens, model);
                            });
                        });
                });
        },
    );
    action
}

fn compute_outline_search_hits(
    model: &RoadmapModel,
    search_query: &str,
    hide_sensitive: bool,
) -> BTreeSet<String> {
    let trimmed = search_query.trim();
    if trimmed.is_empty() {
        return BTreeSet::new();
    }
    let mut hits = BTreeSet::new();
    for m in search_roadmap_nodes(model, trimmed, &BTreeSet::new(), hide_sensitive) {
        hits.insert(m.id);
        if let Some(parent) = m.collapsed_hub_id {
            hits.insert(parent);
        }
    }
    hits
}

struct HubSummaryData {
    state: HubState,
    count: usize,
    checked_at_ms: i64,
    edge_state: RelationState,
    unavailable_reason: Option<processlens_core::UnavailableReason>,
    evidence: processlens_core::Evidence,
}

fn hub_summary_data<T>(hub: &ResourceHub<T>) -> HubSummaryData {
    HubSummaryData {
        state: hub.state,
        count: hub.count,
        checked_at_ms: hub.checked_at_ms,
        edge_state: hub.edge_state,
        unavailable_reason: hub.unavailable_reason,
        evidence: hub.evidence.clone(),
    }
}

fn render_focus_card(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    model: &RoadmapModel,
    search_hits: &BTreeSet<String>,
) -> OutlineAction {
    let mut action = OutlineAction::None;
    let focus = &model.focus;
    let highlighted = search_hits.contains(&focus.id);
    region_card(
        ui,
        tokens,
        false,
        |ui| {
            card_title(ui, tokens, IconName::Center, "Focus process", None);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let text = match focus.exited_at_ms {
                    Some(ts) => format!("Exited at {} — last seen", format_time_local(Some(ts))),
                    None => "Focus".to_string(),
                };
                let (tone, icon) = if focus.exited_at_ms.is_some() {
                    (BadgeTone::Exited, IconName::Clock)
                } else {
                    (BadgeTone::Reported, IconName::Check)
                };
                state_chip(ui, tokens, tone, Some(icon), &text);
            });
        },
        |ui| {
            list_row(ui, tokens, false, highlighted, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        egui::RichText::new(&focus.label)
                            .font(semibold_font(tokens.text_sm))
                            .color(tokens.ink),
                    );
                    ui.label(
                        egui::RichText::new(&focus.subtitle)
                            .font(FontId::monospace(tokens.text_xs))
                            .color(tokens.ink_3),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let why = draw_outline_btn(ui, tokens, "Why?");
                    annotate_named_button(&why, &format!("Why? {}", focus.label));
                    if why.clicked() {
                        action = OutlineAction::OpenWhy(WhyTarget::from_node(focus));
                    }
                });
            });
        },
    );
    action
}

fn render_ancestors_card(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    model: &RoadmapModel,
    search_hits: &BTreeSet<String>,
) -> OutlineAction {
    let mut header_action = OutlineAction::None;
    let mut body_action = OutlineAction::None;
    region_card(
        ui,
        tokens,
        false,
        |ui| {
            card_title(
                ui,
                tokens,
                IconName::ArrowUp,
                "Origin (ancestors)",
                Some(model.ancestors.len()),
            );
            if model.can_extend_ancestors {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let more = draw_outline_btn(ui, tokens, "Show more ancestors");
                    annotate_named_button(&more, "Show more ancestors");
                    if more.clicked() {
                        header_action = OutlineAction::ExtendAncestors;
                    }
                });
            }
        },
        |ui| {
            if model.ancestors.is_empty() {
                empty_note(ui, tokens, "No reported parent process (root process).");
                return;
            }
            for (idx, anc) in model.ancestors.iter().enumerate() {
                let highlighted = search_hits.contains(&anc.id);
                list_row(ui, tokens, idx > 0, highlighted, |ui| {
                    let max_main_w = (ui.available_width() - 130.0).max(80.0);
                    ui.vertical(|ui| {
                        ui.set_max_width(max_main_w);
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
                            ui.label(
                                egui::RichText::new(&anc.label)
                                    .font(semibold_font(tokens.text_sm))
                                    .color(tokens.ink),
                            );
                            let (tone, icon) = chip_style(anc.state, anc.exited_at_ms);
                            let text = state_label(anc.state, anc.inference);
                            state_chip(ui, tokens, tone, Some(icon), &text);
                        });
                        ui.label(
                            egui::RichText::new(&anc.subtitle)
                                .font(FontId::monospace(tokens.text_xs))
                                .color(tokens.ink_3),
                        );
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let why = draw_outline_btn(ui, tokens, "Why?");
                        annotate_named_button(&why, &format!("Why? {}", anc.label));
                        if why.clicked() {
                            body_action = OutlineAction::OpenWhy(WhyTarget::from_node(anc));
                        }
                        if let Some(anc_key) = anc.key
                            && anc.kind == NodeKind::Process
                        {
                            let focus_btn = draw_outline_btn(ui, tokens, "Focus");
                            annotate_named_button(&focus_btn, &format!("Focus {}", anc.label));
                            if focus_btn.clicked() {
                                body_action = OutlineAction::Recenter(anc_key, anc.label.clone());
                            }
                        }
                    });
                });
            }
        },
    );
    if header_action != OutlineAction::None {
        header_action
    } else {
        body_action
    }
}

fn render_children_card(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    model: &RoadmapModel,
    visible: bool,
    search_hits: &BTreeSet<String>,
) -> OutlineAction {
    let mut header_action = OutlineAction::None;
    let mut body_action = OutlineAction::None;
    let overflow_id = format!("overflow:{}", model.focus.id);
    region_card(
        ui,
        tokens,
        false,
        |ui| {
            card_title(
                ui,
                tokens,
                IconName::Map,
                "Children",
                Some(model.total_children_count),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !visible {
                    let show = draw_outline_btn(ui, tokens, "Hidden by filter — show");
                    annotate_named_button(&show, "Show Children layer");
                    if show.clicked() {
                        header_action = OutlineAction::RestoreFilter(OutlineFilterKey::Children);
                    }
                } else if !model.overflow_children.is_empty() {
                    let label = format!("Reveal all {}", model.total_children_count);
                    let reveal = draw_outline_btn(ui, tokens, &label);
                    annotate_named_button(&reveal, &label);
                    if reveal.clicked() {
                        header_action = OutlineAction::OpenHubTab(InspectorTab::Children);
                    }
                }
            });
        },
        |ui| {
            if !visible {
                empty_note(ui, tokens, "Hidden by filter.");
                return;
            }
            if model.total_children_count == 0 {
                empty_note(
                    ui,
                    tokens,
                    &format!(
                        "None observed since {} (monitoring started).",
                        format_time_local(Some(model.monitoring_started_at_ms))
                    ),
                );
                return;
            }
            for (idx, child) in model.children.iter().enumerate() {
                let highlighted = search_hits.contains(&child.id);
                list_row(ui, tokens, idx > 0, highlighted, |ui| {
                    let max_main_w = (ui.available_width() - 130.0).max(80.0);
                    ui.vertical(|ui| {
                        ui.set_max_width(max_main_w);
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
                            ui.label(
                                egui::RichText::new(&child.label)
                                    .font(semibold_font(tokens.text_sm))
                                    .color(tokens.ink),
                            );
                            let (tone, icon) = chip_style(child.state, child.exited_at_ms);
                            let chip_text = match child.exited_at_ms {
                                Some(ts) => format!("Exited at {}", format_time_local(Some(ts))),
                                None => "Reported child".to_string(),
                            };
                            state_chip(ui, tokens, tone, Some(icon), &chip_text);
                        });
                        ui.label(
                            egui::RichText::new(&child.subtitle)
                                .font(FontId::monospace(tokens.text_xs))
                                .color(tokens.ink_3),
                        );
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let why = draw_outline_btn(ui, tokens, "Why?");
                        annotate_named_button(&why, &format!("Why? {}", child.label));
                        if why.clicked() {
                            body_action = OutlineAction::OpenWhy(WhyTarget::from_node(child));
                        }
                        if let Some(child_key) = child.key {
                            let focus_btn = draw_outline_btn(ui, tokens, "Focus");
                            annotate_named_button(&focus_btn, &format!("Focus {}", child.label));
                            if focus_btn.clicked() {
                                body_action =
                                    OutlineAction::Recenter(child_key, child.label.clone());
                            }
                        }
                    });
                });
            }
            if !model.overflow_children.is_empty() {
                let overflow_hit = search_hits.contains(&overflow_id);
                list_row(ui, tokens, true, overflow_hit, |ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "+{} more children available in the Inspector panel.",
                            model.overflow_children.len()
                        ))
                        .font(FontId::proportional(tokens.text_xs))
                        .color(tokens.ink_3),
                    );
                });
            }
        },
    );
    if header_action != OutlineAction::None {
        header_action
    } else {
        body_action
    }
}

#[allow(clippy::too_many_arguments)]
fn render_hub_card(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    icon: IconName,
    hub_id: &str,
    label: &str,
    hub: HubSummaryData,
    visible: bool,
    filter_key: OutlineFilterKey,
    tab: InspectorTab,
    highlighted: bool,
) -> OutlineAction {
    let mut action = OutlineAction::None;
    let checked_str = format_time_local(Some(hub.checked_at_ms));
    region_card(
        ui,
        tokens,
        highlighted,
        |ui| {
            card_title(ui, tokens, icon, label, Some(hub.count));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if !visible {
                    let show = draw_outline_btn(ui, tokens, "Hidden by filter — show");
                    annotate_named_button(&show, &format!("Show {label} layer"));
                    if show.clicked() {
                        action = OutlineAction::RestoreFilter(filter_key);
                    }
                } else {
                    let why = draw_outline_btn(ui, tokens, "Why?");
                    annotate_named_button(&why, &format!("Why? {label}"));
                    if why.clicked() {
                        action = OutlineAction::OpenWhy(WhyTarget {
                            title: format!("{label} ({})", hub.count),
                            subtitle: Some(format!("Checked {checked_str}")),
                            state: if hub.state == HubState::NotVisible {
                                RelationState::Unavailable
                            } else {
                                hub.edge_state
                            },
                            inference: None,
                            evidence: hub.evidence.clone(),
                            exited_at_ms: None,
                        });
                    }
                    let inspect = draw_outline_btn(ui, tokens, "Inspect list");
                    annotate_named_button(&inspect, &format!("Inspect {label} list"));
                    if inspect.clicked() {
                        action = OutlineAction::InspectHub {
                            hub_id: hub_id.to_string(),
                            tab,
                        };
                    }
                    ui.label(
                        egui::RichText::new(format!("Checked {checked_str}"))
                            .font(FontId::monospace(tokens.text_xs))
                            .color(tokens.ink_3),
                    );
                }
            });
        },
        |ui| {
            let body = if !visible {
                "Hidden by filter.".to_string()
            } else if hub.state == HubState::NotVisible {
                hub.unavailable_reason
                    .as_ref()
                    .map_or_else(|| "Not visible".to_string(), unavailable_text)
            } else if hub.state == HubState::NoneObserved {
                format!("None observed (checked {checked_str}).")
            } else {
                format!(
                    "Observed {} item{} at {checked_str}.",
                    hub.count,
                    if hub.count == 1 { "" } else { "s" }
                )
            };
            empty_note(ui, tokens, &body);
        },
    );
    action
}

fn render_limits_card(ui: &mut egui::Ui, tokens: &ThemeTokens, model: &RoadmapModel) {
    region_card(
        ui,
        tokens,
        false,
        |ui| {
            card_title(ui, tokens, IconName::Info, "Observation limits", None);
        },
        |ui| {
            for (idx, line) in model.limits.iter().enumerate() {
                list_row(ui, tokens, idx > 0, false, |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(line)
                                .font(FontId::proportional(tokens.text_xs))
                                .color(tokens.ink_2),
                        )
                        .wrap(),
                    );
                });
            }
        },
    );
}

fn region_card(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    highlighted: bool,
    header: impl FnOnce(&mut egui::Ui),
    body: impl FnOnce(&mut egui::Ui),
) {
    let stroke_color = if highlighted {
        tokens.signal
    } else {
        tokens.rule
    };
    let fill = if highlighted {
        tokens.signal_soft
    } else {
        tokens.paper_2
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(
            if highlighted { 1.5 } else { 1.0 },
            stroke_color,
        ))
        .corner_radius(CornerRadius::same(tokens.radius_md as u8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let hdr_resp = egui::Frame::new()
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            header(ui);
                        });
                    })
                    .response;
                ui.painter().hline(
                    hdr_resp.rect.x_range(),
                    hdr_resp.rect.bottom() - 0.5,
                    Stroke::new(1.0, tokens.rule),
                );
                body(ui);
            });
        });
}

fn card_title(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    icon: IconName,
    title: &str,
    count: Option<usize>,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (ic_rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
        draw_icon(ui.painter(), ic_rect, icon, tokens.ink_2);
        ui.label(
            egui::RichText::new(title)
                .font(semibold_font(tokens.text_sm))
                .color(tokens.ink),
        );
        if let Some(c) = count {
            let text = c.to_string();
            let _ = pill_badge(ui, tokens, BadgeTone::Neutral, None, &text);
        }
    });
}

fn list_row(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    top_border: bool,
    highlighted: bool,
    contents: impl FnOnce(&mut egui::Ui),
) {
    let frame = egui::Frame::new().inner_margin(Margin::symmetric(14, 10));
    let frame = if highlighted {
        frame.fill(tokens.signal_soft)
    } else {
        frame
    };
    let resp = frame
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                contents(ui);
            });
        })
        .response;
    if highlighted {
        ui.painter().vline(
            resp.rect.left() + 1.5,
            resp.rect.y_range(),
            Stroke::new(3.0, tokens.signal),
        );
    }
    if top_border {
        ui.painter().hline(
            resp.rect.x_range(),
            resp.rect.top() + 0.5,
            Stroke::new(1.0, tokens.rule),
        );
    }
}

fn empty_note(ui: &mut egui::Ui, tokens: &ThemeTokens, text: &str) {
    egui::Frame::new()
        .inner_margin(Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                egui::Label::new(
                    egui::RichText::new(text)
                        .font(FontId::proportional(tokens.text_xs))
                        .color(tokens.ink_3),
                )
                .wrap(),
            );
        });
}

fn chip_style(state: RelationState, exited_at_ms: Option<i64>) -> (BadgeTone, IconName) {
    if exited_at_ms.is_some() {
        return (BadgeTone::Exited, IconName::Clock);
    }
    match state {
        RelationState::ReportedByWindows => (BadgeTone::Reported, IconName::Check),
        RelationState::Inferred => (BadgeTone::Inferred, IconName::Help),
        RelationState::Unavailable => (BadgeTone::Unavailable, IconName::Lock),
    }
}

fn draw_outline_btn(ui: &mut egui::Ui, tokens: &ThemeTokens, label: &str) -> Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        FontId::proportional(tokens.text_xs),
        tokens.ink,
    );
    let w = (9.0 + galley.size().x + 9.0).ceil();
    let h = 24.0;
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
        if resp.has_focus() {
            ui.painter().rect_stroke(
                rect,
                radius,
                Stroke::new(2.0, tokens.focus),
                StrokeKind::Inside,
            );
        }
        ui.painter().galley(
            pos2(
                rect.center().x - galley.size().x * 0.5,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            tokens.ink,
        );
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use processlens_core::{
        AccessStatus, ElevationLevel, EndpointList, Field, ModuleEntry, ModuleList, ProcessRecord,
        QuickDetail, RoadmapInputs, RoadmapMode, RoadmapOptions, ServiceList, UnavailableReason,
        build_roadmap,
    };

    #[test]
    fn outline_search_highlights_match_and_respects_hide_sensitive() {
        let focus_k = ProcessKey {
            pid: 500,
            creation_time_ms: Some(1_000),
        };
        let records = vec![ProcessRecord {
            key: focus_k,
            ppid: 0,
            name: "focus.exe".to_string(),
            image_path: Field::Available(r"C:\Test\focus.exe".to_string()),
            private_working_set_bytes: Field::Available(4096),
            working_set_bytes: Field::Available(8192),
            cpu_percent: Field::Available(1.0),
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 2,
        }];
        let model = build_roadmap(RoadmapInputs {
            records,
            focus_key: focus_k,
            options: RoadmapOptions::default(),
            mode: RoadmapMode::Live,
            observed_at_ms: 2_000,
            monitoring_started_at_ms: 1_000,
            detail: QuickDetail {
                key: focus_k,
                observed_at_ms: 2_000,
                image_path: Field::Available(r"C:\Test\focus.exe".to_string()),
                command_line: Field::Unavailable(UnavailableReason::AccessDenied),
                user: Field::Unavailable(UnavailableReason::AccessDenied),
                session_id: Field::Available(1),
                elevation: Field::Available(ElevationLevel::Standard),
                parent_link: None,
                signature: None,
                file_metadata: Field::Unavailable(UnavailableReason::AccessDenied),
                working_set_bytes: Field::Available(8192),
                private_working_set_bytes: Field::Available(4096),
                commit_bytes: Field::Available(8192),
            },
            modules: Field::Available(ModuleList {
                items: vec![ModuleEntry {
                    name: "hidden.dll".to_string(),
                    path: r"C:\Users\SecretBob\hidden.dll".to_string(),
                    base_address: 0x1000_0000,
                    size_bytes: 4096,
                    company_name: None,
                }],
                checked_at_ms: 2_000,
                source: "Test".to_string(),
            }),
            endpoints: Field::Available(EndpointList {
                items: Vec::new(),
                checked_at_ms: 2_000,
                source: "Test".to_string(),
            }),
            services: Field::Available(ServiceList {
                items: Vec::new(),
                checked_at_ms: 2_000,
                source: "Test".to_string(),
            }),
        })
        .expect("build model");

        assert!(compute_outline_search_hits(&model, "SecretBob", true).is_empty());
        assert!(
            compute_outline_search_hits(&model, "SecretBob", false).contains(&model.modules_hub.id)
        );
        assert!(compute_outline_search_hits(&model, "focus", true).contains(&model.focus.id));
    }
}
