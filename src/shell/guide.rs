//! `guide [TOPIC]`: prints the embedded guides, the same text as docs/guide/*.md (SPEC §12).
//! Needs no instance.

use anyhow::Result;

use crate::builtin;
use crate::cli::GuideArgs;
use crate::error;
use crate::locate::App;

/// Topics in reading order (SPEC §19).
const TOPICS: &[&str] = &[
    "concepts",
    "worktrees",
    "memory",
    "blueprints",
    "agents",
    "views",
];

fn text(topic: &str) -> Option<&'static str> {
    builtin::get(&format!("guides/{topic}.md"))
}

/// The guide's first `# ` heading.
fn title(text: &str) -> &str {
    text.lines()
        .find_map(|l| l.strip_prefix("# "))
        .unwrap_or("")
        .trim()
}

/// Topic names padded to one column, each followed by its title.
fn listing() -> String {
    let width = TOPICS.iter().map(|t| t.len()).max().unwrap_or(0);
    TOPICS
        .iter()
        .map(|t| format!("{t:width$}  {}\n", title(text(t).unwrap_or(""))))
        .collect()
}

pub fn run(app: &App, a: &GuideArgs) -> Result<()> {
    let Some(topic) = &a.topic else {
        print!("{}", listing());
        app.out.next("projectash guide concepts");
        return Ok(());
    };
    match text(topic) {
        Some(t) => {
            print!("{t}");
            Ok(())
        }
        None => Err(error::usage(format!(
            "unknown guide '{topic}' (topics: {}) → projectash guide",
            TOPICS.join(", ")
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_topic_is_embedded_with_a_title() {
        for t in TOPICS {
            assert!(text(t).is_some_and(|s| !title(s).is_empty()), "{t}");
        }
    }

    #[test]
    fn listing_aligns_titles() {
        let l = listing();
        assert!(l.starts_with("concepts    Concepts\n"), "{l}");
        assert_eq!(l.lines().count(), TOPICS.len());
    }
}
