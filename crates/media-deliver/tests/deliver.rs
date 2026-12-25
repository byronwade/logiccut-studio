mod common;
use common::*;
use serde_json::{json, Value};
use std::{collections::BTreeSet, fs, path::{Path, PathBuf}, process::Command, time::{Duration, Instant}};

/// Box order straight from the bytes: the index has to come before the pictures.
fn index_first(file: &Path) -> bool {
    let b = fs::read(file).unwrap();
    let (mut at, mut order) = (0usize, vec![]);
    while at + 8 <= b.len() {
        let mut size = u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as usize;
        order.push(String::from_utf8_lossy(&b[at + 4..at + 8]).into_owned());
        if size == 1 {
            size = u64::from_be_bytes(b[at + 8..at + 16].try_into().unwrap()) as usize;
        }
        at += size.max(8);
    }
    let place = |n: &str| order.iter().position(|o| o == n).unwrap();
    place("moov") < place("mdat")
}
fn sound(file: &Path) -> Vec<[f64; 2]> {
    raw(file, &["-map", "0:a:0", "-ac", "2", "-ar", "48000", "-f", "f32le"]).chunks_exact(8)
        .map(|b| [f32::from_le_bytes(b[..4].try_into().unwrap()) as f64, f32::from_le_bytes(b[4..].try_into().unwrap()) as f64]).collect()
}
/// A separate meter written from the BS.1770 tables, not FFmpeg's.
fn lufs(x: &[[f64; 2]]) -> f64 {
    let stages = [([1.53512485958697, -2.69169618940638, 1.19839281085285], [-1.69065929318241, 0.73248077421585]),
        ([1., -2., 1.], [-1.99004745483398, 0.99007225036621])];
    let mut power = vec![0.; x.len()];
    for ch in [0, 1] {
        let mut y: Vec<f64> = x.iter().map(|s| s[ch]).collect();
        for (b, a) in stages {
            let (mut z1, mut z2) = (0., 0.);
            for v in &mut y {
                let i = *v;
                let o = b[0] * i + z1;
                z1 = b[1] * i - a[0] * o + z2;
                z2 = b[2] * i - a[1] * o;
                *v = o;
            }
        }
        for (p, v) in power.iter_mut().zip(y) { *p += v * v }
    }
    let blocks: Vec<f64> = (0..).map(|i| i * 4800).take_while(|i| i + 19200 <= x.len()).map(|i| power[i..i + 19200].iter().sum::<f64>() / 19200.).collect();
    let db = |p: f64| -0.691 + 10. * p.log10();
    let average = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let loud: Vec<f64> = blocks.into_iter().filter(|p| db(*p) > -70.).collect();
    let gate = db(average(&loud)) - 10.;
    db(average(&loud.into_iter().filter(|p| db(*p) > gate).collect::<Vec<_>>()))
}
/// Frames as RGB, turned back by FFmpeg's other scaler.
fn frames(file: &Path, w: usize, h: usize) -> Vec<Vec<u8>> {
    let matrix = match stream(&show(file), "video")["color_space"].as_str() { Some("smpte170m") => "bt601", Some("bt2020nc") => "bt2020", _ => "bt709" };
    let f = format!("scale={w}:{h}:flags=area+accurate_rnd+full_chroma_int:in_color_matrix={matrix}:in_range=tv,format=rgb24");
    raw(file, &["-map", "0:v", "-vf", &f, "-fps_mode", "passthrough", "-f", "rawvideo"]).chunks_exact(w * h * 3).map(<[u8]>::to_vec).collect()
}
fn at(f: &[u8], w: usize, x: usize, y: usize) -> [i32; 3] {
    let i = (y * w + x) * 3;
    [f[i] as i32, f[i + 1] as i32, f[i + 2] as i32]
}
fn near(a: [i32; 3], b: [i32; 3], by: i32) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= by)
}
fn path(r: &Value, i: usize) -> PathBuf {
    assert!(r["error"].is_null() && r["failed"] == json!([]), "{r:#}");
    r["files"][i]["path"].as_str().unwrap().into()
}
fn names(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect()
}
fn clip(file: &Path, size: &str, rate: &str, seconds: u32) {
    ffmpeg(&["-f", "lavfi", "-i", &format!("testsrc2=s={size}:r={rate}:d={seconds},scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv"), "-f", "lavfi", "-i", &format!("anoisesrc=d={seconds}:c=pink:r=48000:a=0.2:seed=2"),
        "-ac", "2", "-c:v", "libx264", "-preset", "veryfast", "-crf", "12", "-c:a", "pcm_s16le"], file);
}

#[test]
fn every_preset_meets_its_specification() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("My film.mov");
    clip(&src, "960x540", "30000/1001", 6);
    let (hash, out) = (certutil(&src), d.path().join("out"));
    let ask = json!({"file": src, "destination": out, "title": "My film: final?", "threads": 6,
        "targets": ["youtube-1080p", "youtube-4k", "vertical", "square", "podcast", "master"]});
    let r = job("deliver", &d.path().join("j1"), ask.clone());
    let want = [("youtube-1080p", 1920, 1080, "h264", "yuv420p", -14.), ("youtube-4k", 3840, 2160, "h264", "yuv420p", -14.), ("vertical", 1080, 1920, "h264", "yuv420p", -14.),
        ("square", 1080, 1080, "h264", "yuv420p", -14.), ("podcast", 0, 0, "", "", -16.), ("master", 960, 540, "prores", "yuv422p10le", 0.)];
    for (i, (name, w, h, codec, pixels, level)) in want.into_iter().enumerate() {
        let file = path(&r, i);
        let ext = match name { "podcast" => "mp3", "master" => "mov", _ => "mp4" };
        assert_eq!(file.file_name().unwrap().to_str().unwrap(), format!("My film final_{name}_v01.{ext}"), "{file:?}");
        assert_eq!(certutil(&file), r["files"][i]["sha256"].as_str().unwrap());
        let info = show(&file);
        let (v, a) = (stream(&info, "video"), stream(&info, "audio"));
        if w > 0 {
            assert_eq!((v["width"].as_i64(), v["height"].as_i64(), v["codec_name"].as_str(), v["pix_fmt"].as_str()), (Some(w), Some(h), Some(codec), Some(pixels)), "{name}");
            assert_eq!((v["r_frame_rate"].as_str(), v["avg_frame_rate"].as_str(), v["nb_read_packets"].as_str()), (Some("30000/1001"), Some("30000/1001"), Some("180")), "{name}");
            for k in ["color_space", "color_primaries", "color_transfer"] {
                assert_eq!(v[k], "bt709", "{name} {k}");
            }
            assert!(matches!(v["color_range"].as_str(), Some("tv")) || codec == "prores", "{v}");
            assert!(matches!(v["sample_aspect_ratio"].as_str(), Some("1:1") | None));
            assert!(index_first(&file), "{name}");
            assert_eq!(frames(&file, 16, 16).len(), 180, "every frame decodes");
        } else {
            assert!(v.is_null());
        }
        assert_eq!((a["codec_name"].as_str(), a["sample_rate"].as_str(), a["channels"].as_i64()), (Some(match name { "podcast" => "mp3", "master" => "pcm_s24le", _ => "aac" }), Some("48000"), Some(2)));
        let x = sound(&file);
        let found = lufs(&x);
        println!("{name}: {} {}x{} {found:.2} LUFS by a separate meter, {} s", r["files"][i]["encoder"], w, h, r["files"][i]["seconds"]);
        if name == "master" {
            assert!((found - lufs(&sound(&src))).abs() < 0.05, "a master keeps its level");
        } else {
            assert!((found - level).abs() < 0.5, "{name} {found}");
            assert_eq!(r["files"][i]["loudness_on_target"], true);
        }
        assert!((x.len() as f64 / 48000. - 6.006).abs() < 0.05, "{name} {}", x.len());
    }
    assert_eq!(certutil(&src), hash);
    let manifest: Value = serde_json::from_slice(&fs::read(r["manifest"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!((manifest["status"].as_str(), manifest["files"].as_array().unwrap().len(), manifest["master"]["sha256"].as_str()), (Some("complete"), 6, Some(hash.as_str())));
    assert!(!manifest.to_string().contains(d.path().file_name().unwrap().to_str().unwrap()), "no private paths in the list");
    // A second export is version 2 and leaves the first alone.
    let first = snapshot(&out);
    let again = job("deliver", &d.path().join("j2"), json!({"file": src, "destination": out, "title": "My film: final?", "targets": ["square", "podcast"], "encoder": "software", "threads": 6}));
    assert_eq!((again["version"].as_i64(), again["files"][0]["encoder"].as_str()), (Some(2), Some("libx264")), "{again}");
    let after = snapshot(&out);
    assert_eq!(after.len(), first.len() + 3);
    assert!(first.iter().all(|(n, f)| after[n] == *f));
    assert!(names(&out).iter().all(|n| !n.contains("logiccut-part")));
}

#[test]
fn names_never_collide() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("a.mov");
    clip(&src, "128x128", "25", 1);
    let out = d.path().join("out");
    let small = |name: &str| json!({"preset": "square", "name": name, "width": 128, "height": 128});
    let ask = |title: &str, targets: Value| json!({"file": src, "destination": out, "title": title, "targets": targets, "encoder": "software", "threads": 2});
    // Two exports at the same moment, each with names that differ only by case.
    let both: Vec<_> = (0..3).map(|i| start("deliver", &d.path().join(format!("p{i}")), &ask("Same", json!([small("Clip"), small("clip"), small("CLIP")])))).collect();
    let made: Vec<Value> = both.into_iter().map(finish).collect();
    let files: BTreeSet<String> = made.iter().flat_map(|r| (0..3).map(|i| path(r, i).to_string_lossy().to_lowercase()).collect::<Vec<_>>()).collect();
    assert_eq!(files.len(), 9, "{files:?}");
    assert_eq!(made.iter().map(|r| r["version"].as_i64().unwrap()).collect::<BTreeSet<_>>(), BTreeSet::from([1, 2, 3]));
    for r in &made {
        for i in 0..3 {
            assert_eq!(certutil(&path(r, i)), r["files"][i]["sha256"].as_str().unwrap());
        }
    }
    // Names Windows cannot use, and very long ones.
    for (i, title) in ["CON", "nul.txt", "ends with dots...  ", "a/b\\c:d*e?f\"g<h>i|j", "日本語 é 🎬", &"long ".repeat(60)].into_iter().enumerate() {
        let r = job("deliver", &d.path().join(format!("n{i}")), ask(title, json!([small("x")])));
        assert!(path(&r, 0).is_file(), "{title}");
        assert_eq!(show(&path(&r, 0))["format"]["tags"]["title"], title.trim(), "the full title is kept inside the file");
    }
    // Asking for a version that is there is refused, and nothing changes.
    let before = snapshot(&out);
    let mut fixed = ask("Same", json!([small("Clip")]));
    fixed["version"] = json!(2);
    assert!(error(&job("deliver", &d.path().join("f"), fixed.clone())).contains("already exists"));
    assert_eq!(snapshot(&out), before);
    fixed["version"] = json!(7);
    assert!(path(&job("deliver", &d.path().join("g"), fixed), 0).ends_with("Same_Clip_v07.mp4"));
    // A stranger's file that already carries the next number is counted, whatever its type.
    fs::write(out.join("same_CLIP_v41.MOV"), "x").unwrap();
    assert_eq!(job("deliver", &d.path().join("h"), ask("Same", json!([small("Clip")])))["version"], 42);
    // A pattern without a version gets one.
    let mut plain = ask("Plain", json!([small("x")]));
    plain["file_name"] = json!("{title}");
    assert!(path(&job("deliver", &d.path().join("pl"), plain), 0).ends_with("Plain_v01.mp4"));
    let mut own = ask("Own", json!([small("x")]));
    own["file_name"] = json!("{target}-{size}-{title}-{version}");
    assert!(path(&job("deliver", &d.path().join("i"), own), 0).ends_with("x-128x128-Own-01.mp4"));
}

const PATCHES: [[i32; 3]; 6] = [[200, 40, 40], [40, 180, 40], [40, 60, 200], [128, 128, 128], [235, 235, 235], [20, 20, 20]];

#[test]
fn colors_survive_every_kind_of_master() {
    let d = tempfile::tempdir().unwrap();
    let picture = d.path().join("p.ppm");
    let mut ppm = b"P6\n960 540\n255\n".to_vec();
    for _ in 0..540 {
        for x in 0..960 {
            ppm.extend(PATCHES[x / 160].map(|v| v as u8));
        }
    }
    fs::write(&picture, ppm).unwrap();
    // The same colors stored five ways. Primaries stay BT.709 so the numbers should come back unchanged.
    let tags = |m: &'static str, r: &'static str| ["-colorspace", m, "-color_range", r, "-color_primaries", "bt709", "-color_trc", "bt709"];
    let kinds: [(&str, &str, &[&str], Vec<&str>); 5] = [
        ("hd", "scale=flags=accurate_rnd+full_chroma_int:out_color_matrix=bt709:out_range=tv,format=yuv444p10le", &["-c:v", "libx264", "-crf", "4"], tags("bt709", "tv").to_vec()),
        ("sd", "scale=flags=accurate_rnd+full_chroma_int:out_color_matrix=bt601:out_range=tv,format=yuv444p10le", &["-c:v", "libx264", "-crf", "4"], tags("smpte170m", "tv").to_vec()),
        ("full", "scale=flags=accurate_rnd+full_chroma_int:out_color_matrix=bt709:out_range=pc,format=yuv444p", &["-c:v", "libx264", "-crf", "4"], tags("bt709", "pc").to_vec()),
        ("bars", "format=bgr0", &["-c:v", "ffv1"], vec![]),
        ("wide", "scale=flags=accurate_rnd+full_chroma_int:out_color_matrix=bt2020:out_range=tv,format=yuv444p10le", &["-c:v", "libx265", "-crf", "4", "-x265-params", "log-level=error"], tags("bt2020nc", "tv").to_vec()),
    ];
    for (name, filter, codec, tags) in kinds {
        let src = d.path().join(format!("{name}.mkv"));
        let input = picture.to_string_lossy().into_owned();
        let filter = if tags.is_empty() { filter.to_owned() } else { format!("{filter},setparams=colorspace={}:range={}:color_primaries=bt709:color_trc=bt709", tags[1], tags[3]) };
        let mut args = vec!["-loop", "1", "-framerate", "25", "-t", "1", "-i", &input, "-vf", &filter];
        args.extend(codec);
        args.extend(tags);
        ffmpeg(&args, &src);
        for encoder in ["auto", "software"] {
            let r = job("deliver", &d.path().join(format!("{name}-{encoder}")), json!({"file": src, "destination": d.path().join("out"), "title": format!("{name}-{encoder}"),
                "encoder": encoder, "threads": 4, "targets": [{"preset": "youtube-1080p", "fps": 25}, "master"]}));
            for i in 0..2 {
                let f = frames(&path(&r, i), 96, 54);
                assert_eq!(f.len(), 25);
                let mut worst = 0;
                for (n, want) in PATCHES.iter().enumerate() {
                    let got = at(&f[12], 96, n * 16 + 8, 27);
                    worst = worst.max((0..3).map(|c| (got[c] - want[c]).abs()).max().unwrap());
                    assert!(near(got, *want, 3), "{name} {encoder} {i}: {got:?} {want:?}");
                }
                println!("{name} {encoder} {}: worst color error {worst} of 255", r["files"][i]["encoder"]);
            }
        }
    }
}

#[test]
fn hdr_becomes_a_sensible_standard_picture() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("hdr.mkv");
    // A ramp from black to PQ 0.7, about 620 nits. White paper in HDR is 203 nits, PQ 0.58, which is 83% across.
    ffmpeg(&["-f", "lavfi", "-i", "color=black:s=960x540:r=25:d=1,format=yuv420p10le,geq=lum='64+876*0.7*X/W':cb=512:cr=512,setparams=colorspace=bt2020nc:color_primaries=bt2020:color_trc=smpte2084:range=tv", "-c:v", "libx265", "-crf", "8", "-x265-params", "log-level=error",
        "-colorspace", "bt2020nc", "-color_primaries", "bt2020", "-color_trc", "smpte2084", "-color_range", "tv"], &src);
    let r = job("deliver", &d.path().join("j"), json!({"file": src, "destination": d.path().join("out"), "targets": ["youtube-1080p", "master"], "threads": 4}));
    let f = frames(&path(&r, 0), 96, 54);
    let row: Vec<i32> = (0..96).map(|x| at(&f[10], 96, x, 27)[1]).collect();
    println!("tone-mapped ramp {:?}", row.iter().step_by(8).collect::<Vec<_>>());
    assert!(row.windows(2).all(|w| w[1] >= w[0] - 1) && row[0] < 10 && row[95] < 255, "{row:?}");
    assert!((190..=235).contains(&row[79]), "paper white lands at {}", row[79]);
    assert!(row[95] - row[80] > 5, "bright parts keep detail");
    // Mid grey, 26 nits in HDR, is PQ 0.375. It should not sink into the shadows or wash out.
    assert!((75..=125).contains(&row[51]), "mid grey lands at {}", row[51]);
    assert!((0..96).all(|x| { let p = at(&f[10], 96, x, 27); (p[0] - p[2]).abs() <= 4 }), "grey stays grey");
    assert_eq!(stream(&show(&path(&r, 0)), "video")["color_transfer"], "bt709");
    // An editing master stays HDR and says so.
    let v = show(&path(&r, 1));
    assert_eq!((stream(&v, "video")["color_transfer"].as_str(), stream(&v, "video")["color_space"].as_str()), (Some("smpte2084"), Some("bt2020nc")));
    assert!(r["files"][0]["notes"].to_string().contains("HDR"));
}

#[test]
fn shapes_are_never_stretched() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("wide.mkv");
    // Red, green, blue thirds with a white square in the middle.
    ffmpeg(&["-f", "lavfi", "-i", "color=red:s=960x540:r=25:d=1,drawbox=320:0:320:540:lime:fill,drawbox=640:0:320:540:blue:fill,drawbox=420:210:120:120:white:fill", "-c:v", "ffv1", "-pix_fmt", "bgr0"], &src);
    let t = |fit: &str, x: f64| json!({"preset": "vertical", "name": format!("{fit}{x}"), "width": 540, "height": 960, "fit": fit, "focus_x": x});
    let r = job("deliver", &d.path().join("j"), json!({"file": src, "destination": d.path().join("out"), "threads": 4, "encoder": "software",
        "targets": [t("fill", 0.), t("fill", 0.5), t("fill", 1.), t("fit", 0.5), t("blur", 0.5)]}));
    let mid = |i: usize| frames(&path(&r, i), 540, 960)[5].clone();
    assert!(near(at(&mid(0), 540, 200, 800), [255, 0, 0], 12) && near(at(&mid(2), 540, 340, 800), [0, 0, 255], 12));
    let white = |f: &[u8], y: usize, across: bool| (0..if across { 540 } else { 960 }).filter(|i| {
        let p = if across { at(f, 540, *i, y) } else { at(f, 540, y, *i) };
        p.iter().all(|v| *v > 128)
    }).count() as i64;
    // The square stays square: 120 pixels grow by 960/540 when filling and shrink by 540/960 when fitting.
    for (i, side) in [(1, 213), (3, 68), (4, 68)] {
        let f = mid(i);
        let (w, h) = (white(&f, 480, true), white(&f, 270, false));
        assert!((w - side).abs() <= 3 && (h - side).abs() <= 3, "{i}: {w}x{h}, not {side}");
    }
    assert!(near(at(&mid(3), 540, 270, 100), [0, 0, 0], 3), "black bars");
    assert!(at(&mid(4), 540, 270, 100)[1] > 60, "a blurred copy, not black");
    // A phone clip filmed upright, and wide pictures stored in narrow pixels.
    let (phone, turned, dv) = (d.path().join("phone.mp4"), d.path().join("turned.mp4"), d.path().join("dv.mkv"));
    ffmpeg(&["-f", "lavfi", "-i", "color=black:s=960x540:r=25:d=1,drawbox=0:0:480:540:red:fill,drawbox=480:0:480:540:blue:fill", "-c:v", "libx264", "-crf", "6", "-pix_fmt", "yuv420p"], &phone);
    ffmpeg(&["-display_rotation", "90", "-i", phone.to_str().unwrap(), "-c", "copy"], &turned);
    ffmpeg(&["-f", "lavfi", "-i", "color=gray:s=720x576:r=25:d=1,drawbox=300:228:84:120:white:fill,setsar=64/45", "-c:v", "ffv1"], &dv);
    let r = job("deliver", &d.path().join("t"), json!({"file": turned, "destination": d.path().join("out"), "threads": 4, "encoder": "software", "targets": [{"preset": "vertical", "width": 540, "height": 960}]}));
    let f = frames(&path(&r, 0), 540, 960)[5].clone();
    // Turned a quarter to the left, so the right side (blue) is on top.
    let upright = raw(&turned, &["-frames:v", "1", "-vf", "scale=54:96,format=rgb24", "-f", "rawvideo"]);
    let blue = |c: [i32; 3]| c[2] > 200 && c[0] < 60;
    let red = |c: [i32; 3]| c[0] > 200 && c[2] < 60;
    let (top, bottom) = (at(&f, 540, 270, 100), at(&f, 540, 270, 860));
    assert!((blue(top) && red(bottom)) == (blue(at(&upright, 54, 27, 10)) && red(at(&upright, 54, 27, 86))) && blue(top) != blue(bottom) && red(top) != red(bottom), "{top:?} {bottom:?}");
    assert_eq!(r["files"][0]["notes"].as_array().unwrap().iter().filter(|n| n.as_str().unwrap().contains("cut off")).count(), 0);
    let r = job("deliver", &d.path().join("s"), json!({"file": dv, "destination": d.path().join("out"), "threads": 4, "encoder": "software", "targets": [{"preset": "youtube-1080p", "width": 1024, "height": 576}]}));
    let f = frames(&path(&r, 0), 1024, 576)[5].clone();
    let (w, h) = ((0..1024).filter(|x| at(&f, 1024, *x, 288)[0] > 190).count() as i64, (0..576).filter(|y| at(&f, 1024, 480, *y)[0] > 190).count() as i64);
    assert!((w - 119).abs() <= 3 && (h - 120).abs() <= 3, "{w}x{h}");
    assert!(at(&f, 1024, 2, 288)[0] > 90, "no bars were added");
}

/// Times where the picture turns bright and where the sound starts.
fn cues(file: &Path, fps: f64) -> (Vec<f64>, Vec<f64>) {
    let f = frames(file, 8, 8);
    let light = (1..f.len()).filter(|i| f[*i][0] > 128 && f[i - 1][0] <= 128).map(|i| i as f64 / fps).collect();
    let x = sound(file);
    let mut beeps = vec![];
    let mut quiet = 48000;
    for (i, s) in x.iter().enumerate() {
        if s[0].abs() > 0.05 {
            if quiet > 9600 { beeps.push(i as f64 / 48000.) }
            quiet = 0;
        } else {
            quiet += 1;
        }
    }
    (light, beeps)
}

#[test]
fn picture_and_sound_stay_together() {
    let d = tempfile::tempdir().unwrap();
    // A flash and a beep in the first tenth of each second from 1, dropped frames, and sound that starts late.
    let flash = "color=black:s=320x180:r=60:d=12,geq=lum='if(gte(T,1)*lt(mod(T,1),0.1),235,16)':cb=128:cr=128";
    let beep = "aevalsrc='if(gte(t,1)*lt(mod(t,1),0.1),0.5*sin(6283*t),0)':s=44100:d=12";
    let masters: [(&str, String, &[&str]); 3] = [("steady.mov", format!("{flash},fps=30000/1001"), &[]), ("phone.mp4", format!("{flash},select='mod(n,5)*mod(n,7)'"), &["-fps_mode", "vfr"]), ("late.mkv", flash.into(), &["-itsoffset", "0.5"])];
    for (name, video, extra) in masters {
        let src = d.path().join(name);
        let sound = if name == "late.mkv" { format!("{beep},atrim=start=0.5,asetpts=PTS-STARTPTS") } else { beep.to_owned() };
        let mut args = vec!["-f", "lavfi", "-i", &video];
        if name == "late.mkv" { args.extend(extra) }
        args.extend(["-f", "lavfi", "-i", &sound]);
        if name != "late.mkv" { args.extend(extra) }
        args.extend(["-c:v", "libx264", "-preset", "veryfast", "-c:a", "aac", "-b:a", "192k"]);
        ffmpeg(&args, &src);
        let r = job("deliver", &d.path().join(format!("j{name}")), json!({"file": src, "destination": d.path().join("out"), "title": name, "threads": 4,
            "targets": [{"preset": "youtube-1080p", "width": 640, "height": 360, "fps": 30}, {"preset": "master", "fps": 30}]}));
        for i in 0..2 {
            let (light, beeps) = cues(&path(&r, i), 30.);
            let want: Vec<f64> = (1..12).map(f64::from).collect();
            let worst = |v: &[f64]| v.iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0., f64::max);
            println!("{name} {i}: light within {:.1} ms, sound within {:.1} ms", worst(&light) * 1000., worst(&beeps) * 1000.);
            assert_eq!((light.len(), beeps.len()), (11, 11), "{light:?} {beeps:?}");
            assert!(worst(&light) < 0.036 && worst(&beeps) < 0.006, "{light:?} {beeps:?}");
        }
    }
}

#[test]
fn languages_and_unusual_sound() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("dub.mkv");
    ffmpeg(&["-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=4", "-f", "lavfi", "-i", "sine=f=300:r=48000:d=4", "-f", "lavfi", "-i", "sine=f=1000:r=48000:d=4,volume=0.1", "-map", "0", "-map", "1", "-map", "2",
        "-c:v", "libx264", "-preset", "veryfast", "-c:a", "flac", "-metadata:s:a:0", "language=eng", "-metadata:s:a:1", "language=spa"], &src);
    let t = |track: usize, l: &str| json!({"preset": "youtube-1080p", "name": "yt", "width": 320, "height": 180, "audio_track": track, "language": l});
    let r = job("deliver", &d.path().join("j"), json!({"file": src, "destination": d.path().join("out"), "title": "Film", "threads": 4, "encoder": "software", "targets": [t(0, "en"), t(1, "es"), "master"]}));
    for (i, (name, lang, hz)) in [("Film_yt_en_v01.mp4", "eng", 300.), ("Film_yt_es_v01.mp4", "spa", 1000.)].into_iter().enumerate() {
        let file = path(&r, i);
        assert!(file.ends_with(name), "{file:?}");
        assert_eq!(stream(&show(&file), "audio")["tags"]["language"], lang);
        let x = sound(&file);
        let found = x[48000..96000].windows(2).filter(|w| w[0][0] < 0. && w[1][0] >= 0.).count() as f64;
        assert!((found - hz).abs() <= 2. && (lufs(&x) + 14.).abs() < 0.5, "{found} Hz {}", lufs(&x));
    }
    let level = |f: &Path| sound(f)[48000..96000].iter().map(|s| s[0] * s[0]).sum::<f64>();
    let plain = job("deliver", &d.path().join("level"), json!({"file": src, "destination": d.path().join("out"), "targets": [{"preset": "podcast", "audio_codec": "pcm", "target_lufs": null}]}));
    assert!((level(&path(&plain, 0)) / level(&src) / 2. - 1.).abs() < 0.01, "mono keeps its level in both ears: {}", level(&path(&plain, 0)) / level(&src));
    let master = show(&path(&r, 2));
    let langs: Vec<_> = master["streams"].as_array().unwrap().iter().filter(|s| s["codec_type"] == "audio").map(|s| s["tags"]["language"].as_str().unwrap()).collect();
    assert_eq!(langs, ["eng", "spa"], "a master keeps every track");
    // No sound, silent sound, and sound that runs on after the picture.
    let (none, silent, long) = (d.path().join("none.mp4"), d.path().join("silent.mov"), d.path().join("long.mov"));
    ffmpeg(&["-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=2", "-c:v", "libx264"], &none);
    ffmpeg(&["-i", none.to_str().unwrap(), "-f", "lavfi", "-i", "anullsrc=d=2", "-c:v", "copy", "-c:a", "aac"], &silent);
    ffmpeg(&["-i", none.to_str().unwrap(), "-f", "lavfi", "-i", "sine=d=5", "-c:v", "copy", "-c:a", "aac"], &long);
    for (file, frames, sounds) in [(&none, 50, 0), (&silent, 50, 1), (&long, 125, 1)] {
        let r = job("deliver", &d.path().join(file.file_stem().unwrap()), json!({"file": file, "destination": d.path().join("out"), "threads": 4, "encoder": "software", "targets": [{"preset": "youtube-1080p", "width": 320, "height": 180}]}));
        let v = show(&path(&r, 0));
        assert_eq!(v["streams"].as_array().unwrap().len(), 1 + sounds);
        assert_eq!(stream(&v, "video")["nb_read_packets"], frames.to_string());
        assert!(!r["files"][0]["notes"].as_array().unwrap().is_empty(), "each of these is explained: {r}");
    }
}

#[test]
fn hardware_that_fails_falls_back_to_software() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("a.mov");
    clip(&src, "640x360", "25", 3);
    let targets = json!([{"preset": "youtube-1080p", "width": 640, "height": 360}]);
    for maker in ["nvidia", "amd", "intel"] {
        let r = job("deliver", &d.path().join(maker), json!({"file": src, "destination": d.path().join("out"), "title": maker, "threads": 4, "encoder": maker, "targets": targets}));
        let f = &r["files"][0];
        println!("{maker}: {} {}", f["encoder"], f["hardware_tests"]);
        // Whatever this PC has, the file is right and the report agrees with itself.
        assert_eq!(stream(&show(&path(&r, 0)), "video")["nb_read_packets"], "75");
        assert_eq!(f["hardware"], f["hardware_tests"][0]["passed"]);
        assert_eq!(f["encoder"] == "libx264", f["hardware"] == false);
    }
    // A card that passes its test and then stops part way through the real video.
    let bin = d.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let exe = bin.join("media-deliver.exe");
    fs::copy(env!("CARGO_BIN_EXE_media-deliver"), &exe).unwrap();
    assert!(Command::new("rustc").arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/common/flaky_ffmpeg.rs")).arg("-o").arg(bin.join("ffmpeg.exe")).status().unwrap().success());
    let found = Command::new("where").arg("ffmpeg").output().unwrap();
    std::env::set_var("REAL_FFMPEG", String::from_utf8_lossy(&found.stdout).lines().next().unwrap());
    let r = finish(start_as(&exe, "deliver", &d.path().join("flaky"), &json!({"file": src, "destination": d.path().join("out"), "title": "flaky", "threads": 4, "targets": targets})));
    let f = &r["files"][0];
    println!("stopped part way: {} {}", f["encoder"], f["hardware_tests"]);
    assert_eq!((f["encoder"].as_str(), f["hardware"].as_bool()), (Some("libx264"), Some(false)));
    assert_eq!(stream(&show(&path(&r, 0)), "video")["nb_read_packets"], "75");
    if f["hardware_tests"].as_array().unwrap().iter().any(|t| t["passed"] == true) {
        assert!(f["hardware_tests"].as_array().unwrap().last().unwrap()["reason"].as_str().unwrap().contains("real video"));
    }
    assert!(names(&d.path().join("out")).iter().all(|n| !n.contains("part")));
}

#[test]
fn mistakes_are_explained_before_anything_is_made() {
    let d = tempfile::tempdir().unwrap();
    let (src, tone, text) = (d.path().join("a.mov"), d.path().join("a.wav"), d.path().join("fake.mp4"));
    clip(&src, "128x128", "25", 1);
    ffmpeg(&["-f", "lavfi", "-i", "sine=d=2"], &tone);
    fs::write(&text, "not a video").unwrap();
    let out = d.path().join("out");
    let cases = [
        (json!({"file": src, "targets": []}), "1 to 50"), (json!({"file": src, "targets": ["tv"]}), "Unknown preset"), (json!({"file": tone, "targets": ["square"]}), "no picture"),
        (json!({"file": src, "targets": [{"preset": "square", "audio_track": 3}]}), "no audio track"), (json!({"file": text, "targets": ["square"]}), ""),
        (json!({"file": d.path().join("none.mov"), "targets": ["square"]}), ""),
        (json!({"file": src, "targets": ["square"], "file_name": "../{version}"}), ""), (json!({"file": src, "targets": ["square"], "encoder": "fast"}), "encoder must be"),
        (json!({"file": src, "targets": ["square"], "titel": "x"}), "titel"),
    ];
    for (i, (mut ask, want)) in cases.into_iter().enumerate() {
        ask["destination"] = json!(out);
        let r = job("deliver", &d.path().join(format!("j{i}")), ask);
        assert!(error(&r).contains(want), "{want}: {r}");
        assert!(!out.exists(), "{r}");
    }
    let r = job("deliver", &d.path().join("ok"), json!({"file": tone, "destination": out, "targets": ["podcast"]}));
    assert!(path(&r, 0).is_file());
}

fn small() -> Value {
    json!({"preset": "square", "width": 320, "height": 180})
}
fn deliver(d: &Path, name: &str, file: &Path, targets: Value) -> Value {
    job("deliver", &d.join(format!("job {name}")), json!({"file": file, "destination": d.join(format!("out {name}")), "targets": targets, "encoder": "software", "threads": 2}))
}

#[test]
fn half_a_master_is_not_a_complete_delivery() {
    let d = tempfile::tempdir().unwrap();
    let whole = d.path().join("whole.mp4");
    movie(&whole, 20);
    assert_eq!(deliver(d.path(), "control", &whole, json!([small()]))["files"][0]["damaged_seconds"], 0.0);
    // A copy that stopped half way. Its index still promises 20 seconds.
    let bytes = fs::read(&whole).unwrap();
    let half = d.path().join("half.mp4");
    fs::write(&half, &bytes[..bytes.len() / 2]).unwrap();
    let r = deliver(d.path(), "half", &half, json!([small()]));
    assert!(error(&r).contains("stops after 10"), "ten seconds of frozen picture and silence were delivered: {r}");
    // Damage in the middle. The length is right, so only decoding shows it.
    let mut holed = bytes.clone();
    let n = bytes.len();
    holed[n * 2 / 5..n * 3 / 5].fill(0);
    let hole = d.path().join("hole.mp4");
    fs::write(&hole, &holed).unwrap();
    let r = deliver(d.path(), "hole", &hole, json!([small(), "podcast"]));
    assert_eq!((&r["complete"], r["files"].as_array().unwrap().len()), (&json!(false), 2), "{r}");
    for f in r["files"].as_array().unwrap() {
        println!("a fifth of 20 s zeroed: {} s reported", f["damaged_seconds"]);
        assert!((3. ..5.5).contains(&f["damaged_seconds"].as_f64().unwrap()) && f["notes"].to_string().contains("could not be read"), "{f}");
    }
    let list: Value = serde_json::from_slice(&fs::read(r["manifest"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(list["status"], "incomplete");
}

#[test]
fn a_recording_without_a_stored_length_is_delivered_in_full() {
    // What a crashed or streamed recording looks like: Matroska with no duration.
    let d = tempfile::tempdir().unwrap();
    let (whole, bare) = (d.path().join("whole.mp4"), d.path().join("crashed.mkv"));
    movie(&whole, 8);
    fs::write(&bare, raw(&whole, &["-c", "copy", "-f", "matroska"])).unwrap();
    let r = deliver(d.path(), "bare", &bare, json!([small(), "podcast"]));
    assert_eq!((&r["complete"], &r["files"][0]["checked"]["frames"]), (&json!(true), &json!(200)), "{r}");
}

#[test]
fn sound_shorter_than_the_picture_still_makes_a_podcast() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("m.mp4");
    ffmpeg(&["-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=10", "-f", "lavfi", "-i", "sine=r=48000:d=6", "-c:v", "libx264", "-c:a", "aac"], &file);
    let r = deliver(d.path(), "p", &file, json!(["podcast"]));
    assert_eq!(r["complete"], true, "{}", r["failed"]);
}

#[test]
fn odd_sized_video_can_be_delivered() {
    let d = tempfile::tempdir().unwrap();
    for (width, height, name) in [(854, 480, "even"), (853, 479, "odd")] {
        let file = d.path().join(format!("{name}.webm"));
        ffmpeg(&["-f", "lavfi", "-i", &format!("testsrc2=s=854x480:r=25:d=1,crop={width}:{height}:0:0:exact=1,format=yuv444p,format=yuv420p"), "-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8"], &file);
        assert_eq!((stream(&show(&file), "video")["width"].as_u64(), stream(&show(&file), "video")["height"].as_u64()), (Some(width), Some(height)));
        let r = deliver(d.path(), name, &file, json!([small(), {"preset": "vertical", "width": 180, "height": 320, "fit": "fit"}, {"preset": "vertical", "width": 180, "height": 320, "fit": "blur"},
            {"preset": "vertical", "width": 180, "height": 320, "focus_x": 1, "focus_y": 1}, "master"]));
        assert_eq!(r["complete"], true, "{name}: {}", r["failed"]);
        let master = &r["files"][4]["checked"];
        assert_eq!((master["width"].as_u64(), master["height"].as_u64()), (Some(width & !1), Some(height & !1)), "not stretched");
    }
}

#[test]
fn a_leveled_master_keeps_every_track_or_says_so() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("two.mov");
    ffmpeg(&["-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=3", "-f", "lavfi", "-i", "sine=f=300:d=3:r=48000", "-f", "lavfi", "-i", "sine=f=900:d=3:r=48000",
        "-map", "0", "-map", "1", "-map", "2", "-c:v", "libx264", "-c:a", "pcm_s16le"], &file);
    let r = deliver(d.path(), "m", &file, json!([{"preset": "master", "target_lufs": -23}]));
    let f = &r["files"][0];
    assert!(f["checked"]["audio_tracks"] == 1 && f["notes"].to_string().contains("only the first"), "a sound track was dropped without a word: {f}");
}

#[test]
fn stopping_an_export_stops_its_encoder() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("m.mp4");
    movie(&file, 60);
    let out = d.path().join("out");
    let mut child = start("deliver", &d.path().join("job"), &json!({"file": file, "destination": out, "targets": ["youtube-4k"], "encoder": "software", "threads": 2}));
    let size = || fs::read_dir(&out).into_iter().flatten().flatten().find(|e| e.file_name().to_string_lossy().contains("-part")).map_or(0, |e| fs::metadata(e.path()).map_or(0, |m| m.len()));
    let begin = Instant::now();
    while size() == 0 && begin.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(100));
    }
    let pid = child.id();
    child.kill().unwrap();
    child.wait().unwrap();
    std::thread::sleep(Duration::from_secs(5));
    let list = |then: &str| {
        let ask = format!("Get-CimInstance Win32_Process -Filter \"ParentProcessId={pid} and Name='ffmpeg.exe'\" | ForEach-Object {{ $_.ProcessId; {then} }}");
        String::from_utf8_lossy(&Command::new("powershell").args(["-NoProfile", "-Command", &ask]).output().unwrap().stdout).trim().to_owned()
    };
    let left = list("");
    list("Stop-Process -Force -Id $_.ProcessId");
    assert!(left.is_empty(), "FFmpeg {left} was still encoding 5 seconds after the job was stopped");
}

#[test]
fn healthy_files_with_odd_lengths_are_not_refused() {
    let d = tempfile::tempdir().unwrap();
    let whole = d.path().join("whole.mp4");
    movie(&whole, 20);
    let from = |name: &str, before: &[&str], after: &[&str]| {
        let file = d.path().join(name);
        ffmpeg(&[before, &["-i", whole.to_str().unwrap()], after].concat(), &file);
        file
    };
    // Trimmed without re-encoding, so an edit list hides the start. A stream that starts late, and one that starts mid picture.
    for (file, seconds) in [(from("trimmed.mp4", &["-ss", "7.5"], &["-c", "copy"]), 12.5), (from("late.ts", &[], &["-c", "copy"]), 20.), (from("a.mkv", &[], &["-c", "copy"]), 20.)] {
        let name = file.file_name().unwrap().to_str().unwrap().to_owned();
        let r = deliver(d.path(), &name, &file, json!([small()]));
        assert_eq!((&r["complete"], &r["files"][0]["damaged_seconds"]), (&json!(true), &json!(0.0)), "{name}: {r}");
        assert!((r["files"][0]["checked"]["duration"].as_f64().unwrap() - seconds).abs() < 0.1, "{name}: {r}");
    }
    // Raw AAC holds no length, so FFmpeg guesses it from the size. Quiet parts make that guess wrong.
    let raw = d.path().join("guess.aac");
    ffmpeg(&["-f", "lavfi", "-i", "anoisesrc=d=60:r=48000:a=0.5,volume='if(lt(t,5),1,0)':eval=frame", "-c:a", "aac"], &raw);
    let guess: f64 = show(&raw)["format"]["duration"].as_str().unwrap().parse().unwrap();
    let r = deliver(d.path(), "raw", &raw, json!(["podcast"]));
    println!("60 s of raw AAC, guessed as {guess:.1} s");
    assert!((guess - 60.).abs() > 2., "the guess has to be wrong for this to test anything: {guess}");
    assert!((r["files"][0]["checked"]["duration"].as_f64().unwrap() - 60.).abs() < 0.2 && r["complete"] == true, "{r}");
}

#[test]
fn a_used_folder_and_strange_versions_are_safe() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("m.mp4");
    movie(&file, 1);
    // Someone's own file has the name of ours.
    fs::create_dir(d.path().join("job used")).unwrap();
    let mine = d.path().join("job used/progress.json");
    fs::write(&mine, "mine").unwrap();
    assert!(error(&deliver(d.path(), "used", &file, json!([small()]))).contains("already holds files"));
    assert_eq!(fs::read(&mine).unwrap(), b"mine");
    // A number we would never give is not ours. Our own last one leaves nowhere to go.
    let out = d.path().join("out v");
    fs::create_dir(&out).unwrap();
    fs::write(out.join("m_square_v4294967295.mp4"), "x").unwrap();
    assert_eq!(deliver(d.path(), "v", &file, json!([small()]))["version"], 1);
    fs::write(out.join("m_square_v9999.mp4"), "x").unwrap();
    let r = job("deliver", &d.path().join("full"), json!({"file": file, "destination": out, "targets": [small()]}));
    assert!(error(&r).contains("version numbers"), "{r}");
}
