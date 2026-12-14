use egui::{Button, Response, Role, Shape, Stroke, Ui, WidgetInfo, pos2, vec2};

pub(super) const BUTTON_WIDTH: f32 = 30.0;

#[derive(Clone, Copy)]
pub(super) enum Icon {
    Back,
    Forward,
    Reload,
    Add,
    Subtract,
    Close,
    Bookmark,
    Menu,
}

pub(super) fn button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    selected: bool,
) -> Response {
    let response = ui.add_enabled(
        enabled,
        Button::new("")
            .min_size(vec2(BUTTON_WIDTH, 28.0))
            .frame_when_inactive(selected)
            .selected(selected),
    );
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let center = response.rect.center();
    let color = ui.style().interact(&response).fg_stroke.color;
    let color = if enabled {
        color
    } else {
        color.gamma_multiply(0.48)
    };
    let stroke = Stroke::new(1.45, color);
    let painter = ui.painter();
    let point = |x, y| pos2(center.x + x, center.y + y);
    let line = |points: &[(f32, f32)]| {
        painter.add(Shape::line(
            points.iter().map(|&(x, y)| point(x, y)).collect(),
            stroke,
        ));
    };

    match icon {
        Icon::Back | Icon::Forward => {
            let direction = if matches!(icon, Icon::Back) {
                -1.0
            } else {
                1.0
            };
            line(&[(-6.0, 0.0), (6.0, 0.0)]);
            line(&[(direction, -5.0), (6.0 * direction, 0.0), (direction, 5.0)]);
        }
        Icon::Reload => {
            let arc = (0..=14)
                .map(|step| {
                    let angle = 0.1 + step as f32 * 5.5 / 14.0;
                    point(5.5 * angle.cos(), 5.5 * angle.sin())
                })
                .collect();
            painter.add(Shape::line(arc, stroke));
            line(&[(5.0, -6.5), (5.0, -2.0), (0.5, -2.0)]);
        }
        Icon::Add => {
            line(&[(-5.0, 0.0), (5.0, 0.0)]);
            line(&[(0.0, -5.0), (0.0, 5.0)]);
        }
        Icon::Subtract => line(&[(-5.0, 0.0), (5.0, 0.0)]),
        Icon::Close => {
            line(&[(-4.0, -4.0), (4.0, 4.0)]);
            line(&[(4.0, -4.0), (-4.0, 4.0)]);
        }
        Icon::Bookmark => line(&[
            (-4.5, 6.0),
            (-4.5, -6.0),
            (4.5, -6.0),
            (4.5, 6.0),
            (0.0, 3.0),
            (-4.5, 6.0),
        ]),
        Icon::Menu => {
            for x in [-4.0, 0.0, 4.0] {
                painter.circle_filled(point(x, 0.0), 1.15, color);
            }
        }
    }
    response.on_hover_text(label)
}
