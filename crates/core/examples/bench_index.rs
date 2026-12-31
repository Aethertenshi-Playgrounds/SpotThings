use std::path::PathBuf;
use std::time::Instant;

use spotthings_core::{IndexConfig, IndexRoot, SearchEngine, build_index, discover_roots};

fn main() {
    let mut args = std::env::args().skip(1);
    let root_arg = args.next();
    let query_arg = args.next();

    let roots = match root_arg {
        Some(path) => vec![IndexRoot {
            path: PathBuf::from(&path),
            label: path,
            fs_type: "cli".to_owned(),
        }],
        None => discover_roots(),
    };

    println!("Indexing {} root(s):", roots.len());
    for root in &roots {
        println!("  - {} ({})", root.path.display(), root.fs_type);
    }

    let start = Instant::now();
    let arena = build_index(&roots, &IndexConfig::default());
    let elapsed = start.elapsed();
    let mb = arena.estimated_bytes() as f64 / (1024.0 * 1024.0);

    println!(
        "Indexed {} entries in {:.2} ms (arena ~{:.2} MB)",
        arena.len(),
        elapsed.as_secs_f64() * 1000.0,
        mb
    );

    if let Some(query) = query_arg {
        let mut engine = SearchEngine::new();
        let search_start = Instant::now();
        let results = engine.search(&arena, &query, 10);
        let search_elapsed = search_start.elapsed();

        println!(
            "\nQuery {:?} returned {} match(es) in {:.3} ms ({} us):",
            query,
            results.len(),
            search_elapsed.as_secs_f64() * 1000.0,
            search_elapsed.as_micros()
        );
        for res in results {
            let kind = if res.is_dir { "DIR " } else { "FILE" };
            println!("  [{} {:>5}] {}", kind, res.score, res.path.display());
        }
    }
}
