// Часть проекта MoonPaint с открытым исходным кодом
// Лицензия EPL 2.0, подробнее в файле LICENSE. Copyright (c) 2026 MoonWalk

use crate::error::{Error, Result};
use ahash::AHashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

// FontId
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FontId(pub(crate) usize);

impl FontId {
    pub fn as_usize(self) -> usize {
        self.0
    }
}

impl std::fmt::Display for FontId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "FontId({})", self.0)
    }
}

// LoadedFont
#[derive(Clone)]
pub struct LoadedFont {
    pub data: Arc<Vec<u8>>,
    pub path: Option<PathBuf>,
    pub family_name: String,
    pub face_index: u32,
    pub coverage: CoverageSet,
    pub is_color: bool,
}

impl std::fmt::Debug for LoadedFont {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LoadedFont")
            .field("family_name", &self.family_name)
            .field("path", &self.path)
            .field("face_index", &self.face_index)
            .field("is_color", &self.is_color)
            .finish_non_exhaustive()
    }
}

// CoverageSet, компактное хранилище Unicode-диапазонов шрифта
#[derive(Clone, Default)]
pub struct CoverageSet {
    ranges: Vec<(u32, u32)>,
}

impl CoverageSet {
    pub fn new() -> Self {
        Self::default()
    }

    // Проверяет наличие codepoint, бинарный поиск
    pub fn contains(&self, codepoint: u32) -> bool {
        match self.ranges.binary_search_by_key(&codepoint, |&(start, _)| start) {
            Ok(_) => true,

            Err(index) => {
                index > 0 && self.ranges[index - 1].1 >= codepoint
            }
        }
    }

    // Строит покрытие из ttf-parser Face
    pub fn from_face(face: &ttf_parser::Face<'_>) -> Self {
        let mut set = Self::new();

        if let Some(tables) = face.tables().cmap {
            if let Some(subtable) = best_cmap_subtable(&tables) {
                subtable.codepoints(|codepoint| set.ranges.push((codepoint, codepoint)));

                set.compact();
            }
        }

        set
    }

    fn compact(&mut self) {
        if self.ranges.len() < 2 {
            return;
        }

        self.ranges.sort_unstable_by_key(|&(start, _)| start);

        let mut compacted: Vec<(u32, u32)> = Vec::with_capacity(self.ranges.len() / 4 + 1);

        for (start, end) in self.ranges.drain(..) {
            match compacted.last_mut() {
                Some(last) if start <= last.1 + 1 => {
                    last.1 = last.1.max(end);
                }

                _ => {
                    compacted.push((start, end));
                }
            }
        }

        self.ranges = compacted;
    }
}

impl std::fmt::Debug for CoverageSet {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "CoverageSet({} ranges)", self.ranges.len())
    }
}

fn best_cmap_subtable<'a>(
    tables: &'a ttf_parser::cmap::Table<'a>,
) -> Option<ttf_parser::cmap::Subtable<'a>> {
    use ttf_parser::PlatformId;

    let mut best: Option<ttf_parser::cmap::Subtable<'_>> = None;
    let mut best_score = 0u8;

    for subtable in tables.subtables {
        let score = match (subtable.platform_id, subtable.encoding_id) {
            (PlatformId::Unicode, 6) => 6,
            (PlatformId::Unicode, 4) => 5,
            (PlatformId::Windows, 10) => 4,
            (PlatformId::Unicode, 3) => 3,
            (PlatformId::Windows, 1) => 2,
            (PlatformId::Unicode, _) => 1,
            _ => 0,
        };

        if score > best_score {
            best_score = score;
            best = Some(subtable);
        }
    }

    best
}

// SystemFontEntry
#[derive(Debug, Clone)]
struct SystemFontEntry {
    path: PathBuf,
    face_index: u32,
    #[allow(dead_code)]
    family_name: String,
    coverage: CoverageSet,
    is_color: bool,
}

// FontStore
pub struct FontStore {
    user_fonts: Vec<LoadedFont>,
    system_fonts: Vec<SystemFontEntry>,
    fallback_cache: AHashMap<u32, Option<usize>>,
}

impl FontStore {
    pub fn new() -> Self {
        let mut store = Self {
            user_fonts: Vec::new(),
            system_fonts: Vec::new(),
            fallback_cache: AHashMap::new(),
        };

        store.scan_system_fonts();

        store
    }

    // Загрузка пользовательских шрифтов

    pub fn load_file(&mut self, path: impl AsRef<Path>) -> Result<FontId> {
        let path = path.as_ref();
        let data = std::fs::read(path).map_err(|error| {
            Error::FontLoad(format!("{}: {}", path.display(), error))
        })?;

        self.load_data(Arc::new(data), Some(path.to_path_buf()), 0)
    }

    pub fn load_data(
        &mut self,
        data: Arc<Vec<u8>>,
        path: Option<PathBuf>,
        face_index: u32,
    ) -> Result<FontId> {
        let face = ttf_parser::Face::parse(&data, face_index)
            .map_err(|error| Error::FontParse(format!("{error:?}")))?;

        let family_name = extract_family_name(&face).unwrap_or_else(|| "Unknown".into());
        let coverage = CoverageSet::from_face(&face);
        let is_color = is_color_font(&face);
        let identifier = FontId(self.user_fonts.len());

        log::debug!(
            "Загружен шрифт: {} ({})",
            family_name,
            identifier
        );

        self.user_fonts.push(LoadedFont {
            data,
            path,
            family_name,
            face_index,
            coverage,
            is_color,
        });

        Ok(identifier)
    }

    pub fn get(&self, identifier: FontId) -> Option<&LoadedFont> {
        self.user_fonts.get(identifier.0)
    }

    pub fn user_count(&self) -> usize {
        self.user_fonts.len()
    }

    pub fn system_count(&self) -> usize {
        self.system_fonts.len()
    }

    // Per-glyph фаллбек

    // Ищет среди пользовательских шрифтов тот что покрывает codepoint
    // Приоритет цветные шрифты для эмодзи
    // Возвращает Arc с данными шрифта и face_index
    pub fn find_user_fallback(&self, character: char) -> Option<LoadedFont> {
        let codepoint = character as u32;

        self.user_fonts
            .iter()
            .find(|font| font.is_color && font.coverage.contains(codepoint))
            .or_else(|| {
                self.user_fonts
                    .iter()
                    .find(|font| font.coverage.contains(codepoint))
            })
            .cloned()
    }

    // Ищет системный шрифт с данным codepoint
    // Приоритет цветные шрифты для эмодзи
    pub fn find_fallback(&mut self, character: char) -> Option<(PathBuf, u32)> {
        let codepoint = character as u32;

        if let Some(&cached) = self.fallback_cache.get(&codepoint) {
            return cached.map(|index| {
                let entry = &self.system_fonts[index];

                (entry.path.clone(), entry.face_index)
            });
        }

        let index = self.system_fonts
            .iter()
            .enumerate()
            .find(|(_, entry)| entry.is_color && entry.coverage.contains(codepoint))
            .map(|(index, _)| index)
            .or_else(|| {
                self.system_fonts
                    .iter()
                    .enumerate()
                    .find(|(_, entry)| entry.coverage.contains(codepoint))
                    .map(|(index, _)| index)
            });

        self.fallback_cache.insert(codepoint, index);

        index.map(|index| {
            let entry = &self.system_fonts[index];

            (entry.path.clone(), entry.face_index)
        })
    }

    // Сканирование системных шрифтов

    fn scan_system_fonts(&mut self) {
        for directory in system_font_directories() {
            if directory.exists() {
                self.scan_directory(&directory);
            }
        }

        log::info!(
            "Системных шрифтов проиндексировано: {}",
            self.system_fonts.len()
        );
    }

    fn scan_directory(&mut self, directory: &Path) {
        let read_directory = match std::fs::read_dir(directory) {
            Ok(read_directory) => read_directory,

            Err(error) => {
                log::debug!(
                    "Не удалось читать {}: {}",
                    directory.display(),
                    error
                );

                return;
            }
        };

        for entry in read_directory.flatten() {
            let path = entry.path();

            if path.is_dir() {
                self.scan_directory(&path);
            } else if is_supported_font_extension(&path) {
                self.index_file(&path);
            }
        }
    }

    fn index_file(&mut self, path: &Path) {
        let data = match std::fs::read(path) {
            Ok(data) => data,

            Err(error) => {
                log::trace!(
                    "Пропускаем {}: {}",
                    path.display(),
                    error
                );

                return;
            }
        };

        let face_count = ttf_parser::fonts_in_collection(&data).unwrap_or(1);

        for face_index in 0..face_count {
            let face = match ttf_parser::Face::parse(&data, face_index) {
                Ok(face) => face,

                Err(_) => {
                    continue;
                }
            };

            self.system_fonts.push(SystemFontEntry {
                path: path.to_path_buf(),
                face_index,
                family_name: extract_family_name(&face).unwrap_or_default(),
                coverage: CoverageSet::from_face(&face),
                is_color: is_color_font(&face),
            });
        }
    }
}

impl Default for FontStore {
    fn default() -> Self {
        Self::new()
    }
}

// Утилиты

fn system_font_directories() -> Vec<PathBuf> {
    let mut directories: Vec<PathBuf> = Vec::new();

    #[cfg(target_os = "android")]
    {
        directories.push(PathBuf::from("/system/fonts"));
        directories.push(PathBuf::from("/system/font"));
        directories.push(PathBuf::from("/data/fonts"));
        directories.push(PathBuf::from("/apex/com.android.i18n/etc/fonts"));
        directories.push(PathBuf::from("/apex/com.android.art/etc/fonts"));
    }

    #[cfg(target_os = "linux")]
    {
        directories.push(PathBuf::from("/usr/share/fonts"));
        directories.push(PathBuf::from("/usr/local/share/fonts"));
        directories.push(PathBuf::from("/usr/share/X11/fonts"));

        if let Some(home) = std::env::var_os("HOME") {
            let home_path = PathBuf::from(&home);

            directories.push(home_path.join(".local/share/fonts"));
            directories.push(PathBuf::from(home).join(".fonts"));
        }
    }

    #[cfg(target_os = "macos")]
    {
        directories.push(PathBuf::from("/System/Library/Fonts"));
        directories.push(PathBuf::from("/Library/Fonts"));
        directories.push(PathBuf::from(
            "/System/Library/AssetsV2/com_apple_MobileAsset_Font7"
        ));

        if let Some(home) = std::env::var_os("HOME") {
            directories.push(PathBuf::from(home).join("Library/Fonts"));
        }
    }

    #[cfg(target_os = "ios")]
    {
        directories.push(PathBuf::from("/System/Library/Fonts"));
        directories.push(PathBuf::from("/var/mobile/Library/Fonts"));
    }

    #[cfg(target_os = "windows")]
    {
        let windows_directory = std::env::var_os("WINDIR")
            .unwrap_or_else(|| std::ffi::OsString::from("C:\\Windows"));

        directories.push(PathBuf::from(&windows_directory).join("Fonts"));

        if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
            directories.push(
                PathBuf::from(local_app_data).join("Microsoft\\Windows\\Fonts")
            );
        }
    }

    #[cfg(any(
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    {
        directories.push(PathBuf::from("/usr/local/share/fonts"));
        directories.push(PathBuf::from("/usr/share/fonts"));
        directories.push(PathBuf::from("/usr/X11R6/lib/X11/fonts"));

        if let Some(home) = std::env::var_os("HOME") {
            directories.push(PathBuf::from(home).join(".fonts"));
        }
    }

    directories
}

// Только форматы которые читает FreeType без внешних декодеров
// WOFF/WOFF2 намеренно исключены
fn is_supported_font_extension(path: &Path) -> bool {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some(extension) => {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "ttf" | "otf" | "ttc" | "otc"
            )
        }

        None => false,
    }
}

fn extract_family_name(face: &ttf_parser::Face<'_>) -> Option<String> {
    face.names()
        .into_iter()
        .filter(|name| {
            name.name_id == ttf_parser::name_id::FAMILY && name.is_unicode()
        })
        .find_map(|name| name.to_string())
}

fn is_color_font(face: &ttf_parser::Face<'_>) -> bool {
    let tables = face.tables();

    tables.colr.is_some() || tables.cbdt.is_some() || tables.sbix.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_identifier_display() {
        assert_eq!(FontId(42).to_string(), "FontId(42)");
        assert_eq!(FontId(0).as_usize(), 0);
    }

    #[test]
    fn coverage_contains_basic() {
        let mut coverage = CoverageSet::new();

        coverage.ranges.push(('a' as u32, 'z' as u32));

        assert!(coverage.contains('a' as u32));
        assert!(coverage.contains('m' as u32));
        assert!(coverage.contains('z' as u32));
        assert!(!coverage.contains('A' as u32));
    }

    #[test]
    fn coverage_compact_merges() {
        let mut coverage = CoverageSet::new();

        coverage.ranges.push((10, 20));
        coverage.ranges.push((30, 40));
        coverage.compact();

        assert_eq!(coverage.ranges.len(), 2);

        coverage.ranges.push((21, 29));
        coverage.compact();

        assert_eq!(coverage.ranges.len(), 1);
        assert_eq!(coverage.ranges[0], (10, 40));
    }

    #[test]
    fn coverage_boundary() {
        let mut coverage = CoverageSet::new();

        coverage.ranges.push((100, 200));
        coverage.ranges.push((300, 400));

        assert!(coverage.contains(100));
        assert!(coverage.contains(200));
        assert!(!coverage.contains(201));
        assert!(!coverage.contains(299));
        assert!(!coverage.contains(99));
        assert!(!coverage.contains(401));
    }

    #[test]
    fn font_store_new_no_panic() {
        let store = FontStore::new();

        let _ = store.system_count();
        let _ = store.user_count();
    }

    #[test]
    fn supported_extension() {
        assert!(is_supported_font_extension(Path::new("f.ttf")));
        assert!(is_supported_font_extension(Path::new("f.TTF")));
        assert!(is_supported_font_extension(Path::new("f.otf")));
        assert!(is_supported_font_extension(Path::new("f.ttc")));
        assert!(!is_supported_font_extension(Path::new("f.woff")));
        assert!(!is_supported_font_extension(Path::new("f.woff2")));
        assert!(!is_supported_font_extension(Path::new("f.png")));
        assert!(!is_supported_font_extension(Path::new("font")));
    }
}
