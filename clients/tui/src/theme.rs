use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Ground,
    Panel,
    Raised,
    Sidebar,
    Text,
    Secondary,
    Tertiary,
    Primary,
    Success,
    Warning,
    Error,
    Focus,
    Selection,
}

impl Role {
    pub const ALL: [Role; 13] = [
        Role::Ground,
        Role::Panel,
        Role::Raised,
        Role::Sidebar,
        Role::Text,
        Role::Secondary,
        Role::Tertiary,
        Role::Primary,
        Role::Success,
        Role::Warning,
        Role::Error,
        Role::Focus,
        Role::Selection,
    ];

    pub fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn from_hex(text: &str) -> Self {
        let hex = text.trim_start_matches('#');
        if hex.len() != 6 {
            return Self::new(0, 0, 0);
        }
        Self::new(byte(&hex[0..2]), byte(&hex[2..4]), byte(&hex[4..6]))
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

fn byte(pair: &str) -> u8 {
    u8::from_str_radix(pair, 16).unwrap_or(0)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: &'static str,
    colors: [Rgb; 13],
}

impl Theme {
    pub fn color(&self, role: Role) -> Rgb {
        self.colors[role.index()]
    }

    pub fn contrast_ratio(&self, fg: Role, bg: Role) -> f64 {
        contrast(self.color(fg), self.color(bg))
    }

    pub fn appearance(&self) -> &'static str {
        if luminance(self.color(Role::Ground)) < 0.5 {
            "dark"
        } else {
            "light"
        }
    }

    pub fn passes_contrast_bar(&self) -> bool {
        let bar = [
            (Role::Text, Role::Ground, 4.5),
            (Role::Text, Role::Panel, 4.5),
            (Role::Secondary, Role::Ground, 4.5),
            (Role::Secondary, Role::Panel, 4.5),
            (Role::Tertiary, Role::Ground, 3.0),
            (Role::Tertiary, Role::Panel, 3.0),
            (Role::Focus, Role::Ground, 3.0),
            (Role::Focus, Role::Panel, 3.0),
            (Role::Primary, Role::Ground, 3.0),
            (Role::Primary, Role::Panel, 3.0),
            (Role::Success, Role::Ground, 3.0),
            (Role::Success, Role::Panel, 3.0),
            (Role::Warning, Role::Ground, 3.0),
            (Role::Warning, Role::Panel, 3.0),
            (Role::Error, Role::Ground, 3.0),
            (Role::Error, Role::Panel, 3.0),
            (Role::Text, Role::Raised, 4.5),
            (Role::Text, Role::Sidebar, 4.5),
            (Role::Text, Role::Selection, 4.5),
            (Role::Secondary, Role::Sidebar, 4.5),
            (Role::Primary, Role::Selection, 3.0),
            (Role::Warning, Role::Raised, 3.0),
        ];
        bar.iter()
            .all(|(fg, bg, minimum)| self.contrast_ratio(*fg, *bg) >= *minimum)
    }
}

fn hexes(colors: [&str; 13]) -> [Rgb; 13] {
    colors.map(Rgb::from_hex)
}

fn luminance(rgb: Rgb) -> f64 {
    fn channel(value: u8) -> f64 {
        let value = f64::from(value) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(rgb.r) + 0.7152 * channel(rgb.g) + 0.0722 * channel(rgb.b)
}

fn contrast(a: Rgb, b: Rgb) -> f64 {
    let left = luminance(a);
    let right = luminance(b);
    (left.max(right) + 0.05) / (left.min(right) + 0.05)
}

pub fn themes() -> Vec<Theme> {
    THEME_TABLE
        .iter()
        .map(|(name, colors)| Theme {
            name,
            colors: hexes(*colors),
        })
        .collect()
}

pub fn theme_index(name: &str) -> Option<usize> {
    THEME_TABLE
        .iter()
        .position(|(candidate, _)| candidate.eq_ignore_ascii_case(name.trim()))
}

pub fn color_enabled(no_color: Option<&str>, term: Option<&str>) -> bool {
    if no_color.is_some_and(|value| !value.is_empty()) {
        return false;
    }
    let Some(term) = term.map(str::trim).filter(|value| !value.is_empty()) else {
        return false;
    };
    let lower = term.to_ascii_lowercase();
    !matches!(
        lower.as_str(),
        "dumb" | "vt100" | "vt102" | "vt220" | "vt320" | "vt420" | "mono" | "monochrome"
    ) && !lower.contains("mono")
}

pub fn detect_color() -> bool {
    let no_color = std::env::var("NO_COLOR").ok();
    let term = std::env::var("TERM").ok();
    color_enabled(no_color.as_deref(), term.as_deref())
}

type ThemeRow = (
    &'static str,
    [&'static str; 13], // ground, panel, raised, sidebar, text, secondary, tertiary, primary, success, warning, error, focus, selection
);

const THEME_TABLE: &[ThemeRow] = &[
    (
        "Hutch Dark",
        [
            "#09090b", "#101013", "#17171b", "#070709", "#ededf0", "#a3a3ae", "#8e8e99", "#34d399",
            "#34d399", "#fbbf24", "#f87171", "#60a5fa", "#233a53",
        ],
    ),
    (
        "Hutch Light",
        [
            "#eceee6", "#f5f6f0", "#fafbf6", "#e3e6dc", "#141c18", "#46504a", "#5d6761", "#066a4b",
            "#066a4b", "#9a4a04", "#b42341", "#1d4ed8", "#c8d5e7",
        ],
    ),
    (
        "Dracula",
        [
            "#282a36", "#21222c", "#343746", "#1e1f29", "#f8f8f2", "#b9bedb", "#6272a4", "#ff79c6",
            "#50fa7b", "#f1fa8c", "#ff5555", "#8be9fd", "#44475a",
        ],
    ),
    (
        "Nord",
        [
            "#2e3440", "#3b4252", "#434c5e", "#272c36", "#eceff4", "#d8dee9", "#8892a8", "#88c0d0",
            "#a3be8c", "#ebcb8b", "#d07f89", "#81a1c1", "#4c566a",
        ],
    ),
    (
        "Gruvbox Dark",
        [
            "#282828", "#32302f", "#3c3836", "#242424", "#ebdbb2", "#d5c4a1", "#a89984", "#83a598",
            "#b8bb26", "#fabd2f", "#fb4934", "#fe8019", "#504945",
        ],
    ),
    (
        "Solarized Dark",
        [
            "#002b36", "#073642", "#0a4050", "#00222b", "#eee8d5", "#93a1a1", "#6f8690", "#268bd2",
            "#859900", "#b58900", "#e1564f", "#2aa198", "#0b4050",
        ],
    ),
    (
        "Tokyo Night",
        [
            "#1a1b26", "#1f2335", "#24283b", "#16161e", "#c0caf5", "#a9b1d6", "#6d77a8", "#7aa2f7",
            "#9ece6a", "#e0af68", "#f7768e", "#7dcfff", "#283457",
        ],
    ),
    (
        "Catppuccin Mocha",
        [
            "#1e1e2e", "#181825", "#313244", "#11111b", "#cdd6f4", "#bac2de", "#7f849c", "#cba6f7",
            "#a6e3a1", "#f9e2af", "#f38ba8", "#89b4fa", "#45475a",
        ],
    ),
    (
        "One Dark",
        [
            "#282c34", "#21252b", "#2c313a", "#1e222a", "#abb2bf", "#8a93a5", "#7d8698", "#61afef",
            "#98c379", "#e5c07b", "#e06c75", "#56b6c2", "#3e4451",
        ],
    ),
    (
        "Monokai",
        [
            "#272822", "#2d2e27", "#3e3d32", "#1e1f1a", "#f8f8f2", "#cfcfc2", "#82806b", "#66d9ef",
            "#a6e22e", "#e6db74", "#f92672", "#ae81ff", "#49483e",
        ],
    ),
    (
        "Ayu Dark",
        [
            "#0b0e14", "#0f131a", "#131721", "#090b10", "#bfbdb6", "#9fa3ab", "#626873", "#39bae6",
            "#aad94c", "#ffb454", "#f07178", "#59c2ff", "#16324a",
        ],
    ),
    (
        "Rose Pine",
        [
            "#191724", "#1f1d2e", "#26233a", "#14111f", "#e0def4", "#c4c0d4", "#6e6a86", "#c4a7e7",
            "#9ccfd8", "#f6c177", "#eb6f92", "#9ccfd8", "#403d52",
        ],
    ),
    (
        "Kanagawa",
        [
            "#1f1f28", "#16161d", "#2a2a37", "#131318", "#dcd7ba", "#c8c093", "#727169", "#7e9cd8",
            "#98bb6c", "#e6c384", "#e82424", "#7fb4ca", "#223249",
        ],
    ),
    (
        "Everforest Dark",
        [
            "#2d353b", "#272e33", "#343f44", "#232a2e", "#d3c6aa", "#b8b09c", "#859289", "#a7c080",
            "#83c092", "#dbbc7f", "#e67e80", "#7fbbb3", "#414b50",
        ],
    ),
    (
        "GitHub Dark",
        [
            "#0d1117", "#161b22", "#1c2128", "#090c10", "#e6edf3", "#c9d1d9", "#7d8590", "#2f81f7",
            "#3fb950", "#d29922", "#f85149", "#58a6ff", "#233b54",
        ],
    ),
    (
        "Night Owl",
        [
            "#011627", "#0b253a", "#11293d", "#010e1a", "#d6deeb", "#a7b8cc", "#637777", "#82aaff",
            "#addb67", "#ecc48d", "#ef5350", "#7fdbca", "#1d3b53",
        ],
    ),
    (
        "Palenight",
        [
            "#292d3e", "#232635", "#32374a", "#1e2030", "#a6accd", "#959dcb", "#7e86b0", "#82aaff",
            "#c3e88d", "#ffcb6b", "#f07178", "#89ddff", "#3d3c5c",
        ],
    ),
    (
        "Synthwave 84",
        [
            "#262335", "#1e1a2e", "#2d2745", "#171423", "#f0eff1", "#b8b3c9", "#84809a", "#ff7edb",
            "#72f1b8", "#fede5d", "#fe4450", "#36f9f6", "#372b4d",
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_passes_the_measured_contrast_bar() {
        let all = themes();
        assert_eq!(all.len(), 18);
        for theme in &all {
            for role in Role::ALL {
                let _ = theme.color(role);
            }
            assert!(
                theme.passes_contrast_bar(),
                "{} fails the contrast bar",
                theme.name
            );
        }
    }

    #[test]
    fn theme_names_and_corrected_values_match_the_contract() {
        let names: Vec<&str> = themes().iter().map(|theme| theme.name).collect();
        assert_eq!(
            names,
            vec![
                "Hutch Dark",
                "Hutch Light",
                "Dracula",
                "Nord",
                "Gruvbox Dark",
                "Solarized Dark",
                "Tokyo Night",
                "Catppuccin Mocha",
                "One Dark",
                "Monokai",
                "Ayu Dark",
                "Rose Pine",
                "Kanagawa",
                "Everforest Dark",
                "GitHub Dark",
                "Night Owl",
                "Palenight",
                "Synthwave 84",
            ]
        );
        let index = theme_index("dracula").expect("case-insensitive lookup");
        assert_eq!(themes()[index].name, "Dracula");
        assert_eq!(themes()[0].appearance(), "dark");
        assert_eq!(themes()[1].appearance(), "light");
    }

    #[test]
    fn no_color_and_monochrome_terminals_disable_colour() {
        assert!(!color_enabled(Some("1"), Some("xterm-256color")));
        assert!(!color_enabled(None, Some("dumb")));
        assert!(!color_enabled(None, Some("vt100")));
        assert!(!color_enabled(None, Some("xterm-mono")));
        assert!(!color_enabled(None, None));
        assert!(color_enabled(None, Some("xterm-256color")));
        assert!(color_enabled(Some(""), Some("screen-256color")));
    }
}
