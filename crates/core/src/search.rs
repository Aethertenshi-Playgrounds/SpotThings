use std::path::PathBuf;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::apps::AppEntry;
use crate::arena::PathArena;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResult {
    pub node_id: u32,
    pub score: u32,
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchItemKind {
    App {
        exec: String,
        comment: String,
        terminal: bool,
        is_terminal_app: bool,
    },
    File {
        node_id: u32,
        path: PathBuf,
        is_dir: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnifiedResult {
    pub score: u32,
    pub name: String,
    pub subtitle: String,
    pub kind: SearchItemKind,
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

    /// Search both installed applications and indexed files, prioritizing app matches.
    pub fn search_all(
        &mut self,
        apps: &[AppEntry],
        arena: &PathArena,
        query: &str,
        limit: usize,
    ) -> Vec<UnifiedResult> {
        let trimmed = query.trim();
        if trimmed.is_empty() || limit == 0 {
            return Vec::new();
        }

        let pattern = Pattern::parse(trimmed, CaseMatching::Smart, Normalization::Smart);
        let mut combined: Vec<UnifiedResult> = Vec::new();

        // Score installed apps with a Spotlight priority boost so apps surface above files.
        for app in apps {
            let mut best_score = None;

            let name_haystack = Utf32Str::new(&app.name, &mut self.utf32_buf);
            if let Some(s) = pattern.score(name_haystack, &mut self.matcher) {
                best_score = Some(s.saturating_add(400));
            }

            if best_score.is_none() && !app.generic_name.is_empty() {
                let gen_haystack = Utf32Str::new(&app.generic_name, &mut self.utf32_buf);
                if let Some(s) = pattern.score(gen_haystack, &mut self.matcher) {
                    best_score = Some(s.saturating_add(150));
                }
            }

            if best_score.is_none() {
                for kw in &app.keywords {
                    let kw_haystack = Utf32Str::new(kw, &mut self.utf32_buf);
                    if let Some(s) = pattern.score(kw_haystack, &mut self.matcher) {
                        best_score = Some(s.saturating_add(150));
                        break;
                    }
                }
            }

            if let Some(score) = best_score {
                let subtitle = if !app.comment.is_empty() {
                    app.comment.clone()
                } else if !app.generic_name.is_empty() {
                    app.generic_name.clone()
                } else {
                    "Application".to_owned()
                };
                combined.push(UnifiedResult {
                    score,
                    name: app.name.clone(),
                    subtitle,
                    kind: SearchItemKind::App {
                        exec: app.exec.clone(),
                        comment: app.comment.clone(),
                        terminal: app.terminal,
                        is_terminal_app: app.is_terminal_app(),
                    },
                });
            }
        }

        // Collect top file matches separately to avoid constructing PathBufs for all matches.
        if !arena.is_empty() {
            let mut file_matches: Vec<(u32, u32, bool)> = Vec::new();
            for id in 0..arena.len() as u32 {
                let name = arena.name(id);
                let haystack = Utf32Str::new(name, &mut self.utf32_buf);
                if let Some(score) = pattern.score(haystack, &mut self.matcher) {
                    file_matches.push((score, id, arena.is_dir(id)));
                }
            }

            let file_sort = |a: &(u32, u32, bool), b: &(u32, u32, bool)| {
                b.0.cmp(&a.0)
                    .then_with(|| a.2.cmp(&b.2))
                    .then_with(|| a.1.cmp(&b.1))
            };

            if file_matches.len() > limit {
                file_matches.select_nth_unstable_by(limit, file_sort);
                file_matches.truncate(limit);
            }
            file_matches.sort_unstable_by(file_sort);

            for (score, node_id, is_dir) in file_matches {
                let path = arena.full_path(node_id);
                let subtitle = path
                    .parent()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned());
                combined.push(UnifiedResult {
                    score,
                    name: arena.name(node_id).to_owned(),
                    subtitle,
                    kind: SearchItemKind::File {
                        node_id,
                        path,
                        is_dir,
                    },
                });
            }
        }

        combined.sort_unstable_by(|a, b| {
            b.score.cmp(&a.score).then_with(|| {
                let rank = |k: &SearchItemKind| match k {
                    SearchItemKind::App { .. } => 0,
                    SearchItemKind::File { is_dir: false, .. } => 1,
                    SearchItemKind::File { is_dir: true, .. } => 2,
                };
                rank(&a.kind).cmp(&rank(&b.kind))
            })
        });
        combined.truncate(limit);
        combined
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

    #[test]
    fn search_all_ranks_terminal_app_above_file() {
        let apps = vec![AppEntry {
            name: "Terminal".into(),
            generic_name: "Terminal Emulator".into(),
            comment: "Use the command line".into(),
            exec: "velocitty".into(),
            keywords: vec!["shell".into()],
            categories: vec!["TerminalEmulator".into()],
            terminal: false,
            desktop_id: "org.x.velocitty.desktop".into(),
        }];

        let mut arena = PathArena::new();
        let vol = arena
            .add_volume(PathBuf::from("/home/user"), "Home".into(), "home".into())
            .unwrap();
        arena
            .push_node(NO_PARENT, "terminal.txt", false, vol)
            .unwrap();

        let mut engine = SearchEngine::new();
        let results = engine.search_all(&apps, &arena, "terminal", 10);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].name, "Terminal");
        assert!(matches!(results[0].kind, SearchItemKind::App { .. }));
        assert_eq!(results[1].name, "terminal.txt");
    }
}
