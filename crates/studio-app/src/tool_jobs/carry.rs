//! A correction is what a person knows was said. It belongs to the recording and not to one
//! listening, so newer words of the same recording take over what was corrected in the
//! older ones, and name what has no place in them.
use super::{speech::Edits, Record};
use crate::StudioResult;
use serde_json::Value;
use std::{collections::{BTreeMap, BTreeSet, HashMap}, ops::Range, path::PathBuf};

/// How far a word can be from where it is expected and still be the same one, in seconds.
const REACH: f64 = 0.75;
/// The words on each side that show where a place is now.
const AROUND: usize = 5;
/// Two of these are the spread that is allowed between them.
const STEP: f64 = 0.3;
/// A word that is said more often than this does not show where a place is.
const OFTEN: usize = 300;
/// As many typed passages as one recording can hold.
const ROOM: usize = 5000;

/// One finished listening.
struct Heard<'a> { id: &'a str, source: &'a Value, result: &'a Value, edits: &'a Value }
struct Word { text: String, key: String, from: f64, to: f64 }
impl Word { fn middle(&self) -> f64 { (self.from + self.to) / 2. } }
fn letters(text: &str) -> String { text.chars().flat_map(char::to_lowercase).filter(|c| c.is_alphanumeric()).collect() }
fn words(result: &Value) -> Vec<Word> {
    result["words"].as_array().into_iter().flatten().map(|w| {
        let text = w[0].as_str().unwrap_or("").to_owned();
        Word { key: letters(&text), text, from: w[1].as_f64().unwrap_or(0.), to: w[2].as_f64().unwrap_or(0.) }
    }).collect()
}

/// The older words, the newer ones, and where each newer word is.
struct Both { was: Vec<Word>, now: Vec<Word>, at: HashMap<String, Vec<usize>>, same_file: bool, end: f64 }
impl Both {
    fn new(older: &Heard, newer: &Heard) -> Self {
        let (was, now) = (words(older.result), words(newer.result));
        let mut at = HashMap::<String, Vec<usize>>::new();
        for (i, w) in now.iter().enumerate().filter(|(_, w)| !w.key.is_empty()) { at.entry(w.key.clone()).or_default().push(i); }
        for list in at.values_mut() { list.sort_by(|a, b| now[*a].middle().total_cmp(&now[*b].middle())); }
        let same_file = !older.source["size"].is_null() && ["size", "modified"].iter().all(|k| older.source[k] == newer.source[k]);
        Self { was, now, at, same_file, end: newer.result["duration"].as_f64().unwrap_or(0.) }
    }
    fn near(&self, i: usize) -> Range<usize> { i.saturating_sub(AROUND)..(i + AROUND + 1).min(self.was.len()) }
    fn beside(&self, time: f64) -> Range<usize> {
        let n = self.was.iter().position(|w| w.middle() >= time).unwrap_or(self.was.len());
        n.saturating_sub(AROUND)..(n + AROUND).min(self.was.len())
    }
    fn found(&self, key: &str) -> &[usize] { self.at.get(key).map_or(&[], Vec::as_slice) }
    /// Where this word is heard within `reach` seconds of a time.
    fn close(&self, key: &str, time: f64, reach: f64) -> &[usize] {
        let list = self.found(key);
        let edge = |t: f64| list.partition_point(|p| self.now[*p].middle() < t);
        &list[edge(time - reach)..edge(time + reach)]
    }
    /// How much later the words around a place are now. None when they are not there, as in
    /// a file that was cut or recorded anew. The same file has the same times.
    fn shift(&self, near: Range<usize>) -> Option<f64> {
        let mut near: Vec<&Word> = self.was[near].iter().collect();
        let telling = near.iter().filter(|w| self.found(&w.key).len() <= OFTEN).count();
        if !self.same_file && telling >= 3 { near.retain(|w| self.found(&w.key).len() <= OFTEN); }
        let list: Vec<(usize, f64)> = near.iter().enumerate().flat_map(|(k, w)| {
            let places = if self.same_file { self.close(&w.key, w.middle(), 1.) } else { self.found(&w.key) };
            places.iter().map(move |p| (k, self.now[*p].middle() - w.middle()))
        }).collect();
        let mut votes = HashMap::<i64, u32>::new();
        for (k, by) in &list { *votes.entry((by / STEP).floor() as i64).or_default() |= 1 << k; }
        let count = |b: i64| [b, b + 1].iter().fold(0, |all, b| all | votes.get(b).copied().unwrap_or(0)).count_ones() as usize;
        // The most words that agree, and of those the smallest move.
        let best = votes.keys().flat_map(|b| [b - 1, *b]).max_by_key(|b| (count(*b), -(b + 1).abs()));
        let Some(best) = best.filter(|b| self.same_file || count(*b) * 2 >= near.len() && count(*b) >= near.len().min(3)) else {
            return self.same_file.then_some(0.);
        };
        let mut close: Vec<f64> = list.iter().map(|x| x.1).filter(|by| (best..=best + 1).contains(&((by / STEP).floor() as i64))).collect();
        close.sort_by(f64::total_cmp);
        Some(close[close.len() / 2])
    }
    /// The same word, heard again where word `i` was.
    fn twin(&self, i: usize, by: f64) -> Option<usize> {
        let time = self.was[i].middle() + by;
        let away = |p: &usize| (self.now[*p].middle() - time).abs();
        self.close(&self.was[i].key, time, REACH).iter().copied().min_by(|a, b| away(a).total_cmp(&away(b)))
    }
    /// What stands where word `i` was: the same word, or what was heard in its place.
    fn place(&self, i: usize, by: f64) -> Vec<usize> {
        if let Some(p) = self.twin(i, by) { return vec![p]; }
        let (from, to, middle) = (self.was[i].from + by, self.was[i].to + by, self.was[i].middle() + by);
        let others: Vec<usize> = self.near(i).filter(|k| *k != i).filter_map(|k| self.twin(k, by)).collect();
        let free = |fits: &dyn Fn(&Word) -> bool| -> Vec<usize> { (0..self.now.len()).filter(|p| fits(&self.now[*p]) && !others.contains(p)).collect() };
        let inside = free(&|w| (from..=to).contains(&w.middle()));
        if inside.is_empty() { free(&|w| (w.from..=w.to).contains(&middle)) } else { inside }
    }
    /// Words that were typed for a place. They go in when nothing else is heard there now.
    fn typed(&self, (a, b, text): (f64, f64, &str), by: Option<f64>, own: &[(f64, f64, String)], ours: &mut Edits) -> bool {
        let Some(by) = by else { return false };
        let (from, to) = ((a + by).max(0.), (b + by).min(self.end + 1.));
        if from >= to || ours.add.len() >= ROOM { return false; }
        if let Some(x) = own.iter().find(|x| x.0 < to && x.1 > from) { return letters(&x.2) == letters(text); }
        let mut before: Vec<&str> = self.was.iter().filter(|w| (a..b).contains(&w.middle())).map(|w| w.key.as_str()).collect();
        let new: String = self.now.iter().filter(|w| (from..to).contains(&w.middle())).filter(|w| {
            let known = before.iter().position(|k| *k == w.key);
            if let Some(k) = known { before.swap_remove(k); }
            known.is_none()
        }).map(|w| w.key.as_str()).collect();
        if new.is_empty() { ours.add.push((from, to, text.to_owned())); }
        new.is_empty() || new == letters(text)
    }
    /// Bring over what changed in the older corrections since `base`. What the person
    /// decided in the newer words stays. Returns how many have a place there now.
    fn carry(&self, theirs: &Edits, base: &Edits, ours: &mut Edits) -> usize {
        let (mut kept, mut done) = (0, BTreeSet::new());
        let own: Vec<_> = ours.add.iter().filter(|x| !base.add.iter().any(|b| b.2 == x.2)).cloned().collect();
        let changed: BTreeSet<usize> = theirs.fix.keys().chain(base.fix.keys()).copied().filter(|i| *i < self.was.len() && theirs.fix.get(i) != base.fix.get(i)).collect();
        for i in changed {
            let (w, text, before) = (&self.was[i], theirs.fix.get(&i), base.fix.get(&i));
            if let Some(before) = before { ours.lost.retain(|l| !(l.0 == w.from && l.1 == w.text && l.2 == *before)); }
            let by = self.shift(self.near(i));
            let at = by.map(|by| self.place(i, by)).unwrap_or_default();
            let lose = |ours: &mut Edits, text: &str| ours.lost.push((w.from, w.text.clone(), text.to_owned()));
            let (Some(&first), Some(by)) = (at.first(), by) else {
                match text {
                    // Nothing is heard there any more, so there is nothing to take out.
                    Some(t) if t.is_empty() && by.is_some() => {}
                    Some(t) => if self.typed((w.from, w.to, t), by, &own, ours) { kept += 1 } else { lose(ours, t) },
                    None => {}
                }
                continue;
            };
            // Corrected in the newer words as well. That is the later decision.
            let theirs_last = |p: &usize, f: &String| if *p == first { Some(f) == before } else { before.is_some() && f.is_empty() };
            if at.iter().any(|p| ours.fix.get(p).is_some_and(|f| !done.contains(p) && !theirs_last(p, f))) { continue; }
            let Some(text) = text else {
                for p in &at { ours.fix.remove(p); }
                continue;
            };
            // Two words can be one word now. Then it says what both of them said.
            let group: Vec<usize> = self.near(i).filter(|k| *k == i || self.twin(*k, by).is_none() && self.place(*k, by).first() == Some(&first)).collect();
            let whole = group.iter().map(|k| theirs.fix.get(k).unwrap_or(&self.was[*k].text).as_str()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ");
            // Another word than the one that was taken out.
            if text.is_empty() && group.len() == 1 && self.now[first].key != w.key { lose(ours, text); continue; }
            for p in &at { ours.fix.insert(*p, String::new()); }
            if at.len() == 1 && self.now[first].text == whole { ours.fix.remove(&first); } else { ours.fix.insert(first, whole); }
            done.extend(at);
            kept += 1;
        }
        for x in base.add.iter().filter(|x| !theirs.add.contains(x)) {
            if let Some(by) = self.shift(self.beside((x.0 + x.1) / 2.)) { ours.add.retain(|y| !(y.2 == x.2 && (y.0 - x.0 - by).abs() < STEP)); }
            ours.lost.retain(|l| !(l.0 == x.0 && l.1.is_empty() && l.2 == x.2));
        }
        for x in theirs.add.iter().filter(|x| !base.add.contains(x)) {
            if self.typed((x.0, x.1, &x.2), self.shift(self.beside((x.0 + x.1) / 2.)), &own, ours) { kept += 1; } else { ours.lost.push((x.0, String::new(), x.2.clone())); }
        }
        // What had no place in the older words has none here either, until the person has seen it.
        ours.lost.retain(|l| theirs.lost.contains(l) || !base.lost.contains(l));
        for l in theirs.lost.iter().filter(|l| !base.lost.contains(l)) { if !ours.lost.contains(l) { ours.lost.push(l.clone()); } }
        kept
    }
}

/// The corrections of the last of these listenings, which come oldest first, with what was
/// corrected in the others. Also how many of those it took over just now.
pub(super) fn merged(list: &[(PathBuf, Record)]) -> StudioResult<(Value, usize)> {
    let all: Vec<_> = list.iter().map(|(_, r)| Heard { id: &r.id, source: &r.source, result: &r.result, edits: &r.edits }).collect();
    let (edits, kept) = gather(&all)?;
    Ok((edits.keep(all.last().map_or(&Value::Null, |h| h.result))?, kept))
}
fn gather(list: &[Heard]) -> StudioResult<(Edits, usize)> {
    let mut all = Edits::of(list.first().ok_or("These words are not ready.")?.edits)?;
    let mut kept = 0;
    for pair in list.windows(2) {
        let (older, newer) = (&pair[0], &pair[1]);
        let mut ours = Edits::of(newer.edits)?;
        let base = ours.earlier.remove(older.id).unwrap_or_default();
        // Its earlier texts stay with it. The page finds them there.
        let theirs = Edits { earlier: BTreeMap::new(), former: BTreeMap::new(), gone: Vec::new(), ..all };
        kept = if theirs == base { 0 } else { Both::new(older, newer).carry(&theirs, &base, &mut ours) };
        if theirs != Edits::default() { ours.earlier.insert(older.id.to_owned(), theirs); }
        all = ours;
    }
    Ok((all, kept))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const FILE: fn(u32) -> Value = |n| json!({"size":n,"modified":"2026-01-01"});
    /// Words of .4 s, one each half second from `start`.
    fn said(text: &str, start: f64) -> Value {
        let list: Vec<_> = text.split_whitespace().enumerate().map(|(i, w)| json!([w, start + i as f64 * 0.5, start + i as f64 * 0.5 + 0.4, 0])).collect();
        json!({"duration":start + list.len() as f64 * 0.5 + 10.,"words":list})
    }
    fn moved(older: (&Value, u32, &Value), newer: (&Value, u32, &Value)) -> (Value, usize) {
        let (a, b) = (FILE(older.1), FILE(newer.1));
        let list = [Heard { id: "one", source: &a, result: older.0, edits: older.2 }, Heard { id: "two", source: &b, result: newer.0, edits: newer.2 }];
        let (edits, kept) = gather(&list).unwrap();
        (edits.keep(newer.0).unwrap(), kept)
    }
    /// The words as the person reads them.
    fn read(result: &Value, edits: &Value) -> String {
        let mut all: Vec<(f64, String)> = result["words"].as_array().unwrap().iter().enumerate()
            .map(|(i, w)| (w[1].as_f64().unwrap(), edits["fix"][i.to_string()].as_str().unwrap_or(w[0].as_str().unwrap()).to_owned())).collect();
        all.extend(edits["add"].as_array().into_iter().flatten().map(|a| (a[0].as_f64().unwrap(), a[2].as_str().unwrap().to_owned())));
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all.into_iter().map(|w| w.1).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn words_heard_again_keep_what_was_corrected() {
        let first = said("the cat sat on the mat and the dog ran off", 1.);
        let edits = json!({"fix":{"1":"kat","4":"","10":"off we went"},"add":[[7.0,8.0,"typed later"]]});
        let (now, kept) = moved((&first, 1, &edits), (&first, 1, &Value::Null));
        assert_eq!((read(&first, &now), kept), ("the kat sat on mat and the dog ran off we went typed later".into(), 4));
        assert!(now["lost"].is_null());
        // The second time there is nothing to do.
        assert_eq!(moved((&first, 1, &edits), (&first, 1, &now)), (now.clone(), 0));
        // Another engine: later by a bit, one word split, two words joined, one heard right.
        let second = json!({"duration":20.0,"words":[["the",1.2,1.5,0],["kat",1.7,2.0,0],["sat",2.2,2.5,0],["on",2.6,2.9,0],["the",3.1,3.4,0],["mat",3.7,4.0,0],
            ["and",4.2,4.5,0],["the",4.7,5.0,0],["dog",5.2,5.5,0],["ran",5.7,6.0,0],["o",6.1,6.25,0],["ff",6.26,6.45,0]]});
        let (now, _) = moved((&first, 1, &edits), (&second, 1, &Value::Null));
        assert_eq!(read(&second, &now), "the kat sat on mat and the dog ran off we went typed later");
        assert!(now["fix"].get("1").is_none(), "it was heard right this time");
        let joined = json!({"duration":20.0,"words":[["the",1.0,1.4,0],["catsat",1.5,2.4,0],["on",2.5,2.9,0]]});
        let (now, _) = moved((&first, 1, &json!({"fix":{"1":"kat"},"add":[]})), (&joined, 1, &Value::Null));
        assert_eq!(read(&joined, &now), "the kat sat on");
    }
    #[test]
    fn a_file_that_was_cut_keeps_them_where_the_words_are_now() {
        let all = "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty";
        let first = said(all, 1.);
        let edits = json!({"fix":{"2":"THREE!","9":"TEN!","17":""},"add":[[8.45,8.49,"between"]]});
        // The first six words are gone, and the rest is earlier.
        let second = said(all.split_once("seven").map(|x| format!("seven{}", x.1)).unwrap().as_str(), 0.3);
        let (now, kept) = moved((&first, 1, &edits), (&second, 2, &Value::Null));
        assert_eq!(kept, 3);
        assert_eq!(read(&second, &now), "seven eight nine TEN! eleven twelve thirteen fourteen fifteen between sixteen seventeen nineteen twenty");
        assert_eq!(now["lost"], json!([[2.0, "three", "THREE!"]]));
        // What the person has seen does not come back.
        let mut seen = now.clone();
        seen.as_object_mut().unwrap().remove("lost");
        assert_eq!(moved((&first, 1, &edits), (&second, 2, &seen)), (seen.clone(), 0));
        // Another recording has none of these places, and says so for each.
        let other = said("nothing of this was ever said in the first recording at all", 1.);
        let (now, kept) = moved((&first, 1, &edits), (&other, 3, &Value::Null));
        assert_eq!((kept, now["lost"].as_array().unwrap().len(), &now["fix"], &now["add"]), (0, 4, &json!({}), &json!([])));
        // The same file with sound that is not recognised at all still has the same times.
        let (now, _) = moved((&first, 1, &json!({"fix":{"2":"THREE!"},"add":[]})), (&other, 1, &Value::Null));
        assert_eq!(read(&other, &now), "nothing of THREE! was ever said in the first recording at all");
    }
    #[test]
    fn small_words_that_repeat_stay_where_they_were() {
        let text = "no no no we said no to the plan and no to the other plan and then no to the first plan again";
        let first = said(text, 1.);
        for i in 0..text.split(' ').count() {
            let edits = json!({"fix":{i.to_string():"HERE"},"add":[]});
            let want = text.split(' ').enumerate().map(|(k, w)| if k == i { "HERE" } else { w }).collect::<Vec<_>>().join(" ");
            for (start, file) in [(1., 1), (1.15, 1), (4.7, 2), (0., 2)] {
                let second = said(text, start);
                assert_eq!(read(&second, &moved((&first, 1, &edits), (&second, file, &Value::Null)).0), want, "{i} from {start}");
            }
        }
    }
    #[test]
    fn the_newer_decision_stays_and_a_later_change_in_the_older_words_still_arrives() {
        let r = said("alpha beta gamma delta", 1.);
        let own = json!({"fix":{"1":"mine"},"add":[]});
        let (now, _) = moved((&r, 1, &json!({"fix":{"1":"theirs","2":"C"},"add":[]})), (&r, 1, &own));
        assert_eq!(read(&r, &now), "alpha mine C delta");
        // The other Studio still shows the older words and goes on there.
        let theirs = json!({"fix":{"0":"A","1":"theirs","2":"CC"},"add":[[4.0,5.0,"more"]]});
        let (next, kept) = moved((&r, 1, &theirs), (&r, 1, &now));
        assert_eq!((read(&r, &next), kept), ("A mine CC delta more".into(), 3));
        // Taken back there, or here. Neither comes back.
        let (back, _) = moved((&r, 1, &json!({"fix":{"0":"A","1":"theirs"},"add":[]})), (&r, 1, &next));
        assert_eq!(read(&r, &back), "A mine gamma delta");
        let mut here = next.clone();
        here["fix"].as_object_mut().unwrap().remove("0");
        assert_eq!(read(&r, &moved((&r, 1, &theirs), (&r, 1, &here)).0), "alpha mine CC delta more");
    }
    #[test]
    fn what_is_heard_now_and_what_was_typed_do_not_both_stay() {
        let first = said("alpha beta gamma", 1.);
        let edits = json!({"fix":{},"add":[[3.0,4.0,"and more"],[5.0,6.0,"never heard"]]});
        let second = said("alpha beta gamma pause and more words", 1.);
        let (now, _) = moved((&first, 1, &json!({"fix":{},"add":[[3.0,4.0,"and more"]]})), (&said("alpha beta gamma pause and more", 1.), 1, &Value::Null));
        assert!(now["add"].as_array().unwrap().is_empty() && now["lost"].is_null(), "{now}");
        // Something else is heard there now. The typed words are named and not lost.
        let (now, _) = moved((&first, 1, &json!({"fix":{},"add":[[2.4,4.5,"other text"]]})), (&second, 1, &Value::Null));
        assert_eq!((&now["add"], &now["lost"]), (&json!([]), &json!([[2.4, "", "other text"]])));
        let (now, _) = moved((&first, 1, &edits), (&first, 1, &Value::Null));
        assert_eq!(now["add"], edits["add"]);
        // A typed passage over words that were there before too.
        let over = json!({"fix":{},"add":[[1.4,2.1,"typed over beta"]]});
        assert_eq!(moved((&first, 1, &over), (&first, 1, &Value::Null)).0["add"], over["add"]);
        // A word that was taken out stays out, and another word there is not taken for it.
        let out = json!({"fix":{"1":""},"add":[]});
        assert_eq!(read(&first, &moved((&first, 1, &out), (&first, 1, &Value::Null)).0), "alpha gamma");
        let other = said("alpha better gamma", 1.);
        let (now, _) = moved((&first, 1, &out), (&other, 1, &Value::Null));
        assert_eq!((read(&other, &now), &now["lost"]), ("alpha better gamma".into(), &json!([[1.5, "beta", ""]])));
        assert!(moved((&first, 1, &out), (&said("alpha", 1.), 1, &Value::Null)).0["lost"].is_null(), "nothing is heard there any more");
    }
    #[test]
    fn an_earlier_text_alone_is_nothing_new() {
        let r = said("alpha beta gamma delta", 1.);
        let edits = json!({"fix":{"0":"A"},"add":[],"former":{"0":["AA"],"2":["CC"]},"gone":[[3.0,4.0,"typed"]]});
        let (now, kept) = moved((&r, 1, &edits), (&r, 1, &Value::Null));
        assert_eq!((read(&r, &now), kept, &now["former"], &now["gone"]), ("A beta gamma delta".into(), 1, &Value::Null, &Value::Null));
        let mut more = edits.clone();
        more["former"]["1"] = json!(["BB"]);
        assert_eq!(moved((&r, 1, &more), (&r, 1, &now)), (now.clone(), 0));
        // Its own stay.
        let mut own = now.clone();
        own["former"] = json!({"3":["DD"]});
        assert_eq!(moved((&r, 1, &more), (&r, 1, &own)), (own.clone(), 0));
    }
    #[test]
    fn a_line_of_listenings_passes_on_what_each_one_knew() {
        let r = said("alpha beta gamma delta", 1.);
        let source = FILE(1);
        let edits = [json!({"fix":{"0":"A"},"add":[]}), json!({"fix":{"2":"C"},"add":[]}), Value::Null];
        let line = |edits: &[Value]| {
            let list: Vec<_> = ["one", "two", "three"].iter().zip(edits).map(|(id, edits)| Heard { id, source: &source, result: &r, edits }).collect();
            let (e, kept) = gather(&list).unwrap();
            (e.keep(&r).unwrap(), kept)
        };
        let (now, kept) = line(&edits);
        assert_eq!((read(&r, &now), kept), ("A beta C delta".into(), 2));
        assert_eq!(line(&[edits[0].clone(), edits[1].clone(), now.clone()]), (now.clone(), 0));
        // The oldest one is corrected again, by a Studio that knows nothing of the others.
        let (last, kept) = line(&[json!({"fix":{"0":"A","3":"D"},"add":[]}), edits[1].clone(), now]);
        assert_eq!((read(&r, &last), kept), ("A beta C D".into(), 1));
    }
    #[test]
    fn many_corrections_in_a_long_recording_take_no_time() {
        let text: String = (0..30_000).map(|i| if i % 3 == 0 { "the ".to_owned() } else { format!("word{} ", i % 977) }).collect();
        let first = said(&text, 1.);
        let edits = json!({"fix":(0..2000).map(|i| ((i * 14).to_string(), json!(format!("fix{i}")))).collect::<serde_json::Map<_, _>>(),"add":[]});
        let begun = std::time::Instant::now();
        let (now, kept) = moved((&first, 1, &edits), (&said(&text, 3.), 2, &Value::Null));
        assert_eq!((kept, &now["fix"]), (2000, &edits["fix"]));
        assert!(begun.elapsed().as_secs() < 60, "{:?}", begun.elapsed());
    }
}
