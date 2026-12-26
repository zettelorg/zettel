//! This crate decides, and leaves everything else to the server.

/// The lock file says it without running anything. It lists what any platform needs, so it says more
/// than is built, never less.
#[test]
fn there_is_no_runtime_and_no_socket_below_this_crate() {
    let lock = include_str!("../../../../Cargo.lock");
    let packages: Vec<_> = lock.split("[[package]]").collect();
    let find = |name: &str| {
        let line = format!("\nname = \"{name}\"\n");
        packages.iter().find(|package| package.contains(&line))
    };
    let mut open = vec![
        "zettel-api".to_owned(),
        "zettel-doc".to_owned(),
        "bytes".to_owned(),
    ];
    let mut seen = Vec::new();
    while let Some(name) = open.pop() {
        if seen.contains(&name) {
            continue;
        }
        let package = find(&name).unwrap();
        let dependencies = package
            .split_once("dependencies = [")
            .map_or("", |(_, rest)| rest);
        let names = dependencies
            .lines()
            .filter_map(|line| line.trim().strip_prefix('"'));
        open.extend(names.filter_map(|line| line.split([' ', '"']).next().map(str::to_owned)));
        seen.push(name);
    }
    for banned in ["tokio", "mio", "async-std", "hyper", "axum", "sqlx"] {
        assert!(!seen.iter().any(|name| name == banned), "{banned}");
    }
    let manifest = include_str!("../../Cargo.toml");
    let dependencies = manifest.split_once("\n[dependencies]\n").unwrap().1;
    let dependencies = dependencies.split_once("\n[").unwrap().0;
    let names: Vec<_> = dependencies
        .lines()
        .filter_map(|line| line.split_once(" ="))
        .collect();
    let names: Vec<_> = names.iter().map(|(name, _)| *name).collect();
    let known = [
        "bytes",
        "serde_json",
        "thiserror",
        "uuid",
        "zettel-api",
        "zettel-doc",
    ];
    assert_eq!(names, known, "look below the new one too");
}
