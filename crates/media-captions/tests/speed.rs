//! Time on feature-length and far longer files. Prints numbers; fails only if time stops growing in step with size.
use media_captions::{fit, model::Format, read, video::Grid, write};
use serde_json::json;
use std::time::Instant;

#[test]
fn time_grows_in_step_with_length() {
    let text = |cues: usize| -> String {
        (0..cues).map(|n| {
            let t = n * 3600;
            let c = |t: usize| format!("{:02}:{:02}:{:02},{:03}", t / 3_600_000, t / 60_000 % 60, t / 1000 % 60, t % 1000);
            format!("{}\r\n{} --> {}\r\n<i>Caption {n}</i> has a normal sentence in it, long\r\nenough to be wrapped again when it is fitted.\r\n\r\n", n + 1, c(t), c(t + 3400))
        }).collect()
    };
    let rules = fit::Rules::parse(&json!({ "max_chars": 34 }), 42., 2.).unwrap();
    let mut each = Vec::new();
    for cues in [2_000, 60_000] {
        let source = text(cues);
        let mut best = [f64::MAX; 5];
        for _ in 0..3 {
            let mut lap = Vec::new();
            let mut time = |t: Instant| lap.push(t.elapsed().as_secs_f64() * 1000.);
            let t = Instant::now();
            let (mut track, report) = read::parse(&source, None).unwrap();
            time(t);
            assert_eq!(track.cues.len(), cues);
            assert!(report.bad.is_empty());
            for f in [Format::Srt, Format::Vtt, Format::Ass] {
                let t = Instant::now();
                assert!(write::text(&track, f).len() > source.len() / 2);
                time(t);
            }
            let t = Instant::now();
            fit::fit(&mut track, &rules, &Grid::new(24000, 1001), None, &mut Vec::new());
            time(t);
            best.iter_mut().zip(lap).for_each(|(b, l)| *b = b.min(l));
        }
        println!("{cues} cues, {} KB: read {:.2} ms, write srt {:.2} vtt {:.2} ass {:.2} ms, fit {:.2} ms", source.len() / 1024, best[0], best[1], best[2], best[3], best[4]);
        each.push(best.map(|b| b / cues as f64));
    }
    for (small, large) in each[0].iter().zip(each[1]) {
        assert!(large < small * 4., "time per caption grew from {small} to {large} ms");
    }
}
