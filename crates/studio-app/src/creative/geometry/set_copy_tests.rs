//! Two projects share one animated set. Revising an older copy must leave the
//! first project's files, current version and history exactly as they were.
use super::*;
use std::collections::BTreeMap;

fn triangle() -> Vec<u8> {
    let points: Vec<u8> = [0f32, 0., 0., 1., 0., 0., 0., 1., 0.]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let mut scene = serde_json::to_vec(&json!({"asset":{"version":"2.0"},"scene":0,
        "buffers":[{"byteLength":points.len()}],
        "bufferViews":[{"buffer":0,"byteLength":points.len()}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3",
            "min":[0,0,0],"max":[1,1,0]}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],
        "scenes":[{"nodes":[0]}],
        "nodes":[{"mesh":0,"translation":[1,2,3]}]}))
    .unwrap();
    while !scene.len().is_multiple_of(4) {
        scene.push(b' ');
    }
    let mut glb = b"glTF\x02\0\0\0".to_vec();
    glb.extend(((28 + scene.len() + points.len()) as u32).to_le_bytes());
    glb.extend((scene.len() as u32).to_le_bytes());
    glb.extend(b"JSON");
    glb.extend(scene);
    glb.extend((points.len() as u32).to_le_bytes());
    glb.extend(b"BIN\0");
    glb.extend(points);
    glb
}

fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(dir)
        .unwrap()
        .map(|f| f.unwrap())
        .filter(|f| f.path().extension().is_some_and(|e| e == "json" || e == "glb"))
        .map(|f| (f.file_name().into_string().unwrap(), fs::read(f.path()).unwrap()))
        .collect()
}

#[test]
fn revising_an_older_copy_leaves_the_first_project_alone() {
    let temp = tempfile::tempdir().unwrap();
    let storage = temp.path();
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let library = safe_dir(&safe_dir(storage, "models").unwrap(), "studio-sets").unwrap();
    // The same entry point the editor uses, with its real worker.
    let ask = |action: &str, args: Value| route(&checkout, storage, action, &args, 1);
    let shift = |set: &Value, x: f32| {
        ask("edit_glb_set", json!({"document":set["document"],"generation":set["generation"],
            "changes":[{"kind":"transform","node":0,"path":"translation","value":[x,0,0]}]}))
        .unwrap()
    };
    let made = import(&checkout, &library, triangle()).unwrap();
    let older = shift(&made, 2.);
    let newest = shift(&older, 3.);
    let folder = library.join(newest["document"].as_str().unwrap());
    let before = files(&folder);
    assert_eq!(before.len(), 4);

    let copy = ask("fork_glb_set", json!({"document":newest["document"],
        "generation":newest["generation"],"revision":older["active"]}))
    .unwrap();
    assert_ne!(copy["document"], newest["document"]);
    let revised = shift(&copy, 9.);
    let undone = ask("restore_glb_set", json!({"document":copy["document"],
        "generation":revised["generation"],"revision":copy["active"]}))
    .unwrap();
    assert_eq!(undone["history"].as_array().unwrap().len(), 2);
    assert_eq!(files(&folder), before);

    // The copy really started from the older version, not the newest one.
    let place = |set: &Value, revision: &Value| {
        let dir = library.join(set["document"].as_str().unwrap());
        fs::read(dir.join(format!("{}.glb", revision.as_str().unwrap()))).unwrap()
    };
    let has = |data: &[u8], text: &str| data.windows(text.len()).any(|w| w == text.as_bytes());
    let start = place(&copy, &copy["active"]);
    assert!(has(&start, "\"translation\":[2") && !has(&start, "\"translation\":[3"));
    assert!(has(&place(&copy, &revised["active"]), "\"translation\":[9"));

    // The first project is not out of date: its next change is still accepted.
    let again = ask("inspect_glb_set", json!({"document":newest["document"]})).unwrap();
    assert_eq!((&again["active"], &again["generation"], &again["history"]),
        (&newest["active"], &newest["generation"], &newest["history"]));
    assert_eq!(shift(&newest, 4.)["history"].as_array().unwrap().len(), 4);
}
