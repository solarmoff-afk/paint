// Часть проекта Paint с открытым исходным кодом
// Лицензия EPL 2.0, подробнее в файле LICENSE. Copyright (c) 2026 MoonWalk

use crate::layout::span::TextAlign;
use std::path::PathBuf;
use std::sync::Arc;

// Позиционированные глифы и метрики параграфа
// Центральный тип PositionedGlyph содержит всё необходимое для растеризатора:
// координаты, размер, цвет, источник шрифта с байтами

// Источник шрифта для данного глифа
// FreeTypeBackend использует этот енум чтобы получить FT_Face:
// User или System ведут к FT_New_Face(path), Fontique ведёт к
// FT_New_Memory_Face(data) где байты в памяти из parley
#[derive(Clone)]
pub enum GlyphFont {
    // Шрифт загружен пользователем через Context::load_font
    User {
        identifier: usize,
        path: PathBuf,
        face_index: u32,
    },

    // Системный шрифт найденный через per-glyph фаллбек
    // Используется когда parley вернул glyph_id == 0 (missing glyph)
    System {
        path: PathBuf,
        face_index: u32,
    },

    // Шрифт выбран fontique внутри parley
    // Байты шрифта извлекаются из parley::Font::data() при конвертации
    // и хранятся за Arc, клонирование бесплатно, память не дублируется
    // между глифами одного рана
    // FreeTypeBackend: FT_New_Memory_Face(lib, data.as_ptr(), data.len(), face_index)
    Fontique {
        // Сырые байты TTF/OTF, Arc разделяется между всеми глифами одного рана
        data: Arc<Vec<u8>>,
        face_index: u32,
        // Имя семейства только для отладки
        family_name: String,
    },
}

impl GlyphFont {
    // Путь к файлу шрифта только для User и System
    pub fn path(&self) -> Option<&PathBuf> {
        match self {
            GlyphFont::User { path, .. } => Some(path),
            GlyphFont::System { path, .. } => Some(path),
            GlyphFont::Fontique { .. } => None,
        }
    }

    // Face index в файле или данных шрифта
    pub fn face_index(&self) -> u32 {
        match self {
            GlyphFont::User { face_index, .. } => *face_index,
            GlyphFont::System { face_index, .. } => *face_index,
            GlyphFont::Fontique { face_index, .. } => *face_index,
        }
    }

    // Байты шрифта для FT_New_Memory_Face только для Fontique
    pub fn data(&self) -> Option<&Arc<Vec<u8>>> {
        match self {
            GlyphFont::Fontique { data, .. } => Some(data),
            _ => None,
        }
    }
}

impl std::fmt::Debug for GlyphFont {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GlyphFont::User {
                identifier,
                path,
                face_index,
            } => {
                write!(
                    formatter,
                    "User(identifier={identifier}, path={}, face_index={face_index})",
                    path.display()
                )
            }

            GlyphFont::System {
                path,
                face_index,
            } => {
                write!(
                    formatter,
                    "System(path={}, face_index={face_index})",
                    path.display()
                )
            }

            GlyphFont::Fontique {
                face_index,
                family_name,
                data,
            } => {
                write!(
                    formatter,
                    "Fontique(\"{family_name}\", face_index={face_index}, {} bytes)",
                    data.len()
                )
            }
        }
    }
}

// Позиционированный глиф готовый к растеризации
// Система координат: x, y это верхняя левая точка em-box, не pen position
// и не baseline
// (x, y) это верх em-box, baseline это y + ascender
// FreeType ожидает pen_x = x, pen_y = baseline_y() = y + ascender
// После растеризации позиция bitmap на canvas:
// dst_x = pen_x + slot.bitmap_left
// dst_y = pen_y - slot.bitmap_top, Y инвертирован так как FT считает вверх
#[derive(Clone)]
pub struct PositionedGlyph {
    // GlyphId из HarfBuzz передаётся в FT_Load_Glyph
    pub glyph_identifier: u32,

    // Источник шрифта
    pub font: GlyphFont,

    // X pen position, пиксели, дробная часть важна для субпиксельного рендеринга
    pub x: f32,

    // Y верхнего края em-box, не baseline
    pub y: f32,

    // Ascender рана в пикселях для вычисления baseline
    pub ascender: f32,

    // Размер шрифта в пикселях передаётся в FT_Set_Pixel_Sizes
    pub size: f32,

    // Цвет R G B A, для color emoji не используется так как цвет в данных шрифта
    pub color: [u8; 4],

    // Advance width в пикселях
    pub advance: f32,

    // Unicode codepoint восстановленный из исходной строки через style_index
    pub codepoint: char,

    // Является ли эмодзи, определено по Unicode блокам
    // Растеризатор выбирает COLR/CBDT или grayscale
    pub is_emoji: bool,

    // style_index из parley::Glyph для hit-testing и cursor positioning
    pub style_index: u16,
}

impl PositionedGlyph {
    // Абсолютная Y позиция baseline, передавать в FreeType как pen_y
    #[inline]
    pub fn baseline_y(&self) -> f32 {
        self.y + self.ascender
    }
}

impl std::fmt::Debug for PositionedGlyph {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "Glyph(identifier={} codepoint=U+{:04X}('{}') x={:.1} y={:.1} \
             baseline={:.1} size={:.1} is_emoji={} {:?})",
            self.glyph_identifier,
            self.codepoint as u32,
            self.codepoint,
            self.x,
            self.y,
            self.baseline_y(),
            self.size,
            self.is_emoji,
            self.font,
        )
    }
}

// Метрики одной строки
#[derive(Debug, Clone)]
pub struct LineMetrics {
    pub y_top: f32,
    pub height: f32,
    pub ascender: f32,
    pub descender: f32,
    pub line_gap: f32,
}

impl LineMetrics {
    #[inline]
    pub fn baseline_y(&self) -> f32 {
        self.y_top + self.ascender
    }
}

// Метрики параграфа
#[derive(Debug, Clone)]
pub struct ParagraphMetrics {
    pub width: f32,
    pub height: f32,
    pub line_count: usize,
    pub lines: Vec<LineMetrics>,
}

// Результат layout параграфа
#[derive(Debug, Clone)]
pub struct ParagraphLayout {
    pub glyphs: Vec<PositionedGlyph>,
    pub metrics: ParagraphMetrics,
    pub alignment: TextAlign,
    pub max_width: Option<f32>,
}

impl ParagraphLayout {
    pub fn empty() -> Self {
        Self {
            glyphs: Vec::new(),
            metrics: ParagraphMetrics {
                width: 0.0,
                height: 0.0,
                line_count: 0,
                lines: Vec::new(),
            },
            alignment: TextAlign::Left,
            max_width: None,
        }
    }

    pub fn width(&self) -> f32 {
        self.metrics.width
    }

    pub fn height(&self) -> f32 {
        self.metrics.height
    }

    pub fn glyph_count(&self) -> usize {
        self.glyphs.len()
    }

    pub fn line_count(&self) -> usize {
        self.metrics.line_count
    }

    pub fn glyphs(&self) -> impl Iterator<Item = &PositionedGlyph> {
        self.glyphs.iter()
    }

    // Только глифы с is_emoji == true
    pub fn emoji_glyphs(&self) -> impl Iterator<Item = &PositionedGlyph> {
        self.glyphs.iter().filter(|glyph| glyph.is_emoji)
    }

    // Метрики строк
    pub fn lines(&self) -> impl Iterator<Item = &LineMetrics> {
        self.metrics.lines.iter()
    }
}

// Тесты
#[cfg(test)]
mod tests {
    use super::*;

    fn fontique_glyph(codepoint: char) -> PositionedGlyph {
        PositionedGlyph {
            glyph_identifier: codepoint as u32,
            font: GlyphFont::Fontique {
                data: Arc::new(vec![0xAB; 64]),
                face_index: 0,
                family_name: "TestFont".into(),
            },
            x: 0.0,
            y: 0.0,
            ascender: 12.0,
            size: 16.0,
            color: [0, 0, 0, 255],
            advance: 10.0,
            codepoint: codepoint,
            is_emoji: false,
            style_index: 0,
        }
    }

    #[test]
    fn fontique_path_is_none_data_is_some() {
        let data = Arc::new(vec![1u8, 2, 3]);
        let font = GlyphFont::Fontique {
            data: Arc::clone(&data),
            face_index: 1,
            family_name: "Noto".into(),
        };

        assert!(font.path().is_none());
        assert_eq!(font.face_index(), 1);
        assert_eq!(font.data().unwrap().len(), 3);
    }

    #[test]
    fn user_path_is_some_data_is_none() {
        let font = GlyphFont::User {
            identifier: 0,
            path: PathBuf::from("/tmp/f.ttf"),
            face_index: 2,
        };

        assert_eq!(font.path().unwrap(), &PathBuf::from("/tmp/f.ttf"));
        assert_eq!(font.face_index(), 2);
        assert!(font.data().is_none());
    }

    #[test]
    fn system_path_is_some_data_is_none() {
        let font = GlyphFont::System {
            path: PathBuf::from("/sys/f.ttf"),
            face_index: 0,
        };

        assert!(font.path().is_some());
        assert!(font.data().is_none());
    }

    #[test]
    fn fontique_clone_shares_arc() {
        let data = Arc::new(vec![42u8; 1024]);
        let font1 = GlyphFont::Fontique {
            data: Arc::clone(&data),
            face_index: 0,
            family_name: "X".into(),
        };

        let font2 = font1.clone();

        assert!(Arc::ptr_eq(font1.data().unwrap(), font2.data().unwrap()));
    }

    #[test]
    fn fontique_debug_shows_byte_count() {
        let font = GlyphFont::Fontique {
            data: Arc::new(vec![0u8; 42]),
            face_index: 0,
            family_name: "Test".into(),
        };

        assert!(format!("{font:?}").contains("42 bytes"));
    }

    #[test]
    fn baseline_y_correct() {
        let mut glyph = fontique_glyph('A');

        glyph.y = 5.0;
        glyph.ascender = 13.0;

        assert_eq!(glyph.baseline_y(), 18.0);
    }

    #[test]
    fn glyph_clone_shares_font_data() {
        let glyph1 = fontique_glyph('A');
        let glyph2 = glyph1.clone();

        assert!(Arc::ptr_eq(
            glyph1.font.data().unwrap(),
            glyph2.font.data().unwrap()
        ));
    }

    #[test]
    fn glyph_debug_contains_codepoint() {
        let glyph = fontique_glyph('🦀');
        let string = format!("{glyph:?}");

        assert!(
            string.contains("1F980") || string.contains('🦀'),
            "Debug output should contain codepoint information: {string}"
        );
    }

    #[test]
    fn empty_layout() {
        let layout = ParagraphLayout::empty();

        assert_eq!(layout.width(), 0.0);
        assert_eq!(layout.height(), 0.0);
        assert_eq!(layout.glyph_count(), 0);
        assert_eq!(layout.line_count(), 0);
        assert_eq!(layout.emoji_glyphs().count(), 0);
    }

    #[test]
    fn emoji_glyphs_filter() {
        let mut layout = ParagraphLayout::empty();

        layout.glyphs.push(fontique_glyph('A'));

        let mut emoji_glyph = fontique_glyph('🦀');
        emoji_glyph.is_emoji = true;

        layout.glyphs.push(emoji_glyph);

        assert_eq!(layout.glyph_count(), 2);
        assert_eq!(layout.emoji_glyphs().count(), 1);
        assert_eq!(layout.emoji_glyphs().next().unwrap().codepoint, '🦀');
    }

    #[test]
    fn lines_iterator() {
        let mut layout = ParagraphLayout::empty();

        for index in 0..3u32 {
            layout.metrics.lines.push(LineMetrics {
                y_top: index as f32 * 20.0,
                height: 20.0,
                ascender: 14.0,
                descender: 4.0,
                line_gap: 2.0,
            });
        }

        layout.metrics.line_count = 3;

        assert_eq!(layout.lines().count(), 3);
        assert_eq!(layout.line_count(), 3);
    }

    #[test]
    fn layout_clone_shares_arc() {
        let layout1 = ParagraphLayout {
            glyphs: vec![fontique_glyph('A')],
            metrics: ParagraphMetrics {
                width: 10.0,
                height: 20.0,
                line_count: 1,
                lines: vec![],
            },
            alignment: TextAlign::Left,
            max_width: None,
        };

        let layout2 = layout1.clone();

        assert!(
            Arc::ptr_eq(
                layout1.glyphs[0].font.data().unwrap(),
                layout2.glyphs[0].font.data().unwrap(),
            ),
            "Clone should share Arc references, not copy font data"
        );
    }

    #[test]
    fn line_metrics_baseline() {
        let line_metrics = LineMetrics {
            y_top: 5.0,
            height: 20.0,
            ascender: 14.0,
            descender: 4.0,
            line_gap: 2.0,
        };

        assert_eq!(line_metrics.baseline_y(), 19.0);
    }
}
