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
            let pts = moon_crescent_points();
            c.polyline(&pts, true);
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

/// Closed crescent polygon matching `Icon.svelte`'s `M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z`.
///
/// Both circular arcs share exact intersection endpoints on the `r = 9.0` outer circle so the
/// contour closes seamlessly with no gap or kink.
fn moon_crescent_points() -> Vec<(f32, f32)> {
    const OUTER_CX: f32 = 12.0;
    const OUTER_CY: f32 = 12.0;
    const OUTER_R: f32 = 9.0;
    const INNER_R: f32 = 7.0;
    const START_DEG: f32 = 5.0;
    const END_DEG: f32 = 265.0;
    const OUTER_STEPS: usize = 24;
    const INNER_STEPS: usize = 16;

    let deg = |d: f32| d * (PI / 180.0);
    let p1 = (
        OUTER_CX + OUTER_R * deg(START_DEG).cos(),
        OUTER_CY + OUTER_R * deg(START_DEG).sin(),
    );
    let p2 = (
        OUTER_CX + OUTER_R * deg(END_DEG).cos(),
        OUTER_CY + OUTER_R * deg(END_DEG).sin(),
    );

    // Inner circle center along the outward normal of chord p1->p2 so |p1 - c| = |p2 - c| = INNER_R.
    let mid = ((p1.0 + p2.0) * 0.5, (p1.1 + p2.1) * 0.5);
    let chord = (p2.0 - p1.0, p2.1 - p1.1);
    let half_len = (chord.0 * chord.0 + chord.1 * chord.1).sqrt() * 0.5;
    let h = (INNER_R * INNER_R - half_len * half_len).max(0.0).sqrt();
    let inv_len = 1.0 / (half_len * 2.0);
    // Outward normal pointing toward top-right (+x, -y) so the inner arc curves inward toward (12, 12).
    let nx = -chord.1 * inv_len;
    let ny = chord.0 * inv_len;
    let inner_cx = mid.0 + nx * h;
    let inner_cy = mid.1 + ny * h;

    let mut inner_start = (p2.1 - inner_cy).atan2(p2.0 - inner_cx);
    let inner_end = (p1.1 - inner_cy).atan2(p1.0 - inner_cx);
    if inner_start < inner_end {
        inner_start += 2.0 * PI;
    }

    let mut pts = Vec::with_capacity(OUTER_STEPS + INNER_STEPS + 1);
    // Outer arc from p1 clockwise (Y-down) through bottom-left to p2.
    for i in 0..=OUTER_STEPS {
        let t = i as f32 / OUTER_STEPS as f32;
        let rad = deg(START_DEG + (END_DEG - START_DEG) * t);
        pts.push((
            OUTER_CX + OUTER_R * rad.cos(),
            OUTER_CY + OUTER_R * rad.sin(),
        ));
    }
    // Inner arc from p2 (already pushed) counter-clockwise back to just before p1 (closed by Shape::closed_line).
    for i in 1..INNER_STEPS {
        let t = i as f32 / INNER_STEPS as f32;
        let rad = inner_start + (inner_end - inner_start) * t;
        pts.push((
            inner_cx + INNER_R * rad.cos(),
            inner_cy + INNER_R * rad.sin(),
        ));
    }
    pts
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

    #[test]
    fn moon_icon_arcs_connect_closed_crescent() {
        let pts = moon_crescent_points();
        assert!(pts.len() >= 30);

        // Consecutive vertices (including closing edge last -> first) must step smoothly with no jump.
        let mut max_step = 0.0_f32;
        for i in 0..pts.len() {
            let a = pts[i];
            let b = pts[(i + 1) % pts.len()];
            assert!(
                (0.0..=24.0).contains(&a.0) && (0.0..=24.0).contains(&a.1),
                "moon point out of 24x24 viewBox: {a:?}"
            );
            let step = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
            max_step = max_step.max(step);
        }
        assert!(
            max_step < 2.2,
            "expected connected crescent contour with no gap, max edge length was {max_step}"
        );

        // Verify draw_icon emits a single closed path shape (not two disconnected open arcs).
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(24.0));
            draw_icon(ui.painter(), rect, IconName::Moon, Color32::WHITE);
        });
        out.textures_delta.clear();
        let paths: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                Shape::Path(p) => Some(p),
                _ => None,
            })
            .collect();
        assert_eq!(paths.len(), 1, "expected a single continuous crescent path");
        assert!(paths[0].closed, "moon crescent path must be closed");
    }
}
