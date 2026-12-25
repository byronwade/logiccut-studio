//! Deterministic figure blocking in metres. A single action table serves both
//! the WebGL sketch and Blender. Recompute only on directed-sequence changes.
//! Rotation channels are in degrees. Positions are local to the rig in metres.
use serde_json::{json, Value};
use std::f64::consts::{PI, TAU};
use std::ops::{Add, Mul, Sub};

#[derive(Copy, Clone, Debug, Default)]
struct V(f64, f64, f64);
impl Add for V {
    type Output = V;
    fn add(self, r: V) -> V {
        V(self.0 + r.0, self.1 + r.1, self.2 + r.2)
    }
}
impl Sub for V {
    type Output = V;
    fn sub(self, r: V) -> V {
        V(self.0 - r.0, self.1 - r.1, self.2 - r.2)
    }
}
impl Mul<f64> for V {
    type Output = V;
    fn mul(self, r: f64) -> V {
        V(self.0 * r, self.1 * r, self.2 * r)
    }
}
impl V {
    fn dot(self, r: Self) -> f64 {
        self.0 * r.0 + self.1 * r.1 + self.2 * r.2
    }
    fn len(self) -> f64 {
        self.dot(self).sqrt()
    }
    fn cross(self, r: Self) -> Self {
        V(
            self.1 * r.2 - self.2 * r.1,
            self.2 * r.0 - self.0 * r.2,
            self.0 * r.1 - self.1 * r.0,
        )
    }
    fn unit(self) -> Self {
        self * (1. / self.len().max(1e-9))
    }
    fn lerp(self, r: Self, t: f64) -> Self {
        self + (r - self) * t
    }
    fn raw(v: &Value, default: Self) -> Self {
        if v.is_array() {
            V(
                v[0].as_f64().unwrap(),
                v[1].as_f64().unwrap(),
                v[2].as_f64().unwrap(),
            )
        } else {
            default
        }
    }
    fn push(self, r: &mut Vec<f64>) {
        r.extend([self.0, self.1, self.2]);
    }
    fn xy(self) -> Self {
        V(self.0, self.1, 0.)
    }
}
const ZERO: V = V(0., 0., 0.);
const UP: V = V(0., 0., 1.);
fn unit(x: f64) -> f64 {
    x.clamp(0., 1.)
}
fn smooth(x: f64) -> f64 {
    let x = unit(x);
    x * x * (3. - 2. * x)
}
fn ease(name: &str, t: f64) -> f64 {
    let x = unit(t);
    match name {
        "smooth" => smooth(x),
        "in" => x * x,
        "out" => 1. - (1. - x) * (1. - x),
        "hold" => {
            if x < 1. {
                0.
            } else {
                1.
            }
        }
        _ => x,
    }
}
fn at(v: &Value, key: &str, value: f64) -> f64 {
    v[key].as_f64().unwrap_or(value)
}

/// Solve two rigid links, preserving their lengths at the limits of reach.
/// The projected pole selects a consistent bend plane through extension.
fn ik(root: V, target: V, pole: V, l1: f64, l2: f64) -> (V, V) {
    let axis = (target - root).unit();
    let dir = if axis.len() < 0.5 { UP * (-1.) } else { axis };
    let dist = (target - root)
        .len()
        .clamp((l1 - l2).abs() + 1e-6, l1 + l2 - 1e-6);
    let mut pole = pole - dir * dir.dot(pole);
    if pole.len() < 1e-5 {
        pole = dir.cross(if dir.0.abs() < 0.75 {
            V(1., 0., 0.)
        } else {
            UP
        });
    }
    let foot = root + dir * dist;
    let along = (dist * dist + l1 * l1 - l2 * l2) / (2. * dist);
    (
        root + dir * along + pole.unit() * (l1 * l1 - along * along).max(0.).sqrt(),
        foot,
    )
}
fn arm(angle: f64, dx: f64, z: f64, y: f64, d: f64) -> V {
    let a = angle.to_radians();
    let delta = V(
        (dx * a.cos() - z * a.sin()) * d,
        0.,
        dx * a.sin() + z * a.cos(),
    );
    let swing = y.to_radians();
    V(delta.0, -delta.2 * swing.sin(), delta.2 * swing.cos())
}

struct Clip<'a> {
    event: &'a Value,
    source: V,
    dest: V,
    t: f64,
    span: f64,
    n: f64,
    amount: f64,
    action: &'a str,
    curve: &'a str,
    flat: bool,
}
impl<'a> Clip<'a> {
    fn position(&self, t: f64) -> V {
        self.source.lerp(self.dest, ease(self.curve, t))
    }
    fn envelope(&self) -> f64 {
        let fade = self.event["blend"]
            .as_f64()
            .unwrap_or((self.span * 0.16).min(5.))
            .min(self.span * 0.5);
        if fade < 1e-5 || self.span <= 1. {
            return 1.;
        }
        smooth(self.t.min(1. - self.t) * self.span / fade)
    }
    fn sign(&self) -> f64 {
        if self.event["side"] == "R" {
            -1.
        } else {
            1.
        }
    }
    fn active(&self, d: f64) -> bool {
        d == self.sign() || self.event["side"] == "both"
    }
}

/// Mid-stance anchors use the clip's world-space easing. On the planted
/// interval the entire root translation is subtracted, preventing foot slide.
fn step(c: &Clip<'_>, d: f64, cycles: f64, weight: f64) -> V {
    let run = c.action == "run";
    let offset = if d > 0. { 0.0 } else { 0.5 };
    let phase = c.t * cycles + offset;
    let local = phase.rem_euclid(1.);
    let plant = if run { 0.38 } else { 0.57 };
    let phase_fall = phase.floor();
    let mid = (phase_fall + plant * 0.5 - offset) / cycles;
    let swing = unit((local - plant) / (1. - plant));
    // For a side step, place the heels far enough apart for the trailing
    // shoe to come through. Keep the offset constant during each stance.
    let anchor = |t: f64| {
        let mut p = c.position(t);
        let s = 0.5 / cycles;
        let ahead = (p.0 - c.position(t + s).0).abs();
        let behind = (p.0 - c.position(t - s).0).abs();
        p.0 += d * ((ahead.max(behind) - 0.104) * 0.5).max(0.);
        p
    };
    let from = anchor(mid);
    let to = anchor(mid + 1. / cycles);
    let mut delta = (from.lerp(to, smooth(swing)) - c.position(c.t)).xy();
    if (c.dest - c.source).xy().len() < 0.01 {
        let stride = if c.flat {
            0.068
        } else if run {
            0.216
        } else {
            0.139
        };
        let speed = (local / plant).min(1.);
        let lateral = stride * (1. - 2. * speed + 2. * smooth(swing));
        delta = if c.flat {
            V(lateral, 0., 0.)
        } else {
            V(0., -lateral, 0.)
        };
    }
    let clearance = if run { 0.178 } else { 0.117 };
    (delta + UP * ((PI * swing).sin().powi(2) * clearance)) * weight
}

fn pose(c: &Clip<'_>, weight: f64) -> Vec<f64> {
    let mut output = Vec::with_capacity(37);
    let t = c.t;
    let sign = c.sign();
    let moving = matches!(c.action, "walk" | "run");
    let running = c.action == "run";
    let strength = (weight * c.amount).min(2.);
    let travel = (c.dest - c.source).xy().len();
    let speed = match c.curve {
        "smooth" => 1.5,
        "in" | "out" => 2.,
        _ => 1.,
    };
    let cycles = if moving {
        c.n.max(
            (travel * speed
                / if (c.dest.0 - c.source.0).abs() > travel * 0.5 {
                    if running {
                        0.76
                    } else {
                        0.605
                    }
                } else if running {
                    1.21
                } else {
                    0.84
                })
            .ceil()
            .min(12.),
        )
    } else {
        c.n
    };
    let q = t * TAU * cycles;
    let (wave, pause) = (q.sin(), q.cos());
    let mut pos = c.position(t);
    let (mut chest, mut bow, mut head, mut gaze, mut nod, mut tip) = (0., 0., 0., 0., 0., 0.);
    let (mut yaw, mut turn) = (0., 0.);
    let mut bounce = 0.;
    let mut lift = 0.;
    let mut feet = [ZERO; 2];
    let mut lean = 0.;
    let mut crouch = 0.;
    match c.action {
        "idle" => {
            chest = 2. * wave;
            head = 3.5 * (q + 0.7).sin();
            tip = 5. * (q - 1.).sin();
            crouch = 0.006 * (1. - pause);
        }
        "wave" => {
            chest = 4.2 * sign;
            head = (-10. + wave * 3.) * sign;
            tip = 9. * (q - 0.8).sin();
        }
        "jump" => {
            let p = (c.t * c.n).rem_euclid(1.);
            let u = unit((p - 0.205) / 0.60);
            // Ballistic flight framed by anticipation and landing compression.
            lift = 0.292 * 4. * u * (1. - u) * c.amount.min(1.12);
            crouch = (0.111 * (-((p - 0.145) / 0.064).powi(2)).exp()
                + 0.098 * (-((p - 0.864) / 0.057).powi(2)).exp())
                * strength;
            tip = 18. * (q - 0.75).sin();
            head = -8. * wave;
            if c.flat {
                chest = 6. * wave;
            } else {
                bow = 12. * pause;
                nod = -6. * pause;
            }
        }
        "walk" | "run" => {
            for (i, d) in [1., -1.].into_iter().enumerate() {
                feet[i] = step(c, d, cycles, weight * c.amount.min(1.));
            }
            crouch = (if running { 0.076 } else { 0.059 }) * strength;
            bounce = -(if running { 0.042 } else { 0.023 }) * (2. * q - 0.42).sin() * strength;
            tip = if running {
                14. * (q * 2. - 0.7).sin()
            } else {
                7. * wave
            };
            chest = if running { 6. * wave } else { 3.7 * wave };
            head = -chest * 0.72;
            nod = 2. * (2. * q - 0.58).sin();
            if !c.flat {
                bow = if running { 13. } else { 4. };
            }
        }
        "bow" => {
            let arc = (1. - pause) * 0.5;
            if c.flat {
                chest = -27. * arc;
            } else {
                bow = 32. * arc;
                nod = 17. * arc;
            }
            head = 8. * arc;
            tip = -15. * arc;
        }
        "lean" => {
            lean = 0.105 * sign * strength;
            chest = -16. * sign;
            head = 9. * sign;
            tip = 10. * (q - 0.4).sin();
        }
        "nod" => {
            nod = 16. * wave;
            tip = 5. * (q - 0.4).sin();
            if c.flat {
                head = 8. * wave;
            }
        }
        "look" => {
            head = -5. * sign;
            tip = 7. * (q - 0.2).sin();
        }
        "dance" => {
            lean = 0.136 * wave * strength;
            chest = -18. * wave;
            head = 12. * (q - 0.72).sin();
            tip = 19. * (q - 1.).cos();
            crouch = (0.093 * pause.abs() + 0.017) * strength;
            if !c.flat {
                gaze = 15. * (q - 0.9).sin();
            }
        }
        "clap" => {
            head = 5. * pause;
            tip = 10. * (q - 0.55).sin();
            bow = 3.5 * (1. - pause);
        }
        "point" => {
            head = -7.5 * sign;
            chest = -6. * sign;
            gaze = 21. * sign;
        }
        "spin" => {
            let degrees = 360. * c.n * ease(c.curve, t) * c.sign() * c.amount;
            if c.flat {
                turn = -degrees
            } else {
                yaw = degrees
            }
            tip = 15. * wave;
        }
        _ => (),
    }
    if c.event.get("gaze").is_some() || c.action == "look" {
        match c.event["gaze"].as_str().unwrap_or("right") {
            "left" => {
                gaze = -28.;
                if c.flat {
                    head += 11.;
                }
            }
            "right" => {
                gaze = 28.;
                if c.flat {
                    head -= 11.;
                }
            }
            "up" => nod -= 19.,
            "down" => nod += 19.,
            "camera" => {
                gaze = 0.;
                nod = 1.;
            }
            _ => (),
        }
    }
    let lengths = [V(0.031, 0., -0.3).len(), V(0.021, 0., -0.295).len()];
    let reach = lengths[0] + lengths[1] - 0.0002;
    let mut bob = bounce - crouch;
    // Lower the centre of mass only as far as the planted legs require.
    for (i, d) in [1., -1.].into_iter().enumerate() {
        let horizontal = feet[i].xy() + V(0.052 * d - lean, 0., 0.);
        let allowed = (reach * reach - horizontal.dot(horizontal)).max(0.).sqrt();
        bob = bob.min((allowed - 0.595 + feet[i].2).max(-0.25));
    }
    pos = pos + V(lean, 0., lift + bob);
    pos.push(&mut output);
    output.extend([
        yaw,
        turn,
        chest * strength,
        bow * strength,
        head * strength,
        nod * strength,
        gaze * strength,
        tip * strength,
    ]);
    for d in [1., -1.] {
        let (mut a, mut b, mut hand, mut pitch) = (0., 0., 0., 0.);
        let mut reach_to = None;
        let active = c.active(d);
        match c.action {
            "wave" if active => {
                a = 67.;
                b = 63. + wave * 26.;
                hand = wave * 18.;
            }
            "wave" => {
                a = -4. * wave;
                b = 11.;
            }
            "point" if active => {
                a = 62.;
                b = 6.;
                hand = 6.;
            }
            "jump" => {
                a = 9. + 85. * smooth(lift / 0.23);
                b = 28. * lift / 0.292;
                hand = 8. * wave;
            }
            "walk" | "run" => {
                if c.flat {
                    a = 18. * wave * d;
                    b = 7.;
                } else {
                    pitch = if running {
                        42. * wave * d
                    } else {
                        24. * wave * d
                    };
                    b = if running { 17. } else { 8. };
                }
            }
            "clap" => {
                let contact = unit((1. - pause) * 0.628);
                let target = V(
                    d * (0.613 - 0.463 * contact),
                    -0.432 - 0.109 * contact,
                    1.34 + 0.043 * wave,
                );
                reach_to = Some(target);
            }
            "dance" => {
                a = 56. + d * 44. * wave;
                b = 53. + 27. * (q - 0.54).sin();
                hand = 28. * pause;
            }
            "spin" => {
                a = 27.;
                b = 7.;
            }
            "idle" => {
                a = 3. * wave;
                b = 3. * pause;
            }
            "bow" => {
                b = 8. * (1. - pause);
                pitch = 12. * (1. - pause);
            }
            "lean" => {
                a = if active { 35. } else { 1. };
                b = 14.;
            }
            _ => (),
        }
        let shoulder = V(0.378 * d, 0., 1.345);
        let upper = arm(a * strength, 0.192, -0.335, pitch * strength, d);
        let lower = arm(
            (a + b) * strength,
            0.134,
            -0.3,
            (pitch
                - if running {
                    43.
                } else if moving {
                    14.
                } else {
                    0.
                })
                * strength,
            d,
        );
        let elbow = shoulder + upper;
        let wrist = elbow + lower;
        let (elbow, wrist) = if let Some(end) = reach_to {
            ik(
                shoulder,
                wrist.lerp(end, strength.min(1.)),
                V(d * 0.46, -0.08, -0.9),
                upper.len(),
                lower.len(),
            )
        } else {
            (elbow, wrist)
        };
        elbow.push(&mut output);
        wrist.push(&mut output);
        output.push(hand * d * strength);
    }
    for (i, d) in [1., -1.].into_iter().enumerate() {
        let hip = V(d * 0.184, 0., 0.78);
        let target = V(0.236 * d - lean, 0., 0.185 - bob) + feet[i];
        let knee_pole = if c.flat {
            V(d, 0., 0.)
        } else {
            V(d * 0.22, -1., 0.)
        };
        let (knee, ankle) = ik(hip, target, knee_pole, lengths[0], lengths[1]);
        knee.push(&mut output);
        ankle.push(&mut output);
    }
    output
}

/// Map a timeline frame to the original movement. Preserving the source
/// span matters at cut points, where a re-timed fade could alter contact.
fn phase(clip: &Value, relative: f64, span: f64) -> (f64, f64) {
    let begin = at(clip, "phaseIn", 0.);
    let stop = at(clip, "phaseOut", 1.);
    let fraction = if span == 0. { 0.5 } else { relative / span };
    let t = ((begin + (stop - begin) * fraction) * 1e12).round() / 1e12;
    let original = if span == 0. || stop == begin {
        at(clip, "phaseFrames", span + 1.) - 1.
    } else {
        (span / (stop - begin) * 1e8).round() / 1e8
    };
    (t, original)
}

/// Interpolate orientations instead of endpoint positions. Both limb segments
/// keep their actual lengths during the crossfade, including in profile.
fn arc(a: V, b: V, mix: f64) -> V {
    if mix <= 0. {
        return a;
    }
    if mix >= 1. {
        return b;
    }
    let len = a.len();
    let u = a.unit();
    let v = b.unit();
    let dot = u.dot(v).clamp(-1., 1.);
    if dot > 0.999999 {
        return u.lerp(v, mix).unit() * len;
    }
    let mut tangent = v - u * dot;
    if tangent.len() < 1e-8 {
        let pole = if u.1.abs() < 0.9 { V(0., -1., 0.) } else { UP };
        tangent = pole - u * pole.dot(u);
    }
    let angle = mix * dot.acos();
    (u * angle.cos() + tangent.unit() * angle.sin()) * len
}
/// One upper-body performance rides on the underlying locomotion. No
/// interpolation can reach the root, pelvis, knee or ankle channels.
fn layer_gesture(base: &mut [f64], clip: &Clip<'_>, frame: f64) {
    let Some(event) = clip.event.get("gesture") else {
        return;
    };
    let elapsed = frame - at(event, "offset", 0.);
    let end = at(event, "length", 1.) - 1.;
    if elapsed < 0. || elapsed > end {
        return;
    }
    let (t, span) = phase(event, elapsed, end);
    let mut g = Clip {
        event,
        source: ZERO,
        dest: ZERO,
        t,
        span,
        n: at(event, "cycles", 1.),
        amount: at(event, "strength", 1.),
        action: event["action"].as_str().unwrap_or("still"),
        curve: event["ease"].as_str().unwrap_or("linear"),
        flat: clip.flat,
    };
    let mix = g.envelope() * g.amount.min(1.);
    if mix <= 0. {
        return;
    }
    g.t = ease(g.curve, t);
    // Use a full pose as the destination. Blend its strength once to avoid
    // shrinking the arc twice as a wave settles back into a walk.
    g.amount = g.amount.max(1.);
    let over = pose(&g, 1.);
    let arms = matches!(g.action, "wave" | "point" | "clap");
    if arms {
        base[5] += over[5] * mix;
        base[6] += over[6] * mix;
    }
    for i in 7..=10 {
        let weight = match (g.action, i) {
            ("nod", 9) if event.get("gaze").is_none() => 0.,
            ("nod", 7) if !g.flat => 0.,
            ("wave" | "clap", 8 | 9) if event.get("gaze").is_none() => 0.,
            (_, 10) => mix * 0.68,
            _ => mix,
        };
        base[i] += (over[i] - base[i]) * weight;
    }
    if !arms {
        return;
    }
    let joint = |pose: &[f64], i: usize| V(pose[i], pose[i + 1], pose[i + 2]);
    for (i, d) in [1., -1.].into_iter().enumerate() {
        if g.action != "clap" && !g.active(d) {
            continue;
        }
        let k = 11 + i * 7;
        let shoulder = V(0.378 * d, 0., 1.345);
        let first = joint(base, k);
        let last = joint(&over, k);
        let top = shoulder + arc(first - shoulder, last - shoulder, mix);
        let tip = top + arc(joint(base, k + 3) - first, joint(&over, k + 3) - last, mix);
        base[k..k + 6].copy_from_slice(&[top.0, top.1, top.2, tip.0, tip.1, tip.2]);
        base[k + 6] += (over[k + 6] - base[k + 6]) * mix;
    }
}

pub(super) fn table(v: &Value) -> Value {
    let Some(clips) = v["sequence"].as_array().filter(|c| !c.is_empty()) else {
        return json!([]);
    };
    let n = (v["fps"].as_u64().unwrap() * v["seconds"].as_u64().unwrap()) as usize;
    let mut frames = Vec::with_capacity(n);
    let mut position = ZERO;
    let blank = json!({"action":"still","start":1,"end":n});
    let flat = v["subject"] == "rig2d";
    let mut idx = 0;
    let mut source = ZERO;
    for f in 1..=n {
        while idx < clips.len() && clips[idx]["end"].as_u64().unwrap() < (f as u64) {
            idx += 1;
        }
        let clip = clips
            .get(idx)
            .filter(|c| c["start"].as_u64().unwrap() <= f as u64)
            .unwrap_or(&blank);
        let start = at(clip, "start", 1.);
        let end = at(clip, "end", n as f64);
        if start == f as f64 {
            source = V::raw(&clip["from"], position);
        }
        if std::ptr::eq(clip, &blank) {
            source = position;
        }
        let dest = V::raw(&clip["to"], source);
        let (t, span) = phase(clip, f as f64 - start, end - start);
        let event = Clip {
            event: clip,
            source,
            dest,
            t,
            span,
            n: at(clip, "cycles", 1.),
            amount: at(clip, "strength", 1.),
            action: clip["action"].as_str().unwrap_or("still"),
            curve: clip["ease"].as_str().unwrap_or("linear"),
            flat,
        };
        position = event.position(t);
        // Quantization is 0.1 mm for positions and 0.0001 degrees for rotation.
        let mut solved = pose(&event, event.envelope());
        layer_gesture(&mut solved, &event, f as f64 - start);
        frames.push(
            solved
                .into_iter()
                .map(|x| (x * 10000.).round() as i32)
                .collect::<Vec<_>>(),
        );
    }
    json!(frames)
}

pub(super) fn actor_tables(v: &Value) -> Value {
    Value::Array(
        v["actors"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|actor| {
                let mut data = actor.clone();
                data["fps"] = v["fps"].clone();
                data["seconds"] = v["seconds"].clone();
                table(&data)
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creative::recipe::validate;
    fn point(row: &Value, k: usize) -> V {
        let n = |i: usize| row[i].as_f64().unwrap() / 10000.;
        V(n(k), n(k + 1), n(k + 2))
    }
    fn build(seq: Value) -> Value {
        let r = validate(json!({"subject":"rig3d","fps":24,"seconds":2,"sequence":seq})).unwrap();
        table(&r)
    }
    #[test]
    fn preserves_heel_and_joint_lengths_through_a_step() {
        let frames = build(
            json!([{"id":"move","action":"walk","start":1,"end":48,"from":[-0.6,0,0],"to":[0.6,0,0],"cycles":2,"blend":0}]),
        );
        let p = point(&frames[0], 0) + point(&frames[0], 28);
        for f in 0..=12 {
            let planted = point(&frames[f], 0) + point(&frames[f], 28);
            assert!((p - planted).len() < 0.00045, "heel slipped at {f}");
        }
        for r in frames.as_array().unwrap() {
            assert_eq!(r.as_array().unwrap().len(), 37);
            let knee = point(r, 25);
            let ankle = point(r, 28);
            assert!(ankle.0 - point(r, 34).0 > 0.32, "foot overlap");
            assert!(((knee - V(0.184, 0., 0.78)).len() - V(0.031, 0., -0.3).len()).abs() < 0.0002);
            assert!(((knee - ankle).len() - V(0.021, 0., -0.295).len()).abs() < 0.0002);
        }
    }
    #[test]
    fn trim_keeps_phase_position_and_blend() {
        let part = json!({"id":"a","action":"wave","start":1,"end":48,"from":[-1,0,0],"to":[1,0,0],"cycles":4,"ease":"smooth","blend":4});
        let entire = build(json!([part]));
        let mut a = part.clone();
        a["end"] = json!(24);
        a["phaseOut"] = json!(23. / 47.);
        let mut b = part;
        b["id"] = json!("b");
        b["start"] = json!(25);
        b["phaseIn"] = json!(24. / 47.);
        let split = build(json!([a, b]));
        assert_eq!(entire, split);
    }
    #[test]
    fn all_movements_and_held_position() {
        for action in [
            "walk", "wave", "jump", "bow", "spin", "idle", "still", "nod", "look", "dance", "clap",
            "point", "run", "lean",
        ] {
            let frames = build(
                json!([{"id":"a","action":action,"start":3,"end":42,"from":[0,0,0],"to":[1,0,0]}]),
            );
            assert_eq!(frames.as_array().unwrap().len(), 48);
            assert!((point(&frames[47], 0).0 - 1.).abs() < 0.0001);
            assert!(frames[20].as_array().unwrap().iter().all(Value::is_number));
        }
    }
    #[test]
    fn reject_nonmonotonic_sequence_and_foreign_fields() {
        let good = json!({"id":"a","action":"walk","start":3,"end":20});
        for bad in [
            json!({"id":"a","action":"wave","start":21,"end":30}),
            json!({"id":"b","action":"wave","start":20,"end":30}),
            json!({"id":"b","action":"wave","start":21,"end":30,"phaseIn":0.7,"phaseOut":0.1}),
            json!({"id":"b","action":"wave","start":21,"end":30,"path":"a"}),
            json!({"id":"b","action":"wave","start":21,"end":30,"from":[1,11,0]}),
        ] {
            assert!(validate(json!({"sequence":[good,bad]})).is_err());
        }
    }

    #[test]
    fn overlap_preserves_feet_timing_and_unmasked_arm() {
        let run = json!({"id":"a","action":"run","start":1,"end":48,"from":[-1,0,0],"to":[1,0,0],"cycles":3});
        let original = build(json!([run]));
        for action in ["wave", "point", "look", "clap", "nod"] {
            let mut layer = run.clone();
            layer["gesture"] = json!({"action":action,"offset":5,"length":36,"cycles":2,"side":"R","blend":6,"gaze":"left","ease":"smooth"});
            let mixed = build(json!([layer]));
            assert_ne!(original, mixed);
            for i in 0..48 {
                let a = &original[i];
                let b = &mixed[i];
                if !(6..40).contains(&i) {
                    assert_eq!(a, b, "outside {action} at {i}");
                }
                for k in (0..5).chain(25..37) {
                    assert_eq!(a[k], b[k], "channel {k} in {action}");
                }
                if action != "clap" {
                    for k in 11..if matches!(action, "look" | "nod") {
                        25
                    } else {
                        18
                    } {
                        assert_eq!(a[k], b[k], "unmasked arm in {action}");
                    }
                }
                for (k, d) in [(11, 1.), (18, -1.)] {
                    let top = point(b, k);
                    let tip = point(b, k + 3);
                    assert!(
                        ((top - V(0.378 * d, 0., 1.345)).len() - V(0.192, 0., -0.335).len()).abs()
                            < 0.0002
                    );
                    assert!(((tip - top).len() - V(0.134, 0., -0.3).len()).abs() < 0.0002);
                }
            }
        }
    }
    #[test]
    fn split_and_single_frame_gestures_match_original() {
        let v = json!({"id":"a","action":"walk","start":1,"end":48,"from":[-0.5,0,0],"to":[0.5,0,0],"cycles":2,"gesture":{"action":"point","side":"R","gaze":"left","offset":3,"length":40,"blend":6}});
        let whole = build(json!([v]));
        let mut a = v.clone();
        a["end"] = json!(12);
        a["phaseOut"] = json!(11. / 47.);
        a["gesture"]["phaseOut"] = json!(8. / 39.);
        a["gesture"]["length"] = json!(9);
        let mut b = v.clone();
        b["id"] = json!("b");
        b["start"] = json!(13);
        b["phaseIn"] = json!(12. / 47.);
        b["gesture"]["phaseIn"] = json!(9. / 39.);
        b["gesture"]["offset"] = json!(0);
        b["gesture"]["length"] = json!(31);
        assert_eq!(whole, build(json!([a, b])));
        for f in 4..44 {
            let mut one = v.clone();
            one["start"] = json!(f);
            one["end"] = json!(f);
            one["phaseIn"] = json!((f - 1) as f64 / 47.);
            one["phaseOut"] = one["phaseIn"].clone();
            one["phaseFrames"] = json!(48);
            one["gesture"]["offset"] = json!(0);
            one["gesture"]["length"] = json!(1);
            one["gesture"]["phaseIn"] = json!((f - 4) as f64 / 39.);
            one["gesture"]["phaseOut"] = one["gesture"]["phaseIn"].clone();
            one["gesture"]["phaseFrames"] = json!(40);
            assert_eq!(whole[f - 1], build(json!([one]))[f - 1]);
        }
    }
    #[test]
    fn invalid_or_nested_gesture_never_reaches_solver() {
        for g in [
            json!({"offset":0,"length":13,"action":"jump"}),
            json!({"offset":6,"length":13,"action":"wave"}),
            json!({"offset":0.3,"length":13,"action":"clap"}),
            json!({"offset":0,"length":0,"action":"look"}),
            json!({"offset":0,"length":1,"action":"look","gesture":{}}),
            json!({"offset":0,"length":1,"action":"look","phaseFrames":460}),
            json!({"offset":0,"length":1,"action":"look","phaseIn":0.9,"phaseOut":0.1}),
            json!({"offset":0,"length":1,"action":"look","from":[1,0,0]}),
            json!({"offset":0,"length":1,"action":"wave","path":"x"}),
        ] {
            assert!(validate(
                json!({"sequence":[{"id":"x","start":5,"end":22,"action":"walk","gesture":g}]})
            )
            .is_err());
        }
    }
}
