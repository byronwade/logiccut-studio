//! Positive shape validation for every Studio, model and MCP request.
//! The three kinds of local file handoff live outside the recipe.
use crate::StudioResult as Result;
use serde_json::{json, Value};

pub const CATALOG: &str="Build and edit original animations with Blender. op: draft (open artist controls), render (queue a new animation and place when safe), revise (create a new version of id, pass layer id to refresh it), status (latest if id omitted), cancel (id), add (existing completed id, optional layer to replace). id? exact UUID from shots. scene?, layer?, name? max 60, subject? rig3d|rig2d|objects|type|orbit|simulation, title? max 48, motion? wave|idle|walk|bow|jump|spin|still, color?, accent?, backdrop? #rrggbb, transparent? boolean, seconds? 1-15 integer, fps? 12|24|25|30, width? 640|960|1280|1920|2560|3840 (UHD at 24fps up to 6 seconds), quality? preview|high, light? studio|daybreak|noir|moon, lens? 24..100, camera? locked|arc|push|tilt. objects? up to 48 {id?,parent?:earlier object ID,shape:box|sphere|tube|cylinder|cone|ring|gem|plane|text, name?, text?, color?, position?:[x,y,z] metres -10..10, size?:[x,y,z] .01..8, rotation?:[x,y,z] degrees, spin?:[x,y,z] turns -5..5, metal?,roughness? 0..1, bevel? 0..0.2, poses?}. actors? up to 8 {id,name?,subject?:rig3d|rig2d,position?,rotation?,scale?:0.05..4,color?,accent?,motion?,sequence?,face?,keys?,reach?,poses?}. Objects and extra actors support up to 120 strictly ordered poses {frame:1..seconds*fps,position:[x,y,z] -10..10,rotation:[x,y,z] signed degrees -36000..36000,curve?:smooth|linear|hold,size:[x,y,z] 0.01..8 for objects or scale:0.05..4 for actors}. Use complete local keys. A key controls easing toward the next key. Hold first and last values outside the track. Use subject objects to assemble a cast without a default character. Camera looks toward +Y, Z is up. Frame center [0,0,1.36], visible width ~5.9m. keys? up to 128 {frame:1..seconds*fps,bone:root|chest|head|upper.L|upper.R|lower.L|lower.R|thigh.L|thigh.R|shin.L|shin.R,angle:-180..180,axis?:x|y|z,curve?:linear|smooth|hold}. sequence? sorted non-overlapping list of up to 48 {id:unique alphanumeric or hyphen,action:walk|wave|jump|bow|spin|idle|still|nod|look|dance|clap|point|run|lean,start:frame,end:frame,from?:[x,y,z],to?:[x,y,z],strength?:0..2,cycles?:0.25..12,ease?:smooth|linear|in|out|hold,blend?:0..60 frames,side?:L|R|both,gaze?:left|right|camera|up|down,phaseIn?:0..1,phaseOut?:0..1,phaseFrames?:1..450,gesture?:{action:wave|point|clap|nod|look,offset:0..449,length:1..450,cycles?,strength?,ease?,side?,gaze?,blend?,phaseIn?,phaseOut?,phaseFrames?}}. For simultaneous actions use one base clip plus its gesture. Offset starts at zero, offset + length must fit inside the base clip. Rigs only. Never send code, file paths or URLs. Use only for explicit requests. Report a queued job as pending.";

fn fields(v: &Value, allowed: &str) -> Result<()> {
    let map = v.as_object().ok_or("Expected shot properties.")?;
    if map.len() > 40
        || map
            .keys()
            .any(|k| !allowed.split_whitespace().any(|a| a == k))
    {
        return Err("Unknown shot setting. Use the controls in Animation.".into());
    }
    Ok(())
}
fn range(v: &Value, lo: f64, hi: f64, label: &str) -> Result<()> {
    if v.as_f64()
        .is_some_and(|n| n.is_finite() && (lo..=hi).contains(&n))
    {
        return Ok(());
    }
    Err(format!("Set {label} between {lo} and {hi}."))
}
fn number(row: &Value, k: &str, lo: f64, hi: f64) -> Result<()> {
    if let Some(v) = row.get(k) {
        range(v, lo, hi, k)?
    }
    Ok(())
}
fn choice(row: &Value, k: &str, options: &str) -> Result<()> {
    if let Some(v) = row.get(k) {
        if !options.split_whitespace().any(|s| v.as_str() == Some(s)) {
            return Err(format!("Choose a supported {k}."));
        }
    }
    Ok(())
}
fn text(row: &Value, k: &str, limit: usize) -> Result<()> {
    if let Some(v) = row.get(k) {
        if !v.as_str().is_some_and(|s| {
            !s.trim().is_empty() && s.chars().count() <= limit && !s.chars().any(char::is_control)
        }) {
            return Err(format!(
                "Choose a {k} with 1 to {limit} visible characters."
            ));
        }
    }
    Ok(())
}
fn tint(row: &Value, k: &str) -> Result<()> {
    if let Some(v) = row.get(k) {
        if !v.as_str().is_some_and(|s| {
            s.len() == 7
                && s.starts_with('#')
                && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
        }) {
            return Err("Choose a six-digit color in the palette.".into());
        }
    }
    Ok(())
}
fn xyz(row: &Value, k: &str, lo: f64, hi: f64) -> Result<()> {
    if let Some(v) = row.get(k) {
        let arr = v
            .as_array()
            .filter(|a| a.len() == 3)
            .ok_or("Enter X, Y and Z.")?;
        for axis in arr {
            range(axis, lo, hi, k)?;
        }
    }
    Ok(())
}
fn array<'a>(v: &'a Value, k: &str, limit: usize) -> Result<&'a [Value]> {
    if let Some(val) = v.get(k) {
        return val
            .as_array()
            .filter(|a| a.len() <= limit)
            .map(Vec::as_slice)
            .ok_or_else(|| format!("Use up to {limit} {k}."));
    }
    Ok(&[])
}
fn required(v: &Value, keys: &str) -> Result<()> {
    for k in keys.split_whitespace() {
        if v.get(k).is_none() {
            return Err(format!("Add {k} to this shot."));
        }
    }
    Ok(())
}
/// Placement tracks are deliberately distinct from bone pose corrections.
/// A key contains a complete local transform. Earlier keys own the interval
/// up to the following key. Rotation values retain their authored turns.
fn placement(layer: &Value, frames: u64, actor: bool) -> Result<()> {
    let channels = if actor {
        "frame position rotation scale"
    } else {
        "frame position rotation size"
    };
    let allowed = if actor {
        "frame position rotation scale curve"
    } else {
        "frame position rotation size curve"
    };
    let mut last = 0;
    for row in array(layer, "poses", 120)? {
        fields(row, allowed)?;
        required(row, channels)?;
        last = row["frame"]
            .as_u64()
            .filter(|n| *n > last && *n <= frames)
            .ok_or("Use one transform key per frame, in order, inside the shot.")?;
        xyz(row, "position", -10., 10.)?;
        xyz(row, "rotation", -36_000., 36_000.)?;
        if actor {
            number(row, "scale", 0.05, 4.)?;
        } else {
            xyz(row, "size", 0.01, 8.)?;
        }
        choice(row, "curve", "smooth linear hold")?;
    }
    Ok(())
}

fn timing(clip: &Value) -> Result<()> {
    choice(clip, "ease", "linear smooth in out hold")?;
    choice(clip, "side", "L R both")?;
    choice(clip, "gaze", "left right camera up down")?;
    number(clip, "phaseIn", 0., 1.)?;
    number(clip, "phaseOut", 0., 1.)?;
    if clip["phaseIn"].as_f64().unwrap_or(0.) > clip["phaseOut"].as_f64().unwrap_or(1.) {
        return Err("Trim the start before the end of a movement.".into());
    }
    number(clip, "strength", 0., 2.)?;
    number(clip, "cycles", 0.25, 12.)?;
    if clip
        .get("blend")
        .is_some_and(|b| !b.as_u64().is_some_and(|n| n <= 60))
    {
        return Err("Use a blend of 0 to 60 frames.".into());
    }
    if clip
        .get("phaseFrames")
        .is_some_and(|n| !n.as_u64().is_some_and(|n| (1..=450).contains(&n)))
    {
        return Err("Choose a source span of 1 to 450 frames.".into());
    }
    Ok(())
}

fn insert_defaults(v: &mut Value) {
    let defaults = json!({
        "subject":"rig3d","name":"Kite","color":"#48b8b1","accent":"#ffb566","backdrop":"#242b39",
        "motion":"wave","camera":"locked","light":"studio","lens":54,
        "width":960,"fps":24,"seconds":3,"transparent":true,"quality":"preview"
    });
    for (k, val) in defaults.as_object().unwrap() {
        if v.get(k).is_none() {
            v[k] = val.clone();
        }
    }
}

/// No path or executable in this representation. Bounds also protect the
/// compositor from pathological memory and topology growth.
pub(super) fn validate(mut v: Value) -> Result<Value> {
    fields(&v,"name subject title motion color accent backdrop transparent seconds fps width lens camera light objects keys reach face target sequence track yaw smile intensity exposure blur shutter quality exr depth aperture restitution gravity actors")?;
    if v.to_string().len() > 3 * 1024 * 1024 {
        return Err("Split this shot into smaller takes.".into());
    }
    insert_defaults(&mut v);
    text(&v, "name", 60)?;
    text(&v, "title", 48)?;
    choice(&v, "subject", "rig3d rig2d objects type orbit simulation")?;
    choice(&v, "motion", "wave idle walk bow jump spin still")?;
    choice(&v, "camera", "locked arc push tilt")?;
    choice(&v, "light", "studio daybreak noir moon")?;
    choice(&v, "quality", "preview high cpu film")?;
    for k in ["transparent", "blur", "exr", "depth"] {
        if v.get(k).is_some_and(|b| !b.is_boolean()) {
            return Err(format!("Turn {k} on or off."));
        }
    }
    for k in ["color", "accent", "backdrop"] {
        tint(&v, k)?;
    }
    for (k, lo, hi) in [
        ("lens", 24., 100.),
        ("yaw", -180., 180.),
        ("smile", 0., 1.),
        ("intensity", 0.1, 3.),
        ("exposure", -3., 3.),
        ("shutter", 0.02, 1.),
        ("aperture", 0.7, 16.),
        ("restitution", 0., 1.),
        ("gravity", 0.25, 25.),
    ] {
        number(&v, k, lo, hi)?;
    }
    xyz(&v, "target", -10., 10.)?;
    let fps = v["fps"]
        .as_u64()
        .filter(|n| matches!(*n, 12 | 24 | 25 | 30))
        .ok_or("Choose 12, 24, 25 or 30 fps.")?;
    let seconds = v["seconds"]
        .as_u64()
        .filter(|n| (1..=15).contains(n))
        .ok_or("Choose 1 to 15 whole seconds.")?;
    let width = v["width"]
        .as_u64()
        .filter(|n| matches!(*n, 640 | 960 | 1280 | 1920 | 2560 | 3840))
        .ok_or("Choose a listed resolution.")?;
    if width * width * 9 / 16 * seconds * fps > 1_300_000_000 {
        return Err("Use a shorter take or a smaller frame for this resolution.".into());
    }
    let forms = array(&v, "objects", 48)?;
    let cast = array(&v, "actors", 8)?;
    if v["subject"] == "objects" && forms.is_empty() && cast.is_empty() {
        return Err("Add an object or a character to the shot.".into());
    }
    let mut named = std::collections::HashSet::new();
    let reference = |raw: &Value| -> Result<String> {
        raw.as_str()
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 40
                    && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
            .map(str::to_owned)
            .ok_or("Use a short layer ID with letters, numbers or hyphens.".into())
    };
    for o in forms {
        if let Some(parent) = o.get("parent") {
            if !named.contains(&reference(parent)?) {
                return Err("A parent must come before its children.".into());
            }
        }
        if let Some(id) = o.get("id") {
            if !named.insert(reference(id)?) {
                return Err("Each object needs a unique ID.".into());
            }
        }
        fields(
            o,
            "id parent shape name text color position rotation size metal roughness bevel spin asset poses",
        )?;
        required(o, "shape")?;
        placement(o, fps * seconds, false)?;
        choice(
            o,
            "shape",
            "box sphere tube cone ring gem text cylinder plane mesh",
        )?;
        if o["shape"] == "mesh" {
            let id = o["asset"].as_str().ok_or("Select a local model.")?;
            if id.len() != 36
                || id.bytes().enumerate().any(|(n, b)| {
                    if matches!(n, 8 | 13 | 18 | 23) {
                        b != b'-'
                    } else {
                        !b.is_ascii_hexdigit()
                    }
                })
            {
                return Err("Use an imported model ID.".into());
            }
        } else if o.get("asset").is_some() {
            return Err("Only a mesh can use an imported model.".into());
        }
        text(o, "name", 32)?;
        text(o, "text", 48)?;
        tint(o, "color")?;
        xyz(o, "position", -10., 10.)?;
        xyz(o, "size", 0.01, 8.)?;
        xyz(o, "rotation", -360., 360.)?;
        xyz(o, "spin", -5., 5.)?;
        number(o, "metal", 0., 1.)?;
        number(o, "roughness", 0., 1.)?;
        number(o, "bevel", 0., 0.2)?;
    }
    for actor in cast {
        fields(actor,"id name subject position rotation scale color accent motion sequence face keys reach voice poses")?;
        placement(actor, fps * seconds, true)?;
        if !named.insert(reference(&actor["id"])?) {
            return Err("Each character needs a unique ID.".into());
        }
        choice(actor, "subject", "rig2d rig3d")?;
        xyz(actor, "position", -10., 10.)?;
        xyz(actor, "rotation", -360., 360.)?;
        number(actor, "scale", 0.05, 4.)?;
        if actor.get("voice").is_some_and(|v| !v.is_boolean()) {
            return Err("Turn the dialogue guide on or off for this character.".into());
        }
        // Only the bounded, non-recursive controls listed above are copied.
        let mut inner = json!({"fps":fps,"seconds":seconds,"width":width});
        for key in [
            "name", "subject", "color", "accent", "motion", "sequence", "face", "keys", "reach",
        ] {
            if let Some(setting) = actor.get(key) {
                inner[key] = setting.clone();
            }
        }
        validate(inner)?;
    }
    let animated = matches!(v["subject"].as_str(), Some("rig2d" | "rig3d"));
    let clips = array(&v, "sequence", 48)?;
    if !animated && !clips.is_empty() {
        return Err("Choose a 2D or 3D character for directed poses.".into());
    }
    let mut prior = 0;
    let mut ids = std::collections::HashSet::new();
    for clip in clips {
        fields(
            clip,
            "id action start end from to strength cycles ease blend side gaze phaseIn phaseOut phaseFrames gesture",
        )?;
        required(clip, "id action start end")?;
        let id = clip["id"]
            .as_str()
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 40
                    && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
            .ok_or("Use a short, unique motion ID.")?;
        if !ids.insert(id) {
            return Err("Each movement needs a unique ID.".into());
        }
        choice(
            clip,
            "action",
            "walk wave jump bow spin idle still nod look dance clap point run lean",
        )?;
        xyz(clip, "from", -10., 10.)?;
        xyz(clip, "to", -10., 10.)?;
        timing(clip)?;
        let start = clip["start"]
            .as_u64()
            .filter(|n| *n > prior)
            .ok_or("Place the movements in order, with no overlap.")?;
        prior = clip["end"]
            .as_u64()
            .filter(|n| *n >= start && *n <= fps * seconds)
            .ok_or("Keep each movement inside the shot.")?;
        if let Some(g) = clip.get("gesture") {
            fields(g,"action offset length strength cycles ease blend side gaze phaseIn phaseOut phaseFrames")?;
            required(g, "action offset length")?;
            choice(g, "action", "wave point clap nod look")?;
            timing(g)?;
            let duration = prior - start + 1;
            let offset = g["offset"]
                .as_u64()
                .filter(|offset| *offset < duration)
                .ok_or("Start the gesture within the movement.")?;
            if !g["length"]
                .as_u64()
                .is_some_and(|n| n > 0 && n <= duration - offset)
            {
                return Err("Fit the gesture into the movement.".into());
            }
        }
    }
    for (k, limit) in [("keys", 128), ("reach", 64), ("face", 128), ("track", 128)] {
        let rows = array(&v, k, limit)?;
        if !rows.is_empty() && !animated && k != "track" {
            return Err("Use a rigged character for pose controls.".into());
        }
        for row in rows {
            if !row["frame"]
                .as_u64()
                .is_some_and(|f| (1..=seconds * fps).contains(&f))
            {
                return Err(format!(
                    "Place every {k} key inside frames 1–{}.",
                    seconds * fps
                ));
            }
            match k {
                "keys" => {
                    fields(row, "frame bone angle axis curve")?;
                    required(row, "bone angle")?;
                    choice(row,"bone","root chest head antenna upper.L lower.L hand.L upper.R lower.R hand.R thigh.L shin.L foot.L thigh.R shin.R foot.R")?;
                    choice(row, "axis", "x y z")?;
                    choice(row, "curve", "linear smooth hold")?;
                    number(row, "angle", -180., 180.)?;
                }
                "reach" => {
                    fields(row, "frame side x y z mix")?;
                    required(row, "side x z")?;
                    choice(row, "side", "L R")?;
                    number(row, "x", -2., 2.)?;
                    number(row, "y", -2., 2.)?;
                    number(row, "z", -1., 4.)?;
                    number(row, "mix", 0., 1.)?;
                }
                "face" => {
                    fields(row, "frame smile open round blink")?;
                    if row.as_object().unwrap().len() < 2 {
                        return Err("Choose an expression.".into());
                    }
                    for attr in ["smile", "open", "round", "blink"] {
                        number(row, attr, 0., 1.)?;
                    }
                }
                _ => {
                    fields(row, "frame target")?;
                    required(row, "target")?;
                    xyz(row, "target", -10., 10.)?;
                }
            }
        }
    }
    Ok(v)
}

#[cfg(test)]
mod placement_tests {
    use super::*;
    fn key(frame: u64, actor: bool) -> Value {
        let mut k =
            json!({"frame":frame,"position":[-0.5,0.7,1],"rotation":[0,10,1080],"curve":"smooth"});
        if actor {
            k["scale"] = json!(0.9);
        } else {
            k["size"] = json!([1.25, 1, 1]);
        }
        k
    }
    #[test]
    fn sparse_pose_keys_preserve_order_turns_and_actor_motion() {
        let mut late = key(24, false);
        late["rotation"] = json!([20, 0, -1440]);
        late["curve"] = json!("hold");
        let input = json!({"subject":"objects","seconds":1,"fps":24,"objects":[
            {"shape":"box","id":"support","spin":[1,0,0],"poses":[key(1,false),late]},
            {"shape":"mesh","parent":"support","asset":"516d45de-e864-44eb-832e-1c72ccaf4457","poses":[key(5,false)]}
        ],"actors":[{"id":"cast","poses":[key(7,true)],"sequence":[{"id":"go","start":1,"end":24,"action":"walk"}]}]});
        let output = validate(input.clone()).unwrap();
        assert_eq!(output["objects"], input["objects"]);
        assert_eq!(output["actors"], input["actors"]);
    }
    #[test]
    fn reject_transform_mistakes_before_dispatch() {
        for actor in [false, true] {
            let good = key(2, actor);
            let mut inputs = vec![
                json!([key(0, actor)]),
                json!([key(25, actor)]),
                json!([good, good]),
                json!([key(7, actor), good]),
                json!([key(1, !actor)]),
                json!([{"frame":1}]),
                json!([{"frame":1,"position":[0,1,0],"rotation":[1,0,0]}]),
                json!("bad"),
            ];
            for (property, value) in [
                ("frame", json!(2.25)),
                ("curve", json!("bounce")),
                ("position", json!([1, 2])),
                ("position", json!([1, 11, 2])),
                ("rotation", json!([0, -36_001, 0])),
                ("path", json!("remote")),
                ("script", json!("none")),
                (
                    if actor { "scale" } else { "size" },
                    if actor { json!(0) } else { json!([1, 0, 1]) },
                ),
            ] {
                let mut bad = good.clone();
                bad[property] = value;
                inputs.push(json!([bad]));
            }
            for list in inputs {
                let mut item = if actor {
                    json!({"id":"pilot"})
                } else {
                    json!({"shape":"sphere"})
                };
                item["poses"] = list;
                let mut request = json!({"seconds":1,"fps":24});
                request[if actor { "actors" } else { "objects" }] = json!([item]);
                assert!(validate(request.clone()).is_err(), "accepted {request}");
            }
            let item = json!({"poses":(1..=121).map(|frame|key(frame,actor)).collect::<Vec<_>>()});
            assert!(placement(&item, 150, actor).is_err());
        }
    }
    #[test]
    fn dense_shots_fit_the_editor_and_keep_a_per_layer_key_budget() {
        let keys = (1..=120).map(|n| key(n, false)).collect::<Vec<_>>();
        let objects = vec![json!({"shape":"gem","poses":keys}); 48];
        let recipe = validate(
            json!({"subject":"objects","objects":objects,"seconds":5,"fps":24,"width":640}),
        )
        .unwrap();
        assert_eq!(recipe["objects"][47]["poses"][119]["frame"], 120);
        assert!(recipe.to_string().len() > 128 * 1024);
    }
}
