//! Top navigation bar mirroring `ui/src/components/TopBar.svelte`.

use egui::{CornerRadius, FontId, Rect, Response, Sense, Stroke, StrokeKind, Vec2, pos2};

use crate::a11y::{annotate_named_button, annotate_nav_tab};
use crate::icons::{IconName, draw_icon};
use crate::theme::{BadgeTone, ThemeTokens, brand_texture, pill_badge, semibold_font};

/// Actions emitted by the top navigation bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopBarAction {
    None,
    NavigateExplorer,
    NavigateRoadmap,
    ToggleTheme,
    OpenGlossary,
    OpenShortcuts,
    OpenSettings,
}

/// Active primary workspace view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveView {
    Explorer,
    Roadmap,
}

/// Renders the 46 px top bar with brand mark, workspace tabs, `No network` pill, and icon controls.
pub fn render_top_bar(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    active_view: ActiveView,
    roadmap_label: Option<&str>,
    roadmap_pid: Option<u32>,
) -> TopBarAction {
    let mut action = TopBarAction::None;
    let bar_rect = ui.available_rect_before_wrap();
    let painter = ui.painter();
    painter.hline(
        bar_rect.x_range(),
        bar_rect.bottom() - 0.5,
        Stroke::new(1.0, tokens.rule),
    );

    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = tokens.space_3;

        // Brand mark + wordmark
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = tokens.space_2;
            let tex = brand_texture(ui.ctx());
            let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
            ui.painter().image(
                tex.id(),
                icon_rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
            ui.label(
                egui::RichText::new("ProcessLens")
                    .font(semibold_font(tokens.text_md))
                    .color(tokens.ink),
            );
        });

        // Navigation tabs pill frame
        let tab_frame = egui::Frame::new()
            .fill(tokens.paper)
            .stroke(Stroke::new(1.0, tokens.rule))
            .corner_radius(CornerRadius::same(tokens.radius_md as u8))
            .inner_margin(egui::Margin::same(2));
        tab_frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let explorer_resp = draw_nav_tab(
                    ui,
                    tokens,
                    IconName::List,
                    "Explorer",
                    active_view == ActiveView::Explorer,
                    true,
                );
                annotate_nav_tab(&explorer_resp, "Explorer", active_view == ActiveView::Explorer);
                if explorer_resp.clicked() {
                    action = TopBarAction::NavigateExplorer;
                }

                let graph_text = match (roadmap_label, roadmap_pid) {
                    (Some(label), Some(pid)) => format!("Graph: {label} ({pid})"),
                    (Some(label), None) => format!("Graph: {label}"),
                    (None, _) => "Process Graph".to_string(),
                };
                let graph_enabled = roadmap_label.is_some();
                let graph_tooltip = roadmap_label.map_or_else(
                    || "Select a process to open its Process Graph".to_string(),
                    |label| format!("Open Process Graph for {label}"),
                );
                let graph_resp = draw_nav_tab(
                    ui,
                    tokens,
                    IconName::Map,
                    &graph_text,
                    active_view == ActiveView::Roadmap,
                    graph_enabled,
                )
                .on_hover_text(graph_tooltip.clone())
                .on_disabled_hover_text(graph_tooltip);
                annotate_nav_tab(
                    &graph_resp,
                    &graph_text,
                    active_view == ActiveView::Roadmap,
                );
                if graph_resp.clicked() && graph_enabled {
                    action = TopBarAction::NavigateRoadmap;
                }
            });
        });

        // Right-aligned privacy badge and utility buttons
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = tokens.space_2;

            let settings_resp = draw_icon_btn(ui, tokens, IconName::Settings, "Settings");
            annotate_named_button(&settings_resp, "Open settings");
            if settings_resp.clicked() {
                action = TopBarAction::OpenSettings;
            }

            let shortcuts_resp =
                draw_icon_btn(ui, tokens, IconName::Keyboard, "Keyboard shortcuts (?)");
            annotate_named_button(&shortcuts_resp, "Open keyboard shortcuts");
            if shortcuts_resp.clicked() {
                action = TopBarAction::OpenShortcuts;
            }

            let glossary_resp = draw_icon_btn(ui, tokens, IconName::Book, "Glossary of terms");
            annotate_named_button(&glossary_resp, "Open glossary");
            if glossary_resp.clicked() {
                action = TopBarAction::OpenGlossary;
            }

            let (theme_icon, theme_tip) = if tokens.dark {
                (IconName::Sun, "Switch to light theme")
            } else {
                (IconName::Moon, "Switch to dark theme")
            };
            let theme_resp = draw_icon_btn(ui, tokens, theme_icon, theme_tip);
            annotate_named_button(&theme_resp, theme_tip);
            if theme_resp.clicked() {
                action = TopBarAction::ToggleTheme;
            }

            ui.add_space(tokens.space_1);
            let pill_resp = pill_badge(
                ui,
                tokens,
                BadgeTone::Neutral,
                Some(IconName::ShieldOff),
                "No network",
            )
            .on_hover_text(
                "ProcessLens does not make network requests. Signature verification is offline and cache-only.",
            );
            ui.ctx().accesskit_node_builder(pill_resp.id, |node| {
                node.set_role(egui::accesskit::Role::Note);
                node.set_label(
                    "No network. ProcessLens does not make network requests. Signature verification is offline and cache-only.",
                );
            });
        });
    });

    action
}

fn draw_nav_tab(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    icon: IconName,
    label: &str,
    active: bool,
    enabled: bool,
) -> Response {
    let font = semibold_font(tokens.text_sm);
    let max_label_w = 220.0;
    let display_label = truncate_to_width(ui, label, &font, max_label_w);
    let galley = ui.painter().layout_no_wrap(display_label, font, tokens.ink);
    let w = (11.0 + 14.0 + 6.0 + galley.size().x + 11.0)
        .ceil()
        .min(260.0);
    let h = 28.0;

    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, h), sense);
    let response = if enabled {
        response
    } else {
        response.on_hover_cursor(egui::CursorIcon::NotAllowed)
    };
    if ui.is_rect_visible(rect) {
        let hovered = enabled && response.hovered();
        let (bg, fg) = if !enabled {
            (egui::Color32::TRANSPARENT, tokens.ink_3)
        } else if active {
            (tokens.paper_3, tokens.ink)
        } else if hovered {
            (tokens.paper_hover, tokens.ink)
        } else {
            (egui::Color32::TRANSPARENT, tokens.ink_2)
        };

        let painter = ui.painter();
        let radius = CornerRadius::same(tokens.radius_sm as u8);
        painter.rect_filled(rect, radius, bg);
        if response.has_focus() {
            painter.rect_stroke(
                rect,
                radius,
                Stroke::new(2.0, tokens.focus),
                StrokeKind::Inside,
            );
        }

        let icon_rect =
            Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), Vec2::splat(14.0));
        draw_icon(painter, icon_rect, icon, fg);
        let text_pos = pos2(rect.left() + 31.0, rect.center().y - galley.size().y * 0.5);
        painter.galley(text_pos, galley, fg);
    }
    response
}

fn draw_icon_btn(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    icon: IconName,
    tooltip: &str,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let bg = if hovered {
            tokens.paper_hover
        } else {
            egui::Color32::TRANSPARENT
        };
        let fg = if hovered { tokens.ink } else { tokens.ink_2 };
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
        let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(15.0));
        draw_icon(ui.painter(), icon_rect, icon, fg);
    }
    response.on_hover_text(tooltip)
}

fn truncate_to_width(ui: &egui::Ui, text: &str, font: &FontId, max_width: f32) -> String {
    let full = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), egui::Color32::WHITE);
    if full.size().x <= max_width {
        return text.to_string();
    }
    let ellipsis = "…";
    let mut out = String::new();
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        candidate.push_str(ellipsis);
        let measured = ui
            .painter()
            .layout_no_wrap(candidate, font.clone(), egui::Color32::WHITE);
        if measured.size().x > max_width {
            break;
        }
        out.push(ch);
    }
    out.push_str(ellipsis);
    out
}
