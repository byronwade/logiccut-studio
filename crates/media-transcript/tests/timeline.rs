//! Times and frame numbers, checked against decoded pictures that carry their own number.
mod common;
use common::*;
use serde_json::{json, Value};

#[test]
fn a_found_word_seeks_the_frame_on_screen() {
    let dir = tempfile::tempdir().unwrap();
    let engine = beep_engine();
    let env = [("LOGICCUT_SPEECH_ENGINE", text(&engine))];
    // name, rate, video filter, delay of the sound, sound filter, steady rate expected
    let gap = "aselect='not(between(t,2.2,3.4))'";
    let cases = [
        ("film.mp4", "24000/1001", "", 0., "anull", true),
        ("ntsc.mp4", "30000/1001", "", 0., "anull", true),
        ("ntsc.mkv", "30000/1001", "", 0., "anull", true),
        ("sixty.mp4", "60", "", 0., "anull", true),
        ("late.mp4", "25", "", 0.73, "anull", true),
        ("late.mkv", "30000/1001", "", 0.73, "anull", true),
        ("offset.ts", "30000/1001", "", 0., "anull", true),
        ("late.ts", "25", "", 0.73, "anull", true),
        ("gap.mkv", "30", "", 0., gap, true),
        ("uneven.mp4", "60", "select='not(eq(mod(n,7),3))*not(between(n,200,230))',", 0., "anull", false),
        ("uneven.mkv", "60", "select='not(eq(mod(n,7),3))*not(between(n,200,230))',", 0.2, "anull", false),
    ];
    for (name, rate, filter, delay, sound, steady) in cases {
        let video = dir.path().join(name);
        let picture = format!("color=s=128x16:r={rate}:d=12");
        let codec = if name.ends_with("mkv") { "pcm_s16le" } else { "aac" };
        ffmpeg(&[
            "-f", "lavfi", "-i", &picture, "-itsoffset", &delay.to_string(),
            "-f", "lavfi", "-i", "aevalsrc='0.5*sin(2*PI*700*t)*lt(mod(t*1.13+0.4,2.3),0.3)*gt(t,0.3)':s=48000:d=11",
            "-vf", &format!("{filter}{NUMBERED}"), "-af", sound, "-fps_mode", "vfr",
            "-c:v", "libx264", "-crf", "8", "-c:a", codec, text(&video),
        ]);
        let frames = drawn_frames(&video);
        // The beeps were placed relative to the first picture, wherever the file puts that.
        let delay = delay + frames[0].0;
        let expected: Vec<f64> = (1..=5).map(|k| (k as f64 * 2.3 - 0.4) / 1.13 + delay).filter(|t| *t < 11. + delay).collect();
        let result = run("transcribe", &dir.path().join(format!("{name}-job")), &json!({ "source": video }), &env).unwrap();
        let transcript: Value = serde_json::from_slice(&std::fs::read(result["transcript"].as_str().unwrap()).unwrap()).unwrap();
        assert_eq!(transcript["video"]["times"].is_null(), steady, "{name}");
        let config = json!({ "transcripts": [result["transcript"]], "query": "beep" });
        let found = run("search", &dir.path().join(format!("{name}-search")), &config, &[]).unwrap();
        let hits = found["hits"].as_array().unwrap();
        assert_eq!(hits.len(), expected.len(), "{name} {hits:?}");
        let mut worst: f64 = 0.;
        for (hit, truth) in hits.iter().zip(&expected) {
            let start = hit["start"].as_f64().unwrap();
            worst = worst.max((start - truth).abs());
            let frame = &hit["frame"];
            assert_eq!(frame["number"], on_screen(&frames, start), "{name} at {start}");
            assert_eq!(frame["number"], on_screen(&frames, frame["seek"].as_f64().unwrap()), "{name} seek at {start}");
        }
        assert!(worst < 0.01, "{name}: beeps are {worst} s off");
        println!("{name}: {} beeps, worst time error {:.1} ms, every frame right", hits.len(), worst * 1000.);
    }
}
