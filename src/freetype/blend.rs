// Часть проекта MoonPaint с открытым исходным кодом
// Лицензия EPL 2.0, подробнее в файле LICENSE. Copyright (c) 2026 MoonWalk

use crate::layout::cache::CachedGlyph;
use crate::layout::paragraph::PositionedGlyph;
use image::{Rgba, RgbaImage};

// Alpha compositing и blit глифа на канвас
// Все данные в CachedGlyph хранятся в premultiplied RGBA
// Compositing: src-over в premultiplied пространстве

// Копирует глиф из кэша на канвас по позиции из PositionedGlyph
// Pen position:
// pen_x = glyph.x
// pen_y = glyph.baseline_y()
// Позиция битмапа на канвасе:
// dst_x = pen_x + bearing_x
// dst_y = pen_y - bearing_y, FreeType даёт bearing_y вверх от baseline
pub fn blit(
    image: &mut RgbaImage,
    cached_glyph: &CachedGlyph,
    positioned_glyph: &PositionedGlyph
) {
    if cached_glyph.data.is_empty() || cached_glyph.width == 0 || cached_glyph.height == 0 {
        return;
    }

    let pen_x = positioned_glyph.x;
    let pen_y = positioned_glyph.baseline_y();

    let destination_x = pen_x + cached_glyph.bearing_x as f32;
    let destination_y = pen_y - cached_glyph.bearing_y as f32;

    let destination_x_pixels = destination_x.round() as i32;
    let destination_y_pixels = destination_y.round() as i32;

    let image_width = image.width() as i32;
    let image_height = image.height() as i32;

    for row in 0..cached_glyph.height as i32 {
        let canvas_y = destination_y_pixels + row;

        if canvas_y < 0 || canvas_y >= image_height {
            continue;
        }

        for column in 0..cached_glyph.width as i32 {
            let canvas_x = destination_x_pixels + column;

            if canvas_x < 0 || canvas_x >= image_width {
                continue;
            }

            let source_index = ((row * cached_glyph.width as i32 + column) * 4) as usize;

            if source_index + 3 >= cached_glyph.data.len() {
                break;
            }

            let source_pixel = &cached_glyph.data[source_index..source_index + 4];
            let source_alpha = source_pixel[3];

            if source_alpha == 0 {
                continue;
            }

            let destination_pixel = image.get_pixel_mut(canvas_x as u32, canvas_y as u32);

            blend_over(
                destination_pixel,
                source_pixel,
                cached_glyph.is_color
            );
        }
    }
}

// Src-over композитинг в premultiplied alpha
// Для grayscale глифов is_color == false source уже premultiplied
// Для color emoji is_color == true source это прямой RGBA не premultiplied
#[inline(always)]
fn blend_over(
    destination: &mut Rgba<u8>,
    source: &[u8],
    is_color: bool
) {
    let source_red = source[0] as u16;
    let source_green = source[1] as u16;
    let source_blue = source[2] as u16;
    let source_alpha = source[3] as u16;

    if source_alpha == 255 {
        destination[0] = source[0];
        destination[1] = source[1];
        destination[2] = source[2];
        destination[3] = source[3];

        return;
    }

    let (premultiplied_red, premultiplied_green, premultiplied_blue) = if is_color {
        (
            source_red * source_alpha / 255,
            source_green * source_alpha / 255,
            source_blue * source_alpha / 255,
        )
    } else {
        (source_red, source_green, source_blue)
    };

    let destination_red = destination[0] as u16;
    let destination_green = destination[1] as u16;
    let destination_blue = destination[2] as u16;
    let destination_alpha = destination[3] as u16;

    let inverse_source_alpha = 255 - source_alpha;

    destination[0] = (premultiplied_red
        + destination_red * inverse_source_alpha / 255) as u8;

    destination[1] = (premultiplied_green
        + destination_green * inverse_source_alpha / 255) as u8;

    destination[2] = (premultiplied_blue
        + destination_blue * inverse_source_alpha / 255) as u8;

    destination[3] = (source_alpha
        + destination_alpha * inverse_source_alpha / 255) as u8;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_image(width: u32, height: u32, fill: [u8; 4]) -> RgbaImage {
        let mut image = RgbaImage::new(width, height);

        for pixel in image.pixels_mut() {
            *pixel = Rgba(fill);
        }

        image
    }

    fn make_glyph(
        x: f32,
        y_top: f32,
        ascender: f32
    ) -> PositionedGlyph {
        use crate::layout::paragraph::GlyphFont;
        use std::sync::Arc;

        PositionedGlyph {
            glyph_identifier: 1,
            font: GlyphFont::Fontique {
                data: Arc::new(vec![]),
                face_index: 0,
                family_name: String::new(),
            },
            x,
            y: y_top,
            ascender,
            size: 16.0,
            color: [0, 0, 0, 255],
            advance: 10.0,
            codepoint: 'A',
            is_emoji: false,
            style_index: 0,
        }
    }

    #[test]
    fn blit_empty_cached_glyph_does_not_panic() {
        let mut image = make_image(100, 100, [255, 255, 255, 255]);

        let cached_glyph = CachedGlyph {
            data: vec![],
            width: 0,
            height: 0,
            bearing_x: 0,
            bearing_y: 0,
            is_color: false,
        };

        let positioned_glyph = make_glyph(10.0, 10.0, 12.0);

        blit(&mut image, &cached_glyph, &positioned_glyph);
    }

    #[test]
    fn blit_opaque_black_on_white() {
        let mut image = make_image(50, 50, [255, 255, 255, 255]);

        let cached_glyph = CachedGlyph {
            data: vec![
                0, 0, 0, 255, 0, 0, 0, 255,
                0, 0, 0, 255, 0, 0, 0, 255,
            ],
            width: 2,
            height: 2,
            bearing_x: 0,
            bearing_y: 2,
            is_color: false,
        };

        let positioned_glyph = make_glyph(5.0, 5.0, 10.0);

        blit(&mut image, &cached_glyph, &positioned_glyph);

        assert_eq!(image.get_pixel(5, 13)[0], 0);
        assert_eq!(image.get_pixel(5, 13)[3], 255);
    }

    #[test]
    fn blit_outside_canvas_does_not_panic() {
        let mut image = make_image(10, 10, [255, 255, 255, 255]);

        let cached_glyph = CachedGlyph {
            data: vec![
                0, 0, 0, 255,
                0, 0, 0, 255,
                0, 0, 0, 255,
                0, 0, 0, 255
            ],
            width: 2,
            height: 2,
            bearing_x: 0,
            bearing_y: 2,
            is_color: false,
        };

        let positioned_glyph = make_glyph(200.0, 200.0, 10.0);

        blit(&mut image, &cached_glyph, &positioned_glyph);
    }

    #[test]
    fn blend_over_fully_opaque() {
        let mut destination = Rgba([255u8, 255, 255, 255]);

        blend_over(&mut destination, &[0, 0, 0, 255], false);

        assert_eq!(destination, Rgba([0, 0, 0, 255]));
    }

    #[test]
    fn blend_over_transparent_source_leaves_destination_unchanged() {
        let mut destination = Rgba([200u8, 100, 50, 255]);

        blend_over(&mut destination, &[0, 0, 0, 0], false);

        assert_eq!(destination[0], 200);
    }

    #[test]
    fn blend_over_fifty_percent_alpha() {
        let mut destination = Rgba([0u8, 0, 0, 255]);

        blend_over(&mut destination, &[127, 127, 127, 127], false);

        assert!(
            destination[0] > 100,
            "Red component should be greater than 100: {}",
            destination[0]
        );

        assert!(
            destination[3] > 200,
            "Alpha component should be greater than 200: {}",
            destination[3]
        );
    }
}
