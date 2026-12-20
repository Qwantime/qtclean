//! Timestamps describe the evidence observed, never a deletion permission.
use crate::disk;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Current,
    Superseded,
    Review,
}
#[derive(Clone, Debug, Serialize)]
pub struct Assessment {
    pub state: Status,
    pub at: Option<u64>,
    pub reason: &'static str,
}
impl Assessment {
    pub fn new(state: Status, at: Option<u64>, reason: &'static str) -> Self {
        Self { state, at, reason }
    }
}
pub fn changed(path: &Path) -> Option<u64> {
    let m = fs::symlink_metadata(path).ok()?;
    if m.is_symlink() {
        return None;
    }
    m.modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|t| t.as_secs())
        .filter(|n| *n > 0)
}
pub fn iso(value: &str) -> Option<u64> {
    chrono::DateTime::parse_from_rfc3339(value)
        .ok()?
        .timestamp()
        .try_into()
        .ok()
        .filter(|n| *n > 0)
}
pub fn observed(rule: &str, path: Option<&Path>, facts: &[String]) -> Option<Assessment> {
    use Status::*;
    if rule == "docker-cache" {
        let last = facts
            .iter()
            .find_map(|s| s.strip_prefix("Последнее использование · ").and_then(iso));
        let used = facts.iter().any(|s| s == "Используется сборщиком.");
        return Some(Assessment::new(
            if used { Current } else { Review },
            last,
            if used {
                "Слой использовался сборщиком при проверке."
            } else {
                "Дата последнего использования из отчёта BuildKit."
            },
        ));
    }
    let p = path.filter(|p| disk::physical(p))?;
    let latest = |paths: &[&str]| paths.iter().filter_map(|s| changed(&p.join(s))).max();
    let (at, reason) = match rule {
        "swift-build"
            if disk::real_file(&p.join("build.db"))
                && ["debug", "release"].iter().any(|s| {
                    p.join(s).canonicalize().is_ok_and(|d| {
                        d.starts_with(p) && disk::real_file(&d.join("description.json"))
                    })
                }) =>
        {
            return Some(Assessment::new(
                Current,
                latest(&["build.db", "debug.yaml", "release.yaml"]),
                "Профиль SwiftPM указывает на результат с описанием сборки.",
            ));
        }
        "swift-build" => (
            latest(&["build.db", "debug.yaml", "release.yaml"]),
            "Последнее обновление базы или плана сборки SwiftPM.",
        ),
        "cargo-target" if !disk::real_file(&p.join("CACHEDIR.TAG")) => (
            changed(p),
            "Каталог target без сигнатуры кэша Cargo. Здесь могут находиться ручные материалы.",
        ),
        "cargo-target" => (
            latest(&[
                ".rustc_info.json",
                "debug/.cargo-lock",
                "release/.cargo-lock",
            ]),
            "Каталог Cargo. Поколения определяются отдельно для каждого модуля.",
        ),
        "next-build"
            if p.parent().is_some_and(|dir| {
                dir.join(".git").exists() && disk::real_file(&dir.join("package.json"))
            }) && disk::real_file(&p.join("BUILD_ID"))
                && disk::real_file(&p.join("build-manifest.json")) =>
        {
            return Some(Assessment::new(
                Current,
                changed(&p.join("BUILD_ID")),
                "В этой папке есть идентификатор и манифест завершённой сборки Next.js.",
            ));
        }
        "next-build" => (
            latest(&["build-manifest.json", "cache", "server"]),
            "Текущая сборка основного проекта не подтверждена. Это может быть промежуточный результат.",
        ),
        _ => (changed(p), "Дата изменения записи на диске."),
    };
    Some(Assessment::new(Review, at.or_else(|| changed(p)), reason))
}
#[derive(Deserialize)]
struct SavedRow {
    id: String,
    rule: String,
    path: Option<PathBuf>,
    evidence: Vec<String>,
}
#[derive(Deserialize)]
struct SavedReport {
    scan_id: String,
    findings: Vec<SavedRow>,
}
/// Hydrate older snapshots for display without replacing their report or invalidating annotations.
pub fn saved(report: &Path, scan: &str) -> io::Result<BTreeMap<String, Assessment>> {
    let r: SavedReport = serde_json::from_slice(&disk::small_file(report, 64 * 1024 * 1024)?)?;
    if r.scan_id != scan {
        return Err(io::Error::other("Сохранённая проверка уже сменилась."));
    }
    Ok(r.findings
        .into_iter()
        .filter_map(|f| observed(&f.rule, f.path.as_deref(), &f.evidence).map(|a| (f.id, a)))
        .collect())
}
