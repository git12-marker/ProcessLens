//! Bottom status bar showing live sampling state, counts, and quick controls.

use egui::{CornerRadius, FontId, Rect, Response, Sense, Stroke, StrokeKind, Vec2, pos2};
use processlens_core::TimestampMs;

use crate::a11y::annotate_toggle_button;
use crate::icons::{IconName, draw_icon};
use crate::os::format_time_local;
use crate::theme::{BadgeTone, ThemeTokens, pill_badge};

/// Renders the 28 px status bar. Returns `true` if the user toggled `Hide sensitive values`.
#[allow(clippy::too_many_arguments)]
pub fn render_status_bar(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    process_count: usize,
    paused: bool,
    interval_ms: Option<u32>,
    sampled_at_ms: Option<TimestampMs>,
    is_elevated: bool,
    hide_sensitive: bool,
    settings_save_error: Option<&str>,
) -> bool {
    let mut toggle_sensitive = false;
    let bar_rect = ui.available_rect_before_wrap();
    ui.painter().hline(
        bar_rect.x_range(),
        bar_rect.top() + 0.5,
        Stroke::new(1.0, tokens.rule),
    );

    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = tokens.space_3;

        ui.label(
            egui::RichText::new(format!("{} processes", format_count(process_count)))
                .font(FontId::monospace(tokens.text_xs))
                .color(tokens.ink_2),
        );
        status_sep(ui, tokens);

        if paused || interval_ms.is_none() {
            let label = match sampled_at_ms {
                Some(ms) => format!("Paused — {}", format_time_local(Some(ms))),
                None => "Paused".to_string(),
            };
            pill_badge(ui, tokens, BadgeTone::Paused, Some(IconName::Pause), &label);
        } else {
            let rate = format_rate_text(interval_ms);
            live_pill(ui, tokens, &format!("Live · {rate}"));
        }

        status_sep(ui, tokens);
        ui.label(
            egui::RichText::new(if is_elevated {
                "Elevated — read-only"
            } else {
                "Standard user — read-only"
            })
            .font(FontId::proportional(tokens.text_xs))
            .color(tokens.ink_2),
        );

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = tokens.space_3;

            ui.label(
                egui::RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                    .font(FontId::monospace(tokens.text_xs))
                    .color(tokens.ink_2),
            );
            status_sep(ui, tokens);

            let label = if hide_sensitive {
                "Sensitive hidden"
            } else {
                "Hide sensitive values"
            };
            let icon = if hide_sensitive {
                IconName::EyeOff
            } else {
                IconName::Eye
            };
            let resp = draw_sensitive_toggle(ui, tokens, icon, label, hide_sensitive)
                .on_hover_text(
                    "Mask command lines, user names, and full file paths for screen sharing",
                );
            annotate_toggle_button(&resp, label, hide_sensitive);
            if resp.clicked() {
                toggle_sensitive = true;
            }
            if let Some(err) = settings_save_error {
                status_sep(ui, tokens);
                let _ = pill_badge(
                    ui,
                    tokens,
                    BadgeTone::Danger,
                    Some(IconName::Alert),
                    "Settings not saved",
                )
                .on_hover_text(err);
            }
        });
    });

    toggle_sensitive
}

fn status_sep(ui: &mut egui::Ui, tokens: &ThemeTokens) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 12.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().vline(
            rect.center().x,
            rect.y_range(),
            Stroke::new(1.0, tokens.rule),
        );
    }
}

fn live_pill(ui: &mut egui::Ui, tokens: &ThemeTokens, text: &str) -> Response {
    let font = FontId::proportional(tokens.text_xs);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font, tokens.reported);
    let w = (8.0 + 6.0 + 5.0 + galley.size().x + 8.0).ceil();
    let h = 20.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(10),
            tokens.reported_soft,
            Stroke::new(1.0, tokens.reported_border),
            StrokeKind::Inside,
        );
        painter.circle_filled(
            pos2(rect.left() + 11.0, rect.center().y),
            3.0,
            tokens.reported,
        );
        painter.galley(
            pos2(rect.left() + 19.0, rect.center().y - galley.size().y * 0.5),
            galley,
            tokens.reported,
        );
    }
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_role(egui::accesskit::Role::Label);
        node.set_label(text);
    });
    response
}

fn draw_sensitive_toggle(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    icon: IconName,
    label: &str,
    active: bool,
) -> Response {
    let font = FontId::proportional(tokens.text_xs);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, tokens.ink_2);
    let w = (7.0 + 12.0 + 5.0 + galley.size().x + 7.0).ceil();
    let h = 21.0;

    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let (bg, border, fg) = if active {
            (
                tokens.inferred_soft,
                tokens.inferred_border,
                tokens.inferred,
            )
        } else if hovered {
            (tokens.paper_hover, egui::Color32::TRANSPARENT, tokens.ink)
        } else {
            (
                egui::Color32::TRANSPARENT,
                egui::Color32::TRANSPARENT,
                tokens.ink_2,
            )
        };
        let radius = CornerRadius::same(tokens.radius_xs as u8);
        ui.painter().rect(
            rect,
            radius,
            bg,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect,
                radius,
                Stroke::new(2.0, tokens.focus),
                StrokeKind::Inside,
            );
        }
        let icon_rect =
            Rect::from_center_size(pos2(rect.left() + 13.0, rect.center().y), Vec2::splat(12.0));
        draw_icon(ui.painter(), icon_rect, icon, fg);
        ui.painter().galley(
            pos2(rect.left() + 24.0, rect.center().y - galley.size().y * 0.5),
            galley,
            fg,
        );
    }
    response
}

fn format_rate_text(interval_ms: Option<u32>) -> String {
    let Some(ms) = interval_ms else {
        return "Paused".to_string();
    };
    if ms == 1_000 {
        return "1/s".to_string();
    }
    if ms < 1_000 {
        let rate = (1_000.0 / ms.max(1) as f64).round() as u32;
        return format!("{rate}/s");
    }
    if ms.is_multiple_of(1_000) {
        format!("1/{}s", ms / 1_000)
    } else {
        let secs = ms as f64 / 1_000.0;
        let formatted = format!("{secs:.1}");
        format!("1/{}s", formatted.trim_end_matches(".0"))
    }
}

fn format_count(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (idx, ch) in s.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}
