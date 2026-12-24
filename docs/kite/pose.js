/* Moves to poses: the app's own solver (motion.rs), converted for the web. Positions are in metres, angles in degrees. */
const { PI, sin, cos, sqrt, abs, min, max, floor, ceil, acos, hypot } = Math, TAU = 2 * PI, UP = [0, 0, 1];
const plus = (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]], minus = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]], times = (a, n) => [a[0] * n, a[1] * n, a[2] * n];
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2], len = a => sqrt(dot(a, a)), cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const norm = a => times(a, 1 / max(len(a), 1e-9)), lerp = (a, b, t) => plus(a, times(minus(b, a), t)), flat = a => [a[0], a[1], 0], unit = x => min(1, max(0, x)), rad = x => x * PI / 180, wrap = x => x - floor(x);
const smooth = x => (x = unit(x), x * x * (3 - 2 * x));
const ease = (name, t) => { const x = unit(t); return name === 'smooth' ? smooth(x) : name === 'in' ? x * x : name === 'out' ? 1 - (1 - x) * (1 - x) : name === 'hold' ? (x < 1 ? 0 : 1) : x; };

/** Two rigid links that reach for a point and keep their lengths. */
function ik(root, target, pole, l1, l2) {
  const way = minus(target, root), axis = norm(way), dir = len(axis) < .5 ? [0, 0, -1] : axis, dist = min(l1 + l2 - 1e-6, max(abs(l1 - l2) + 1e-6, len(way)));
  pole = minus(pole, times(dir, dot(dir, pole))); if (len(pole) < 1e-5) pole = cross(dir, abs(dir[0]) < .75 ? [1, 0, 0] : UP);
  const along = (dist * dist + l1 * l1 - l2 * l2) / (2 * dist);
  return [plus(plus(root, times(dir, along)), times(norm(pole), sqrt(max(0, l1 * l1 - along * along)))), plus(root, times(dir, dist))];
}
function arm(angle, dx, z, y, d) { const a = rad(angle), s = rad(y), down = dx * sin(a) + z * cos(a); return [(dx * cos(a) - z * sin(a)) * d, -down * sin(s), down * cos(s)]; }

const place = (c, t) => lerp(c.source, c.dest, ease(c.curve, t)), side = c => c.event.side === 'R' ? -1 : 1, active = (c, d) => d === side(c) || c.event.side === 'both';
function envelope(c) { const fade = min(c.event.blend ?? min(c.span * .16, 5), c.span * .5); return fade < 1e-5 || c.span <= 1 ? 1 : smooth(min(c.t, 1 - c.t) * c.span / fade); }

/** A foot stays where it lands until it is lifted again. */
function step(c, d, cycles, weight) {
  const run = c.action === 'run', offset = d > 0 ? 0 : .5, at = c.t * cycles + offset, local = wrap(at), plant = run ? .38 : .57, mid = (floor(at) + plant * .5 - offset) / cycles, swing = unit((local - plant) / (1 - plant));
  const anchor = t => { const p = place(c, t), s = .5 / cycles; p[0] += d * max(0, (max(abs(p[0] - place(c, t + s)[0]), abs(p[0] - place(c, t - s)[0])) - .104) * .5); return p; };
  let move = flat(minus(lerp(anchor(mid), anchor(mid + 1 / cycles), smooth(swing)), place(c, c.t)));
  if (len(flat(minus(c.dest, c.source))) < .01) move = [0, -(run ? .216 : .139) * (1 - 2 * min(1, local / plant) + 2 * smooth(swing)), 0];
  return times(plus(move, times(UP, sin(PI * swing) ** 2 * (run ? .178 : .117))), weight);
}

const THIGH = len([.031, 0, -.3]), SHIN = len([.021, 0, -.295]), REACH = THIGH + SHIN - .0002;
function pose(c, weight) {
  const { t, action, event } = c, sign = side(c), run = action === 'run', moving = run || action === 'walk', strength = min(2, weight * c.amount), path = minus(c.dest, c.source), travel = len(flat(path));
  const speed = c.curve === 'smooth' ? 1.5 : c.curve === 'in' || c.curve === 'out' ? 2 : 1, stride = abs(path[0]) > travel * .5 ? (run ? .76 : .605) : run ? 1.21 : .84;
  const cycles = moving ? max(c.n, min(12, ceil(travel * speed / stride))) : c.n, q = t * TAU * cycles, wave = sin(q), pause = cos(q);
  let chest = 0, bow = 0, head = 0, gaze = 0, nod = 0, tip = 0, yaw = 0, bounce = 0, lift = 0, lean = 0, crouch = 0; const feet = [[0, 0, 0], [0, 0, 0]];
  switch (action) {
    case 'idle': chest = 2 * wave; head = 3.5 * sin(q + .7); tip = 5 * sin(q - 1); crouch = .006 * (1 - pause); break;
    case 'wave': chest = 4.2 * sign; head = (-10 + wave * 3) * sign; tip = 9 * sin(q - .8); break;
    case 'jump': { const p = wrap(t * c.n), u = unit((p - .205) / .6);
      lift = .292 * 4 * u * (1 - u) * min(1.12, c.amount); crouch = (.111 * Math.exp(-(((p - .145) / .064) ** 2)) + .098 * Math.exp(-(((p - .864) / .057) ** 2))) * strength;
      tip = 18 * sin(q - .75); head = -8 * wave; bow = 12 * pause; nod = -6 * pause; break; }
    case 'walk': case 'run': [1, -1].forEach((d, i) => { feet[i] = step(c, d, cycles, weight * min(1, c.amount)); });
      crouch = (run ? .076 : .059) * strength; bounce = -(run ? .042 : .023) * sin(2 * q - .42) * strength; tip = run ? 14 * sin(q * 2 - .7) : 7 * wave;
      chest = run ? 6 * wave : 3.7 * wave; head = -chest * .72; nod = 2 * sin(2 * q - .58); bow = run ? 13 : 4; break;
    case 'bow': { const a = (1 - pause) * .5; bow = 32 * a; nod = 17 * a; head = 8 * a; tip = -15 * a; break; }
    case 'lean': lean = .105 * sign * strength; chest = -16 * sign; head = 9 * sign; tip = 10 * sin(q - .4); break;
    case 'nod': nod = 16 * wave; tip = 5 * sin(q - .4); break;
    case 'look': head = -5 * sign; tip = 7 * sin(q - .2); break;
    case 'dance': lean = .136 * wave * strength; chest = -18 * wave; head = 12 * sin(q - .72); tip = 19 * cos(q - 1); crouch = (.093 * abs(pause) + .017) * strength; gaze = 15 * sin(q - .9); break;
    case 'clap': head = 5 * pause; tip = 10 * sin(q - .55); bow = 3.5 * (1 - pause); break;
    case 'point': head = -7.5 * sign; chest = -6 * sign; gaze = 21 * sign; break;
    case 'spin': yaw = 360 * c.n * ease(c.curve, t) * sign * c.amount; tip = 15 * wave; break;
  }
  if (event.gaze !== undefined || action === 'look') switch (event.gaze ?? 'right') {
    case 'left': gaze = -28; break; case 'right': gaze = 28; break; case 'up': nod -= 19; break; case 'down': nod += 19; break; case 'camera': gaze = 0; nod = 1; break;
  }
  let bob = bounce - crouch; /* The body sinks only as far as the planted legs need. */
  [1, -1].forEach((d, i) => { const h = plus(flat(feet[i]), [.052 * d - lean, 0, 0]); bob = min(bob, max(-.25, sqrt(max(0, REACH * REACH - dot(h, h))) - .595 + feet[i][2])); });
  const out = [...plus(place(c, t), [lean, 0, lift + bob]), yaw, 0, chest * strength, bow * strength, head * strength, nod * strength, gaze * strength, tip * strength];
  for (const d of [1, -1]) {
    let a = 0, b = 0, hand = 0, pitch = 0, goal = null; const on = active(c, d);
    switch (action) {
      case 'wave': if (on) { a = 67; b = 63 + wave * 26; hand = wave * 18; } else { a = -4 * wave; b = 11; } break;
      case 'point': if (on) { a = 62; b = 6; hand = 6; } break;
      case 'jump': a = 9 + 85 * smooth(lift / .23); b = 28 * lift / .292; hand = 8 * wave; break;
      case 'walk': case 'run': pitch = (run ? 42 : 24) * wave * d; b = run ? 17 : 8; break;
      case 'clap': { const k = unit((1 - pause) * .628); goal = [d * (.613 - .463 * k), -.432 - .109 * k, 1.34 + .043 * wave]; break; }
      case 'dance': a = 56 + d * 44 * wave; b = 53 + 27 * sin(q - .54); hand = 28 * pause; break;
      case 'spin': a = 27; b = 7; break;
      case 'idle': a = 3 * wave; b = 3 * pause; break;
      case 'bow': b = 8 * (1 - pause); pitch = 12 * (1 - pause); break;
      case 'lean': a = on ? 35 : 1; b = 14; break;
    }
    const shoulder = [.378 * d, 0, 1.345], upper = arm(a * strength, .192, -.335, pitch * strength, d), lower = arm((a + b) * strength, .134, -.3, (pitch - (run ? 43 : moving ? 14 : 0)) * strength, d);
    let elbow = plus(shoulder, upper), wrist = plus(elbow, lower); if (goal) [elbow, wrist] = ik(shoulder, lerp(wrist, goal, min(1, strength)), [d * .46, -.08, -.9], len(upper), len(lower));
    out.push(...elbow, ...wrist, hand * d * strength);
  }
  [1, -1].forEach((d, i) => { const [knee, ankle] = ik([d * .184, 0, .78], plus([.236 * d - lean, 0, .185 - bob], feet[i]), [d * .22, -1, 0], THIGH, SHIN); out.push(...knee, ...ankle); });
  return out;
}

/** Where a frame falls inside its move, even after the move was cut. */
function phase(clip, relative, span) {
  const a = clip.phaseIn ?? 0, b = clip.phaseOut ?? 1, f = span === 0 ? .5 : relative / span;
  return [Math.round((a + (b - a) * f) * 1e12) / 1e12, span === 0 || b === a ? (clip.phaseFrames ?? span + 1) - 1 : Math.round(span / (b - a) * 1e8) / 1e8];
}
/** Turns a limb instead of sliding its end, so it keeps its length. */
function arc(a, b, mix) {
  if (mix <= 0) return a; if (mix >= 1) return b; const n = len(a), u = norm(a), v = norm(b), d = min(1, max(-1, dot(u, v))); if (d > .999999) return times(norm(lerp(u, v, mix)), n);
  let side = minus(v, times(u, d)); if (len(side) < 1e-8) { const p = abs(u[1]) < .9 ? [0, -1, 0] : UP; side = minus(p, times(u, dot(p, u))); }
  const w = mix * acos(d); return times(plus(times(u, cos(w)), times(norm(side), sin(w))), n);
}
/** A gesture on top of a move: wave while walking. */
function overlay(base, clip, frame) {
  const e = clip.event.gesture; if (!e) return; const elapsed = frame - (e.offset ?? 0), end = (e.length ?? 1) - 1; if (elapsed < 0 || elapsed > end) return;
  const [t, span] = phase(e, elapsed, end), g = { event: e, source: [0, 0, 0], dest: [0, 0, 0], t, span, n: e.cycles ?? 1, amount: e.strength ?? 1, action: e.action ?? 'still', curve: e.ease ?? 'linear' };
  const mix = envelope(g) * min(1, g.amount); if (mix <= 0) return; g.t = ease(g.curve, t); g.amount = max(1, g.amount);
  const over = pose(g, 1), arms = g.action === 'wave' || g.action === 'point' || g.action === 'clap'; if (arms) { base[5] += over[5] * mix; base[6] += over[6] * mix; }
  for (let i = 7; i <= 10; i++) base[i] += (over[i] - base[i]) * ((g.action === 'nod' && ((i === 9 && e.gaze === undefined) || i === 7)) || ((g.action === 'wave' || g.action === 'clap') && (i === 8 || i === 9) && e.gaze === undefined) ? 0 : i === 10 ? mix * .68 : mix);
  if (!arms) return; const joint = (p, i) => p.slice(i, i + 3);
  [1, -1].forEach((d, i) => {
    if (g.action !== 'clap' && !active(g, d)) return; const k = 11 + i * 7, shoulder = [.378 * d, 0, 1.345], first = joint(base, k), last = joint(over, k);
    const top = plus(shoulder, arc(minus(first, shoulder), minus(last, shoulder), mix)), tipTo = plus(top, arc(minus(joint(base, k + 3), first), minus(joint(over, k + 3), last), mix));
    base.splice(k, 6, ...top, ...tipTo); base[k + 6] += (over[k + 6] - base[k + 6]) * mix;
  });
}
/** Every frame of a take, as 37 numbers each. */
export function poses(v) {
  const clips = v.sequence, n = v.fps * v.seconds, rows = [], blank = { action: 'still', start: 1, end: n }; let position = [0, 0, 0], source = [0, 0, 0], i = 0;
  for (let f = 1; f <= n; f++) {
    while (i < clips.length && clips[i].end < f) i++;
    const e = clips[i]?.start <= f ? clips[i] : blank, start = e.start; if (start === f) source = e.from ?? position; if (e === blank) source = position;
    const [t, span] = phase(e, f - start, e.end - start), c = { event: e, source, dest: e.to ?? source, t, span, n: e.cycles ?? 1, amount: e.strength ?? 1, action: e.action, curve: e.ease ?? 'linear' };
    position = place(c, t); const row = pose(c, envelope(c)); overlay(row, c, f - start); rows.push(row);
  }
  return rows;
}
