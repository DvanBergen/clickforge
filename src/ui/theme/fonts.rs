//! System font discovery and the SemiBold, Bold, and Mono Bold font families.

use std::fs;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use egui::{FontData, FontDefinitions, FontFamily};

const MAX_FONT_FILE_BYTES: u64 = 16 * 1024 * 1024;
const SANS_REGULAR_FONT_KEY: &str = "clickforge_fira_sans_regular";
const SANS_SEMIBOLD_FONT_KEY: &str = "clickforge_fira_sans_semibold";
const SANS_BOLD_FONT_KEY: &str = "clickforge_fira_sans_bold";
const MONO_REGULAR_FONT_KEY: &str = "clickforge_mono_regular";
const MONO_BOLD_FONT_KEY: &str = "clickforge_mono_bold";

const FONT_FAMILY_SEMIBOLD_NAME: &str = "clickforge_semibold";
const FONT_FAMILY_BOLD_NAME: &str = "clickforge_bold";
const FONT_FAMILY_MONO_BOLD_NAME: &str = "clickforge_mono_bold";

const FIRA_REGULAR_CANDIDATE_PATHS: [&str; 6] = [
    "/usr/share/fonts/TTF/FiraSans-Regular.ttf",
    "/usr/share/fonts/TTF/FiraSans-Book.ttf",
    "/usr/share/fonts/truetype/fira/FiraSans-Regular.ttf",
    "/usr/share/fonts/fira/FiraSans-Regular.ttf",
    "/usr/share/fonts/OTF/FiraSans-Regular.otf",
    "/usr/share/fonts/noto/NotoSans-Regular.ttf",
];

const FIRA_SEMIBOLD_CANDIDATE_PATHS: [&str; 5] = [
    "/usr/share/fonts/TTF/FiraSans-SemiBold.ttf",
    "/usr/share/fonts/TTF/FiraSans-Medium.ttf",
    "/usr/share/fonts/TTF/FiraSans-Regular.ttf",
    "/usr/share/fonts/truetype/fira/FiraSans-SemiBold.ttf",
    "/usr/share/fonts/noto/NotoSans-SemiBold.ttf",
];

const FIRA_BOLD_CANDIDATE_PATHS: [&str; 5] = [
    "/usr/share/fonts/TTF/FiraSans-Bold.ttf",
    "/usr/share/fonts/TTF/FiraSans-SemiBold.ttf",
    "/usr/share/fonts/TTF/FiraSans-Regular.ttf",
    "/usr/share/fonts/truetype/fira/FiraSans-Bold.ttf",
    "/usr/share/fonts/noto/NotoSans-Bold.ttf",
];

const MONO_REGULAR_CANDIDATE_PATHS: [&str; 6] = [
    "/usr/share/fonts/TTF/Hack-Regular.ttf",
    "/usr/share/fonts/truetype/hack/Hack-Regular.ttf",
    "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
    "/usr/share/fonts/TTF/JetBrainsMono-Regular.ttf",
    "/usr/share/fonts/noto/NotoSansMono-Regular.ttf",
];

const MONO_BOLD_CANDIDATE_PATHS: [&str; 5] = [
    "/usr/share/fonts/TTF/Hack-Bold.ttf",
    "/usr/share/fonts/TTF/DejaVuSansMono-Bold.ttf",
    "/usr/share/fonts/TTF/Hack-Regular.ttf",
    "/usr/share/fonts/truetype/hack/Hack-Bold.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf",
];

/// Returns the SemiBold proportional font family backed by `FiraSans-SemiBold`.
pub fn font_family_semibold() -> FontFamily {
    static FAMILY_NAME: OnceLock<Arc<str>> = OnceLock::new();
    let name_arc = FAMILY_NAME.get_or_init(|| Arc::from(FONT_FAMILY_SEMIBOLD_NAME));
    FontFamily::Name(Arc::clone(name_arc))
}

/// Returns the Bold proportional font family backed by `FiraSans-Bold`.
pub fn font_family_bold() -> FontFamily {
    static FAMILY_NAME: OnceLock<Arc<str>> = OnceLock::new();
    let name_arc = FAMILY_NAME.get_or_init(|| Arc::from(FONT_FAMILY_BOLD_NAME));
    FontFamily::Name(Arc::clone(name_arc))
}

/// Returns the Bold monospace font family backed by `Hack-Bold`.
pub fn font_family_mono_bold() -> FontFamily {
    static FAMILY_NAME: OnceLock<Arc<str>> = OnceLock::new();
    let name_arc = FAMILY_NAME.get_or_init(|| Arc::from(FONT_FAMILY_MONO_BOLD_NAME));
    FontFamily::Name(Arc::clone(name_arc))
}

pub(super) fn load_system_fonts(egui_context: &egui::Context) {
    let mut font_definitions = FontDefinitions::default();

    let has_sans_regular = register_font_face(
        &mut font_definitions,
        SANS_REGULAR_FONT_KEY,
        &FIRA_REGULAR_CANDIDATE_PATHS,
    );
    let has_sans_semibold = register_font_face(
        &mut font_definitions,
        SANS_SEMIBOLD_FONT_KEY,
        &FIRA_SEMIBOLD_CANDIDATE_PATHS,
    );
    let has_sans_bold = register_font_face(
        &mut font_definitions,
        SANS_BOLD_FONT_KEY,
        &FIRA_BOLD_CANDIDATE_PATHS,
    );
    let has_mono_regular = register_font_face(
        &mut font_definitions,
        MONO_REGULAR_FONT_KEY,
        &MONO_REGULAR_CANDIDATE_PATHS,
    );
    let has_mono_bold = register_font_face(
        &mut font_definitions,
        MONO_BOLD_FONT_KEY,
        &MONO_BOLD_CANDIDATE_PATHS,
    );

    if has_sans_regular
        && let Some(proportional_chain) =
            font_definitions.families.get_mut(&FontFamily::Proportional)
    {
        proportional_chain.insert(0, SANS_REGULAR_FONT_KEY.to_string());
    }

    if has_mono_regular
        && let Some(monospace_chain) = font_definitions.families.get_mut(&FontFamily::Monospace)
    {
        monospace_chain.insert(0, MONO_REGULAR_FONT_KEY.to_string());
    }

    let proportional_fallbacks = font_definitions
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let monospace_fallbacks = font_definitions
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let mut semibold_chain = proportional_fallbacks.clone();
    if has_sans_semibold {
        semibold_chain.insert(0, SANS_SEMIBOLD_FONT_KEY.to_string());
    }
    font_definitions
        .families
        .insert(font_family_semibold(), semibold_chain);

    let mut bold_chain = proportional_fallbacks;
    if has_sans_semibold {
        bold_chain.insert(0, SANS_SEMIBOLD_FONT_KEY.to_string());
    }
    if has_sans_bold {
        bold_chain.insert(0, SANS_BOLD_FONT_KEY.to_string());
    }
    font_definitions
        .families
        .insert(font_family_bold(), bold_chain);

    let mut mono_bold_chain = monospace_fallbacks;
    if has_mono_bold {
        mono_bold_chain.insert(0, MONO_BOLD_FONT_KEY.to_string());
    }
    font_definitions
        .families
        .insert(font_family_mono_bold(), mono_bold_chain);

    egui_context.set_fonts(font_definitions);
}

fn register_font_face(
    font_definitions: &mut FontDefinitions,
    font_key: &str,
    candidate_paths: &[&str],
) -> bool {
    let Some(font_bytes) = read_first_available_font(candidate_paths) else {
        return false;
    };
    font_definitions.font_data.insert(
        font_key.to_string(),
        Arc::new(FontData::from_owned(font_bytes)),
    );
    true
}

fn read_first_available_font(candidate_paths: &[&str]) -> Option<Vec<u8>> {
    for raw_path in candidate_paths {
        let font_path = Path::new(raw_path);
        let Ok(metadata) = fs::metadata(font_path) else {
            continue;
        };
        if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_FONT_FILE_BYTES {
            continue;
        }
        if let Ok(font_bytes) = fs::read(font_path) {
            return Some(font_bytes);
        }
    }
    None
}
