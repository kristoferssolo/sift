//! Development tooling: layer validation, data bundles, design token codegen
//! and the ornament atlas
pub mod atlas;
pub mod codegen;
pub mod data;
use cargo_metadata::MetadataCommand;
use color_eyre::eyre::{WrapErr, bail};
use serde::Deserialize;
use std::{cmp::Ordering, collections::BTreeMap, env, fmt};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    layer: u8,
    #[serde(default)]
    peers: Vec<String>,
    #[serde(default)]
    external: Vec<String>,
}

type Rules = BTreeMap<String, Rule>;

#[derive(Clone, Copy)]
struct Edge<'a> {
    name: &'a str,
    internal: bool,
}

impl Rule {
    fn allows_peer(&self, name: &str) -> bool {
        self.peers.iter().any(|peer| peer == name)
    }
    fn allows_external(&self, name: &str) -> bool {
        self.external.iter().any(|dep| dep == name)
    }
}
#[derive(Debug, PartialEq, Eq)]
enum Violation<'a> {
    Unclassified(&'a str),
    HigherLayer(&'a str, &'a str),
    UnlistedPeer(&'a str, &'a str),
    ExternalNotAllowed(&'a str, &'a str),
}
impl fmt::Display for Violation<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unclassified(name) => write!(f, "{name}: unclassified workspace crate"),
            Self::HigherLayer(from, to) => write!(f, "{from} -> {to}: higher layer"),
            Self::UnlistedPeer(from, to) => write!(f, "{from} -> {to}: unlisted same-layer edge"),
            Self::ExternalNotAllowed(from, to) => {
                write!(f, "{from} -> {to}: external dependency not allowed")
            }
        }
    }
}
fn violation<'a>(
    rules: &Rules,
    rule: &Rule,
    from: &'a str,
    edge: Edge<'a>,
) -> Option<Violation<'a>> {
    let to = edge.name;
    if !edge.internal {
        return (!rule.allows_external(to)).then_some(Violation::ExternalNotAllowed(from, to));
    }
    // Unclassified members are reported when visiting their own declarations.
    let target = rules.get(to)?;
    match target.layer.cmp(&rule.layer) {
        Ordering::Greater => Some(Violation::HigherLayer(from, to)),
        Ordering::Equal if !rule.allows_peer(to) => Some(Violation::UnlistedPeer(from, to)),
        _ => None,
    }
}
fn check<'a>(
    rules: &Rules,
    name: &'a str,
    edges: impl Iterator<Item = Edge<'a>>,
) -> Vec<Violation<'a>> {
    let Some(rule) = rules.get(name) else {
        return vec![Violation::Unclassified(name)];
    };
    edges
        .filter_map(|edge| violation(rules, rule, name, edge))
        .collect()
}

fn main() -> color_eyre::Result<()> {
    color_eyre::install()?;
    let mut args = env::args().skip(1);
    match (args.next().as_deref(), args.next().as_deref(), args.next()) {
        (Some("layers"), None, None) => {}
        (Some("data"), None, None) => return data::run(false),
        (Some("data"), Some("--check"), None) => return data::run(true),
        (Some("codegen"), None, None) => return codegen::run(false),
        (Some("codegen"), Some("--check"), None) => return codegen::run(true),
        (Some("atlas"), None, None) => return atlas::run(false),
        (Some("atlas"), Some("--check"), None) => return atlas::run(true),
        _ => bail!(
            "usage: cargo xtask layers | data [--check] | codegen [--check] | atlas [--check]"
        ),
    }
    let rules: Rules =
        toml::from_str(include_str!("../layers.toml")).wrap_err("loading layers.toml")?;
    let metadata = MetadataCommand::new()
        .no_deps()
        .other_options(vec!["--locked".into()])
        .exec()
        .wrap_err("running cargo metadata")?;
    let members = metadata.workspace_packages();
    let mut errors = Vec::new();
    for member in &members {
        // Check declarations across all targets and features, including renamed dependencies
        let edges = member.dependencies.iter().map(|dep| Edge {
            name: &dep.name,
            internal: members.iter().any(|other| {
                other.name.as_str() == dep.name
                    && dep.path.is_some()
                    && other.manifest_path.parent() == dep.path.as_deref()
            }),
        });
        errors.extend(check(&rules, &member.name, edges));
    }
    for error in &errors {
        eprintln!("{error}");
    }
    if !errors.is_empty() {
        bail!("{} layer violations", errors.len());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_all_direct_edge_kinds() {
        let rules: Rules = toml::from_str(
            r#"
 [base]
 layer=0
 [view]
 layer=4
 peers=["widget"]
 external=["iced"]
 [widget]
 layer=4
 [theme]
 layer=4
 [host]
 layer=6
 "#,
        )
        .unwrap();
        let edges = ["base", "widget", "theme", "host", "iced", "windows"]
            .into_iter()
            .map(|name| Edge {
                name,
                internal: rules.contains_key(name),
            });
        assert_eq!(
            check(&rules, "view", edges),
            [
                Violation::UnlistedPeer("view", "theme"),
                Violation::HigherLayer("view", "host"),
                Violation::ExternalNotAllowed("view", "windows")
            ]
        );
        assert_eq!(
            check(&rules, "missing", std::iter::empty()),
            [Violation::Unclassified("missing")]
        );
    }
}
