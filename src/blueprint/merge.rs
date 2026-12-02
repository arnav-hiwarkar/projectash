//! Pure blueprint helpers: merging a space blueprint's TOML into space.toml, and the `blueprint ls` rows (SPEC §9.3).

use serde::Serialize;
use toml_edit::{DocumentMut, Item, Table, TableLike};

use crate::out;

/// Merge `overlay` into `base` key by key. Tables (standard or inline) merge recursively; any other overlay value
/// replaces the base's. Base comments and key order are kept; new keys and tables are appended.
pub fn merge_toml(base: &mut DocumentMut, overlay: &DocumentMut) {
    let mut next = max_position(base.as_table()) + 1;
    merge_table(base.as_table_mut(), false, overlay.as_table(), &mut next);
}

fn merge_table(base: &mut dyn TableLike, inline: bool, overlay: &dyn TableLike, next: &mut isize) {
    for (key, o) in overlay.iter() {
        match base.get_mut(key) {
            Some(b) if b.is_table_like() && o.is_table_like() => {
                let child_inline = b.is_inline_table();
                if let (Some(bt), Some(ot)) = (b.as_table_like_mut(), o.as_table_like()) {
                    merge_table(bt, child_inline, ot, next);
                }
                if let Some(t) = b.as_inline_table_mut() {
                    t.fmt();
                }
            }
            Some(b) => {
                let mut new = fit(o.clone(), inline, next);
                if let (Some(old), Some(v)) = (b.as_value(), new.as_value_mut()) {
                    *v.decor_mut() = old.decor().clone();
                }
                *b = new;
            }
            None => {
                let new = fit(o.clone(), inline, next);
                if !new.is_none() {
                    base.insert(key, new);
                }
            }
        }
    }
}

/// Shape an overlay item for its new home: only values go inside inline tables, an inline table going into a standard
/// table becomes a standard table, and standard tables get fresh positions after every base table so they render at
/// the end, in overlay order, each after a blank line.
fn fit(item: Item, inline: bool, next: &mut isize) -> Item {
    if inline {
        return item.into_value().map(Item::Value).unwrap_or(Item::None);
    }
    let mut item = match item {
        Item::Value(toml_edit::Value::InlineTable(t)) => Item::Table(t.into_table()),
        other => other,
    };
    renumber(&mut item, next);
    item
}

fn renumber(item: &mut Item, next: &mut isize) {
    fn table(t: &mut Table, next: &mut isize) {
        t.set_position(*next);
        *next += 1;
        if t.decor()
            .prefix()
            .and_then(|p| p.as_str())
            .is_none_or(str::is_empty)
        {
            t.decor_mut().set_prefix("\n");
        }
        for (_, child) in t.iter_mut() {
            renumber(child, next);
        }
    }
    match item {
        Item::Table(t) => table(t, next),
        Item::ArrayOfTables(a) => a.iter_mut().for_each(|t| table(t, next)),
        _ => {}
    }
}

fn max_position(t: &Table) -> isize {
    let own = t.position().unwrap_or(0);
    t.iter()
        .map(|(_, item)| match item {
            Item::Table(c) => max_position(c),
            Item::ArrayOfTables(a) => a.iter().map(max_position).max().unwrap_or(0),
            _ => 0,
        })
        .fold(own, isize::max)
}

/// Where a blueprint was found, in lookup order: space → global → builtin (a path is only ever named explicitly).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Space,
    Global,
    Builtin,
    Path,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Origin::Space => "space",
            Origin::Global => "global",
            Origin::Builtin => "builtin",
            Origin::Path => "path",
        }
    }
}

/// One blueprint as `blueprint ls` shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Listed {
    pub name: String,
    pub kind: String,
    pub origin: Origin,
    pub description: String,
}

/// Sort by name then origin; an item is shadowed when an earlier-origin item has the same name.
pub fn mark_shadowed(mut items: Vec<Listed>) -> Vec<(Listed, bool)> {
    items.sort_by(|a, b| a.name.cmp(&b.name).then(a.origin.cmp(&b.origin)));
    let mut prev: Option<String> = None;
    items
        .into_iter()
        .map(|it| {
            let shadowed = prev.as_deref() == Some(it.name.as_str());
            prev = Some(it.name.clone());
            (it, shadowed)
        })
        .collect()
}

/// `name  kind  origin  description`, with ` (shadowed)` appended to shadowed rows.
pub fn render_ls(rows: &[(Listed, bool)]) -> Vec<String> {
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|(it, shadowed)| {
            let mut desc = it.description.clone();
            if *shadowed {
                if !desc.is_empty() {
                    desc.push(' ');
                }
                desc.push_str("(shadowed)");
            }
            vec![
                it.name.clone(),
                it.kind.clone(),
                it.origin.as_str().to_string(),
                desc,
            ]
        })
        .collect();
    out::table(&cells)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merged(base: &str, overlay: &str) -> String {
        let mut b: DocumentMut = base.parse().unwrap();
        let o: DocumentMut = overlay.parse().unwrap();
        merge_toml(&mut b, &o);
        let text = b.to_string();
        text.parse::<DocumentMut>().expect("merged TOML must parse");
        text
    }

    #[test]
    fn merge_adds_repos_tables() {
        let out = merged(
            "# my space\nbranch_prefix = \"ash/\"\n\n[hooks]\npost_new = \"x\"\n",
            "[repos.craft-libs]\nurl = \"git@github.com:o/craft-libs.git\"\n\n[repos.app]\nurl = \"git@github.com:o/app.git\"\ndeps = [\"craft-libs\"]\n",
        );
        insta::assert_snapshot!(out, @r#"
        # my space
        branch_prefix = "ash/"

        [hooks]
        post_new = "x"

        [repos.craft-libs]
        url = "git@github.com:o/craft-libs.git"

        [repos.app]
        url = "git@github.com:o/app.git"
        deps = ["craft-libs"]
        "#);
    }

    #[test]
    fn merge_overrides_scalar_keeps_comment() {
        let out = merged(
            "# top comment\n# about the prefix\nbranch_prefix = \"ash/\" # trailing\nowner = \"o\"\n",
            "owner = \"x\"\nbranch_prefix = \"team/\"\nnew_key = 1\n",
        );
        insta::assert_snapshot!(out, @r#"
        # top comment
        # about the prefix
        branch_prefix = "team/" # trailing
        owner = "x"
        new_key = 1
        "#);
    }

    #[test]
    fn merge_nested_hooks_table() {
        let out = merged(
            "[hooks]\n# runs after new\npost_new = \"a\"\npre_done = \"b\"\n\n[repos.lib]\nurl = \"u\"\n",
            "[hooks]\npre_done = \"c\"\npost_sync = \"d\"\n\n[repos.lib]\nbranch = \"dev\"\n",
        );
        insta::assert_snapshot!(out, @r#"
        [hooks]
        # runs after new
        post_new = "a"
        pre_done = "c"
        post_sync = "d"

        [repos.lib]
        url = "u"
        branch = "dev"
        "#);
    }

    #[test]
    fn merge_inline_table_into_table() {
        let out = merged(
            "[repos.lib]\nurl = \"u\"\nbranch = \"main\"\n\n[x]\ninline = { a = 1 }\n",
            "repos = { lib = { branch = \"dev\" }, app = { url = \"v\" } }\n\n[x.inline]\nb = 2\n\n[x.inline.c]\nd = 3\n",
        );
        insta::assert_snapshot!(out, @r#"
        [repos.lib]
        url = "u"
        branch = "dev"

        [x]
        inline = { a = 1, b = 2, c = { d = 3 } }

        [repos.app]
        url = "v"
        "#);
        let doc: DocumentMut = out.parse().unwrap();
        assert_eq!(doc["repos"]["app"]["url"].as_str(), Some("v"));
        assert_eq!(doc["x"]["inline"]["c"]["d"].as_integer(), Some(3));
    }

    fn item(name: &str, origin: Origin, description: &str) -> Listed {
        Listed {
            name: name.into(),
            kind: "project".into(),
            origin,
            description: description.into(),
        }
    }

    #[test]
    fn shadowing_marks_later_origins() {
        let rows = mark_shadowed(vec![
            item("feature", Origin::Builtin, "b"),
            item("basic", Origin::Builtin, "b"),
            item("feature", Origin::Space, "s"),
            item("feature", Origin::Global, "g"),
        ]);
        let got: Vec<(&str, Origin, bool)> = rows
            .iter()
            .map(|(l, s)| (l.name.as_str(), l.origin, *s))
            .collect();
        assert_eq!(
            got,
            vec![
                ("basic", Origin::Builtin, false),
                ("feature", Origin::Space, false),
                ("feature", Origin::Global, true),
                ("feature", Origin::Builtin, true),
            ]
        );
    }

    #[test]
    fn render_ls_rows() {
        let mut basic = item("basic", Origin::Builtin, "Minimal repo");
        basic.kind = "repo".into();
        let rows = mark_shadowed(vec![
            basic,
            item("feature", Origin::Global, "Team feature"),
            item("feature", Origin::Builtin, "Cross-repo feature"),
            item("bare", Origin::Space, ""),
            item("bare", Origin::Builtin, ""),
        ]);
        insta::assert_snapshot!(render_ls(&rows).join("\n"), @r#"
        bare     project  space
        bare     project  builtin  (shadowed)
        basic    repo     builtin  Minimal repo
        feature  project  global   Team feature
        feature  project  builtin  Cross-repo feature (shadowed)
        "#);
    }
}
