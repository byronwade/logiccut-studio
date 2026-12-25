//! Words, phrases and near matches, ranking and speed.
use media_transcript::{clock::Clock, search::{Index, Kind}, Transcript, Word};
use std::time::Instant;

fn transcript(text: &str) -> Transcript {
    let words = text.split_whitespace().enumerate().map(|(i, w)| Word {
        text: w.into(), start: i as f64 * 0.4, end: i as f64 * 0.4 + 0.3, confidence: 0.9,
    }).collect();
    Transcript { words, video: Some(Clock { rate: [30000, 1001], first: 0., times: None }), ..Default::default() }
}

const TEXT: &str = "Check the camera, then check the cameras again. Don't move the camrea while cutting. \
    We cut the wood on a live stream last week. The livestream was fine; the live audio stream was not. \
    A well-known café in Zürich serves 25 cakes. The carpet and the scar are not a car. Our care team is caring.";

fn texts(index: &Index, query: &str, exact: bool) -> Vec<(String, Kind)> {
    index.search(query, exact, 50).unwrap().hits.into_iter().map(|h| (h.text, h.kind)).collect()
}

#[test]
fn words_phrases_and_near_matches() {
    let index = Index::new(vec![transcript(TEXT)]);
    let own = |list: &[(&str, Kind)]| list.iter().map(|(t, k)| (t.to_string(), *k)).collect::<Vec<_>>();
    use Kind::*;
    for (query, exact, expected) in [
        ("camera", false, vec![("camera,", Exact), ("cameras", Form), ("camrea", Near)]),
        ("CAMERA", true, vec![("camera,", Exact)]),
        ("\"camera\"", false, vec![("camera,", Exact)]),
        ("cut", false, vec![("cut", Exact), ("cutting.", Form)]),
        ("check the camera", false, vec![("Check the camera,", Exact), ("check the cameras", Form)]),
        ("check the camera", true, vec![("Check the camera,", Exact)]),
        ("the camera check", true, vec![]),
        ("live stream", false, vec![("live stream", Exact), ("livestream", Form), ("live audio stream", Near)]),
        ("livestream", false, vec![("livestream", Exact), ("live stream", Form)]),
        ("live stream", true, vec![("live stream", Exact)]),
        ("dont", false, vec![("Don't", Exact)]),
        ("don\u{2019}t move", true, vec![("Don't move", Exact)]),
        ("well known", true, vec![("well-known", Exact)]),
        ("known cafe", false, vec![("well-known café", Near)]),
        ("zurich", false, vec![("Zürich", Near)]),
        ("25", false, vec![("25", Exact)]),
        ("26", false, vec![]),
        // Controls: short words must not drag in lookalikes.
        ("car", false, vec![("car.", Exact)]),
        ("care", false, vec![("care", Exact), ("caring.", Form)]),
        ("carrot", false, vec![]),
        ("we cut some wood", false, vec![("We cut the wood", Near)]),
        ("elephant", false, vec![]),
    ] {
        assert_eq!(texts(&index, query, exact), own(&expected), "{query}");
    }
    // A missing word: "cut wood last" was never said, "wood on a live" with a word dropped was.
    assert_eq!(texts(&index, "wood on live stream", false), own(&[("wood on a live stream", Near)]));
    assert_eq!(texts(&index, "cut the old wood", false), own(&[("cut the wood", Near)]));
    for empty in ["", "  ", "?!"] {
        assert!(index.search(empty, false, 5).is_err());
    }
}

#[test]
fn highlights_name_the_exact_words_and_frame() {
    let index = Index::new(vec![transcript("nothing here"), transcript(TEXT), transcript("audio")]);
    let found = index.search("live stream", false, 50).unwrap();
    assert_eq!((found.total, found.exact), (3, 1));
    let spoken: Vec<&str> = TEXT.split_whitespace().collect();
    for hit in &found.hits {
        assert_eq!(hit.transcript, 1);
        assert_eq!(spoken[hit.words[0]..hit.words[1]].join(" "), hit.text);
        assert_eq!(hit.start, hit.words[0] as f64 * 0.4);
        // 30000/1001 frames a second, worked out with whole numbers.
        assert_eq!(hit.frame.unwrap().number, hit.words[0] as u64 * 4 * 30000 / 10010);
    }
    let loose = &found.hits[2];
    assert_eq!(loose.highlight, [loose.words[0], loose.words[0] + 2], "the word in between is not highlighted");
    // Nothing matches across the end of one transcript and the start of the next.
    assert_eq!(index.search("here check", false, 5).unwrap().total, 0);
    assert_eq!(index.search("the", false, 2).unwrap().hits.len(), 2);
    let japanese = Index::new(vec![transcript("今日は 動画 を 編集 します")]);
    assert_eq!(japanese.search("動画を編集", true, 5).unwrap().hits[0].words, [1, 4]);
}

/// 100 hours at 150 words a minute, with word frequencies shaped like real speech.
#[test]
fn a_hundred_hours_search_at_once() {
    const WORDS: usize = 900_000;
    const DISTINCT: usize = 40_000;
    let mut seed = 7u64;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut vocabulary: Vec<String> = ["the", "and", "you", "that", "camera", "lantern", "microphone"].map(String::from).into();
    while vocabulary.len() < DISTINCT {
        let syllables = 1 + random() % 4;
        vocabulary.push((0..syllables).map(|_| {
            let (a, b) = (b"bcdfghklmnprstvw"[random() as usize % 16], b"aeiou"[random() as usize % 5]);
            let end = ["", "n", "r", "s", "t", "l"][random() as usize % 6];
            format!("{}{}{end}", a as char, b as char)
        }).collect());
    }
    let words: Vec<Word> = (0..WORDS).map(|i| {
        let share = (random() % 1_000_000) as f64 / 1e6;
        let rank = (DISTINCT as f64).powf(share) as usize - 1;
        Word { text: vocabulary[rank].clone(), start: i as f64 * 0.4, end: i as f64 * 0.4 + 0.35, confidence: 0.9 }
    }).collect();
    let spoken = |at: usize, n: usize| words[at..at + n].iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
    let queries = [
        ("very common word", "the".to_string()), ("ordinary word", "microphone".into()), ("typo", "micorphone".into()),
        ("common phrase", "the and you".into()), ("8-word phrase", spoken(700_000, 8)),
        ("16 common words", "the and you that the and you that the and you that the and you that".into()),
        ("not there", "xylophonically".into()),
    ];
    let transcript = Transcript { words, video: Some(Clock { rate: [60000, 1001], first: 0., times: None }), ..Default::default() };

    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), serde_json::to_vec(&transcript).unwrap()).unwrap();
    let clock = Instant::now();
    let loaded = Transcript::load(file.path()).unwrap();
    let load = clock.elapsed();
    let clock = Instant::now();
    let index = Index::new(vec![loaded]);
    println!("load {} MB {load:?}, build index {:?}", file.path().metadata().unwrap().len() / 1_000_000, clock.elapsed());
    for (name, query) in &queries {
        let mut times: Vec<_> = (0..20).map(|_| {
            let clock = Instant::now();
            index.search(query, false, 50).unwrap();
            clock.elapsed()
        }).collect();
        times.sort();
        let found = index.search(query, false, 50).unwrap();
        println!("{name}: {} found, middle {:?}, slowest {:?}", found.total, times[10], times[19]);
        assert!(times[10].as_millis() < 100, "{name} is too slow to feel instant");
    }
    let phrase = index.search(&queries[4].1, false, 50).unwrap();
    assert!(phrase.hits.iter().any(|h| h.words == [700_000, 700_008] && h.kind == Kind::Exact));
}
