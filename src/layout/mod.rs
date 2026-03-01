// Часть проекта MoonPaint с открытым исходным кодом
// Лицензия EPL 2.0, подробнее в файле LICENSE. Copyright (c) 2026 MoonWalk

pub mod cache;
pub mod font_store;
pub mod paragraph;
pub mod span;

pub use cache::LayoutEngineConfig;
pub use paragraph::{GlyphFont, ParagraphLayout, PositionedGlyph};

use crate::error::Result;
use cache::{LayoutCache, LayoutKey, GlyphCache, quick_hash};
use font_store::{FontId, FontStore};
use paragraph::{LineMetrics, ParagraphMetrics};
use span::{FontStyle, Span, TextAlign};
use std::sync::Arc;

use parley::{
    Alignment, AlignmentOptions, FontContext, Layout, LayoutContext,
    PositionedLayoutItem,
};
use parley::style::{
    FontFamily, FontStack,
    FontWeight as ParleyFontWeight,
    FontStyle as ParleyFontStyle,
    LineHeight as ParleyLineHeight,
    StyleProperty,
};

// Layout-движок, шейпинг текста через parley и конвертация в PositionedGlyph
// Система координат: parley работает с baseline, мы конвертируем
// y_top = baseline_y - ascender
// Codepoint через glyph.style_index: parley не хранит cluster-offset в Glyph
// напрямую, вместо этого используем glyph.styleIndex который соответствует
// позиции в исходной строке, восстановление char: span[style_index] к
// соответствующему byte range и дальше к char

pub struct LayoutEngine {
    font_context: FontContext,
    layout_context: LayoutContext,
    pub font_store: FontStore,
    layout_cache: LayoutCache,
    pub glyph_cache: GlyphCache,
    pub scale: f32,
}

impl LayoutEngine {
    pub fn new() -> Self {
        Self::with_config(1.0, LayoutEngineConfig::default())
    }

    pub fn with_scale(scale: f32) -> Self {
        Self::with_config(scale, LayoutEngineConfig::default())
    }

    pub fn with_config(scale: f32, configuration: LayoutEngineConfig) -> Self {
        assert!(scale > 0.0, "scale должен быть положительным");

        Self {
            font_context: FontContext::new(),
            layout_context: LayoutContext::new(),
            font_store: FontStore::new(),
            layout_cache: LayoutCache::new(configuration.layout_cache_capacity),
            glyph_cache: GlyphCache::new(configuration.glyph_cache_capacity),
            scale,
        }
    }

    pub fn load_font(&mut self, path: impl AsRef<std::path::Path>) -> Result<FontId> {
        let identifier = self.font_store.load_file(path)?;

        if let Some(font) = self.font_store.get(identifier) {
            let blob = font.data.as_ref().clone();

            self.font_context
                .collection
                .register_fonts(blob.into(), None);
        }

        Ok(identifier)
    }

    // Загружает шрифт из байтового буфера и возвращает его идентификатор,
    // data это байтовый буфер шрифта (ttf, otf и другие форматы)
    pub fn load_font_from_bytes(&mut self, data: Vec<u8>) -> Result<FontId> {
        let arc_data = Arc::new(data);
        let identifier = self.font_store.load_data(Arc::clone(&arc_data), None, 0)?;
    
        let blob = arc_data.as_ref().clone();
        
        self.font_context
            .collection
            .register_fonts(blob.into(), None);
        
        Ok(identifier)
    }

    pub fn load_font_data(&mut self, data: Arc<Vec<u8>>) -> Result<FontId> {
        let identifier = self.font_store.load_data(Arc::clone(&data), None, 0)?;

        let blob = data.as_ref().clone();

        self.font_context
            .collection
            .register_fonts(blob.into(), None);

        Ok(identifier)
    }

    // Выполняет layout и возвращает позиционированные глифы
    pub fn layout_paragraph(
        &mut self,
        spans: &[Span],
        max_width: Option<f32>,
        alignment: TextAlign,
    ) -> Result<ParagraphLayout> {
        if spans.is_empty() {
            return Ok(ParagraphLayout::empty());
        }

        let full_text: String = spans
            .iter()
            .map(|span| span.text.as_str())
            .collect();

        if full_text.is_empty() {
            return Ok(ParagraphLayout::empty());
        }

        let content_hash = quick_hash(&(
            compute_styles_hash(spans),
            quick_hash(&full_text),
        ));

        let cache_key = LayoutKey::new(content_hash, max_width);

        if let Some(cached) = self.layout_cache.get(&cache_key) {
            let glyphs = cached.clone();

            return Ok(rebuild_layout_from_glyphs(glyphs, alignment, max_width));
        }

        let parley_layout = self.run_parley(spans, &full_text, max_width, alignment)?;
        let result = self.convert_layout(&parley_layout, spans, alignment, max_width)?;

        self.layout_cache.insert(cache_key, result.glyphs.clone());

        Ok(result)
    }

    pub fn invalidate_caches(&mut self) {
        self.layout_cache.clear();
        self.glyph_cache.clear();
    }

    // Внутренние методы

    fn run_parley(
        &mut self,
        spans: &[Span],
        full_text: &str,
        max_width: Option<f32>,
        alignment: TextAlign,
    ) -> Result<Layout<[u8; 4]>> {
        let mut builder = self.layout_context.ranged_builder(
            &mut self.font_context,
            full_text,
            self.scale,
            true,
        );

        let mut byte_offset = 0usize;

        for span in spans {
            let end = byte_offset + span.text.len();
            let range = byte_offset..end;

            builder.push(
                StyleProperty::FontSize(span.style.font_size),
                range.clone()
            );

            builder.push(
                StyleProperty::FontWeight(
                    ParleyFontWeight::new(span.style.font_weight.0)
                ),
                range.clone(),
            );

            builder.push(
                StyleProperty::FontStyle(
                    match span.style.font_style {
                        FontStyle::Normal => ParleyFontStyle::Normal,
                        FontStyle::Italic => ParleyFontStyle::Italic,
                        FontStyle::Oblique => ParleyFontStyle::Oblique(None),
                    }
                ),
                range.clone(),
            );

            builder.push(
                StyleProperty::LineHeight(
                    ParleyLineHeight::FontSizeRelative(span.style.line_height)
                ),
                range.clone(),
            );

            if span.style.letter_spacing != 0.0 {
                builder.push(
                    StyleProperty::LetterSpacing(span.style.letter_spacing),
                    range.clone(),
                );
            }

            {
                let mut families: Vec<FontFamily<'_>> = Vec::new();

                if let Some(font_identifier) = span.style.font_id {
                    if let Some(loaded_font) = self.font_store.get(font_identifier) {
                        families.push(
                            FontFamily::Named(loaded_font.family_name.as_str().into())
                        );
                    }
                }

                for family_name in &span.style.font_families {
                    families.push(FontFamily::Named(family_name.as_str().into()));
                }

                if !families.is_empty() {
                    builder.push(
                        StyleProperty::FontStack(FontStack::List(families.into())),
                        range.clone(),
                    );
                }
            }

            builder.push(
                StyleProperty::Brush(span.style.color),
                range.clone()
            );

            byte_offset = end;
        }

        let mut layout: Layout<[u8; 4]> = builder.build(full_text);
        layout.break_all_lines(max_width);
        layout.align(
            max_width,
            to_parley_alignment(alignment),
            AlignmentOptions::default()
        );

        Ok(layout)
    }

    fn convert_layout(
        &mut self,
        layout: &Layout<[u8; 4]>,
        spans: &[Span],
        alignment: TextAlign,
        max_width: Option<f32>,
    ) -> Result<ParagraphLayout> {
        let span_ranges = build_span_byte_ranges(spans);

        let mut glyphs: Vec<PositionedGlyph> = Vec::new();
        let mut lines: Vec<LineMetrics> = Vec::new();

        for line in layout.lines() {
            let line_metrics = line.metrics();
            let baseline_y = line_metrics.baseline;
            let ascender = line_metrics.ascent;
            let y_top = baseline_y - ascender;

            lines.push(LineMetrics {
                y_top,
                height: line_metrics.line_height,
                ascender,
                descender: line_metrics.descent,
                line_gap: line_metrics.leading,
            });

            for item in line.items() {
                let glyph_run = match item {
                    PositionedLayoutItem::GlyphRun(glyph_run) => glyph_run,

                    PositionedLayoutItem::InlineBox(inline_box) => {
                        log::debug!(
                            "InlineBox пропущен: identifier={} x={:.1} y={:.1} \
                             width={:.1} height={:.1}",
                            inline_box.id,
                            inline_box.x,
                            inline_box.y,
                            inline_box.width,
                            inline_box.height
                        );

                        continue;
                    }
                };

                let run = glyph_run.run();
                let color = glyph_run.style().brush;

                let run_metrics = run.metrics();
                let run_ascender = run_metrics.ascent;
                let run_baseline = glyph_run.baseline();
                let run_y_top = run_baseline - run_ascender;
                let font_size = run.font_size();
                let run_x_offset = glyph_run.offset();

                let font_data: Arc<Vec<u8>> = Arc::new(run.font().data.as_ref().to_vec());
                let font_face_index: u32 = run.font().index;

                let font_family = {
                    let data = run.font().data.as_ref();

                    if let Ok(face) = ttf_parser::Face::parse(data, run.font().index) {
                        let names = face.names();

                        let typographic = names
                            .clone()
                            .into_iter()
                            .find(|name| name.name_id == ttf_parser::name_id::TYPOGRAPHIC_FAMILY);

                        let family_name = if let Some(name) = typographic {
                            name.to_string()
                        } else if let Some(name) = names
                            .into_iter()
                            .find(|name| name.name_id == ttf_parser::name_id::FAMILY)
                        {
                            name.to_string()
                        } else {
                            None
                        };

                        family_name.unwrap_or_default()
                    } else {
                        String::new()
                    }
                };

                let text_range = run.text_range();
                let mut cursor_x = run_x_offset;

                for glyph in glyph_run.glyphs() {
                    let byte_approx = text_range.start + glyph.style_index as usize;
                    let codepoint = recover_codepoint(&span_ranges, byte_approx);
                    let is_emoji = is_emoji_codepoint(codepoint);

                    let font_source = if glyph.id == 0 {
                        if let Some(user_fallback) = self.font_store.find_user_fallback(codepoint) {
                            GlyphFont::Fontique {
                                data: user_fallback.data,
                                face_index: user_fallback.face_index,
                                family_name: user_fallback.family_name,
                            }
                        } else if let Some((path, face_index)) = self.font_store.find_fallback(codepoint) {
                            GlyphFont::System {
                                path,
                                face_index,
                            }
                        } else {
                            if is_emoji {
                                log::warn!(
                                    "Нет фаллбека для emoji U+{:04X}",
                                    codepoint as u32
                                );
                            } else {
                                log::debug!(
                                    "Нет фаллбека для U+{:04X}",
                                    codepoint as u32
                                );
                            }

                            GlyphFont::Fontique {
                                data: Arc::clone(&font_data),
                                face_index: font_face_index,
                                family_name: font_family.clone(),
                            }
                        }
                    } else {
                        GlyphFont::Fontique {
                            data: Arc::clone(&font_data),
                            face_index: font_face_index,
                            family_name: font_family.clone(),
                        }
                    };

                    let absolute_x = cursor_x + glyph.x;

                    glyphs.push(PositionedGlyph {
                        glyph_identifier: glyph.id as u32,
                        font: font_source,
                        x: absolute_x,
                        y: run_y_top,
                        ascender: run_ascender,
                        size: font_size,
                        color,
                        advance: glyph.advance,
                        codepoint,
                        is_emoji,
                        style_index: glyph.style_index,
                    });

                    cursor_x += glyph.advance;
                }
            }
        }

        Ok(ParagraphLayout {
            glyphs,
            metrics: ParagraphMetrics {
                width: layout.width(),
                height: layout.height(),
                line_count: lines.len(),
                lines,
            },
            alignment,
            max_width,
        })
    }
}

impl Default for LayoutEngine {
    fn default() -> Self {
        Self::new()
    }
}

// Утилиты

// Start_byte, end_byte, span_text для каждого спана
fn build_span_byte_ranges(spans: &[Span]) -> Vec<(usize, usize, &str)> {
    let mut offset = 0usize;

    spans
        .iter()
        .map(|span| {
            let start = offset;
            offset += span.text.len();

            (start, offset, span.text.as_str())
        })
        .collect()
}

// Восстанавливает char по приближённому byte offset ищет span содержащий данный
// offset, затем находит char в нём
fn recover_codepoint(
    ranges: &[(usize, usize, &str)],
    byte_offset: usize
) -> char {
    for &(start, end, text) in ranges {
        if byte_offset >= start && byte_offset < end {
            let local_offset = byte_offset - start;
            let clamped_offset = clamp_to_char_boundary(text.as_bytes(), local_offset);

            return text[clamped_offset..]
                .chars()
                .next()
                .unwrap_or('\u{FFFD}');
        }
    }

    ranges
        .last()
        .and_then(|(_, _, text)| text.chars().last())
        .unwrap_or('\u{FFFD}')
}

// Откатывает offset к началу UTF-8 символа
fn clamp_to_char_boundary(bytes: &[u8], mut offset: usize) -> usize {
    if offset >= bytes.len() {
        return bytes.len().saturating_sub(1);
    }

    while offset > 0 && (bytes[offset] & 0xC0) == 0x80 {
        offset -= 1;
    }

    offset
}

// Определяет является ли codepoint эмодзи
fn is_emoji_codepoint(character: char) -> bool {
    let codepoint = character as u32;

    matches!(codepoint,
        0x00A9 | 0x00AE |
        0x203C | 0x2049 |
        0x2122 | 0x2139 |
        0x2194..=0x2199 |
        0x21A9..=0x21AA |
        0x231A..=0x231B |
        0x2328 | 0x23CF |
        0x23E9..=0x23F3 |
        0x23F8..=0x23FA |
        0x24C2 |
        0x25AA..=0x25AB |
        0x25B6 | 0x25C0 |
        0x25FB..=0x25FE |
        0x2600..=0x27BF |
        0x2934..=0x2935 |
        0x2B00..=0x2BFF |
        0x3030 | 0x303D |
        0x3297 | 0x3299 |
        0x1F000..=0x1F02F |
        0x1F0A0..=0x1F0FF |
        0x1F100..=0x1F1FF |
        0x1F200..=0x1F2FF |
        0x1F300..=0x1F9FF |
        0x1FA00..=0x1FAFF
    )
}

fn to_parley_alignment(alignment: TextAlign) -> Alignment {
    match alignment {
        TextAlign::Left => Alignment::Start,
        TextAlign::Right => Alignment::End,
        TextAlign::Center => Alignment::Center,
        TextAlign::Justify => Alignment::Justify,
    }
}

fn compute_styles_hash(spans: &[Span]) -> u64 {
    use std::hash::{Hash, Hasher};
    use ahash::AHasher;

    let mut hasher = AHasher::default();

    for span in spans {
        span.style.font_size.to_bits().hash(&mut hasher);
        span.style.font_weight.0.to_bits().hash(&mut hasher);
        span.style.color.hash(&mut hasher);
        span.style.line_height.to_bits().hash(&mut hasher);
        span.style.letter_spacing.to_bits().hash(&mut hasher);
        (span.style.font_style as u8).hash(&mut hasher);
        span.style.underline.hash(&mut hasher);
        span.style.strikethrough.hash(&mut hasher);

        for family_name in &span.style.font_families {
            family_name.hash(&mut hasher);
        }

        if let Some(identifier) = span.style.font_id {
            identifier.as_usize().hash(&mut hasher);
        }
    }

    hasher.finish()
}

fn rebuild_layout_from_glyphs(
    glyphs: Vec<PositionedGlyph>,
    alignment: TextAlign,
    max_width: Option<f32>,
) -> ParagraphLayout {
    let width = glyphs
        .iter()
        .map(|glyph| glyph.x + glyph.advance)
        .fold(0.0f32, f32::max);

    let height = glyphs
        .iter()
        .map(|glyph| glyph.y + glyph.size)
        .fold(0.0f32, f32::max);

    ParagraphLayout {
        glyphs,
        metrics: ParagraphMetrics {
            width,
            height,
            line_count: 0,
            lines: vec![],
        },
        alignment,
        max_width,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use span::Span;
    use std::sync::Arc;

    #[test]
    fn engine_default_scale() {
        assert_eq!(LayoutEngine::new().scale, 1.0);
    }

    #[test]
    fn empty_spans_ok() {
        let mut engine = LayoutEngine::new();

        let result = engine.layout_paragraph(
            &[],
            None,
            TextAlign::Left
        ).unwrap();

        assert_eq!(result.glyph_count(), 0);
    }

    #[test]
    fn empty_text_ok() {
        let mut engine = LayoutEngine::new();

        let result = engine.layout_paragraph(
            &[Span::new("")],
            None,
            TextAlign::Left
        ).unwrap();

        assert_eq!(result.glyph_count(), 0);
    }

    #[test]
    fn clamp_boundary_ascii() {
        let bytes = b"hello";

        assert_eq!(clamp_to_char_boundary(bytes, 0), 0);
        assert_eq!(clamp_to_char_boundary(bytes, 4), 4);
    }

    #[test]
    fn clamp_boundary_utf8() {
        let string = "Привет";
        let bytes = string.as_bytes();

        assert_eq!(clamp_to_char_boundary(bytes, 0), 0);
        assert_eq!(clamp_to_char_boundary(bytes, 1), 0);
        assert_eq!(clamp_to_char_boundary(bytes, 2), 2);
        assert_eq!(clamp_to_char_boundary(bytes, 3), 2);
    }

    #[test]
    fn recover_codepoint_basic() {
        let spans = vec![
            Span::new("AB"),
            Span::new("CD")
        ];

        let ranges = build_span_byte_ranges(&spans);

        assert_eq!(recover_codepoint(&ranges, 0), 'A');
        assert_eq!(recover_codepoint(&ranges, 1), 'B');
        assert_eq!(recover_codepoint(&ranges, 2), 'C');
        assert_eq!(recover_codepoint(&ranges, 3), 'D');
    }

    #[test]
    fn recover_codepoint_multibyte() {
        let spans = vec![Span::new("🦀A")];
        let ranges = build_span_byte_ranges(&spans);

        assert_eq!(recover_codepoint(&ranges, 0), '🦀');
        assert_eq!(recover_codepoint(&ranges, 1), '🦀');
        assert_eq!(recover_codepoint(&ranges, 4), 'A');
    }

    #[test]
    fn is_emoji_correct() {
        assert!(is_emoji_codepoint('🦀'));
        assert!(is_emoji_codepoint('🌍'));
        assert!(is_emoji_codepoint('©'));
        assert!(!is_emoji_codepoint('A'));
        assert!(!is_emoji_codepoint('я'));
    }

    #[test]
    fn styles_hash_deterministic() {
        let spans = vec![Span::new("x").font_size(16.0)];

        assert_eq!(
            compute_styles_hash(&spans),
            compute_styles_hash(&spans)
        );
    }

    #[test]
    fn styles_hash_differs_by_size() {
        let spans1 = vec![Span::new("x").font_size(16.0)];
        let spans2 = vec![Span::new("x").font_size(24.0)];

        assert_ne!(
            compute_styles_hash(&spans1),
            compute_styles_hash(&spans2)
        );
    }

    #[test]
    fn layout_english() {
        let mut engine = LayoutEngine::new();

        let result = engine.layout_paragraph(
            &[Span::new("Hello").font_size(16.0)],
            None,
            TextAlign::Left
        ).unwrap();

        assert!(result.glyph_count() > 0);
    }

    #[test]
    fn layout_fontique_glyphs_have_data() {
        let mut engine = LayoutEngine::new();

        let result = engine.layout_paragraph(
            &[Span::new("Hello").font_size(16.0)],
            None,
            TextAlign::Left
        ).unwrap();

        assert!(result.glyph_count() > 0);

        for glyph in result.glyphs() {
            match &glyph.font {
                GlyphFont::Fontique { data, .. } => {
                    assert!(
                        !data.is_empty(),
                        "Glyph identifier={} codepoint='{}': font data is empty",
                        glyph.glyph_identifier,
                        glyph.codepoint
                    );

                    let magic = &data[..4.min(data.len())];

                    let is_valid = matches!(magic,
                        [0x00, 0x01, 0x00, 0x00] |
                        [0x4F, 0x54, 0x54, 0x4F] |
                        [0x74, 0x74, 0x63, 0x66] |
                        [0x74, 0x72, 0x75, 0x65]
                    );

                    assert!(
                        is_valid,
                        "Glyph identifier={} codepoint='{}': invalid font magic: {:02X?}",
                        glyph.glyph_identifier,
                        glyph.codepoint,
                        magic
                    );
                }

                GlyphFont::System { path, .. } => {
                    assert!(
                        path.exists() || !path.as_os_str().is_empty(),
                        "System font path is empty or does not exist"
                    );
                }

                GlyphFont::User { .. } => {}
            }
        }
    }

    #[test]
    fn layout_fontique_arc_shared_within_run() {
        let mut engine = LayoutEngine::new();

        let result = engine.layout_paragraph(
            &[Span::new("AAA").font_size(16.0)],
            None,
            TextAlign::Left
        ).unwrap();

        let fontique_glyphs: Vec<_> = result
            .glyphs()
            .filter(|glyph| matches!(glyph.font, GlyphFont::Fontique { .. }))
            .collect();

        if fontique_glyphs.len() >= 2 {
            let data0 = fontique_glyphs[0].font.data().unwrap();
            let data1 = fontique_glyphs[1].font.data().unwrap();

            assert!(
                Arc::ptr_eq(data0, data1),
                "Glyphs from the same run should share Arc references to font data"
            );
        }
    }

    #[test]
    fn layout_y_top_less_than_baseline() {
        let mut engine = LayoutEngine::new();

        let result = engine.layout_paragraph(
            &[Span::new("A").font_size(16.0)],
            None,
            TextAlign::Left
        ).unwrap();

        let first_glyph = result.glyphs().next();

        if let Some(glyph) = first_glyph {
            assert!(
                glyph.y < glyph.baseline_y(),
                "y={} should be less than baseline_y={}",
                glyph.y,
                glyph.baseline_y()
            );
        }
    }

    #[test]
    fn layout_multiline() {
        let mut engine = LayoutEngine::new();

        let result = engine.layout_paragraph(
            &[Span::new("Hello World this is a long text that should wrap").font_size(16.0)],
            Some(80.0),
            TextAlign::Left
        ).unwrap();

        assert!(result.line_count() > 1);
    }

    #[test]
    fn layout_cache_hit() {
        let mut engine = LayoutEngine::new();
        let spans = vec![Span::new("cache").font_size(16.0)];

        let result1 = engine.layout_paragraph(
            &spans,
            None,
            TextAlign::Left
        ).unwrap();

        let result2 = engine.layout_paragraph(
            &spans,
            None,
            TextAlign::Left
        ).unwrap();

        assert_eq!(result1.glyph_count(), result2.glyph_count());
    }

    #[test]
    fn layout_rtl_arabic() {
        let mut engine = LayoutEngine::new();

        let result = engine.layout_paragraph(
            &[Span::new("مرحبا بالعالم").font_size(16.0)],
            None,
            TextAlign::Right
        ).unwrap();

        assert!(result.glyph_count() > 0);
    }

    #[test]
    fn layout_emoji_is_marked() {
        let mut engine = LayoutEngine::new();

        let result = engine.layout_paragraph(
            &[Span::new("A🦀B").font_size(20.0)],
            None,
            TextAlign::Left
        ).unwrap();

        let has_emoji = result
            .glyphs()
            .any(|glyph| glyph.is_emoji);

        assert!(has_emoji, "Expected glyphs with is_emoji=true");
    }

    #[test]
    fn layout_colors_preserved() {
        let mut engine = LayoutEngine::new();

        let result = engine.layout_paragraph(
            &[
                Span::new("Red").font_size(16.0).color(255, 0, 0, 255),
                Span::new("Blue").font_size(16.0).color(0, 0, 255, 255),
            ],
            None,
            TextAlign::Left
        ).unwrap();

        let has_red = result
            .glyphs()
            .any(|glyph| glyph.color[0] == 255 && glyph.color[2] == 0);

        let has_blue = result
            .glyphs()
            .any(|glyph| glyph.color[2] == 255 && glyph.color[0] == 0);

        assert!(has_red, "Red color was not propagated to glyphs");
        assert!(has_blue, "Blue color was not propagated to glyphs");
    }
}
