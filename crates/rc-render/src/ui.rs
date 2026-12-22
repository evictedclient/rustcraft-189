//! Immediate-mode 2D draw list for menus, HUD, chat and debug text.
//!
//! Coordinates are in virtual screen pixels with the origin at the top-left.
//! Colours passed to the builder are sRGB in 0..=1; vertices are stored linear
//! so they blend correctly on an sRGB swapchain.

use bytemuck::{Pod, Zeroable};

/// sRGB colour with alpha, 0..=1.
pub type Rgba = [f32; 4];

pub const WHITE: Rgba = [1.0, 1.0, 1.0, 1.0];
pub const BLACK: Rgba = [0.0, 0.0, 0.0, 1.0];

/// One UI vertex in virtual pixels.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct UiVertex {
    pub position: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

impl UiVertex {
    pub const ATTRS: [wgpu::VertexAttribute; 3] =
        wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4];

    pub fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRS,
        }
    }
}

/// Convert an sRGB component to linear light.
#[inline]
pub fn srgb_to_linear_component(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Convert sRGB RGBA to linear RGBA, keeping alpha unchanged.
#[inline]
pub fn linear_color(rgba: Rgba) -> Rgba {
    [
        srgb_to_linear_component(rgba[0]),
        srgb_to_linear_component(rgba[1]),
        srgb_to_linear_component(rgba[2]),
        rgba[3].clamp(0.0, 1.0),
    ]
}

/// Bitmap-font layout and character advances.
#[derive(Clone, Debug, PartialEq)]
pub struct FontMetrics {
    /// UV rectangle of the 128x128 `ascii.png` sheet inside the renderer atlas.
    pub region_uv: [f32; 4],
    /// False when no font sheet was loaded; text drawing then emits nothing.
    pub available: bool,
    /// Glyph cell size in font pixels (always 8 for the vanilla ascii sheet).
    pub cell_size: f32,
    /// Cells per row in the sheet (16 for a 128x128 sheet of 8x8 cells).
    pub columns: u32,
    /// Advance width in font pixels for ASCII 32..=126.
    advance: [u8; 95],
}

impl Default for FontMetrics {
    fn default() -> Self {
        let mut advance = [6u8; 95];
        for (i, slot) in advance.iter_mut().enumerate() {
            *slot = default_advance((i as u8 + 32) as char);
        }
        Self {
            region_uv: [0.0, 0.0, 0.0, 0.0],
            available: false,
            cell_size: 8.0,
            columns: 16,
            advance,
        }
    }
}

impl FontMetrics {
    /// Metrics for a 128x128 vanilla font sheet placed at `region_uv`
    /// (`[u_min, v_min, u_max, v_max]`) in the texture atlas.
    pub fn for_region(region_uv: [f32; 4]) -> Self {
        let mut advance = [6u8; 95];
        for (i, slot) in advance.iter_mut().enumerate() {
            *slot = default_advance((i as u8 + 32) as char);
        }
        Self {
            region_uv,
            available: true,
            cell_size: 8.0,
            columns: 16,
            advance,
        }
    }

    /// Override one character's advance (useful for custom resource-pack fonts).
    pub fn set_advance(&mut self, ch: char, pixels: u8) {
        let code = ch as u32;
        if (32..=126).contains(&code) {
            self.advance[(code - 32) as usize] = pixels.max(1);
        }
    }

    /// Horizontal advance in virtual pixels for one character.
    pub fn advance_px(&self, ch: char, scale: f32) -> f32 {
        let code = ch as u32;
        if ch == '\t' {
            return 4.0 * 6.0 * scale;
        }
        if (32..=126).contains(&code) {
            self.advance[(code - 32) as usize] as f32 * scale
        } else {
            6.0 * scale
        }
    }

    /// Width of the longest line, in virtual pixels.
    pub fn text_width(&self, text: &str, scale: f32) -> f32 {
        let mut widest: f32 = 0.0;
        let mut line: f32 = 0.0;
        for ch in text.chars() {
            if ch == '\n' {
                widest = widest.max(line);
                line = 0.0;
            } else {
                line += self.advance_px(ch, scale);
            }
        }
        widest.max(line)
    }

    /// Line height in virtual pixels.
    pub fn line_height(&self, scale: f32) -> f32 {
        9.0 * scale
    }

    /// UV rectangle of one glyph cell (8x8 font pixels) in the atlas.
    pub fn glyph_uv(&self, ch: char) -> [f32; 4] {
        let code = ch as u32;
        let code = if (32..=126).contains(&code) {
            code
        } else {
            b'?' as u32
        };
        let index = code - 32;
        let cols = self.columns.max(1);
        let col = index % cols;
        let row = index / cols;
        let total_rows = 256 / cols;
        let [u0, v0, u1, v1] = self.region_uv;
        let du = (u1 - u0) / cols as f32;
        let dv = (v1 - v0) / total_rows.max(1) as f32;
        [
            u0 + du * col as f32,
            v0 + dv * row as f32,
            u0 + du * (col + 1) as f32,
            v0 + dv * (row + 1) as f32,
        ]
    }
}

fn default_advance(ch: char) -> u8 {
    match ch {
        ' ' => 4,
        '!' | '\'' | ',' | '.' | ':' | ';' | 'i' | '|' => 2,
        '`' | 'l' => 3,
        '"' | '(' | ')' | '*' | 'I' | '[' | ']' | 't' => 4,
        'f' | 'k' | '<' | '>' | '{' | '}' => 5,
        '\\' | '/' => 6,
        _ => 6,
    }
}

/// CPU-side draw list consumed by the renderer's UI pass.
#[derive(Clone, Debug)]
pub struct UiDrawList {
    virtual_size: [f32; 2],
    font: FontMetrics,
    white_uv: [f32; 4],
    vertices: Vec<UiVertex>,
    indices: Vec<u32>,
}

impl UiDrawList {
    /// New draw list with no loaded font (text calls become no-ops). Use
    /// [`UiDrawList::with_font`] or `Renderer::make_ui` in the real client.
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            virtual_size: [width.max(1.0), height.max(1.0)],
            font: FontMetrics::default(),
            white_uv: [0.0, 0.0, 1.0, 1.0],
            vertices: Vec::new(),
            indices: Vec::new(),
        }
    }

    /// New draw list using the renderer atlas font metrics and white-pixel UV.
    pub fn with_font(width: f32, height: f32, font: FontMetrics, white_uv: [f32; 4]) -> Self {
        Self {
            virtual_size: [width.max(1.0), height.max(1.0)],
            font,
            white_uv,
            vertices: Vec::new(),
            indices: Vec::new(),
        }
    }

    pub fn virtual_size(&self) -> [f32; 2] {
        self.virtual_size
    }

    pub fn font(&self) -> &FontMetrics {
        &self.font
    }

    pub fn white_uv(&self) -> [f32; 4] {
        self.white_uv
    }

    pub fn vertices(&self) -> &[UiVertex] {
        &self.vertices
    }

    pub fn indices(&self) -> &[u32] {
        &self.indices
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    pub fn quad_count(&self) -> usize {
        self.indices.len() / 6
    }

    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
    }

    /// Reserve room for a typical HUD/menu frame.
    pub fn reserve(&mut self, quads: usize) {
        self.vertices.reserve(quads * 4);
        self.indices.reserve(quads * 6);
    }

    /// Low-level quad push. Colours are expected in linear space.
    #[allow(clippy::too_many_arguments)]
    fn push_quad_linear(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        uv: [f32; 4],
        top_left: Rgba,
        top_right: Rgba,
        bottom_right: Rgba,
        bottom_left: Rgba,
    ) {
        let base = self.vertices.len() as u32;
        let [u0, v0, u1, v1] = uv;
        let (x1, y1) = (x + w, y + h);
        self.vertices.extend_from_slice(&[
            UiVertex {
                position: [x, y],
                uv: [u0, v0],
                color: top_left,
            },
            UiVertex {
                position: [x1, y],
                uv: [u1, v0],
                color: top_right,
            },
            UiVertex {
                position: [x1, y1],
                uv: [u1, v1],
                color: bottom_right,
            },
            UiVertex {
                position: [x, y1],
                uv: [u0, v1],
                color: bottom_left,
            },
        ]);
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Solid rectangle in sRGB colour.
    pub fn push_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgba) {
        let c = linear_color(color);
        self.push_quad_linear(x, y, w, h, self.white_uv, c, c, c, c);
    }

    /// Outlined rectangle (single-pixel border at scale 1).
    pub fn push_outline(&mut self, x: f32, y: f32, w: f32, h: f32, thickness: f32, color: Rgba) {
        let t = thickness.max(1.0);
        self.push_rect(x, y, w, t, color);
        self.push_rect(x, y + h - t, w, t, color);
        self.push_rect(x, y + t, t, h - 2.0 * t, color);
        self.push_rect(x + w - t, y + t, t, h - 2.0 * t, color);
    }

    /// Vertical gradient rectangle; top and bottom are sRGB colours.
    pub fn push_gradient(&mut self, x: f32, y: f32, w: f32, h: f32, top: Rgba, bottom: Rgba) {
        let t = linear_color(top);
        let b = linear_color(bottom);
        self.push_quad_linear(x, y, w, h, self.white_uv, t, t, b, b);
    }

    /// Textured rectangle using an atlas UV rectangle `[u0, v0, u1, v1]`,
    /// multiplied by an sRGB tint.
    pub fn push_texture(&mut self, x: f32, y: f32, w: f32, h: f32, uv: [f32; 4], tint: Rgba) {
        let c = linear_color(tint);
        self.push_quad_linear(x, y, w, h, uv, c, c, c, c);
    }

    /// Inventory item icon with optional stack count.
    ///
    /// `uv` comes from `Renderer::atlas_uv` for the item's texture name. When
    /// it is `None`, a neutral slot square is drawn instead (used while the
    /// item registry has no icon for that id).
    pub fn push_item(
        &mut self,
        x: f32,
        y: f32,
        size: f32,
        uv: Option<[f32; 4]>,
        count: Option<u8>,
    ) {
        match uv {
            Some(uv) => self.push_texture(x, y, size, size, uv, WHITE),
            None => {
                self.push_rect(x, y, size, size, [0.22, 0.22, 0.24, 1.0]);
                self.push_outline(x, y, size, size, 1.0, [0.08, 0.08, 0.1, 1.0]);
            }
        }
        if let Some(count) = count.filter(|c| *c > 1) {
            let label = count.to_string();
            let scale = if size >= 24.0 { 1.5 } else { 1.0 };
            let w = self.text_width(&label, scale);
            let tx = x + size - w - 1.0;
            let ty = y + size - self.font.line_height(scale) - 1.0;
            self.push_text(tx, ty, &label, WHITE, scale, true);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_text_pass(
        &mut self,
        x: f32,
        y: f32,
        text: &str,
        linear_color: Rgba,
        raw_color: Rgba,
        scale: f32,
        shadow_pass: bool,
    ) {
        if !self.font.available {
            return;
        }
        let shadow_offset = scale;
        let shadow_color = [0.0, 0.0, 0.0, raw_color[3] * 0.65];
        let mut line_y = y;
        for line in text.split('\n') {
            let mut cursor = x;
            for ch in line.chars() {
                if ch != '\r' {
                    if ch != ' ' {
                        let uv = self.font.glyph_uv(ch);
                        let glyph = self.font.cell_size * scale;
                        if shadow_pass {
                            self.push_quad_linear(
                                cursor + shadow_offset,
                                line_y + shadow_offset,
                                glyph,
                                glyph,
                                uv,
                                shadow_color,
                                shadow_color,
                                shadow_color,
                                shadow_color,
                            );
                        } else {
                            self.push_quad_linear(
                                cursor,
                                line_y,
                                glyph,
                                glyph,
                                uv,
                                linear_color,
                                linear_color,
                                linear_color,
                                linear_color,
                            );
                        }
                    }
                    cursor += self.font.advance_px(ch, scale);
                }
            }
            line_y += self.font.line_height(scale);
        }
    }

    /// Draw pixel-font text. `color` is sRGB; `shadow` draws the vanilla
    /// one-pixel offset drop shadow.
    pub fn push_text(&mut self, x: f32, y: f32, text: &str, color: Rgba, scale: f32, shadow: bool) {
        if !self.font.available || text.is_empty() {
            return;
        }
        let linear = linear_color(color);
        if shadow {
            self.push_text_pass(x, y, text, linear, color, scale, true);
        }
        self.push_text_pass(x, y, text, linear, color, scale, false);
    }

    /// Draw text horizontally centred on `cx`.
    pub fn push_text_centered(
        &mut self,
        cx: f32,
        y: f32,
        text: &str,
        color: Rgba,
        scale: f32,
        shadow: bool,
    ) {
        let mut line_y = y;
        for line in text.split('\n') {
            let w = self.font.text_width(line, scale);
            self.push_text(cx - w * 0.5, line_y, line, color, scale, shadow);
            line_y += self.font.line_height(scale);
        }
    }

    /// Width in virtual pixels of the longest line.
    pub fn text_width(&self, text: &str, scale: f32) -> f32 {
        self.font.text_width(text, scale)
    }

    /// Vanilla-style tooltip box with a black-purple background, violet border
    /// and shadowed white text. Returns the drawn box size.
    pub fn push_tooltip(&mut self, x: f32, y: f32, lines: &[impl AsRef<str>]) -> [f32; 2] {
        let scale = 1.0;
        let line_h = self.font.line_height(scale);
        let text_w = lines
            .iter()
            .map(|l| self.font.text_width(l.as_ref(), scale))
            .fold(0.0f32, f32::max);
        let pad = 4.0;
        let w = text_w + pad * 2.0 + 2.0;
        let h = (lines.len().max(1) as f32) * line_h + pad * 2.0 - scale;
        // Outer violet border, then dark interior.
        self.push_rect(x, y, w, h, [0.31, 0.0, 1.0, 1.0]);
        self.push_rect(x + 1.0, y + 1.0, w - 2.0, h - 2.0, [0.06, 0.0, 0.06, 0.94]);
        // Inner subtle highlight matching the vanilla glass look.
        self.push_gradient(
            x + 2.0,
            y + 2.0,
            w - 4.0,
            (h - 4.0).max(1.0),
            [0.16, 0.04, 0.2, 0.45],
            [0.04, 0.0, 0.06, 0.2],
        );
        let mut ty = y + pad;
        for line in lines {
            self.push_text(x + pad + 1.0, ty, line.as_ref(), WHITE, scale, true);
            ty += line_h;
        }
        [w, h]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_list() -> UiDrawList {
        UiDrawList::with_font(
            640.0,
            360.0,
            FontMetrics::for_region([0.0, 0.0, 0.25, 0.25]),
            [0.01, 0.01, 0.02, 0.02],
        )
    }

    #[test]
    fn rect_emits_four_vertices_and_two_triangles() {
        let mut ui = UiDrawList::new(320.0, 240.0);
        ui.push_rect(10.0, 20.0, 100.0, 50.0, [0.5, 0.5, 0.5, 1.0]);
        assert_eq!(ui.vertex_count(), 4);
        assert_eq!(ui.indices(), &[0, 1, 2, 0, 2, 3]);
        assert_eq!(ui.quad_count(), 1);
        assert_eq!(ui.vertices()[0].position, [10.0, 20.0]);
        assert_eq!(ui.vertices()[2].position, [110.0, 70.0]);
        assert!((ui.vertices()[0].color[0] - 0.21404114).abs() < 1e-5);
        assert_eq!(ui.vertices()[0].uv, [0.0, 0.0, 1.0, 1.0][..2]);
    }

    #[test]
    fn gradient_uses_linear_top_and_bottom_colors() {
        let mut ui = UiDrawList::new(100.0, 100.0);
        ui.push_gradient(
            0.0,
            0.0,
            10.0,
            10.0,
            [1.0, 1.0, 1.0, 1.0],
            [0.0, 0.0, 0.0, 1.0],
        );
        assert_eq!(ui.vertices()[0].color, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(ui.vertices()[2].color, [0.0, 0.0, 0.0, 1.0]);
        assert!((ui.vertices()[0].uv[0] - 0.0).abs() < 1e-6);
    }

    #[test]
    fn text_width_respects_scale_and_newlines() {
        let font = FontMetrics::default();
        // "ab" = 12px at scale 1.
        assert_eq!(font.text_width("ab", 1.0), 12.0);
        assert_eq!(font.text_width("ab", 2.0), 24.0);
        assert_eq!(font.text_width("i i", 1.0), 2.0 + 4.0 + 2.0);
        // 'f' is 5px wide, the other letters are 6px.
        assert_eq!(font.text_width("ab\nabcdef", 1.0), 35.0);
        assert_eq!(font.text_width("", 2.0), 0.0);
        assert_eq!(font.line_height(2.0), 18.0);
    }

    #[test]
    fn glyph_uv_stays_inside_font_region_and_maps_cells() {
        let font = FontMetrics::for_region([0.1, 0.2, 0.5, 0.4]);
        let du = 0.4 / 16.0;
        let dv = 0.2 / 16.0;
        // Space is index 0 (row 0, column 0); '!' is index 1.
        let space = font.glyph_uv(' ');
        assert!((space[0] - 0.1).abs() < 1e-6);
        assert!((space[1] - 0.2).abs() < 1e-6);
        let uv = font.glyph_uv('!');
        assert!((uv[0] - (0.1 + du)).abs() < 1e-5);
        assert!((uv[1] - 0.2).abs() < 1e-6);
        // 'A' is code 65, index 33 => column 1, row 2 on a 16-column sheet.
        let uv_a = font.glyph_uv('A');
        assert!((uv_a[0] - (0.1 + du)).abs() < 1e-5);
        assert!((uv_a[1] - (0.2 + dv * 2.0)).abs() < 1e-5);
        assert!(uv_a[2] <= 0.5 + 1e-6 && uv_a[3] <= 0.4 + 1e-6);
        // Out-of-range characters fall back to '?'.
        assert_eq!(font.glyph_uv('\u{2603}'), font.glyph_uv('?'));
    }

    #[test]
    fn text_emits_shadow_and_main_quads() {
        let mut ui = test_list();
        ui.push_text(5.0, 6.0, "A", WHITE, 1.0, true);
        // Two glyphs (shadow + main), each 2 triangles.
        assert_eq!(ui.quad_count(), 2);
        assert_eq!(ui.vertex_count(), 8);
        assert_eq!(ui.vertices()[0].position, [6.0, 7.0]);
        assert_eq!(ui.vertices()[4].position, [5.0, 6.0]);
        ui.clear();
        ui.push_text(5.0, 6.0, "AB", WHITE, 1.0, false);
        assert_eq!(ui.quad_count(), 2);
        assert_eq!(ui.vertices()[1].position, [5.0 + 8.0, 6.0]);
        assert_eq!(ui.vertices()[4].position, [11.0, 6.0]);
    }

    #[test]
    fn text_centering_and_missing_font() {
        let mut ui = test_list();
        ui.push_text_centered(100.0, 10.0, "ab", WHITE, 2.0, false);
        // Width 24 at scale 2 => left edge at 88.
        assert_eq!(ui.vertices()[0].position, [88.0, 10.0]);

        let mut no_font = UiDrawList::new(100.0, 100.0);
        no_font.push_text(1.0, 2.0, "hello", WHITE, 1.0, true);
        assert!(no_font.is_empty());
        // h,e,o are 6px; both l's are 3px.
        assert_eq!(no_font.text_width("hello", 1.0), 24.0);
    }

    #[test]
    fn tooltip_measures_text_and_draws_border_and_lines() {
        let mut ui = test_list();
        let size = ui.push_tooltip(10.0, 20.0, &["Stone", "Mine with pickaxe"]);
        let expected_w = ui.text_width("Mine with pickaxe", 1.0) + 8.0 + 2.0;
        assert!((size[0] - expected_w).abs() < 1e-4);
        assert!(size[1] >= 2.0 * 9.0);
        // 4 rects for box (border, fill, gradient) = 3, plus 2 text lines * 2 glyph passes.
        // We only need to check a sensible lower bound and that the first quad is the border.
        assert!(ui.quad_count() >= 4);
        assert_eq!(ui.vertices()[0].position, [10.0, 20.0]);
        // Violet border sRGB 0.31 -> linear ~0.078.
        assert!((ui.vertices()[0].color[0] - 0.078).abs() < 0.01);
    }

    #[test]
    fn item_draws_icon_and_stack_count() {
        let mut ui = test_list();
        ui.push_item(0.0, 0.0, 16.0, Some([0.1, 0.1, 0.2, 0.2]), Some(12));
        assert_eq!(ui.quad_count(), 1 + 4); // icon + two shadow glyphs + two main glyphs
        assert_eq!(ui.vertices()[0].uv, [0.1, 0.1]);
        ui.clear();
        ui.push_item(0.0, 0.0, 16.0, None, Some(1));
        // Placeholder square + outline, no count text for 1.
        assert_eq!(ui.quad_count(), 5);
    }
}
