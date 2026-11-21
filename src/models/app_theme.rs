//! Persisted workbench color theme selection.

use serde::{Deserialize, Serialize};

/// User-selectable workbench color theme, persisted in `settings.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppTheme {
    /// Crisp botanical daylight theme ("Meadow Grove").
    NatureLight,
    /// Warm charcoal and terracotta ember dark theme ("Autumn Hearth").
    #[serde(rename = "autumn_hearth")]
    AutumnHearth,
    /// Warm espresso dark theme ("Roast Mocha"). Unknown persisted values fall back here,
    /// which is why it is the last variant (`#[serde(other)]` requires that position).
    #[default]
    #[serde(other)]
    MochaDark,
}

impl AppTheme {
    /// Returns every supported theme in deterministic switcher order.
    pub const fn all_themes() -> [Self; 3] {
        [Self::MochaDark, Self::NatureLight, Self::AutumnHearth]
    }

    /// Advances to the next theme in the 3-theme cycle (`Ctrl+Shift+T`).
    pub fn next_theme(self) -> Self {
        match self {
            Self::MochaDark => Self::NatureLight,
            Self::NatureLight => Self::AutumnHearth,
            Self::AutumnHearth => Self::MochaDark,
        }
    }

    /// Returns the human-readable theme name shown in tooltips and toasts.
    pub fn display_label(self) -> &'static str {
        match self {
            Self::MochaDark => "Roast Mocha",
            Self::NatureLight => "Meadow Grove",
            Self::AutumnHearth => "Autumn Hearth",
        }
    }

    /// Returns the compact theme label used in tight chrome surfaces.
    pub fn short_label(self) -> &'static str {
        match self {
            Self::MochaDark => "Mocha",
            Self::NatureLight => "Meadow",
            Self::AutumnHearth => "Hearth",
        }
    }

    /// Returns `true` for themes rendered on dark surfaces.
    pub fn is_dark(self) -> bool {
        matches!(self, Self::MochaDark | Self::AutumnHearth)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_theme_cycles_through_all_three_themes() {
        assert_eq!(
            AppTheme::all_themes(),
            [
                AppTheme::MochaDark,
                AppTheme::NatureLight,
                AppTheme::AutumnHearth
            ]
        );
        assert_eq!(AppTheme::MochaDark.next_theme(), AppTheme::NatureLight);
        assert_eq!(AppTheme::NatureLight.next_theme(), AppTheme::AutumnHearth);
        assert_eq!(AppTheme::AutumnHearth.next_theme(), AppTheme::MochaDark);
        assert!(AppTheme::MochaDark.is_dark());
        assert!(!AppTheme::NatureLight.is_dark());
        assert!(AppTheme::AutumnHearth.is_dark());
        assert_eq!(AppTheme::MochaDark.display_label(), "Roast Mocha");
        assert_eq!(AppTheme::NatureLight.display_label(), "Meadow Grove");
        assert_eq!(AppTheme::AutumnHearth.display_label(), "Autumn Hearth");
        assert_eq!(AppTheme::MochaDark.short_label(), "Mocha");
        assert_eq!(AppTheme::NatureLight.short_label(), "Meadow");
        assert_eq!(AppTheme::AutumnHearth.short_label(), "Hearth");
    }

    #[test]
    fn serde_uses_snake_case_and_falls_back_on_unknown() -> Result<(), serde_json::Error> {
        let expected_pairs = [
            (AppTheme::MochaDark, "\"mocha_dark\""),
            (AppTheme::NatureLight, "\"nature_light\""),
            (AppTheme::AutumnHearth, "\"autumn_hearth\""),
        ];
        for (theme, expected_json) in expected_pairs {
            assert_eq!(serde_json::to_string(&theme)?, expected_json);
            let parsed_theme: AppTheme = serde_json::from_str(expected_json)?;
            assert_eq!(parsed_theme, theme);
        }
        let parsed_unknown: AppTheme = serde_json::from_str("\"bogus\"")?;
        assert_eq!(parsed_unknown, AppTheme::MochaDark);
        Ok(())
    }
}
