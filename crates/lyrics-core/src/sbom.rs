use serde::{Deserialize, Serialize};

/// Single-source-of-truth SBOM document embedded directly from `docs/SBOM.md`.
pub const CORE_SBOM_MARKDOWN: &str = include_str!("../../../docs/SBOM.md");

/// Metadata describing an external component (crate, icon set, font, or plugin dependency)
/// for license transparency in both `docs/SBOM.md` and the in-app Info screen.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SbomComponent {
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub category: String,
    pub license: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub purpose: String,
    /// Optional origin label when aggregated from a third-party plugin manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// Returns all core & application external components parsed directly from `docs/SBOM.md`.
pub fn core_sbom_components() -> Vec<SbomComponent> {
    parse_sbom_markdown(CORE_SBOM_MARKDOWN)
}

/// Parses a GitHub Flavored Markdown SBOM table (`| Name | Version | Category | License | Link | Purpose |`).
pub fn parse_sbom_markdown(markdown: &str) -> Vec<SbomComponent> {
    let mut components = Vec::new();
    let mut seen_separator = false;

    for raw_line in markdown.lines() {
        let line = raw_line.trim();
        if !line.starts_with('|') {
            if seen_separator && !components.is_empty() {
                break;
            }
            continue;
        }

        let cells: Vec<&str> = line
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        if cells.len() < 4 {
            continue;
        }

        if is_separator_row(&cells) {
            seen_separator = true;
            continue;
        }
        if !seen_separator {
            // Header row before the `| --- |` separator.
            continue;
        }

        let name = clean_inline_code(cells[0]);
        if name.is_empty() {
            continue;
        }

        let (version, category, license, link_cell, purpose) = if cells.len() >= 6 {
            (cells[1], cells[2], cells[3], cells[4], cells[5])
        } else if cells.len() == 5 {
            (cells[1], cells[2], cells[3], cells[4], "")
        } else {
            ("", "", cells[2], cells[1], cells.get(3).copied().unwrap_or(""))
        };

        components.push(SbomComponent {
            name,
            version: clean_inline_code(version),
            category: category.to_owned(),
            license: clean_inline_code(license),
            url: extract_markdown_url(link_cell),
            purpose: purpose.to_owned(),
            source: None,
        });
    }

    components
}

fn is_separator_row(cells: &[&str]) -> bool {
    !cells.is_empty()
        && cells.iter().all(|cell| {
            let trimmed = cell.trim();
            !trimmed.is_empty() && trimmed.chars().all(|ch| matches!(ch, '-' | ':' | ' '))
        })
}

fn clean_inline_code(value: &str) -> String {
    value.trim().trim_matches('`').trim().to_owned()
}

fn extract_markdown_url(cell: &str) -> String {
    let trimmed = cell.trim();
    if let (Some(start), Some(end)) = (trimmed.find("]("), trimmed.rfind(')')) {
        if end > start + 2 {
            return trimmed[start + 2..end].trim().to_owned();
        }
    }
    trimmed.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::Path;

    fn extract_direct_dependencies(cargo_toml: &str) -> Vec<String> {
        let mut deps = Vec::new();
        let mut in_dependencies = false;

        for raw_line in cargo_toml.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') {
                in_dependencies = line == "[dependencies]";
                continue;
            }
            if in_dependencies {
                if let Some((name, _)) = line.split_once('=') {
                    let dep_name = name.trim();
                    if !dep_name.is_empty() && !dep_name.starts_with("lyrics-") {
                        deps.push(dep_name.to_owned());
                    }
                }
            }
        }
        deps
    }

    #[test]
    fn core_sbom_parses_cleanly_and_contains_assets_and_every_direct_crate() {
        let components = core_sbom_components();
        assert!(
            components.len() >= 20,
            "expected all direct crates and assets in docs/SBOM.md, found {}",
            components.len()
        );

        for item in &components {
            assert!(!item.name.is_empty(), "SBOM entry has empty name");
            assert!(
                !item.license.is_empty(),
                "SBOM entry '{}' must specify a license",
                item.name
            );
            assert!(
                item.url.starts_with("https://"),
                "SBOM entry '{}' should link to an https:// URL, got '{}'",
                item.name,
                item.url
            );
        }

        // Non-Rust assets must be listed.
        assert!(
            components
                .iter()
                .any(|c| c.name.to_ascii_lowercase().contains("lucide")),
            "docs/SBOM.md must document Lucide Icons"
        );

        // Automatically verify every direct external crate across all workspace Cargo.toml files!
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let workspace_root = manifest_dir
            .parent()
            .and_then(Path::parent)
            .expect("lyrics-core should sit under crates/lyrics-core");
        let crate_manifests = [
            "crates/lyrics-core/Cargo.toml",
            "crates/lyrics-render/Cargo.toml",
            "crates/lyrics-server/Cargo.toml",
            "crates/lyrics-app/Cargo.toml",
        ];

        let mut declared_deps = BTreeSet::new();
        for rel_path in crate_manifests {
            let full = workspace_root.join(rel_path);
            let content = fs::read_to_string(&full)
                .unwrap_or_else(|err| panic!("failed to read {}: {err}", full.display()));
            for dep in extract_direct_dependencies(&content) {
                declared_deps.insert(dep);
            }
        }

        let sbom_names: BTreeSet<String> = components
            .iter()
            .map(|c| c.name.to_ascii_lowercase())
            .collect();

        for dep in declared_deps {
            assert!(
                sbom_names.contains(&dep.to_ascii_lowercase()),
                "External crate '{dep}' is used in Cargo.toml but missing from docs/SBOM.md! Please add it for license compliance."
            );
        }
    }
}
