//! The `gc` report: its model, the disk-size walk, the renderer and the next rule (SPEC §15.2, M7 §3).
//! Pure apart from `dir_size`/`big_children`, which only read file metadata.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::out;

/// Everything `gc` found. Empty sections are omitted from the view.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct GcReport {
    /// Projects whose work is merged (→ `projectash done`).
    pub merged: Vec<String>,
    /// Stale projects that are not merged.
    pub stale: Vec<String>,
    /// Local branches and review refs `gc --apply` deletes.
    pub branches: Vec<BranchItem>,
    /// Disk use per workspace and per mirror.
    pub disk: Vec<DiskItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BranchItem {
    pub mirror: String,
    pub branch: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiskItem {
    pub path: String,
    pub bytes: u64,
    /// Direct children of a repo worktree at or above the size threshold, e.g. `target/`.
    pub big: Vec<(String, u64)>,
}

/// `512 B`, `1.2 KB`, `340 MB`, `1.4 GB`: 1024-based, one decimal under 10.
pub fn human(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if v < 9.95 {
        format!("{v:.1} {}", UNITS[i])
    } else {
        format!("{v:.0} {}", UNITS[i])
    }
}

/// Total size of the files under `path`. Never follows symlinks (a link counts as its own size);
/// unreadable entries are skipped.
pub fn dir_size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    entries
        .filter_map(|e| e.ok())
        .map(|e| dir_size(&e.path()))
        .sum()
}

/// Direct children of `path` whose `dir_size` is at least `min`, largest first (ties by path).
pub fn big_children(path: &Path, min: u64) -> Vec<(PathBuf, u64)> {
    let Ok(entries) = fs::read_dir(path) else {
        return Vec::new();
    };
    let mut big: Vec<(PathBuf, u64)> = entries
        .filter_map(|e| e.ok())
        .map(|e| {
            let p = e.path();
            let n = dir_size(&p);
            (p, n)
        })
        .filter(|(_, n)| *n >= min)
        .collect();
    big.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    big
}

/// A local branch is safe to delete when it is an ancestor of the default branch or has no
/// commits outside origin (the `is_safe_to_remove` evidence rule).
pub fn branch_safe(ancestor_of_default: bool, outside_origin: u32) -> bool {
    ancestor_of_default || outside_origin == 0
}

/// The text view: `merged`, `stale`, `branches`, `disk`, each omitted when empty.
/// Disk entries are largest first with their big children indented beneath.
pub fn render(r: &GcReport) -> Vec<String> {
    let mut lines = Vec::new();
    for (title, items) in [("merged", &r.merged), ("stale", &r.stale)] {
        if !items.is_empty() {
            lines.push(title.to_string());
            lines.extend(items.iter().map(|p| format!("  {p}")));
        }
    }
    if !r.branches.is_empty() {
        lines.push("branches".to_string());
        let rows: Vec<Vec<String>> = r
            .branches
            .iter()
            .map(|b| vec![b.mirror.clone(), b.branch.clone(), b.reason.clone()])
            .collect();
        lines.extend(out::table(&rows).into_iter().map(|l| format!("  {l}")));
    }
    if !r.disk.is_empty() {
        lines.push("disk".to_string());
        let mut disk: Vec<&DiskItem> = r.disk.iter().collect();
        disk.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
        for d in disk {
            lines.push(format!("  {:>7}  {}", human(d.bytes), d.path));
            let mut big: Vec<&(String, u64)> = d.big.iter().collect();
            big.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            for (name, n) in big {
                lines.push(format!("    {:>7}  {name}", human(*n)));
            }
        }
    }
    lines
}

/// The `→ next` command: the first merged project → `projectash done <p>`, else
/// `projectash gc --apply` when there are branches to delete, else none.
pub fn next(r: &GcReport) -> Option<String> {
    if let Some(p) = r.merged.first() {
        Some(format!("projectash done {p}"))
    } else if !r.branches.is_empty() {
        Some("projectash gc --apply".to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch(m: &str, b: &str) -> BranchItem {
        BranchItem {
            mirror: m.into(),
            branch: b.into(),
            reason: "merged".into(),
        }
    }

    #[test]
    fn human_table() {
        let cases = [
            (0, "0 B"),
            (512, "512 B"),
            (1023, "1023 B"),
            (1024, "1.0 KB"),
            (1229, "1.2 KB"),
            (10 * 1024, "10 KB"),
            (340 * 1024 * 1024, "340 MB"),
            (1503238553, "1.4 GB"),
            (2 * 1024u64.pow(4), "2.0 TB"),
        ];
        for (n, want) in cases {
            assert_eq!(human(n), want, "{n}");
        }
    }

    #[test]
    fn dir_size_counts_files_not_symlink_targets() {
        let t = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("huge"), vec![0u8; 10_000]).unwrap();
        fs::create_dir(t.path().join("sub")).unwrap();
        fs::write(t.path().join("a"), vec![0u8; 100]).unwrap();
        fs::write(t.path().join("sub/b"), vec![0u8; 50]).unwrap();
        let link = t.path().join("link");
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        let link_len = fs::symlink_metadata(&link).unwrap().len();
        assert_eq!(dir_size(t.path()), 150 + link_len);
        assert_eq!(dir_size(&t.path().join("missing")), 0);
    }

    #[test]
    fn big_children_sorted() {
        let t = tempfile::tempdir().unwrap();
        for (name, n) in [("small", 10), ("mid", 500), ("large", 900)] {
            fs::create_dir(t.path().join(name)).unwrap();
            fs::write(t.path().join(name).join("f"), vec![0u8; n]).unwrap();
        }
        fs::write(t.path().join("file"), vec![0u8; 700]).unwrap();
        let got: Vec<(String, u64)> = big_children(t.path(), 100)
            .into_iter()
            .map(|(p, n)| (p.file_name().unwrap().to_string_lossy().into_owned(), n))
            .collect();
        assert_eq!(
            got,
            vec![
                ("large".into(), 900),
                ("file".into(), 700),
                ("mid".into(), 500)
            ]
        );
    }

    #[test]
    fn branch_safe_table() {
        assert!(branch_safe(true, 0));
        assert!(branch_safe(true, 3));
        assert!(branch_safe(false, 0));
        assert!(!branch_safe(false, 1));
    }

    #[test]
    fn render_omits_empty() {
        assert!(render(&GcReport::default()).is_empty());
        let r = GcReport {
            stale: vec!["old".into()],
            ..Default::default()
        };
        assert_eq!(render(&r), vec!["stale", "  old"]);
    }

    #[test]
    fn render_disk_order() {
        let r = GcReport {
            branches: vec![branch("web", "ash/login")],
            disk: vec![
                DiskItem {
                    path: "repos/web.git".into(),
                    bytes: 2048,
                    big: vec![],
                },
                DiskItem {
                    path: "work/login".into(),
                    bytes: 400 * 1024 * 1024,
                    big: vec![
                        ("web/node_modules".into(), 120 * 1024 * 1024),
                        ("api/target".into(), 250 * 1024 * 1024),
                    ],
                },
            ],
            ..Default::default()
        };
        insta::assert_snapshot!(render(&r).join("\n"));
    }

    #[test]
    fn next_rules() {
        let mut r = GcReport::default();
        assert_eq!(next(&r), None);
        r.branches.push(branch("web", "ash/x"));
        assert_eq!(next(&r).as_deref(), Some("projectash gc --apply"));
        r.merged = vec!["login".into(), "billing".into()];
        assert_eq!(next(&r).as_deref(), Some("projectash done login"));
    }

    #[test]
    fn json_shape() {
        let r = GcReport {
            merged: vec!["login".into()],
            stale: vec!["old".into()],
            branches: vec![branch("web", "ash/login")],
            disk: vec![DiskItem {
                path: "work/login".into(),
                bytes: 4096,
                big: vec![("web/target".into(), 2048)],
            }],
        };
        insta::assert_snapshot!(serde_json::to_string_pretty(&r).unwrap());
    }
}
