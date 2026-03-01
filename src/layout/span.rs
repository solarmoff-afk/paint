// Часть проекта MoonPaint с открытым исходным кодом
// Лицензия EPL 2.0, подробнее в файле LICENSE. Copyright (c) 2026 MoonWalk

use crate::layout::font_store::FontId;

// Горизонтальное выравнивание параграфа
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Right,
    Center,
    Justify,
}

// Толщина шрифта (100–900 как в CSS/OpenType)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontWeight(pub f32);

impl FontWeight {
    pub const THIN: Self = Self(100.0);
    pub const EXTRA_LIGHT: Self = Self(200.0);
    pub const LIGHT: Self = Self(300.0);
    pub const REGULAR: Self = Self(400.0);
    pub const MEDIUM: Self = Self(500.0);
    pub const SEMI_BOLD: Self = Self(600.0);
    pub const BOLD: Self = Self(700.0);
    pub const EXTRA_BOLD: Self = Self(800.0);
    pub const BLACK: Self = Self(900.0);
}

impl Default for FontWeight {
    fn default() -> Self {
        Self::REGULAR
    }
}

// Начертание шрифта
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontStyle {
    #[default]
    Normal,
    Italic,
    Oblique,
}

// Набор стилей одного спана
#[derive(Debug, Clone)]
pub struct SpanStyle {
    // Явный шрифт через FontId, None значит parley выбирает сам
    pub font_id: Option<FontId>,

    // Стек семейств шрифта, первое найденное используется
    pub font_families: Vec<String>,

    // Размер шрифта в пикселях
    pub font_size: f32,

    // Толщина
    pub font_weight: FontWeight,

    // Начертание
    pub font_style: FontStyle,

    // Цвет RGBA
    pub color: [u8; 4],

    // Межстрочный интервал как множитель от font_size
    pub line_height: f32,

    // Дополнительное межсимвольное расстояние в пикселях
    pub letter_spacing: f32,

    // Подчёркивание
    pub underline: bool,

    // Зачёркивание
    pub strikethrough: bool,
}

impl Default for SpanStyle {
    fn default() -> Self {
        Self {
            font_id: None,
            font_families: Vec::new(),
            font_size: 16.0,
            font_weight: FontWeight::REGULAR,
            font_style: FontStyle::Normal,
            color: [0, 0, 0, 255],
            line_height: 1.2,
            letter_spacing: 0.0,
            underline: false,
            strikethrough: false,
        }
    }
}

// Участок текста с единым набором стилей
// Параграф строится из одного или нескольких спанов, это rich text
#[derive(Debug, Clone)]
pub struct Span {
    pub text: String,
    pub style: SpanStyle,
}

impl Span {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            style: SpanStyle::default(),
        }
    }

    // Привязывает явный шрифт по FontId
    pub fn font(mut self, identifier: FontId) -> Self {
        self.style.font_id = Some(identifier);

        self
    }

    // Добавляет имя семейства в стек фаллбека
    pub fn font_family(mut self, family: impl Into<String>) -> Self {
        self.style.font_families.push(family.into());

        self
    }

    pub fn font_size(mut self, size_in_pixels: f32) -> Self {
        self.style.font_size = size_in_pixels;

        self
    }

    pub fn font_weight(mut self, weight: FontWeight) -> Self {
        self.style.font_weight = weight;

        self
    }

    pub fn bold(self) -> Self {
        self.font_weight(FontWeight::BOLD)
    }

    pub fn italic(mut self) -> Self {
        self.style.font_style = FontStyle::Italic;

        self
    }

    pub fn color(
        mut self,
        red: u8,
        green: u8,
        blue: u8,
        alpha: u8
    ) -> Self {
        self.style.color = [red, green, blue, alpha];

        self
    }

    pub fn line_height(mut self, height_multiplier: f32) -> Self {
        self.style.line_height = height_multiplier;

        self
    }

    pub fn letter_spacing(mut self, spacing_in_pixels: f32) -> Self {
        self.style.letter_spacing = spacing_in_pixels;

        self
    }

    pub fn underline(mut self) -> Self {
        self.style.underline = true;

        self
    }

    pub fn strikethrough(mut self) -> Self {
        self.style.strikethrough = true;

        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults() {
        let span = Span::new("hi");

        assert_eq!(span.style.font_size, 16.0);
        assert_eq!(span.style.color, [0, 0, 0, 255]);
        assert_eq!(span.style.line_height, 1.2);
        assert!(!span.style.underline);
        assert!(!span.style.strikethrough);
        assert!(span.style.font_id.is_none());
    }

    #[test]
    fn builder_chain() {
        let span = Span::new("test")
            .font_size(24.0)
            .bold()
            .italic()
            .color(1, 2, 3, 4)
            .line_height(1.5)
            .letter_spacing(2.0)
            .underline()
            .strikethrough();

        assert_eq!(span.style.font_size, 24.0);
        assert_eq!(span.style.font_weight, FontWeight::BOLD);
        assert_eq!(span.style.font_style, FontStyle::Italic);
        assert_eq!(span.style.color, [1, 2, 3, 4]);
        assert_eq!(span.style.line_height, 1.5);
        assert_eq!(span.style.letter_spacing, 2.0);
        assert!(span.style.underline);
        assert!(span.style.strikethrough);
    }

    #[test]
    fn font_families_stack() {
        let span = Span::new("x")
            .font_family("Noto Serif")
            .font_family("serif");

        assert_eq!(span.style.font_families, ["Noto Serif", "serif"]);
    }

    #[test]
    fn text_align_default() {
        assert_eq!(TextAlign::default(), TextAlign::Left);
    }

    #[test]
    fn font_weight_values() {
        assert_eq!(FontWeight::REGULAR.0, 400.0);
        assert_eq!(FontWeight::BOLD.0, 700.0);
        assert_eq!(FontWeight::BLACK.0, 900.0);
    }
}
