use egui::{FontData, FontDefinitions, FontFamily};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct SystemFont {
    pub display_name: String,
    pub path: PathBuf,
    pub recommended: bool,
}

const RECOMMENDED_STEMS: &[&str] = &[
    "inter-regular",
    "inter-medium",
    "intervariable",
    "notosans-regular",
    "notosans-medium",
    "notosans-semibold",
    "opensans-regular",
    "opensans-medium",
    "firasans-regular",
    "firasans-medium",
    "roboto-regular",
    "roboto-medium",
    "cantarell-regular",
    "cantarell-vf",
    "adwaitasans-regular",
    "liberationsans-regular",
    "dejavusans",
    "ubuntu-regular",
    "ubuntu-r",
    "ibmplexsans-regular",
    "sourcesans3-regular",
    "sourcesanspro-regular",
    "jetbrainsmono-regular",
    "firacode-regular",
    "segoeui",
    "sfpro",
];

fn system_font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(target_os = "linux")]
    {
        dirs.push(PathBuf::from("/usr/share/fonts"));
        dirs.push(PathBuf::from("/usr/local/share/fonts"));
        if let Some(base) = directories::BaseDirs::new() {
            dirs.push(base.data_local_dir().join("fonts"));
            dirs.push(base.home_dir().join(".fonts"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        dirs.push(PathBuf::from("/System/Library/Fonts"));
        dirs.push(PathBuf::from("/Library/Fonts"));
        if let Some(base) = directories::BaseDirs::new() {
            dirs.push(base.home_dir().join("Library/Fonts"));
        }
    }
    #[cfg(target_os = "windows")]
    {
        dirs.push(PathBuf::from("C:\\Windows\\Fonts"));
        if let Some(base) = directories::BaseDirs::new() {
            dirs.push(base.data_local_dir().join("Microsoft\\Windows\\Fonts"));
        }
    }
    dirs
}

/// Discover installed `.ttf` and `.otf` fonts, surfacing popular UI fonts first.
pub fn discover_system_fonts() -> Vec<SystemFont> {
    let mut results = Vec::new();
    let mut seen_names = HashSet::new();

    for root in system_font_dirs() {
        if !root.is_dir() {
            continue;
        }
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase());
                if !matches!(ext.as_deref(), Some("ttf" | "otf")) {
                    continue;
                }
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                let stem_low = stem.to_ascii_lowercase();
                let display_name = prettify_font_name(stem);
                if !seen_names.insert(display_name.to_lowercase()) {
                    continue;
                }
                let recommended = RECOMMENDED_STEMS.iter().any(|r| stem_low == *r);
                results.push(SystemFont {
                    display_name,
                    path,
                    recommended,
                });
            }
        }
    }

    results.sort_by(|a, b| {
        b.recommended
            .cmp(&a.recommended)
            .then_with(|| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()))
    });
    results
}

pub fn prettify_font_name(stem: &str) -> String {
    let mut out = String::with_capacity(stem.len() + 6);
    let chars: Vec<char> = stem.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c == '-' || c == '_' {
            out.push(' ');
        } else {
            if i > 0
                && c.is_uppercase()
                && chars[i - 1].is_lowercase()
                && !out.ends_with(' ')
            {
                out.push(' ');
            }
            out.push(c);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

static BUNDLED_ROBOTO_REGULAR: &[u8] = include_bytes!("../assets/fonts/Roboto-Regular.ttf");
static BUNDLED_BOLD: &[u8] = include_bytes!("../assets/fonts/NotoSans-Bold.ttf");
static BUNDLED_NOTO_SYMBOLS: &[u8] = include_bytes!("../assets/fonts/NotoSansSymbols-Regular.ttf");
static BUNDLED_NOTO_SYMBOLS2: &[u8] = include_bytes!("../assets/fonts/NotoSansSymbols2-Regular.ttf");
static BUNDLED_NOTO_EMOJI: &[u8] = include_bytes!("../assets/fonts/NotoEmoji-Regular.ttf");

/// Dedicated egui font family that renders true bold glyphs (with full Unicode/emoji fallback).
pub fn bold_font_family() -> FontFamily {
    FontFamily::Name("bold".into())
}

/// Best-effort lookup for a bold sibling of a user-chosen font file (e.g. `Inter-Regular.ttf` -> `Inter-Bold.ttf`).
fn find_bold_sibling(path: &Path) -> Option<PathBuf> {
    let dir = path.parent()?;
    let stem = path.file_stem()?.to_str()?;
    let ext = path.extension()?.to_str()?;

    let mut candidates = Vec::new();
    for (needle, repl) in [
        ("-Regular", "-Bold"),
        ("_Regular", "_Bold"),
        ("Regular", "Bold"),
        ("-Medium", "-Bold"),
        ("-Light", "-Bold"),
        ("-Book", "-Bold"),
    ] {
        if stem.contains(needle) {
            candidates.push(dir.join(format!("{}.{ext}", stem.replace(needle, repl))));
        }
    }
    candidates.push(dir.join(format!("{stem}-Bold.{ext}")));
    candidates.push(dir.join(format!("{stem}Bold.{ext}")));

    candidates.into_iter().find(|p| p.is_file() && p != path)
}

pub fn font_label_for_path(path: Option<&Path>) -> String {
    match path {
        None => "Roboto Regular (Built-in Default)".into(),
        Some(p) => p
            .file_stem()
            .and_then(|s| s.to_str())
            .map(prettify_font_name)
            .unwrap_or_else(|| p.to_string_lossy().into_owned()),
    }
}

/// Apply the chosen primary UI font (defaulting to bundled Roboto Regular) plus bold & system symbol fallbacks.
pub fn apply_fonts(ctx: &egui::Context, custom_font_path: Option<&Path>) -> Result<(), String> {
    let mut fonts = FontDefinitions::default();

    // Always register bundled Roboto Regular as our crisp default proportional font
    fonts.font_data.insert(
        "bundled_roboto".into(),
        Arc::new(FontData::from_static(BUNDLED_ROBOTO_REGULAR)),
    );
    if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
        prop.insert(0, "bundled_roboto".into());
    }

    // Register bundled bold font for true bold rendering (egui's `.strong()` only changes color)
    fonts.font_data.insert(
        "bundled_bold".into(),
        Arc::new(FontData::from_static(BUNDLED_BOLD)),
    );
    let mut bold_chain: Vec<String> = vec!["bundled_bold".into()];

    // If user chose a custom system/file font, put it ahead of Roboto (and check for a bold sibling)
    if let Some(path) = custom_font_path {
        let bytes = fs::read(path)
            .map_err(|e| format!("Could not read font '{}': {e}", path.display()))?;
        fonts
            .font_data
            .insert("user_custom_ui".into(), Arc::new(FontData::from_owned(bytes)));
        if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
            prop.insert(0, "user_custom_ui".into());
        }
        if let Some(bold_path) = find_bold_sibling(path) {
            if let Ok(bold_bytes) = fs::read(&bold_path) {
                fonts.font_data.insert(
                    "user_custom_ui_bold".into(),
                    Arc::new(FontData::from_owned(bold_bytes)),
                );
                bold_chain.insert(0, "user_custom_ui_bold".into());
            }
        }
    }

    // Add broad Unicode fallback fonts right after our primary font:
    // - NotoSans-Regular: Latin Extended, IPA, Phonetic/Small Caps, Greek, Cyrillic
    // - NotoSansMath-Regular: Mathematical Alphanumeric Symbols (U+1D400..U+1D7FF, e.g. 𝘌𝘭𝘦𝘨𝘢𝘯𝘤𝘦, 𝓟𝓻𝓸)
    // - DejaVuSans: Arrows, box drawing, geometric shapes, math & phonetic coverage
    // - NotoSansSymbols / NotoSansSymbols2: Dingbats, stars, zodiac, gender symbols, cards
    // - Decorative / ancient scripts frequently used in F-List names & statuses:
    //   Javanese (꧁꧂), Egyptian Hieroglyphs (𓊈𓊉), Cuneiform (𒆜), Canadian Aboriginal, Runic, Cherokee, Georgian
    let fallback_candidates = [
        // Linux system fallbacks
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansMath-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/noto/NotoSansJavanese-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansEgyptianHieroglyphs-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansCuneiform-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansCanadianAboriginal-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansRunic-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansCherokee-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansGeorgian-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansArmenian-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuMathTeXGyre.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansMath-Regular.ttf",
        // Windows system fallbacks (Segoe UI Symbol, Segoe UI, Arial, Cambria Math)
        r"C:\Windows\Fonts\seguisym.ttf",
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\seguiemj.ttf",
        r"C:\Windows\Fonts\arial.ttf",
        // macOS system fallbacks
        "/System/Library/Fonts/Apple Symbols.ttf",
        "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
    ];
    let mut insert_at = if custom_font_path.is_some() { 2 } else { 1 };
    let mut loaded_paths = HashSet::new();
    for (idx, candidate) in fallback_candidates.iter().enumerate() {
        let p = Path::new(candidate);
        if p.is_file() && loaded_paths.insert(candidate) {
            if let Ok(bytes) = fs::read(p) {
                let key = format!("sys_fb_{idx}");
                fonts
                    .font_data
                    .insert(key.clone(), Arc::new(FontData::from_owned(bytes)));
                if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
                    let pos = insert_at.min(prop.len());
                    prop.insert(pos, key.clone());
                    insert_at += 1;
                }
                bold_chain.push(key.clone());
                if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
                    mono.push(key);
                }
            }
        }
    }

    // Always bundle Noto Sans Symbols, Symbols 2, and Noto Emoji so UI symbols
    // (●, ◉, ♛, ◷, ○, ⚙, ⊘, ✎, ★, ✦, gender markers, and modern emojis) render
    // cleanly on Windows, Linux, and macOS with zero missing-glyph squares.
    for (key, data) in [
        ("bundled_noto_symbols", BUNDLED_NOTO_SYMBOLS),
        ("bundled_noto_symbols2", BUNDLED_NOTO_SYMBOLS2),
        ("bundled_noto_emoji", BUNDLED_NOTO_EMOJI),
    ] {
        fonts
            .font_data
            .insert(key.into(), Arc::new(FontData::from_static(data)));
        if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
            let pos = insert_at.min(prop.len());
            prop.insert(pos, key.into());
            insert_at += 1;
        }
        bold_chain.push(key.into());
        if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
            mono.push(key.into());
        }
    }

    // Append egui's built-in fallback fonts at the tail of the bold family as well
    if let Some(prop) = fonts.families.get(&FontFamily::Proportional) {
        for name in prop {
            if !bold_chain.contains(name) {
                bold_chain.push(name.clone());
            }
        }
    }
    fonts.families.insert(bold_font_family(), bold_chain);

    ctx.set_fonts(fonts);
    Ok(())
}
