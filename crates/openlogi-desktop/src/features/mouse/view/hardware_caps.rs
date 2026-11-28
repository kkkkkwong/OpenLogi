//! Composable fallback mouse rendering: picks the matching base shell
//! (smooth 3-button shell vs 5-button shell with baked side buttons) and paints
//! sculpted, perspective-aligned hardware button caps ONLY for extra controls
//! that the connected mouse actually exposes.

use std::f32::consts::PI;

use gpui::{
    AnyElement, IntoElement as _, ParentElement as _, PathBuilder, Pixels, Point, Styled as _,
    Window, canvas, div, hsla, img, point, px, rgb,
};
use openlogi_core::binding::ButtonId;

use crate::app_assets::{GENERIC_MOUSE, GENERIC_MOUSE_BASE};
use crate::features::mouse::hotspots::{Hotspot, MOUSE_MODEL_SIZE, MouseControlId};
use crate::ui::theme::ACCENT_BLUE;

/// Visual geometry of one dynamically painted hardware button cap, in
/// `420×560` [`MOUSE_MODEL_SIZE`] units.
#[derive(Clone, Copy, Debug, PartialEq)]
enum CapStyle {
    /// Sleek beveled anodized capsule pill aligned to the mouse's 3/4 perspective.
    Capsule {
        half_w: f32,
        half_h: f32,
        angle_deg: f32,
    },
    /// Brushed-metallic horizontal thumb-scroll cylinder with knurling ridges.
    ThumbWheel {
        half_w: f32,
        half_h: f32,
        angle_deg: f32,
    },
    /// Subtle directional tilt chevron beside the main scroll wheel.
    WheelTilt { left: bool },
}

/// Whether the mouse exposes BOTH Back and Forward, so the 5-button studio
/// render with baked glossy side buttons matches its hardware.
pub(super) fn has_baked_side_buttons(hotspots: &[Hotspot]) -> bool {
    let has_back = hotspots
        .iter()
        .any(|h| h.id == MouseControlId::Button(ButtonId::Back));
    let has_forward = hotspots
        .iter()
        .any(|h| h.id == MouseControlId::Button(ButtonId::Forward));
    has_back && has_forward
}

/// Select the pixel-aligned base PNG for `hotspots`: the smooth 3-button shell
/// when the mouse lacks the Back/Forward side pair, or the 5-button studio
/// render when both side buttons exist.
pub(super) fn base_mouse_asset(hotspots: &[Hotspot]) -> &'static str {
    if has_baked_side_buttons(hotspots) {
        GENERIC_MOUSE
    } else {
        GENERIC_MOUSE_BASE
    }
}

/// Return the sculpted hardware cap geometry to paint over the base PNG for
/// `control`, or `None` when the base PNG already renders that control
/// natively (scroll wheel, or Back/Forward on the 5-button shell).
fn cap_style(control: MouseControlId, baked_side_pair: bool) -> Option<CapStyle> {
    match control {
        // Baked onto `GENERIC_MOUSE`; paint individually only on a 4-button mouse
        // using `GENERIC_MOUSE_BASE`.
        MouseControlId::Button(ButtonId::Forward) if !baked_side_pair => Some(CapStyle::Capsule {
            half_w: 5.5,
            half_h: 22.,
            angle_deg: -16.,
        }),
        MouseControlId::Button(ButtonId::Back) if !baked_side_pair => Some(CapStyle::Capsule {
            half_w: 5.5,
            half_h: 22.,
            angle_deg: -10.,
        }),
        MouseControlId::ThumbwheelRotation => Some(CapStyle::ThumbWheel {
            half_w: 6.5,
            half_h: 20.,
            angle_deg: -18.,
        }),
        MouseControlId::Button(ButtonId::WheelTiltLeft) => Some(CapStyle::WheelTilt { left: true }),
        MouseControlId::Button(ButtonId::WheelTiltRight) => {
            Some(CapStyle::WheelTilt { left: false })
        }
        // Top spine button behind scroll wheel (DPI / ModeShift / G9 / Button 6).
        MouseControlId::Button(ButtonId::DpiToggle | ButtonId::G9) => Some(CapStyle::Capsule {
            half_w: 6.5,
            half_h: 13.5,
            angle_deg: -14.,
        }),
        // Lower thumb-rest button (Gesture / G6).
        MouseControlId::Button(ButtonId::GestureButton | ButtonId::G6) => Some(CapStyle::Capsule {
            half_w: 6.,
            half_h: 18.,
            angle_deg: -6.,
        }),
        // Left-click edge triggers (G7 / G8).
        MouseControlId::Button(ButtonId::G7 | ButtonId::G8) => Some(CapStyle::Capsule {
            half_w: 5.,
            half_h: 14.,
            angle_deg: -16.,
        }),
        MouseControlId::Button(ButtonId::Extra(extra)) => Some(match extra.number() {
            6 => CapStyle::Capsule {
                half_w: 6.5,
                half_h: 13.5,
                angle_deg: -14.,
            },
            7 => CapStyle::Capsule {
                half_w: 6.,
                half_h: 18.,
                angle_deg: -6.,
            },
            8 => CapStyle::Capsule {
                half_w: 5.,
                half_h: 15.,
                angle_deg: -18.,
            },
            9 | 10 => CapStyle::Capsule {
                half_w: 5.,
                half_h: 17.,
                angle_deg: 6.,
            },
            11 => CapStyle::Capsule {
                half_w: 5.,
                half_h: 14.,
                angle_deg: -18.,
            },
            12 => CapStyle::Capsule {
                half_w: 5.,
                half_h: 14.,
                angle_deg: 12.,
            },
            13 => CapStyle::Capsule {
                half_w: 5.,
                half_h: 15.,
                angle_deg: 10.,
            },
            14 => CapStyle::Capsule {
                half_w: 5.5,
                half_h: 13.,
                angle_deg: -8.,
            },
            15 => CapStyle::Capsule {
                half_w: 5.5,
                half_h: 13.,
                angle_deg: 12.,
            },
            _ => CapStyle::Capsule {
                half_w: 6.5,
                half_h: 12.,
                angle_deg: -12.,
            },
        }),
        // Scroll wheel (always baked), Back/Forward when on `GENERIC_MOUSE`,
        // and non-mouse button variants need no extra cap overlay.
        MouseControlId::Button(_) => None,
    }
}

/// Render the composable generic mouse artwork: the appropriate base shell PNG
/// plus dynamic sculpted hardware button caps for every additional control in
/// `hotspots`.
pub(super) fn dynamic_mouse_art(
    hotspots: &[Hotspot],
    highlight: Option<MouseControlId>,
    mouse_w: f32,
    mouse_h: f32,
) -> AnyElement {
    let baked_side = has_baked_side_buttons(hotspots);
    let base_path = base_mouse_asset(hotspots);
    let scale = mouse_w / MOUSE_MODEL_SIZE.0;

    let caps: Vec<(Point<Pixels>, CapStyle, bool)> = hotspots
        .iter()
        .filter_map(|hs| {
            let style = cap_style(hs.id, baked_side)?;
            let (cx, cy) = hs.center();
            Some((point(px(cx), px(cy)), style, highlight == Some(hs.id)))
        })
        .collect();

    let mut container = div()
        .relative()
        .w(px(mouse_w))
        .h(px(mouse_h))
        .child(img(base_path).w(px(mouse_w)).h(px(mouse_h)));

    if !caps.is_empty() {
        let overlay = canvas(
            move |_bounds, _, _| caps,
            move |bounds, caps, window, _app| {
                for (center, style, highlighted) in caps {
                    let abs_center = bounds.origin + center;
                    match style {
                        CapStyle::Capsule {
                            half_w,
                            half_h,
                            angle_deg,
                        } => paint_capsule(
                            abs_center,
                            half_w * scale,
                            half_h * scale,
                            angle_deg.to_radians(),
                            highlighted,
                            scale,
                            window,
                        ),
                        CapStyle::ThumbWheel {
                            half_w,
                            half_h,
                            angle_deg,
                        } => paint_thumbwheel(
                            abs_center,
                            half_w * scale,
                            half_h * scale,
                            angle_deg.to_radians(),
                            highlighted,
                            scale,
                            window,
                        ),
                        CapStyle::WheelTilt { left } => {
                            paint_wheel_tilt(abs_center, left, highlighted, scale, window);
                        }
                    }
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full();
        container = container.child(overlay);
    }

    container.into_any_element()
}

fn rotate(dx: f32, dy: f32, angle: f32) -> (f32, f32) {
    let (sin, cos) = angle.sin_cos();
    (dx * cos - dy * sin, dx * sin + dy * cos)
}

fn capsule_points(
    center: Point<Pixels>,
    half_w: f32,
    half_h: f32,
    angle: f32,
) -> Vec<Point<Pixels>> {
    const ARC_STEPS: usize = 8;
    let r = half_w.min(half_h);
    let stem = (half_h - r).max(0.);
    let mut pts = Vec::with_capacity((ARC_STEPS + 1) * 2);

    // Top semicircle (angles PI -> 0 in screen coords where -y is up).
    for i in 0..=ARC_STEPS {
        #[expect(clippy::cast_precision_loss, reason = "ARC_STEPS is 8 — exact in f32")]
        let t = i as f32 / ARC_STEPS as f32;
        let theta = PI * (1.0 - t);
        let lx = r * theta.cos();
        let ly = -stem - r * theta.sin();
        let (rx, ry) = rotate(lx, ly, angle);
        pts.push(center + point(px(rx), px(ry)));
    }
    // Bottom semicircle (angles 0 -> PI downwards).
    for i in 0..=ARC_STEPS {
        #[expect(clippy::cast_precision_loss, reason = "ARC_STEPS is 8 — exact in f32")]
        let t = i as f32 / ARC_STEPS as f32;
        let theta = PI * t;
        let lx = r * theta.cos();
        let ly = stem + r * theta.sin();
        let (rx, ry) = rotate(lx, ly, angle);
        pts.push(center + point(px(rx), px(ry)));
    }
    pts
}

fn fill_polygon(pts: &[Point<Pixels>], color: gpui::Hsla, window: &mut Window) {
    let Some((&first, rest)) = pts.split_first() else {
        return;
    };
    let mut path = PathBuilder::fill();
    path.move_to(first);
    for &p in rest {
        path.line_to(p);
    }
    path.close();
    if let Ok(built) = path.build() {
        window.paint_path(built, color);
    }
}

fn stroke_polygon(pts: &[Point<Pixels>], width: f32, color: gpui::Hsla, window: &mut Window) {
    let Some((&first, rest)) = pts.split_first() else {
        return;
    };
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(first);
    for &p in rest {
        path.line_to(p);
    }
    path.line_to(first);
    if let Ok(built) = path.build() {
        window.paint_path(built, color);
    }
}

fn paint_capsule(
    center: Point<Pixels>,
    half_w: f32,
    half_h: f32,
    angle: f32,
    highlighted: bool,
    scale: f32,
    window: &mut Window,
) {
    // 1. Recessed dark bezel cavity so the cap sits flush in the matte graphite shell.
    let housing = capsule_points(center, half_w + 2.2 * scale, half_h + 2.2 * scale, angle);
    fill_polygon(&housing, hsla(0., 0., 0.04, 0.90), window);

    // 2. Sculpted dark-anodized glossy button cap.
    let cap = capsule_points(center, half_w, half_h, angle);
    let fill = if highlighted {
        hsla(0., 0., 0.22, 0.96)
    } else {
        hsla(0., 0., 0.14, 0.96)
    };
    fill_polygon(&cap, fill, window);

    // 3. Subtle offset specular highlight strip along the inner top-left face.
    let (hx, hy) = rotate(-0.8 * scale, -0.6 * scale, angle);
    let sheen = capsule_points(
        center + point(px(hx), px(hy)),
        (half_w - 1.4 * scale).max(1.),
        (half_h - 1.8 * scale).max(1.),
        angle,
    );
    fill_polygon(&sheen, hsla(0., 0., 0.32, 0.26), window);

    // 4. Rim bevel (subtle brushed highlight normally, accent blue on hover/select).
    let rim = if highlighted {
        gpui::Hsla::from(rgb(ACCENT_BLUE))
    } else {
        hsla(0., 0., 0.68, 0.36)
    };
    stroke_polygon(&cap, (1.2 * scale).max(1.), rim, window);
}

fn paint_thumbwheel(
    center: Point<Pixels>,
    half_w: f32,
    half_h: f32,
    angle: f32,
    highlighted: bool,
    scale: f32,
    window: &mut Window,
) {
    // Recessed wheel bay.
    let housing = capsule_points(center, half_w + 2.5 * scale, half_h + 2.5 * scale, angle);
    fill_polygon(&housing, hsla(0., 0., 0.04, 0.92), window);

    // Brushed metallic cylinder body.
    let body = capsule_points(center, half_w, half_h, angle);
    fill_polygon(&body, hsla(0., 0., 0.56, 0.92), window);

    // Dark knurled center band + machined ridges.
    let grip = capsule_points(
        center,
        (half_w * 0.68).max(1.5),
        (half_h - 2.5 * scale).max(2.),
        angle,
    );
    fill_polygon(&grip, hsla(0., 0., 0.14, 0.95), window);

    let ridge_count = 7;
    let span = (half_h - 4. * scale).max(2.);
    for i in 0..ridge_count {
        #[expect(
            clippy::cast_precision_loss,
            reason = "ridge_count is 7 — exact in f32"
        )]
        let frac = (i as f32 / (ridge_count - 1) as f32) * 2.0 - 1.0;
        let ly = frac * span;
        let (x1, y1) = rotate(-half_w * 0.55, ly, angle);
        let (x2, y2) = rotate(half_w * 0.55, ly, angle);
        let mut ridge = PathBuilder::stroke(px((1.0 * scale).max(0.8)));
        ridge.move_to(center + point(px(x1), px(y1)));
        ridge.line_to(center + point(px(x2), px(y2)));
        if let Ok(built) = ridge.build() {
            window.paint_path(built, hsla(0., 0., 0.45, 0.55));
        }
    }

    let rim = if highlighted {
        gpui::Hsla::from(rgb(ACCENT_BLUE))
    } else {
        hsla(0., 0., 0.82, 0.48)
    };
    stroke_polygon(&body, (1.2 * scale).max(1.), rim, window);
}

fn paint_wheel_tilt(
    center: Point<Pixels>,
    left: bool,
    highlighted: bool,
    scale: f32,
    window: &mut Window,
) {
    let dir = if left { -1.0 } else { 1.0 };
    let tip = center + point(px(dir * 5.0 * scale), px(0.));
    let upper = center + point(px(-dir * 3.0 * scale), px(-6.0 * scale));
    let lower = center + point(px(-dir * 3.0 * scale), px(6.0 * scale));
    let mut chevron = PathBuilder::stroke(px((2.0 * scale).max(1.5)));
    chevron.move_to(upper);
    chevron.line_to(tip);
    chevron.line_to(lower);
    let color = if highlighted {
        gpui::Hsla::from(rgb(ACCENT_BLUE))
    } else {
        hsla(0., 0., 0.82, 0.65)
    };
    if let Ok(built) = chevron.build() {
        window.paint_path(built, color);
    }
}

#[cfg(test)]
mod tests {
    use openlogi_core::binding::{ExtraButton, generic_mouse_buttons};

    use super::*;
    use crate::features::mouse::hotspots::{default_hotspots, generic_mouse_hotspots};

    #[test]
    fn three_and_four_button_mice_use_smooth_base_shell() {
        let three = generic_mouse_hotspots(&generic_mouse_buttons(Some(3)));
        assert_eq!(base_mouse_asset(&three), GENERIC_MOUSE_BASE);
        assert!(
            three.iter().all(|h| cap_style(h.id, false).is_none()),
            "a 3-button mouse paints zero extra caps over the smooth base shell"
        );

        let four = generic_mouse_hotspots(&generic_mouse_buttons(Some(4)));
        assert_eq!(base_mouse_asset(&four), GENERIC_MOUSE_BASE);
        assert!(
            cap_style(MouseControlId::Button(ButtonId::Back), false).is_some(),
            "a 4-button mouse paints only its Back button over the smooth base shell"
        );
    }

    #[test]
    fn five_button_mouse_uses_baked_shell_with_zero_extra_caps() {
        let five = generic_mouse_hotspots(&generic_mouse_buttons(Some(5)));
        assert_eq!(base_mouse_asset(&five), GENERIC_MOUSE);
        assert!(
            five.iter().all(|h| cap_style(h.id, true).is_none()),
            "a 5-button mouse needs no extra caps beyond the baked studio render"
        );
    }

    #[test]
    fn extra_buttons_and_logitech_controls_each_receive_a_sculpted_cap() {
        for n in ExtraButton::MIN..=ExtraButton::MAX {
            let id = MouseControlId::Button(ButtonId::Extra(ExtraButton::new(n).unwrap()));
            assert!(
                cap_style(id, true).is_some(),
                "Button {n} must paint a dynamic hardware cap"
            );
        }
        let fallback = default_hotspots(true);
        assert_eq!(base_mouse_asset(&fallback), GENERIC_MOUSE);
        assert!(cap_style(MouseControlId::ThumbwheelRotation, true).is_some());
        assert!(cap_style(MouseControlId::Button(ButtonId::DpiToggle), true).is_some());
        assert!(cap_style(MouseControlId::Button(ButtonId::GestureButton), true).is_some());
    }
}
