// Часть проекта Paint с открытым исход кодом
// Лицензия EPL 2.0, подробнее в файле LICENSE. Copyright (c) 2026 MoonWalk

pub mod backend;
pub mod error;
pub mod freetype;
pub mod layout;
pub mod vector;

pub use backend::{BooleanOp, DebugBackend, RasterBackend, VectorPath};
pub use error::{Error, Result};
pub use freetype::{FreeTypeBackend, FreeTypeConfig, Hinting, RenderMode};
pub use vector::VectorBackend;
pub use layout::{
    LayoutEngineConfig,
    ParagraphLayout,
    PositionedGlyph,
    font_store::FontId,
    span::{FontStyle, FontWeight, Span, SpanStyle, TextAlign},
};

use layout::LayoutEngine;

// Главный контекст для работы с текстом и графикой, содержит движок
// лайаута и управляет шрифтами
pub struct Context {
    engine: LayoutEngine,
}

impl Context {
    // Создаёт новый контекст с базовыми настройками
    pub fn new() -> Self {
        Self {
            engine: LayoutEngine::new()
        }
    }
    
    // Создаёт контекст с указанным масштабом, scale это коэффициент
    // масштабирования для всех шрифтов
    pub fn with_scale(scale: f32) -> Self {
        Self {
            engine: LayoutEngine::with_scale(scale)
        }
    }
    
    // Создаёт контекст с полной конфигурацией движка лайаута, позволяет
    // настроить кеширование и другие параметры
    pub fn with_config(scale: f32, configuration: LayoutEngineConfig) -> Self {
        Self {
            engine: LayoutEngine::with_config(scale, configuration)
        }
    }
    
    // Загружает шрифт из файла и возвращает его идентификатор, path это
    // путь к файлу шрифта (ttf, otf и другие форматы)
    pub fn load_font(&mut self, path: impl AsRef<std::path::Path>) -> Result<FontId> {
        self.engine.load_font(path)
    }

    // Загружает шрифт из байтового буфера и возвращает его идентификатор,
    // data это байтовый буфер шрифта (ttf, otf и другие форматы)
    pub fn load_font_from_bytes(&mut self, data: Vec<u8>) -> Result<FontId> {
        self.engine.load_font_from_bytes(data)
    }
    
    // Очищает все кеши движка лайаута, полезно при смене шрифтов или для
    // освобождения памяти
    pub fn invalidate_caches(&mut self) {
        self.engine.invalidate_caches();
    }
    
    // Создаёт новый канвас для рисования, width и height это размеры
    // в пикселях, backend отвечает за рендеринг глифов и путей
    pub fn create_canvas<B: RasterBackend>(
        &mut self,
        width: u32,
        height: u32,
        backend: B
    ) -> Canvas<B> {
        let image = backend.create_image(width, height);
        
        Canvas {
            engine: &mut self.engine,
            image: image,
            backend: backend,
            width: width,
            height: height,
        }
    }
}

impl Default for Context {
    fn default() -> Self {
        Self::new()
    }
}

// Канвас для рисования текста и векторной графики, хранит ссылку на
// движок лайаута и само изображение
pub struct Canvas<'canvas_lifetime, B: RasterBackend> {
    engine: &'canvas_lifetime mut LayoutEngine,
    image: image::RgbaImage,
    backend: B,
    width: u32,
    height: u32,
}

impl<'canvas_lifetime, B: RasterBackend> Canvas<'canvas_lifetime, B> {
    // Очищает весь канвас одним цветом, red green blue alpha это компоненты
    // цвета от 0 до 255
    pub fn clear(&mut self, red: u8, green: u8, blue: u8, alpha: u8) {
        let pixel = image::Rgba([red, green, blue, alpha]);
        
        for pixel_pointer in self.image.pixels_mut() {
            *pixel_pointer = pixel;
        }
    }

    // Рисует текст на канвасе, принимает массив спанов с настройками
    // position_x position_y это координаты начала текста, max_width
    // ограничивает ширину с переносом строк, alignment определяет
    // выравнивание
    pub fn draw_text(
        &mut self,
        spans: &[Span],
        position_x: f32,
        position_y: f32,
        max_width: Option<f32>,
        alignment: TextAlign,
    ) -> Result<ParagraphLayout> {
        let layout = self.engine.layout_paragraph(
            spans,
            max_width,
            alignment
        )?;
        
        for glyph in layout.glyphs() {
            let shifted_glyph = PositionedGlyph {
                glyph_identifier: glyph.glyph_identifier,
                x: glyph.x + position_x,
                y: glyph.y + position_y,
                font: glyph.font.clone(),
                ascender: glyph.ascender,
                size: glyph.size,
                color: glyph.color,
                advance: glyph.advance,
                codepoint: glyph.codepoint,
                is_emoji: glyph.is_emoji,
                style_index: glyph.style_index,
            };

            self.backend.render_glyph(
                &mut self.image,
                &shifted_glyph
            )?;
        }

        let repositioned_glyphs = layout.glyphs
            .into_iter()
            .map(|mut glyph| {
                glyph.x += position_x;
                glyph.y += position_y;
                
                glyph
            })
            .collect();

        Ok(ParagraphLayout {
            glyphs: repositioned_glyphs,
            metrics: layout.metrics,
            alignment: layout.alignment,
            max_width: layout.max_width,
        })
    }

    // Рисует векторный путь, path это замкнутый или открытый контур
    // с заливкой или обводкой
    pub fn draw_path(&mut self, path: VectorPath) -> Result<()> {
        self.backend.render_path(
            &mut self.image,
            &path
        )
    }
    
    // Применяет булеву операцию к двум путям, path_a и path_b это исходные
    // пути, operation определяет операцию (объединение, вычитание,
    // пересечение)
    pub fn draw_boolean_op(
        &mut self,
        path_a: VectorPath,
        path_b: VectorPath,
        operation: BooleanOp
    ) -> Result<()> {
        self.backend.render_boolean_op(
            &mut self.image,
            &path_a,
            &path_b,
            operation
        )
    }
    
    // Возвращает ширину канваса в пикселях
    pub fn width(&self) -> u32 {
        self.width
    }
    
    // Возвращает высоту канваса в пикселях
    pub fn height(&self) -> u32 {
        self.height
    }
    
    // Возвращает ссылку на внутреннее изображение
    pub fn image(&self) -> &image::RgbaImage {
        &self.image
    }
    
    // Забирает внутреннее изображение, потребляя канвас
    pub fn into_image(self) -> image::RgbaImage {
        self.image
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_dimensions() {
        let mut context = Context::new();
        let canvas = context.create_canvas(320, 240, DebugBackend::new());
        
        assert_eq!(canvas.width(), 320);
        assert_eq!(canvas.height(), 240);
    }

    #[test]
    fn canvas_clear() {
        let mut context = Context::new();
        let mut canvas = context.create_canvas(4, 4, DebugBackend::new());
        
        canvas.clear(128, 64, 32, 255);
        
        assert!(
            canvas
                .image()
                .pixels()
                .all(|pixel| *pixel == image::Rgba([128, 64, 32, 255]))
        );
    }

    #[test]
    fn draw_text_empty() {
        let mut context = Context::new();
        let mut canvas = context.create_canvas(400, 100, DebugBackend::new());
        
        let layout = canvas.draw_text(
            &[],
            0.0,
            0.0,
            None,
            TextAlign::Left
        ).unwrap();
        
        assert_eq!(layout.glyph_count(), 0);
    }

    #[test]
    fn draw_text_english() {
        let mut context = Context::new();
        let mut canvas = context.create_canvas(400, 100, DebugBackend::new());
        
        let layout = canvas.draw_text(
            &[Span::new("Hello").font_size(16.0)],
            0.0,
            0.0,
            None,
            TextAlign::Left
        ).unwrap();
        
        assert!(layout.glyph_count() > 0);
    }

    #[test]
    fn draw_text_arabic() {
        let mut context = Context::new();
        let mut canvas = context.create_canvas(400, 100, DebugBackend::new());
        
        let layout = canvas.draw_text(
            &[Span::new("مرحبا").font_size(20.0)],
            0.0,
            0.0,
            None,
            TextAlign::Right
        ).unwrap();
        
        assert!(layout.glyph_count() > 0);
    }

    #[test]
    fn draw_text_emoji_marked() {
        let mut context = Context::new();
        let mut canvas = context.create_canvas(400, 100, DebugBackend::new());
        
        let layout = canvas.draw_text(
            &[Span::new("A🦀B").font_size(20.0)],
            0.0,
            0.0,
            None,
            TextAlign::Left
        ).unwrap();
        
        assert!(layout.glyph_count() > 0);
        assert!(layout.glyphs().any(|glyph| glyph.is_emoji));
    }

    #[test]
    fn test_render_to_png() {
        let _ = env_logger::try_init();
        
        let mut context = Context::new();
        let mut canvas = context.create_canvas(600, 300, DebugBackend::new());
        
        canvas.clear(255, 255, 255, 255);
        
        canvas.draw_text(
            &[Span::new("Hello, World!").font_size(28.0)],
            20.0,
            40.0,
            None,
            TextAlign::Left
        ).unwrap();
        
        std::fs::create_dir_all("target").ok();
        
        canvas
            .into_image()
            .save("target/test_render.png")
            .ok();
    }

    #[test]
    fn test_freetype_render() {
        let _ = env_logger::try_init();

        let configuration = FreeTypeConfig::default();
        
        let backend = match FreeTypeBackend::new(configuration) {
            Ok(backend_instance) => backend_instance,
            
            Err(error) => {
                eprintln!("FreeType недоступен: {error}");
                
                return;
            }
        };

        let mut context = Context::new();

        let roboto_identifier = context.load_font("fonts/Roboto-Medium.ttf")
            .expect("Не удалось загрузить Roboto-Medium.ttf");
            
        let emoji_identifier = context.load_font("fonts/Twemoji.Mozilla.ttf")
            .expect("Не удалось загрузить Twemoji.Mozilla.ttf");

        let mut canvas = context.create_canvas(600, 300, backend);
        
        canvas.clear(255, 255, 255, 255);

        let mut vertical_position = 40.0f32;
        
        let layout = canvas.draw_text(
            &[Span::new("Hello, World! Привет мир!")
                .font_size(24.0)
                .font(roboto_identifier)
                .color(20, 20, 20, 255)],
            20.0,
            vertical_position,
            Some(560.0),
            TextAlign::Left
        ).unwrap();
        
        eprintln!("EN+RU: {} глифов", layout.glyph_count());
        
        vertical_position += 80.0;

        let layout = canvas.draw_text(
            &[Span::new("🦀🌍🎉🔥✨🦊")
                .font_size(32.0)
                .font(emoji_identifier)],
            20.0,
            vertical_position,
            Some(560.0),
            TextAlign::Left
        ).unwrap();

        eprintln!("EMOJI: {} глифов", layout.glyph_count());
        
        vertical_position += 80.0;

        let layout = canvas.draw_text(
            &[
                Span::new("Rust ")
                    .font_size(24.0)
                    .font(roboto_identifier)
                    .color(20, 20, 20, 255),
                    
                Span::new("🦀")
                    .font_size(24.0)
                    .font(roboto_identifier),
                    
                Span::new(" is great!")
                    .font_size(24.0)
                    .font(roboto_identifier)
                    .color(20, 20, 20, 255),
            ],
            20.0,
            vertical_position,
            Some(560.0),
            TextAlign::Left
        ).unwrap();
        
        eprintln!("MIXED: {} глифов", layout.glyph_count());

        std::fs::create_dir_all("output").ok();
        
        let path = "output/test_freetype.png";
        canvas.into_image().save(path).expect("Сохранение PNG");
        
        assert!(std::fs::metadata(path).unwrap().len() > 0);
        
        eprintln!("готово {path}");
    }

    #[test]
    fn test_load_font_from_bytes() {
        let mut context = Context::new();
        
        if let Ok(data) = std::fs::read("fonts/Roboto-Medium.ttf") {
            let font_identifier = context.load_font_from_bytes(data)
                .expect("Should load font from bytes");
            
            assert!(font_identifier.as_usize() >= 0);
            
            let backend = DebugBackend::new();
            let mut canvas = context.create_canvas(200, 100, backend);
            
            canvas.clear(255, 255, 255, 255);
            
            let layout = canvas.draw_text(
                &[Span::new("Test")
                    .font_size(16.0)
                    .font(font_identifier)],
                10.0,
                20.0,
                None,
                TextAlign::Left
            ).unwrap();
            
            assert!(layout.glyph_count() > 0);
        } else {
            eprintln!("Font file not found, skipping test_load_font_from_bytes");
        }
    }
}
