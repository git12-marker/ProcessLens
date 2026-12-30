//! Vector icon renderer mirroring all icon geometries from `ui/src/components/Icon.svelte`.

use std::f32::consts::PI;

use egui::epaint::PathStroke;
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, Vec2};

/// All vector icons mirrored from `ui/src/components/Icon.svelte`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconName {
    List,
    Map,
    Search,
    Close,
    ChevronRight,
    ChevronDown,
    ChevronLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Pause,
    Play,
    Refresh,
    Settings,
    Book,
    Keyboard,
    ShieldOff,
    Eye,
    EyeOff,
    Lock,
    Check,
    Help,
    Clock,
    Copy,
    Fit,
    Center,
    Plus,
    Minus,
    Info,
    Alert,
    Sidebar,
    Sun,
    Moon,
    Layers,
    Globe,
    Server,
    Cpu,
    Filter,
    Grip,
}

impl IconName {
    /// Exhaustive list of all supported icons.
    pub const ALL: &'static [IconName] = &[
        IconName::List,
        IconName::Map,
        IconName::Search,
        IconName::Close,
        IconName::ChevronRight,
        IconName::ChevronDown,
        IconName::ChevronLeft,
        IconName::ArrowRight,
        IconName::ArrowUp,
        IconName::ArrowDown,
        IconName::Pause,
        IconName::Play,
        IconName::Refresh,
        IconName::Settings,
        IconName::Book,
        IconName::Keyboard,
        IconName::ShieldOff,
        IconName::Eye,
        IconName::EyeOff,
        IconName::Lock,
        IconName::Check,
        IconName::Help,
        IconName::Clock,
        IconName::Copy,
        IconName::Fit,
        IconName::Center,
        IconName::Plus,
        IconName::Minus,
        IconName::Info,
        IconName::Alert,
        IconName::Sidebar,
        IconName::Sun,
        IconName::Moon,
        IconName::Layers,
        IconName::Globe,
        IconName::Server,
        IconName::Cpu,
        IconName::Filter,
        IconName::Grip,
    ];

    /// Canonical kebab-case identifier matching `Icon.svelte`.
    pub const fn as_str(self) -> &'static str {
        match self {
            IconName::List => "list",
            IconName::Map => "map",
            IconName::Search => "search",
            IconName::Close => "close",
            IconName::ChevronRight => "chevron-right",
            IconName::ChevronDown => "chevron-down",
            IconName::ChevronLeft => "chevron-left",
            IconName::ArrowRight => "arrow-right",
            IconName::ArrowUp => "arrow-up",
            IconName::ArrowDown => "arrow-down",
            IconName::Pause => "pause",
            IconName::Play => "play",
            IconName::Refresh => "refresh",
            IconName::Settings => "settings",
            IconName::Book => "book",
            IconName::Keyboard => "keyboard",
            IconName::ShieldOff => "shield-off",
            IconName::Eye => "eye",
            IconName::EyeOff => "eye-off",
            IconName::Lock => "lock",
            IconName::Check => "check",
            IconName::Help => "help",
            IconName::Clock => "clock",
            IconName::Copy => "copy",
            IconName::Fit => "fit",
            IconName::Center => "center",
            IconName::Plus => "plus",
            IconName::Minus => "minus",
            IconName::Info => "info",
            IconName::Alert => "alert",
            IconName::Sidebar => "sidebar",
            IconName::Sun => "sun",
            IconName::Moon => "moon",
            IconName::Layers => "layers",
            IconName::Globe => "globe",
            IconName::Server => "server",
            IconName::Cpu => "cpu",
            IconName::Filter => "filter",
            IconName::Grip => "grip",
        }
    }
}

struct Canvas<'a> {
    painter: &'a Painter,
    rect: Rect,
    scale: f32,
    stroke: Stroke,
    color: Color32,
}

impl<'a> Canvas<'a> {
    fn new(painter: &'a Painter, rect: Rect, color: Color32) -> Self {
        let scale = rect.width().min(rect.height()) / 24.0;
        let sw = (1.75 * scale).max(1.0);
        Self {
            painter,
            rect,
            scale,
            stroke: Stroke::new(sw, color),
            color,
        }
    }

    fn pt(&self, x: f32, y: f32) -> Pos2 {
        Pos2::new(
            self.rect.left() + (x / 24.0) * self.rect.width(),
            self.rect.top() + (y / 24.0) * self.rect.height(),
        )
    }

    fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32) {
        self.painter
            .line_segment([self.pt(x1, y1), self.pt(x2, y2)], self.stroke);
    }

    fn polyline(&self, pts: &[(f32, f32)], closed: bool) {
        let mapped: Vec<Pos2> = pts.iter().map(|&(x, y)| self.pt(x, y)).collect();
        if closed {
            self.painter.add(Shape::closed_line(mapped, self.stroke));
        } else {
            self.painter.add(Shape::line(
                mapped,
                PathStroke::new(self.stroke.width, self.color),
            ));
        }
    }

    fn circle(&self, cx: f32, cy: f32, r: f32) {
        self.painter
            .circle_stroke(self.pt(cx, cy), r * self.scale, self.stroke);
    }

    fn dot(&self, cx: f32, cy: f32, r: f32) {
        self.painter
            .circle_filled(self.pt(cx, cy), (r * self.scale).max(0.8), self.color);
    }

    fn rect_stroke(&self, x: f32, y: f32, w: f32, h: f32, rx: f32) {
        let r = Rect::from_min_size(
            self.pt(x, y),
            Vec2::new(
                (w / 24.0) * self.rect.width(),
                (h / 24.0) * self.rect.height(),
            ),
        );
        self.painter.rect_stroke(
            r,
            CornerRadius::same((rx * self.scale).round() as u8),
            self.stroke,
            egui::StrokeKind::Middle,
        );
    }

    fn arc(&self, cx: f32, cy: f32, r: f32, start_deg: f32, end_deg: f32, steps: usize) {
        let mut pts = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let rad = (start_deg + (end_deg - start_deg) * t) * (PI / 180.0);
            pts.push(self.pt(cx + r * rad.cos(), cy + r * rad.sin()));
        }
        self.painter.add(Shape::line(
            pts,
            PathStroke::new(self.stroke.width, self.color),
        ));
    }
}

/// Renders an icon into `rect` using vector strokes scaled from a `24x24` viewBox.
pub fn draw_icon(painter: &Painter, rect: Rect, icon: IconName, color: Color32) {
    let c = Canvas::new(painter, rect, color);
    match icon {
        IconName::List => {
            c.line(8.0, 6.0, 21.0, 6.0);
            c.line(8.0, 12.0, 21.0, 12.0);
            c.line(8.0, 18.0, 21.0, 18.0);
            c.dot(3.0, 6.0, 0.9);
            c.dot(3.0, 12.0, 0.9);
            c.dot(3.0, 18.0, 0.9);
        }
        IconName::Map => {
            c.rect_stroke(3.0, 9.5, 5.0, 5.0, 1.0);
            c.rect_stroke(16.0, 4.0, 5.0, 5.0, 1.0);
            c.rect_stroke(16.0, 15.0, 5.0, 5.0, 1.0);
            c.line(8.0, 12.0, 12.0, 12.0);
            c.line(12.0, 6.5, 12.0, 17.5);
            c.line(12.0, 6.5, 16.0, 6.5);
            c.line(12.0, 17.5, 16.0, 17.5);
        }
        IconName::Search => {
            c.circle(11.0, 11.0, 7.0);
            c.line(20.0, 20.0, 16.5, 16.5);
        }
        IconName::Close => {
            c.line(18.0, 6.0, 6.0, 18.0);
            c.line(6.0, 6.0, 18.0, 18.0);
        }
        IconName::ChevronRight => c.polyline(&[(9.0, 18.0), (15.0, 12.0), (9.0, 6.0)], false),
        IconName::ChevronDown => c.polyline(&[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)], false),
        IconName::ChevronLeft => c.polyline(&[(15.0, 18.0), (9.0, 12.0), (15.0, 6.0)], false),
        IconName::ArrowRight => {
            c.line(5.0, 12.0, 19.0, 12.0);
            c.polyline(&[(13.0, 6.0), (19.0, 12.0), (13.0, 18.0)], false);
        }
        IconName::ArrowUp => {
            c.line(12.0, 19.0, 12.0, 5.0);
            c.polyline(&[(6.0, 11.0), (12.0, 5.0), (18.0, 11.0)], false);
        }
        IconName::ArrowDown => {
            c.line(12.0, 5.0, 12.0, 19.0);
            c.polyline(&[(6.0, 13.0), (12.0, 19.0), (18.0, 13.0)], false);
        }
        IconName::Pause => {
            c.rect_stroke(6.0, 5.0, 4.0, 14.0, 1.0);
            c.rect_stroke(14.0, 5.0, 4.0, 14.0, 1.0);
        }
        IconName::Play => {
            c.polyline(&[(7.0, 5.0), (19.0, 12.0), (7.0, 19.0)], true);
        }
        IconName::Refresh => {
            c.arc(12.0, 12.0, 8.0, -10.0, -315.0, 20);
            c.polyline(&[(20.0, 4.0), (20.0, 11.0), (13.0, 11.0)], false);
        }
        IconName::Settings => {
            c.circle(12.0, 12.0, 3.0);
            c.circle(12.0, 12.0, 7.2);
            for i in 0..8 {
                let rad = (i as f32) * (PI / 4.0);
                c.line(
                    12.0 + 7.2 * rad.cos(),
                    12.0 + 7.2 * rad.sin(),
                    12.0 + 9.6 * rad.cos(),
                    12.0 + 9.6 * rad.sin(),
                );
            }
        }
        IconName::Book => {
            c.polyline(
                &[
                    (6.5, 2.0),
                    (20.0, 2.0),
                    (20.0, 22.0),
                    (6.5, 22.0),
                    (4.0, 19.5),
                    (4.0, 4.5),
                ],
                true,
            );
            c.polyline(&[(4.0, 19.5), (6.5, 17.0), (20.0, 17.0)], false);
        }
        IconName::Keyboard => {
            c.rect_stroke(2.0, 6.0, 20.0, 12.0, 2.0);
            c.dot(6.0, 10.0, 0.9);
            c.dot(10.0, 10.0, 0.9);
            c.dot(14.0, 10.0, 0.9);
            c.dot(18.0, 10.0, 0.9);
            c.line(7.0, 14.0, 17.0, 14.0);
        }
        IconName::ShieldOff => {
            c.polyline(
                &[
                    (19.7, 14.0),
                    (20.0, 12.0),
                    (20.0, 5.0),
                    (12.0, 2.0),
                    (8.8, 3.2),
                ],
                false,
            );
            c.polyline(
                &[
                    (4.7, 4.7),
                    (4.0, 5.0),
                    (4.0, 12.0),
                    (7.0, 18.0),
                    (12.0, 22.0),
                    (17.6, 18.0),
                ],
                false,
            );
            c.line(2.0, 2.0, 22.0, 22.0);
        }
        IconName::Eye => {
            c.polyline(
                &[
                    (2.0, 12.0),
                    (6.0, 6.8),
                    (12.0, 5.0),
                    (18.0, 6.8),
                    (22.0, 12.0),
                    (18.0, 17.2),
                    (12.0, 19.0),
                    (6.0, 17.2),
                ],
                true,
            );
            c.circle(12.0, 12.0, 3.0);
        }
        IconName::EyeOff => {
            c.polyline(
                &[
                    (9.9, 4.24),
                    (12.0, 4.0),
                    (17.5, 6.4),
                    (22.0, 12.0),
                    (19.8, 15.2),
                ],
                false,
            );
            c.polyline(
                &[
                    (6.6, 6.6),
                    (2.0, 12.0),
                    (6.5, 17.6),
                    (12.0, 20.0),
                    (17.4, 18.4),
                ],
                false,
            );
            c.arc(12.0, 12.0, 3.0, 45.0, 225.0, 8);
            c.line(2.0, 2.0, 22.0, 22.0);
        }
        IconName::Lock => {
            c.rect_stroke(4.0, 11.0, 16.0, 10.0, 2.0);
            c.line(8.0, 11.0, 8.0, 7.0);
            c.arc(12.0, 7.0, 4.0, 180.0, 360.0, 10);
            c.line(16.0, 7.0, 16.0, 11.0);
        }
        IconName::Check => c.polyline(&[(20.0, 6.0), (9.0, 17.0), (4.0, 12.0)], false),
        IconName::Help => {
            c.circle(12.0, 12.0, 9.0);
            c.arc(12.0, 9.5, 2.7, 195.0, 390.0, 10);
            c.line(13.8, 11.5, 12.0, 13.5);
            c.dot(12.0, 17.0, 0.9);
        }
        IconName::Clock => {
            c.circle(12.0, 12.0, 9.0);
            c.polyline(&[(12.0, 7.0), (12.0, 12.0), (15.0, 14.0)], false);
        }
        IconName::Copy => {
            c.rect_stroke(9.0, 9.0, 11.0, 11.0, 2.0);
            c.polyline(
                &[
                    (5.0, 15.0),
                    (3.0, 15.0),
                    (2.0, 14.0),
                    (2.0, 3.0),
                    (3.0, 2.0),
                    (14.0, 2.0),
                    (15.0, 3.0),
                    (15.0, 5.0),
                ],
                false,
            );
        }
        IconName::Fit => {
            c.polyline(&[(3.0, 8.0), (3.0, 3.0), (8.0, 3.0)], false);
            c.polyline(&[(16.0, 3.0), (21.0, 3.0), (21.0, 8.0)], false);
            c.polyline(&[(21.0, 16.0), (21.0, 21.0), (16.0, 21.0)], false);
            c.polyline(&[(8.0, 21.0), (3.0, 21.0), (3.0, 16.0)], false);
        }
        IconName::Center => {
            c.circle(12.0, 12.0, 3.0);
            c.line(12.0, 2.0, 12.0, 6.0);
            c.line(12.0, 18.0, 12.0, 22.0);
            c.line(2.0, 12.0, 6.0, 12.0);
            c.line(18.0, 12.0, 22.0, 12.0);
        }
        IconName::Plus => {
            c.line(12.0, 5.0, 12.0, 19.0);
            c.line(5.0, 12.0, 19.0, 12.0);
        }
        IconName::Minus => c.line(5.0, 12.0, 19.0, 12.0),
        IconName::Info => {
            c.circle(12.0, 12.0, 9.0);
            c.line(12.0, 16.0, 12.0, 12.0);
            c.dot(12.0, 8.0, 0.9);
        }
        IconName::Alert => {
            c.polyline(&[(12.0, 3.5), (21.5, 19.5), (2.5, 19.5)], true);
            c.line(12.0, 9.0, 12.0, 13.0);
            c.dot(12.0, 16.5, 0.9);
        }
        IconName::Sidebar => {
            c.rect_stroke(3.0, 4.0, 18.0, 16.0, 2.0);
            c.line(15.0, 4.0, 15.0, 20.0);
        }
        IconName::Sun => {
            c.circle(12.0, 12.0, 4.0);
            c.line(12.0, 2.0, 12.0, 4.0);
            c.line(12.0, 20.0, 12.0, 22.0);
            c.line(4.93, 4.93, 6.34, 6.34);
            c.line(17.66, 17.66, 19.07, 19.07);
            c.line(2.0, 12.0, 4.0, 12.0);
            c.line(20.0, 12.0, 22.0, 12.0);
            c.line(4.93, 19.07, 6.34, 17.66);
            c.line(17.66, 6.34, 19.07, 4.93);
        }
        IconName::Moon => {
            c.arc(12.0, 12.0, 8.5, 15.0, 255.0, 18);
            c.arc(15.5, 8.5, 6.5, 170.0, 85.0, 12);
        }
        IconName::Layers => {
            c.polyline(&[(12.0, 2.0), (2.0, 7.0), (12.0, 12.0), (22.0, 7.0)], true);
            c.polyline(&[(2.0, 12.0), (12.0, 17.0), (22.0, 12.0)], false);
            c.polyline(&[(2.0, 17.0), (12.0, 22.0), (22.0, 17.0)], false);
        }
        IconName::Globe => {
            c.circle(12.0, 12.0, 9.0);
            c.line(3.0, 12.0, 21.0, 12.0);
            c.polyline(&[(12.0, 3.0), (8.2, 8.5), (8.2, 15.5), (12.0, 21.0)], false);
            c.polyline(
                &[(12.0, 3.0), (15.8, 8.5), (15.8, 15.5), (12.0, 21.0)],
                false,
            );
        }
        IconName::Server => {
            c.rect_stroke(3.0, 4.0, 18.0, 6.0, 1.5);
            c.rect_stroke(3.0, 14.0, 18.0, 6.0, 1.5);
            c.dot(7.0, 7.0, 0.9);
            c.dot(7.0, 17.0, 0.9);
        }
        IconName::Cpu => {
            c.rect_stroke(6.0, 6.0, 12.0, 12.0, 2.0);
            c.rect_stroke(9.0, 9.0, 6.0, 6.0, 1.0);
            c.line(9.0, 2.0, 9.0, 6.0);
            c.line(15.0, 2.0, 15.0, 6.0);
            c.line(9.0, 18.0, 9.0, 22.0);
            c.line(15.0, 18.0, 15.0, 22.0);
            c.line(2.0, 9.0, 6.0, 9.0);
            c.line(2.0, 15.0, 6.0, 15.0);
            c.line(18.0, 9.0, 22.0, 9.0);
            c.line(18.0, 15.0, 22.0, 15.0);
        }
        IconName::Filter => {
            c.polyline(
                &[
                    (3.0, 4.0),
                    (21.0, 4.0),
                    (14.0, 12.5),
                    (14.0, 19.0),
                    (10.0, 21.0),
                    (10.0, 12.5),
                ],
                true,
            );
        }
        IconName::Grip => {
            c.dot(9.0, 6.0, 1.1);
            c.dot(9.0, 12.0, 1.1);
            c.dot(9.0, 18.0, 1.1);
            c.dot(15.0, 6.0, 1.1);
            c.dot(15.0, 12.0, 1.1);
            c.dot(15.0, 18.0, 1.1);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn all_38_icons_have_distinct_name_mapping() {
        assert!(IconName::ALL.len() >= 38);
        let mut names = HashSet::new();
        for &icon in IconName::ALL {
            assert!(
                names.insert(icon.as_str()),
                "duplicate icon name: {}",
                icon.as_str()
            );
        }
        assert_eq!(names.len(), IconName::ALL.len());
    }

    #[test]
    fn draw_icon_renders_all_variants_headlessly() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(16.0));
            let painter = ui.painter();
            for &icon in IconName::ALL {
                draw_icon(painter, rect, icon, Color32::WHITE);
            }
        });
        out.textures_delta.clear();
    }
}
