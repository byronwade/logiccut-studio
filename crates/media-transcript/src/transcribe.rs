//! Transcribe a recording part by part. Each finished part is saved, so a stopped job
//! picks up where it left off when it runs again.
use crate::{
    audio::{write_wav, Reader, RATE},
    clock,
    engine::{Choice, Engine},
    save, timing, Segment, Transcript, Word,
};
use media_core::{ff, local_path, media_file, number, round, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Instant,
};

/// Samples [from, to) of the recording and the phrases heard there, in recording time.
#[derive(Serialize, Deserialize)]
struct Part {
    from: usize,
    to: usize,
    language: Option<String>,
    engine: String,
    phrases: Vec<Vec<Word>>,
    /// Which of the part's words, counted through all its phrases, have doubtful times.
    uncertain: Vec<usize>,
    /// Sound like speech without words, in recording time.
    missed: Vec<[f64; 2]>,
    /// Where the background is nearly as loud as the voice, in recording time.
    noisy: Vec<[f64; 2]>,
}

const SHORTEST_MISS: f64 = 0.5;
/// How many stretches without words are listened to again in one part, and how many may give nothing
/// in a row before the rest are left. Each can take over ten seconds.
const SECOND_LISTENS: usize = 8;
const IN_VAIN: usize = 3;
/// Seconds of known words on each side that help the engine with a stretch it cannot hear alone.
const CONTEXT: f64 = 3.;
/// Seconds from which a stretch is first heard without the words around it.
const LONG: f64 = 8.;
/// Text from a second try at the same sound counts only when the engine is fairly sure of it.
/// On test clips real phrases scored 0.79 or more, and wrong ones up to 0.65. This does not stop an
/// engine that loops: faster-whisper must keep its own retries, or it repeats a made-up line and is sure of it.
const SURE: f64 = 0.7;
/// Seconds past its normal length after which a word cannot be trusted to fill its place, however sure
/// the engine is. A clear "last" once ran for 3.4 seconds over nine lost words.
const TOO_LONG: f64 = 1.;

/// Take over a folder for this job. It must be empty or hold this same job's unfinished work,
/// so nothing that belongs to the person can be overwritten. The job owns it until the file closes.
fn claim(output: &Path, source: &Path, identity: &Value) -> Result<File> {
    let real = |p: &Path| std::fs::canonicalize(p).map_err(|e| format!("Cannot open {}: {e}", p.display()));
    if real(source)?.starts_with(real(output)?) {
        return Err("The recording is inside the job folder. Choose a new, empty folder for the result.".into());
    }
    let fail = |e: std::io::Error| format!("Cannot write in the job folder: {e}");
    let file = output.join("lock");
    let busy = "This job is already running";
    if File::open(&file).is_ok_and(|f| matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock))) {
        return Err(busy.into());
    }
    // After a power cut job.json can be there without its content.
    let blank = || first_moment(&output.join("job.json"), identity);
    match same_job(output, identity) {
        Some(true) => {}
        Some(false) if !blank() => return Err(format!("The unfinished work in this folder {OTHER_JOB}")),
        _ => for entry in std::fs::read_dir(output).map_err(fail)? {
            if !first_moment(&entry.map_err(fail)?.path(), identity) {
                return Err("This folder already holds other files. Choose a new, empty folder for the result.".into());
            }
        },
    }
    let lock = OpenOptions::new().write(true).create(true).truncate(false).open(&file).map_err(fail)?;
    lock.try_lock().map_err(|_| busy)?;
    let found = same_job(output, identity);
    if found.is_none() || found == Some(false) && blank() {
        save(&output.join("job.json"), identity)?;
    }
    std::fs::create_dir_all(output.join("parts")).map_err(fail)?;
    Ok(lock)
}

const OTHER_JOB: &str = "belongs to a different recording or different settings. Start a new job.";

/// Whether a folder holds this same job. None if it holds no job.
fn same_job(folder: &Path, identity: &Value) -> Option<bool> {
    let data = std::fs::read(folder.join("job.json")).ok()?;
    Some(serde_json::from_slice::<Value>(&data).is_ok_and(|v| v == *identity))
}

/// Whether a file is what this job leaves when it is stopped in its first moment: an empty lock,
/// as much of its own job.tmp or job.json as was written, or an empty parts folder beside job.json.
/// After a power cut the rest of a file can be zeros. Saved parts are not taken over then: nothing
/// shows which job they are from.
fn first_moment(file: &Path, identity: &Value) -> bool {
    let empty = |p: &Path| std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() == 0);
    match file.file_name().and_then(|n| n.to_str()) {
        Some("lock") => empty(file),
        Some("parts") => file.with_file_name("job.json").is_file() && std::fs::read_dir(file).is_ok_and(|mut d| d.next().is_none()),
        Some("job.tmp" | "job.json") => {
            let whole = identity.to_string().into_bytes();
            empty(&file.with_file_name("lock"))
                && std::fs::metadata(file).is_ok_and(|m| m.is_file() && m.len() <= whole.len() as u64)
                && std::fs::read(file).is_ok_and(|d| {
                    let written = d.iter().rposition(|b| *b != 0).map_or(0, |i| i + 1);
                    whole.starts_with(&d[..written])
                })
        }
        _ => false,
    }
}

/// A fingerprint of 16 pieces spread over the file. A file can change and keep its size and date.
fn sample(file: &Path, size: u64) -> std::io::Result<String> {
    const PIECE: u64 = 1 << 16;
    let mut file = File::open(file)?;
    let mut hash = 0xcbf2_9ce4_8422_2325u64; // FNV-1a
    for i in 0..16 {
        file.seek(SeekFrom::Start(size.saturating_sub(PIECE) / 15 * i))?;
        let mut data = Vec::new();
        (&mut file).take(PIECE).read_to_end(&mut data)?;
        hash = data.iter().fold(hash, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3));
    }
    Ok(format!("{hash:016x}"))
}

/// Drop empty entries, and give marks without letters or digits to the word before them.
fn tidy(heard: Vec<Word>) -> Vec<Word> {
    let mut words: Vec<Word> = Vec::new();
    for mut word in heard {
        word.text = word.text.trim().into();
        if word.text.contains(char::is_alphanumeric) {
            words.push(word);
        } else if let Some(last) = words.last_mut().filter(|_| !word.text.is_empty() && word.end > word.start) {
            last.text += &word.text;
            last.end = last.end.max(word.end);
        }
    }
    words
}

/// The parts of `voices` that no word covers. Word edges are not exact, so allow them some room.
fn without_words(voices: &[[f64; 2]], words: &[Word]) -> Vec<[f64; 2]> {
    const ROOM: f64 = 0.15;
    let mut covered: Vec<[f64; 2]> = words.iter().map(|w| [w.start - ROOM, w.end + ROOM]).collect();
    covered.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut missed = Vec::new();
    for voice in voices {
        let mut from = voice[0];
        for word in &covered {
            if word[0].min(voice[1]) - from >= SHORTEST_MISS {
                missed.push([from, word[0].min(voice[1])]);
            }
            from = from.max(word[1]);
        }
        if voice[1] - from >= SHORTEST_MISS {
            missed.push([from, voice[1]]);
        }
    }
    missed
}

/// The whole space between two words around each place without words, the ones with most voice first.
fn gaps(missed: &[[f64; 2]], words: &[Word], length: f64) -> Vec<[f64; 2]> {
    let mut gaps: Vec<([f64; 2], f64)> = Vec::new();
    for m in missed {
        let middle = (m[0] + m[1]) / 2.;
        let from = words.iter().filter(|w| w.start < middle).map(|w| w.end.min(m[0])).fold(0., f64::max);
        let to = words.iter().filter(|w| w.start >= middle).map(|w| w.start.max(m[1])).fold(length, f64::min);
        match gaps.last_mut() {
            Some(last) if last.0[0] == from => last.1 += m[1] - m[0],
            _ => gaps.push(([from, to], m[1] - m[0])),
        }
    }
    gaps.sort_by(|a, b| b.1.total_cmp(&a.1));
    gaps.into_iter().map(|g| g.0).collect()
}

/// A word, and whether its times are doubtful.
type Phrases = Vec<Vec<(Word, bool)>>;

fn sure(words: &[Word]) -> bool {
    words.iter().map(|w| w.confidence).sum::<f64>() / words.len() as f64 >= SURE
}

fn plain(word: &Word) -> String {
    word.text.to_lowercase().replace(|c: char| !c.is_alphanumeric(), "")
}

/// Which words belong to a line that the engine is stuck on: the same three words, three times or
/// more. It does that where nobody speaks, and is sure of it. Five words are enough if it says them
/// twice and was unsure once: then it repeats its own guess. A speaker's second take is clear twice.
fn stuck(words: &[Word]) -> Vec<bool> {
    let plain: Vec<String> = words.iter().map(plain).collect();
    let mut stuck = vec![false; words.len()];
    for (length, times) in [(3, 3), (5, 2)] {
        for i in 0..(words.len() + 1).saturating_sub(length) {
            let same: Vec<usize> = (0..=words.len() - length).filter(|k| plain[*k..k + length] == plain[i..i + length]).collect();
            if same.len() >= times && (times > 2 || !same.iter().all(|k| sure(&words[*k..k + length]))) {
                stuck[i..i + length].fill(true);
            }
        }
    }
    stuck
}

struct Listened {
    language: Option<String>,
    phrases: Phrases,
    voices: Vec<[f64; 2]>,
    /// Sound like speech without words that can be trusted.
    missed: Vec<[f64; 2]>,
}

fn listen(engine: &mut impl Engine, file: &Path, sound: &[i16], language: Option<&str>) -> Result<Listened> {
    write_wav(file, sound).map_err(|e| format!("Cannot write in the job folder: {e}"))?;
    let heard = engine.hear(file, language)?;
    let length = sound.len() as f64 / RATE as f64;
    let levels = timing::Sound::new(sound);
    let phrases = heard.segments.into_iter().filter_map(|phrase| {
        let mut words = tidy(phrase.words);
        if phrase.again && !sure(&words) {
            return None;
        }
        for w in &mut words {
            w.start = w.start.clamp(0., length);
            w.end = w.end.clamp(w.start, length);
        }
        let marks = timing::repair(&mut words, &heard.stretches, &heard.voices, &levels);
        Some(words.into_iter().zip(marks).collect::<Vec<_>>()).filter(|w| !w.is_empty())
    }).collect();
    Ok(Listened { language: heard.language, phrases, voices: heard.voices, missed: Vec::new() })
}

fn words(phrases: &[Vec<(Word, bool)>]) -> Vec<Word> {
    phrases.iter().flatten().map(|w| w.0.clone()).collect()
}

/// The words that show that their place was heard. After a jump over lost speech the engine spreads
/// the next words back over it: they get far too long, and it is less sure of the first ones. A long
/// word it is sure of is only drawn out, unless it comes right after such a word or is far too long.
fn settled(words: &[Word]) -> Vec<Word> {
    let over = |w: &Word| w.end - w.start - timing::longest(&w.text);
    let long = |w: &Word| over(w) > 0.;
    let poor = |w: &Word| w.confidence < 0.1 || long(w) && w.confidence < 0.9 || over(w) > TOO_LONG;
    let after_poor = |i: usize| i > 0 && long(&words[i]) && poor(&words[i - 1]);
    (0..words.len()).filter(|i| !poor(&words[*i]) && !after_poor(*i)).map(|i| words[i].clone()).collect()
}

/// Whether a word was heard again at about the same place.
fn said_again(word: &Word, new: &[Word]) -> bool {
    new.iter().any(|n| plain(n) == plain(word) && n.start < word.end + 1. && n.end > word.start - 1.)
}

/// Whether a word from the first listen stays although the second one left it out. It does if the engine
/// was sure of it, or if nothing else was heard in its place: a short sound often ends just before it.
fn stays(word: &Word, new: &[Word]) -> bool {
    let middle = (word.start + word.end) / 2.;
    let replaced = |n: &Word| (word.start..=word.end).contains(&n.start) || (n.start..n.end).contains(&middle);
    !said_again(word, new) && (word.confidence >= SURE || !new.iter().any(replaced))
}

/// Fit a word that stays between the new ones around it.
fn fit(word: &mut Word, new: &[Word]) {
    let before = new.iter().filter(|n| n.start < word.start).map(|n| n.end).fold(word.start, f64::max);
    let after = new.iter().map(|n| n.start).filter(|t| *t >= word.start).fold(word.end, f64::min);
    word.start = before.min(word.end);
    word.end = after.max(word.start);
}

/// Listen, then listen again to each stretch that sounds like speech but got no words to rely on,
/// together with the words around it. The engine can lose a sentence in a long recording and still
/// hear it well in a short one.
fn listen_twice(engine: &mut impl Engine, file: &Path, sound: &[i16], language: Option<&str>) -> Result<Listened> {
    let mut first = listen(engine, file, sound, language)?;
    let length = sound.len() as f64 / RATE as f64;
    // The part's language was settled by the first listen.
    let language = language.map(String::from).or_else(|| first.language.clone());
    let mut heard: Vec<Word> = settled(&words(&first.phrases));
    let mut tried: Vec<([f64; 2], bool)> = Vec::new();
    // Words on which the two listens disagree.
    let mut disputed: Vec<Word> = Vec::new();
    let mut in_vain = 0;
    while tried.len() < SECOND_LISTENS && in_vain < IN_VAIN {
        // What is left of a stretch after a listen is a new, shorter one.
        let missed = without_words(&first.voices, &heard);
        let gaps = gaps(&missed, &heard, length);
        // The words around a short stretch help the engine. A long one does better alone, because
        // the engine lost it with those words before. What fails is tried the other way.
        let first_try = gaps.iter().map(|g| (*g, g[1] - g[0] < LONG));
        let second_try = gaps.iter().map(|g| (*g, g[1] - g[0] >= LONG));
        let Some((gap, with_words)) = first_try.chain(second_try).find(|t| !tried.contains(t)) else { break };
        tried.push((gap, with_words));
        in_vain += 1;
        let room = if with_words { CONTEXT } else { 0. };
        let from = heard.iter().map(|w| w.start).filter(|t| (gap[0] - room..gap[0]).contains(t)).fold(gap[0], f64::min);
        let to = heard.iter().map(|w| w.end).filter(|t| *t > gap[1] && *t <= gap[1] + room).fold(gap[1], f64::max);
        let start = ((from - 0.1).max(0.) * RATE as f64) as usize;
        let end = (((to + 0.1) * RATE as f64) as usize).min(sound.len());
        let offset = start as f64 / RATE as f64;
        let mut again = listen(engine, file, &sound[start..end], language.as_deref())?.phrases;
        let inside = |w: &(Word, bool)| (gap[0]..=gap[1]).contains(&((w.0.start + w.0.end) / 2.));
        let doubted: Vec<Word> = first.phrases.iter().flatten().filter(|w| inside(w)).map(|w| w.0.clone()).collect();
        for (w, _) in again.iter_mut().flatten() {
            (w.start, w.end) = (w.start + offset, w.end + offset);
        }
        // The word next to the stretch can spread into it this time. It is there already, unless
        // it was heard twice.
        let all: Vec<&(Word, bool)> = again.iter().flatten().collect();
        let before = heard.iter().filter(|w| w.end <= gap[0]).max_by(|a, b| a.end.total_cmp(&b.end));
        let after = heard.iter().filter(|w| w.start >= gap[1]).min_by(|a, b| a.start.total_cmp(&b.start));
        let spread = |i: usize, known: Option<&Word>, beside: Option<usize>| {
            let same = |w: &Word| plain(w) == plain(&all[i].0);
            known.is_some_and(same) && !beside.and_then(|b| all.get(b)).is_some_and(|w| same(&w.0))
        };
        let first_in = all.iter().position(|w| inside(w)).filter(|i| spread(*i, before, i.checked_sub(1)));
        let last_in = all.iter().rposition(|w| inside(w)).filter(|i| spread(*i, after, Some(i + 1)));
        let mut place = 0..;
        for phrase in &mut again {
            phrase.retain(|_| place.next().is_some_and(|i| Some(i) != first_in && Some(i) != last_in));
            // Words around the stretch are there already, and must not vouch for the ones in it.
            phrase.retain(inside);
            for (w, _) in phrase.iter_mut() {
                (w.start, w.end) = (w.start.max(gap[0]), w.end.min(gap[1]));
            }
        }
        let mut stuck = stuck(&words(&again)).into_iter();
        again.retain(|p| {
            let looped = stuck.by_ref().take(p.len()).filter(|s| *s).count() > 0;
            !looped && !p.is_empty() && sure(&words(std::slice::from_ref(p)))
        });
        let new = words(&again);
        if !new.is_empty() {
            disputed.retain(|w| !said_again(w, &new));
        }
        if !new.is_empty() && new.len() <= doubted.len() {
            disputed.extend(doubted.iter().filter(|w| w.confidence >= SURE && !said_again(w, &new)).cloned());
        }
        if new.is_empty() || new.len() < doubted.len() {
            continue;
        }
        // As many words as there were can only confirm them. Others in place of poor ones are one
        // guess against another.
        if new.len() == doubted.len() && !sure(&doubted) && !new.iter().map(plain).eq(doubted.iter().map(plain)) {
            continue;
        }
        if new.len() > doubted.len() {
            let mut kept: Vec<Word> = Vec::new();
            for phrase in &mut first.phrases {
                phrase.retain_mut(|w| {
                    if !inside(w) {
                        return true;
                    }
                    let stays = stays(&w.0, &new);
                    if stays {
                        fit(&mut w.0, &new);
                        kept.push(w.0.clone());
                    }
                    stays
                });
            }
            first.phrases.retain(|p| !p.is_empty());
            for mut phrase in again {
                for word in &kept {
                    let rest = phrase.split_off(phrase.partition_point(|w| w.0.start < word.start));
                    if !phrase.is_empty() {
                        insert(&mut first.phrases, phrase);
                    }
                    phrase = rest;
                }
                if !phrase.is_empty() {
                    insert(&mut first.phrases, phrase);
                }
            }
            disputed.extend(kept);
        }
        // This listen can jump over the stretch as well.
        heard.extend(settled(&new));
        in_vain = 0;
    }
    first.missed = without_words(&first.voices, &heard);
    if !disputed.is_empty() {
        first.missed.extend(disputed.iter().map(|w| [w.start, w.end.max(w.start + SHORTEST_MISS).min(length)]));
        first.missed.sort_by(|a, b| a[0].total_cmp(&b[0]));
        first.missed = join(std::mem::take(&mut first.missed), 0.);
    }
    Ok(first)
}

/// Put a phrase in its place by time, splitting the phrase around it if there is one.
fn insert(phrases: &mut Phrases, phrase: Vec<(Word, bool)>) {
    let start = phrase[0].0.start;
    let mut at = phrases.partition_point(|p| p[0].0.start <= start);
    if let Some(before) = at.checked_sub(1).map(|i| &mut phrases[i]) {
        let rest = before.split_off(before.partition_point(|w| w.0.start <= start));
        if !rest.is_empty() {
            phrases.insert(at, rest);
        }
    }
    at = at.min(phrases.len());
    phrases.insert(at, phrase);
}

/// Join stretches that touch or nearly touch.
fn join(places: impl IntoIterator<Item = [f64; 2]>, room: f64) -> Vec<[f64; 2]> {
    let mut joined: Vec<[f64; 2]> = Vec::new();
    for place in places {
        match joined.last_mut() {
            Some(last) if place[0] - last[1] <= room => last[1] = last[1].max(place[1]),
            _ => joined.push(place),
        }
    }
    joined
}

/// The first five places, and how many more there are.
fn some(places: &[[f64; 2]], show: impl Fn(&[f64; 2]) -> String) -> String {
    let list: Vec<_> = places.iter().take(5).map(show).collect();
    let more = match places.len().saturating_sub(5) {
        0 => String::new(),
        1 => " and 1 more place".into(),
        n => format!(" and {n} more places"),
    };
    list.join(", ") + &more
}

/// Minutes and seconds, as an editor shows them.
fn moment(seconds: f64) -> String {
    let s = seconds as u64;
    if s < 3600 { format!("{}:{:02}", s / 60, s % 60) } else { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) }
}

fn part_file(folder: &Path, index: usize) -> PathBuf {
    folder.join("parts").join(format!("{index:05}.json"))
}

/// Parts in order from the start. Stops at the first one that is missing or damaged.
fn finished(folder: &Path) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    while let Some(part) = std::fs::read(part_file(folder, parts.len())).ok()
        .and_then(|d| serde_json::from_slice::<Part>(&d).ok())
        .filter(|p| p.from == parts.last().map_or(0, |l| l.to) && p.to > p.from)
    {
        parts.push(part);
    }
    parts
}

pub fn job(output: &Path, config: &Value) -> Result<Value> {
    let source = media_file(&config["source"])?;
    let track = number(config, "track", 0., 0., 63.)? as usize;
    let part_seconds = number(config, "part_seconds", 120., 10., 600.)?;
    let language = match &config["language"] {
        Value::Null => None,
        Value::String(s) if (2..=3).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase()) => Some(s.clone()),
        _ => return Err("language must be a short code such as en, or left out".into()),
    };
    let probe = ff::probe(&source)?;
    if probe.audio.is_empty() {
        return Err("This recording has no sound to transcribe".into());
    }
    if track >= probe.audio.len() {
        return Err(format!("This recording has {} audio track(s)", probe.audio.len()));
    }
    let choice = Choice::new(config)?;

    let info = std::fs::metadata(&source).map_err(|e| e.to_string())?;
    let changed = info.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos().to_string());
    let sample = sample(&source, info.len()).map_err(|e| format!("Cannot read this recording: {e}"))?;
    let identity = json!({
        "version": 5, "source": source, "size": info.len(), "changed": changed, "sample": sample, "track": track,
        "language": language, "part_seconds": part_seconds, "engine": choice.identity(),
    });
    let _lock = claim(output, &source, &identity)?;
    let mut parts = finished(output);
    if !config["resume_from"].is_null() {
        let earlier = local_path(&config["resume_from"])?;
        if same_job(&earlier, &identity) != Some(true) {
            return Err(format!("The job to continue {OTHER_JOB}"));
        }
        for (i, part) in finished(&earlier).into_iter().enumerate().skip(parts.len()) {
            save(&part_file(output, i), &part)?;
            parts.push(part);
        }
    }

    let resumed = parts.len();
    let start = Instant::now();
    let frames = {
        let source = source.clone();
        std::thread::spawn(move || clock::read(&source))
    };
    let mut reader = Reader::open(&source, track, probe.start, part_seconds)?;
    let mut at = parts.last().map_or(0, |p| p.to);
    if !reader.skip(at)? {
        return Err("The finished parts do not match this recording. Start a new job.".into());
    }
    let mut engine = None;
    let sound_file = output.join("parts").join("sound.wav");
    while let Some(sound) = reader.part()? {
        if engine.is_none() {
            engine = Some(choice.start(&output.join("engine.log"))?);
        }
        let engine = engine.as_mut().unwrap();
        // The first words heard settle the language, so later parts cannot drift to another.
        let spoken = language.clone().or_else(|| {
            parts.iter().find(|p| !p.phrases.is_empty()).and_then(|p| p.language.clone())
        });
        let mut heard = listen_twice(engine, &sound_file, &sound, spoken.as_deref())?;
        let offset = at as f64 / RATE as f64;
        let all = words(&heard.phrases);
        let missed = heard.missed;
        let speech: Vec<_> = all.iter().map(|w| [w.start, w.end]).chain(missed.iter().copied()).collect();
        let noisy = timing::Sound::new(&sound).noisy(&speech);
        for (w, _) in heard.phrases.iter_mut().flatten() {
            (w.start, w.end) = (round(offset + w.start), round(offset + w.end));
            w.confidence = round(w.confidence.clamp(0., 1.));
        }
        let place = |places: Vec<[f64; 2]>| places.iter().map(|p| p.map(|t| round(offset + t))).collect();
        let part = Part {
            from: at, to: at + sound.len(), language: heard.language, engine: engine.name().into(),
            uncertain: heard.phrases.iter().flatten().enumerate().filter(|w| w.1.1).map(|w| w.0).collect(),
            phrases: heard.phrases.into_iter().map(|p| p.into_iter().map(|w| w.0).collect()).collect(),
            missed: place(missed), noisy: place(noisy),
        };
        save(&part_file(output, parts.len()), &part)?;
        at = part.to;
        parts.push(part);
        let progress = json!({ "seconds": round(at as f64 / RATE as f64), "total": round(probe.duration), "engine": engine.name() });
        save(&output.join("progress.json"), &progress)?;
    }
    // An update between two runs can leave parts from two versions.
    let mut engines: Vec<String> = parts.iter().map(|p| p.engine.clone()).collect();
    engines.dedup();
    drop(engine);
    let _ = std::fs::remove_file(&sound_file);
    let video = frames.join().map_err(|_| "Cannot read this video's frame times")??;

    let language = language.or_else(|| parts.iter().find(|p| !p.phrases.is_empty()).and_then(|p| p.language.clone()));
    let heard_seconds = at as f64 / RATE as f64;
    let done_now = (at - parts[..resumed].last().map_or(0, |p| p.to)) as f64 / RATE as f64;
    let count = parts.len();
    let noisy = join(parts.iter().flat_map(|p| p.noisy.iter().copied()), 3.);
    let (mut words, mut segments) = (Vec::<Word>::new(), Vec::new());
    let (mut uncertain_times, mut missed) = (Vec::new(), Vec::new());
    for part in parts {
        uncertain_times.extend(part.uncertain.iter().map(|i| words.len() + i));
        missed.extend(part.missed);
        for phrase in part.phrases {
            let from = words.len();
            for mut word in phrase {
                // Engines may overlap neighbours by a hair. Later code relies on words in order.
                word.start = word.start.max(words.last().map_or(0., |w| w.start));
                word.end = word.end.max(word.start);
                words.push(word);
            }
            segments.push(Segment {
                text: words[from..].iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
                start: words[from].start,
                end: words[words.len() - 1].end,
                words: [from, words.len()],
            });
        }
    }
    let mut warnings = Vec::new();
    if probe.audio[track].is_some_and(|d| heard_seconds + 2. < d) {
        warnings.push(format!("Only {heard_seconds:.0} seconds of sound could be read. The file may be damaged."));
    }
    if words.is_empty() {
        warnings.push("No speech was found.".to_string());
    }
    if !missed.is_empty() {
        warnings.push(format!("Something that sounds like speech has no words. Listen at {}.", some(&missed, |m| moment(m[0]))));
    }
    if !noisy.is_empty() {
        let places = some(&noisy, |n| format!("{} to {}", moment(n[0]), moment(n[1])));
        warnings.push(format!("The background is nearly as loud as the voice at {places}. Words there may be wrong or missing."));
    }
    let model = choice.model.as_deref().map(model_name).unwrap_or_default();
    let transcript = Transcript {
        source: source.to_string_lossy().into(),
        duration: round(probe.duration), language, engine: engines.join(", "), model, video, segments, words,
        uncertain_times, missed, noisy,
    };
    let file = output.join("transcript.json");
    save(&file, &transcript)?;
    let seconds = start.elapsed().as_secs_f64();
    Ok(json!({
        "transcript": file, "words": transcript.words.len(), "segments": transcript.segments.len(),
        "language": transcript.language, "duration": transcript.duration,
        "engine": transcript.engine, "model": transcript.model, "device": choice.device,
        "parts": count, "resumed_parts": resumed, "seconds": round(seconds),
        "times_real_time": round(done_now / seconds.max(0.001)), "warnings": warnings,
        "uncertain_times": transcript.uncertain_times.len(), "missed": transcript.missed,
        "noisy": transcript.noisy,
    }))
}

/// "small" from a cache path such as models--org--faster-whisper-small/snapshots/abc.
fn model_name(folder: &Path) -> String {
    let text = folder.to_string_lossy().replace('\\', "/");
    match text.split_once("--faster-whisper-") {
        Some((_, rest)) => rest.split('/').next().unwrap_or(rest).into(),
        None => folder.file_name().unwrap_or_default().to_string_lossy().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine;

    fn word(text: &str, start: f64, end: f64) -> Word {
        Word { text: text.into(), start, end, confidence: 0.9 }
    }

    #[test]
    fn marks_alone_are_not_words() {
        let heard = vec![word("-", 0., 0.), word(" 50", 0., 1.), word("%", 1., 1.5), word("", 2., 3.), word("-", 3., 3.), word("off.", 3., 4.)];
        assert_eq!(tidy(heard), [word("50%", 0., 1.5), word("off.", 3., 4.)]);
    }

    /// Real times and confidences from two recordings where the engine skipped "lake in the far
    /// north" and spread "The wind has" over it. The voice ran from 41.74 to 43.05 and from 43.63 on.
    #[test]
    fn words_spread_over_lost_speech_do_not_cover_it() {
        let sure = |text: &str, start, end, confidence| Word { confidence, ..word(text, start, end) };
        let first = [sure("frozen-", 41.43, 41.84, 0.96), sure("The", 41.84, 42.36, 0.04), sure("wind", 42.36, 42.88, 0.8),
            sure("has", 43.65, 44.12, 0.91), sure("dropped,", 44.12, 44.48, 0.92)];
        let second = [sure("a", 174.54, 174.82, 0.95), sure("frozen", 174.82, 174.96, 0.31), sure("The", 174.96, 175.62, 0.04),
            sure("wind", 175.62, 176.28, 0.81), sure("has", 177.04, 177.5, 0.95), sure("dropped,", 177.5, 177.9, 0.98)];
        for (words, voices, gap) in [
            (&first[..], [[41.4, 43.05], [43.63, 44.5]], [41.84, 44.12]),
            (&second[..], [[174.5, 176.43], [177.04, 178.]], [174.96, 177.5]),
        ] {
            assert!(without_words(&voices, words).is_empty(), "taken at face value they hide the loss");
            let heard = settled(words);
            let missed = without_words(&voices, &heard);
            assert!(!missed.is_empty());
            assert_eq!(gaps(&missed, &heard, 200.), [gap]);
        }
        // Clear words that are only drawn out do cover their places.
        let slow = [sure("so", 1., 1.9, 0.95), sure("long,", 1.9, 3., 0.99), sure("then", 5., 5.3, 0.3)];
        assert_eq!(settled(&slow), slow);
        assert!(settled(&[sure("wind", 46.2, 47.2, 0.8)]).is_empty());
        assert!(settled(&[sure("sounds,", 46.2, 46.6, 0.05)]).is_empty());
    }

    /// Real times and confidences. "Bring the ladder over here. The museum closes early" was lost under "last".
    #[test]
    fn a_word_far_too_long_covers_nothing_however_sure() {
        let sure = |text: &str, start, end, confidence| Word { confidence, ..word(text, start, end) };
        let words = [sure("than", 62.85, 63.03, 0.968), sure("last", 63.03, 66.39, 0.968), sure("year,", 66.39, 66.61, 0.994), sure("so", 67.51, 67.71, 0.851)];
        let voices = [[62.85, 66.7]];
        let heard = settled(&words);
        assert_eq!(heard, [words[0].clone(), words[2].clone(), words[3].clone()]);
        let missed = without_words(&voices, &heard);
        assert_eq!((missed.len(), gaps(&missed, &heard, 100.)), (1, vec![[63.03, 66.39]]));
        assert!(settled(&[Word { confidence: 1., ..words[1].clone() }]).is_empty());
    }

    /// Hears what the function says for a stretch of the recording, in recording time.
    struct Fake<F>(F, usize);

    impl<F: Fn(f64, f64) -> Vec<Word>> Engine for Fake<F> {
        fn name(&self) -> &str {
            "fake"
        }
        fn hear(&mut self, audio: &Path, _: Option<&str>) -> Result<engine::Heard> {
            self.1 += 1;
            // Each sample below holds its own time in hundredths of a second.
            let data = std::fs::read(audio).unwrap();
            let start = i16::from_le_bytes([data[44], data[45]]) as f64 / 100.;
            let mut words = (self.0)(start, start + (data.len() - 44) as f64 / 32_000.);
            for w in &mut words {
                (w.start, w.end) = (w.start - start, w.end - start);
            }
            let voices = vec![[1., 39.]];
            Ok(engine::Heard { language: None, segments: vec![engine::Phrase { words, again: false }], stretches: Vec::new(), voices })
        }
    }

    const LENGTH: f64 = 40.;

    /// Ten words a second fill 1 to 39 s, but for the gap.
    fn around(gap: [f64; 2]) -> Vec<Word> {
        (10..390).map(|i| i as f64 / 10.).filter(|t| *t + 0.1 <= gap[0] + 0.01 || *t >= gap[1] - 0.01)
            .map(|t| word(&format!("word{}", (t * 10.).round()), t, t + 0.1)).collect()
    }

    fn within(words: Vec<Word>, from: f64, to: f64) -> Vec<Word> {
        words.into_iter().filter(|w| w.start >= from - 0.01 && w.end <= to + 0.01).collect()
    }

    /// The words that came out inside the gap, what is missed, and the number of listens.
    fn hear_twice(gap: [f64; 2], hears: impl Fn(f64, f64) -> Vec<Word>) -> (String, Vec<[f64; 2]>, usize) {
        let folder = tempfile::tempdir().unwrap();
        let sound: Vec<i16> = (0..(LENGTH * RATE as f64) as usize).map(|i| (i / 160) as i16).collect();
        let mut engine = Fake(hears, 0);
        let result = listen_twice(&mut engine, &folder.path().join("part.wav"), &sound, None).unwrap();
        let inside: Vec<String> = words(&result.phrases).into_iter()
            .filter(|w| (gap[0]..gap[1]).contains(&((w.start + w.end) / 2.))).map(|w| w.text).collect();
        (inside.join(" "), result.missed, engine.1)
    }

    /// With the words before it, the engine loses a long stretch again.
    #[test]
    fn a_long_stretch_is_first_heard_alone() {
        let gap = [10., 20.];
        let (text, missed, listens) = hear_twice(gap, |from, to| {
            let mut words = within(around(gap), from, to);
            if from > 9.8 {
                words.extend((0..100).map(|i| word(&format!("lost{i}"), 10. + i as f64 / 10., 10.1 + i as f64 / 10.)));
            }
            words
        });
        assert_eq!((text.split(' ').count(), missed.len(), listens), (100, 0, 2), "{text} {missed:?}");
    }

    /// Alone, one doubtful word after the noise made the engine too unsure of a whole sentence.
    #[test]
    fn a_long_stretch_that_is_unsure_alone_is_heard_with_the_words_around_it() {
        let gap = [10., 20.];
        let (text, missed, listens) = hear_twice(gap, |from, to| {
            let mut words = within(around(gap), from, to);
            if to - from < LENGTH - 1. {
                let confidence = if from > 9.8 { 0.65 } else { 0.8 };
                words.extend((0..100).map(|i| Word { confidence, ..word(&format!("lost{i}"), 10. + i as f64 / 10., 10.1 + i as f64 / 10.) }));
            }
            words.sort_by(|a, b| a.start.total_cmp(&b.start));
            words
        });
        assert_eq!((text.split(' ').count(), missed.len(), listens), (100, 0, 3), "{text} {missed:?}");
    }

    /// The second listen lost a sentence too, and one word spread over seven seconds hid it.
    #[test]
    fn a_word_spread_over_the_gap_does_not_hide_it() {
        let gap = [10., 17.];
        let (text, missed, _) = hear_twice(gap, |from, to| {
            let mut words = within(around(gap), from, to);
            if to - from < LENGTH - 1. {
                words.push(word("while", 10., 10.2));
                words.push(Word { confidence: 0.57, ..word("everybody", 10.2, 17.) });
                words.sort_by(|a, b| a.start.total_cmp(&b.start));
            }
            words
        });
        assert_eq!((text.as_str(), missed.len()), ("while everybody", 1));
        assert!(missed[0][0] < 10.5 && missed[0][1] > 16.5, "{missed:?}");
    }

    /// With the words around it the engine lost this stretch again. Alone it was clear.
    #[test]
    fn a_short_stretch_is_also_tried_alone() {
        let gap = [10., 16.];
        let (text, missed, listens) = hear_twice(gap, |from, to| {
            let mut words = within(around(gap), from, to);
            if from > 9.8 {
                words.extend((0..60).map(|i| word(&format!("lost{i}"), 10. + i as f64 / 10., 10.1 + i as f64 / 10.)));
            }
            words
        });
        assert_eq!((text.split(' ').count(), missed.len(), listens), (60, 0, 3), "{text} {missed:?}");
    }

    #[test]
    fn a_looped_line_never_fills_a_gap() {
        let gap = [10., 13.];
        let (text, missed, _) = hear_twice(gap, |from, to| {
            let mut words = within(around(gap), from, to);
            if to - from < LENGTH - 1. {
                words.extend((0..30).map(|i| word(["we", "are", "out"][i % 3], 10. + i as f64 / 10., 10.1 + i as f64 / 10.)));
            }
            words.sort_by(|a, b| a.start.total_cmp(&b.start));
            words
        });
        assert_eq!((text.as_str(), missed.len()), ("", 1));
    }

    /// From three recordings where "today" came out twice: once in the pause before it.
    #[test]
    fn a_word_that_spreads_into_a_gap_is_not_written_twice() {
        let gap = [10., 11.];
        let spread = |twice: bool| hear_twice(gap, move |from, to| {
            let mut words = around(gap);
            words.iter_mut().filter(|w| w.start == 11.).for_each(|w| w.text = "Today".into());
            if to - from < LENGTH - 1. {
                words.retain(|w| twice || w.text != "Today");
                words.push(word("today", 10.1, 11.));
                words.sort_by(|a, b| a.start.total_cmp(&b.start));
            }
            within(words, from, to)
        });
        let (text, missed, _) = spread(false);
        assert_eq!((text.as_str(), missed.len()), ("", 1));
        assert_eq!(spread(true).0, "today");
    }

    /// Backward voices gave one line of nonsense the first time and another the second time.
    #[test]
    fn one_guess_does_not_replace_another() {
        let gap = [10., 11.];
        let guess = |second: &'static str| hear_twice(gap, move |from, to| {
            let mut words = around(gap);
            let (text, confidence) = if to - from < LENGTH - 1. { (second, 0.95) } else { ("steel", 0.05) };
            words.push(Word { confidence, ..word(text, 10.2, 10.6) });
            words.sort_by(|a, b| a.start.total_cmp(&b.start));
            within(words, from, to)
        });
        let (text, missed, _) = guess("nothing");
        assert_eq!((text.as_str(), missed.len()), ("steel", 1));
        assert!(guess("Steel").1.is_empty(), "heard the same twice");
    }

    /// "My aunt brought soup", right after noise. Heard again, the sound ended before "My".
    #[test]
    fn a_first_word_that_the_second_listen_leaves_out_stays() {
        let gap = [10., 13.];
        let hear = |first: &'static str, start: f64| hear_twice(gap, move |from, to| {
            let mut words = around(gap);
            if to - from < LENGTH - 1. {
                words.extend((0..26).map(|i| word(&format!("lost{i}"), 10. + i as f64 / 10., 10.1 + i as f64 / 10.)));
            } else {
                words.push(Word { confidence: 0.11, ..word(first, start, 13.) });
            }
            words.sort_by(|a, b| a.start.total_cmp(&b.start));
            within(words, from, to)
        });
        let (text, missed, _) = hear("My", 12.55);
        assert!(text.starts_with("lost0 lost1 ") && text.ends_with(" lost24 lost25 My"), "{text}");
        assert_eq!(missed.len(), 1);
        assert!((missed[0][0] - 12.6).abs() < 0.02 && missed[0][1] >= 13., "{missed:?}");
        // An unsure word spread over the others was one guess for all of them.
        let (text, missed, _) = hear("My", 10.);
        assert_eq!((text.split(' ').count(), text.contains("My"), missed.len()), (26, false, 0), "{text}");
    }

    #[test]
    fn a_word_the_first_listen_was_sure_of_is_never_lost() {
        let gap = [10., 11.5];
        let hear = |second: &'static [(&str, f64, f64)]| hear_twice(gap, move |from, to| {
            let mut words = around(gap);
            let heard: &[(&str, f64, f64)] = if to - from < LENGTH - 1. { second } else { &[("last", 10., 11.5)] };
            words.extend(heard.iter().map(|w| Word { confidence: 0.97, ..word(w.0, w.1, w.2) }));
            words.sort_by(|a, b| a.start.total_cmp(&b.start));
            within(words, from, to)
        });
        // One word against another: the first stays and the place is listed.
        let (text, missed, _) = hear(&[("nothing", 10.2, 10.9)]);
        assert_eq!((text.as_str(), missed.len()), ("last", 1));
        // More words fill the place, and still do not remove it.
        let (text, missed, _) = hear(&[("bring", 10.2, 10.6), ("ladders", 10.6, 11.3)]);
        assert_eq!((text.as_str(), missed), ("last bring ladders", vec![[10., 10.5]]));
        // Heard again, it is there once and nothing is in doubt.
        let (text, missed, _) = hear(&[("Last", 10., 10.3), ("bring", 10.3, 10.6), ("ladders", 10.6, 11.3)]);
        assert_eq!((text.as_str(), missed.len()), ("Last bring ladders", 0));
    }

    #[test]
    fn a_line_said_over_and_over_is_noticed() {
        let find = |text: &str| stuck(&text.split(' ').map(|t| word(t, 0., 1.)).collect::<Vec<_>>());
        assert_eq!(find("Yes. I'll be okay, I'll be okay. I'll be okay."), [&[false][..], &[true; 9]].concat());
        assert!(!find("No, not that one, the other one. No, not that one.").contains(&true));
        // From backward voices: a guess, and the same words again as if they were clear.
        let twice = |first: f64| {
            let line = |confidence| "Oh, yeah, dude, but if I could.".split(' ').map(move |t| Word { confidence, ..word(t, 0., 1.) });
            stuck(&line(first).chain(line(0.9)).collect::<Vec<_>>())
        };
        assert_eq!((twice(0.4), twice(0.9)), (vec![true; 14], vec![false; 14]));
        assert!(find("no no").len() == 2);
    }

    #[test]
    fn speech_without_words_is_listed() {
        let words = [word("a", 1., 2.), word("b", 2.5, 3.), word("c", 8., 9.)];
        let missed = without_words(&[[0., 3.2], [3.1, 3.6], [4., 6.], [7.6, 10.]], &words);
        assert_eq!(missed, [[0., 0.85], [4., 6.], [9.15, 10.]]);
        assert_eq!(without_words(&[[1., 2.]], &[]), [[1., 2.]]);
        assert_eq!([moment(9.), moment(75.9), moment(3725.)], ["0:09", "1:15", "1:02:05"]);
    }
}
