//! Mouse hotspot geometry. Bounds are authored in model-local pixels (the
//! SVG canvas is 420×560 — see [`MOUSE_MODEL_SIZE`]) and
//! stored as plain `f32` tuples so this module stays purely data and doesn't
//! drag in `gpui` types.

use openlogi_core::binding::ButtonId;

/// One visual target in the mouse diagram.
///
/// Most targets correspond to one physical button. Thumb-wheel rotation is a
/// single visual target backed by two directional bindings, so it has its own
/// identity rather than pretending to be either direction or the wheel click.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, derive_more::From)]
pub(crate) enum MouseControlId {
    Button(ButtonId),
    ThumbwheelRotation,
}

impl MouseControlId {
    /// Return the physical button when this target represents one.
    #[must_use]
    pub(crate) const fn button(self) -> Option<ButtonId> {
        match self {
            Self::Button(button) => Some(button),
            Self::ThumbwheelRotation => None,
        }
    }

    /// Collapse either live thumb-wheel direction into the one diagram target.
    #[must_use]
    pub(crate) const fn from_active_button(button: ButtonId) -> Self {
        match button {
            ButtonId::ThumbwheelScrollUp | ButtonId::ThumbwheelScrollDown => {
                Self::ThumbwheelRotation
            }
            _ => Self::Button(button),
        }
    }

    #[must_use]
    pub(crate) fn translation_key(self) -> &'static str {
        match self {
            Self::Button(button) => button.translation_key(),
            Self::ThumbwheelRotation => "pointer.thumb_wheel",
        }
    }
}

/// The size of the mouse model canvas. Hotspot coords are relative to this.
pub const MOUSE_MODEL_SIZE: (f32, f32) = (420., 560.);

/// Hotspot rectangle in mouse-model-local coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hotspot {
    pub(crate) id: MouseControlId,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Hotspot {
    /// Returns the center point — convenient for leader lines.
    #[inline]
    #[must_use]
    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }
}

/// Where the generic mouse artwork places a G-series button it has no hotspot
/// for, when the mouse has no Logitech depot render: the wheel tilts beside the
/// wheel, G7/G8 by the left click, G9 behind the wheel and G6 on the side.
pub(super) fn gaming_fallback_hotspot(button: ButtonId) -> Option<Hotspot> {
    let (x, y, w, h) = match button {
        ButtonId::WheelTiltLeft => (194., 94., 36., 48.),
        ButtonId::WheelTiltRight => (250., 94., 36., 48.),
        ButtonId::G6 => (124., 364., 56., 56.),
        ButtonId::G7 => (150., 68., 48., 48.),
        ButtonId::G8 => (142., 122., 48., 48.),
        ButtonId::G9 => (232., 168., 48., 40.),
        _ => return None,
    };
    Some(Hotspot {
        id: button.into(),
        x,
        y,
        w,
        h,
    })
}

/// Fallback hotspot layout for the no-asset path, aligned to the embedded
/// generic mouse render (`600×800`, 3:4 aspect matching [`MOUSE_MODEL_SIZE`]).
/// Primary L/R click are intentionally absent — Logi doesn't expose them
/// as remappable and we follow the same rule everywhere.
#[must_use]
pub fn default_hotspots(thumbwheel: bool) -> Vec<Hotspot> {
    let mut hotspots = vec![
        Hotspot {
            id: ButtonId::MiddleClick.into(),
            x: 210.,
            y: 90.,
            w: 56.,
            h: 56.,
        },
        Hotspot {
            id: ButtonId::Back.into(),
            x: 120.,
            y: 278.,
            w: 56.,
            h: 56.,
        },
        Hotspot {
            id: ButtonId::Forward.into(),
            x: 103.,
            y: 204.,
            w: 56.,
            h: 56.,
        },
        Hotspot {
            id: ButtonId::DpiToggle.into(),
            x: 228.,
            y: 160.,
            w: 56.,
            h: 56.,
        },
        Hotspot {
            id: ButtonId::GestureButton.into(),
            x: 124.,
            y: 364.,
            w: 56.,
            h: 56.,
        },
    ];
    if thumbwheel {
        hotspots.push(Hotspot {
            id: MouseControlId::ThumbwheelRotation,
            x: 100.,
            y: 146.,
            w: 56.,
            h: 56.,
        });
    }
    hotspots
}

/// Hotspot rect for one standard remappable button on a generic HID mouse
/// (`MiddleClick`, `Back`, `Forward`, and extra buttons `6..=16`), authored on
/// the `420×560` generic mouse canvas so every button count from 3 to 16 stays
/// balanced across both sides without overlapping cards or crossing leaders.
#[must_use]
pub fn generic_mouse_hotspot(button: ButtonId) -> Option<Hotspot> {
    let (x, y) = match button {
        ButtonId::MiddleClick => (210., 90.), // center (238, 118)
        ButtonId::Forward => (103., 204.),    // center (131, 232)
        ButtonId::Back => (120., 278.),       // center (148, 306)
        ButtonId::Extra(extra) => match extra.number() {
            6 => (228., 164.),  // center (256, 192) — behind scroll wheel
            7 => (124., 364.),  // center (152, 392) — lower thumb rest
            8 => (100., 138.),  // center (128, 166) — upper left flank
            9 => (288., 236.),  // center (316, 264) — upper right flank
            10 => (292., 314.), // center (320, 342) — mid right flank
            11 => (148., 44.),  // center (176, 72) — left-click outer edge
            12 => (266., 68.),  // center (294, 96) — right-click outer edge
            13 => (280., 396.), // center (308, 424) — lower right flank
            14 => (148., 432.), // center (176, 460) — rear left contour
            15 => (258., 464.), // center (286, 492) — rear right contour
            16 => (210., 256.), // center (238, 284) — center palm seam
            _ => return None,
        },
        _ => return None,
    };
    Some(Hotspot {
        id: button.into(),
        x,
        y,
        w: 56.,
        h: 56.,
    })
}

/// Build the fallback hotspots for a generic third-party HID mouse whose
/// probed/bound buttons are `buttons`.
#[must_use]
pub fn generic_mouse_hotspots(buttons: &[ButtonId]) -> Vec<Hotspot> {
    buttons
        .iter()
        .copied()
        .filter_map(generic_mouse_hotspot)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_thumbwheel_directions_share_one_control() {
        assert_eq!(
            MouseControlId::from_active_button(ButtonId::ThumbwheelScrollUp),
            MouseControlId::ThumbwheelRotation
        );
        assert_eq!(
            MouseControlId::from_active_button(ButtonId::ThumbwheelScrollDown),
            MouseControlId::ThumbwheelRotation
        );
    }

    #[test]
    fn fallback_thumbwheel_is_capability_gated() {
        assert!(
            !default_hotspots(false)
                .iter()
                .any(|hotspot| { hotspot.id == MouseControlId::ThumbwheelRotation })
        );
        assert_eq!(
            default_hotspots(true)
                .iter()
                .filter(|hotspot| hotspot.id == MouseControlId::ThumbwheelRotation)
                .count(),
            1
        );
    }

    #[test]
    fn default_hotspots_expose_the_gesture_button() {
        let hotspots = default_hotspots(false);
        assert!(
            hotspots
                .iter()
                .any(|h| { h.id == MouseControlId::Button(ButtonId::GestureButton) }),
            "the gesture button must be a mappable hotspot in the synthetic model"
        );
    }

    #[test]
    fn default_hotspots_omit_primary_clicks() {
        let hotspots = default_hotspots(false);
        assert!(
            !hotspots.iter().any(|h| {
                matches!(
                    h.id,
                    MouseControlId::Button(ButtonId::LeftClick | ButtonId::RightClick)
                )
            }),
            "primary clicks are not remappable and must stay out of the model"
        );
    }

    #[test]
    fn default_hotspots_place_forward_above_back() {
        let hotspots = default_hotspots(false);
        let center_y = |button: ButtonId| {
            hotspots
                .iter()
                .find(|h| h.id == MouseControlId::Button(button))
                .expect("navigation hotspot present")
                .center()
                .1
        };
        assert!(
            center_y(ButtonId::Forward) < center_y(ButtonId::Back),
            "Forward is the front/upper side button and Back is the rear/lower side button"
        );
    }
}
