//! Persisted workbench color theme selection.

use serde::{Deserialize, Serialize};

/// User-selectable workbench color theme, persisted in `settings.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppTheme {
    /// Crisp botanical daylight theme ("Meadow Grove").
    NatureLight,
    /// Warm espresso dark theme ("Roast Mocha"). Unknown persisted values fall back here,
    /// which is why it is the last variant (`#[serde(other)]` requires that position).
    #[default]
    #[serde(other)]
    MochaDark,
}

impl AppTheme {
    /// Returns the opposite theme, used by the sidebar toggle pill and `Ctrl+Shift+T`.
    pub fn toggled(self) -> Self {
        match self {
            Self::MochaDark => Self::NatureLight,
            Self::NatureLight => Self::MochaDark,
        }
    }

    /// Returns the human-readable theme name shown in tooltips and toasts.
    pub fn display_label(self) -> &'static str {
        match self {
            Self::MochaDark => "Roast Mocha",
            Self::NatureLight => "Meadow Grove",
        }
    }

    /// Returns `true` for themes rendered on dark surfaces.
    pub fn is_dark(self) -> bool {
        matches!(self, Self::MochaDark)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggled_swaps_between_both_themes() {
        assert_eq!(AppTheme::MochaDark.toggled(), AppTheme::NatureLight);
        assert_eq!(AppTheme::NatureLight.toggled(), AppTheme::MochaDark);
        assert!(AppTheme::MochaDark.is_dark());
        assert!(!AppTheme::NatureLight.is_dark());
    }

    #[test]
    fn serde_uses_snake_case_and_falls_back_on_unknown() -> Result<(), serde_json::Error> {
        assert_eq!(
            serde_json::to_string(&AppTheme::NatureLight)?,
            "\"nature_light\""
        );
        let parsed_light: AppTheme = serde_json::from_str("\"nature_light\"")?;
        assert_eq!(parsed_light, AppTheme::NatureLight);
        let parsed_unknown: AppTheme = serde_json::from_str("\"bogus\"")?;
        assert_eq!(parsed_unknown, AppTheme::MochaDark);
        Ok(())
    }
}
