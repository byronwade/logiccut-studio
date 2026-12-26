use super::*;

#[test]
fn inline_object_scan_is_binary_bounded_and_path_free() {
    let root = tempfile::tempdir().unwrap();
    let import = |args: Value| route(root.path(), "import_hull", &args, 0);
    for invalid in [
        json!({"url":"https://example.invalid/a.ply"}),
        json!({"data":"data:application/octet-stream;base64,AAAA"}),
        json!({"data":STANDARD.encode(b"ply\nformat ascii 1.0\nend_header\n")}),
        json!({"data":STANDARD.encode(b"ply\nformat binary_big_endian 1.0\nend_header\n")}),
        json!({"data":STANDARD.encode(sample_ply()),"file":"other.ply"}),
        json!({"data":""}),
    ] {
        assert!(import(invalid).is_err())
    }
    let mut too_large = json!({});
    too_large["data"] = Value::String("A".repeat(18 * 1024 * 1024 + 4));
    assert!(import(too_large).is_err());
    assert!(!root.path().join("models").exists());
    let accepted = import(json!({"data":STANDARD.encode(sample_ply())})).unwrap();
    assert_eq!(accepted["name"], "Object scan");
    assert_eq!(accepted["format"], "ply");
    assert_eq!(accepted["up"], "Z");
    assert_eq!(accepted["vertices"], 4);
    assert_eq!(accepted["triangles"], 2);
    assert_eq!(
        load(root.path(), id(&accepted["id"]).unwrap()).unwrap(),
        accepted
    );
    assert!(!root.path().join("scans").exists());
}

pub(super) fn sample_ply() -> Vec<u8> {
    let mut bytes=b"ply\nformat binary_little_endian 1.0\nelement vertex 4\nproperty float x\nproperty float y\nproperty float z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nelement face 2\nproperty list uchar uint vertex_indices\nend_header\n".to_vec();
    for (i, p) in [[0f32, 0., 0.], [2., 0., 0.], [2., 1., 0.], [0., 1., 0.]]
        .into_iter()
        .enumerate()
    {
        for f in p {
            bytes.extend(f.to_le_bytes());
        }
        bytes.extend([255, i as u8 * 30, 0]);
    }
    for ids in [[0u32, 1, 2], [0, 2, 3]] {
        bytes.push(3);
        for index in ids {
            bytes.extend(index.to_le_bytes());
        }
    }
    bytes
}

#[test]
fn model_roundtrip_and_safety() {
    let t = tempfile::tempdir().unwrap();
    let k = Uuid::new_v4();
    let scans = safe_dir(t.path(), "scans").unwrap();
    fs::write(scans.join(format!("{k}.ply")), sample_ply()).unwrap();
    let first = route(t.path(), "import_scan", &json!({"id":k}), 0).unwrap();
    assert_eq!(first["fullVertices"], 4);
    assert_eq!(first["fullTriangles"], 2);
    assert_eq!(first["simplified"], false);
    assert_eq!(first["dimensions"], json!([2.0, 1.0, 0.0]));
    for (key, n) in [
        ("positions", 48),
        ("colors", 48),
        ("indices", 24),
        ("normals", 48),
    ] {
        assert_eq!(
            STANDARD.decode(first[key].as_str().unwrap()).unwrap().len(),
            n
        );
    }
    let id = id(&first["id"]).unwrap();
    assert_eq!(
        route(t.path(), "model", &json!({"id":id}), 0).unwrap(),
        first
    );
    for action in ["pick_model", "import_model", "model", "import_scan"] {
        assert!(route(t.path(), action, &json!({"id":id,"path":"fake.ply"}), 0).is_err());
        assert!(route(t.path(), action, &json!({"id":"../x"}), 0).is_err());
    }
    let file = t.path().join("models").join(id.to_string()).join(BLOB);
    let mut data = fs::read(&file).unwrap();
    data[30] ^= 1;
    fs::write(file, data).unwrap();
    assert!(load(t.path(), id).is_err());
}

#[test]
fn triangle_color_space_and_up_axis() {
    let mut mesh = ply::parse(&sample_ply()).unwrap();
    mesh.finish(false).unwrap();
    assert_eq!(mesh.p[0], [-0.5, -0.25, 0.]);
    assert_eq!(mesh.n[0], [0., 0., 1.]);
    assert!((mesh.c[1][1] - srgb(30. / 255.)).abs() < 1.0e-6);
    let mut model=obj::parse(b"mtllib ignored.mtl\nv 0 0 0 255 0 0\nv 3 0 0\nv 3 1 0\nv 0 1 0\nvn 0 0 2\nf -4/8/1 -3/3/1 -2//1 -1//1\n").unwrap();
    let (dims, _) = model.finish(true).unwrap();
    assert_eq!(dims, [3., 0., 1.]);
    assert_eq!(model.t.len(), 2);
    assert_eq!(model.n[1], [0., -1., 0.]);
    assert_eq!(model.c[0], [1., 0., 0.]);
    assert!(obj::parse(b"v 0 0 0\nf 1 2 3").is_err());
    assert!(obj::parse(b"v 0 NaN 0").is_err());
    let mut cut = sample_ply();
    cut.pop();
    assert!(ply::parse(&cut).is_err());
}

fn gltf() -> (Value, Vec<u8>) {
    let mut bin = Vec::new();
    for point in [[0f32, 0., 0.], [1., 0., 0.], [0., 1., 0.]] {
        for value in point {
            bin.extend(value.to_le_bytes());
        }
        bin.extend([255, 128, 0, 255]);
    }
    bin.extend([0, 0, 1, 0, 2, 0, 0, 0]);
    let doc = json!({
        "asset":{"version":"2.0"},"buffers":[{"byteLength":56}],
        "scenes":[{"nodes":[0]}],"nodes":[{"children":[1],"translation":[1,2,3]},{"mesh":0,"scale":[-2,1,1]}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0,"COLOR_0":1},"indices":2,"material":0}]}],
        "materials":[{"pbrMetallicRoughness":{"baseColorFactor":[0.25,0.5,1,1]}}],
        "bufferViews":[{"buffer":0,"byteStride":16,"byteLength":48},{"buffer":0,"byteOffset":48,"byteLength":6}],
        "accessors":[
            {"bufferView":0,"count":3,"componentType":5126,"type":"VEC3"},
            {"bufferView":0,"count":3,"componentType":5121,"normalized":true,"type":"VEC4","byteOffset":12},
            {"bufferView":1,"count":3,"componentType":5123,"type":"SCALAR"}
        ]
    });
    (doc, bin)
}
pub(super) fn pack_glb(doc: &Value, bin: &[u8]) -> Vec<u8> {
    let mut text = serde_json::to_vec(doc).unwrap();
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    let mut raw = b"glTF\x02\0\0\0".to_vec();
    raw.extend(((28 + text.len() + bin.len()) as u32).to_le_bytes());
    raw.extend((text.len() as u32).to_le_bytes());
    raw.extend(b"JSON");
    raw.extend(text);
    raw.extend((bin.len() as u32).to_le_bytes());
    raw.extend(b"BIN\0");
    raw.extend(bin);
    raw
}
#[test]
fn glb_uses_embedded_mesh_and_mirrored_hierarchy() {
    let (doc, bin) = gltf();
    let mut model = glb::parse(&pack_glb(&doc, &bin)).unwrap();
    assert_eq!(model.t, vec![[0, 2, 1]]);
    assert_eq!(model.p[1], [-1., 2., 3.]);
    assert_eq!(model.c[1], [0.25, 64. / 255., 0.]);
    assert_eq!(model.finish(true).unwrap().0, [2., 0., 1.]);
    assert_eq!(model.n[1], [0., -1., 0.]);
}
#[test]
fn glb_refuses_uris_loops_and_broken_geometry() {
    let (doc, mut bin) = gltf();
    for (path, value) in [
        ("/buffers/0", json!({"uri":"no-file.bin","byteLength":56})),
        ("/nodes/1", json!({"children":[0]})),
        ("/accessors/0/count", json!(500_000_000)),
        ("/bufferViews/1/byteOffset", json!(u64::MAX)),
        ("/accessors/1/byteOffset", json!(24)),
    ] {
        let mut bad = doc.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(glb::parse(&pack_glb(&bad, &bin)).is_err());
    }
    bin[48] = 12;
    assert!(glb::parse(&pack_glb(&doc, &bin)).is_err());
}

#[test]
fn preview_uses_bounded_arrays() {
    let mut cloud = Mesh::default();
    for i in 0..MAX_VIEW_POINTS + 1 {
        cloud.point([i as f32, 0., 0.], EMPTY, WHITE).unwrap();
    }
    let proxy = cloud.proxy().unwrap();
    assert!(proxy.p.len() <= MAX_VIEW_POINTS);
    assert_eq!(cloud.p.len(), MAX_VIEW_POINTS + 1);
    assert_eq!(proxy.p[0], EMPTY);
    assert_eq!(proxy.p.last(), cloud.p.last());
}

#[test]
fn preserves_scan_detail_edges_and_winding() {
    let mut source = Mesh::default();
    let (w, h) = (400usize, 300usize);
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as u32;
            source
                .point(
                    [x as f32, 0., y as f32],
                    [0., -1., 0.],
                    [x as f32 / w as f32, 0., y as f32 / h as f32],
                )
                .unwrap();
            let width = w as u32;
            if x + 1 < w && y + 1 < h {
                source.tri(i, i + 1, i + width).unwrap();
                source.tri(i + 1, i + width + 1, i + width).unwrap();
            }
        }
    }
    let view = source.proxy().unwrap();
    assert!(view.p.len() >= 95_000 && view.p.len() <= MAX_VIEW_POINTS);
    assert!(view.t.len() <= MAX_VIEW_FACES);
    assert_eq!(view.c.last(), source.c.last());
    assert_eq!(view.p[0], source.p[0]);
    assert_eq!(view.p.last(), source.p.last());
    let [a, b, c] = view.t[0].map(|n| view.p[n as usize]);
    assert!(cross(sub(b, a), sub(c, a))[1] < 0.);
    assert_eq!(source.p.len(), w * h);
}

#[test]
fn only_the_selected_ticket_can_import_a_model_once() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Clay sample.OBJ");
    fs::write(&file, b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
    let chosen = Uuid::new_v4();
    *SELECTED.lock().unwrap() = Some((chosen, file.clone(), Instant::now()));
    let import = |key: Uuid| route(dir.path(), "import_model", &json!({"ticket":key}), 0);
    assert!(import(Uuid::new_v4()).is_err());
    let mesh = import(chosen).unwrap();
    assert!(import(chosen).is_err());
    assert_eq!(mesh["format"], "obj");
    assert_eq!(mesh["name"], "Clay sample");
    assert_eq!(mesh["up"], "Y");
    assert_eq!(mesh["dimensions"], json!([1., 0., 1.]));
    assert_eq!(mesh["maxSize"], 1.);
    assert_eq!(mesh["fullTriangles"], 1);
    assert!(mesh.get("path").is_none());
    assert_eq!(mesh["sha256"], mesh["viewportSha256"]);
    let details = route(dir.path(), "model_info", &json!({"id":mesh["id"]}), 0).unwrap();
    assert!(details.get("name").is_none() && details.get("positions").is_none());
    assert_eq!(details["signature"].as_str().unwrap().len(), 64);
    let replacement = Uuid::new_v4();
    *SELECTED.lock().unwrap() = Some((replacement, file.clone(), Instant::now()));
    let relink = |k: Uuid| {
        route(
            dir.path(),
            "relink_model",
            &json!({"id":k,"ticket":replacement}),
            0,
        )
    };
    assert!(relink(id(&mesh["id"]).unwrap()).is_err());
    let missing = Uuid::new_v4();
    let linked = relink(missing).unwrap();
    assert_eq!(linked["id"], missing.to_string());
    assert_eq!(linked["positions"], mesh["positions"]);
    let stale = Uuid::new_v4();
    if let Some(expired) = Instant::now().checked_sub(std::time::Duration::from_secs(1850)) {
        *SELECTED.lock().unwrap() = Some((stale, file, expired));
        assert!(import(stale).is_err());
    }
    *SELECTED.lock().unwrap() = None;
    assert!(check_file(Path::new("unapproved.obj")).is_err());
    assert!(check_file(&dir.path().join("different.blend")).is_err());
}

pub(super) fn image_glb() -> (Value, Vec<u8>) {
    let (mut doc, mut bin) = gltf();
    for value in [0f32, 0., 1., 0., 0., 1.] {
        bin.extend(value.to_le_bytes())
    }
    // An original four-color swatch encoded with a single stored PNG block.
    let pixels: &[u8] = [
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 4, 8, 2,
        0, 0, 0, 38, 147, 9, 41, 0, 0, 0, 63, 73, 68, 65, 84, 120, 1, 1, 52, 0, 203, 255, 0, 252,
        30, 10, 252, 30, 10, 4, 229, 73, 4, 229, 73, 0, 252, 30, 10, 252, 30, 10, 4, 229, 73, 4,
        229, 73, 0, 15, 49, 251, 15, 49, 251, 233, 144, 10, 233, 144, 10, 0, 15, 49, 251, 15, 49,
        251, 233, 144, 10, 233, 144, 10, 249, 187, 20, 81, 113, 21, 110, 30, 0, 0, 0, 0, 73, 69,
        78, 68, 174, 66, 96, 130,
    ]
    .as_slice();
    bin.extend(pixels);
    while bin.len() % 4 != 0 {
        bin.push(0)
    }
    doc["buffers"][0]["byteLength"] = json!(bin.len());
    let views = doc["bufferViews"].as_array_mut().unwrap();
    views.push(json!({"buffer":0,"byteLength":24,"byteOffset":56}));
    views.push(json!({"buffer":0,"byteLength":pixels.len(),"byteOffset":80}));
    doc["accessors"]
        .as_array_mut()
        .unwrap()
        .push(json!({"bufferView":2,"componentType":5126,"count":3,"type":"VEC2"}));
    doc["images"] = json!([{"bufferView":3,"mimeType":"image/png"}]);
    doc["samplers"] = json!([{"wrapS":33071,"wrapT":33648}]);
    doc["textures"] = json!([{"source":0,"sampler":0}]);
    doc["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"] = json!({"index":0,"extensions":{"KHR_texture_transform":{"texCoord":1,"offset":[0.25,0.125],"scale":[0.5,0.6]}}});
    doc["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_1"] = json!(3);
    (doc, bin)
}
#[test]
fn transformed_surface_roundtrips_with_pixel_and_uv_integrity() {
    let dir = tempfile::tempdir().unwrap();
    let (doc, bin) = image_glb();
    let result = store(dir.path(), &pack_glb(&doc, &bin), "glb", "Swatch", true).unwrap();
    let key = id(&result["id"]).unwrap();
    assert_eq!(result["textured"], true);
    assert_eq!(result["appearance"]["images"][0]["width"], 4);
    assert_eq!(result["appearance"]["images"][0]["height"], 4);
    assert_eq!(result["appearance"]["groups"][0]["count"], 3);
    assert_eq!(result["appearance"]["groups"][0]["wrapS"], 33071);
    assert_eq!(result["appearance"]["groups"][0]["wrapT"], 33648);
    assert_eq!(load(dir.path(), key).unwrap(), result);
    let uv = STANDARD
        .decode(result["appearance"]["uv"].as_str().unwrap())
        .unwrap();
    let coords: Vec<_> = uv
        .chunks_exact(4)
        .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
        .collect();
    assert_eq!(coords, [0.25, 0.125, 0.75, 0.125, 0.25, 0.725]);
    let model = dir.path().join("models").join(key.to_string());
    let file = model.join("base-0.data");
    let mut data = fs::read(&file).unwrap();
    data[55] ^= 0x04;
    fs::write(&file, &data).unwrap();
    assert!(load(dir.path(), key).is_err());
    data[55] ^= 0x04;
    fs::write(file, &data).unwrap();
    fs::write(model.join("coordinates.f32"), b"wrong").unwrap();
    assert!(load(dir.path(), key).is_err());
}
#[test]
fn rejects_truncated_remote_and_oversized_textures() {
    let (doc, bin) = image_glb();
    for (path, value) in [
        ("/images/0", json!({"uri":"external.png"})),
        ("/images/0/mimeType", json!("image/jpeg")),
        ("/bufferViews/3/byteLength", json!(34)),
        ("/textures/0/source", json!(5)),
        ("/samplers/0/wrapT", json!(8888)),
        ("/accessors/3/count", json!(2)),
    ] {
        let mut bad = doc.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(glb::parse(&pack_glb(&bad, &bin)).is_err());
    }
    let mut bad = bin.clone();
    bad[96..100].copy_from_slice(&9999u32.to_be_bytes());
    assert!(glb::parse(&pack_glb(&doc, &bad)).is_err());
    let mut bad = bin;
    bad[56..60].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(glb::parse(&pack_glb(&doc, &bad)).is_err());
}
