//! `~/.config/sinkd/client.toml`, in the shape `load_client` already reads.
//!
//! shortcut: ignore patterns are comma-separated in the form, so a pattern that contains a comma will split.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Deserialize, Serialize)]
struct Ui {
    vim: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Draft {
    pub server: String,
    pub zenoh_port: String,
    pub pair_port: String,
    pub anchors: Vec<AnchorDraft>,
    pub shares: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnchorDraft {
    pub path: String,
    pub ignore: String,
}

pub fn ui_path() -> PathBuf {
    path()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("sinkd-ui")
        .join("ui.toml")
}

/// Vim-style keyboard navigation in the file browser.
pub fn load_vim() -> bool {
    read_ui().vim.unwrap_or(false)
}

pub fn save_vim(on: bool) {
    let mut ui = read_ui();
    ui.vim = Some(on);
    write_ui(&ui);
}

fn read_ui() -> Ui {
    let Ok(text) = fs::read_to_string(ui_path()) else {
        return Ui::default();
    };
    toml::from_str(&text).unwrap_or_default()
}

fn write_ui(ui: &Ui) {
    let path = ui_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(text) = toml::to_string_pretty(ui) {
        let _ = fs::write(path, text);
    }
}

pub fn path() -> PathBuf {
    let base =
        std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home().join(".config"), PathBuf::from);
    base.join("sinkd").join("client.toml")
}

pub fn load(path: &Path) -> Result<Draft, String> {
    if !path.exists() {
        return Ok(Draft::default());
    }
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn save(path: &Path, draft: &Draft) -> Result<(), String> {
    let text = render(draft)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn parse(text: &str) -> Result<Draft, String> {
    let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
    let mut anchors = Vec::new();
    for spec in file.anchors.unwrap_or_default() {
        let (path, ignore) = match spec {
            AnchorSpec::Path(path) => (path, Vec::new()),
            AnchorSpec::Table { path, ignore } => (path, ignore),
        };
        anchors.push(AnchorDraft {
            path,
            ignore: ignore.join(", "),
        });
    }
    Ok(Draft {
        server: file.server.unwrap_or_default(),
        zenoh_port: file.zenoh_port.map(|p| p.to_string()).unwrap_or_default(),
        pair_port: file.pair_port.map(|p| p.to_string()).unwrap_or_default(),
        anchors,
        shares: file.shares.unwrap_or_default(),
    })
}

pub fn render(draft: &Draft) -> Result<String, String> {
    let anchors: Vec<AnchorSpec> = draft
        .anchors
        .iter()
        .filter(|anchor| !anchor.path.trim().is_empty())
        .map(|anchor| AnchorSpec::Table {
            path: anchor.path.trim().to_string(),
            ignore: split_ignore(&anchor.ignore),
        })
        .collect();
    let shares: Vec<String> = draft
        .shares
        .iter()
        .map(|share| share.trim().to_string())
        .filter(|share| !share.is_empty())
        .collect();
    let file = File {
        server: empty_none(&draft.server),
        zenoh_port: port(&draft.zenoh_port)?,
        pair_port: port(&draft.pair_port)?,
        anchors: if anchors.is_empty() {
            None
        } else {
            Some(anchors)
        },
        shares: if shares.is_empty() {
            None
        } else {
            Some(shares)
        },
    };
    toml::to_string_pretty(&file).map_err(|e| e.to_string())
}

fn split_ignore(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

fn port(text: &str) -> Result<Option<u16>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    text.parse::<u16>()
        .map(Some)
        .map_err(|_| format!("port {text} is not a number"))
}

fn empty_none(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/tmp"), PathBuf::from)
}

#[derive(Debug, Serialize, Deserialize, Default)]
struct File {
    #[serde(skip_serializing_if = "Option::is_none")]
    server: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    zenoh_port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pair_port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    anchors: Option<Vec<AnchorSpec>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    shares: Option<Vec<String>>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
enum AnchorSpec {
    Path(String),
    Table {
        path: String,
        #[serde(default, alias = "excludes")]
        ignore: Vec<String>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_anchors_and_tables_round_trip() {
        let draft = parse(
            "server = \"hub\"\nzenoh_port = 7447\nanchors = [\"/data\"]\nshares = [\"/shared\"]\n",
        )
        .unwrap();
        assert_eq!(draft.server, "hub");
        assert_eq!(draft.anchors[0].path, "/data");
        assert_eq!(draft.shares, ["/shared"]);
        let again = parse(&render(&draft).unwrap()).unwrap();
        assert_eq!(again.anchors[0].path, "/data");
        assert!(
            render(&again).unwrap().contains("shares = [\"/shared\"]")
                || render(&again).unwrap().contains("/shared")
        );
        let table = parse("[[anchors]]\npath = \"/notes\"\nexcludes = [\"old/\"]\n").unwrap();
        assert_eq!(table.anchors[0].ignore, "old/");
    }
}
