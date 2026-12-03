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
pub fn inventory(detailed: bool) -> io::Result<(Vec<Finding>, Option<String>)> {
    let out = command(
        "docker",
        &[
            "context",
            "inspect",
            "--format",
            "{{.Endpoints.docker.Host}}",
        ],
        None,
        3,
        4096,
    )?
    .output()?;
    let endpoint = std::str::from_utf8(&out).map_err(io::Error::other)?.trim();
    if !endpoint.starts_with("unix:///") && !endpoint.starts_with("npipe:////./pipe/") {
        return Err(io::Error::other("выбран удалённый контекст"));
    }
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
                format!(
                    "Docker сообщает: {} всего, {} активных.",
                    u.total_count, u.active
                ),
                format!("По оценке Docker доступно для очистки: {}.", u.reclaimable),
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
    let mut warning = None;
    if detailed && let Some(socket) = endpoint.strip_prefix("unix://") {
        match images(socket) {
            Ok(extra) => rows.extend(extra),
            Err(e) => warning = Some(format!("Детализация образов Docker недоступна ({e}).")),
        }
    }
    Ok((rows, warning))
}

fn images(socket: &str) -> io::Result<Vec<Finding>> {
    let data = command(
        "curl",
        &[
            "--disable",
            "--silent",
            "--fail",
            "--max-time",
            "12",
            "--unix-socket",
            socket,
            "http://localhost/system/df?type=image&verbose=1",
        ],
        None,
        14,
        8 * 1024 * 1024,
    )?
    .output()?;
    let report: serde_json::Value = serde_json::from_slice(&data)?;
    let items = report
        .pointer("/ImageUsage/Items")
        .or_else(|| report.get("Images"))
        .and_then(|v| v.as_array())
        .ok_or_else(|| io::Error::other("версия Engine не вернула объекты"))?;
    Ok(items.iter().filter_map(image_candidate).collect())
}

fn image_candidate(v: &serde_json::Value) -> Option<Finding> {
    let tags = v.get("RepoTags")?;
    if v.get("Containers")?.as_i64()? != 0
        || !(tags.is_null() || tags.as_array().is_some_and(Vec::is_empty))
    {
        return None;
    }
    let created = v.get("Created")?.as_u64()?;
    if created == 0 || crate::model::now().saturating_sub(created) < 7 * 86400 {
        return None;
    }
    let id = v.get("Id")?.as_str()?.strip_prefix("sha256:")?;
    if id.len() != 64 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let f=Finding::new("docker-image",&format!("Образ без тега · {}",&id[..12]),Group::Docker,Verdict::Review,None,
        vec![format!("sha256:{id}"),"Docker сообщает о нуле контейнеров, включая остановленные. Теги отсутствуют. Образ создан более недели назад.".into(),"Размер включает только слои, уникальные для этого образа по данным Engine. Локальная сборка может быть единственной копией.".into()]).instance(id);
    let shared = v.get("SharedSize").and_then(|n| n.as_u64());
    let unique = v
        .get("Size")
        .and_then(|n| n.as_u64())
        .zip(shared)
        .and_then(|(n, s)| n.checked_sub(s));
    Some(if let Some(n) = unique {
        f.measured(n, false)
    } else {
        f
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn manual_image_review_requires_positive_evidence() {
        let image = json!({"Id":format!("sha256:{}","a".repeat(64)),"Containers":0,"RepoTags":[],"Size":900,"SharedSize":800,"Created":1});
        let finding = serde_json::to_value(image_candidate(&image).unwrap()).unwrap();
        assert_eq!(finding["bytes"], 100);
        assert!(finding["cleanup"].is_null());
        for (key, val) in [
            ("Containers", json!(1)),
            ("Containers", json!(-1)),
            ("RepoTags", json!(["fixture:v1"])),
            ("Created", json!(crate::model::now())),
        ] {
            let mut x = image.clone();
            x[key] = val;
            assert!(image_candidate(&x).is_none());
        }
        let mut unknown = image;
        unknown["SharedSize"] = json!(-1);
        assert!(
            serde_json::to_value(image_candidate(&unknown).unwrap()).unwrap()["bytes"].is_null()
        );
    }
}
