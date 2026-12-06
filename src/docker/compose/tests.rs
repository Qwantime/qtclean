use super::*;
use serde_json::json;

fn id(letter: char) -> String {
    letter.to_string().repeat(64)
}
fn image(letter: char) -> String {
    format!("sha256:{}", id(letter))
}
/// A container of the Compose project `project` started in `cwd`.
fn container(letter: char, cwd: &str, project: &str, uses: char, mounts: Value) -> Value {
    json!({"Id": id(letter), "Names": [format!("/{project}-{letter}")], "State": "running",
        "ImageID": image(uses), "Mounts": mounts,
        "Labels": {WORKDIR: cwd, PROJECT: project},
        "NetworkSettings": {"Networks": {"net": {"NetworkID": id('9')}}}})
}
fn volume(name: &str) -> Value {
    json!({"Type": "volume", "Name": name})
}
fn census(containers: Value) -> Census {
    let listed = |name: &str, project: Option<&str>| json!({"Name": name, "Labels": project.map(|p| json!({PROJECT: p}))});
    Census {
        containers,
        volumes: json!({"Volumes": [listed("atlas_pg", Some("atlas")), listed("cache", None),
            listed("legacy_data", Some("legacy")), listed(&id('e'), None)]}),
        images: json!([{"Id": image('1'), "RepoTags": ["atlas-web:latest"], "Size": 700},
            {"Id": image('2'), "RepoTags": ["<none>:<none>"], "Size": 90},
            {"Id": image('3'), "RepoTags": ["postgres:16"], "Size": 400}]),
        networks: json!([{"Id": id('9'), "Name": "atlas_default", "Labels": {PROJECT: "atlas"}},
            {"Id": id('8'), "Name": "bridge", "Labels": {}},
            {"Id": id('7'), "Name": "other_default", "Labels": {PROJECT: "other"}}]),
    }
}
fn names(estate: &Estate, kind: Kind) -> Vec<&str> {
    let of_kind = estate.members.iter().filter(|member| member.kind == kind);
    of_kind.map(|member| member.name.as_str()).collect()
}
fn kept(estate: &Estate) -> Vec<(Kind, &str)> {
    let kept = estate.kept.iter();
    kept.map(|kept| (kept.kind, kept.name.as_str())).collect()
}

#[test]
fn a_volume_and_an_image_belong_only_when_every_user_is_of_the_folder() {
    let root = Path::new("/Work/atlas");
    let ours = [volume("atlas_pg"), volume("cache"), volume(&id('e'))];
    let mut web = container('a', "/host_mnt/Work/atlas", "atlas", '1', json!(ours));
    web["State"] = json!("exited");
    let api = container('b', "/Work/atlas/api", "atlas", '3', json!([]));
    let mut containers = json!([web, api]);
    let alone = Estate::of(root, &census(containers.clone())).unwrap();
    assert_eq!(names(&alone, Kind::Container), ["atlas-a", "atlas-b"]);
    let anonymous = id('e');
    let volumes = ["atlas_pg", "cache", anonymous.as_str()];
    assert_eq!(names(&alone, Kind::Volume), volumes);
    assert_eq!(
        names(&alone, Kind::Image),
        ["atlas-web:latest", "postgres:16"]
    );
    assert_eq!(names(&alone, Kind::Network), ["atlas_default"]);
    assert!(alone.kept.is_empty() && alone.intruders.is_empty());
    let running: Vec<bool> = alone.members.iter().map(|m| m.running).collect();
    assert_eq!(running[..2], [false, true]);
    assert_eq!(alone.members[5].bytes, Some(700));
    assert_eq!(
        alone.members[0].row(),
        Some(key("docker-container", &id('a')))
    );
    assert_eq!(alone.members[5].row(), Some(key("docker-image", &id('1'))));

    // Another folder's container mounts one of the volumes, runs from one of the images
    // and joins the network.
    let other = container('c', "/Work/atlas-2", "other", '3', json!([volume("cache")]));
    containers.as_array_mut().unwrap().push(other);
    let shared = Estate::of(root, &census(containers)).unwrap();
    assert_eq!(names(&shared, Kind::Container), ["atlas-a", "atlas-b"]);
    assert_eq!(
        names(&shared, Kind::Volume),
        ["atlas_pg", anonymous.as_str()]
    );
    assert_eq!(names(&shared, Kind::Image), ["atlas-web:latest"]);
    assert!(names(&shared, Kind::Network).is_empty());
    let expected = [
        (Kind::Volume, "cache"),
        (Kind::Image, "postgres:16"),
        (Kind::Network, "atlas_default"),
    ];
    assert_eq!(kept(&shared), expected);
    assert!(shared.kept.iter().all(|k| k.reason.contains("other-c")));
}

#[test]
fn what_only_a_name_ties_to_the_folder_stays() {
    let root = Path::new("/Work/atlas");
    // A volume another Compose project created, mounted here as an external one.
    let mounts = json!([volume("legacy_data"), volume("atlas_pg"), volume("gone")]);
    let web = container('a', "/Work/atlas", "atlas", '1', mounts);
    let alone = Estate::of(root, &census(json!([web.clone()]))).unwrap();
    assert_eq!(names(&alone, Kind::Volume), ["atlas_pg"]);
    assert_eq!(kept(&alone), [(Kind::Volume, "legacy_data")]);
    assert!(alone.kept[0].reason.contains("legacy"));
    // A checkout elsewhere runs under the same Compose project name.
    let mut twin = container('d', "/Work/copy/atlas", "atlas", '2', json!([]));
    twin["NetworkSettings"] = json!({});
    let twins = Estate::of(root, &census(json!([web, twin]))).unwrap();
    assert!(names(&twins, Kind::Volume).is_empty() && names(&twins, Kind::Network).is_empty());
    let stays = [
        (Kind::Volume, "atlas_pg"),
        (Kind::Volume, "legacy_data"),
        (Kind::Network, "atlas_default"),
    ];
    assert_eq!(kept(&twins), stays);
    assert_eq!(names(&twins, Kind::Image), ["atlas-web:latest"]);
}

#[test]
fn nothing_is_attributed_without_a_container_of_the_folder() {
    let bind = |source: &str| json!([{"Type": "bind", "Source": source}, volume("atlas_pg")]);
    let inside = container(
        'c',
        "/Work/other",
        "atlas",
        '1',
        bind("/host_mnt/Work/atlas/db"),
    );
    let beside = container('d', "/Work/atlas-2", "x", '1', bind("/Work/atlas-2/db"));
    let mut loose = container('e', "", "", '1', bind("/Work/atlas"));
    loose["Labels"] = json!(null);
    let estate = Estate::of(
        Path::new("/Work/atlas"),
        &census(json!([inside, beside, loose])),
    )
    .unwrap();
    assert!(estate.members.is_empty() && estate.kept.is_empty());
    assert_eq!(estate.intruders.len(), 2, "{:?}", estate.intruders);
    assert!(estate.intruders[0].contains("atlas-c") && estate.intruders[0].contains("/db"));
    assert!(estate.intruders[1].contains("-e"));
}

#[test]
fn an_incomplete_answer_is_refused() {
    let root = Path::new("/Work/atlas");
    let good = container('a', "/Work/atlas", "atlas", '1', json!([]));
    for (field, value) in [
        ("Id", json!("short")),
        ("State", json!(null)),
        ("Mounts", json!(null)),
    ] {
        let mut broken = good.clone();
        broken[field] = value;
        assert!(
            Estate::of(root, &census(json!([broken]))).is_err(),
            "{field}"
        );
    }
    assert!(Estate::of(root, &census(json!({}))).is_err());
    assert!(Estate::of(Path::new("Work/atlas"), &census(json!([good]))).is_err());
}
