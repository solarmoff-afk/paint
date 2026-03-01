// Часть проекта MoonWalk с открытым исходным кодом
// Лицензия EPL 2.0, подробнее в файле LICENSE. Copyright (c) 2026 MoonWalk

use crate::error::{Error, Result};
use crate::layout::cache::CachedGlyph;
use crate::layout::paragraph::PositionedGlyph;
use ft::face::LoadFlag;
use ft::ffi::FT_FaceRec;
use super::config::FreeTypeConfig;

// COLRv0 и COLRv1 рендеринг

// FFI типы FreeType для COLR API
type FtError = i32;
type FtBool = u8;
type FtUInt = u32;
type FtUInt16 = u16;
type FtFixed = i64;
type FtF2Dot14 = i16;
type FtPos = i64;
type FtByte = u8;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct FtVector {
    x: FtPos,
    y: FtPos,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct FtColor {
    blue: FtByte,
    green: FtByte,
    red: FtByte,
    alpha: FtByte,
}

#[repr(C)]
struct FtMatrix {
    xx: FtFixed,
    xy: FtFixed,
    yx: FtFixed,
    yy: FtFixed,
}

#[repr(C)]
struct FtPaletteData {
    number_of_palettes: FtUInt16,
    palette_name_identifiers: *const FtUInt16,
    palette_flags: *const FtUInt16,
    number_of_palette_entries: FtUInt16,
    palette_entry_name_identifiers: *const FtUInt16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtLayerIterator {
    number_of_layers: FtUInt,
    layer: FtUInt,
    pointer: *mut FtByte,
}

impl FtLayerIterator {
    fn new() -> Self {
        Self {
            number_of_layers: 0,
            layer: 0,
            pointer: std::ptr::null_mut(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtColorStopIterator {
    number_of_color_stops: FtUInt,
    current_color_stop: FtUInt,
    pointer: *mut FtByte,
    read_variable: FtBool,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtColorIndex {
    palette_index: FtUInt16,
    alpha: FtF2Dot14,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtColorStop {
    stop_offset: FtFixed,
    color: FtColorIndex,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtColorLine {
    extend: u32,
    color_stop_iterator: FtColorStopIterator,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtOpaquePaint {
    pointer: *mut FtByte,
    insert_root_transform: FtBool,
}

impl FtOpaquePaint {
    fn null() -> Self {
        Self {
            pointer: std::ptr::null_mut(),
            insert_root_transform: 0,
        }
    }
}

#[repr(C)]
struct FtClipBox {
    bottom_left: FtVector,
    top_left: FtVector,
    top_right: FtVector,
    bottom_right: FtVector,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtPaintColrLayers {
    layer_iterator: FtLayerIterator,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtPaintSolid {
    color: FtColorIndex,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtPaintLinearGradient {
    colorline: FtColorLine,
    point0: FtVector,
    point1: FtVector,
    point2: FtVector,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtPaintRadialGradient {
    colorline: FtColorLine,
    center0: FtVector,
    radius0: FtPos,
    center1: FtVector,
    radius1: FtPos,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtPaintSweepGradient {
    colorline: FtColorLine,
    center: FtVector,
    start_angle: FtFixed,
    end_angle: FtFixed,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtPaintGlyph {
    paint: FtOpaquePaint,
    glyph_identifier: FtUInt,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtPaintColrGlyph {
    glyph_identifier: FtUInt,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtAffine23 {
    xx: FtFixed,
    xy: FtFixed,
    dx: FtFixed,
    yx: FtFixed,
    yy: FtFixed,
    dy: FtFixed,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtPaintTransform {
    paint: FtOpaquePaint,
    affine: FtAffine23,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtPaintTranslate {
    paint: FtOpaquePaint,
    dx: FtFixed,
    dy: FtFixed,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtPaintScale {
    paint: FtOpaquePaint,
    scale_x: FtFixed,
    scale_y: FtFixed,
    center_x: FtFixed,
    center_y: FtFixed,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtPaintRotate {
    paint: FtOpaquePaint,
    angle: FtFixed,
    center_x: FtFixed,
    center_y: FtFixed,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtPaintSkew {
    paint: FtOpaquePaint,
    x_skew_angle: FtFixed,
    y_skew_angle: FtFixed,
    center_x: FtFixed,
    center_y: FtFixed,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FtPaintComposite {
    source_paint: FtOpaquePaint,
    composite_mode: u32,
    backdrop_paint: FtOpaquePaint,
}

// sizeof(FT_COLR_Paint) = 88, offsetof(u) = 8 — 4 байта padding после format
#[repr(C)]
struct FtColrPaint {
    format: u32,
    _padding: u32,
    union_data: FtColrPaintUnion,
}

#[repr(C)]
union FtColrPaintUnion {
    colr_layers: FtPaintColrLayers,
    solid: FtPaintSolid,
    linear_gradient: FtPaintLinearGradient,
    radial_gradient: FtPaintRadialGradient,
    sweep_gradient: FtPaintSweepGradient,
    glyph: FtPaintGlyph,
    colr_glyph: FtPaintColrGlyph,
    transform: FtPaintTransform,
    translate: FtPaintTranslate,
    scale: FtPaintScale,
    rotate: FtPaintRotate,
    skew: FtPaintSkew,
    composite: FtPaintComposite,
    _padding: [u8; 80],
}

const FORMAT_COLR_LAYERS: u32 = 1;
const FORMAT_SOLID: u32 = 2;
const FORMAT_LINEAR_GRADIENT: u32 = 4;
const FORMAT_RADIAL_GRADIENT: u32 = 6;
const FORMAT_SWEEP_GRADIENT: u32 = 8;
const FORMAT_GLYPH: u32 = 10;
const FORMAT_COLR_GLYPH: u32 = 11;
const FORMAT_TRANSFORM: u32 = 12;
const FORMAT_TRANSLATE: u32 = 14;
const FORMAT_SCALE: u32 = 16;
const FORMAT_ROTATE: u32 = 24;
const FORMAT_SKEW: u32 = 28;
const FORMAT_COMPOSITE: u32 = 32;

const ROOT_NONE: u32 = 1;
const PALETTE_FOREGROUND: u32 = 0xFFFF;
const MAXIMUM_DEPTH: u32 = 32;

extern "C" {
    fn FT_Palette_Data_Get(face: *mut u8, palette_data: *mut FtPaletteData) -> FtError;
    fn FT_Palette_Select(face: *mut u8, index: FtUInt16, output: *mut *mut FtColor) -> FtError;
    fn FT_Palette_Set_Foreground_Color(face: *mut u8, color: FtColor) -> FtError;
    fn FT_Get_Color_Glyph_Layer(
        face: *mut u8,
        base_glyph: FtUInt,
        glyph_index: *mut FtUInt,
        color_index: *mut FtUInt,
        iterator: *mut FtLayerIterator,
    ) -> FtBool;
    fn FT_Get_Color_Glyph_Paint(
        face: *mut u8,
        base_glyph: FtUInt,
        root_transform: u32,
        paint: *mut FtOpaquePaint,
    ) -> FtBool;
    fn FT_Get_Color_Glyph_ClipBox(
        face: *mut u8,
        base_glyph: FtUInt,
        clip_box: *mut FtClipBox,
    ) -> FtBool;
    fn FT_Get_Paint_Layers(
        face: *mut u8,
        iterator: *mut FtLayerIterator,
        paint: *mut FtOpaquePaint,
    ) -> FtBool;
    fn FT_Get_Paint(
        face: *mut u8,
        opaque_paint: FtOpaquePaint,
        paint: *mut FtColrPaint,
    ) -> FtBool;
    fn FT_Get_Colorline_Stops(
        face: *mut u8,
        color_stop: *mut FtColorStop,
        iterator: *mut FtColorStopIterator,
    ) -> FtBool;
    fn FT_Set_Transform(
        face: *mut u8,
        matrix: *const FtMatrix,
        delta: *const FtVector,
    );
}

// Матрица трансформации в Font Units
#[derive(Clone, Copy)]
struct Transform {
    xx: f32,
    xy: f32,
    yx: f32,
    yy: f32,
    dx: f32,
    dy: f32,
}

impl Transform {
    fn identity() -> Self {
        Self {
            xx: 1.0,
            xy: 0.0,
            yx: 0.0,
            yy: 1.0,
            dx: 0.0,
            dy: 0.0,
        }
    }

    fn multiply(&self, other: &Transform) -> Self {
        Self {
            xx: self.xx * other.xx + self.xy * other.yx,
            xy: self.xx * other.xy + self.xy * other.yy,
            dx: self.xx * other.dx + self.xy * other.dy + self.dx,
            yx: self.yx * other.xx + self.yy * other.yx,
            yy: self.yx * other.xy + self.yy * other.yy,
            dy: self.yx * other.dx + self.yy * other.dy + self.dy,
        }
    }

    // Применяет трансформацию к точке в Font Units
    fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.xx * x + self.xy * y + self.dx,
            self.yx * x + self.yy * y + self.dy,
        )
    }

    fn scale_factor(&self) -> f32 {
        (self.xx * self.xx + self.xy * self.xy).sqrt()
    }
}

// Публичный интерфейс

pub fn has_colr_glyph(face: &ft::Face, glyph_identifier: u32) -> bool {
    let freetype_face = face.raw() as *const FT_FaceRec as *mut u8;

    unsafe {
        let mut root_paint = FtOpaquePaint::null();

        if FT_Get_Color_Glyph_Paint(freetype_face, glyph_identifier, ROOT_NONE, &mut root_paint) != 0 {
            return true;
        }

        let mut iterator = FtLayerIterator::new();
        let mut layer_glyph = 0u32;
        let mut color_index = 0u32;

        FT_Get_Color_Glyph_Layer(
            freetype_face,
            glyph_identifier,
            &mut layer_glyph,
            &mut color_index,
            &mut iterator
        ) != 0
    }
}

pub fn render_colr(
    face: &mut ft::Face,
    glyph: &PositionedGlyph,
    _configuration: &FreeTypeConfig,
) -> Result<CachedGlyph> {
    let size_pixels = glyph.size.round() as u32;

    face.set_pixel_sizes(0, size_pixels)
        .map_err(|error| Error::Backend(format!("set_pixel_sizes: {error}")))?;

    let freetype_face = face.raw() as *const FT_FaceRec as *mut u8;

    // scale = пикселей на один Font Unit
    let units_per_em = (*face.raw()).units_per_EM as f32;
    let scale = size_pixels as f32 / units_per_em.max(1.0);

    let (clip_box_x, clip_box_y, clip_box_width, clip_box_height) =
        clip_box_bounds(face, freetype_face, glyph.glyph_identifier, size_pixels);

    // COLRv1
    unsafe {
        let mut root_paint = FtOpaquePaint::null();

        // ROOT_NONE: не вставляем корневую трансформацию, мы сами применяем scale
        if FT_Get_Color_Glyph_Paint(
            freetype_face,
            glyph.glyph_identifier,
            ROOT_NONE,
            &mut root_paint
        ) != 0 {
            let palette = load_palette(freetype_face, glyph.color)?;
            let mut canvas = Canvas::new(
                clip_box_width,
                clip_box_height,
                clip_box_x,
                clip_box_y
            );

            render_paint(
                freetype_face,
                face,
                root_paint,
                &palette,
                &mut canvas,
                &Transform::identity(),
                scale,
                0,
            )?;

            return Ok(canvas.into_cached());
        }
    }

    // COLRv0
    unsafe {
        let palette = load_palette(freetype_face, glyph.color)?;
        let mut iterator = FtLayerIterator::new();
        let mut layer_glyph = 0u32;
        let mut color_index = 0u32;

        if FT_Get_Color_Glyph_Layer(
            freetype_face,
            glyph.glyph_identifier,
            &mut layer_glyph,
            &mut color_index,
            &mut iterator
        ) != 0 {
            let mut canvas = Canvas::new(
                clip_box_width,
                clip_box_height,
                clip_box_x,
                clip_box_y
            );

            loop {
                let color = palette_entry(&palette, color_index, glyph.color);

                render_v0_layer(
                    face,
                    layer_glyph,
                    size_pixels,
                    color,
                    &mut canvas
                )?;

                if FT_Get_Color_Glyph_Layer(
                    freetype_face,
                    glyph.glyph_identifier,
                    &mut layer_glyph,
                    &mut color_index,
                    &mut iterator
                ) == 0 {
                    break;
                }
            }

            return Ok(canvas.into_cached());
        }
    }

    bitmap_fallback(face, glyph)
}

// Canvas для композитинга

struct Canvas {
    data: Vec<u8>,
    width: u32,
    height: u32,
    bearing_x: i32,
    bearing_y: i32,
}

impl Canvas {
    fn new(width: u32, height: u32, bearing_x: i32, bearing_y: i32) -> Self {
        let width = width.max(1);
        let height = height.max(1);

        Self {
            data: vec![0u8; (width * height * 4) as usize],
            width,
            height,
            bearing_x,
            bearing_y,
        }
    }

    fn over(
        &mut self,
        source: &[u8],
        x: i32,
        y: i32,
        source_width: u32,
        source_height: u32
    ) {
        let canvas_width = self.width as i32;
        let canvas_height = self.height as i32;

        for row in 0..source_height as i32 {
            let canvas_y = y + row;

            if canvas_y < 0 || canvas_y >= canvas_height {
                continue;
            }

            for column in 0..source_width as i32 {
                let canvas_x = x + column;

                if canvas_x < 0 || canvas_x >= canvas_width {
                    continue;
                }

                let source_index = ((row * source_width as i32 + column) * 4) as usize;
                let destination_index = ((canvas_y * canvas_width + canvas_x) * 4) as usize;

                if source_index + 3 >= source.len() || destination_index + 3 >= self.data.len() {
                    continue;
                }

                let source_alpha = source[source_index + 3] as u16;

                if source_alpha == 0 {
                    continue;
                }

                let inverse_alpha = 255 - source_alpha;
                let destination_pixel = &mut self.data[destination_index..destination_index + 4];

                destination_pixel[0] = (
                    source[source_index] as u16
                    + destination_pixel[0] as u16 * inverse_alpha / 255
                ) as u8;

                destination_pixel[1] = (
                    source[source_index + 1] as u16
                    + destination_pixel[1] as u16 * inverse_alpha / 255
                ) as u8;

                destination_pixel[2] = (
                    source[source_index + 2] as u16
                    + destination_pixel[2] as u16 * inverse_alpha / 255
                ) as u8;

                destination_pixel[3] = (
                    source_alpha
                    + destination_pixel[3] as u16 * inverse_alpha / 255
                ) as u8;
            }
        }
    }

    fn into_cached(self) -> CachedGlyph {
        CachedGlyph {
            data: self.data,
            width: self.width,
            height: self.height,
            bearing_x: self.bearing_x,
            bearing_y: self.bearing_y,
            is_color: true,
        }
    }
}

// Границы глифа

fn clip_box_bounds(
    face: &mut ft::Face,
    freetype_face: *mut u8,
    glyph_identifier: u32,
    size_pixels: u32,
) -> (i32, i32, u32, u32) {
    unsafe {
        let mut clip_box: FtClipBox = std::mem::zeroed();

        // COLRv1: идеальные границы из ClipBox
        if FT_Get_Color_Glyph_ClipBox(freetype_face, glyph_identifier, &mut clip_box) != 0 {
            let x_minimum = (clip_box.bottom_left.x >> 6) as i32;
            let y_minimum = (clip_box.bottom_left.y >> 6) as i32;
            let x_maximum = (clip_box.top_right.x >> 6) as i32;
            let y_maximum = (clip_box.top_right.y >> 6) as i32;

            let width = (x_maximum - x_minimum).max(0) as u32;
            let height = (y_maximum - y_minimum).max(0) as u32;

            if width > 0 && height > 0 {
                return (x_minimum, y_maximum, width, height);
            }
        }
    }

    // COLRv0: берём глобальные size_metrics шрифта
    let (ascender, descender) = if let Some(metrics) = face.size_metrics() {
        ((metrics.ascender >> 6) as i32, (metrics.descender >> 6) as i32)
    } else {
        (
            (size_pixels as f32 * 1.0) as i32,
            -(size_pixels as f32 * 0.25) as i32
        )
    };

    // Запас 15% во все стороны
    let padding = (size_pixels as f32 * 0.15).ceil() as i32;
    let y_maximum = ascender + padding;
    let y_minimum = descender - padding;
    let height = (y_maximum - y_minimum).max(1) as u32;
    let x_minimum = -padding;
    let width = (size_pixels as i32 + padding * 2).max(1) as u32;

    (x_minimum, y_maximum, width, height)
}

// COLRv1 рекурсивный рендер
// Все координаты в Font Units до момента отрисовки, затем * scale → пиксели

unsafe fn render_paint(
    freetype_face: *mut u8,
    face: &mut ft::Face,
    opaque_paint: FtOpaquePaint,
    palette: &[FtColor],
    canvas: &mut Canvas,
    transform: &Transform,
    scale: f32,
    depth: u32,
) -> Result<()> {
    if depth > MAXIMUM_DEPTH {
        return Ok(());
    }

    let mut paint = FtColrPaint {
        format: 255,
        _padding: 0,
        union_data: FtColrPaintUnion { _padding: [0u8; 80] },
    };

    if FT_Get_Paint(freetype_face, opaque_paint, &mut paint) == 0 {
        return Ok(());
    }

    let format = paint.format;

    if format == FORMAT_COLR_LAYERS {
        let mut iterator = paint.union_data.colr_layers.layer_iterator;
        let mut child_paint = FtOpaquePaint::null();

        while FT_Get_Paint_Layers(freetype_face, &mut iterator, &mut child_paint) != 0 {
            render_paint(
                freetype_face,
                face,
                child_paint,
                palette,
                canvas,
                transform,
                scale,
                depth + 1,
            )?;
        }
    } else if format == FORMAT_SOLID {
        let color = resolve_color(
            palette,
            paint.union_data.solid.color.palette_index as u32,
            paint.union_data.solid.color.alpha,
            [255, 255, 255, 255],
        );

        fill_solid(canvas, color);
    } else if format == FORMAT_GLYPH {
        let sub_glyph_identifier = paint.union_data.glyph.glyph_identifier;
        let fill_paint = paint.union_data.glyph.paint;

        let mut fill_canvas = Canvas::new(
            canvas.width,
            canvas.height,
            canvas.bearing_x,
            canvas.bearing_y
        );

        render_paint(
            freetype_face,
            face,
            fill_paint,
            palette,
            &mut fill_canvas,
            transform,
            scale,
            depth + 1,
        )?;

        let mask = glyph_mask(
            face,
            sub_glyph_identifier,
            transform,
            scale
        )?;

        apply_mask(&mut fill_canvas, &mask);
        canvas.over(&fill_canvas.data, 0, 0, canvas.width, canvas.height);
    } else if format == FORMAT_LINEAR_GRADIENT {
        let linear_gradient_data = paint.union_data.linear_gradient;
        let stops = collect_stops(
            freetype_face,
            linear_gradient_data.colorline.color_stop_iterator,
            palette
        );

        let point0_x = linear_gradient_data.point0.x as f32 / 65536.0;
        let point0_y = linear_gradient_data.point0.y as f32 / 65536.0;
        let point1_x = linear_gradient_data.point1.x as f32 / 65536.0;
        let point1_y = linear_gradient_data.point1.y as f32 / 65536.0;

        linear_gradient_function(
            canvas,
            &stops,
            point0_x,
            point0_y,
            point1_x,
            point1_y,
            transform,
            scale
        );
    } else if format == FORMAT_RADIAL_GRADIENT {
        let radial_gradient_data = paint.union_data.radial_gradient;
        let stops = collect_stops(
            freetype_face,
            radial_gradient_data.colorline.color_stop_iterator,
            palette
        );

        let center0_x = radial_gradient_data.center0.x as f32 / 65536.0;
        let center0_y = radial_gradient_data.center0.y as f32 / 65536.0;
        let radius0 = radial_gradient_data.radius0 as f32 / 65536.0;
        let center1_x = radial_gradient_data.center1.x as f32 / 65536.0;
        let center1_y = radial_gradient_data.center1.y as f32 / 65536.0;
        let radius1 = radial_gradient_data.radius1 as f32 / 65536.0;

        radial_gradient_function(
            canvas,
            &stops,
            center0_x,
            center0_y,
            radius0,
            center1_x,
            center1_y,
            radius1,
            transform,
            scale,
        );
    } else if format == FORMAT_SWEEP_GRADIENT {
        let sweep_gradient_data = paint.union_data.sweep_gradient;
        let stops = collect_stops(
            freetype_face,
            sweep_gradient_data.colorline.color_stop_iterator,
            palette
        );

        let center_x = sweep_gradient_data.center.x as f32 / 65536.0;
        let center_y = sweep_gradient_data.center.y as f32 / 65536.0;
        let radius = canvas.width.min(canvas.height) as f32 / scale / 2.0;

        radial_gradient_function(
            canvas,
            &stops,
            center_x,
            center_y,
            0.0,
            center_x,
            center_y,
            radius,
            transform,
            scale,
        );
    } else if format == FORMAT_TRANSFORM {
        let affine = paint.union_data.transform.affine;
        let new_transform = Transform {
            xx: affine.xx as f32 / 65536.0,
            xy: affine.xy as f32 / 65536.0,
            yx: affine.yx as f32 / 65536.0,
            yy: affine.yy as f32 / 65536.0,
            dx: affine.dx as f32 / 65536.0,
            dy: affine.dy as f32 / 65536.0,
        };

        render_paint(
            freetype_face,
            face,
            paint.union_data.transform.paint,
            palette,
            canvas,
            &transform.multiply(&new_transform),
            scale,
            depth + 1,
        )?;
    } else if format == FORMAT_TRANSLATE {
        let translation = Transform {
            xx: 1.0,
            xy: 0.0,
            yx: 0.0,
            yy: 1.0,
            dx: paint.union_data.translate.dx as f32 / 65536.0,
            dy: paint.union_data.translate.dy as f32 / 65536.0,
        };

        render_paint(
            freetype_face,
            face,
            paint.union_data.translate.paint,
            palette,
            canvas,
            &transform.multiply(&translation),
            scale,
            depth + 1,
        )?;
    } else if format == FORMAT_SCALE {
        let scale_x = paint.union_data.scale.scale_x as f32 / 65536.0;
        let scale_y = paint.union_data.scale.scale_y as f32 / 65536.0;
        let center_x = paint.union_data.scale.center_x as f32 / 65536.0;
        let center_y = paint.union_data.scale.center_y as f32 / 65536.0;

        let scaling = Transform {
            xx: scale_x,
            xy: 0.0,
            yx: 0.0,
            yy: scale_y,
            dx: center_x - center_x * scale_x,
            dy: center_y - center_y * scale_y,
        };

        render_paint(
            freetype_face,
            face,
            paint.union_data.scale.paint,
            palette,
            canvas,
            &transform.multiply(&scaling),
            scale,
            depth + 1,
        )?;
    } else if format == FORMAT_ROTATE {
        let angle = paint.union_data.rotate.angle as f32 / 65536.0 * std::f32::consts::PI;
        let center_x = paint.union_data.rotate.center_x as f32 / 65536.0;
        let center_y = paint.union_data.rotate.center_y as f32 / 65536.0;
        let (cosine, sine) = (angle.cos(), angle.sin());

        let rotation = Transform {
            xx: cosine,
            xy: -sine,
            yx: sine,
            yy: cosine,
            dx: center_x - center_x * cosine + center_y * sine,
            dy: center_y - center_x * sine - center_y * cosine,
        };

        render_paint(
            freetype_face,
            face,
            paint.union_data.rotate.paint,
            palette,
            canvas,
            &transform.multiply(&rotation),
            scale,
            depth + 1,
        )?;
    } else if format == FORMAT_SKEW {
        let tangent_x = (paint.union_data.skew.x_skew_angle as f32 / 65536.0
            * std::f32::consts::PI).tan();

        let tangent_y = (paint.union_data.skew.y_skew_angle as f32 / 65536.0
            * std::f32::consts::PI).tan();

        let center_x = paint.union_data.skew.center_x as f32 / 65536.0;
        let center_y = paint.union_data.skew.center_y as f32 / 65536.0;

        let skew = Transform {
            xx: 1.0,
            xy: -tangent_x,
            yx: tangent_y,
            yy: 1.0,
            dx: center_y * tangent_x,
            dy: -center_x * tangent_y,
        };

        render_paint(
            freetype_face,
            face,
            paint.union_data.skew.paint,
            palette,
            canvas,
            &transform.multiply(&skew),
            scale,
            depth + 1,
        )?;
    } else if format == FORMAT_COMPOSITE {
        render_paint(
            freetype_face,
            face,
            paint.union_data.composite.backdrop_paint,
            palette,
            canvas,
            transform,
            scale,
            depth + 1,
        )?;

        render_paint(
            freetype_face,
            face,
            paint.union_data.composite.source_paint,
            palette,
            canvas,
            transform,
            scale,
            depth + 1,
        )?;
    } else if format == FORMAT_COLR_GLYPH {
        let sub_glyph_identifier = paint.union_data.colr_glyph.glyph_identifier;
        let mut sub_root_paint = FtOpaquePaint::null();

        if FT_Get_Color_Glyph_Paint(
            freetype_face,
            sub_glyph_identifier,
            ROOT_NONE,
            &mut sub_root_paint
        ) != 0 {
            render_paint(
                freetype_face,
                face,
                sub_root_paint,
                palette,
                canvas,
                transform,
                scale,
                depth + 1,
            )?;
        }
    }

    Ok(())
}

// Маска глифа с трансформацией

struct Mask {
    data: Vec<u8>,
    width: u32,
    height: u32,
    pitch: usize,
    left: i32,
    top: i32,
}

fn glyph_mask(
    face: &mut ft::Face,
    glyph_identifier: u32,
    transform: &Transform,
    scale: f32,
) -> Result<Mask> {
    let freetype_pointer = face.raw() as *const FT_FaceRec as *mut u8;

    let matrix = FtMatrix {
        xx: (transform.xx * 65536.0) as FtFixed,
        xy: (transform.xy * 65536.0) as FtFixed,
        yx: (transform.yx * 65536.0) as FtFixed,
        yy: (transform.yy * 65536.0) as FtFixed,
    };

    let delta = FtVector {
        x: (transform.dx * scale * 64.0) as FtPos,
        y: (transform.dy * scale * 64.0) as FtPos,
    };

    unsafe {
        FT_Set_Transform(freetype_pointer, &matrix, &delta);
    }

    let result = face.load_glyph(
        glyph_identifier,
        LoadFlag::RENDER | LoadFlag::NO_HINTING
    );

    let identity_matrix = FtMatrix {
        xx: 1 << 16,
        xy: 0,
        yx: 0,
        yy: 1 << 16,
    };

    let zero_vector = FtVector { x: 0, y: 0 };

    unsafe {
        FT_Set_Transform(freetype_pointer, &identity_matrix, &zero_vector);
    }

    result.map_err(|error| {
        Error::Backend(format!("mask glyph {glyph_identifier}: {error}"))
    })?;

    let slot = face.glyph();
    let bitmap = slot.bitmap();
    let width = bitmap.width() as u32;
    let height = bitmap.rows() as u32;
    let pitch = if height > 0 {
        bitmap.buffer().len() / height as usize
    } else {
        width as usize
    };
    let pitch = pitch.max(width as usize);

    Ok(Mask {
        data: bitmap.buffer().to_vec(),
        width,
        height,
        pitch,
        left: slot.bitmap_left(),
        top: slot.bitmap_top(),
    })
}

fn apply_mask(canvas: &mut Canvas, mask: &Mask) {
    let canvas_width = canvas.width as i32;
    let canvas_height = canvas.height as i32;
    let start_x = mask.left - canvas.bearing_x;
    let start_y = canvas.bearing_y - mask.top;

    for canvas_y in 0..canvas_height {
        for canvas_x in 0..canvas_width {
            let mask_x = canvas_x - start_x;
            let mask_y = canvas_y - start_y;

            let coverage = if mask_x >= 0
                && mask_x < mask.width as i32
                && mask_y >= 0
                && mask_y < mask.height as i32
            {
                mask.data
                    .get(mask_y as usize * mask.pitch + mask_x as usize)
                    .copied()
                    .unwrap_or(0) as u16
            } else {
                0
            };

            let destination_index = ((canvas_y * canvas_width + canvas_x) * 4) as usize;

            if destination_index + 3 < canvas.data.len() {
                canvas.data[destination_index] =
                    (canvas.data[destination_index] as u16 * coverage / 255) as u8;

                canvas.data[destination_index + 1] =
                    (canvas.data[destination_index + 1] as u16 * coverage / 255) as u8;

                canvas.data[destination_index + 2] =
                    (canvas.data[destination_index + 2] as u16 * coverage / 255) as u8;

                canvas.data[destination_index + 3] =
                    (canvas.data[destination_index + 3] as u16 * coverage / 255) as u8;
            }
        }
    }
}

// COLRv0 слой

fn render_v0_layer(
    face: &mut ft::Face,
    glyph_identifier: u32,
    size_pixels: u32,
    color: [u8; 4],
    canvas: &mut Canvas,
) -> Result<()> {
    face.set_pixel_sizes(0, size_pixels)
        .map_err(|error| Error::Backend(format!("v0 set_pixel_sizes: {error}")))?;

    face.load_glyph(glyph_identifier, LoadFlag::RENDER | LoadFlag::NO_HINTING)
        .map_err(|error| Error::Backend(format!("v0 load {glyph_identifier}: {error}")))?;

    let slot = face.glyph();
    let bitmap = slot.bitmap();
    let width = bitmap.width() as u32;
    let height = bitmap.rows() as u32;

    if width == 0 || height == 0 {
        return Ok(());
    }

    let bearing_x = slot.bitmap_left();
    let bearing_y = slot.bitmap_top();
    let buffer = bitmap.buffer();
    let pitch = if height > 0 {
        buffer.len() / height as usize
    } else {
        width as usize
    };
    let pitch = pitch.max(width as usize);

    let [red, green, blue, alpha] = color;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);

    for row in 0..height as usize {
        for column in 0..width as usize {
            let coverage = buffer
                .get(row * pitch + column)
                .copied()
                .unwrap_or(0);

            let glyph_alpha = (coverage as u16 * alpha as u16 / 255) as u8;

            rgba.push((red as u16 * glyph_alpha as u16 / 255) as u8);
            rgba.push((green as u16 * glyph_alpha as u16 / 255) as u8);
            rgba.push((blue as u16 * glyph_alpha as u16 / 255) as u8);
            rgba.push(glyph_alpha);
        }
    }

    canvas.over(
        &rgba,
        bearing_x - canvas.bearing_x,
        canvas.bearing_y - bearing_y,
        width,
        height
    );

    Ok(())
}

// Bitmap fallback

fn bitmap_fallback(face: &mut ft::Face, glyph: &PositionedGlyph) -> Result<CachedGlyph> {
    face.load_glyph(
        glyph.glyph_identifier,
        LoadFlag::COLOR | LoadFlag::RENDER
    )
    .map_err(|error| Error::Backend(format!("bitmap_fallback: {error}")))?;

    let slot = face.glyph();
    let bitmap = slot.bitmap();
    let width = bitmap.width() as u32;
    let height = bitmap.rows() as u32;

    if width == 0 || height == 0 {
        return Ok(CachedGlyph {
            data: vec![],
            width: 0,
            height: 0,
            bearing_x: 0,
            bearing_y: 0,
            is_color: true,
        });
    }

    let buffer = bitmap.buffer();
    let pitch = if height > 0 {
        buffer.len() / height as usize
    } else {
        width as usize * 4
    };
    let pitch = pitch.max(width as usize * 4);

    use ft::bitmap::PixelMode;

    let data = match bitmap.pixel_mode() {
        Ok(PixelMode::Bgra) => {
            let mut pixel_data = Vec::with_capacity((width * height * 4) as usize);

            for row in 0..height as usize {
                let row_start = row * pitch;

                for column in 0..width as usize {
                    let index = row_start + column * 4;

                    if index + 3 >= buffer.len() {
                        break;
                    }

                    pixel_data.extend_from_slice(&[
                        buffer[index + 2],
                        buffer[index + 1],
                        buffer[index],
                        buffer[index + 3]
                    ]);
                }
            }

            pixel_data
        }

        _ => {
            let [red, green, blue, alpha] = glyph.color;
            let mut pixel_data = Vec::with_capacity((width * height * 4) as usize);

            for row in 0..height as usize {
                for column in 0..width as usize {
                    let coverage = buffer
                        .get(row * pitch + column)
                        .copied()
                        .unwrap_or(0);

                    let glyph_alpha = (coverage as u16 * alpha as u16 / 255) as u8;

                    pixel_data.extend_from_slice(&[
                        (red as u16 * glyph_alpha as u16 / 255) as u8,
                        (green as u16 * glyph_alpha as u16 / 255) as u8,
                        (blue as u16 * glyph_alpha as u16 / 255) as u8,
                        glyph_alpha,
                    ]);
                }
            }

            pixel_data
        }
    };

    Ok(CachedGlyph {
        data,
        width,
        height,
        bearing_x: slot.bitmap_left(),
        bearing_y: slot.bitmap_top(),
        is_color: true,
    })
}

// Утилиты

unsafe fn load_palette(freetype_face: *mut u8, foreground: [u8; 4]) -> Result<Vec<FtColor>> {
    let mut palette_pointer: *mut FtColor = std::ptr::null_mut();

    if FT_Palette_Select(freetype_face, 0, &mut palette_pointer) != 0 || palette_pointer.is_null() {
        return Ok(vec![]);
    }

    let foreground_color = FtColor {
        blue: foreground[2],
        green: foreground[1],
        red: foreground[0],
        alpha: foreground[3],
    };

    let _ = FT_Palette_Set_Foreground_Color(freetype_face, foreground_color);

    let mut palette_data: FtPaletteData = std::mem::zeroed();

    if FT_Palette_Data_Get(freetype_face, &mut palette_data) != 0
        || palette_data.number_of_palette_entries == 0
    {
        return Ok(vec![]);
    }

    Ok(
        std::slice::from_raw_parts(
            palette_pointer,
            palette_data.number_of_palette_entries as usize
        ).to_vec()
    )
}

fn palette_entry(palette: &[FtColor], index: u32, foreground: [u8; 4]) -> [u8; 4] {
    if index == PALETTE_FOREGROUND {
        return foreground;
    }

    palette
        .get(index as usize)
        .map(|color| [color.red, color.green, color.blue, color.alpha])
        .unwrap_or([255, 255, 255, 255])
}

fn resolve_color(
    palette: &[FtColor],
    index: u32,
    alpha: FtF2Dot14,
    foreground: [u8; 4]
) -> [u8; 4] {
    let base_color = palette_entry(palette, index, foreground);
    let scale = (alpha as f32 / 16384.0).clamp(0.0, 1.0);

    [
        base_color[0],
        base_color[1],
        base_color[2],
        (base_color[3] as f32 * scale) as u8,
    ]
}

unsafe fn collect_stops(
    freetype_face: *mut u8,
    iterator: FtColorStopIterator,
    palette: &[FtColor],
) -> Vec<(f32, [u8; 4])> {
    let mut stops = Vec::new();
    let mut current_iterator = iterator;

    loop {
        let mut stop: FtColorStop = std::mem::zeroed();

        if FT_Get_Colorline_Stops(freetype_face, &mut stop, &mut current_iterator) == 0 {
            break;
        }

        let t = (stop.stop_offset as f32 / 65536.0).clamp(0.0, 1.0);
        let color = resolve_color(
            palette,
            stop.color.palette_index as u32,
            stop.color.alpha,
            [255, 255, 255, 255],
        );

        stops.push((t, color));
    }

    stops.sort_by(|a, b| {
        a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal)
    });

    stops
}

fn fill_solid(canvas: &mut Canvas, [red, green, blue, alpha]: [u8; 4]) {
    let premultiplied_red = (red as u16 * alpha as u16 / 255) as u8;
    let premultiplied_green = (green as u16 * alpha as u16 / 255) as u8;
    let premultiplied_blue = (blue as u16 * alpha as u16 / 255) as u8;

    let source: Vec<u8> = std::iter::repeat([
        premultiplied_red,
        premultiplied_green,
        premultiplied_blue,
        alpha
    ])
    .take((canvas.width * canvas.height) as usize)
    .flatten()
    .collect();

    canvas.over(&source, 0, 0, canvas.width, canvas.height);
}

// Градиенты используют обратную матрицу трансформации
// Для каждого пикселя холста переводим координату в Font Units,
// затем умножаем на inverse(transform) — получаем координату в
// чистом пространстве градиента без искажений

fn linear_gradient_function(
    canvas: &mut Canvas,
    stops: &[(f32, [u8; 4])],
    point0_x: f32,
    point0_y: f32,
    point1_x: f32,
    point1_y: f32,
    transform: &Transform,
    scale: f32,
) {
    if stops.is_empty() {
        return;
    }

    let delta_x = point1_x - point0_x;
    let delta_y = point1_y - point0_y;
    let length_squared = delta_x * delta_x + delta_y * delta_y;

    if length_squared == 0.0 {
        return;
    }

    let (inverse_xx, inverse_xy, inverse_yx, inverse_yy) = invert_matrix(transform);

    let (width, height) = (canvas.width, canvas.height);
    let mut buffer = vec![0u8; (width * height * 4) as usize];

    for row in 0..height {
        for column in 0..width {
            // Пиксельные координаты на холсте, Y вверх как во FreeType
            let grid_x = canvas.bearing_x as f32 + column as f32;
            let grid_y = canvas.bearing_y as f32 - row as f32;

            // Пиксели → Font Units
            let x_font_units = grid_x / scale;
            let y_font_units = grid_y / scale;

            // Font Units → локальное пространство градиента
            let translated_x = x_font_units - transform.dx;
            let translated_y = y_font_units - transform.dy;

            let local_x = inverse_xx * translated_x + inverse_xy * translated_y;
            let local_y = inverse_yx * translated_x + inverse_yy * translated_y;

            // Проекция на ось градиента
            let t = ((local_x - point0_x) * delta_x + (local_y - point0_y) * delta_y)
                / length_squared;

            let [red, green, blue, alpha] = interpolate_stops(stops, t.clamp(0.0, 1.0));
            let index = ((row * width + column) * 4) as usize;

            buffer[index] = (red as u16 * alpha as u16 / 255) as u8;
            buffer[index + 1] = (green as u16 * alpha as u16 / 255) as u8;
            buffer[index + 2] = (blue as u16 * alpha as u16 / 255) as u8;
            buffer[index + 3] = alpha;
        }
    }

    canvas.over(&buffer, 0, 0, width, height);
}

fn radial_gradient_function(
    canvas: &mut Canvas,
    stops: &[(f32, [u8; 4])],
    center0_x: f32,
    center0_y: f32,
    radius0: f32,
    center1_x: f32,
    center1_y: f32,
    radius1: f32,
    transform: &Transform,
    scale: f32,
) {
    if stops.is_empty() {
        return;
    }

    let (inverse_xx, inverse_xy, inverse_yx, inverse_yy) = invert_matrix(transform);

    let (width, height) = (canvas.width, canvas.height);
    let mut buffer = vec![0u8; (width * height * 4) as usize];

    for row in 0..height {
        for column in 0..width {
            let grid_x = canvas.bearing_x as f32 + column as f32;
            let grid_y = canvas.bearing_y as f32 - row as f32;

            let x_font_units = grid_x / scale;
            let y_font_units = grid_y / scale;

            let translated_x = x_font_units - transform.dx;
            let translated_y = y_font_units - transform.dy;

            let local_x = inverse_xx * translated_x + inverse_xy * translated_y;
            let local_y = inverse_yx * translated_x + inverse_yy * translated_y;

            let delta_x = local_x - center0_x;
            let delta_y = local_y - center0_y;
            let delta_center_x = center1_x - center0_x;
            let delta_center_y = center1_y - center0_y;
            let delta_radius = radius1 - radius0;

            let a_coefficient = delta_center_x * delta_center_x
                + delta_center_y * delta_center_y
                - delta_radius * delta_radius;

            let b_coefficient = -2.0 * (
                delta_x * delta_center_x
                + delta_y * delta_center_y
                + radius0 * delta_radius
            );

            let c_coefficient = delta_x * delta_x + delta_y * delta_y - radius0 * radius0;

            let t = solve_radial(
                a_coefficient,
                b_coefficient,
                c_coefficient,
                radius0,
                delta_radius
            );

            if t >= 0.0 {
                let [red, green, blue, alpha] = interpolate_stops(stops, t.clamp(0.0, 1.0));
                let index = ((row * width + column) * 4) as usize;

                buffer[index] = (red as u16 * alpha as u16 / 255) as u8;
                buffer[index + 1] = (green as u16 * alpha as u16 / 255) as u8;
                buffer[index + 2] = (blue as u16 * alpha as u16 / 255) as u8;
                buffer[index + 3] = alpha;
            }
        }
    }

    canvas.over(&buffer, 0, 0, width, height);
}

// Решает квадратное уравнение для радиального градиента
// Возвращает наибольшее допустимое t (r0 + t*dr >= 0), или -1.0 если нет решения
#[inline]
fn solve_radial(
    a_coefficient: f32,
    b_coefficient: f32,
    c_coefficient: f32,
    radius0: f32,
    delta_radius: f32
) -> f32 {
    if a_coefficient.abs() < 1e-5 {
        if b_coefficient.abs() > 1e-5 {
            -c_coefficient / b_coefficient
        } else {
            -1.0
        }
    } else {
        let discriminant = b_coefficient * b_coefficient - 4.0 * a_coefficient * c_coefficient;

        if discriminant < 0.0 {
            return -1.0;
        }

        let square_root = discriminant.sqrt();
        let t1 = (-b_coefficient + square_root) / (2.0 * a_coefficient);
        let t2 = (-b_coefficient - square_root) / (2.0 * a_coefficient);

        let valid1 = radius0 + t1 * delta_radius >= -1e-4;
        let valid2 = radius0 + t2 * delta_radius >= -1e-4;

        match (valid1, valid2) {
            (true, true) => t1.max(t2),
            (true, false) => t1,
            (false, true) => t2,
            (false, false) => -1.0,
        }
    }
}

// Обращает матрицу 2×2 трансформации без translate
// Возвращает inv_xx, inv_xy, inv_yx, inv_yy
#[inline]
fn invert_matrix(transform: &Transform) -> (f32, f32, f32, f32) {
    let determinant = transform.xx * transform.yy - transform.xy * transform.yx;

    if determinant.abs() > 1e-8 {
        (
            transform.yy / determinant,
            -transform.xy / determinant,
            -transform.yx / determinant,
            transform.xx / determinant
        )
    } else {
        (1.0, 0.0, 0.0, 1.0)
    }
}

fn interpolate_stops(stops: &[(f32, [u8; 4])], t: f32) -> [u8; 4] {
    if stops.len() == 1 {
        return stops[0].1;
    }

    for window in stops.windows(2) {
        let (t0, color0) = window[0];
        let (t1, color1) = window[1];

        if t >= t0 && t <= t1 {
            let factor = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };

            return [
                linear_interpolate(color0[0], color1[0], factor),
                linear_interpolate(color0[1], color1[1], factor),
                linear_interpolate(color0[2], color1[2], factor),
                linear_interpolate(color0[3], color1[3], factor),
            ];
        }
    }

    stops.last().unwrap().1
}

#[inline]
fn linear_interpolate(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t).round() as u8
}

// Тесты

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolate_single_stop() {
        assert_eq!(
            interpolate_stops(&[(0.0, [1u8, 2, 3, 4])], 0.5),
            [1, 2, 3, 4]
        );
    }

    #[test]
    fn interpolate_two_stops() {
        let stops = vec![
            (0.0f32, [0u8, 0, 0, 255]),
            (1.0f32, [255u8, 255, 255, 255]),
        ];

        let result = interpolate_stops(&stops, 0.5);

        assert!(
            result[0] > 100 && result[0] < 160,
            "red={}",
            result[0]
        );
    }

    #[test]
    fn canvas_over_opaque() {
        let mut canvas = Canvas::new(2, 2, 0, 2);

        canvas.over(
            &[
                255, 0, 0, 255,
                255, 0, 0, 255,
                255, 0, 0, 255,
                255, 0, 0, 255
            ],
            0,
            0,
            2,
            2,
        );

        assert_eq!(&canvas.data[0..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn canvas_over_out_of_bounds() {
        let mut canvas = Canvas::new(4, 4, 0, 4);

        canvas.over(&[255u8; 16], 100, 100, 2, 2);
    }

    #[test]
    fn palette_entry_foreground() {
        assert_eq!(
            palette_entry(&[], PALETTE_FOREGROUND, [1, 2, 3, 4]),
            [1, 2, 3, 4]
        );
    }

    #[test]
    fn palette_entry_out_of_bounds() {
        assert_eq!(
            palette_entry(&[], 5, [0, 0, 0, 255]),
            [255, 255, 255, 255]
        );
    }

    #[test]
    fn linear_interpolate_values() {
        assert_eq!(linear_interpolate(0, 255, 0.0), 0);
        assert_eq!(linear_interpolate(0, 255, 1.0), 255);
        assert_eq!(linear_interpolate(100, 200, 0.5), 150);
    }

    #[test]
    fn transform_identity() {
        let transform = Transform::identity();
        let (x, y) = transform.apply(10.0, 20.0);

        assert_eq!(x, 10.0);
        assert_eq!(y, 20.0);
    }

    #[test]
    fn transform_scale() {
        let transform = Transform {
            xx: 2.0,
            xy: 0.0,
            yx: 0.0,
            yy: 2.0,
            dx: 0.0,
            dy: 0.0,
        };

        let (x, y) = transform.apply(3.0, 4.0);

        assert_eq!(x, 6.0);
        assert_eq!(y, 8.0);
        assert!((transform.scale_factor() - 2.0).abs() < 0.001);
    }
}
