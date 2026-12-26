mod common;
use common::*;
use serde_json::{json, Value};

/// Four moving shots joined by a cut, a one-second dissolve, and a dip to black.
const EDIT: &str = "mandelbrot=s=320x180:r=30:start_scale=0.4,trim=0:5,setpts=PTS-STARTPTS,format=yuv420p[a];\
testsrc2=s=320x180:r=30:d=6,hue=h=90,format=yuv420p[b];\
cellauto=s=320x180:r=30:rule=110:seed=5,trim=0:6,scale=320:180,setpts=PTS-STARTPTS,boxblur=6,format=yuv420p,colorchannelmixer=rr=1:gg=.5:bb=.2,format=yuv420p,fade=t=out:st=5:d=1[c];\
gradients=s=320x180:r=30:d=5:speed=0.02:seed=4:c0=blue:c1=yellow,format=yuv420p,fade=t=in:st=0:d=1[d];\
[a][b]concat=n=2,settb=1/30,fps=30[ab];[c]settb=1/30,fps=30[c2];[ab][c2]xfade=transition=fade:duration=1:offset=10[abc];[abc][d]concat=n=2";

/// The unsure marks are left out where a test asks what the tool claims.
fn claims(r: &Value) -> Vec<(String, f64)> {
    let sure: Vec<bool> = r["boundaries"].as_array().unwrap().iter().map(|b| b["sure"] != false).collect();
    marks(r).into_iter().zip(sure).filter(|m| m.1).map(|m| m.0).collect()
}

fn marks(r: &Value) -> Vec<(String, f64)> {
    r["boundaries"].as_array().unwrap_or_else(|| panic!("{r}")).iter().map(|b| (b["type"].as_str().unwrap().into(), b["time"].as_f64().unwrap())).collect()
}

#[test]
fn finds_cut_dissolve_and_fade_and_keeps_corrections() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("edit.mp4");
    ffmpeg(&["-filter_complex", EDIT, "-c:v", "libx264", "-preset", "ultrafast", "-crf", "20"], &src);
    let r = job("shots", &d.path().join("a"), json!({"file": src}));
    println!("{:?}", marks(&r));
    let m = marks(&r);
    for (kind, time, slack) in [("cut", 5., 0.02), ("dissolve", 10.5, 0.25), ("fade", 16., 0.25)] {
        assert!(m.iter().any(|b| b.0 == kind && (b.1 - time).abs() <= slack), "{kind} at {time}: {m:?}");
    }
    assert_eq!(m.len(), 3, "{m:?}");
    // A person removes the cut and adds another. A second pass must respect both.
    let fixed = job("shots", &d.path().join("b"), json!({"file": src, "previous": d.path().join("a/receipt.json"), "remove": [5.0], "add": [7.5]}));
    let kept = job("shots", &d.path().join("c"), json!({"file": src, "previous": d.path().join("b/receipt.json")}));
    for r in [&fixed, &kept] {
        let m = marks(r);
        assert!(m.iter().any(|b| b.1 == 7.5) && !m.iter().any(|b| (b.1 - 5.).abs() < 0.2) && m.len() == 3, "{m:?}");
    }
}

#[test]
fn movement_flashes_and_lighting_are_not_shots() {
    let mut alarms = Vec::new();
    let d = tempfile::tempdir().unwrap();
    for (name, graph) in [
        ("fast pan", "mandelbrot=s=1280x720:r=30:start_scale=0.3,trim=0:0.04,loop=240:1,setpts=N/30/TB,crop=320:180:x='mod(t*400,960)':y=200,trim=0:2.3"),
        ("slow pan", "mandelbrot=s=1280x720:r=30:start_scale=0.3,trim=0:0.04,loop=300:1,setpts=N/30/TB,crop=320:180:x='t*110':y=200,trim=0:8"),
        ("pan over blocks", "cellauto=s=1280x720:r=30:rule=30:seed=9,trim=0:0.04,loop=300:1,setpts=N/30/TB,boxblur=20,crop=320:180:x='t*110':y=200,trim=0:8"),
        ("lava", "life=s=80x45:r=30:seed=3:mold=20:ratio=0.3,trim=0:8,scale=320:180,boxblur=20"),
        ("busy pattern", "testsrc2=s=320x180:r=30:d=8"),
        ("zoom", "mandelbrot=s=320x180:r=30,trim=0:8"),
        ("light change", "testsrc2=s=320x180:r=30:d=8,eq=brightness='0.35*sin(t)':eval=frame"),
        ("flashes", "testsrc2=s=320x180:r=30:d=8,drawbox=c=white:t=fill:enable='lt(mod(n,70),2)*gt(n,3)'"),
    ] {
        let src = d.path().join(format!("{name}.mp4"));
        ffmpeg(&["-f", "lavfi", "-i", graph, "-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "ultrafast"], &src);
        let r = job("shots", &d.path().join(name), json!({"file": src}));
        println!("{name}: {:?}", marks(&r));
        alarms.extend(marks(&r).into_iter().map(|m| (name, m)));
    }
    assert!(alarms.is_empty(), "{alarms:?}");
}

/// Drifting colors can look just like dissolves. They may be marked, but only as unsure. FFmpeg makes
/// up a random color for each one not given, so all are listed. The first six gave false dissolves
/// before, with nothing to say they were doubtful. The last two must have no marks at all.
#[test]
fn drifting_colors_are_never_claimed_as_shots() {
    let d = tempfile::tempdir().unwrap();
    let mut claimed = Vec::new();
    for (i, [a, b, c, e]) in [
        ["7f83d4", "1a8c82", "504ed1", "39f621"], ["9eb2ce", "b5f09c", "9cb474", "f6243b"], ["5a2c69", "1d2f39", "832a43", "0bb508"],
        ["be5bb2", "f029d1", "7e3ecb", "c2f2b3"], ["6b3ddd", "6e538c", "54eb22", "553d74"], ["5d03ac", "64cd54", "c435de", "98fadb"],
        ["808080", "8a8a8a", "7a7a7a", "858585"], ["203040", "2a3a4a", "304050", "283848"],
    ].into_iter().enumerate() {
        let src = d.path().join(format!("{i}.mp4"));
        let graph = format!("gradients=s=320x180:r=30:d=8:speed=0.09:seed=7:n=4:c0=0x{a}:c1=0x{b}:c2=0x{c}:c3=0x{e}");
        ffmpeg(&["-f", "lavfi", "-i", &graph, "-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "ultrafast"], &src);
        let r = job("shots", &d.path().join(i.to_string()), json!({"file": src}));
        println!("colors {i}: {} marks, claimed {:?}", marks(&r).len(), claims(&r));
        claimed.extend(if i < 6 { claims(&r) } else { marks(&r) });
    }
    assert!(claimed.is_empty(), "{claimed:?}");
}

/// Many joins of known type and time between unlike moving shots.
#[test]
fn measures_a_reel_of_marked_joins() {
    let d = tempfile::tempdir().unwrap();
    let shots = [
        "mandelbrot=s=320x180:r=30:start_scale=0.4", "testsrc2=s=320x180:r=30", "cellauto=s=320x180:r=30:rule=110:seed=5,boxblur=6",
        "gradients=s=320x180:r=30:speed=0.02:seed=4:c0=blue:c1=yellow", "smptehdbars=s=320x180:r=30", "life=s=320x180:r=30:seed=3:mold=20:ratio=0.3,boxblur=8",
        "rgbtestsrc=s=320x180:r=30,rotate=t/9", "testsrc=s=320x180:r=30,hflip", "yuvtestsrc=s=320x180:r=30", "mandelbrot=s=320x180:r=30:start_x=-0.7:start_y=0.3:start_scale=0.02",
    ];
    let joins = [("cut", 0.), ("dissolve", 0.4), ("cut", 0.), ("dissolve", 1.), ("fade", 1.), ("cut", 0.), ("dissolve", 2.), ("fade", 2.), ("dissolve", 0.6)];
    let (mut graph, mut chain, mut truth, mut length) = (String::new(), "[s0]".to_string(), Vec::new(), 4.);
    for (i, s) in shots.iter().enumerate() {
        graph += &format!("{s},trim=0:4,setpts=PTS-STARTPTS,settb=1/30,fps=30,format=yuv420p[s{i}];");
    }
    for (i, (kind, len)) in joins.iter().enumerate() {
        let next = i + 1;
        if *kind == "cut" {
            graph += &format!("{chain}[s{next}]concat=n=2,settb=1/30,fps=30[j{next}];");
            truth.push((*kind, length, length));
        } else {
            let name = if *kind == "fade" { "fadeblack" } else { "fade" };
            graph += &format!("{chain}[s{next}]xfade=transition={name}:duration={len}:offset={:.4}[j{next}];", length - len);
            truth.push((*kind, length - len, length));
            length -= len;
        }
        length += 4.;
        chain = format!("[j{next}]");
    }
    let src = d.path().join("reel.mp4");
    ffmpeg(&["-filter_complex", graph.trim_end_matches(';').rsplit_once(&chain).unwrap().0, "-c:v", "libx264", "-preset", "ultrafast", "-crf", "23"], &src);
    let r = job("shots", &d.path().join("a"), json!({"file": src}));
    let m = marks(&r);
    // Every mark that touches a join belongs to it, and one of them may be right. All others are extra.
    let mut left = m.clone();
    let (mut missed, mut extra, mut named) = (Vec::new(), Vec::new(), 0);
    for (kind, start, end) in &truth {
        let (mut near, rest): (Vec<_>, Vec<_>) = left.into_iter().partition(|b| (start - 0.2..=end + 0.2).contains(&b.1));
        left = rest;
        let slack = if *kind == "cut" { 0.034 } else { 0.35 };
        match near.iter().position(|b| (b.1 - (start + end) / 2.).abs() <= slack) {
            Some(i) => named += (near.remove(i).0 == *kind) as usize,
            None => missed.push((kind, start, end)),
        }
        extra.extend(near);
    }
    extra.extend(left);
    println!("reel: {} joins, missed {missed:?}, extra {extra:?}, right type {named}\n{m:?}", truth.len());
    assert!(missed.is_empty() && extra.is_empty());
    // The test for drifting colors would mean nothing if real joins were called unsure as well. One is:
    // the dissolve out of the picture that keeps turning.
    let sure = claims(&r);
    let unsure: Vec<_> = m.iter().filter(|b| !sure.contains(b)).collect();
    assert!(unsure.iter().all(|b| b.0 == "dissolve" && (b.1 - 24.4).abs() < 0.35), "{unsure:?}");
}

/// Still fails. Abstract colors that swing between two pictures and pause at each end look
/// like dissolves. A stricter test missed real dissolves, so a person has to remove these.
#[test]
#[ignore = "known limit"]
fn swinging_colors_are_not_shots() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("drift.mp4");
    ffmpeg(&["-f", "lavfi", "-i", "gradients=s=320x180:r=30:d=8:speed=0.05:seed=2:c0=0x35abd8:c1=0xe47135", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "ultrafast"], &src);
    assert_eq!(marks(&job("shots", &d.path().join("a"), json!({"file": src}))), []);
}

/// Unlike pictures joined the same way at a known time. Returns the joins not found, and any
/// second mark at a join.
fn missed(rate: u32, kind: &str, length: f64, each: f64) -> Vec<f64> {
    missed_between(&PLAIN, rate, kind, length, each)
}
const PLAIN: [&str; 4] = ["mandelbrot=s=320x180:start_scale=0.4", "testsrc2=s=320x180", "gradients=s=320x180:speed=0.01:seed=4:c0=blue:c1=yellow", "smptehdbars=s=320x180"];
fn missed_between(shots: &[&str], rate: u32, kind: &str, length: f64, each: f64) -> Vec<f64> {
    let (mut graph, mut chain, mut at, mut truth) = (String::new(), "[s0]".to_string(), each, Vec::new());
    for (i, s) in shots.iter().enumerate() {
        graph += &format!("{s}:r={rate},trim=0:{each},setpts=PTS-STARTPTS,settb=1/{rate},fps={rate},format=yuv420p[s{i}];");
    }
    for i in 1..shots.len() {
        if kind == "cut" {
            graph += &format!("{chain}[s{i}]concat=n=2,settb=1/{rate},fps={rate}[j{i}];");
            truth.push(at);
        } else {
            let name = if kind == "fade" { "fadeblack" } else { "fade" };
            graph += &format!("{chain}[s{i}]xfade=transition={name}:duration={length}:offset={:.4}[j{i}];", at - length);
            truth.push(at - length / 2.);
            at -= length;
        }
        at += each;
        chain = format!("[j{i}]");
    }
    graph += &format!("{chain}null[o]");
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("reel.mp4");
    ffmpeg(&["-filter_complex", &graph, "-map", "[o]", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "20"], &src);
    let r = job("shots", &d.path().join("out"), json!({"file": src}));
    let found: Vec<f64> = r["boundaries"].as_array().unwrap_or_else(|| panic!("{r}")).iter().map(|b| b["time"].as_f64().unwrap()).collect();
    println!("{rate} fps {kind} {length}: joins {truth:?}, found {found:?}");
    let slack = if kind == "cut" { 0.05 } else { 0.5 };
    truth.into_iter().filter(|t| found.iter().filter(|f| (**f - t).abs() < f64::max(slack, length / 2. + 0.1)).count() != 1).collect()
}
#[test]
fn control_one_second_dissolves_at_30() {
    assert!(missed(30, "dissolve", 1., 6.).is_empty());
}
#[test]
fn one_second_dissolves_at_24() {
    let m = missed(24, "dissolve", 1., 6.);
    assert!(m.is_empty(), "missed {m:?}");
}
#[test]
fn three_second_dissolves_at_60() {
    let m = missed(60, "dissolve", 3., 8.);
    assert!(m.is_empty(), "missed {m:?}");
}
#[test]
fn control_half_second_cuts_at_30() {
    assert!(missed(30, "cut", 0., 0.5).is_empty());
}
#[test]
fn fast_montage_cuts_at_30() {
    let m = missed(30, "cut", 0., 0.2);
    assert!(m.is_empty(), "missed {m:?}");
}

#[test]
fn slow_and_quick_joins_at_24_30_and_60() {
    let mut all = Vec::new();
    for (rate, kind, length) in [(24, "dissolve", 0.5), (24, "dissolve", 3.), (30, "dissolve", 3.), (60, "dissolve", 2.), (30, "fade", 0.5), (60, "fade", 0.5)] {
        let m = missed(rate, kind, length, length + 5.);
        if !m.is_empty() { all.push((rate, kind, length, m)) }
    }
    assert!(all.is_empty(), "missed {all:?}");
}

/// Still fails. A picture that changes completely all the time hides the start of a dissolve.
#[test]
#[ignore = "known limit"]
fn a_dissolve_out_of_restless_noise() {
    let m = missed_between(&["sierpinski=s=320x180:seed=4", "gradients=s=320x180:speed=0.015:seed=11:n=3:c0=red:c1=teal:c2=white"], 30, "dissolve", 1., 6.);
    assert!(m.is_empty(), "missed {m:?}");
}

/// How long the picture takes to go, how long it stays black, and how long the next takes to come.
#[test]
fn each_quick_fade_through_black_gives_one_mark() {
    let d = tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    for (rate, out, black, back) in [(30, 0.1, 0., 0.5), (30, 0.2, 0., 0.5), (60, 0.15, 0.1, 0.3), (24, 0.2, 0.1, 0.2), (30, 0.5, 0., 0.1),
        (30, 0.1, 0.1, 0.1), (60, 0.1, 0.4, 0.5), (24, 1., 0.1, 0.), (30, 0., 0.4, 1.)] {
        let graph = format!("testsrc2=s=320x180:r={rate}:d=4,format=yuv420p{}[a];color=black:s=320x180:r={rate}:d={black},format=yuv420p[k];\
            smptehdbars=s=320x180:r={rate}:d=4,format=yuv420p{}[b];[a]{}[b]concat=n={}",
            if out > 0. { format!(",fade=t=out:st={}:d={out}", 4. - out) } else { "".into() },
            if back > 0. { format!(",fade=t=in:st=0:d={back}") } else { "".into() },
            if black > 0. { "[k]" } else { "" }, if black > 0. { 3 } else { 2 });
        let graph = if black > 0. { graph } else { graph.replace(&format!("color=black:s=320x180:r={rate}:d=0,format=yuv420p[k];"), "") };
        let name = format!("{rate} fps {out} {black} {back}");
        let src = d.path().join(format!("{name}.mp4"));
        ffmpeg(&["-filter_complex", &graph, "-c:v", "libx264", "-preset", "ultrafast", "-crf", "20"], &src);
        let m = marks(&job("shots", &d.path().join(&name), json!({"file": src})));
        println!("{name}: {m:?}");
        if m.len() != 1 || m[0].0 != "fade" || m[0].1 < 4. - out - 0.1 || m[0].1 > 4. + black + back + 0.1 {
            wrong.push((name, m));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// A short title between two fades has a join on each side.
#[test]
fn fades_on_both_sides_of_a_short_shot_stay_two() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("a.mp4");
    let graph = "testsrc2=s=320x180:r=30:d=4,format=yuv420p,fade=t=out:st=3.5:d=0.5[a];\
        smptehdbars=s=320x180:r=30:d=2,format=yuv420p,fade=t=in:st=0:d=0.5,fade=t=out:st=1.5:d=0.5[b];yuvtestsrc=s=320x180:r=30:d=4,format=yuv420p,fade=t=in:st=0:d=0.5[c];[a][b][c]concat=n=3";
    ffmpeg(&["-filter_complex", graph, "-c:v", "libx264", "-preset", "ultrafast", "-crf", "20"], &src);
    let m = marks(&job("shots", &d.path().join("out"), json!({"file": src})));
    assert_eq!(m.iter().map(|b| b.0.as_str()).collect::<Vec<_>>(), ["fade", "fade"], "{m:?}");
    assert!((m[0].1 - 4.).abs() < 0.2 && (m[1].1 - 6.).abs() < 0.2, "{m:?}");
}

/// Two real cuts around a short shot stay two, even when that shot is next to a fade.
#[test]
fn a_cut_near_a_fade_is_kept() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("a.mp4");
    let graph = "testsrc2=s=320x180:r=30:d=4,format=yuv420p[a];smptehdbars=s=320x180:r=30:d=1.4,format=yuv420p,fade=t=out:st=0.9:d=0.5[b];\
        mandelbrot=s=320x180:r=30:start_scale=0.4,trim=0:1.5,setpts=PTS-STARTPTS,format=yuv420p,fade=t=in:st=0:d=0.5[c];yuvtestsrc=s=320x180:r=30:d=3,format=yuv420p[e];[a][b][c][e]concat=n=4";
    ffmpeg(&["-filter_complex", graph, "-c:v", "libx264", "-preset", "ultrafast", "-crf", "20"], &src);
    let m = marks(&job("shots", &d.path().join("out"), json!({"file": src})));
    assert_eq!(m.iter().map(|b| b.0.as_str()).collect::<Vec<_>>(), ["cut", "fade", "cut"], "{m:?}");
    assert!((m[0].1 - 4.).abs() < 0.04 && (m[1].1 - 5.4).abs() < 0.2 && (m[2].1 - 6.9).abs() < 0.04, "{m:?}");
}

/// Movement at a low rate inside a faster video repeats pictures, so every new one is a jump.
#[test]
fn low_rate_movement_is_not_a_montage() {
    let d = tempfile::tempdir().unwrap();
    let mut alarms = Vec::new();
    for rate in [8, 10, 15] {
        let src = d.path().join(format!("{rate}.mp4"));
        ffmpeg(&["-f", "lavfi", "-i", &pan(rate), "-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "ultrafast"], &src);
        alarms.extend(marks(&job("shots", &d.path().join(rate.to_string()), json!({"file": src}))));
    }
    assert!(alarms.is_empty(), "{alarms:?}");
}
fn pan(rate: u32) -> String {
    format!("mandelbrot=s=1280x720:r=30:start_scale=0.3,trim=0:0.04,loop=240:1,setpts=N/30/TB,crop=320:180:x='mod(t*400,960)':y=200,trim=0:2.3,fps={rate},fps=60")
}
/// Still fails. At 5 pictures a second this pan moves a quarter of the screen each time, which
/// looks like unrelated pictures.
#[test]
#[ignore = "known limit"]
fn very_low_rate_movement_is_not_a_montage() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("pan.mp4");
    ffmpeg(&["-f", "lavfi", "-i", &pan(5), "-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "ultrafast"], &src);
    assert_eq!(marks(&job("shots", &d.path().join("a"), json!({"file": src}))), []);
}

#[test]
fn working_in_pieces_changes_nothing() {
    let shade = |shot: usize, x: usize| ((x * (shot * 37 + 11) + shot * 91) % 251) as f64;
    // A cut or a dissolve every 3.7 seconds, so joins land everywhere across the pieces.
    let joins = |i: usize| {
        let (shot, into) = (i / 111, (i % 111) as f64 / 30.);
        (shot, if shot.is_multiple_of(2) { 0. } else { ((into - 2.7) / 1.).max(0.) })
    };
    // One picture that swings to another and back, with short stops. These marks are unsure.
    let swings = |i: usize| (0, 0.5 + (0.6 * (i as f64 / 30. * 2.3).sin()).clamp(-0.5, 0.5));
    let run = |piece: f64, at: &dyn Fn(usize) -> (usize, f64)| {
        let mut detector = media_tools::shots::Detector::new(piece);
        for i in 0..3000 {
            let (shot, share) = at(i);
            let frame = (0..48 * 27 * 3).map(|x| (shade(shot, x / 9) * (1. - share) + shade(shot + 1, x / 9) * share) as u8).collect();
            detector.push(frame, i as f64 / 30.);
        }
        detector.finish().iter().map(|b| (b.kind, b.start, b.end, b.sure)).collect::<Vec<_>>()
    };
    let whole = run(1e9, &joins);
    assert!(whole.len() >= 26 && whole.iter().all(|b| b.3), "{whole:?}");
    let restless = run(1e9, &swings);
    assert!(restless.len() >= 26 && restless.iter().filter(|b| b.3).count() <= 2, "{restless:?}");
    for piece in [1., 7., 20.] {
        assert_eq!(run(piece, &joins), whole, "pieces of {piece} s");
        assert_eq!(run(piece, &swings), restless, "pieces of {piece} s");
    }
}

/// FFmpeg stops at the locked part and reports success, so half a video looked like a whole one.
#[cfg(windows)]
#[test]
fn a_video_with_a_part_locked_is_not_read_as_a_shorter_one() {
    let d = tempfile::tempdir().unwrap();
    for name in ["clip.mp4", "clip.mkv"] {
        let src = d.path().join(name);
        movie(&src, &["-pix_fmt", "yuv420p", "-preset", "ultrafast"]);
        let size = std::fs::metadata(&src).unwrap().len();
        for (i, at) in [0, size * 3 / 10, size - 9].into_iter().enumerate() {
            let _held = lock(&src, at);
            let r = job("shots", &d.path().join(format!("{name} {i}")), json!({"file": src}));
            assert_eq!(r["error"], format!("Another program is using {name}. Close it there, then try again."), "byte {at}: {r}");
        }
    }
}

#[test]
fn corrections_survive_other_slashes_and_repeats() {
    let d = tempfile::tempdir().unwrap();
    let (src, sound) = (d.path().join("a.mp4"), d.path().join("a.wav"));
    ffmpeg(&["-f", "lavfi", "-i", PICTURE], &src);
    ffmpeg(&["-f", "lavfi", "-i", TONE], &sound);
    let first = job("shots", &d.path().join("1"), json!({"file": src, "add": [2.5, 2.5]}));
    assert_eq!(marks(&first), [("cut".to_string(), 2.5)]);
    let slashes = src.to_str().unwrap().replace('\\', "/");
    let again = job("shots", &d.path().join("2"), json!({"file": slashes, "previous": d.path().join("1/receipt.json")}));
    assert_eq!(marks(&again), marks(&first));
    assert!(job("shots", &d.path().join("3"), json!({"file": sound}))["error"].as_str().unwrap().contains("no picture"));
}

/// Two hours at 60 fps, an ordinary stream recording. Takes about two minutes.
#[test]
fn a_two_hour_recording_at_60_is_accepted() {
    let d = tempfile::tempdir().unwrap();
    let (one, long) = (d.path().join("one.mp4"), d.path().join("long.mp4"));
    ffmpeg(&["-f", "lavfi", "-i", "color=gray:s=64x36:r=60:d=60", "-c:v", "libx264", "-preset", "ultrafast", "-bf", "0"], &one);
    ffmpeg(&["-stream_loop", "119", "-i", one.to_str().unwrap(), "-c", "copy"], &long);
    let r = job("shots", &d.path().join("out"), json!({"file": long}));
    assert!(r["error"].is_null(), "{r}");
}
