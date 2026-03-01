// Часть проекта MoonPaint с открытым исходным кодом
// Лицензия EPL 2.0, подробнее в файле LICENSE. Copyright (c) 2026 MoonWalk

use crate::error::{Error, Result};
use crate::layout::paragraph::GlyphFont;
use ft::face::LoadFlag;
use ft::{Face, Library};
use lru::LruCache;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::Arc;

// Кэш открытых FT_Face
// Открытие Face дорого так как это IO и парсинг таблиц шрифта
// FaceCache держит LRU кэш из N открытых Face
// Источники шрифтов:
// GlyphFont::User или System ведут к FT_New_Face по пути к файлу
// GlyphFont::Fontique ведёт к FT_New_Memory_Face из Arc<Vec<u8>>
// Потокобезопасность: FaceCache не Send так как ft::Face содержит raw pointer
// Использовать только в одном потоке через FreeTypeBackend

// Ключ для идентификации Face в кэше
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum FaceKey {
    // Шрифт из файла
    File {
        path: PathBuf,
        face_index: u32,
    },

    // Шрифт из памяти, идентифицируем по адресу Arc
    Memory {
        pointer: usize,
        face_index: u32,
    },
}

impl FaceKey {
    fn from_font(font: &GlyphFont) -> Self {
        match font {
            GlyphFont::User {
                path,
                face_index,
                ..
            } => {
                FaceKey::File {
                    path: path.clone(),
                    face_index: *face_index,
                }
            }

            GlyphFont::System {
                path,
                face_index
            } => {
                FaceKey::File {
                    path: path.clone(),
                    face_index: *face_index,
                }
            }

            GlyphFont::Fontique {
                data,
                face_index,
                ..
            } => {
                FaceKey::Memory {
                    pointer: Arc::as_ptr(data) as usize,
                    face_index: *face_index,
                }
            }
        }
    }
}

// Запись в кэше: открытый Face и для Memory Arc с данными
struct FaceEntry {
    face: Face,

    // Для Memory-шрифтов держим Arc чтобы данные жили дольше Face
    // FreeType требует чтобы буфер жил дольше чем Face
    _data: Option<Arc<Vec<u8>>>,
}

// LRU кэш открытых FT_Face
pub struct FaceCache {
    library: Library,
    cache: LruCache<FaceKey, FaceEntry>,
}

impl FaceCache {
    pub fn new(capacity: usize) -> Result<Self> {
        let library = Library::init()
            .map_err(|error| Error::Backend(format!("FreeType initialization: {error}")))?;

        let capacity = NonZeroUsize::new(capacity)
            .unwrap_or(NonZeroUsize::new(1).unwrap());

        Ok(Self {
            library,
            cache: LruCache::new(capacity),
        })
    }

    // Возвращает открытый Face, открывая его если нужно
    // Переданное замыкание function вызывается с &mut Face и &Library и должно
    // выполнить все операции с Face внутри одного вызова
    // Это позволяет избежать borrow-конфликтов с кэшем
    pub fn with_face<F, T>(
        &mut self,
        font: &GlyphFont,
        function: F
    ) -> Result<T>
    where
        F: FnOnce(&mut Face, &Library) -> Result<T>,
    {
        let key = FaceKey::from_font(font);

        // Если нет в кэше открываем
        if !self.cache.contains(&key) {
            let entry = self.open_face(font)?;

            self.cache.put(key.clone(), entry);
        }

        // SAFETY: мы только что убедились что ключ есть в кэше
        let entry = self.cache
            .get_mut(&key)
            .unwrap();

        function(&mut entry.face, &self.library)
    }

    // Внутренние методы

    fn open_face(&self, font: &GlyphFont) -> Result<FaceEntry> {
        match font {
            GlyphFont::User {
                path,
                face_index,
                ..
            } |
            GlyphFont::System {
                path,
                face_index
            } => {
                let face = self.library
                    .new_face(path, *face_index as isize)
                    .map_err(|error| {
                        Error::Backend(
                            format!("FT_New_Face {}: {error}", path.display())
                        )
                    })?;

                log::debug!(
                    "Opened Face: {} face_index={}",
                    path.display(),
                    face_index
                );

                Ok(FaceEntry {
                    face,
                    _data: None,
                })
            }

            GlyphFont::Fontique {
                data,
                face_index,
                family_name,
            } => {
                // Клонируем Arc, FaceEntry держит его жизнь
                let data_arc = Arc::clone(data);

                let face = self.library
                    .new_memory_face(data_arc.as_ref().clone(), *face_index as isize)
                    .map_err(|error| {
                        Error::Backend(
                            format!(
                                "FT_New_Memory_Face \"{family_name}\" face_index={face_index}: {error}"
                            )
                        )
                    })?;

                log::debug!(
                    "Opened Memory Face: \"{}\" face_index={} ({} bytes)",
                    family_name,
                    face_index,
                    data.len()
                );

                Ok(FaceEntry {
                    face,
                    _data: Some(data_arc),
                })
            }
        }
    }
}

// FaceCache не Send из-за ft::Face содержащего raw pointer
// Это нормально так как FreeTypeBackend используется в одном потоке

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn face_cache_new_ok() {
        let cache = FaceCache::new(8);

        assert!(cache.is_ok(), "FreeType should initialize successfully");
    }

    #[test]
    fn face_key_from_user() {
        let font = GlyphFont::User {
            identifier: 0,
            path: PathBuf::from("/tmp/f.ttf"),
            face_index: 0,
        };

        let key = FaceKey::from_font(&font);

        assert!(matches!(key, FaceKey::File { .. }));
    }

    #[test]
    fn face_key_from_fontique_uses_pointer() {
        let data = Arc::new(vec![0u8; 64]);

        let font = GlyphFont::Fontique {
            data: Arc::clone(&data),
            face_index: 0,
            family_name: "Test".into(),
        };

        let key1 = FaceKey::from_font(&font);
        let key2 = FaceKey::from_font(&font);

        assert_eq!(
            key1,
            key2,
            "Same Arc should produce same key"
        );

        // Другой Arc даёт другой ключ даже с теми же байтами
        let data2 = Arc::new(vec![0u8; 64]);

        let font2 = GlyphFont::Fontique {
            data: data2,
            face_index: 0,
            family_name: "Test".into(),
        };

        let key3 = FaceKey::from_font(&font2);

        assert_ne!(
            key1,
            key3,
            "Different Arc references should produce different keys"
        );
    }
}
