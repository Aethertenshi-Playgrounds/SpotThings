use std::path::PathBuf;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::arena::PathArena;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResult {
    pub node_id: u32,
    pub score: u32,
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
}

pub struct SearchEngine {
    matcher: Matcher,
    utf32_buf: Vec<char>,
}

impl Default for SearchEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl SearchEngine {
    pub fn new() -> Self {
        Self {
            matcher: Matcher::new(Config::DEFAULT.match_paths()),
            utf32_buf: Vec::with_capacity(256),
        }
    }

    pub fn search(&mut self, arena: &PathArena, query: &str, limit: usize) -> Vec<SearchResult> {
        let trimmed = query.trim();
        if trimmed.is_empty() || limit == 0 || arena.is_empty() {
            return Vec::new();
        }

        let pattern = Pattern::parse(trimmed, CaseMatching::Smart, Normalization::Smart);
        let mut matches: Vec<(u32, u32, bool)> = Vec::new();

        for id in 0..arena.len() as u32 {
            let name = arena.name(id);
            let haystack = Utf32Str::new(name, &mut self.utf32_buf);
            if let Some(score) = pattern.score(haystack, &mut self.matcher) {
                matches.push((score, id, arena.is_dir(id)));
            }
        }

        let sort_key = |a: &(u32, u32, bool), b: &(u32, u32, bool)| {
            b.0.cmp(&a.0)
                .then_with(|| a.2.cmp(&b.2)) // prefer files over dirs on tie
                .then_with(|| a.1.cmp(&b.1))
        };

        if matches.len() > limit {
            matches.select_nth_unstable_by(limit, sort_key);
            matches.truncate(limit);
        }
        matches.sort_unstable_by(sort_key);

        matches
            .into_iter()
            .map(|(score, node_id, is_dir)| SearchResult {
                node_id,
                score,
                name: arena.name(node_id).to_owned(),
                path: arena.full_path(node_id),
                is_dir,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::NO_PARENT;

    #[test]
    fn ranks_exact_match_highest_and_respects_limit() {
        let mut arena = PathArena::new();
        let vol = arena
            .add_volume(PathBuf::from("/test"), "Test".into(), "test".into())
            .unwrap();
        arena.push_node(NO_PARENT, "main.rs", false, vol).unwrap();
        arena
            .push_node(NO_PARENT, "my_application_index.rs", false, vol)
            .unwrap();
        arena
            .push_node(NO_PARENT, "maintain.txt", false, vol)
            .unwrap();
        arena
            .push_node(NO_PARENT, "something_else.rs", false, vol)
            .unwrap();

        let mut engine = SearchEngine::new();
        let results = engine.search(&arena, "main", 2);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].name, "main.rs");
        assert_eq!(results[0].path, PathBuf::from("/test/main.rs"));
        assert!(results[0].score >= results[1].score);
    }

    #[test]
    fn empty_query_returns_empty() {
        let mut arena = PathArena::new();
        let vol = arena
            .add_volume(PathBuf::from("/test"), "Test".into(), "test".into())
            .unwrap();
        arena.push_node(NO_PARENT, "main.rs", false, vol).unwrap();

        let mut engine = SearchEngine::new();
        assert!(engine.search(&arena, "   ", 10).is_empty());
    }
}
