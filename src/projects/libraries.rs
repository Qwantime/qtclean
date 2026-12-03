//! Explicit paths in package manifests are evidence of a consumer outside a library's tree.
use crate::{
    disk,
    model::{Finding, Group, Verdict},
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::{Path, PathBuf},
};

fn manifest(path: &Path) -> io::Result<Value> {
    let bytes = disk::small_file(path, 2 * 1024 * 1024)?;
    if path.ends_with("Cargo.toml") {
        let source = std::str::from_utf8(&bytes).map_err(io::Error::other)?;
        let table: toml::Table = toml::from_str(source).map_err(io::Error::other)?;
        Ok(serde_json::to_value(table)?)
    } else {
        Ok(serde_json::from_slice(&bytes)?)
    }
}
fn cargo_paths(table: &Value, paths: &mut Vec<String>) {
    for section in ["dependencies", "dev-dependencies", "build-dependencies"] {
        for spec in table[section]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(_, v)| v)
        {
            if let Some(p) = spec["path"].as_str() {
                paths.push(p.into());
            }
        }
    }
}
pub(crate) fn targets(dir: &Path) -> io::Result<BTreeSet<PathBuf>> {
    let mut paths = Vec::new();
    let npm = dir.join("package.json");
    if npm.try_exists()? {
        let table = manifest(&npm)?;
        for section in [
            "dependencies",
            "devDependencies",
            "optionalDependencies",
            "peerDependencies",
        ] {
            for (_, spec) in table[section].as_object().into_iter().flatten() {
                if let Some(path) = spec.as_str().and_then(|s| {
                    s.strip_prefix("file:")
                        .or_else(|| s.strip_prefix("link:"))
                        .or_else(|| s.starts_with("../").then_some(s))
                }) {
                    paths.push(path.into());
                }
            }
        }
    }
    let cargo = dir.join("Cargo.toml");
    if cargo.try_exists()? {
        let table = manifest(&cargo)?;
        cargo_paths(&table, &mut paths);
        cargo_paths(&table["workspace"], &mut paths);
        for (_, target) in table["target"].as_object().into_iter().flatten() {
            cargo_paths(target, &mut paths);
        }
        for (_, registry) in table["patch"].as_object().into_iter().flatten() {
            for (_, dep) in registry.as_object().into_iter().flatten() {
                if let Some(path) = dep["path"].as_str() {
                    paths.push(path.into());
                }
            }
        }
    }
    Ok(paths
        .into_iter()
        .filter_map(|s| dir.join(s).canonicalize().ok())
        .collect())
}
pub(crate) fn inspect(manifests: &[PathBuf], warnings: &mut Vec<String>) -> Vec<Finding> {
    let mut consumers = BTreeMap::<PathBuf, BTreeSet<PathBuf>>::new();
    let mut incomplete = 0;
    for dir in manifests {
        match targets(dir) {
            Ok(paths) => {
                for path in paths {
                    consumers.entry(path).or_default().insert(dir.clone());
                }
            }
            Err(_) => incomplete += 1,
        }
    }
    if incomplete > 0 {
        warnings.push(format!(
            "Манифестов с непроверенными локальными зависимостями · {incomplete}."
        ));
    }
    consumers
        .into_iter()
        .map(|(path, dirs)| {
            let mut row = Finding::new(
                "local-library",
                "Локальная зависимость",
                Group::Packages,
                Verdict::Protected,
                Some(&path),
                dirs.iter()
                    .map(|d| format!("Путь указан в манифесте {}", d.display()))
                    .collect(),
            );
            for dir in dirs {
                row = row.with_origin(&dir, "dependency");
            }
            row
        })
        .collect()
}
