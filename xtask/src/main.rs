//! Development layer tooling for validating direct workspace dependencies
use cargo_metadata::MetadataCommand;
use serde::Deserialize;
use std::{collections::BTreeMap, env, error::Error};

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

struct Edge<'a> {
    name: &'a str,
    internal: bool,
}

fn check<'a>(rules: &Rules, name: &str, edges: impl Iterator<Item = Edge<'a>>) -> Vec<String> {
    let Some(rule) = rules.get(name) else {
        return vec![format!("{name}: unclassified workspace crate")];
    };
    let mut errors = Vec::new();
    for edge in edges {
        let dep = edge.name;
        let reason = if edge.internal {
            let Some(target) = rules.get(dep) else {
                continue;
            }; // Reported when visiting the unclassified member
            if target.layer > rule.layer {
                "higher layer"
            } else if target.layer == rule.layer && !rule.peers.iter().any(|peer| peer == dep) {
                "unlisted same-layer edge"
            } else {
                continue;
            }
        } else if rule.external.iter().any(|allowed| allowed == dep) {
            continue;
        } else {
            "external dependency not allowed"
        };
        errors.push(format!("{name} -> {dep}: {reason}"));
    }
    errors
}

fn main() -> Result<(), Box<dyn Error>> {
    if !env::args().skip(1).eq(["layers"]) {
        return Err("usage: cargo xtask layers".into());
    }
    let rules: Rules = toml::from_str(include_str!("../layers.toml"))?;
    let metadata = MetadataCommand::new()
        .no_deps()
        .other_options(vec!["--locked".into()])
        .exec()?;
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
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n").into())
    }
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
                "view -> theme: unlisted same-layer edge",
                "view -> host: higher layer",
                "view -> windows: external dependency not allowed"
            ]
        );
        assert_eq!(
            check(&rules, "missing", std::iter::empty()),
            ["missing: unclassified workspace crate"]
        );
    }
}
