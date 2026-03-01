// Часть проекта MoonPaint с открытым исходным кодом
// Лицензия EPL 2.0, подробнее в файле LICENSE. Copyright (c) 2026 MoonWalk

use ahash::AHasher;
use lru::LruCache;
use std::hash::{Hash, Hasher};
use std::num::NonZeroUsize;

use crate::layout::paragraph::PositionedGlyph;

// Кэш лайаутов и растеризованных глифов
// Два независимых LRU-кэша:
// LayoutCache это результаты parley лайаута по хэшу входных данных
// Cache miss ведёт к полному шейпингу через parley дорого
// Cache hit это клонирование готового Vec<PositionedGlyph> дёшево
// GlyphCache это растеризованные битмапы глифов
// Самый горячий кэш, большинство глифов повторяются на каждом кадре
// Ключ включает субпиксельное смещение, для каждой позиции X свой битмап
// Размеры кэшей задаются через LayoutEngineConfig

// Конфигурация движка лайаута
#[derive(Debug, Clone)]
pub struct LayoutEngineConfig {
    // Максимальное число кэшированных лайаутов
    // Рекомендуется 64–512 в зависимости от числа уникальных параграфов
    pub layout_cache_capacity: usize,

    // Максимальное число кэшированных растеризованных глифов
    // Один глиф занимает примерно width * height * 4 байт
    // При 24px шрифте примерно 576 байт на глиф, 4096 записей это 2–4 МБ
    // Для эмодзи больше размер, рекомендуется 1024–2048
    pub glyph_cache_capacity: usize,
}

impl Default for LayoutEngineConfig {
    fn default() -> Self {
        Self {
            layout_cache_capacity: 256,
            glyph_cache_capacity: 4096,
        }
    }
}

impl LayoutEngineConfig {
    // Конфигурация для устройств с ограниченной памятью, мобильные или embedded
    pub fn low_memory() -> Self {
        Self {
            layout_cache_capacity: 64,
            glyph_cache_capacity: 512,
        }
    }

    // Конфигурация для десктопа, большой кэш
    pub fn desktop() -> Self {
        Self {
            layout_cache_capacity: 512,
            glyph_cache_capacity: 8192,
        }
    }
}

// Ключ для кэша лайаута
// Два лайаута считаются одинаковыми если одинаковы текст, все стили всех
// спанов и ширина контейнера
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LayoutKey {
    // Хэш текст + стили
    content_hash: u64,
    // max_width умноженный на 100, None значит u32::MAX как без ограничений
    width_key: u32,
}

impl LayoutKey {
    pub fn new(content_hash: u64, maximum_width: Option<f32>) -> Self {
        Self {
            content_hash,
            width_key: maximum_width.map_or(u32::MAX, |width| (width * 100.0) as u32),
        }
    }
}

// LRU-кэш результатов лайаута
pub struct LayoutCache {
    inner: LruCache<LayoutKey, Vec<PositionedGlyph>>,
}

impl LayoutCache {
    pub fn new(capacity: usize) -> Self {
        let capacity = NonZeroUsize::new(capacity)
            .unwrap_or(NonZeroUsize::new(1).unwrap());

        Self {
            inner: LruCache::new(capacity),
        }
    }

    // Ищет в кэше, возвращает None при промахе
    pub fn get(&mut self, key: &LayoutKey) -> Option<&Vec<PositionedGlyph>> {
        self.inner.get(key)
    }

    // Сохраняет в кэш
    pub fn insert(&mut self, key: LayoutKey, glyphs: Vec<PositionedGlyph>) {
        self.inner.put(key, glyphs);
    }

    // Инвалидирует весь кэш например при смене DPI
    pub fn clear(&mut self) {
        self.inner.clear();
    }

    pub fn len(&self) -> usize {
        self.inner.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.inner.cap().get()
    }
}

// Ключ для кэша растеризованного глифа
// Два глифа с одинаковым glyph_identifier но разным subpixel_x имеют разные битмапы
// из-за субпиксельного хинтирования
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GlyphKey {
    // Путь к файлу шрифта плюс face_index, всё хэшируется
    pub font_hash: u64,
    // Индекс глифа в шрифте
    pub glyph_identifier: u32,
    // Размер шрифта умноженный на 100, 16.0px это 1600
    pub size_pixels_100: u32,
    // Субпиксельное смещение 0–63, квантизировано из дробной части x
    pub subpixel_x: u8,
}

impl GlyphKey {
    // Создаёт ключ
    // font_path это путь к файлу шрифта хэшируется
    // face_index это индекс face в TTC
    // glyph_identifier это identifier глифа из шейпинга
    // size это размер шрифта в пикселях
    // x_fractional это дробная часть X координаты от 0.0 до 1.0
    pub fn new(
        font_path: &std::path::Path,
        face_index: u32,
        glyph_identifier: u32,
        size: f32,
        x_fractional: f32,
    ) -> Self {
        let mut hasher = AHasher::default();

        font_path.hash(&mut hasher);
        face_index.hash(&mut hasher);

        Self {
            font_hash: hasher.finish(),
            glyph_identifier,
            size_pixels_100: (size * 100.0) as u32,
            subpixel_x: ((x_fractional.fract().abs() * 64.0) as u8).min(63),
        }
    }

    // Создаёт ключ по числовому font_identifier для пользовательских шрифтов
    pub fn from_font_identifier(
        font_identifier: usize,
        face_index: u32,
        glyph_identifier: u32,
        size: f32,
        x_fractional: f32,
    ) -> Self {
        let mut hasher = AHasher::default();

        font_identifier.hash(&mut hasher);
        face_index.hash(&mut hasher);

        Self {
            font_hash: hasher.finish(),
            glyph_identifier,
            size_pixels_100: (size * 100.0) as u32,
            subpixel_x: ((x_fractional.fract().abs() * 64.0) as u8).min(63),
        }
    }
}

// Растеризованный глиф в кэше
#[derive(Debug, Clone)]
pub struct CachedGlyph {
    // Пиксельные данные RGBA с premultiplied alpha
    // Для color emoji уже RGBA без премультипликации
    pub data: Vec<u8>,
    // Ширина битмапа
    pub width: u32,
    // Высота битмапа
    pub height: u32,
    // Горизонтальное смещение от pen position до левого края битмапа
    pub bearing_x: i32,
    // Вертикальное смещение от baseline до верхнего края битмапа, обычно положительное
    pub bearing_y: i32,
    // Является ли цветным, COLR/CBDT/SBIX
    pub is_color: bool,
}

// LRU-кэш растеризованных глифов
pub struct GlyphCache {
    inner: LruCache<GlyphKey, CachedGlyph>,
}

impl GlyphCache {
    pub fn new(capacity: usize) -> Self {
        let capacity = NonZeroUsize::new(capacity)
            .unwrap_or(NonZeroUsize::new(1).unwrap());

        Self {
            inner: LruCache::new(capacity),
        }
    }

    pub fn get(&mut self, key: &GlyphKey) -> Option<&CachedGlyph> {
        self.inner.get(key)
    }

    pub fn insert(&mut self, key: GlyphKey, glyph: CachedGlyph) {
        self.inner.put(key, glyph);
    }

    pub fn clear(&mut self) {
        self.inner.clear();
    }

    pub fn len(&self) -> usize {
        self.inner.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.inner.cap().get()
    }
}

// Утилиты хэширования

// Вычисляет хэш произвольного значения через AHash
pub fn quick_hash<T: Hash>(value: &T) -> u64 {
    let mut hasher = AHasher::default();

    value.hash(&mut hasher);

    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn layout_engine_configuration_defaults() {
        let configuration = LayoutEngineConfig::default();

        assert!(configuration.layout_cache_capacity > 0);
        assert!(configuration.glyph_cache_capacity > 0);
    }

    #[test]
    fn layout_engine_configuration_presets() {
        let low_memory = LayoutEngineConfig::low_memory();
        let desktop = LayoutEngineConfig::desktop();

        assert!(low_memory.glyph_cache_capacity < desktop.glyph_cache_capacity);
    }

    #[test]
    fn layout_key_equality() {
        let key1 = LayoutKey::new(0xDEAD, Some(400.0));
        let key2 = LayoutKey::new(0xDEAD, Some(400.0));

        assert_eq!(key1, key2);
    }

    #[test]
    fn layout_key_none_versus_some() {
        let key1 = LayoutKey::new(0, None);
        let key2 = LayoutKey::new(0, Some(400.0));

        assert_ne!(key1, key2);
    }

    #[test]
    fn layout_key_width_precision() {
        let key1 = LayoutKey::new(0, Some(400.001));
        let key2 = LayoutKey::new(0, Some(400.009));

        assert_eq!(key1, key2);

        let key3 = LayoutKey::new(0, Some(400.1));

        assert_ne!(key1, key3);
    }

    #[test]
    fn layout_cache_insert_get_miss() {
        let mut cache = LayoutCache::new(10);
        let key = LayoutKey::new(1, None);

        assert!(cache.get(&key).is_none());

        cache.insert(key.clone(), vec![]);

        assert!(cache.get(&key).is_some());
    }

    #[test]
    fn layout_cache_lru_eviction() {
        let mut cache = LayoutCache::new(2);

        let key1 = LayoutKey::new(1, None);
        let key2 = LayoutKey::new(2, None);
        let key3 = LayoutKey::new(3, None);

        cache.insert(key1.clone(), vec![]);
        cache.insert(key2.clone(), vec![]);
        cache.insert(key3.clone(), vec![]);

        assert!(cache.get(&key1).is_none());
        assert!(cache.get(&key2).is_some());
        assert!(cache.get(&key3).is_some());
    }

    #[test]
    fn layout_cache_clear() {
        let mut cache = LayoutCache::new(10);

        cache.insert(LayoutKey::new(1, None), vec![]);
        cache.clear();

        assert_eq!(cache.len(), 0);
        assert!(cache.is_empty());
    }

    #[test]
    fn glyph_key_subpixel_distinct() {
        let path = Path::new("/tmp/f.ttf");

        let key1 = GlyphKey::new(path, 0, 42, 16.0, 0.0);
        let key2 = GlyphKey::new(path, 0, 42, 16.0, 0.5);

        assert_ne!(key1, key2);
    }

    #[test]
    fn glyph_key_size_distinct() {
        let path = Path::new("/tmp/f.ttf");

        let key1 = GlyphKey::new(path, 0, 1, 16.0, 0.0);
        let key2 = GlyphKey::new(path, 0, 1, 24.0, 0.0);

        assert_ne!(key1, key2);
    }

    #[test]
    fn glyph_key_from_font_identifier() {
        let key1 = GlyphKey::from_font_identifier(0, 0, 1, 16.0, 0.0);
        let key2 = GlyphKey::from_font_identifier(1, 0, 1, 16.0, 0.0);

        assert_ne!(key1, key2);
    }

    #[test]
    fn glyph_cache_basic() {
        let mut cache = GlyphCache::new(10);
        let key = GlyphKey::from_font_identifier(0, 0, 42, 16.0, 0.0);

        assert!(cache.get(&key).is_none());

        let glyph = CachedGlyph {
            data: vec![255u8; 8 * 8 * 4],
            width: 8,
            height: 8,
            bearing_x: 1,
            bearing_y: 7,
            is_color: false,
        };

        cache.insert(key.clone(), glyph);

        assert!(cache.get(&key).is_some());
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn quick_hash_deterministic() {
        assert_eq!(quick_hash(&"hello"), quick_hash(&"hello"));
        assert_ne!(quick_hash(&"hello"), quick_hash(&"world"));
    }
}
