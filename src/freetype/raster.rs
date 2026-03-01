// Часть проекта MoonPaint с открытым исходным кодом
// Лицензия EPL 2.0, подробнее в файле LICENSE. Copyright (c) 2026 MoonWalk

use ft::bitmap::PixelMode;
use ft::face::LoadFlag;
use ft::render_mode::RenderMode as FtRenderMode;

use super::colr;
use super::config::{FreeTypeConfig, Hinting, RenderMode};

use crate::error::{Error, Result};
use crate::layout::cache::CachedGlyph;
use crate::layout::paragraph::PositionedGlyph;

extern "C" {
    fn FT_Select_Size(face: *mut u8, strike_index: i32) -> i32;
}

// Растеризует глиф из открытого Face
// Вызывается внутри FaceCache::with_face, Face уже открыт и готов
pub fn rasterize_with_face(
    face: &mut ft::Face,
    glyph: &PositionedGlyph,
    configuration: &FreeTypeConfig,
) -> Result<CachedGlyph> {
    let size_pixels = glyph.size.round() as u32;

    if size_pixels == 0 {
        return Ok(empty_glyph());
    }

    // Устанавливаем размер
    // Для растровых шрифтов как CBDT или Twemoji.Mozilla.ttf точный размер
    // может быть недоступен, тогда выбираем ближайший страйк и получаем
    // коэффициент для финального билинейного масштабирования
    let scale_factor = set_pixel_sizes_robust(face, size_pixels)?;

    // Путь 1: COLRv0 / COLRv1
    if colr::has_colr_glyph(face, glyph.glyph_identifier) {
        let rendered = colr::render_colr(face, glyph, configuration)?;

        return Ok(scale_cached_glyph(rendered, scale_factor));
    }

    // Путь 2: bitmap (CBDT / SBIX / PNG-страйки)
    // FT_LOAD_COLOR даёт PixelMode::Bgra для CBDT и встроенных PNG
    face.load_glyph(
        glyph.glyph_identifier,
        LoadFlag::COLOR | LoadFlag::RENDER
    )
    .map_err(|error| {
        Error::Backend(
            format!(
                "FT_Load_Glyph(COLOR) identifier={}: {}",
                glyph.glyph_identifier,
                error
            )
        )
    })?;

    let pixel_mode = face
        .glyph()
        .bitmap()
        .pixel_mode()
        .map_err(|error| Error::Backend(format!("pixel_mode: {error}")))?;

    log::debug!(
        "glyph identifier={} is_emoji={} pixel_mode={:?} width={} height={} buffer_length={}",
        glyph.glyph_identifier,
        glyph.is_emoji,
        pixel_mode,
        face.glyph().bitmap().width(),
        face.glyph().bitmap().rows(),
        face.glyph().bitmap().buffer().len(),
    );

    let maybe_cached = match pixel_mode {
        PixelMode::Bgra => Some(extract_bgra(face.glyph())?),
        PixelMode::Gray => Some(extract_gray(face.glyph(), glyph)?),
        PixelMode::Lcd => Some(extract_lcd(face.glyph(), glyph)?),
        PixelMode::None => None,

        other_mode => {
            log::warn!(
                "Unexpected pixel_mode {other_mode:?} for glyph identifier={}",
                glyph.glyph_identifier
            );

            return Ok(empty_glyph());
        }
    };

    if let Some(cached) = maybe_cached {
        return Ok(scale_cached_glyph(cached, scale_factor));
    }

    // Путь 3: outline
    // Загружаем заново с правильными hinting/LCD флагами и растеризуем контур
    let load_flags = build_load_flags(configuration);

    face.load_glyph(
        glyph.glyph_identifier,
        load_flags
    )
    .map_err(|error| {
        Error::Backend(
            format!(
                "FT_Load_Glyph identifier={}: {}",
                glyph.glyph_identifier,
                error
            )
        )
    })?;

    let rendered = render_outline(face, glyph, configuration)?;

    Ok(scale_cached_glyph(rendered, scale_factor))
}

// Устанавливает размер пикселей для Face
// Для векторных шрифтов outline и COLRv0/v1 set_pixel_sizes работает для
// любого размера, возвращаем 1.0
// Для растровых шрифтов как CBDT или Twemoji.Mozilla.ttf с PNG-страйками
// FreeType 2.13 на Linux отклоняет запросы на нестандартные размеры
// Выбираем ближайший доступный страйк и возвращаем коэффициент масштаба
// target / strike, его применяет scale_cached_glyph
fn set_pixel_sizes_robust(face: &mut ft::Face, size_pixels: u32) -> Result<f32> {
    if face.set_pixel_sizes(0, size_pixels).is_ok() {
        return Ok(1.0);
    }

    // Получаем список доступных страйков
    let strikes = unsafe {
        let ft_face = face.raw();
        let count = (*ft_face).num_fixed_sizes as usize;

        let mut strikes = Vec::with_capacity(count);

        for index in 0..count {
            let size = &(*(*ft_face).available_sizes.add(index));

            strikes.push((size.height as u32, index));
        }

        strikes
    };

    if strikes.is_empty() {
        return Err(
            Error::Backend(
                format!(
                    "FT_Set_Pixel_Sizes({size_pixels}): no available strikes"
                )
            )
        );
    }

    // Ищем страйк с минимальным отклонением по высоте
    let (best_index, strike_height) = strikes
        .iter()
        .min_by_key(|(height, _)| (*height as i32 - size_pixels as i32).abs())
        .map(|(height, index)| (*index, *height))
        .unwrap();

    let result = unsafe {
        FT_Select_Size(
            face.raw_mut() as *mut _ as *mut u8,
            best_index as i32
        )
    };

    if result != 0 {
        return Err(
            Error::Backend(
                format!("FT_Select_Size(index={best_index}): error {result}")
            )
        );
    }

    log::debug!(
        "Bitmap font: strike {strike_height}px → requested {size_pixels}px, scale {:.3}",
        size_pixels as f32 / strike_height as f32
    );

    Ok(size_pixels as f32 / strike_height as f32)
}

// Масштабирует готовый глиф если нужно
fn scale_cached_glyph(mut glyph: CachedGlyph, scale: f32) -> CachedGlyph {
    if (scale - 1.0).abs() < 0.001 || glyph.width == 0 || glyph.height == 0 {
        return glyph;
    }

    let new_width = ((glyph.width as f32 * scale).round() as u32).max(1);
    let new_height = ((glyph.height as f32 * scale).round() as u32).max(1);

    glyph.data = resize_bilinear(
        &glyph.data,
        glyph.width,
        glyph.height,
        new_width,
        new_height
    );

    glyph.width = new_width;
    glyph.height = new_height;
    glyph.bearing_x = (glyph.bearing_x as f32 * scale).round() as i32;
    glyph.bearing_y = (glyph.bearing_y as f32 * scale).round() as i32;

    glyph
}

// Билинейная интерполяция RGBA
fn resize_bilinear(
    source: &[u8],
    source_width: u32,
    source_height: u32,
    destination_width: u32,
    destination_height: u32
) -> Vec<u8> {
    if source_width == destination_width && source_height == destination_height {
        return source.to_vec();
    }

    let x_ratio = source_width as f32 / destination_width as f32;
    let y_ratio = source_height as f32 / destination_height as f32;
    let source_width_max = (source_width - 1) as f32;
    let source_height_max = (source_height - 1) as f32;

    let mut output = vec![0u8; (destination_width * destination_height * 4) as usize];

    for destination_y in 0..destination_height {
        for destination_x in 0..destination_width {
            let grid_x = ((destination_x as f32 + 0.5) * x_ratio - 0.5)
                .clamp(0.0, source_width_max);

            let grid_y = ((destination_y as f32 + 0.5) * y_ratio - 0.5)
                .clamp(0.0, source_height_max);

            let grid_x_integer = grid_x.floor() as u32;
            let grid_y_integer = grid_y.floor() as u32;
            let u = grid_x - grid_x_integer as f32;
            let v = grid_y - grid_y_integer as f32;

            let x1 = (grid_x_integer + 1).min(source_width - 1);
            let y1 = (grid_y_integer + 1).min(source_height - 1);

            let index00 = ((grid_y_integer * source_width + grid_x_integer) * 4) as usize;
            let index10 = ((grid_y_integer * source_width + x1) * 4) as usize;
            let index01 = ((y1 * source_width + grid_x_integer) * 4) as usize;
            let index11 = ((y1 * source_width + x1) * 4) as usize;

            let weight00 = (1.0 - u) * (1.0 - v);
            let weight10 = u * (1.0 - v);
            let weight01 = (1.0 - u) * v;
            let weight11 = u * v;

            let output_index = ((destination_y * destination_width + destination_x) * 4) as usize;

            for channel in 0..4 {
                let value = source[index00 + channel] as f32 * weight00
                    + source[index10 + channel] as f32 * weight10
                    + source[index01 + channel] as f32 * weight01
                    + source[index11 + channel] as f32 * weight11;

                output[output_index + channel] = value.round() as u8;
            }
        }
    }

    output
}

// Флаги для outline растеризации без COLOR, уже проверено выше
fn build_load_flags(configuration: &FreeTypeConfig) -> LoadFlag {
    let mut flags = LoadFlag::DEFAULT;

    flags |= match configuration.hinting {
        Hinting::None => LoadFlag::NO_HINTING,
        Hinting::Light => LoadFlag::TARGET_LIGHT,
        Hinting::Normal => LoadFlag::DEFAULT,
    };

    match configuration.render_mode {
        RenderMode::Grayscale => {
            flags |= LoadFlag::RENDER;
        }

        RenderMode::LcdHorizontal => {
            flags |= LoadFlag::TARGET_LCD;
        }
    }

    flags
}

fn extract_gray(
    slot: &ft::GlyphSlot,
    glyph: &PositionedGlyph
) -> Result<CachedGlyph> {
    let bitmap = slot.bitmap();
    let width = bitmap.width() as u32;
    let rows = bitmap.rows() as u32;
    let buffer = bitmap.buffer();

    if width == 0 || rows == 0 {
        return Ok(empty_glyph());
    }

    let pitch = if rows > 0 {
        buffer.len() / rows as usize
    } else {
        width as usize
    }.max(width as usize);

    let [red, green, blue, alpha] = glyph.color;
    let mut rgba = Vec::with_capacity((width * rows * 4) as usize);

    for row in 0..rows as usize {
        let row_start = row * pitch;

        for column in 0..width as usize {
            let coverage = buffer
                .get(row_start + column)
                .copied()
                .unwrap_or(0);

            let glyph_alpha = (coverage as u16 * alpha as u16 / 255) as u8;
            let premultiplied_red = (red as u16 * glyph_alpha as u16 / 255) as u8;
            let premultiplied_green = (green as u16 * glyph_alpha as u16 / 255) as u8;
            let premultiplied_blue = (blue as u16 * glyph_alpha as u16 / 255) as u8;

            rgba.extend_from_slice(&[
                premultiplied_red,
                premultiplied_green,
                premultiplied_blue,
                glyph_alpha
            ]);
        }
    }

    Ok(CachedGlyph {
        data: rgba,
        width,
        height: rows,
        bearing_x: slot.bitmap_left(),
        bearing_y: slot.bitmap_top(),
        is_color: false,
    })
}

fn extract_bgra(slot: &ft::GlyphSlot) -> Result<CachedGlyph> {
    let bitmap = slot.bitmap();
    let width = bitmap.width() as u32;
    let rows = bitmap.rows() as u32;
    let buffer = bitmap.buffer();

    if width == 0 || rows == 0 {
        return Ok(empty_glyph());
    }

    let pitch = if rows > 0 {
        buffer.len() / rows as usize
    } else {
        width as usize * 4
    };

    let pitch = pitch.max(width as usize * 4);

    let mut rgba = Vec::with_capacity((width * rows * 4) as usize);

    for row in 0..rows as usize {
        let row_start = row * pitch;

        for column in 0..width as usize {
            let index = row_start + column * 4;

            if index + 3 >= buffer.len() {
                break;
            }

            rgba.extend_from_slice(&[
                buffer[index + 2],
                buffer[index + 1],
                buffer[index],
                buffer[index + 3]
            ]);
        }
    }

    Ok(CachedGlyph {
        data: rgba,
        width,
        height: rows,
        bearing_x: slot.bitmap_left(),
        bearing_y: slot.bitmap_top(),
        is_color: true,
    })
}

fn extract_lcd(
    slot: &ft::GlyphSlot,
    glyph: &PositionedGlyph
) -> Result<CachedGlyph> {
    let bitmap = slot.bitmap();
    let lcd_width = bitmap.width() as u32;
    let rows = bitmap.rows() as u32;
    let buffer = bitmap.buffer();

    if lcd_width == 0 || rows == 0 {
        return Ok(empty_glyph());
    }

    let pixel_width = lcd_width / 3;
    let [_, _, _, alpha] = glyph.color;
    let mut rgba = Vec::with_capacity((pixel_width * rows * 4) as usize);

    for row in 0..rows as usize {
        for column in 0..pixel_width as usize {
            let index = row * lcd_width as usize + column * 3;

            let red = buffer[index];
            let green = buffer[index + 1];
            let blue = buffer[index + 2];

            let glyph_alpha = red.max(green).max(blue);
            let glyph_alpha = (glyph_alpha as u16 * alpha as u16 / 255) as u8;

            rgba.extend_from_slice(&[red, green, blue, glyph_alpha]);
        }
    }

    Ok(CachedGlyph {
        data: rgba,
        width: pixel_width,
        height: rows,
        bearing_x: slot.bitmap_left(),
        bearing_y: slot.bitmap_top(),
        is_color: false,
    })
}

fn render_outline(
    face: &mut ft::Face,
    glyph: &PositionedGlyph,
    configuration: &FreeTypeConfig,
) -> Result<CachedGlyph> {
    let freetype_mode = match configuration.render_mode {
        RenderMode::Grayscale => FtRenderMode::Normal,
        RenderMode::LcdHorizontal => FtRenderMode::Lcd,
    };

    face.glyph()
        .render_glyph(freetype_mode)
        .map_err(|error| Error::Backend(format!("FT_Render_Glyph: {error}")))?;

    match face.glyph().bitmap().pixel_mode() {
        Ok(PixelMode::Gray) => extract_gray(face.glyph(), glyph),

        Ok(PixelMode::Lcd) => extract_lcd(face.glyph(), glyph),

        Ok(other_mode) => {
            Err(
                Error::Backend(
                    format!("Unexpected mode after render: {other_mode:?}")
                )
            )
        }

        Err(error) => {
            Err(
                Error::Backend(
                    format!("pixel_mode after render: {error}")
                )
            )
        }
    }
}

fn empty_glyph() -> CachedGlyph {
    CachedGlyph {
        data: vec![],
        width: 0,
        height: 0,
        bearing_x: 0,
        bearing_y: 0,
        is_color: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_load_flags_render_set() {
        let configuration = FreeTypeConfig::default(); // Grayscale

        assert!(build_load_flags(&configuration).contains(LoadFlag::RENDER));
        assert!(!build_load_flags(&configuration).contains(LoadFlag::COLOR));
    }

    #[test]
    fn build_load_flags_hinting_none() {
        let configuration = FreeTypeConfig {
            hinting: Hinting::None,
            ..FreeTypeConfig::default()
        };

        assert!(build_load_flags(&configuration).contains(LoadFlag::NO_HINTING));
    }

    #[test]
    fn empty_glyph_has_no_data() {
        let glyph = empty_glyph();

        assert!(glyph.data.is_empty());
        assert_eq!(glyph.width, 0);
    }
}
