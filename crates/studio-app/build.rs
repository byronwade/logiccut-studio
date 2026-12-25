mod feature_snapshot;

fn main() {
    let source = "../../docs/Feature-tracker.md";
    let baseline = "../../docs/Feature-ranges.txt";
    // The working checklist stays out of the public repository. Without it the
    // build carries an empty feature list. With it, every rule still applies.
    let snapshot = if std::path::Path::new(source).exists() {
        for path in [source, baseline] {
            println!("cargo:rerun-if-changed={path}");
        }
        feature_snapshot::read(
            &std::fs::read_to_string(source).expect("Read production checklist"),
            &std::fs::read_to_string(baseline).expect("Read production checklist ranges"),
        )
        .expect("Update the production checklist before building")
    } else {
        println!("cargo:rerun-if-changed=../../docs");
        Vec::new()
    };
    println!("cargo:rerun-if-changed=feature_snapshot.rs");
    let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(
        output.join("feature-list.json"),
        serde_json::to_vec(&snapshot).unwrap(),
    )
    .unwrap();
    println!("cargo:rerun-if-changed=../../studio-ui");
    println!("cargo:rerun-if-changed=icons");
    tauri_build::build()
}
