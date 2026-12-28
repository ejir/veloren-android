use super::super::{super::FontId, IcedRenderer, Primitive};
use iced::{Color, HorizontalAlignment, Rectangle, Size, VerticalAlignment, mouse, text};

impl text::Renderer for IcedRenderer {
    type Font = FontId;

    // TODO: expose as setting
    fn default_size(&self) -> u16 { 20 }

    fn measure(&self, content: &str, size: u16, font: Self::Font, _bounds: Size) -> (f32, f32) {
        // Measure with font advance widths rather than ink bounding boxes so the
        // widget's layout size matches how `position_glyphs` positions glyphs.
        self.measure_advance(content, size, font)
    }

    fn draw(
        &mut self,
        defaults: &Self::Defaults,
        bounds: Rectangle,
        content: &str,
        size: u16,
        font: Self::Font,
        color: Option<Color>,
        horizontal_alignment: HorizontalAlignment,
        vertical_alignment: VerticalAlignment,
    ) -> Self::Output {
        let glyphs = self.position_glyphs(
            bounds,
            horizontal_alignment,
            vertical_alignment,
            content,
            size,
            font,
        );

        (
            Primitive::Text {
                glyphs,
                bounds,
                linear_color: color.unwrap_or(defaults.text_color).into_linear().into(),
            },
            mouse::Interaction::default(),
        )
    }
}
