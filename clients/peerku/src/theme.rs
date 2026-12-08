//! The colours from DESIGN.md's token block. The tests below fail when DESIGN.md, this file, the
//! Mermaid theme line in the docs or the Grafana dashboard drift apart.

use ratatui::style::Color;

pub const ACCENT: Color = Color::Rgb(0xd9, 0x48, 0x2b);
pub const ACCENT_FILL: Color = Color::Rgb(0xc7, 0x3f, 0x24);
pub const ACCENT_INK: Color = Color::Rgb(0xe2, 0x71, 0x5b);
pub const ON_ACCENT: Color = Color::Rgb(0xff, 0xff, 0xff);
pub const MUTED: Color = Color::Rgb(0x9a, 0x9a, 0x9a);
pub const RULE: Color = Color::Rgb(0x3a, 0x3a, 0x3f);
pub const SUCCESS: Color = Color::Rgb(0x3e, 0xcf, 0x8e);
pub const WARNING: Color = Color::Rgb(0xf7, 0xb7, 0x50);
pub const DANGER: Color = Color::Rgb(0xff, 0x6b, 0x6b);

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, path::Path};

    use ratatui::style::Color;

    fn repo() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
    }

    /// The fenced YAML block in DESIGN.md as a map of section to token to value. Only the shape the block
    /// uses (two levels of `name: "value"`) is understood, which is all it needs.
    fn tokens() -> BTreeMap<String, BTreeMap<String, String>> {
        let doc = std::fs::read_to_string(repo().join("DESIGN.md")).unwrap();
        let block = doc
            .split("```yaml\n")
            .nth(1)
            .unwrap()
            .split("```")
            .next()
            .unwrap();
        let mut out: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        let mut section = String::new();
        for line in block.lines() {
            let code = line.split(" #").next().unwrap().trim_end();
            if let Some(name) = code.strip_prefix("  ").filter(|s| !s.starts_with(' ')) {
                section = name.trim_end_matches(':').to_owned();
            } else if let Some(entry) = code.strip_prefix("    ") {
                let (k, v) = entry.split_once(':').unwrap();
                out.entry(section.clone())
                    .or_default()
                    .insert(k.trim().to_owned(), v.trim().trim_matches('"').to_owned());
            }
        }
        out
    }

    fn hex(c: Color) -> String {
        match c {
            Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
            other => panic!("theme colours are RGB, got {other:?}"),
        }
    }

    #[test]
    fn tui_tokens_match_theme() {
        let all = tokens();
        let tui = &all["tui"];
        let theme = [
            ("accent", super::ACCENT),
            ("accent-fill", super::ACCENT_FILL),
            ("accent-ink", super::ACCENT_INK),
            ("on-accent", super::ON_ACCENT),
            ("muted", super::MUTED),
            ("rule", super::RULE),
            ("success", super::SUCCESS),
            ("warning", super::WARNING),
            ("danger", super::DANGER),
        ];
        assert_eq!(
            tui.len(),
            theme.len(),
            "every tui token has a constant and back"
        );
        for (name, colour) in theme {
            assert_eq!(tui[name].to_lowercase(), hex(colour), "{name}");
        }
    }

    #[test]
    fn every_mermaid_diagram_uses_the_theme_line() {
        let m = &tokens()["mermaid"];
        let vars = [
            "primaryColor",
            "primaryBorderColor",
            "primaryTextColor",
            "lineColor",
            "secondaryColor",
            "tertiaryColor",
        ]
        .iter()
        .map(|k| format!("'{k}':'{}'", m[*k]))
        .collect::<Vec<_>>()
        .join(",");
        let want = format!("%%{{init: {{'theme':'base','themeVariables':{{{vars}}}}}}}%%");
        let mut files = vec![repo().join("README.md")];
        let mut dirs = vec![repo().join("docs")];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|e| e == "md") {
                    files.push(path);
                }
            }
        }
        let mut diagrams = 0;
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            let lines: Vec<&str> = text.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                if line.trim() == "```mermaid" {
                    diagrams += 1;
                    assert_eq!(
                        lines.get(i + 1).copied().unwrap_or(""),
                        want,
                        "{} line {}",
                        file.display(),
                        i + 2
                    );
                }
            }
        }
        assert!(diagrams >= 5, "found only {diagrams} diagrams");
    }

    #[test]
    fn grafana_uses_the_brand() {
        let fixed = &tokens()["grafana"]["fixedColor"];
        let dash = std::fs::read_to_string(
            repo().join("infra/observability/grafana/dashboards/peerku-overview.json"),
        )
        .unwrap();
        assert!(
            dash.contains(&format!("\"fixedColor\": \"{fixed}\"")),
            "dashboard fixedColor is not {fixed}"
        );
    }
}
