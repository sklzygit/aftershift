use crate::layout::AREAS;
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    #[serde(default)]
    target: Option<String>,
    #[serde(default)]
    json: BTreeMap<String, Value>,
}

pub struct FileCase {
    pub source: String,
    pub target: String,
    bytes: Vec<u8>,
    json: BTreeMap<String, Value>,
}

fn valid(key: &str) -> Result<()> {
    let Some((area, tail)) = key.split_once('/') else {
        bail!("expected AREA/filename: {key}")
    };
    ensure!(
        AREAS.contains(&area)
            && tail.split('/').all(|s| !s.is_empty()
                && !s.ends_with(['.', ' '])
                && !s.contains([':', '\\', '\0'])),
        "invalid fixture path {key:?}"
    );
    Ok(())
}

pub fn resolve(roots: &[PathBuf; 5], key: &str) -> PathBuf {
    let (area, tail) = key.split_once('/').unwrap();
    roots[AREAS.iter().position(|s| *s == area).unwrap()].join(tail)
}

fn regular(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !meta.file_type().is_symlink() && (meta.is_file() || meta.is_dir())
}

fn collect(root: &Path, dir: &Path, files: &mut BTreeMap<String, Vec<u8>>) -> Result<()> {
    let meta = dir.symlink_metadata()?;
    ensure!(
        regular(&meta),
        "unsupported link or special file: {}",
        dir.display()
    );
    if meta.is_dir() {
        for entry in fs::read_dir(dir)? {
            collect(root, &entry?.path(), files)?
        }
    } else {
        let key = dir
            .strip_prefix(root)?
            .to_str()
            .context("non UTF-8 filename")?
            .replace(std::path::MAIN_SEPARATOR, "/");
        valid(&key)?;
        files.insert(key, fs::read(dir)?);
    }
    Ok(())
}

pub fn load(dir: &Path) -> Result<Vec<FileCase>> {
    let root = dir.join("files");
    let mut files = BTreeMap::new();
    ensure!(root.is_dir(), "expected {}", root.display());
    collect(&root, &root, &mut files)?;
    ensure!(!files.is_empty(), "empty fixture");
    let path = dir.join("checks.json");
    let mut rules: BTreeMap<String, Rule> = if path.try_exists()? {
        serde_json::from_slice(&fs::read(path)?)?
    } else {
        BTreeMap::new()
    };
    let mut cases = Vec::new();
    for (source, bytes) in files {
        let rule = rules.remove(&source).unwrap_or_else(|| Rule {
            target: None,
            json: BTreeMap::new(),
        });
        let target = rule.target.unwrap_or_else(|| source.clone());
        valid(&target)?;
        for pointer in rule.json.keys() {
            ensure!(
                pointer.is_empty() || pointer.starts_with('/'),
                "invalid JSON pointer {pointer:?}"
            );
        }
        cases.push(FileCase {
            source,
            target,
            bytes,
            json: rule.json,
        });
    }
    ensure!(
        rules.is_empty(),
        "checks refer to missing fixture files: {:?}",
        rules.keys()
    );
    Ok(cases)
}

impl FileCase {
    pub fn seed(&self, path: &Path) -> Result<()> {
        fs::create_dir_all(path.parent().unwrap())?;
        use std::io::Write;
        fs::File::create_new(path)
            .with_context(|| format!("fixture collision at {}", self.source))?
            .write_all(&self.bytes)?;
        Ok(())
    }

    pub fn verify(&self, home: &Path, relative: &Path) -> Result<()> {
        let mut path = home.to_owned();
        for component in relative.components() {
            path.push(component);
            let meta = path
                .symlink_metadata()
                .context("missing or inaccessible destination")?;
            ensure!(regular(&meta), "unexpected link or special file");
        }
        ensure!(path.is_file(), "destination is not a file");
        let actual = fs::read(path)?;
        if self.json.is_empty() {
            ensure!(actual == self.bytes, "contents changed");
        } else {
            let doc: Value = serde_json::from_slice(&actual).context("invalid JSON")?;
            for (pointer, expected) in &self.json {
                ensure!(
                    doc.pointer(pointer) == Some(expected),
                    "JSON mismatch at {pointer:?}"
                );
            }
        }
        Ok(())
    }
}
