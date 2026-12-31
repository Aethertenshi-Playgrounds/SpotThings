use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use jwalk::WalkDir;

use crate::arena::{NO_PARENT, PathArena};
use crate::mounts::IndexRoot;

#[derive(Debug, Clone)]
pub struct IndexConfig {
    pub ignore_names: HashSet<String>,
}

impl Default for IndexConfig {
    fn default() -> Self {
        let defaults = [
            ".git",
            "node_modules",
            "target",
            ".cache",
            "$RECYCLE.BIN",
            "System Volume Information",
        ];
        Self {
            ignore_names: defaults.into_iter().map(str::to_owned).collect(),
        }
    }
}

/// Crawl all provided roots in parallel with `jwalk` and build a compact `PathArena`.
pub fn build_index(roots: &[IndexRoot], config: &IndexConfig) -> PathArena {
    let mut arena = PathArena::new();
    let ignore = Arc::new(config.ignore_names.clone());

    for root in roots {
        if !root.path.exists() {
            continue;
        }
        let Some(volume_id) =
            arena.add_volume(root.path.clone(), root.label.clone(), root.fs_type.clone())
        else {
            break;
        };

        let mut dir_ids: HashMap<PathBuf, u32> = HashMap::new();
        dir_ids.insert(root.path.clone(), NO_PARENT);

        let ignore_filter = Arc::clone(&ignore);
        let walker = WalkDir::new(&root.path)
            .parallelism(jwalk::Parallelism::RayonNewPool(2))
            .skip_hidden(false)
            .follow_links(false)
            .process_read_dir(move |_depth, _path, _state, children| {
                children.retain(|entry_result| {
                    let Ok(entry) = entry_result else {
                        return false;
                    };
                    if entry.file_type().is_dir() {
                        let name = entry.file_name().to_string_lossy();
                        if ignore_filter.contains(name.as_ref()) {
                            return false;
                        }
                    }
                    true
                });
            });

        for entry_result in walker {
            let Ok(entry) = entry_result else {
                continue;
            };
            if entry.depth() == 0 {
                continue;
            }

            let path = entry.path();
            let Some(parent_path) = path.parent() else {
                continue;
            };
            let parent_id = dir_ids.get(parent_path).copied().unwrap_or(NO_PARENT);
            let name = entry.file_name().to_string_lossy();
            let is_dir = entry.file_type().is_dir();

            let Some(node_id) = arena.push_node(parent_id, &name, is_dir, volume_id) else {
                break;
            };
            if is_dir {
                dir_ids.insert(path, node_id);
            }
        }
    }

    arena
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn indexes_files_and_skips_ignored_dirs() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("spotthings_indexer_test_{unique}"));
        fs::create_dir_all(base.join("src")).unwrap();
        fs::create_dir_all(base.join(".git/objects")).unwrap();
        fs::create_dir_all(base.join("node_modules/pkg")).unwrap();

        fs::write(base.join("README.md"), b"hello").unwrap();
        fs::write(base.join("src/main.rs"), b"fn main() {}").unwrap();
        fs::write(base.join(".git/objects/secret"), b"ignore").unwrap();
        fs::write(base.join("node_modules/pkg/index.js"), b"ignore").unwrap();

        let roots = vec![IndexRoot {
            path: base.clone(),
            label: "Temp".into(),
            fs_type: "test".into(),
        }];

        let arena = build_index(&roots, &IndexConfig::default());
        let names: HashSet<String> = (0..arena.len() as u32)
            .map(|id| arena.name(id).to_owned())
            .collect();

        let _ = fs::remove_dir_all(&base);

        assert!(names.contains("README.md"));
        assert!(names.contains("src"));
        assert!(names.contains("main.rs"));
        assert!(!names.contains(".git"));
        assert!(!names.contains("secret"));
        assert!(!names.contains("node_modules"));
        assert!(!names.contains("index.js"));
    }
}
