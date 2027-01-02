//! Compact, read-only CPU and Memory sparklines for Explorer Details.
//!
//! Renders strictly on demand (zero timers, zero animations, zero extra repaints).
//! Unavailable observations appear as explicit gaps (broken polylines) rather than
//! fabricated zeros. Private Working Set and Working Set are always labeled
//! explicitly and never mixed within a series.

use egui::{
    Align, Color32, CornerRadius, FontId, Layout, Margin, Pos2, Rect, Sense, Shape, Stroke, Vec2,
    pos2,
};
use processlens_core::{
    MemorySeriesBasis, ProcessMetricSeries, format_bytes, format_cpu, format_elapsed_duration,
};

use crate::os::format_time_local;
use crate::theme::{ThemeTokens, semibold_font};

const PLOT_HEIGHT_COLLECTING: f32 = 28.0;
const PLOT_HEIGHT_ACTIVE: f32 = 34.0;

#[derive(Debug, Clone, Copy)]
enum ChartKind {
    Cpu,
    Memory(MemorySeriesBasis),
}

impl ChartKind {
    fn label(self) -> &'static str {
        match self {
            ChartKind::Cpu => "CPU",
            ChartKind::Memory(basis) => basis.label(),
        }
    }

    fn stroke_color(self, tokens: &ThemeTokens) -> Color32 {
        match self {
            ChartKind::Cpu => tokens.signal,
            ChartKind::Memory(_) => {
                if tokens.dark {
                    Color32::from_rgb(0x34, 0xd3, 0x99)
                } else {
                    Color32::from_rgb(0x05, 0x96, 0x69)
                }
            }
        }
    }

    fn format_value(self, value: f64) -> String {
        match self {
            ChartKind::Cpu => format_cpu(Some(value as f32)),
            ChartKind::Memory(_) => format_bytes(Some(value.max(0.0).round() as u64)),
        }
    }
}

/// Renders stacked compact CPU and Memory sparkline cards inside Explorer Details.
pub fn render_detail_sparklines(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    series: Option<&ProcessMetricSeries>,
    monitoring_paused: bool,
    is_exited: bool,
) {
    let mem_basis = series
        .map(ProcessMetricSeries::memory_basis)
        .unwrap_or(MemorySeriesBasis::PrivateWorkingSet);

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        render_sparkline_card(
            ui,
            tokens,
            ChartKind::Cpu,
            series,
            monitoring_paused,
            is_exited,
        );
        render_sparkline_card(
            ui,
            tokens,
            ChartKind::Memory(mem_basis),
            series,
            monitoring_paused,
            is_exited,
        );
    });
}

fn render_sparkline_card(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    kind: ChartKind,
    series: Option<&ProcessMetricSeries>,
    monitoring_paused: bool,
    is_exited: bool,
) {
    let sample_count = series.map_or(0, ProcessMetricSeries::sample_count);
    let collecting = series.is_none_or(ProcessMetricSeries::is_collecting);
    let elapsed_txt = series
        .map(|s| format_elapsed_duration(s.elapsed_ms()))
        .unwrap_or_else(|| "0 s".to_string());

    let (current_val, peak_val, valid_count) = match (series, kind) {
        (Some(s), ChartKind::Cpu) => (
            s.current_cpu().map(f64::from),
            s.peak_cpu().map(f64::from),
            s.valid_cpu_count(),
        ),
        (Some(s), ChartKind::Memory(basis)) => (
            s.current_memory(basis).map(|v| v as f64),
            s.peak_memory(basis).map(|v| v as f64),
            s.valid_memory_count(basis),
        ),
        (None, _) => (None, None, 0),
    };

    let stats_text = if collecting {
        current_val
            .map(|v| kind.format_value(v))
            .unwrap_or_else(|| "\u{2014}".to_string())
    } else if valid_count == 0 {
        "\u{2014}".to_string()
    } else {
        let cur = current_val
            .map(|v| kind.format_value(v))
            .unwrap_or_else(|| "\u{2014}".to_string());
        let pk = peak_val
            .map(|v| kind.format_value(v))
            .unwrap_or_else(|| "\u{2014}".to_string());
        format!("{cur} \u{00b7} peak {pk}")
    };

    let mut caption = if collecting {
        if sample_count == 1 {
            "Collecting\u{2026} (1/2 samples)".to_string()
        } else {
            "Collecting\u{2026}".to_string()
        }
    } else {
        format!("{sample_count} samples \u{00b7} {elapsed_txt}")
    };
    if is_exited {
        caption.push_str(" \u{00b7} Exited");
    } else if monitoring_paused {
        caption.push_str(" \u{00b7} Paused");
    }

    let a11y_summary = if collecting {
        format!("{} sparkline: Collecting\u{2026}", kind.label())
    } else if valid_count == 0 {
        if matches!(kind, ChartKind::Cpu) && series.is_some_and(|s| s.cpu_awaiting_next_sample) {
            format!("{} sparkline: Collecting\u{2026}", kind.label())
        } else {
            format!(
                "{} sparkline: Unavailable ({sample_count} samples over {elapsed_txt})",
                kind.label()
            )
        }
    } else {
        format!(
            "{} sparkline: {stats_text} over {elapsed_txt} ({sample_count} samples)",
            kind.label()
        )
    };

    let card_resp = egui::Frame::new()
        .fill(tokens.paper)
        .stroke(Stroke::new(1.0, tokens.rule))
        .corner_radius(CornerRadius::same(tokens.radius_sm as u8))
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;

                // Row 1: Basis label on left, current & peak on right
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(kind.label())
                            .font(semibold_font(tokens.text_xs))
                            .color(tokens.ink_2),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&stats_text)
                                    .font(FontId::monospace((tokens.text_xs - 0.5).max(10.0)))
                                    .color(tokens.ink),
                            )
                            .truncate(),
                        );
                    });
                });

                // Row 2: Elapsed-time / collecting caption
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&caption)
                            .font(FontId::proportional((tokens.text_xs - 1.0).max(10.0)))
                            .color(tokens.ink_3),
                    )
                    .truncate(),
                );

                // Row 3: Plot area
                let plot_h = if collecting {
                    PLOT_HEIGHT_COLLECTING
                } else {
                    PLOT_HEIGHT_ACTIVE
                };
                let (plot_rect, plot_resp) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width().max(40.0), plot_h),
                    Sense::hover(),
                );

                if ui.is_rect_visible(plot_rect) {
                    draw_plot(
                        ui,
                        tokens,
                        kind,
                        plot_rect,
                        &plot_resp,
                        series,
                        collecting,
                        valid_count,
                    );
                }
            });
        })
        .response;

    ui.ctx().accesskit_node_builder(card_resp.id, |node| {
        node.set_role(egui::accesskit::Role::Group);
        node.set_label(a11y_summary);
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_plot(
    ui: &egui::Ui,
    tokens: &ThemeTokens,
    kind: ChartKind,
    rect: Rect,
    resp: &egui::Response,
    series: Option<&ProcessMetricSeries>,
    collecting: bool,
    valid_count: usize,
) {
    let painter = ui.painter().with_clip_rect(rect);

    // Subtle baseline + top reference rule
    let pad_y = 3.0;
    let inner_top = rect.top() + pad_y;
    let inner_bottom = rect.bottom() - pad_y;
    let inner_h = (inner_bottom - inner_top).max(4.0);
    let inner_left = rect.left() + 1.0;
    let inner_right = rect.right() - 1.0;
    let inner_w = (inner_right - inner_left).max(4.0);

    painter.hline(rect.x_range(), inner_bottom, Stroke::new(1.0, tokens.rule));
    painter.hline(
        rect.x_range(),
        inner_top,
        Stroke::new(
            1.0,
            Color32::from_rgba_unmultiplied(tokens.rule.r(), tokens.rule.g(), tokens.rule.b(), 110),
        ),
    );

    if collecting {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Collecting\u{2026}",
            FontId::proportional((tokens.text_xs - 1.0).max(10.0)),
            tokens.ink_3,
        );
        return;
    }

    let Some(series) = series else {
        return;
    };

    if valid_count == 0 {
        let placeholder = if matches!(kind, ChartKind::Cpu) && series.cpu_awaiting_next_sample {
            "Collecting\u{2026}"
        } else {
            "Unavailable"
        };
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            placeholder,
            FontId::proportional((tokens.text_xs - 1.0).max(10.0)),
            tokens.ink_3,
        );
        return;
    }

    let samples = series.samples();
    let len = samples.len();
    let first_ts = samples.front().map_or(0, |s| s.observed_at_ms);
    let span_ms = series.elapsed_ms();

    let raw_val = |idx: usize| -> Option<f64> {
        let s = &samples[idx];
        match kind {
            ChartKind::Cpu => s.cpu_percent.filter(|v| v.is_finite()).map(f64::from),
            ChartKind::Memory(basis) => {
                ProcessMetricSeries::memory_value_for(s, basis).map(|v| v as f64)
            }
        }
    };

    // Determine Y scale:
    // - CPU: anchored at 0.0 with a 1.0% minimum ceiling so flat/idle processes sit cleanly on baseline.
    // - Memory: padded dynamic range around observed min/max so real small drifts remain legible.
    let (y_min, y_max, force_midline) = match kind {
        ChartKind::Cpu => {
            let max_v = (0..len).filter_map(raw_val).fold(0.0_f64, f64::max);
            (0.0, max_v.max(1.0) * 1.08, false)
        }
        ChartKind::Memory(_) => {
            let mut min_v = f64::INFINITY;
            let mut max_v = f64::NEG_INFINITY;
            for v in (0..len).filter_map(raw_val) {
                min_v = min_v.min(v);
                max_v = max_v.max(v);
            }
            if !min_v.is_finite() || !max_v.is_finite() {
                (0.0, 1.0, false)
            } else if (max_v - min_v).abs() < 1.0 {
                // Steady unchanged memory renders as a calm centered line instead of hugging the floor.
                (0.0, max_v.max(1.0) * 2.0, true)
            } else {
                let raw_span = max_v - min_v;
                let pad = (raw_span * 0.18).max(max_v * 0.015).max(16_384.0);
                ((min_v - pad).max(0.0), max_v + pad, false)
            }
        }
    };

    let y_span = (y_max - y_min).max(1e-6);

    let x_for = |idx: usize| -> f32 {
        let t = if span_ms > 0 {
            let rel = samples[idx].observed_at_ms.saturating_sub(first_ts).max(0);
            (rel as f64 / span_ms as f64).clamp(0.0, 1.0) as f32
        } else if len > 1 {
            idx as f32 / (len - 1) as f32
        } else {
            0.5
        };
        inner_left + t * inner_w
    };

    let y_for = |v: f64| -> f32 {
        if force_midline {
            return inner_top + inner_h * 0.5;
        }
        let norm = ((v - y_min) / y_span).clamp(0.0, 1.0) as f32;
        inner_bottom - norm * inner_h
    };

    let stroke_color = kind.stroke_color(tokens);
    let fill_color = Color32::from_rgba_unmultiplied(
        stroke_color.r(),
        stroke_color.g(),
        stroke_color.b(),
        if tokens.dark { 36 } else { 32 },
    );

    // Partition into contiguous valid runs so `None` samples create explicit visual gaps.
    let mut runs: Vec<Vec<Pos2>> = Vec::new();
    let mut current_run: Vec<Pos2> = Vec::new();
    for idx in 0..len {
        if let Some(v) = raw_val(idx) {
            current_run.push(pos2(x_for(idx), y_for(v)));
        } else if !current_run.is_empty() {
            runs.push(std::mem::take(&mut current_run));
        }
    }
    if !current_run.is_empty() {
        runs.push(current_run);
    }

    let line_stroke = Stroke::new(1.5, stroke_color);
    for run in &runs {
        if run.len() >= 2 {
            // Paint soft area polygon under each contiguous run only (never across gaps).
            let mut mesh = egui::epaint::Mesh::default();
            for (i, pt) in run.iter().enumerate() {
                mesh.colored_vertex(*pt, fill_color);
                mesh.colored_vertex(pos2(pt.x, inner_bottom), Color32::TRANSPARENT);
                if i + 1 < run.len() {
                    let base = (i * 2) as u32;
                    mesh.add_triangle(base, base + 1, base + 2);
                    mesh.add_triangle(base + 1, base + 3, base + 2);
                }
            }
            painter.add(Shape::mesh(mesh));
            painter.add(Shape::line(run.clone(), line_stroke));
        } else if let Some(&pt) = run.first() {
            painter.circle_filled(pt, 2.2, stroke_color);
        }
    }

    // Passive hover crosshair + exact observation tooltip (zero extra repaint requests).
    if resp.hovered()
        && let Some(pointer) = resp.hover_pos()
    {
        let mut best_idx = 0usize;
        let mut best_dx = f32::INFINITY;
        for idx in 0..len {
            let dx = (x_for(idx) - pointer.x).abs();
            if dx < best_dx {
                best_dx = dx;
                best_idx = idx;
            }
        }
        let cx = x_for(best_idx);
        painter.vline(
            cx,
            inner_top..=inner_bottom,
            Stroke::new(1.0, tokens.rule_strong),
        );
        let val_txt = match raw_val(best_idx) {
            Some(v) => {
                let cy = y_for(v);
                painter.circle(
                    pos2(cx, cy),
                    3.0,
                    stroke_color,
                    Stroke::new(1.0, tokens.paper),
                );
                kind.format_value(v)
            }
            None => "Unavailable".to_string(),
        };
        let ts_txt = format_time_local(Some(samples[best_idx].observed_at_ms));
        let tip = format!("{ts_txt} \u{00b7} {}: {val_txt}", kind.label());
        egui::Tooltip::always_open(
            ui.ctx().clone(),
            ui.layer_id(),
            resp.id.with("sparkline_hover_tip"),
            egui::PopupAnchor::Pointer,
        )
        .show(|ui| {
            ui.set_max_width(260.0);
            ui.label(
                egui::RichText::new(tip)
                    .font(FontId::proportional(tokens.text_xs))
                    .color(tokens.ink),
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use egui::{Rect, Vec2, pos2};
    use processlens_core::{
        AccessStatus, Field, MetricSeriesStore, ProcessKey, ProcessRecord, UnavailableReason,
    };

    use crate::theme::tokens_for;

    use super::*;

    fn make_rec(
        pid: u32,
        ts: i64,
        cpu: Field<f32>,
        pws: Field<u64>,
        ws: Field<u64>,
    ) -> ProcessRecord {
        ProcessRecord {
            key: ProcessKey {
                pid,
                creation_time_ms: Some(ts),
            },
            ppid: 4,
            name: "app.exe".to_string(),
            image_path: Field::Available(r"C:\Apps\app.exe".to_string()),
            private_working_set_bytes: pws,
            working_set_bytes: ws,
            cpu_percent: cpu,
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 6,
        }
    }

    fn render_and_labels(
        ctx: &egui::Context,
        width: f32,
        series: Option<&ProcessMetricSeries>,
        paused: bool,
        exited: bool,
    ) -> Vec<String> {
        let tokens = tokens_for(true);
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(width, 260.0))),
                ..Default::default()
            },
            |ui| {
                render_detail_sparklines(ui, &tokens, series, paused, exited);
            },
        );
        out.textures_delta.clear();
        let update = out.platform_output.accesskit_update.expect("accesskit");
        for (_, node) in &update.nodes {
            if let Some(b) = node.bounds()
                && node.role() == egui::accesskit::Role::Group
            {
                assert!(
                    b.x0 >= -1.0 && b.x1 <= f64::from(width) + 1.0,
                    "sparkline card escaped width {width}: {b:?}"
                );
            }
        }
        update
            .nodes
            .iter()
            .filter_map(|(_, n)| n.label().map(str::to_string))
            .collect()
    }

    #[test]
    fn sparklines_show_collecting_until_two_samples_then_render_stats_and_gaps() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();

        // 0 samples -> Collecting…
        let labels_empty = render_and_labels(&ctx, 300.0, None, false, false);
        assert!(
            labels_empty
                .iter()
                .any(|l| l.contains("CPU sparkline: Collecting"))
        );
        assert!(
            labels_empty
                .iter()
                .any(|l| l.contains("Private WS sparkline: Collecting"))
        );

        // 1 sample -> still Collecting…
        let mut store = MetricSeriesStore::new();
        let r1 = make_rec(
            100,
            1_000,
            Field::Unavailable(UnavailableReason::AwaitingNextSample),
            Field::Available(20 * 1_048_576),
            Field::Available(40 * 1_048_576),
        );
        store.record_snapshot(&[r1], 10_000, &[]);
        let labels_one = render_and_labels(&ctx, 364.0, store.get("100:1000"), false, false);
        assert!(
            labels_one
                .iter()
                .any(|l| l.contains("CPU sparkline: Collecting"))
        );

        // 4 samples with a mid-series unavailable gap on CPU and PWS
        let ticks = [
            (
                15_000,
                Field::Available(2.5),
                Field::Available(22 * 1_048_576),
            ),
            (
                20_000,
                Field::Unavailable(UnavailableReason::AccessDenied),
                Field::Unavailable(UnavailableReason::AccessDenied),
            ),
            (
                25_000,
                Field::Available(7.8),
                Field::Available(30 * 1_048_576),
            ),
        ];
        for (ts, cpu, pws) in ticks {
            store.record_snapshot(
                &[make_rec(
                    100,
                    1_000,
                    cpu,
                    pws,
                    Field::Available(50 * 1_048_576),
                )],
                ts,
                &[],
            );
        }
        let labels_pws = render_and_labels(&ctx, 300.0, store.get("100:1000"), false, false);
        assert!(
            labels_pws.iter().any(|l| l.contains("CPU sparkline:")
                && l.contains("peak 7.8%")
                && l.contains("15 s")),
            "unexpected CPU labels: {labels_pws:?}"
        );
        assert!(
            labels_pws
                .iter()
                .any(|l| l.contains("Private WS sparkline:")
                    && l.contains("30.0 MB")
                    && l.contains("15 s")),
            "unexpected PWS labels: {labels_pws:?}"
        );

        // WS-only fallback explicitly labels "Working Set"
        let mut ws_store = MetricSeriesStore::new();
        for (ts, ws_mb) in [(1_000, 40), (6_000, 55)] {
            ws_store.record_snapshot(
                &[make_rec(
                    200,
                    2_000,
                    Field::Unavailable(UnavailableReason::AccessDenied),
                    Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem),
                    Field::Available(ws_mb * 1_048_576),
                )],
                ts,
                &[],
            );
        }
        let labels_ws = render_and_labels(&ctx, 364.0, ws_store.get("200:2000"), true, true);
        assert!(
            labels_ws
                .iter()
                .any(|l| l.contains("CPU sparkline: Unavailable")),
            "unexpected unavailable CPU labels: {labels_ws:?}"
        );
        assert!(
            labels_ws
                .iter()
                .any(|l| l.contains("Working Set sparkline:") && l.contains("55.0 MB")),
            "unexpected WS labels: {labels_ws:?}"
        );
    }
}
