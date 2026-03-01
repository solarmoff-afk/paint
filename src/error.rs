// Часть проекта MoonPaint с открытым исходным кодом
// Лицензия EPL 2.0, подробнее в файле LICENSE. Copyright (c) 2026 MoonWalk

use thiserror::Error;

// Основной тип ошибки paragrapher
#[derive(Debug, Error)]
pub enum Error {
    // Ошибка при загрузке шрифта из файла
    #[error("Не удалось загрузить шрифт: {0}")]
    FontLoad(String),

    // Шрифт с указанным ID не найден
    #[error("Шрифт с ID {0} не найден")]
    FontNotFound(usize),

    // Ошибка парсинга данных шрифта
    #[error("Ошибка парсинга шрифта: {0}")]
    FontParse(String),

    // Ошибка IO при чтении файла шрифта
    #[error("Ошибка IO: {0}")]
    Io(#[from] std::io::Error),

    // Ошибка бэкенда растеризации
    #[error("Ошибка бэкенда: {0}")]
    Backend(String),

    // Ошибка при сканировании системных шрифтов
    #[error("Ошибка сканирования системных шрифтов: {0}")]
    SystemFontScan(String),
}

// Псевдоним Result для удобства
pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_error_display() {
        let e = Error::FontNotFound(42);
        assert!(e.to_string().contains("42"));

        let e = Error::FontLoad("файл не найден".into());
        assert!(e.to_string().contains("файл не найден"));
    }

    #[test]
    fn test_error_from_io() {
        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "не найден");
        let e: Error = io_err.into();
        assert!(matches!(e, Error::Io(_)));
    }
}
