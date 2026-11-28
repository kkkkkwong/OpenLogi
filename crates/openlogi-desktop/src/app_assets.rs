//! The settings app's GPUI [`AssetSource`].
//!
//! Composes the ring glyphs every frontend shares ([`openlogi_ui::action_icons`])
//! with the two sources only this app draws from: its embedded logo, and
//! gpui-component's bundled lucide set behind `IconName`. The overlay links
//! neither, which is why they live here and not in the shared crate.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};
use openlogi_ui::action_icons::ActionIcons;

/// Asset path [`AppAssets`] resolves to the embedded app logo.
pub const LOGO: &str = "openlogi.png";

/// Asset path [`AppAssets`] resolves to the embedded 5-button generic mouse render.
///
/// Authored on a 600×800 transparent 3:4 canvas matching
/// `MOUSE_MODEL_SIZE` (`420×560`), used when a mouse without a Logitech depot
/// render has standard Back + Forward side buttons.
pub const GENERIC_MOUSE: &str = "generic-mouse.png";

/// Asset path [`AppAssets`] resolves to the smooth 3-button generic mouse base
/// shell (no side buttons). Pixel-aligned (`600×800`, 3:4) with
/// [`GENERIC_MOUSE`] so mice without Back/Forward render cleanly without fake
/// side buttons.
pub const GENERIC_MOUSE_BASE: &str = "generic-mouse-base.png";

/// The 512×512 export of the app icon, embedded into the binary.
///
/// Not the 1024×1024 master: GPUI draws an image by sampling its
/// full-resolution texture bilinearly, without mipmaps, so a source many times
/// larger than the drawn size aliases rather than looking sharper. The largest
/// draw is the 96 pt About logo, 288 px at 3×; 512 px covers that and keeps
/// 0.5 MB out of the binary.
const LOGO_BYTES: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../design/icon/openlogi-512.png"
));

const GENERIC_MOUSE_BYTES: &[u8] = include_bytes!("assets/generic-mouse.png");
const GENERIC_MOUSE_BASE_BYTES: &[u8] = include_bytes!("assets/generic-mouse-base.png");

/// GPUI asset source: the app logo, the generic mouse renders, the shared ring
/// glyphs, then gpui-component's bundled icons for everything else.
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == LOGO {
            return Ok(Some(Cow::Borrowed(LOGO_BYTES)));
        }
        if path == GENERIC_MOUSE {
            return Ok(Some(Cow::Borrowed(GENERIC_MOUSE_BYTES)));
        }
        if path == GENERIC_MOUSE_BASE {
            return Ok(Some(Cow::Borrowed(GENERIC_MOUSE_BASE_BYTES)));
        }
        if let Some(bytes) = ActionIcons.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::Assets.list(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logo_ring_and_kit_assets_remain_available() {
        for path in [LOGO, GENERIC_MOUSE, GENERIC_MOUSE_BASE] {
            let bytes = AppAssets.load(path).unwrap().unwrap();
            assert!(
                bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
                "missing PNG content for {path}"
            );
        }

        for path in [
            openlogi_ui::action_icons::RING_CANCEL_ICON,
            "icons/check.svg",
            "icons/chevron-down.svg",
            crate::features::audio::AUDIO_ICON,
        ] {
            let bytes = AppAssets.load(path).unwrap().unwrap();
            assert!(
                std::str::from_utf8(&bytes).unwrap().contains("<svg"),
                "missing SVG content for {path}"
            );
        }
    }
}
