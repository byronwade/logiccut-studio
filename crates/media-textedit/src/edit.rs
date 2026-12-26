//! An edit is a file of steps. Each step can be undone, and the recording is never touched.
use crate::{levels::Levels, media::{self, Rate, Source}, read_json, save, timeline::{Plan, Timeline, Tokens}, unused, words, Word};
use media_core::{local_path, media_file, number, round, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{ops::Range, path::{Path, PathBuf}};

const FORMAT: &str = "logiccut-text-edit-2";

/// Words are named by their place in the original transcript, as [first, after last].
type Words = Range<usize>;

/// One suggestion a person said yes to. The text must still match, so a stale list cannot cut speech.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Approved {
    #[serde(with = "pair")]
    pub range: Words,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    Remove { #[serde(with = "list")] ranges: Vec<Words> },
    Fillers { approved: Vec<Approved> },
    /// Play these words, in the order given, just before another word. None means at the end.
    Move { #[serde(with = "list")] ranges: Vec<Words>, before: Option<usize> },
    /// Cut times, such as silences.
    Trim { times: Vec<(f64, f64)> },
    Restore {
        #[serde(default, with = "list")] ranges: Vec<Words>,
        #[serde(default)] times: Vec<(f64, f64)>,
    },
    RestoreAll,
}

mod pair {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    pub fn serialize<S: Serializer>(r: &super::Words, s: S) -> Result<S::Ok, S::Error> {
        [r.start, r.end].serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<super::Words, D::Error> {
        <[usize; 2]>::deserialize(d).map(|[a, b]| a..b)
    }
}
mod list {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    pub fn serialize<S: Serializer>(l: &[super::Words], s: S) -> Result<S::Ok, S::Error> {
        l.iter().map(|r| [r.start, r.end]).collect::<Vec<_>>().serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<super::Words>, D::Error> {
        Vec::<[usize; 2]>::deserialize(d).map(|l| l.into_iter().map(|[a, b]| a..b).collect())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Edit {
    pub format: String,
    pub source: Source,
    pub track: usize,
    pub media: media::Media,
    pub handle: f64,
    pub levels: Option<PathBuf>,
    pub steps: Vec<Step>,
    /// How many of `steps` are in effect. The rest can be redone.
    pub active: usize,
    pub words: Vec<Word>,
    pub timeline: Timeline,
}

impl Edit {
    pub fn load(file: &Path) -> Result<Edit> {
        let value = read_json(file, "LogicCut text edit")?;
        if value["format"] != FORMAT {
            return Err("This file is not a LogicCut text edit".into());
        }
        serde_json::from_value(value).map_err(|_| "This text edit is damaged".into())
    }
}

/// Every token in playing order, which of them are off, and which times are cut out.
/// A removed token keeps its place, so other words can move beside it and it can come back there.
#[derive(Clone, Debug, PartialEq)]
struct State {
    order: Vec<usize>,
    off: Vec<bool>,
    trims: Vec<(f64, f64)>,
}

impl State {
    fn apply(&mut self, step: &Step, tokens: &Tokens) {
        match step {
            Step::Remove { ranges } => ranges.iter().for_each(|r| self.off[tokens.span(r)].fill(true)),
            Step::Fillers { approved } => approved.iter().for_each(|a| self.off[tokens.span(&a.range)].fill(true)),
            Step::Move { ranges, before } => {
                let mut chosen = vec![false; tokens.list.len()];
                let moved: Vec<usize> = ranges.iter().flat_map(|r| tokens.span(r)).filter(|t| !std::mem::replace(&mut chosen[*t], true)).collect();
                // Before a word that is itself moving means before the next one that stays.
                let target = before.map(|w| tokens.of_word[w]);
                let place = self.order.iter().take_while(|t| Some(**t) != target).filter(|t| !chosen[**t]).count();
                self.order.retain(|t| !chosen[*t]);
                self.order.splice(place..place, moved);
            }
            Step::Trim { times } => {
                self.trims.extend(times);
                self.trims.sort_by(|a, b| a.0.total_cmp(&b.0));
                self.trims.dedup_by(|b, a| {
                    let touch = b.0 <= a.1;
                    if touch {
                        a.1 = a.1.max(b.1);
                    }
                    touch
                });
            }
            Step::Restore { ranges, times } => {
                ranges.iter().for_each(|r| self.off[tokens.span(r)].fill(false));
                let spans = ranges.iter().map(|r| {
                    let span = tokens.span(r);
                    (tokens.list[span.start].start, tokens.list[span.end - 1].end)
                });
                for (a, b) in spans.chain(times.iter().copied()) {
                    self.trims.retain(|t| t.1 <= a || t.0 >= b);
                }
            }
            Step::RestoreAll => *self = State::new(tokens),
        }
    }

    fn new(tokens: &Tokens) -> State {
        State { order: (0..tokens.list.len()).collect(), off: vec![false; tokens.list.len()], trims: vec![] }
    }

    fn playing(&self) -> Vec<usize> {
        self.order.iter().copied().filter(|t| !self.off[*t]).collect()
    }
}

fn check(step: &Step, words: &[Word], length: f64) -> Result<()> {
    let range = |r: &Words| {
        if r.start < r.end && r.end <= words.len() {
            Ok(())
        } else {
            Err(format!("Words {} to {} are not in this transcript", r.start, r.end))
        }
    };
    let time = |t: &(f64, f64)| {
        if t.0 >= 0. && t.0 <= t.1 && t.1 <= length + 1. { Ok(()) } else { Err(format!("{} to {} is outside this recording", t.0, t.1)) }
    };
    match step {
        Step::Remove { ranges } => ranges.iter().try_for_each(range),
        Step::Trim { times } => times.iter().try_for_each(time),
        Step::RestoreAll => Ok(()),
        Step::Restore { ranges, times } => ranges.iter().try_for_each(range).and_then(|_| times.iter().try_for_each(time)),
        Step::Move { ranges, before } => {
            if before.is_some_and(|w| w >= words.len()) {
                return Err("The word to move before is not in this transcript".into());
            }
            ranges.iter().try_for_each(range)
        }
        Step::Fillers { approved } => approved.iter().try_for_each(|a| {
            range(&a.range)?;
            if a.text == text(&words[a.range.clone()]) {
                Ok(())
            } else {
                Err(format!("The suggestion \u{201c}{}\u{201d} no longer matches the transcript. Look for fillers again.", a.text))
            }
        }),
    }
}

pub(crate) fn text(words: &[Word]) -> String {
    words.iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" ")
}

fn start(output: &Path, config: &Value) -> Result<(Edit, Option<Levels>)> {
    let file = media_file(&config["file"])?;
    let track = number(config, "track", 0., 0., 63.)? as usize;
    let fps = number(config, "fps", 0., 1., 240.)?;
    let media = media::probe(&file, track, Some(fps).filter(|f| *f > 0.))?;
    let words = words(config)?.map_or(vec![], |w| w.0);
    let length = media.rate.time(media.frames);
    if words.last().is_some_and(|w| w.start > length + 0.5) {
        return Err("These words run past the end of the recording. Is this the right transcript?".into());
    }
    let given = if config["levels"].is_null() { None } else { Some(local_path(&config["levels"])?) };
    let mut edit = Edit {
        format: FORMAT.into(), source: Source::of(&file)?, track, handle: 0.08, levels: given,
        steps: vec![], active: 0, words, media, timeline: Timeline::default(),
    };
    let levels = sound(&mut edit, output)?;
    Ok((edit, levels))
}

/// Sound levels from an earlier job, or measured now. The recording is decoded only once per edit.
fn sound(edit: &mut Edit, output: &Path) -> Result<Option<Levels>> {
    if edit.media.channels == 0 {
        return Ok(None);
    }
    let known = edit.levels.as_deref().and_then(|f| Levels::load(f, &edit.source, edit.track));
    if known.is_some() {
        return Ok(known);
    }
    let levels = Levels::read(&edit.source.path, edit.track, &edit.media)?;
    let file = output.join("levels.bin");
    levels.save(&file, &edit.source, edit.track)?;
    edit.levels = Some(file);
    Ok(Some(levels))
}

pub fn job(output: &Path, config: &Value) -> Result<Value> {
    unused(output, &["edit.json", "levels.bin"])?;
    let (mut edit, levels) = if config["previous"].is_null() {
        start(output, config)?
    } else {
        let mut edit = Edit::load(&local_path(&config["previous"])?)?;
        edit.source.check()?;
        let levels = sound(&mut edit, output)?;
        (edit, levels)
    };
    edit.handle = number(config, "handle", edit.handle, 0., 1.)?;
    let length = edit.media.rate.time(edit.media.frames);
    let undo = number(config, "undo", 0., 0., 1e6)? as usize;
    let redo = number(config, "redo", 0., 0., 1e6)? as usize;
    if undo > edit.active || redo > edit.steps.len() - edit.active {
        return Err(if undo > 0 { "There is nothing more to undo" } else { "There is nothing more to redo" }.into());
    }
    edit.active = edit.active - undo + redo;
    let new = if config["ops"].is_null() { vec![] } else {
        Vec::<Step>::deserialize(&config["ops"]).map_err(|e| format!("Cannot read these edit steps: {e}"))?
    };
    if !new.is_empty() {
        edit.steps.truncate(edit.active);
        for step in new {
            check(&step, &edit.words, length)?;
            edit.steps.push(step);
        }
        edit.active = edit.steps.len();
    }

    let tokens = Tokens::new(&edit.words, length);
    let mut state = State::new(&tokens);
    // Everything before the last full restore has no effect.
    let from = edit.steps[..edit.active].iter().rposition(|s| *s == Step::RestoreAll).unwrap_or(0);
    edit.steps[from..edit.active].iter().for_each(|s| state.apply(s, &tokens));
    let above = levels.map_or(vec![], |l| l.above_noise());
    let Rate(n, d) = edit.media.rate;
    edit.timeline = Plan {
        words: &edit.words, tokens: &tokens, rate: edit.media.rate, sample_rate: edit.media.sample_rate,
        frames: edit.media.frames, handle: edit.handle, above: &above,
    }.build(&state.playing(), &state.trims)?;
    let file = output.join("edit.json");
    save(&file, &serde_json::to_vec(&edit).map_err(|e| e.to_string())?)?;
    let t = &edit.timeline;
    let kept = edit.media.rate.time(t.frames);
    Ok(json!({
        "edit": file, "file": edit.source.path, "fps": [n, d], "sample_rate": edit.media.sample_rate,
        "duration_before": round(length), "duration": round(kept), "seconds_removed": round(length - kept),
        "frames": t.frames, "samples": t.samples, "segments": t.segments.len(),
        "words": edit.words.len(), "words_kept": t.words.len(),
        "cuts": t.joins.len(), "rough_cuts": t.joins.iter().filter(|j| j.rough).map(|j| j.time).collect::<Vec<_>>(),
        "can_undo": edit.active, "can_redo": edit.steps.len() - edit.active,
        "changed": t.segments.len() != 1 || t.frames != edit.media.frames,
        "variable_frame_rate": edit.media.variable, "warning": edit.media.warning,
    }))
}
