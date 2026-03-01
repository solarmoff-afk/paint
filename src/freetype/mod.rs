// Часть проекта MoonPaint с открытым исходным кодом
// Лицензия EPL 2.0, подробнее в файле LICENSE. Copyright (c) 2026 MoonWalk

pub mod blend;
pub mod colr;
pub mod face;
pub mod raster;

pub use config::{FreeTypeConfig, Hinting, RenderMode};
mod config;

use crate::backend::{BooleanOp, RasterBackend, VectorPath};
use crate::error::{Error, Result};
use crate::layout::cache::{GlyphCache, GlyphKey};
use crate::layout::paragraph::{GlyphFont, PositionedGlyph};

use face::FaceCache;
use image::RgbaImage;
use std::cell::RefCell;
use std::sync::{Arc, Mutex};

// FreeType бэкенд растеризации
// Растеризатор на основе FreeType
// Не Send так как FaceCache содержит raw pointers FreeType
// Использовать в одном потоке
pub struct FreeTypeBackend {
    // RefCell потому что render_glyph принимает &self но кэш Face мутабелен
    face_cache: RefCell<FaceCache>,

    // Mutex на случай если пользователь захочет Arc<FreeTypeBackend>
    glyph_cache: Mutex<GlyphCache>,

    configuration: FreeTypeConfig,
}

impl FreeTypeBackend {
    pub fn new(configuration: FreeTypeConfig) -> Result<Self> {
        let capacity = configuration.glyph_cache_capacity;

        Ok(Self {
            face_cache: RefCell::new(
                FaceCache::new(configuration.face_cache_capacity)?
            ),

            glyph_cache: Mutex::new(
                GlyphCache::new(capacity)
            ),

            configuration,
        })
    }

    pub fn default_configuration() -> Result<Self> {
        Self::new(FreeTypeConfig::default())
    }

    pub fn clear_glyph_cache(&self) {
        if let Ok(mut cache) = self.glyph_cache.lock() {
            cache.clear();
        }
    }

    pub fn cached_glyph_count(&self) -> usize {
        self.glyph_cache
            .lock()
            .map(|cache| cache.len())
            .unwrap_or(0)
    }
}

impl RasterBackend for FreeTypeBackend {
    fn create_image(&self, width: u32, height: u32) -> RgbaImage {
        log::debug!(
            "[FreeTypeBackend] create_image {}×{}",
            width,
            height
        );

        RgbaImage::new(width, height)
    }

    fn render_glyph(
        &self,
        image: &mut RgbaImage,
        glyph: &PositionedGlyph
    ) -> Result<()> {
        // Пробел и управляющие символы пропускаем
        if glyph.advance <= 0.0 || glyph.size <= 0.0 {
            return Ok(());
        }

        // Граница канваса
        let (image_width, image_height) = (image.width(), image.height());

        if glyph.x >= image_width as f32 || glyph.baseline_y() < 0.0 {
            return Ok(());
        }

        let key = cache_key(glyph);

        // Cache hit
        {
            let mut cache = self.glyph_cache
                .lock()
                .map_err(|_| Error::Backend("GlyphCache poisoned".into()))?;

            if let Some(cached) = cache.get(&key) {
                blend::blit(image, cached, glyph);

                return Ok(());
            }
        }

        // Cache miss, растеризуем
        let cached = self.face_cache
            .borrow_mut()
            .with_face(&glyph.font, |face, _library| {
                raster::rasterize_with_face(face, glyph, &self.configuration)
            })?;

        blend::blit(image, &cached, glyph);

        // Сохраняем только непустые
        if !cached.data.is_empty() {
            let mut cache = self.glyph_cache
                .lock()
                .map_err(|_| Error::Backend("GlyphCache poisoned".into()))?;

            cache.insert(key, cached);
        }

        Ok(())
    }

    fn render_path(
        &self,
        _image: &mut RgbaImage,
        _path: &VectorPath
    ) -> Result<()> {
        Err(
            Error::Backend(
                "VectorPath is not implemented".into()
            )
        )
    }

    fn render_boolean_op(
        &self,
        _image: &mut RgbaImage,
        _path_a: &VectorPath,
        _path_b: &VectorPath,
        _operation: BooleanOp,
    ) -> Result<()> {
        Err(
            Error::Backend(
                "Boolean operation is not implemented".into()
            )
        )
    }
}

fn cache_key(glyph: &PositionedGlyph) -> GlyphKey {
    match &glyph.font {
        GlyphFont::User {
            path,
            face_index,
            ..
        } |
        GlyphFont::System {
            path,
            face_index
        } => {
            GlyphKey::new(
                path,
                *face_index,
                glyph.glyph_identifier,
                glyph.size,
                glyph.x
            )
        }

        GlyphFont::Fontique {
            data,
            face_index,
            ..
        } => {
            GlyphKey::from_font_identifier(
                Arc::as_ptr(data) as usize,
                *face_index,
                glyph.glyph_identifier,
                glyph.size,
                glyph.x
            )
        }
    }
}
