//! Themes: light, dark, the system's choice, or a custom set of colours.
//!
//! A custom theme is a small table of values. The same table is stored under
//! `[[themes]]` in `settings.toml` and is the format theme files use.

use std::fmt;

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Which theme is in use. Written as `system`, `light`, `dark` or the name of
/// a custom theme.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
    Custom(String),
}

impl Theme {
    pub fn from_name(name: &str) -> Theme {
        match name {
            "system" => Theme::System,
            "light" => Theme::Light,
            "dark" => Theme::Dark,
            other => Theme::Custom(other.to_owned()),
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
            Theme::Custom(name) => name,
        }
    }
}

impl Serialize for Theme {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for Theme {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Theme, D::Error> {
        struct Name;
        impl Visitor<'_> for Name {
            type Value = Theme;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a theme name")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Theme, E> {
                if v.trim().is_empty() {
                    return Err(E::custom("empty theme name"));
                }
                Ok(Theme::from_name(v))
            }
        }
        d.deserialize_str(Name)
    }
}

/// Whether a custom theme builds on the light or the dark colours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Base {
    #[default]
    Light,
    Dark,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomTheme {
    pub name: String,
    #[serde(default)]
    pub base: Base,
    /// Colours as `#rrggbb`.
    pub accent: String,
    pub background: String,
    pub surface: String,
    pub text: String,
    /// Corner radius of panels in pixels; other corners scale with it.
    #[serde(default = "default_radius")]
    pub radius: u32,
}

fn default_radius() -> u32 {
    DEFAULT_RADIUS
}

pub const DEFAULT_RADIUS: u32 = 12;
pub const MAX_RADIUS: u32 = 24;
const MAX_NAME: usize = 32;

impl CustomTheme {
    /// Checks names and colours, so a bad file or command cannot inject CSS.
    pub fn validate(&self) -> Result<(), String> {
        let name = self.name.trim();
        if name.is_empty() || name.chars().count() > MAX_NAME {
            return Err(format!("theme names are 1 to {MAX_NAME} characters"));
        }
        if matches!(name, "system" | "light" | "dark") {
            return Err(format!("\"{name}\" is a built-in theme"));
        }
        for (field, value) in [
            ("accent", &self.accent),
            ("background", &self.background),
            ("surface", &self.surface),
            ("text", &self.text),
        ] {
            if Rgb::parse(value).is_none() {
                return Err(format!("{field} must be a colour like #5a5be0"));
            }
        }
        if self.radius > MAX_RADIUS {
            return Err(format!("radius is at most {MAX_RADIUS}"));
        }
        Ok(())
    }

    /// The CSS variables the shell sets for this theme. Assumes `validate`
    /// passed; colours that do not parse fall back to black.
    pub fn variables(&self) -> Vec<(&'static str, String)> {
        let c = |v: &str| Rgb::parse(v).unwrap_or_default();
        let (accent, bg, surface, text) = (
            c(&self.accent),
            c(&self.background),
            c(&self.surface),
            c(&self.text),
        );
        let dark = self.base == Base::Dark;
        let shadow = if dark { "0, 0, 0" } else { "15, 23, 42" };
        let (s1, s2) = if dark { (0.3, 0.25) } else { (0.06, 0.05) };
        vec![
            ("--bg", bg.hex()),
            ("--page", bg.mix(surface, 0.5).hex()),
            ("--surface", surface.hex()),
            ("--raised", surface.alpha(0.9)),
            ("--soft", surface.alpha(0.72)),
            ("--soft-2", surface.alpha(0.6)),
            ("--glass", surface.alpha(0.66)),
            ("--rim", surface.mix(text, 0.06).alpha(0.6)),
            ("--ink", text.hex()),
            ("--muted", text.mix(bg, 0.35).hex()),
            ("--faint", text.mix(bg, 0.55).hex()),
            ("--edge", bg.mix(text, 0.14).hex()),
            ("--blank", bg.mix(text, 0.12).hex()),
            ("--code", surface.mix(text, 0.05).hex()),
            ("--hover", text.alpha(0.06)),
            ("--line", text.alpha(0.07)),
            ("--accent", accent.hex()),
            (
                "--sh-1",
                format!("0 1px 2px rgba({shadow}, {s1}), 0 0 0 1px rgba({shadow}, .02)"),
            ),
            (
                "--sh-2",
                format!("0 2px 4px rgba({shadow}, {s2}), 0 6px 16px rgba({shadow}, {s1})"),
            ),
            (
                "--sh-page",
                format!("0 1px 2px rgba({shadow}, {s2}), 0 4px 18px rgba({shadow}, {s2})"),
            ),
            (
                "--backdrop",
                format!(
                    "radial-gradient(120% 90% at 0% 0%, {} 0%, {} 45%, {} 100%)",
                    bg.mix(accent, 0.08).hex(),
                    bg.hex(),
                    bg.mix(accent, 0.03).hex()
                ),
            ),
            (
                "--round",
                format!("{:.3}", self.radius as f32 / DEFAULT_RADIUS as f32),
            ),
        ]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Rgb(u8, u8, u8);

impl Rgb {
    fn parse(text: &str) -> Option<Rgb> {
        let hex = text.strip_prefix('#')?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let n = u32::from_str_radix(hex, 16).ok()?;
        Some(Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
    }

    fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }

    fn alpha(self, a: f32) -> String {
        format!("rgba({}, {}, {}, {a})", self.0, self.1, self.2)
    }

    /// `amount` of `other` mixed into this colour.
    fn mix(self, other: Rgb, amount: f32) -> Rgb {
        let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * amount).round() as u8;
        Rgb(m(self.0, other.0), m(self.1, other.1), m(self.2, other.2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lavender() -> CustomTheme {
        CustomTheme {
            name: "Lavender".into(),
            base: Base::Light,
            accent: "#7A5AF8".into(),
            background: "#F4F1FF".into(),
            surface: "#FFFFFF".into(),
            text: "#1E1B3A".into(),
            radius: 16,
        }
    }

    #[test]
    fn theme_names_round_trip() {
        for name in ["system", "light", "dark", "Lavender"] {
            assert_eq!(Theme::from_name(name).name(), name);
        }
        assert_eq!(
            Theme::from_name("Lavender"),
            Theme::Custom("Lavender".into())
        );
    }

    #[test]
    fn bad_themes_are_refused() {
        assert!(lavender().validate().is_ok());
        let bad = |f: fn(&mut CustomTheme)| {
            let mut t = lavender();
            f(&mut t);
            t.validate().is_err()
        };
        assert!(bad(|t| t.accent = "red".into()));
        assert!(bad(|t| t.text = "#12345".into()));
        assert!(bad(|t| t.surface = "#fff; color: red".into()));
        assert!(bad(|t| t.name = "dark".into()));
        assert!(bad(|t| t.name = " ".into()));
        assert!(bad(|t| t.radius = 99));
    }

    #[test]
    fn variables_derive_from_the_theme() {
        let vars = lavender().variables();
        let get = |k: &str| vars.iter().find(|(n, _)| *n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("--accent"), Some("#7a5af8"));
        assert_eq!(get("--ink"), Some("#1e1b3a"));
        assert_eq!(get("--round"), Some("1.333"));
        assert_eq!(get("--edge"), Some("#d6d3e3"));
        assert!(vars.iter().all(|(_, v)| !v.contains(';')));
    }
}
