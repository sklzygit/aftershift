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

#[derive(Clone, Copy, Debug, ValueEnum, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Framework {
    Tauri,
    Electron,
}

impl Framework {
    pub fn config(self) -> &'static str {
        match self {
            Self::Tauri => "src-tauri/tauri.conf.json",
            Self::Electron => "package.json",
        }
    }
    pub fn supports(self, area: &str) -> bool {
        self == Self::Tauri || area == "data"
    }
}

impl Platform {
    pub fn name(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Macos => "macos",
            Self::Linux => "linux",
        }
    }
    pub fn paths(self, id: &str, framework: Framework) -> [PathBuf; 5] {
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
        // Electron fixtures are restricted to data/, the default userData root.
        if framework == Framework::Electron {
            return std::array::from_fn(|_| Path::new(bases[0]).join(id));
        }
        let mut result = bases.map(|base| Path::new(base).join(id));
        if !matches!(self, Self::Macos) {
            result[4].push("logs")
        }
        result
    }
}

pub fn identifier(source: &str, config: &str, framework: Framework) -> Result<String> {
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

    if framework == Framework::Electron {
        let id = doc
            .get("productName")
            .or_else(|| doc.get("name"))
            .and_then(Value::as_str)
            .context("expected Electron productName or name in package.json")?;
        ensure!(
            !id.is_empty()
                && id.trim() == id
                && !id.ends_with('.')
                && !id
                    .chars()
                    .any(|c| c.is_control() || r#"<>:"/\\|?*"#.contains(c)),
            "invalid Electron profile name at {source}. Supply a portable productName"
        );
        return Ok(id.to_owned());
    }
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

/// Select the highest stable version strictly behind the target, never a tag on it.
pub fn previous(target: &str) -> Result<String> {
    let rev = if target == "WORKTREE" || target.starts_with("file:") {
        "HEAD"
    } else {
        target
    };
    let git = |args: &[&str]| -> Result<String> {
        let out = Command::new("git")
            .args(args)
            .output()
            .context("starting git")?;
        ensure!(
            out.status.success(),
            "git {} failed: {}",
            args[0],
            String::from_utf8_lossy(&out.stderr).trim()
        );
        Ok(String::from_utf8(out.stdout)?.trim().to_owned())
    };
    ensure!(
        git(&["rev-parse", "--is-shallow-repository"])? == "false",
        "previous requires full Git history. Use fetch-depth: 0 or specify --from explicitly"
    );
    let commit = git(&[
        "rev-parse",
        "--verify",
        "--end-of-options",
        &format!("{rev}^{{commit}}"),
    ])?;
    let tags = git(&["tag", "--merged", &commit, "--no-contains", &commit])?;
    let mut best = None;
    for tag in tags.lines() {
        let mut version = [0_u64; 3];
        let mut parts = tag.strip_prefix('v').unwrap_or(tag).split('.');
        if !version.iter_mut().all(|n| {
            let Some(part) = parts.next() else {
                return false;
            };
            if part.starts_with('+') || (part.len() > 1 && part.starts_with('0')) {
                return false;
            }
            let Ok(value) = part.parse() else {
                return false;
            };
            *n = value;
            true
        }) || parts.next().is_some()
        {
            continue;
        }
        best = best.max(Some((version, tag)));
    }
    let (_,tag)=best.context("no earlier reachable stable tag (vX.Y.Z or X.Y.Z). Fetch tags or specify --from explicitly")?;
    Ok(format!("refs/tags/{tag}"))
}
