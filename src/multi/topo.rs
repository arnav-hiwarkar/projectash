//! Repo dependency graphs (SPEC §4.3 `deps`): merge order, transitive deps, cycle detection.
//! Pure: plain config in, names out.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, bail};

use crate::config::{Name, RepoConfig};
use crate::locate::Space;

/// `repos` with dependencies first. Deps outside `repos` are ignored. Among ready repos the
/// smallest name goes first, so the result is stable. A cycle is an error.
pub fn order(cfg: &BTreeMap<Name, RepoConfig>, repos: &[Name]) -> Result<Vec<Name>> {
    let set: BTreeSet<&Name> = repos.iter().collect();
    let deps_in_set = |r: &Name| -> BTreeSet<&Name> {
        cfg.get(r)
            .map(|c| c.deps.iter().filter(|d| set.contains(d)).collect())
            .unwrap_or_default()
    };
    let mut waiting: BTreeMap<&Name, BTreeSet<&Name>> =
        set.iter().map(|&r| (r, deps_in_set(r))).collect();
    let mut out = Vec::with_capacity(set.len());
    while !waiting.is_empty() {
        let Some(next) = waiting
            .iter()
            .find(|(_, deps)| deps.is_empty())
            .map(|(&r, _)| r)
        else {
            // Only the stuck repos, with deps cut to the set, so the cycle reported is inside it.
            let sub: BTreeMap<Name, RepoConfig> = waiting
                .keys()
                .filter_map(|&r| {
                    cfg.get(r).map(|c| {
                        let mut c = c.clone();
                        c.deps.retain(|d| waiting.contains_key(d));
                        (r.clone(), c)
                    })
                })
                .collect();
            let path = find_cycle(&sub).unwrap_or_default();
            bail!(cycle_message(&path));
        };
        waiting.remove(next);
        for deps in waiting.values_mut() {
            deps.remove(next);
        }
        out.push(next.clone());
    }
    Ok(out)
}

/// [`order`] over a space's repos.
pub fn topo(space: &Space, repos: &[Name]) -> Result<Vec<Name>> {
    order(&space.cfg.repos, repos)
}

/// `repos` in their order, then every transitive dep not yet listed: breadth first, name order
/// within a level, no duplicates. Unknown names are skipped.
pub fn with_deps(cfg: &BTreeMap<Name, RepoConfig>, repos: &[Name]) -> Vec<Name> {
    let mut out: Vec<Name> = Vec::new();
    let mut seen: BTreeSet<Name> = BTreeSet::new();
    for r in repos {
        if cfg.contains_key(r) && seen.insert(r.clone()) {
            out.push(r.clone());
        }
    }
    let mut level: Vec<Name> = out.clone();
    while !level.is_empty() {
        let next: BTreeSet<Name> = level
            .iter()
            .filter_map(|r| cfg.get(r))
            .flat_map(|c| c.deps.iter())
            .filter(|d| cfg.contains_key(*d) && !seen.contains(*d))
            .cloned()
            .collect();
        seen.extend(next.iter().cloned());
        out.extend(next.iter().cloned());
        level = next.into_iter().collect();
    }
    out
}

/// The first cycle found, searching from names in order, as a closed path `[a, b, a]`.
/// A self-dep is `[a, a]`. Deps on unknown repos are ignored.
pub fn find_cycle(cfg: &BTreeMap<Name, RepoConfig>) -> Option<Vec<Name>> {
    let mut done: BTreeSet<&Name> = BTreeSet::new();
    for start in cfg.keys() {
        let mut stack: Vec<&Name> = Vec::new();
        if let Some(p) = dfs(cfg, start, &mut stack, &mut done) {
            return Some(p);
        }
    }
    None
}

fn dfs<'a>(
    cfg: &'a BTreeMap<Name, RepoConfig>,
    r: &'a Name,
    stack: &mut Vec<&'a Name>,
    done: &mut BTreeSet<&'a Name>,
) -> Option<Vec<Name>> {
    if let Some(i) = stack.iter().position(|s| *s == r) {
        let mut path: Vec<Name> = stack[i..].iter().map(|n| (*n).clone()).collect();
        path.push(r.clone());
        return Some(path);
    }
    if done.contains(r) {
        return None;
    }
    let (r, c) = cfg.get_key_value(r)?;
    stack.push(r);
    for d in &c.deps {
        if let Some(p) = dfs(cfg, d, stack, done) {
            return Some(p);
        }
    }
    stack.pop();
    done.insert(r);
    None
}

/// `dependency cycle: a → b → a; fix deps in space.toml`
pub fn cycle_message(path: &[Name]) -> String {
    let names: Vec<&str> = path.iter().map(|n| &**n).collect();
    format!(
        "dependency cycle: {}; fix deps in space.toml",
        names.join(" → ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> Name {
        s.parse().unwrap()
    }

    fn names(v: &[&str]) -> Vec<Name> {
        v.iter().map(|&s| n(s)).collect()
    }

    fn cfg(edges: &[(&str, &[&str])]) -> BTreeMap<Name, RepoConfig> {
        edges
            .iter()
            .map(|(r, deps)| {
                (
                    n(r),
                    RepoConfig {
                        url: format!("file:///{r}"),
                        default: "main".into(),
                        deps: names(deps),
                        partial: false,
                        submodules: true,
                    },
                )
            })
            .collect()
    }

    #[test]
    fn order_chain() {
        let c = cfg(&[("app", &["libs"]), ("libs", &[])]);
        assert_eq!(
            order(&c, &names(&["app", "libs"])).unwrap(),
            names(&["libs", "app"])
        );
    }

    #[test]
    fn order_diamond() {
        let c = cfg(&[
            ("app", &["left", "right"]),
            ("left", &["core"]),
            ("right", &["core"]),
            ("core", &[]),
        ]);
        assert_eq!(
            order(&c, &names(&["app", "right", "left", "core"])).unwrap(),
            names(&["core", "left", "right", "app"])
        );
    }

    #[test]
    fn order_stable_by_name() {
        let c = cfg(&[("c", &[]), ("b", &[]), ("a", &[]), ("z", &["c"])]);
        assert_eq!(
            order(&c, &names(&["z", "c", "b", "a"])).unwrap(),
            names(&["a", "b", "c", "z"])
        );
    }

    #[test]
    fn order_ignores_deps_outside_set() {
        let c = cfg(&[("app", &["libs"]), ("libs", &[]), ("web", &["app"])]);
        assert_eq!(
            order(&c, &names(&["web", "app"])).unwrap(),
            names(&["app", "web"])
        );
    }

    #[test]
    fn order_cycle_message_exact() {
        let c = cfg(&[("a", &["b"]), ("b", &["a"]), ("c", &[])]);
        let err = order(&c, &names(&["a", "b", "c"])).unwrap_err();
        assert_eq!(
            err.to_string(),
            "dependency cycle: a → b → a; fix deps in space.toml"
        );
    }

    #[test]
    fn with_deps_transitive_no_dups() {
        let c = cfg(&[
            ("app", &["web", "core"]),
            ("web", &["util", "core"]),
            ("core", &["util"]),
            ("util", &[]),
            ("other", &[]),
        ]);
        assert_eq!(
            with_deps(&c, &names(&["web", "app", "web", "nope"])),
            names(&["web", "app", "core", "util"])
        );
    }

    #[test]
    fn find_cycle_self_dep() {
        let c = cfg(&[("a", &[]), ("b", &["b"])]);
        assert_eq!(find_cycle(&c), Some(names(&["b", "b"])));
    }

    #[test]
    fn find_cycle_none() {
        let c = cfg(&[("app", &["libs", "ghost"]), ("libs", &[])]);
        assert_eq!(find_cycle(&c), None);
    }

    #[test]
    fn find_cycle_longer() {
        let c = cfg(&[("a", &["b"]), ("b", &["c"]), ("c", &["a"])]);
        assert_eq!(find_cycle(&c), Some(names(&["a", "b", "c", "a"])));
    }
}
