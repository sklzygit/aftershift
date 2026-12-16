use anyhow::{Context, Result, bail, ensure};
use clap::ValueEnum;
use serde::Serialize;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub const AREAS: [&str; 5] = ["config", "data", "local", "cache", "logs"];

#[derive(Clone, Copy, Debug, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Windows,
    Macos,
    Linux,
}

impl Platform {
    pub fn name(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Macos => "macos",
            Self::Linux => "linux",
        }
    }
    pub fn paths(self, id: &str) -> [PathBuf; 5] {
        let bases = match self {
            Self::Windows => [
                "AppData/Roaming",
                "AppData/Roaming",
                "AppData/Local",
                "AppData/Local",
                "AppData/Local",
            ],
            Self::Macos => [
                "Library/Application Support",
                "Library/Application Support",
                "Library/Application Support",
                "Library/Caches",
                "Library/Logs",
            ],
            Self::Linux => [
                ".config",
                ".local/share",
                ".local/share",
                ".cache",
                ".local/share",
            ],
        };
        let mut result = bases.map(|base| Path::new(base).join(id));
        if !matches!(self, Self::Macos) {
            result[4].push("logs")
        }
        result
    }
}

pub fn identifier(source: &str, config: &str) -> Result<String> {
    let bytes = if let Some(path) = source.strip_prefix("file:") {
        fs::read(path).with_context(|| format!("reading {path}"))?
    } else if source == "WORKTREE" {
        fs::read(config).with_context(|| format!("reading {config}"))?
    } else {
        let rev = Command::new("git")
            .args([
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{source}^{{commit}}"),
            ])
            .output()?;
        ensure!(
            rev.status.success(),
            "unknown Git revision {source:?}. Fetch the tag or use file:PATH"
        );
        let object = format!("{}:{config}", String::from_utf8(rev.stdout)?.trim());
        let result = Command::new("git")
            .args(["cat-file", "blob", &object])
            .output()?;
        ensure!(result.status.success(), "cannot read {config} at {source}");
        result.stdout
    };
    let doc: Value = serde_json::from_slice(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(&bytes))
        .with_context(|| format!("expected JSON at {source}"))?;
    for field in [
        "appDirectoriesOverride",
        "app-directories-override",
        "app_directories_override",
    ] {
        ensure!(
            doc["app"][field].is_null(),
            "custom app directories at {source} are unsupported. Supply default-layout Tauri 2 configs"
        );
    }
    let Some(id) = doc["identifier"].as_str() else {
        bail!("missing Tauri 2 identifier at {source}")
    };
    ensure!(
        !id.is_empty()
            && id.split('.').all(|s| !s.is_empty())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b)),
        "invalid identifier at {source}"
    );
    Ok(id.into())
}
