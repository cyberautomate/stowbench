//! What the app remembers between visits.

use eframe::Storage;
use eframe::egui::ThemePreference;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Unit {
    #[default]
    Millimetres,
    Inches,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub unit: Unit,
    pub theme: ThemePreference,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            unit: Unit::Millimetres,
            theme: ThemePreference::System,
        }
    }
}

const UNIT: &str = "unit";
const THEME: &str = "theme";
/// How each choice is written in the settings file.
const UNITS: [(Unit, &str); 2] = [(Unit::Millimetres, "mm"), (Unit::Inches, "in")];
const THEMES: [(ThemePreference, &str); 3] = [
    (ThemePreference::System, "system"),
    (ThemePreference::Light, "light"),
    (ThemePreference::Dark, "dark"),
];

impl Settings {
    /// Anything that is missing or makes no sense gets its usual value.
    pub fn load(storage: Option<&dyn Storage>) -> Self {
        let usual = Self::default();
        let Some(storage) = storage else {
            return usual;
        };
        Self {
            unit: find(&UNITS, storage.get_string(UNIT)).unwrap_or(usual.unit),
            theme: find(&THEMES, storage.get_string(THEME)).unwrap_or(usual.theme),
        }
    }

    pub fn save(self, storage: &mut dyn Storage) {
        for (key, word) in [
            (UNIT, word(&UNITS, self.unit)),
            (THEME, word(&THEMES, self.theme)),
        ] {
            storage.set_string(key, word.to_owned());
        }
    }
}

fn find<T: Copy>(words: &[(T, &str)], saved: Option<String>) -> Option<T> {
    let saved = saved?;
    let found = words.iter().find(|(_, word)| *word == saved)?;
    Some(found.0)
}

fn word<T: PartialEq>(words: &[(T, &'static str)], value: T) -> &'static str {
    let found = words.iter().find(|(known, _)| *known == value);
    found.map_or("", |(_, word)| word)
}

impl Unit {
    pub const fn in_millimetres(self) -> f64 {
        match self {
            Self::Millimetres => 1.0,
            Self::Inches => 25.4,
        }
    }

    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Millimetres => "mm",
            Self::Inches => "in",
        }
    }

    /// Writes a length without the unit.
    pub fn number(self, millimetres: f64) -> String {
        let value = millimetres / self.in_millimetres();
        // An inch is long, so it needs one more digit to be as exact.
        let digits = match self {
            Self::Millimetres => 2,
            Self::Inches => 3,
        };
        format!("{value:.digits$}")
    }

    /// Writes a very small length, with the unit.
    pub fn small_length(self, millimetres: f64) -> String {
        let value = millimetres / self.in_millimetres();
        let digits = match self {
            Self::Millimetres => 3,
            Self::Inches => 4,
        };
        format!("{value:.digits$} {}", self.symbol())
    }

    /// Writes an area, given in square millimetres, with the unit.
    pub fn area(self, square_millimetres: f64) -> String {
        let value = square_millimetres / self.in_millimetres().powi(2);
        match self {
            Self::Millimetres => format!("{value:.0} mm²"),
            Self::Inches => format!("{value:.2} in²"),
        }
    }

    pub fn length(self, millimetres: f64) -> String {
        format!("{} {}", self.number(millimetres), self.symbol())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Memory(HashMap<String, String>);

    impl Storage for Memory {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.to_owned(), value);
        }
        fn remove_string(&mut self, key: &str) {
            self.0.remove(key);
        }
        fn flush(&mut self) {}
    }

    #[test]
    fn settings_are_remembered() {
        for (unit, _) in UNITS {
            for (theme, _) in THEMES {
                let mut storage = Memory::default();
                let settings = Settings { unit, theme };
                settings.save(&mut storage);
                assert_eq!(Settings::load(Some(&storage)), settings);
            }
        }
        let mut storage = Memory::default();
        storage.set_string(UNIT, "furlong".to_owned());
        assert_eq!(Settings::load(Some(&storage)), Settings::default());
    }

    #[test]
    fn lengths_are_written_in_either_unit() {
        assert_eq!(Unit::Millimetres.length(50.8), "50.80 mm");
        assert_eq!(Unit::Inches.length(50.8), "2.000 in");
    }
}
