//! Keyboard reach for buttons, links and the like: tab stops with a ring
//! that shows only while the keyboard is moving focus.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{point, px, BoxShadow, StatefulInteractiveElement, Styled};

use crate::theme::Theme;

static KEYBOARD: AtomicBool = AtomicBool::new(false);

/// Whether focus last moved by Tab rather than a click.
pub fn keyboard_focus() -> bool {
    KEYBOARD.load(Ordering::Relaxed)
}

pub(crate) fn set_keyboard_focus(on: bool) -> bool {
    KEYBOARD.swap(on, Ordering::Relaxed) != on
}

pub trait Control: StatefulInteractiveElement + Styled + Sized {
    /// Tab reaches it, and enter or space presses it.
    fn control(self) -> Self {
        let el = self.tab_index(0);
        if keyboard_focus() {
            el.focus(|s| {
                s.border_color(Theme::text()).shadow(vec![BoxShadow {
                    color: Theme::accent().opacity(0.35),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(1.),
                    spread_radius: px(2.),
                }])
            })
        } else {
            el
        }
    }
}

impl<E: StatefulInteractiveElement + Styled + Sized> Control for E {}
