use smithay::{
    backend::renderer::{
        element::{
            solid::{SolidColorBuffer, SolidColorRenderElement},
            Kind,
        },
        Color32F,
    },
    utils::{Logical, Point, Scale},
};

use crate::layout::Rect;

/// Parses `#RRGGBB` or `#RRGGBBAA` (with or without leading `#`) into a premultiplied `Color32F`.
pub fn parse_hex_color(input: &str) -> Option<Color32F> {
    let hex = input.trim().trim_start_matches('#');
    match hex.len() {
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()? as f32 / 255.0;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()? as f32 / 255.0;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()? as f32 / 255.0;
            Some(Color32F::new(r, g, b, 1.0))
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()? as f32 / 255.0;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()? as f32 / 255.0;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()? as f32 / 255.0;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()? as f32 / 255.0;
            Some(Color32F::new(r * a, g * a, b * a, a))
        }
        _ => None,
    }
}

/// Persistent 4-edge solid border buffers for a window.
///
/// Reusing `SolidColorBuffer` preserves element IDs and commit counters so
/// `OutputDamageTracker` only redraws borders when geometry or focus color changes.
#[derive(Debug)]
pub struct WindowBorder {
    outer: Rect,
    width: i32,
    top: SolidColorBuffer,
    bottom: SolidColorBuffer,
    left: SolidColorBuffer,
    right: SolidColorBuffer,
}

impl WindowBorder {
    pub fn new(color: Color32F) -> Self {
        Self {
            outer: Rect::new(0, 0, 0, 0),
            width: 0,
            top: SolidColorBuffer::new((0, 0), color),
            bottom: SolidColorBuffer::new((0, 0), color),
            left: SolidColorBuffer::new((0, 0), color),
            right: SolidColorBuffer::new((0, 0), color),
        }
    }

    pub fn update(&mut self, outer: Rect, border_width: i32, color: Color32F) {
        let b = border_width.max(0);
        self.outer = outer;
        self.width = b;

        if b == 0 || outer.w <= 0 || outer.h <= 0 {
            self.top.update((0, 0), color);
            self.bottom.update((0, 0), color);
            self.left.update((0, 0), color);
            self.right.update((0, 0), color);
            return;
        }

        let inner_h = (outer.h - 2 * b).max(0);
        self.top.update((outer.w, b), color);
        self.bottom.update((outer.w, b), color);
        self.left.update((b, inner_h), color);
        self.right.update((b, inner_h), color);
    }

    pub fn set_color(&mut self, color: Color32F) {
        self.top.set_color(color);
        self.bottom.set_color(color);
        self.left.set_color(color);
        self.right.set_color(color);
    }

    pub fn render_elements(
        &self,
        output_origin: Point<i32, Logical>,
        scale: Scale<f64>,
        out: &mut Vec<SolidColorRenderElement>,
    ) {
        let b = self.width;
        if b <= 0 || self.outer.w <= 0 || self.outer.h <= 0 {
            return;
        }

        let to_phys = |x: i32, y: i32| {
            Point::<i32, Logical>::from((x - output_origin.x, y - output_origin.y))
                .to_physical_precise_round(scale)
        };

        let top_loc = to_phys(self.outer.x, self.outer.y);
        let bottom_loc = to_phys(self.outer.x, self.outer.bottom() - b);
        let left_loc = to_phys(self.outer.x, self.outer.y + b);
        let right_loc = to_phys(self.outer.right() - b, self.outer.y + b);

        out.push(SolidColorRenderElement::from_buffer(
            &self.top,
            top_loc,
            scale,
            1.0,
            Kind::Unspecified,
        ));
        out.push(SolidColorRenderElement::from_buffer(
            &self.bottom,
            bottom_loc,
            scale,
            1.0,
            Kind::Unspecified,
        ));
        if self.outer.h > 2 * b {
            out.push(SolidColorRenderElement::from_buffer(
                &self.left,
                left_loc,
                scale,
                1.0,
                Kind::Unspecified,
            ));
            out.push(SolidColorRenderElement::from_buffer(
                &self.right,
                right_loc,
                scale,
                1.0,
                Kind::Unspecified,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rgb_and_rgba_hex() {
        let opaque = parse_hex_color("#aaadad").unwrap();
        assert!((opaque.a() - 1.0).abs() < 1e-5);
        assert!((opaque.r() - (0xaa as f32 / 255.0)).abs() < 1e-5);

        let alpha = parse_hex_color("#595959aa").unwrap();
        let a = 0xaa as f32 / 255.0;
        let c = 0x59 as f32 / 255.0;
        assert!((alpha.a() - a).abs() < 1e-5);
        assert!((alpha.r() - (c * a)).abs() < 1e-5);

        assert!(parse_hex_color("invalid").is_none());
    }
}
