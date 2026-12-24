use sovereign_proto::vectors::export_vectors_to_dir;
use std::env;
use std::path::PathBuf;
use std::process;

fn default_vectors_dir() -> PathBuf {
    // CARGO_MANIFEST_DIR is `<repo>/crates/sovereign-proto` at compile time.
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("contracts")
        .join("vectors")
}

fn main() {
    let mut args = env::args().skip(1);
    let out_dir = match args.next().as_deref() {
        Some("--out") => match args.next() {
            Some(dir) => PathBuf::from(dir),
            None => {
                eprintln!("usage: export-vectors [--out <dir>]");
                process::exit(2);
            }
        },
        Some(other) => {
            eprintln!("unknown argument: {other}\nusage: export-vectors [--out <dir>]");
            process::exit(2);
        }
        None => default_vectors_dir(),
    };

    match export_vectors_to_dir(&out_dir) {
        Ok(paths) => {
            for path in paths {
                println!("{}", path.display());
            }
        }
        Err(err) => {
            eprintln!("failed to export contract vectors: {err}");
            process::exit(1);
        }
    }
}
