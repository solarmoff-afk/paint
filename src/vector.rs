// Часть проекта Paint с открытым исходным кодом
// Лицензия EPL 2.0, подробнее в файле LICENSE. Copyright (c) 2026 MoonWalk

use crate::backend::{BooleanOp, FillRule, LineCap, LineJoin, PathCommand, RasterBackend, VectorPath};
use crate::error::{Error, Result};
use crate::layout::paragraph::PositionedGlyph;
use image::RgbaImage;
use tiny_skia::{
    BlendMode, Color, FillRule as SkFillRule, LineCap as SkLineCap, LineJoin as SkLineJoin,
    Paint, Path as SkPath, PathBuilder, Pixmap, PixmapPaint, Stroke, Transform,
};

// Растеризация векторных путей и булевых операций через tiny-skia
// Реализует VectorBackend который умеет рисовать пути с fill/stroke
// (Bezier, LineTo, QuadTo, CubicTo) и выполнять булевы операции:
// Union, Intersect, Difference, Xor, а также экспортировать результат в PNG
//
// Бэкенд растеризации на основе tiny-skia
// Рисует векторные пути (fill + stroke) и выполняет булевы операции над
// фигурами, поддерживает Bézier-кривые (Quad и Cubic)
//
// Пример:
// let mut context = Context::new();
// let backend = VectorBackend::new();
// let mut canvas = context.create_canvas(400, 400, backend);
// canvas.clear(255, 255, 255, 255);
//
// let circle = VectorPath::circle(200.0, 200.0, 80.0)
//     .fill(70, 130, 255, 200);
//
// let rectangle = VectorPath::rect(150.0, 150.0, 180.0, 100.0)
//     .fill(255, 80, 80, 200);
//
// canvas.draw_boolean_op(circle, rectangle, BooleanOp::Intersect).unwrap();
// canvas.into_image().save("vector_output.png").unwrap();

#[derive(Debug, Clone, Default)]
pub struct VectorBackend;

impl VectorBackend {
    pub fn new() -> Self {
        Self
    }
}

impl RasterBackend for VectorBackend {
    fn create_image(&self, width: u32, height: u32) -> RgbaImage {
        RgbaImage::new(width, height)
    }

    fn render_glyph(&self, _image: &mut RgbaImage, _glyph: &PositionedGlyph) -> Result<()> {
        // VectorBackend не растеризует шрифты, для этого нужен FreeTypeBackend
        Ok(())
    }

    fn render_path(&self, image: &mut RgbaImage, path: &VectorPath) -> Result<()> {
        let (_width, _height) = (image.width(), image.height());
        let mut pixmap = rgba_to_pixmap(image);

        let skia_path = build_skia_path(path)?;

        if let Some(color) = path.fill_color {
            let mut paint = make_paint(color);
            paint.anti_alias = true;
            paint.blend_mode = BlendMode::SourceOver;
            let fill_type = to_fill_type(path.fill_rule);
            
            pixmap.fill_path(
                &skia_path,
                &paint,
                fill_type,
                Transform::identity(),
                None
            );
        }

        if let Some(width) = path.stroke_width {
            if let Some(color) = path.stroke_color {
                let mut paint = make_paint(color);
                paint.anti_alias = true;
                paint.blend_mode = BlendMode::SourceOver;
                
                let mut stroke = Stroke {
                    width,
                    ..Default::default()
                };
                
                stroke.line_cap = to_line_cap(path.line_cap);
                stroke.line_join = to_line_join(path.line_join);
                
                pixmap.stroke_path(
                    &skia_path,
                    &paint,
                    &stroke,
                    Transform::identity(),
                    None
                );
            }
        }

        pixmap_to_rgba(pixmap, image);
        
        Ok(())
    }

    fn render_boolean_op(
        &self,
        image: &mut RgbaImage,
        path_a: &VectorPath,
        path_b: &VectorPath,
        operation: BooleanOp,
    ) -> Result<()> {
        let (_width, _height) = (image.width(), image.height());

        match operation {
            BooleanOp::Union => render_union(image, path_a, path_b),
            BooleanOp::Intersect => render_intersect(image, path_a, path_b),
            BooleanOp::Difference => render_difference(image, path_a, path_b),
            BooleanOp::Xor => render_xor(image, path_a, path_b),
        }
    }
}

// Булевы операции
// tiny-skia не имеет встроенных path boolean ops, это есть в skia но не
// в tiny-skia, реализуем через попиксельную маску: растеризуем каждую
// фигуру в отдельный alpha-буфер, комбинируем маски по нужному правилу
// и красим результирующую маску в цвет

fn render_union(
    image: &mut RgbaImage,
    path_a: &VectorPath,
    path_b: &VectorPath
) -> Result<()> {
    let color_a = path_a.fill_color.unwrap_or([128, 128, 128, 255]);
    let color_b = path_b.fill_color.unwrap_or([128, 128, 128, 255]);

    let mut pixmap = rgba_to_pixmap(image);

    if path_a.fill_color.is_some() {
        let skia_path_a = build_skia_path(path_a)?;
        let mut paint = make_paint(color_a);
        paint.anti_alias = true;
        paint.blend_mode = BlendMode::SourceOver;
        
        pixmap.fill_path(
            &skia_path_a,
            &paint,
            to_fill_type(path_a.fill_rule),
            Transform::identity(),
            None
        );
    }
    
    if path_b.fill_color.is_some() {
        let skia_path_b = build_skia_path(path_b)?;
        let mut paint = make_paint(color_b);
        paint.anti_alias = true;
        paint.blend_mode = BlendMode::SourceOver;
        
        pixmap.fill_path(
            &skia_path_b,
            &paint,
            to_fill_type(path_b.fill_rule),
            Transform::identity(),
            None
        );
    }

    draw_strokes(&mut pixmap, path_a, path_b)?;
    
    pixmap_to_rgba(pixmap, image);
    
    Ok(())
}

fn render_intersect(
    image: &mut RgbaImage,
    path_a: &VectorPath,
    path_b: &VectorPath
) -> Result<()> {
    let (width, height) = (image.width(), image.height());

    let mask_a = rasterize_alpha(path_a, width, height)?;
    let mask_b = rasterize_alpha(path_b, width, height)?;

    let color_a = path_a.fill_color.unwrap_or([128, 128, 128, 255]);
    
    let mut buffer = Pixmap::new(width, height)
        .ok_or_else(|| Error::Backend("Pixmap allocation failed".into()))?;
        
    let data = buffer.data_mut();
    
    for index in 0..(width * height) as usize {
        let alpha_a = mask_a[index] as f32 / 255.0;
        let alpha_b = mask_b[index] as f32 / 255.0;
        let alpha = (alpha_a.min(alpha_b) * 255.0).round() as u8;
        
        if alpha > 0 {
            let alpha_factor = alpha as f32 / 255.0;
            
            data[index * 4] = (color_a[0] as f32 * alpha_factor).round() as u8;
            data[index * 4 + 1] = (color_a[1] as f32 * alpha_factor).round() as u8;
            data[index * 4 + 2] = (color_a[2] as f32 * alpha_factor).round() as u8;
            data[index * 4 + 3] = alpha;
        }
    }

    let mut pixmap = rgba_to_pixmap(image);
    let pixmap_paint = PixmapPaint::default();
    
    pixmap.draw_pixmap(
        0,
        0,
        buffer.as_ref(),
        &pixmap_paint,
        Transform::identity(),
        None
    );

    draw_strokes(&mut pixmap, path_a, path_b)?;
    
    pixmap_to_rgba(pixmap, image);
    
    Ok(())
}

fn render_difference(
    image: &mut RgbaImage,
    path_a: &VectorPath,
    path_b: &VectorPath
) -> Result<()> {
    let (width, height) = (image.width(), image.height());

    let mask_a = rasterize_alpha(path_a, width, height)?;
    let mask_b = rasterize_alpha(path_b, width, height)?;

    let color_a = path_a.fill_color.unwrap_or([128, 128, 128, 255]);
    
    let mut buffer = Pixmap::new(width, height)
        .ok_or_else(|| Error::Backend("Pixmap allocation failed".into()))?;
        
    let data = buffer.data_mut();
    
    for index in 0..(width * height) as usize {
        let alpha_a = mask_a[index] as f32 / 255.0;
        let alpha_b = mask_b[index] as f32 / 255.0;
        let alpha = (alpha_a * (1.0 - alpha_b) * 255.0).round() as u8;
        
        if alpha > 0 {
            let alpha_factor = alpha as f32 / 255.0;
            
            data[index * 4] = (color_a[0] as f32 * alpha_factor).round() as u8;
            data[index * 4 + 1] = (color_a[1] as f32 * alpha_factor).round() as u8;
            data[index * 4 + 2] = (color_a[2] as f32 * alpha_factor).round() as u8;
            data[index * 4 + 3] = alpha;
        }
    }

    let mut pixmap = rgba_to_pixmap(image);
    let pixmap_paint = PixmapPaint::default();
    
    pixmap.draw_pixmap(
        0,
        0,
        buffer.as_ref(),
        &pixmap_paint,
        Transform::identity(),
        None
    );

    draw_strokes(&mut pixmap, path_a, path_b)?;
    
    pixmap_to_rgba(pixmap, image);
    
    Ok(())
}

fn render_xor(
    image: &mut RgbaImage,
    path_a: &VectorPath,
    path_b: &VectorPath
) -> Result<()> {
    let (width, height) = (image.width(), image.height());

    let mask_a = rasterize_alpha(path_a, width, height)?;
    let mask_b = rasterize_alpha(path_b, width, height)?;

    let color_a = path_a.fill_color.unwrap_or([128, 128, 128, 255]);
    let color_b = path_b.fill_color.unwrap_or([128, 128, 128, 255]);
    
    let mut buffer = Pixmap::new(width, height)
        .ok_or_else(|| Error::Backend("Pixmap allocation failed".into()))?;
        
    let data = buffer.data_mut();
    
    for index in 0..(width * height) as usize {
        let alpha_a = mask_a[index] as f32 / 255.0;
        let alpha_b = mask_b[index] as f32 / 255.0;
        
        let weight_a = alpha_a * (1.0 - alpha_b);
        let weight_b = alpha_b * (1.0 - alpha_a);
        let total_weight = weight_a + weight_b;
        
        if total_weight > 0.001 {
            let red = (color_a[0] as f32 * weight_a + color_b[0] as f32 * weight_b) / total_weight;
            let green = (color_a[1] as f32 * weight_a + color_b[1] as f32 * weight_b) / total_weight;
            let blue = (color_a[2] as f32 * weight_a + color_b[2] as f32 * weight_b) / total_weight;
            
            let alpha = (total_weight * 255.0).round().min(255.0) as u8;
            let alpha_factor = alpha as f32 / 255.0;
            
            data[index * 4] = (red * alpha_factor).round() as u8;
            data[index * 4 + 1] = (green * alpha_factor).round() as u8;
            data[index * 4 + 2] = (blue * alpha_factor).round() as u8;
            data[index * 4 + 3] = alpha;
        }
    }

    let mut pixmap = rgba_to_pixmap(image);
    let pixmap_paint = PixmapPaint::default();
    
    pixmap.draw_pixmap(
        0,
        0,
        buffer.as_ref(),
        &pixmap_paint,
        Transform::identity(),
        None
    );

    draw_strokes(&mut pixmap, path_a, path_b)?;
    
    pixmap_to_rgba(pixmap, image);
    
    Ok(())
}

// Рисует обводки обоих путей поверх результата если заданы
fn draw_strokes(
    pixmap: &mut Pixmap,
    path_a: &VectorPath,
    path_b: &VectorPath
) -> Result<()> {
    for path in &[path_a, path_b] {
        if let Some(width) = path.stroke_width {
            if let Some(color) = path.stroke_color {
                let skia_path = build_skia_path(path)?;
                
                let mut paint = make_paint(color);
                paint.anti_alias = true;
                paint.blend_mode = BlendMode::SourceOver;
                
                let mut stroke = Stroke {
                    width,
                    ..Default::default()
                };
                
                stroke.line_cap = to_line_cap(path.line_cap);
                stroke.line_join = to_line_join(path.line_join);
                
                pixmap.stroke_path(
                    &skia_path,
                    &paint,
                    &stroke,
                    Transform::identity(),
                    None
                );
            }
        }
    }
    
    Ok(())
}

// Конвертация типов

fn build_skia_path(path: &VectorPath) -> Result<SkPath> {
    let mut path_builder = PathBuilder::new();
    
    for command in &path.commands {
        match *command {
            PathCommand::MoveTo { x, y } => {
                path_builder.move_to(x, y);
            }
            
            PathCommand::LineTo { x, y } => {
                path_builder.line_to(x, y);
            }
            
            PathCommand::QuadTo { control_x, control_y, x, y } => {
                path_builder.quad_to(control_x, control_y, x, y);
            }
            
            PathCommand::CubicTo { control1_x, control1_y, control2_x, control2_y, x, y } => {
                path_builder.cubic_to(control1_x, control1_y, control2_x, control2_y, x, y);
            }
            
            PathCommand::Close => {
                path_builder.close();
            }
        }
    }
    
    path_builder.finish()
        .ok_or_else(|| Error::Backend("Empty or invalid path".into()))
}

fn make_paint(color: [u8; 4]) -> Paint<'static> {
    let mut paint = Paint::default();
    
    paint.set_color(Color::from_rgba8(
        color[0],
        color[1],
        color[2],
        color[3]
    ));
    
    paint.anti_alias = true;
    paint
}

fn to_fill_type(rule: FillRule) -> SkFillRule {
    match rule {
        FillRule::NonZero => SkFillRule::Winding,
        FillRule::EvenOdd => SkFillRule::EvenOdd,
    }
}

fn to_line_cap(cap: LineCap) -> SkLineCap {
    match cap {
        LineCap::Butt => SkLineCap::Butt,
        LineCap::Round => SkLineCap::Round,
        LineCap::Square => SkLineCap::Square,
    }
}

fn to_line_join(join: LineJoin) -> SkLineJoin {
    match join {
        LineJoin::Miter => SkLineJoin::Miter,
        LineJoin::Round => SkLineJoin::Round,
        LineJoin::Bevel => SkLineJoin::Bevel,
    }
}

// Буферы: RgbaImage ↔ Pixmap

fn rgba_to_pixmap(image: &RgbaImage) -> Pixmap {
    let (width, height) = (image.width(), image.height());
    let mut pixmap = Pixmap::new(width, height).expect("pixmap allocation failed");
    
    let raw_data = image.as_raw();
    let pixmap_data = pixmap.data_mut();
    
    for (index, chunk) in raw_data.chunks_exact(4).enumerate() {
        let [red, green, blue, alpha] = [chunk[0], chunk[1], chunk[2], chunk[3]];
        
        let alpha_factor = alpha as f32 / 255.0;
        
        pixmap_data[index * 4] = (red as f32 * alpha_factor).round() as u8;
        pixmap_data[index * 4 + 1] = (green as f32 * alpha_factor).round() as u8;
        pixmap_data[index * 4 + 2] = (blue as f32 * alpha_factor).round() as u8;
        pixmap_data[index * 4 + 3] = alpha;
    }
    
    pixmap
}

fn pixmap_to_rgba(pixmap: Pixmap, image: &mut RgbaImage) {
    let pixmap_data = pixmap.data();
    let raw_data = image.as_mut();
    
    for (index, chunk) in pixmap_data.chunks_exact(4).enumerate() {
        let [red, green, blue, alpha] = [chunk[0], chunk[1], chunk[2], chunk[3]];
        
        if alpha == 0 {
            raw_data[index * 4] = 0;
            raw_data[index * 4 + 1] = 0;
            raw_data[index * 4 + 2] = 0;
            raw_data[index * 4 + 3] = 0;
        } else {
            let inverse_factor = 255.0 / alpha as f32;
            
            raw_data[index * 4] = (red as f32 * inverse_factor).round().min(255.0) as u8;
            raw_data[index * 4 + 1] = (green as f32 * inverse_factor).round().min(255.0) as u8;
            raw_data[index * 4 + 2] = (blue as f32 * inverse_factor).round().min(255.0) as u8;
            raw_data[index * 4 + 3] = alpha;
        }
    }
}

// Растеризует путь в alpha-маску от 0 до 255 per pixel
fn rasterize_alpha(
    path: &VectorPath,
    width: u32,
    height: u32
) -> Result<Vec<u8>> {
    let mut pixmap = Pixmap::new(width, height)
        .ok_or_else(|| Error::Backend("Pixmap allocation failed".into()))?;
        
    let skia_path = build_skia_path(path)?;
    
    let mut paint = make_paint([255, 255, 255, 255]);
    paint.anti_alias = true;
    
    pixmap.fill_path(
        &skia_path,
        &paint,
        to_fill_type(path.fill_rule),
        Transform::identity(),
        None
    );
    
    Ok(pixmap.data()
        .chunks_exact(4)
        .map(|chunk| chunk[3])
        .collect()
    )
}

// Вспомогательные конструкторы фигур на VectorPath

impl VectorPath {
    // Прямоугольник
    pub fn rect(x: f32, y: f32, width: f32, height: f32) -> Self {
        VectorPath::new()
            .move_to(x, y)
            .line_to(x + width, y)
            .line_to(x + width, y + height)
            .line_to(x, y + height)
            .close()
    }

    // Прямоугольник со скруглёнными углами, radius это радиус
    pub fn rounded_rect(
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32
    ) -> Self {
        let radius = radius
            .min(width / 2.0)
            .min(height / 2.0);
            
        let k = 0.5523 * radius;
        
        VectorPath::new()
            .move_to(x + radius, y)
            .line_to(x + width - radius, y)
            .cubic_to(
                x + width - radius + k,
                y,
                x + width,
                y + radius - k,
                x + width,
                y + radius
            )
            .line_to(x + width, y + height - radius)
            .cubic_to(
                x + width,
                y + height - radius + k,
                x + width - radius + k,
                y + height,
                x + width - radius,
                y + height
            )
            .line_to(x + radius, y + height)
            .cubic_to(
                x + radius - k,
                y + height,
                x,
                y + height - radius + k,
                x,
                y + height - radius
            )
            .line_to(x, y + radius)
            .cubic_to(
                x,
                y + radius - k,
                x + radius - k,
                y,
                x + radius,
                y
            )
            .close()
    }

    // Эллипс или круг
    pub fn ellipse(center_x: f32, center_y: f32, radius_x: f32, radius_y: f32) -> Self {
        let k = 0.5523;
        let (kx, ky) = (radius_x * k, radius_y * k);
        
        VectorPath::new()
            .move_to(center_x + radius_x, center_y)
            .cubic_to(
                center_x + radius_x,
                center_y - ky,
                center_x + kx,
                center_y - radius_y,
                center_x,
                center_y - radius_y
            )
            .cubic_to(
                center_x - kx,
                center_y - radius_y,
                center_x - radius_x,
                center_y - ky,
                center_x - radius_x,
                center_y
            )
            .cubic_to(
                center_x - radius_x,
                center_y + ky,
                center_x - kx,
                center_y + radius_y,
                center_x,
                center_y + radius_y
            )
            .cubic_to(
                center_x + kx,
                center_y + radius_y,
                center_x + radius_x,
                center_y + ky,
                center_x + radius_x,
                center_y
            )
            .close()
    }

    // Круг, radius_x и radius_y равны
    pub fn circle(center_x: f32, center_y: f32, radius: f32) -> Self {
        Self::ellipse(center_x, center_y, radius, radius)
    }

    // Правильный n-угольник
    pub fn polygon(center_x: f32, center_y: f32, radius: f32, sides: u32) -> Self {
        let mut path = VectorPath::new();
        let sides = sides.max(3);
        
        for index in 0..sides {
            let angle = std::f32::consts::TAU * index as f32 / sides as f32
                - std::f32::consts::FRAC_PI_2;
                
            let point_x = center_x + radius * angle.cos();
            let point_y = center_y + radius * angle.sin();
            
            if index == 0 {
                path = path.move_to(point_x, point_y);
            } else {
                path = path.line_to(point_x, point_y);
            }
        }
        
        path.close()
    }

    // Звезда с points лучами
    pub fn star(
        center_x: f32,
        center_y: f32,
        radius_outer: f32,
        radius_inner: f32,
        points: u32
    ) -> Self {
        let mut path = VectorPath::new();
        let points = points.max(3);
        
        let step = std::f32::consts::TAU / points as f32;
        let offset = -std::f32::consts::FRAC_PI_2;
        
        for index in 0..points {
            let angle_outer = offset + step * index as f32;
            let angle_inner = angle_outer + step / 2.0;
            
            let outer_x = center_x + radius_outer * angle_outer.cos();
            let outer_y = center_y + radius_outer * angle_outer.sin();
            
            let inner_x = center_x + radius_inner * angle_inner.cos();
            let inner_y = center_y + radius_inner * angle_inner.sin();
            
            if index == 0 {
                path = path.move_to(outer_x, outer_y);
            } else {
                path = path.line_to(outer_x, outer_y);
            }
            
            path = path.line_to(inner_x, inner_y);
        }
        
        path.close()
    }
}

// Тесты

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{BooleanOp, VectorPath};

    fn backend() -> VectorBackend {
        VectorBackend::new()
    }

    #[test]
    fn render_rect_fill() {
        let backend = backend();
        let mut image = backend.create_image(100, 100);
        
        let path = VectorPath::rect(10.0, 10.0, 80.0, 80.0)
            .fill(255, 0, 0, 255);
            
        backend.render_path(&mut image, &path).unwrap();
        
        let pixel = image.get_pixel(50, 50);
        
        assert_eq!(pixel[0], 255, "Red component should be 255");
        assert_eq!(pixel[3], 255, "Alpha component should be 255");
    }

    #[test]
    fn render_circle_fill() {
        let backend = backend();
        let mut image = backend.create_image(100, 100);
        
        let path = VectorPath::circle(50.0, 50.0, 30.0)
            .fill(0, 0, 255, 255);
            
        backend.render_path(&mut image, &path).unwrap();
        
        let pixel = image.get_pixel(50, 50);
        
        assert!(pixel[2] > 200, "Center of circle should be blue");
    }

    #[test]
    fn render_stroke_only() {
        let backend = backend();
        let mut image = backend.create_image(100, 100);
        
        let path = VectorPath::rect(10.0, 10.0, 80.0, 80.0)
            .no_fill()
            .stroke(3.0, 0, 0, 0, 255);
            
        backend.render_path(&mut image, &path).unwrap();
        
        let center = image.get_pixel(50, 50);
        
        assert_eq!(center[3], 0, "Center without fill should be transparent");
    }

    #[test]
    fn boolean_union_covers_both() {
        let backend = backend();
        let mut image = backend.create_image(200, 100);
        
        let path_a = VectorPath::rect(10.0, 10.0, 60.0, 80.0)
            .fill(255, 0, 0, 255);
            
        let path_b = VectorPath::rect(130.0, 10.0, 60.0, 80.0)
            .fill(0, 0, 255, 255);
            
        backend.render_boolean_op(
            &mut image,
            &path_a,
            &path_b,
            BooleanOp::Union
        ).unwrap();
        
        let left_pixel = image.get_pixel(40, 50);
        let right_pixel = image.get_pixel(160, 50);
        
        assert!(left_pixel[0] > 200, "Left rectangle should be red");
        assert!(right_pixel[2] > 200, "Right rectangle should be blue");
    }

    #[test]
    fn boolean_intersect_only_overlap() {
        let backend = backend();
        let mut image = backend.create_image(200, 100);
        
        let path_a = VectorPath::rect(0.0, 0.0, 120.0, 100.0)
            .fill(255, 0, 0, 255);
            
        let path_b = VectorPath::rect(80.0, 0.0, 120.0, 100.0)
            .fill(0, 255, 0, 255);
            
        backend.render_boolean_op(
            &mut image,
            &path_a,
            &path_b,
            BooleanOp::Intersect
        ).unwrap();
        
        let overlap_pixel = image.get_pixel(100, 50);
        let non_overlap_pixel = image.get_pixel(30, 50);
        
        assert!(overlap_pixel[3] > 200, "Overlap zone should be opaque");
        assert_eq!(non_overlap_pixel[3], 0, "Non-overlap zone should be transparent");
    }

    #[test]
    fn boolean_difference_removes_b() {
        let backend = backend();
        let mut image = backend.create_image(200, 100);
        
        let path_a = VectorPath::rect(0.0, 0.0, 200.0, 100.0)
            .fill(255, 0, 0, 255);
        
        let path_b = VectorPath::rect(80.0, 0.0, 120.0, 100.0)
            .fill(0, 255, 0, 255);
        
        backend.render_boolean_op(
            &mut image,
            &path_a,
            &path_b,
            BooleanOp::Difference
        ).unwrap();
        
        let left_pixel = image.get_pixel(30, 50);
        let cut_pixel = image.get_pixel(150, 50);
        
        assert!(left_pixel[0] > 200 && left_pixel[3] > 200, "Left part should be red");
        assert_eq!(cut_pixel[3], 0, "Cut zone should be transparent");
    }

    #[test]
    fn boolean_xor_excludes_overlap() {
        let backend = backend();
        let mut image = backend.create_image(200, 100);
        
        let path_a = VectorPath::rect(0.0, 0.0, 120.0, 100.0)
            .fill(255, 0, 0, 200);
            
        let path_b = VectorPath::rect(80.0, 0.0, 120.0, 100.0)
            .fill(0, 0, 255, 200);
            
        backend.render_boolean_op(
            &mut image,
            &path_a,
            &path_b,
            BooleanOp::Xor
        ).unwrap();
        
        let overlap_pixel = image.get_pixel(100, 50);
        let left_pixel = image.get_pixel(30, 50);
        
        assert!(
            overlap_pixel[3] < left_pixel[3],
            "Overlap should be less opaque than left part"
        );
    }

    #[test]
    fn shapes_polygon() {
        let path = VectorPath::polygon(50.0, 50.0, 30.0, 6);
        
        assert_eq!(path.commands.len(), 7);
    }

    #[test]
    fn shapes_star() {
        let path = VectorPath::star(50.0, 50.0, 40.0, 20.0, 5);
        
        assert!(path.commands.len() > 5);
    }

    #[test]
    fn rounded_rect_cubic() {
        let path = VectorPath::rounded_rect(0.0, 0.0, 100.0, 100.0, 10.0);
        
        let has_cubic = path.commands
            .iter()
            .any(|command| matches!(command, PathCommand::CubicTo { .. }));
            
        assert!(has_cubic, "Rounded rectangle should use CubicTo");
    }

    #[test]
    fn export_vector_output() {
        let backend = backend();
        let mut image = backend.create_image(600, 480);
        
        for pixel in image.pixels_mut() {
            *pixel = image::Rgba([255, 255, 255, 255]);
        }

        let circle = VectorPath::circle(150.0, 150.0, 80.0)
            .fill(70, 130, 255, 200);
            
        let square = VectorPath::rect(100.0, 100.0, 100.0, 100.0)
            .fill(255, 80, 80, 200);
            
        backend.render_boolean_op(
            &mut image,
            &circle,
            &square,
            BooleanOp::Xor
        ).unwrap();

        let star = VectorPath::star(400.0, 150.0, 80.0, 35.0, 5)
            .fill(255, 200, 0, 230)
            .stroke(2.0, 180, 120, 0, 255);
            
        backend.render_path(&mut image, &star).unwrap();

        let hexagon = VectorPath::polygon(150.0, 350.0, 70.0, 6)
            .fill(0, 180, 120, 200)
            .stroke(3.0, 0, 100, 80, 255);
            
        let inner_circle = VectorPath::circle(150.0, 350.0, 35.0)
            .fill(0, 80, 60, 180);
            
        backend.render_boolean_op(
            &mut image,
            &hexagon,
            &inner_circle,
            BooleanOp::Difference
        ).unwrap();

        let rounded_rectangle = VectorPath::rounded_rect(300.0, 260.0, 200.0, 150.0, 20.0)
            .fill(180, 80, 220, 200)
            .stroke(2.5, 120, 40, 180, 255);
            
        backend.render_path(&mut image, &rounded_rectangle).unwrap();

        std::fs::create_dir_all("output").ok();
        
        image
            .save("output/test_vector.png")
            .expect("Failed to save vector_output.png");
            
        assert!(
            std::fs::metadata("target/vector_output.png")
                .unwrap()
                .len() > 1000
        );
    }
}
