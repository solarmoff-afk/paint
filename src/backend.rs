// Часть проекта Paint с открытым исходным кодом
// Лицензия EPL 2.0, подробнее в файле LICENSE. Copyright (c) 2026 MoonWalk

use crate::error::Result;
use crate::layout::paragraph::PositionedGlyph;
use image::RgbaImage;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineCap {
    #[default]
    Butt,
    Round,
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FillRule {
    #[default]
    NonZero,
    EvenOdd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BooleanOp {
    Union,
    Intersect,
    Difference,
    Xor,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PathCommand {
    MoveTo {
        x: f32,
        y: f32,
    },

    LineTo {
        x: f32,
        y: f32,
    },

    QuadTo {
        control_x: f32,
        control_y: f32,
        x: f32,
        y: f32,
    },

    CubicTo {
        control1_x: f32,
        control1_y: f32,
        control2_x: f32,
        control2_y: f32,
        x: f32,
        y: f32,
    },

    Close,
}

// Векторный путь с настройками отрисовки
#[derive(Debug, Clone)]
pub struct VectorPath {
    pub commands: Vec<PathCommand>,
    pub fill_rule: FillRule,
    pub stroke_width: Option<f32>,
    pub line_cap: LineCap,
    pub line_join: LineJoin,
    pub fill_color: Option<[u8; 4]>,
    pub stroke_color: Option<[u8; 4]>,
}

impl VectorPath {
    pub fn new() -> Self {
        Self {
            commands: Vec::new(),
            fill_rule: FillRule::default(),
            stroke_width: None,
            line_cap: LineCap::default(),
            line_join: LineJoin::default(),
            fill_color: Some([0, 0, 0, 255]),
            stroke_color: None,
        }
    }

    pub fn move_to(mut self, x: f32, y: f32) -> Self {
        self.commands.push(PathCommand::MoveTo {
            x,
            y,
        });

        self
    }

    pub fn line_to(mut self, x: f32, y: f32) -> Self {
        self.commands.push(PathCommand::LineTo {
            x,
            y,
        });

        self
    }

    pub fn quad_to(
        mut self,
        control_x: f32,
        control_y: f32,
        x: f32,
        y: f32
    ) -> Self {
        self.commands.push(PathCommand::QuadTo {
            control_x,
            control_y,
            x,
            y,
        });

        self
    }

    pub fn cubic_to(
        mut self,
        control1_x: f32,
        control1_y: f32,
        control2_x: f32,
        control2_y: f32,
        x: f32,
        y: f32
    ) -> Self {
        self.commands.push(PathCommand::CubicTo {
            control1_x,
            control1_y,
            control2_x,
            control2_y,
            x,
            y,
        });

        self
    }

    pub fn close(mut self) -> Self {
        self.commands.push(PathCommand::Close);

        self
    }

    pub fn fill(mut self, red: u8, green: u8, blue: u8, alpha: u8) -> Self {
        self.fill_color = Some([red, green, blue, alpha]);

        self
    }

    pub fn stroke(
        mut self,
        width: f32,
        red: u8,
        green: u8,
        blue: u8,
        alpha: u8
    ) -> Self {
        self.stroke_width = Some(width);
        self.stroke_color = Some([red, green, blue, alpha]);

        self
    }

    pub fn no_fill(mut self) -> Self {
        self.fill_color = None;

        self
    }
}

impl Default for VectorPath {
    fn default() -> Self {
        Self::new()
    }
}

// Трейт растеризатора
pub trait RasterBackend {
    fn create_image(&self, width: u32, height: u32) -> RgbaImage;

    fn render_glyph(
        &self,
        image: &mut RgbaImage,
        glyph: &PositionedGlyph
    ) -> Result<()>;

    fn render_path(
        &self,
        image: &mut RgbaImage,
        path: &VectorPath
    ) -> Result<()>;

    fn render_boolean_op(
        &self,
        image: &mut RgbaImage,
        path_a: &VectorPath,
        path_b: &VectorPath,
        operation: BooleanOp,
    ) -> Result<()> {
        let _ = (image, path_a, path_b, operation);

        Err(
            crate::error::Error::Backend(
                "Boolean operations are not supported by this backend".into()
            )
        )
    }
}

// Отладочный бэкенд логирует через log и не рисует пиксели
#[derive(Debug, Default)]
pub struct DebugBackend {
    pub verbose: bool,
}

impl DebugBackend {
    pub fn new() -> Self {
        Self {
            verbose: false,
        }
    }

    pub fn verbose() -> Self {
        Self {
            verbose: true,
        }
    }
}

impl RasterBackend for DebugBackend {
    fn create_image(&self, width: u32, height: u32) -> RgbaImage {
        log::debug!(
            "[DebugBackend] create_image: {}×{}",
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
        if self.verbose {
            let font_description = match &glyph.font {
                crate::layout::paragraph::GlyphFont::User {
                    identifier,
                    path,
                    face_index,
                } => {
                    format!(
                        "User(identifier={identifier}, face_index={face_index}, {})",
                        path.display()
                    )
                }

                crate::layout::paragraph::GlyphFont::System {
                    path,
                    face_index,
                } => {
                    format!(
                        "System(face_index={face_index}, {})",
                        path.display()
                    )
                }

                crate::layout::paragraph::GlyphFont::Fontique {
                    face_index,
                    family_name,
                    data,
                } => {
                    format!(
                        "Fontique(\"{family_name}\", face_index={face_index}, {} bytes)",
                        data.len()
                    )
                }
            };

            log::trace!(
                "[DebugBackend] glyph identifier={} codepoint=U+{:04X}('{}') \
                 position_x={:.1} position_y={:.1} baseline={:.1} size={:.1} \
                 is_emoji={} color={:?} font={}",
                glyph.glyph_identifier,
                glyph.codepoint as u32,
                glyph.codepoint,
                glyph.x,
                glyph.y,
                glyph.baseline_y(),
                glyph.size,
                glyph.is_emoji,
                glyph.color,
                font_description,
            );
        } else {
            log::debug!(
                "[DebugBackend] glyph identifier={} codepoint='{}' \
                 position_x={:.1} position_y={:.1}",
                glyph.glyph_identifier,
                glyph.codepoint,
                glyph.x,
                glyph.y,
            );
        }

        let _ = image;

        Ok(())
    }

    fn render_path(
        &self,
        image: &mut RgbaImage,
        path: &VectorPath
    ) -> Result<()> {
        log::debug!(
            "[DebugBackend] render_path: {} commands fill_color={:?} stroke_color={:?}",
            path.commands.len(),
            path.fill_color,
            path.stroke_color,
        );

        let _ = image;

        Ok(())
    }

    fn render_boolean_op(
        &self,
        image: &mut RgbaImage,
        path_a: &VectorPath,
        path_b: &VectorPath,
        operation: BooleanOp,
    ) -> Result<()> {
        log::debug!(
            "[DebugBackend] boolean operation {:?}: {} + {} commands",
            operation,
            path_a.commands.len(),
            path_b.commands.len(),
        );

        let _ = image;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_builder() {
        let path = VectorPath::new()
            .move_to(0.0, 0.0)
            .line_to(100.0, 0.0)
            .close()
            .fill(255, 0, 0, 255)
            .stroke(2.0, 0, 0, 0, 255);

        assert_eq!(path.commands.len(), 3);
        assert_eq!(path.fill_color, Some([255, 0, 0, 255]));
        assert_eq!(path.stroke_width, Some(2.0));
    }

    #[test]
    fn no_fill() {
        assert!(VectorPath::new().no_fill().fill_color.is_none());
    }

    #[test]
    fn debug_backend_transparent_image() {
        let backend = DebugBackend::new();
        let image = backend.create_image(4, 4);

        assert!(image.pixels().all(|pixel| pixel[3] == 0));
    }

    #[test]
    fn debug_backend_render_path_ok() {
        let backend = DebugBackend::new();
        let mut image = backend.create_image(10, 10);

        let result = backend.render_path(
            &mut image,
            &VectorPath::new().move_to(0.0, 0.0).close()
        );

        assert!(result.is_ok());
    }

    #[test]
    fn debug_backend_boolean_operation_ok() {
        let backend = DebugBackend::new();
        let mut image = backend.create_image(10, 10);
        let path = VectorPath::new();

        let result = backend.render_boolean_op(
            &mut image,
            &path,
            &path,
            BooleanOp::Union
        );

        assert!(result.is_ok());
    }

    #[test]
    fn defaults() {
        assert_eq!(LineCap::default(), LineCap::Butt);
        assert_eq!(LineJoin::default(), LineJoin::Miter);
        assert_eq!(FillRule::default(), FillRule::NonZero);
    }
}
