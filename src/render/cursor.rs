//! Server-side XCursor theme loader & cache with a built-in 24x24 arrow fallback.
//!
//! Caches `MemoryRenderBuffer` instances per `(CursorIcon, scale)` so stable buffer IDs
//! let `OutputDamageTracker` and `DrmCompositor` reuse uploaded textures and hardware
//! cursor planes without re-uploading pixels on every frame.

use std::{collections::HashMap, fs};

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::element::memory::MemoryRenderBuffer,
    },
    input::pointer::CursorIcon,
    utils::{Logical, Point, Size, Transform},
};
use tracing::debug;
use xcursor::{parser::parse_xcursor, CursorTheme};

pub struct LoadedCursor {
    pub buffer: MemoryRenderBuffer,
    pub hotspot: Point<i32, Logical>,
    #[allow(dead_code)]
    pub size: Size<i32, Logical>,
}

const MAX_CACHED_CURSORS: usize = 8;

pub struct CursorManager {
    theme_name: String,
    base_size: u32,
    theme: CursorTheme,
    fallback_themes: Option<Vec<CursorTheme>>,
    cache: HashMap<(CursorIcon, i32), LoadedCursor>,
    fallback_arrow: Option<LoadedCursor>,
}

impl CursorManager {
    pub fn new(theme_name: Option<&str>, base_size: u32) -> Self {
        let resolved_name = theme_name
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .or_else(|| std::env::var("XCURSOR_THEME").ok().filter(|s| !s.is_empty()))
            .unwrap_or_else(|| "default".to_string());

        let base_size = base_size.clamp(12, 128);
        let theme = CursorTheme::load(&resolved_name);

        debug!(theme = %resolved_name, size = base_size, "initialized CursorManager");

        Self {
            theme_name: resolved_name,
            base_size,
            theme,
            fallback_themes: None,
            cache: HashMap::new(),
            fallback_arrow: None,
        }
    }

    pub fn from_config_env(env: &std::collections::BTreeMap<String, String>) -> Self {
        let theme = env.get("XCURSOR_THEME").map(String::as_str);
        let size = env
            .get("XCURSOR_SIZE")
            .and_then(|s| s.parse::<u32>().ok())
            .or_else(|| {
                std::env::var("XCURSOR_SIZE")
                    .ok()
                    .and_then(|s| s.parse::<u32>().ok())
            })
            .unwrap_or(24);
        Self::new(theme, size)
    }

    pub fn get_cursor(&mut self, icon: CursorIcon, scale: i32) -> &LoadedCursor {
        let scale = scale.max(1);
        let key = (icon, scale);

        if !self.cache.contains_key(&key) {
            let loaded = self.load_icon_from_themes(icon, scale).or_else(|| {
                (icon != CursorIcon::Default)
                    .then(|| self.load_icon_from_themes(CursorIcon::Default, scale))
                    .flatten()
            });

            if let Some(cursor) = loaded {
                if self.cache.len() >= MAX_CACHED_CURSORS {
                    self.cache.clear();
                }
                self.cache.insert(key, cursor);
            } else {
                return self
                    .fallback_arrow
                    .get_or_insert_with(build_fallback_arrow_cursor);
            }
        }

        if self.cache.contains_key(&key) {
            &self.cache[&key]
        } else {
            self.fallback_arrow
                .get_or_insert_with(build_fallback_arrow_cursor)
        }
    }

    fn load_icon_from_themes(&mut self, icon: CursorIcon, scale: i32) -> Option<LoadedCursor> {
        if let Some(loaded) = self.load_icon_from_theme(&self.theme, icon, scale) {
            return Some(loaded);
        }

        if self.fallback_themes.is_none() {
            let mut list = Vec::new();
            if self.theme_name == "default" {
                for candidate in ["breeze_cursors", "Adwaita"] {
                    list.push(CursorTheme::load(candidate));
                }
            }
            self.fallback_themes = Some(list);
        }

        let fallbacks = self.fallback_themes.as_ref()?;
        for theme in fallbacks {
            if let Some(loaded) = self.load_icon_from_theme(theme, icon, scale) {
                return Some(loaded);
            }
        }
        None
    }

    fn load_icon_from_theme(
        &self,
        theme: &CursorTheme,
        icon: CursorIcon,
        scale: i32,
    ) -> Option<LoadedCursor> {
        let target_px = self.base_size.saturating_mul(scale as u32);

        for name in std::iter::once(icon.name()).chain(icon.alt_names().iter().copied()) {
            let Some(path) = theme.load_icon(name) else {
                continue;
            };
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            let Some(images) = parse_xcursor(&bytes) else {
                continue;
            };
            if let Some(img) = select_best_image(&images, target_px) {
                let w = img.width as i32;
                let h = img.height as i32;
                if w <= 0 || h <= 0 || img.pixels_rgba.len() != (w as usize * h as usize * 4) {
                    continue;
                }
                // XCursor stores premultiplied little-endian ARGB32 (byte order B, G, R, A),
                // which corresponds to DRM Fourcc::Argb8888.
                let buffer = MemoryRenderBuffer::from_slice(
                    &img.pixels_rgba,
                    Fourcc::Argb8888,
                    (w, h),
                    scale,
                    Transform::Normal,
                    None,
                );
                let hotspot = Point::from((
                    (img.xhot as i32) / scale,
                    (img.yhot as i32) / scale,
                ));
                let size = Size::from((w / scale, h / scale));
                debug!(
                    theme = %self.theme_name,
                    icon = name,
                    w,
                    h,
                    scale,
                    "loaded xcursor icon"
                );
                return Some(LoadedCursor {
                    buffer,
                    hotspot,
                    size,
                });
            }
        }

        None
    }
}

fn select_best_image(
    images: &[xcursor::parser::Image],
    target_px: u32,
) -> Option<&xcursor::parser::Image> {
    images
        .iter()
        .min_by_key(|img| img.size.abs_diff(target_px))
}

/// Generates a crisp 24x24 white-fill, black-outline arrow pointer in premultiplied
/// little-endian ARGB8888 (BGRA byte order), used whenever no XCursor theme is installed.
pub fn fallback_arrow_pixels() -> (i32, i32, Point<i32, Logical>, Vec<u8>) {
    const W: usize = 24;
    const H: usize = 24;
    // '.' = transparent, '#' = black outline, 'W' = white fill
    const PATTERN: [&str; H] = [
        "#.......................",
        "##......................",
        "#W#.....................",
        "#WW#....................",
        "#WWW#...................",
        "#WWWW#..................",
        "#WWWWW#.................",
        "#WWWWWW#................",
        "#WWWWWWW#...............",
        "#WWWWWWWW#..............",
        "#WWWWWWWWW#.............",
        "#WWWWWWWWWW#............",
        "#WWWWWWWWWWW#...........",
        "#WWWWWWWWWWWW#..........",
        "#WWWWWW#######..........",
        "#WWW#WW#................",
        "#WW#.#WW#...............",
        "#W#..#WW#...............",
        "##....#WW#..............",
        "#.....#WW#..............",
        ".......#WW#.............",
        ".......#WW#.............",
        "........##..............",
        "........................",
    ];

    let mut pixels = Vec::with_capacity(W * H * 4);
    for row in PATTERN {
        for ch in row.bytes() {
            match ch {
                b'#' => pixels.extend_from_slice(&[0x00, 0x00, 0x00, 0xff]), // opaque black
                b'W' => pixels.extend_from_slice(&[0xff, 0xff, 0xff, 0xff]), // opaque white
                _ => pixels.extend_from_slice(&[0x00, 0x00, 0x00, 0x00]),    // transparent
            }
        }
    }

    (W as i32, H as i32, Point::from((0, 0)), pixels)
}

fn build_fallback_arrow_cursor() -> LoadedCursor {
    let (w, h, hotspot, pixels) = fallback_arrow_pixels();
    let buffer = MemoryRenderBuffer::from_slice(
        &pixels,
        Fourcc::Argb8888,
        (w, h),
        1,
        Transform::Normal,
        None,
    );
    LoadedCursor {
        buffer,
        hotspot,
        size: Size::from((w, h)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_arrow_is_non_empty_valid_argb() {
        let (w, h, hotspot, pixels) = fallback_arrow_pixels();
        assert_eq!((w, h), (24, 24));
        assert_eq!(hotspot, Point::from((0, 0)));
        assert_eq!(pixels.len(), (w * h * 4) as usize);

        let non_transparent = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 0)
            .count();
        assert!(non_transparent > 50, "arrow bitmap must contain visible pixels");
    }

    #[test]
    fn cursor_manager_loads_default_and_caches() {
        let mut mgr = CursorManager::new(None, 24);
        let default_size = mgr.get_cursor(CursorIcon::Default, 1).size;
        assert!(default_size.w > 0 && default_size.h > 0);

        let text_size = mgr.get_cursor(CursorIcon::Text, 1).size;
        assert!(text_size.w > 0 && text_size.h > 0);

        // Second lookup hits cache with identical dimensions.
        let cached_size = mgr.get_cursor(CursorIcon::Default, 1).size;
        assert_eq!(default_size, cached_size);
    }

    #[test]
    fn cursor_manager_handles_unknown_theme_gracefully() {
        let mut mgr = CursorManager::new(Some("__nonexistent_ezwm_theme__"), 24);
        let cursor = mgr.get_cursor(CursorIcon::Default, 1);
        assert_eq!(cursor.size, Size::from((24, 24)));
        assert_eq!(cursor.hotspot, Point::from((0, 0)));
    }
}
