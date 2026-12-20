use crate::{
    host::command,
    model::{Finding, Group, Verdict},
};
use serde::Deserialize;
use std::io;
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Usage {
    #[serde(rename = "Type")]
    kind: String,
    size: String,
    reclaimable: String,
    active: String,
    total_count: String,
}
fn bytes(s: &str) -> Option<u64> {
    let v = s.split_whitespace().next()?;
    let at = v.find(|c: char| !c.is_ascii_digit() && c != '.')?;
    let k = match &v[at..] {
        "B" => 1.0,
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        "KiB" => 1024.,
        "MiB" => 1048576.,
        "GiB" => 1073741824.,
        _ => return None,
    };
    Some((v[..at].parse::<f64>().ok()? * k) as u64)
}
pub(super) fn read(endpoint: &str) -> io::Result<Vec<Finding>> {
    let out = command(
        "docker",
        &["--host", endpoint, "system", "df", "--format", "{{json .}}"],
        None,
        18,
        64 * 1024,
    )?
    .output()?;
    let mut rows = Vec::new();
    for row in serde_json::Deserializer::from_slice(&out).into_iter::<Usage>() {
        let u = row?;
        let (id, title, state, reason) = match u.kind.as_str() {
            "Images" => (
                "docker-images",
                "Docker · образы",
                Verdict::Review,
                "Локально собранный образ может быть единственной копией.",
            ),
            "Containers" => (
                "docker-containers",
                "Docker · контейнеры",
                Verdict::Protected,
                "Остановленный контейнер может содержать изменения.",
            ),
            "Local Volumes" => (
                "docker-volumes",
                "Docker · тома",
                Verdict::Protected,
                "Тома могут содержать рабочие базы, даже когда все контейнеры остановлены.",
            ),
            "Build Cache" => (
                "docker-build",
                "Docker · сборочный кэш",
                Verdict::Review,
                "BuildKit оценивает возможность очистки. Слои могут быть общими.",
            ),
            _ => continue,
        };
        let f = Finding::new(
            id,
            title,
            Group::Docker,
            state,
            None,
            vec![
                format!("Всего · {}. Активных · {}.", u.total_count, u.active),
                format!("Оценка Docker для категории · {}.", u.reclaimable),
                reason.into(),
            ],
        );
        rows.push(if let Some(n) = bytes(&u.size) {
            f.measured(n, false)
        } else {
            f
        });
    }
    if rows.is_empty() {
        return Err(io::Error::other("Docker вернул пустую сводку"));
    }
    Ok(rows)
}
