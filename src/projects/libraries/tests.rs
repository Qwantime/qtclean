use super::*;
use std::fs;

/// What a manifest says of a folder.
#[derive(Debug, PartialEq)]
enum Tier {
    /// A parsed key leads into it: a blocker.
    Blocks,
    /// The text mentions a path to it: a caution.
    Mentions,
    Nothing,
}
/// The tier of `text` written to `file`, for `root`.
fn tier(file: &Path, text: &str, root: &Path) -> Tier {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
    let found = evidence([file], root, &[]);
    fs::remove_file(file).unwrap();
    match (found.dependant, found.mentions.is_empty()) {
        (Some(_), _) => Tier::Blocks,
        (None, false) => Tier::Mentions,
        (None, true) => Tier::Nothing,
    }
}
/// `app` with its manifests, `lib` beside it, and the folder that holds both.
fn folders() -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let (app, lib) = (base.join("app"), base.join("lib"));
    for folder in [&app, &lib] {
        fs::create_dir_all(folder).unwrap();
    }
    (tmp, base, app, lib)
}

/// Every key a parsed package.json or Cargo.toml has its tool read for a local path blocks:
/// the review found Yarn's resolutions, the overrides of npm and pnpm, `git+file://` and Cargo's
/// `git = "file://…"`, `[replace]` and `[patch]` unread.
#[test]
fn a_parsed_key_that_leads_into_the_folder_blocks() {
    let (_tmp, _, app, lib) = folders();
    let abs = lib.to_str().unwrap();
    let npm = [
        r#"{"resolutions": {"pad": "portal:../lib"}}"#.to_owned(),
        r#"{"resolutions": {"**/pad": "file:../lib"}}"#.into(),
        r#"{"overrides": {"pad": {"left": "file:../lib"}}}"#.into(),
        r#"{"pnpm": {"overrides": {"pad": "link:../lib"}}}"#.into(),
        format!(r#"{{"dependencies": {{"pad": "git+file://{abs}#main"}}}}"#),
        format!(r#"{{"devDependencies": {{"pad": "{abs}"}}}}"#),
        r#"{"dependencies": {"pad": "./../lib"},}"#.into(),
    ];
    for text in &npm {
        assert_eq!(
            tier(&app.join("package.json"), text, &lib),
            Tier::Blocks,
            "{text}"
        );
    }
    let cargo = [
        "[dependencies]\npad = { path = \"../lib\" }\n".to_owned(),
        format!("[dependencies]\npad = {{ git = \"file://{abs}\" }}\n"),
        "[replace]\n\"pad:1.0.0\" = { path = \"../lib\" }\n".into(),
        "[patch.crates-io]\npad = { path = \"../lib\" }\n".into(),
        "[target.'cfg(unix)'.dependencies]\npad = { path = \"../lib\" }\n".into(),
    ];
    for text in &cargo {
        assert_eq!(
            tier(&app.join("Cargo.toml"), text, &lib),
            Tier::Blocks,
            "{text}"
        );
    }
}

/// A workspace blocks the folders its patterns take in, and not those it takes out: Cargo's
/// `exclude` and npm's `!`. Their mention of the folder stays a caution.
#[test]
fn a_workspace_blocks_what_it_takes_in_and_not_what_it_takes_out() {
    let (_tmp, _, app, _) = folders();
    let (crate_, package) = (app.join("crates/x"), app.join("packages/a"));
    for folder in [&crate_, &package] {
        fs::create_dir_all(folder).unwrap();
    }
    let cargo = app.join("Cargo.toml");
    let members = "[workspace]\nmembers = [\"crates/*\"]\n";
    assert_eq!(tier(&cargo, members, &crate_), Tier::Blocks);
    let excluded = format!("{members}exclude = [\"crates/x\"]\n");
    assert_eq!(tier(&cargo, &excluded, &crate_), Tier::Mentions);
    let npm = app.join("package.json");
    let yarn = r#"{"workspaces": {"packages": ["packages/*"]}}"#;
    assert_eq!(tier(&npm, yarn, &package), Tier::Blocks);
    let negated = r#"{"workspaces": ["packages/*", "!packages/a"]}"#;
    assert_ne!(tier(&npm, negated, &package), Tier::Blocks);
}

/// A pattern that a matcher going back at every `*` would take years over is decided at once.
#[test]
fn a_pathological_pattern_is_decided_at_once() {
    let started = std::time::Instant::now();
    assert!(!matches("*a*a*a*a*a*a*a*a*a*a*b", &"a".repeat(40)));
    assert!(matches(
        "*a*a*a*a*a*a*a*a*a*a*b",
        &format!("{}b", "a".repeat(40))
    ));
    assert!(matches("tools/*-cli", "tools/b-cli") && !matches("*-cli", "cli"));
    assert!(started.elapsed() < std::time::Duration::from_millis(100));
}

/// What only the text says is a caution, from every kind of manifest, parsed or not: a path
/// that leads into the folder by its letters or through a link, its path from the manifest
/// exactly, and a path of variables that ends in its name.
#[test]
fn a_path_in_the_text_that_leads_into_the_folder_is_a_mention() {
    let (_tmp, base, app, lib) = folders();
    std::os::unix::fs::symlink(&lib, base.join("shared")).unwrap();
    let cases = [
        (
            app.join("package.json"),
            r#"{"myTool": {"root": "../lib"}}"#,
        ),
        (
            base.join("docker-compose.dev.yml"),
            "services:\n  web:\n    build:\n      context: ..\n      dockerfile: lib/Dockerfile\n",
        ),
        (
            base.join(".gitmodules"),
            "[submodule \"x\"]\n\tpath = lib\n\turl = ../lib.git\n",
        ),
        (
            base.join("compose.yaml"),
            "services:\n  web:\n    build:\n      context: lib\n",
        ),
        (
            app.join("compose.yaml"),
            "services:\n  web:\n    volumes:\n      - ../shared:/var/www\n",
        ),
        (
            app.join("pyproject.toml"),
            "[tool.poetry.dependencies]\nlib = { path = \"../lib\", develop = true }\n",
        ),
        (
            app.join("go.mod"),
            "module app\nreplace example.com/lib => ../lib\n",
        ),
        (app.join("requirements/dev.txt"), "-e ../lib\n"),
        (
            app.join("Pipfile"),
            "[packages]\nlib = {path = \"${PWD}/../lib\", editable = true}\n",
        ),
        (
            app.join("deno.json"),
            r#"{"imports": {"lib/": "file:///${PROJECT_ROOT}/../lib/"}}"#,
        ),
        (
            app.join("tsconfig.base.json"),
            r#"{"compilerOptions": {"paths": {"@lib/*": ["{root:parent:uri}/lib/*"]}}}"#,
        ),
        (
            app.join("Gemfile"),
            "gem \"lib\", path: \"$HOME/Work/lib\"\n",
        ),
        (
            app.join("App.xcodeproj/project.pbxproj"),
            "path = ../lib/Sources; sourceTree = \"<group>\";\n",
        ),
        (
            app.join(".cargo/config.toml"),
            "[patch.crates-io]\npad = { path = \"../lib\" }\n",
        ),
        // What the first review found the text reading missed, in manifests that do not parse.
        (
            app.join("Cargo.toml"),
            "[package\n# don't publish\nlib = { path = \"../lib\" }\n",
        ),
        (
            app.join("Cargo.toml"),
            "[package\nname = \"app\nlib = { path = \"../lib\" }\n",
        ),
        (
            app.join("Cargo.toml"),
            "[package\nwin = 'C:\\'\nlib = { path = \"../lib\" }\n",
        ),
        (
            app.join("package.json"),
            "{\n// it's patched\n\"dependencies\": {\"lib\": \"file:../lib\"}\n",
        ),
    ];
    for (file, text) in &cases {
        assert_eq!(
            tier(file, text, &lib),
            Tier::Mentions,
            "{}: {text}",
            file.display()
        );
    }
}

/// What is not a path to the folder is nothing: a package pinned to a version beside a folder
/// of its name, a path to another folder whose name begins the same way or holds a space, a
/// path to the folders around it, a dependency from a registry.
#[test]
fn what_does_not_lead_into_the_folder_is_nothing() {
    let (_tmp, base, app, lib) = folders();
    let requests = app.join("requests");
    fs::create_dir_all(&requests).unwrap();
    fs::create_dir_all(base.join("lib copy")).unwrap();
    fs::create_dir_all(base.join("library")).unwrap();
    let pins = app.join("requirements.txt");
    assert_eq!(tier(&pins, "requests==2.31\n", &requests), Tier::Nothing);
    assert_eq!(tier(&pins, "requests >= 2.31\n", &requests), Tier::Nothing);
    assert_eq!(
        tier(
            &app.join("Pipfile"),
            "[packages]\nrequests = \"*\"\n",
            &requests
        ),
        Tier::Nothing
    );
    let others = [
        "-e \"../lib copy\"\n",
        "-e ../library\n",
        "x = ../lib-up\nup = ..\nhere = .\n",
        "pad==1.0\n",
    ];
    for text in others {
        assert_eq!(tier(&pins, text, &lib), Tier::Nothing, "{text}");
    }
    let registry = r#"{"name": "app", "dependencies": {"pad": "^1.0.0"}}"#;
    assert_eq!(
        tier(&app.join("package.json"), registry, &lib),
        Tier::Nothing
    );
}

/// A manifest is read through a symbolic link; one that cannot be read is counted as such and
/// names nothing; one larger than is read is searched as far as it is read.
#[test]
fn a_manifest_is_read_through_a_link_and_as_far_as_it_is_read() {
    use std::os::unix::fs::PermissionsExt;
    let (_tmp, base, app, lib) = folders();
    let real = base.join("real.json");
    fs::write(&real, r#"{"dependencies": {"lib": "file:../lib"}}"#).unwrap();
    let linked = app.join("package.json");
    std::os::unix::fs::symlink(&real, &linked).unwrap();
    assert!(evidence([linked.as_path()], &lib, &[]).dependant.is_some());
    fs::remove_file(&linked).unwrap();
    let closed = app.join("Gemfile");
    fs::write(&closed, "gem 'lib', path: '../lib'").unwrap();
    // As root every file can be read: this part is skipped.
    if unsafe { libc::getuid() } != 0 {
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
        let found = evidence([closed.as_path()], &lib, &[]);
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!((found.unread, found.searched), (vec![closed.clone()], 0));
    }
    let large = app.join("Podfile");
    let early = format!("pod 'Lib', :path => '../lib'\n{}", "#\n".repeat(1_500_000));
    assert_eq!(tier(&large, &early, &lib), Tier::Mentions);
    let late = format!("{}pod 'Lib', :path => '../lib'\n", "#\n".repeat(1_500_000));
    assert_eq!(tier(&large, &late, &lib), Tier::Nothing);
}

/// A trailing comma goes whatever stands between it and its bracket: blank lines, line ends of
/// either kind, comments. A comma that is not trailing stays, and nothing inside a string
/// changes, escaped quotes included. A byte-order mark goes too.
#[test]
fn a_trailing_comma_goes_whatever_stands_before_its_bracket() {
    use serde_json::json;
    let cases = [
        (
            "{\n  \"dependencies\": {\n    \"@x/a\": \"^1.0.0\",\n    \"@y/b-c\": \"^2.10.0\",\n\n  },\n  \"other\": {}\n}\n",
            json!({"dependencies": {"@x/a": "^1.0.0", "@y/b-c": "^2.10.0"}, "other": {}}),
        ),
        ("{\"a\": 1, // the last\n}", json!({"a": 1})),
        ("{\"a\": [1, 2, /* one\n two */ ]}", json!({"a": [1, 2]})),
        (
            "{\"a\": \"x,}\", \"b\": \"y, ]\",}",
            json!({"a": "x,}", "b": "y, ]"}),
        ),
        (
            "{\"a\": {\"b\": [1, [2,], {\"c\": 3,},],},}",
            json!({"a": {"b": [1, [2], {"c": 3}]}}),
        ),
        ("{\r\n  \"a\": 1,\r\n\r\n}\r\n", json!({"a": 1})),
        ("\u{feff}{\"a\": 1,}", json!({"a": 1})),
        ("\u{feff}{\"a\": 1}", json!({"a": 1})),
        (
            "{\"a\": \"say \\\"x,}\\\"\", \"b\": \"c\\\\\",}",
            json!({"a": "say \"x,}\"", "b": "c\\"}),
        ),
        (
            "{\"scripts\": {\"build\": \"echo \\\"built\\\"\"},\n\"x\": 1,\n}",
            json!({"scripts": {"build": "echo \"built\""}, "x": 1}),
        ),
    ];
    let failed: Vec<&str> = cases
        .iter()
        .filter(|(text, expected)| {
            let parsed = parse(Path::new("package.json"), text.as_bytes());
            parsed.ok().as_ref() != Some(expected)
        })
        .map(|(text, _)| *text)
        .collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

/// The scan's strict reading takes a package.json with comments and trailing commas as parsed.
#[test]
fn the_scan_reads_a_package_json_with_comments_and_trailing_commas() {
    let (_tmp, _, app, lib) = folders();
    let manifest = "{\n  // it's patched, see /* here */\n  \"dependencies\": {\n    \
                    \"lib\": \"file:../lib\", /* local */\n    \"note\": \"a,} //b\",\n  },\n}\n";
    fs::write(app.join("package.json"), manifest).unwrap();
    assert_eq!(targets(&app).unwrap(), BTreeSet::from([lib]));
}

/// A key a parsed manifest's tool reads proves a dependency on a path into the folder whether
/// or not that path is there now: the trim removes `dist` and `target` and leaves the
/// dependency as it was.
#[test]
fn a_proven_key_into_a_part_of_the_folder_not_there_now_blocks() {
    let (_tmp, _, app, lib) = folders();
    let npm = r#"{"dependencies": {"x": "file:../lib/dist"}}"#;
    assert_eq!(tier(&app.join("package.json"), npm, &lib), Tier::Blocks);
    let cargo = "[dependencies]\ncore = { path = \"../lib/crates/core\" }\n";
    assert_eq!(tier(&app.join("Cargo.toml"), cargo, &lib), Tier::Blocks);
    let elsewhere = r#"{"dependencies": {"x": "file:../library/dist"}}"#;
    assert_eq!(
        tier(&app.join("package.json"), elsewhere, &lib),
        Tier::Nothing
    );
}

/// Text that names a folder's name and is no path to it mentions nothing: an image, a port,
/// an address, a value built of variables that stand for no folder here, a key, a package of a
/// registry. A path of variables that do stand for a folder here, or that climbs with `..`, is
/// still a mention, said as one built of variables.
#[test]
fn a_name_in_text_that_is_no_path_mentions_nothing() {
    let (_tmp, base, _, _) = folders();
    let names = ["app", "api", "web", "docs", "src", "test"];
    let roots = names.map(|name| base.join(name));
    for root in &roots {
        fs::create_dir_all(root).unwrap();
    }
    let compose = "services:\n  api:\n    image: ghcr.io/${OWNER}/api:latest\n    ports:\n      \
        - \"8080:8080\"\n      - \"${API_PORT}:3000\"\n    environment:\n      - \
        PUBLIC_URL=${PUBLIC_URL}/api/v1\n      - REGISTRY_URL=${REGISTRY}/api\n      - \
        DOCS=https://example.com/docs\n    healthcheck:\n      test: [\"CMD\", \"curl\", \"-f\", \
        \"http://localhost:${API_PORT}/api/health\"]\n  web:\n    image: ${REGISTRY}/web\n    \
        environment:\n      API: http://api:3000/api\n  test:\n    image: node:20\n";
    let tsconfig = r#"{"compilerOptions": {"baseUrl": ".", "paths": {"@app/*": ["${configDir}/src/*"], "@docs": ["${configDir}/src/docs"]}}}"#;
    let npm = r#"{"scripts": {"docs": "typedoc", "test": "vitest", "web": "vite build"}, "dependencies": {"api": "^1.0.0", "app": "^2.0.0"}, "devDependencies": {"src": "1.0.0"}}"#;
    let files = [
        (base.join("compose.yaml"), compose),
        (base.join("tsconfig.json"), tsconfig),
        (base.join("package.json"), npm),
    ];
    let mut said = Vec::new();
    for (file, text) in &files {
        fs::write(file, text).unwrap();
    }
    for root in &roots {
        let found = evidence(files.iter().map(|(file, _)| file.as_path()), root, &[]);
        assert!(found.dependant.is_none(), "{}", root.display());
        said.extend(
            found
                .mentions
                .into_iter()
                .map(|(file, mention)| (file, mention.word)),
        );
    }
    assert!(said.is_empty(), "{said:#?}");
}

/// What is still a mention: paths that lead into the folder, and paths of variables that stand
/// for a folder here or that climb with `..`, these said as built of variables. A `#…` after a
/// path is cut off before the word is judged.
#[test]
fn a_path_to_the_folder_is_still_a_mention_however_it_is_built() {
    let (_tmp, base, app, lib) = folders();
    let led = [
        (
            app.join("compose.yaml"),
            "services:\n  web:\n    volumes:\n      - ../lib:/var/www/x\n",
        ),
        (
            base.join("compose.yaml"),
            "services:\n  web:\n    build:\n      context: ./lib\n",
        ),
        (
            base.join(".gitmodules"),
            "[submodule \"lib\"]\n\tpath = lib\n",
        ),
        (app.join("requirements.txt"), "-e file:../lib#egg=lib\n"),
    ];
    let built = [
        (
            app.join("Pipfile"),
            "[packages]\nlib = {path = \"${PWD}/../lib\"}\n",
        ),
        (
            app.join("deno.json"),
            r#"{"imports": {"x/": "file:///${PROJECT_ROOT}/../lib/"}}"#,
        ),
        (
            app.join("tsconfig.json"),
            r#"{"paths": {"@lib/*": ["{root:parent:uri}/lib"]}}"#,
        ),
        (
            app.join("Gemfile"),
            "gem \"lib\", path: \"$HOME/Work/lib\"\n",
        ),
        (
            app.join("Podfile"),
            "pod 'Lib', :path => \"${ANY}/../lib\"\n",
        ),
    ];
    for (cases, is_built) in [(&led[..], false), (&built[..], true)] {
        for (file, text) in cases {
            fs::write(file, text).unwrap();
            let found = evidence([file.as_path()], &lib, &[]);
            fs::remove_file(file).unwrap();
            let mention = found.mentions.first().map(|(_, mention)| mention.built);
            assert_eq!(mention, Some(is_built), "{}: {text}", file.display());
        }
    }
}

/// An absolute path outside the home folder is taken by its letters: a link there is not
/// followed, as a mount that does not answer would hold the plan.
#[test]
fn an_absolute_path_outside_the_home_folder_is_taken_by_its_letters() {
    let (_tmp, base, app, lib) = folders();
    let link = base.join("shared");
    std::os::unix::fs::symlink(&lib, &link).unwrap();
    let file = app.join("compose.yaml");
    let absolute = format!(
        "services:\n  web:\n    volumes:\n      - {}:/srv\n",
        link.display()
    );
    let outside = !std::env::var_os("HOME").is_some_and(|home| base.starts_with(home));
    let expected = if outside {
        Tier::Nothing
    } else {
        Tier::Mentions
    };
    assert_eq!(tier(&file, &absolute, &lib), expected);
    let relative = "services:\n  web:\n    volumes:\n      - ../shared:/srv\n";
    assert_eq!(tier(&file, relative, &lib), Tier::Mentions);
}

/// A quoted word right before a colon is a key, whatever spacing follows: compact JSON names a
/// package of a registry as spaced JSON does, and mentions no folder of that name.
#[test]
fn a_quoted_key_is_a_key_in_compact_json_too() {
    let (_tmp, base, _, lib) = folders();
    let npm = base.join("package.json");
    for text in [
        r#"{"dependencies":{"lib":"^1.0.0"}}"#,
        r#"{"dependencies": {"lib": "^1.0.0"}}"#,
        "{\n  \"dependencies\" :\n  {\"lib\"  :\"^1.0.0\"}\n}",
    ] {
        assert_eq!(tier(&npm, text, &lib), Tier::Nothing, "{text}");
    }
    let compose = base.join("compose.yaml");
    let mount = "services:\n  web:\n    volumes:\n      - \"lib:/srv\"\n";
    assert_eq!(tier(&compose, mount, &lib), Tier::Mentions);
}
