use egui::gui_zoom::kb_shortcuts::{ZOOM_IN, ZOOM_IN_SECONDARY, ZOOM_OUT, ZOOM_RESET};
use egui::{Button, InputState, Ui, vec2};

use super::{Icon, Text, icons};

const LEVELS: [u16; 12] = [50, 67, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PageZoom {
    In,
    Out,
    Reset,
}

impl PageZoom {
    pub(crate) fn percent(scale: f32) -> u16 {
        (scale * 100.0).round() as u16
    }

    pub(crate) fn target(self, percent: u16) -> u16 {
        match self {
            Self::In => LEVELS
                .into_iter()
                .find(|level| *level > percent)
                .unwrap_or(percent),
            Self::Out => LEVELS
                .into_iter()
                .rev()
                .find(|level| *level < percent)
                .unwrap_or(percent),
            Self::Reset => 100,
        }
    }
}

pub(super) fn shortcut(input: &mut InputState) -> Option<PageZoom> {
    if input.consume_shortcut(&ZOOM_RESET) {
        Some(PageZoom::Reset)
    } else if input.consume_shortcut(&ZOOM_IN) || input.consume_shortcut(&ZOOM_IN_SECONDARY) {
        Some(PageZoom::In)
    } else if input.consume_shortcut(&ZOOM_OUT) {
        Some(PageZoom::Out)
    } else {
        None
    }
}

pub(super) fn menu(ui: &mut Ui, percent: u16, text: &Text) -> Option<PageZoom> {
    ui.label(text.page_zoom);
    ui.horizontal(|ui| {
        let out = format!(
            "{} ({})",
            text.zoom_out,
            ui.ctx().format_shortcut(&ZOOM_OUT)
        );
        let reset = format!(
            "{} ({})",
            text.zoom_reset,
            ui.ctx().format_shortcut(&ZOOM_RESET)
        );
        let increase = format!("{} ({})", text.zoom_in, ui.ctx().format_shortcut(&ZOOM_IN));
        let out = icons::button(
            ui,
            Icon::Subtract,
            &out,
            PageZoom::Out.target(percent) != percent,
            false,
        );
        let reset = ui
            .add(Button::new(format!("{percent}%")).min_size(vec2(52.0, 28.0)))
            .on_hover_text(reset);
        let increase = icons::button(
            ui,
            Icon::Add,
            &increase,
            PageZoom::In.target(percent) != percent,
            false,
        );
        if out.clicked() {
            Some(PageZoom::Out)
        } else if reset.clicked() {
            Some(PageZoom::Reset)
        } else if increase.clicked() {
            Some(PageZoom::In)
        } else {
            None
        }
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_bounded_zoom_steps_and_resets_to_default() {
        assert_eq!(PageZoom::In.target(100), 110);
        assert_eq!(PageZoom::In.target(111), 125);
        assert_eq!(PageZoom::Out.target(111), 110);
        assert_eq!(PageZoom::In.target(300), 300);
        assert_eq!(PageZoom::Out.target(50), 50);
        assert_eq!(PageZoom::Reset.target(175), 100);
    }
}
