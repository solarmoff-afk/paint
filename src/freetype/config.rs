// Часть проекта MoonPaint с открытым исходным кодом
// Лицензия EPL 2.0, подробнее в файле LICENSE. Copyright (c) 2026 MoonWalk

// Конфигурация FreeTypeBackend

// Режим рендеринга глифов
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderMode {
    // 8-bit grayscale с антиалиасингом, универсальный вариант
    Grayscale,

    // LCD субпиксельный рендеринг горизонтальный RGB
    // Даёт более чёткий текст на LCD-экранах
    // Требует гамма-коррекцию и LCD-фильтр
    LcdHorizontal,
}

// Уровень хинтинга FreeType
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hinting {
    // Без хинтинга, лучше для высокого DPI и трансформаций
    None,

    // Лёгкий хинтинг FT_LOAD_TARGET_LIGHT, рекомендуется для большинства случаев
    Light,

    // Полный хинтинг FT_LOAD_TARGET_NORMAL, чёткие горизонтальные линии
    Normal,
}

// Конфигурация FreeTypeBackend
#[derive(Debug, Clone)]
pub struct FreeTypeConfig {
    // Режим рендеринга
    pub render_mode: RenderMode,

    // Уровень хинтинга
    pub hinting: Hinting,

    // Гамма-коррекция для grayscale, 1.0 это линейный, 1.8–2.2 типичный экран
    // Влияет на насыщенность тонких штрихов
    pub gamma: f32,

    // Максимум открытых FT_Face одновременно
    // При превышении LRU вытесняет наименее используемый
    pub face_cache_capacity: usize,

    // Максимум кэшированных растеризованных глифов
    pub glyph_cache_capacity: usize,
}

impl Default for FreeTypeConfig {
    fn default() -> Self {
        Self {
            render_mode: RenderMode::Grayscale,
            hinting: Hinting::Light,
            gamma: 1.8,
            face_cache_capacity: 32,
            glyph_cache_capacity: 4096,
        }
    }
}

impl FreeTypeConfig {
    // Конфигурация для Retina или высокого DPI
    // Хинтинг отключён так как при 2x scale он только мешает
    pub fn hidpi() -> Self {
        Self {
            hinting: Hinting::None,
            gamma: 1.0,
            ..Self::default()
        }
    }

    // Конфигурация для embedded или низкой памяти
    pub fn low_memory() -> Self {
        Self {
            face_cache_capacity: 8,
            glyph_cache_capacity: 512,
            ..Self::default()
        }
    }
}
