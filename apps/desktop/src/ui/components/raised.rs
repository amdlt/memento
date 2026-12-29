use gpui::{Background, BoxShadow, Styled, linear_color_stop, linear_gradient, point, px, rgb};

use crate::ui::theme::Theme;

pub fn raised<E: Styled>(element: E, colors: Theme) -> E {
    element
        .bg(raised_fill(colors, false))
        .shadow(raised_shadow(colors))
}

pub fn raised_shadow(colors: Theme) -> Vec<BoxShadow> {
    let shadow = |y: f32, blur: f32, alpha: f32| BoxShadow {
        color: gpui::black().opacity(alpha),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    };
    if colors.background.l < 0.5 {
        vec![shadow(1., 4., 0.28), shadow(3., 10., 0.16)]
    } else {
        vec![shadow(1., 3., 0.05), shadow(3., 10., 0.04)]
    }
}

pub fn raised_fill(colors: Theme, hovered: bool) -> Background {
    let (top, bottom) = match (colors.background.l < 0.5, hovered) {
        (false, false) => (0xffffff, 0xf3f7f5),
        (false, true) => (0xffffff, 0xeaf1ee),
        (true, false) => (0x222b28, 0x1b2320),
        (true, true) => (0x28332f, 0x202926),
    };
    linear_gradient(
        180.,
        linear_color_stop(rgb(top), 0.),
        linear_color_stop(rgb(bottom), 1.),
    )
}
