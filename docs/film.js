// Sixteen Sunsets: the story on the front page. One WebGL picture behind ordinary scrolling. No dependencies.
// The sets were modeled and lit in Blender. Sky, clouds, stars, and Earth are drawn here, live.
import { CHUNK, SHADERS } from './film-shaders.js?v=20261225v1';

const root = document.documentElement, reel = document.querySelector('.reel');
const $ = s => reel.querySelector(s), $$ = s => [...reel.querySelectorAll(s)];
const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v)), mix = (a, b, k) => a + (b - a) * k;
const seg = (t, a, b) => clamp((t - a) / (b - a)), ease = x => x * x * (3 - 2 * x), soft = (t, a, b) => ease(seg(t, a, b));
const blend = (a, b, k) => a.map((v, i) => mix(v, b[i], k));
const version = new URL(import.meta.url).search;

/* ---------- time: every beat and every line knows when it is on screen, in screens of scrolling ---------- */
let total = 0;
const beats = $$('.beat').map(el => { const b = { el, name: el.dataset.beat, start: total, len: +el.dataset.len }; total += b.len; return b; });
const at = Object.fromEntries(beats.map(b => [b.name, b.start]));
const cues = beats.flatMap(b => [...b.el.querySelectorAll('[data-in]')].map(el => ({ el, a: b.start + +el.dataset.in, b: b.start + +el.dataset.out, on: -1 })));

const small = matchMedia('(max-width: 700px)');
const canvas = $('.lens'), gate = $('.gate');
const gl = canvas.getContext('webgl2', { antialias: false, alpha: false, powerPreference: 'high-performance', failIfMajorPerformanceCaveat: true });
if (!gl) throw Error('No WebGL 2');

/* ---------- pictures ---------- */
const sharp = gl.getExtension('EXT_texture_filter_anisotropic');
// Slim phones get only the columns of each picture that they can show.
const CUT = { moon: [.26, .80], garage: [.40, .94], drawing: [.20, .74], set: [0, 1], laptop: [.36, .92], real: [.26, .80], hill: [.42, .88], window: [0, .92] };
const FILES = {
  'hill-sun': 'hill', 'hill-sky': 'hill', 'hill-lamp': 'hill', clouds: 'clouds', ridges: 'data',
  'moon-close': 'moon', 'moon-bench': 'moon', 'garage-night': 'garage', 'garage-lit': 'garage', 'garage-scan': 'garage', drawing: 'drawing',
  'set-lamp': 'set', 'set-key': 'set', 'set-rim': 'set', 'set-rest': 'set', laptop: 'laptop', 'app-live': 'whole', 'app-edit': 'whole',
  'real-moon': 'real', 'real-empty': 'real', 'real-fire': 'real', rocket: 'real', flight: 'whole',
  'window-inside': 'window', 'window-sun': 'window', 'window-earth': 'window', 'twin-inside': 'whole', 'twin-sun': 'whole', 'twin-earth': 'whole',
};
const NEED = {
  hill: ['hill-sun', 'hill-sky', 'hill-lamp', 'clouds', 'ridges'], moon: ['moon-close', 'moon-bench', 'garage-night', 'drawing'], room: ['garage-lit', 'garage-scan', 'garage-night'],
  light: ['set-lamp', 'set-key', 'set-rim', 'set-rest'], app: ['laptop', 'app-live', 'set-lamp', 'set-rest'], launch: ['laptop', 'app-live', 'set-lamp', 'set-rest', 'real-moon', 'real-empty', 'real-fire', 'rocket', 'flight'],
  edit: ['laptop', 'app-edit', 'flight'], orbit: ['hill-sun', 'hill-sky', 'hill-lamp', 'clouds', 'ridges'], window: ['window-inside', 'window-sun', 'window-earth', 'twin-inside', 'twin-sun', 'twin-earth'],
};
let slim = false;
const phone = small.matches, T = {}, loading = {}, uploads = [], wait = ms => new Promise(go => setTimeout(go, ms));
/** Connections drop, so each picture gets five tries, further apart each time. */
async function get(url) {
  for (let pause = 250; !lost; pause *= 2.5) {
    const answer = await fetch(url).catch(() => null), blob = answer?.ok && await answer.blob().catch(() => null);
    if (blob) return blob;
    if (pause > 9000) break;
    await wait(pause);
  }
  throw Error('Could not load ' + url);
}
function load(name) {
  return loading[name] ||= (async () => {
    const kind = FILES[name], cut = slim && CUT[kind] ? '-m' : '', file = name === 'ridges' ? 'ridges.png' : `${name}${cut}.avif`;
    const blob = await get(`assets/film/${file}${version}`);
    const bitmap = await createImageBitmap(blob, { premultiplyAlpha: 'none', colorSpaceConversion: 'none' });
    if (id) await new Promise(go => uploads.push(go)); // While the film runs, at most one picture goes to the graphics card per frame.
    const tex = gl.createTexture(), data = kind === 'data', app = name.startsWith('app-');
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false); gl.pixelStorei(gl.UNPACK_COLORSPACE_CONVERSION_WEBGL, gl.NONE);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, bitmap);
    if (!data) gl.generateMipmap(gl.TEXTURE_2D);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, data ? gl.NEAREST : gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, data ? gl.NEAREST : gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, name === 'clouds' ? gl.MIRRORED_REPEAT : gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    if (app && sharp) gl.texParameterf(gl.TEXTURE_2D, sharp.TEXTURE_MAX_ANISOTROPY_EXT, 8);
    T[name] = { tex, w: bitmap.width, h: bitmap.height, bitmap: name.startsWith('set-') ? bitmap : null };
    return T[name];
  })().catch(e => { setTimeout(() => delete loading[name], 8000); throw e; });
}
const ready = name => NEED[name].every(n => T[n]);

/* ---------- programs ---------- */
const VERTEX = '#version 300 es\nin vec2 p;out vec2 uv;void main(){uv=vec2(p.x*.5+.5,.5-p.y*.5);gl_Position=vec4(p,0.,1.);}';
const made = {};
function program(name) {
  if (made[name]) return made[name];
  const p = gl.createProgram();
  for (const [type, text] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, CHUNK + SHADERS[name]]]) { const s = gl.createShader(type); gl.shaderSource(s, text); gl.compileShader(s); gl.attachShader(p, s); if (!gl.getShaderParameter(s, gl.COMPILE_STATUS) && !gl.isContextLost()) throw Error(name + ': ' + gl.getShaderInfoLog(s)); }
  gl.bindAttribLocation(p, 0, 'p'); gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS) && !gl.isContextLost()) throw Error(name + ': ' + gl.getProgramInfoLog(p));
  const where = {}, n = gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS);
  for (let i = 0; i < n; i++) { const u = gl.getActiveUniform(p, i); where[u.name.replace('[0]', '')] = [gl.getUniformLocation(p, u.name), u.type, u.size]; }
  return made[name] = { p, where };
}
gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);

// Smooth tiling noise for clouds, coasts, and city lights on the live Earth.
const NOISE = (() => {
  const n = 256, d = new Uint8Array(n * n * 4); let s = 90210;
  for (let i = 0; i < d.length; i++) { s = Math.imul(s ^ s >>> 15, 2246822519) + 1013904223 | 0; d[i] = s >>> 24; }
  const tex = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, tex); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, n, n, 0, gl.RGBA, gl.UNSIGNED_BYTE, d); gl.generateMipmap(gl.TEXTURE_2D);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR); return { tex };
})();
// The picture inside the app is itself a scene, drawn here first.
const INNER = (() => { const w = 1280, h = 720, tex = gl.createTexture(), fbo = gl.createFramebuffer(); gl.bindTexture(gl.TEXTURE_2D, tex); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, null); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE); gl.bindFramebuffer(gl.FRAMEBUFFER, fbo); gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0); gl.bindFramebuffer(gl.FRAMEBUFFER, null); return { tex, fbo, w, h }; })();

let W = 1, H = 1, band = 1, clock = 0, target = null;
/** Draws one full-screen pass. Pictures are given by name or handle; everything else is a number or a list. */
function pass(name, alpha, view, u = {}, cut) {
  if (alpha <= .001) return;
  const { p, where } = program(name); gl.useProgram(p); let unit = 0;
  const all = { px: target ? [target.w, target.h] : [W, H], T: clock, alpha, view, band: target ? 1 : band, scrim: target ? 0 : scrim, low, opening: target ? 0 : opening, flip: target ? 1 : 0, crop: slim && CUT[cut] ? CUT[cut] : [0, 1], ...u };
  for (const [k, [loc, type, size]] of Object.entries(where)) {
    const v = all[k];
    if (type === gl.SAMPLER_2D) { gl.activeTexture(gl.TEXTURE0 + unit); gl.bindTexture(gl.TEXTURE_2D, (typeof v === 'string' ? T[v] : v)?.tex || null); gl.uniform1i(loc, unit++); }
    else if (v === undefined) throw Error(`${name} needs ${k}`);
    else if (type === gl.FLOAT) size > 1 ? gl.uniform1fv(loc, v) : gl.uniform1f(loc, v);
    else if (type === gl.FLOAT_VEC2) gl.uniform2fv(loc, v);
    else if (type === gl.FLOAT_VEC3) gl.uniform3fv(loc, v.flat ? v.flat() : v);
    else gl.uniform4fv(loc, v.flat ? v.flat() : v);
  }
  gl.drawArrays(gl.TRIANGLES, 0, 3);
}
const into = (t, draw) => { target = t; gl.bindFramebuffer(gl.FRAMEBUFFER, t.fbo); gl.viewport(0, 0, t.w, t.h); draw(); target = null; gl.bindFramebuffer(gl.FRAMEBUFFER, null); gl.viewport(0, 0, W, H); };
let scrim = 0, low = .46, opening = 0, free = .8; // How much the picture darkens behind the words, where that starts, and how far down is clear of captions.

/* ---------- cameras ---------- */
const shape = () => target ? target.w / target.h : W / (H * band);
/** The part of a picture that fills the screen: [x, y, width, height] in the picture. */
function cover(fx, fy, zoom = 1, cut, aspect = 16 / 9) {
  const a = shape(); let w = a > aspect ? 1 : a / aspect, h = a > aspect ? aspect / a : 1; w /= zoom; h /= zoom;
  const [l, r] = slim && CUT[cut] ? CUT[cut] : [0, 1];
  if (w > r - l) { h *= (r - l) / w; w = r - l; } // A slim picture fills the screen from what it has, never past its own edge.
  return [clamp(fx - w / 2, l, r - w), clamp(fy - h / 2, 0, 1 - h), w, h];
}
/** Puts a rectangle of the picture on screen at a given width, centered on x, y of the screen. */
function place(r, share, x, y, aspect = 16 / 9) { const w = r[2] / share, h = w * aspect / shape(); return [r[0] + r[2] / 2 - x * w, r[1] + r[3] / 2 - y * h, w, h]; }

// Three stills from one fixed eye, so zooming between them is exact. Values are each lens's projection.
const EYE = { 'moon-close': [8.0667, 14.3407, 1.6288, -.5891], 'moon-bench': [2.9944, 5.3235, .6046, -.2070], 'garage-night': [1.2222, 2.1728, 0, 0] };
const rays = ([px, py, sx, sy]) => ({ x: sx / px, y: sy / py, w: 1 / px });
const seen = (n, c) => { const [px, py, sx, sy] = EYE[n], h = c.w / shape(), u = x => (px * x - sx + 1) / 2, v = y => 1 - (py * y - sy + 1) / 2, l = u(c.x - c.w), t = v(c.y + h); return [l, t, u(c.x + c.w) - l, v(c.y - h) - t]; };
/** Between two framings along one straight zoom: the picture grows around a single fixed point. */
function dolly(a, b, k) { const w = a.w * (b.w / a.w) ** k, m = Math.abs(b.w - a.w) < 1e-9 ? k : (w - a.w) / (b.w - a.w); return { x: mix(a.x, b.x, m), y: mix(a.y, b.y, m), w }; }
const reframe = (n, fx, fy, share) => { const c = rays(EYE[n]), full = shape() > 16 / 9 ? 1 : shape() * 9 / 16; const [px, py, sx, sy] = EYE[n]; return { x: (fx * 2 - 1 + sx) / px, y: ((1 - fy) * 2 - 1 + sy) / py, w: c.w * full * share }; };

/* ---------- light on the hill ---------- */
const hex = s => s.split(' ').map(h => [1, 3, 5].map(i => (parseInt(h.slice(i, i + 2), 16) / 255) ** 2.2));
const LIGHT = [
  { sky: hex('#ffb877 #fb9d66 #d07f72 #86637c #424870 #1a2242'), S: [3, 1.12, .46], K: [.17, .125, .20], G: [1.7, .74, .27], disc: [1], far: hex('#d98e6a'), near: hex('#3a2b3c'), mist: hex('#ffb27c'), hs: [1.35, .56, .20], hk: [.105, .085, .120], hl: [.50, .25, .085], star: [0] },
  { sky: hex('#b8705a #8a5d66 #54496a #2f3859 #18213e #0a0f22'), S: [.56, .185, .13], K: [.034, .038, .064], G: [.22, .08, .045], disc: [0], far: hex('#5d4a5f'), near: hex('#141826'), mist: hex('#7a5f72'), hs: [0, 0, 0], hk: [.026, .031, .056], hl: [1, .50, .17], star: [.8] },
  { sky: hex('#272b38 #1d212e #141925 #0d121c #080b14 #04060b'), S: [.030, .024, .034], K: [.0085, .0098, .0165], G: [0, 0, 0], disc: [0], far: hex('#1c2130'), near: hex('#090c14'), mist: hex('#232836'), hs: [0, 0, 0], hk: [.008, .010, .018], hl: [1, .50, .17], star: [1.35] },
];
/** Time of day: 0 is sunset, 1 is dusk, 2 is night. */
function hour(h) { const i = Math.min(1, Math.floor(h)), k = clamp(h - i), a = LIGHT[i], b = LIGHT[i + 1], o = {}; for (const n in a) o[n] = blend(a[n].flat(), b[n].flat(), k); return o; }

const RECT = { live: [264 / 1440, 107.75 / 900, 1176 / 1440, 661.5 / 900], edit: [772 / 2880, 92 / 1800, 1856 / 2880, 1044 / 1800] }; // Where the picture sits in each photo of the app.
const SCREEN = [.45997, .25496, .36006, .40008]; // The laptop's screen in its shot.
const TWIN = [.6291, .4381, .8449, .8331];
let weights = [1, .03, .10], blink = 1;

/* ---------- the scenes. t counts screens from the start of each beat ---------- */
const pose = (x, y, zoom, dx = 0) => { const v = cover(x, y, zoom, 'hill'); v[0] += dx; return v; };
function hillside(alpha, view, h, sun, extra = {}) { pass('hill', alpha, view, { lampA: 'hill-lamp', sunA: 'hill-sun', skyA: 'hill-sky', clouds: 'clouds', ridges: 'ridges', ...hour(h), sunh: sun, craft: [-9, -9, 0], spark: [-9, -9, 0], glow: blink, ...extra }, 'hill'); }
const SCENES = {
  hill(t, a) {
    const push = soft(t, 0, 1.4), dip = soft(t, 1.35, 2.05), night = soft(t, 1.9, 2.55), go = seg(t, 2.36, 2.74) ** 1.7;
    let v = pose(tall() ? mix(.66, .695, push) : mix(.5, .575, push), tall() ? mix(.49, .42, push) : .5, tall() ? mix(1.16, 1.12, push) : mix(1.0, 1.10, push));
    v[1] -= .09 * soft(t, .4, 1) * (1 - soft(t, 1.3, 1.9)) * (phone ? .5 : 1); // Look up after the light that crosses the sky.
    if (go > 0) v = blend(v, place([.797, .419, .041, .067], 1.0, .5, .5), 1 - (1 - go) ** (1 + go)); // Into the lit window.
    const s = seg(t, .30, 1.36), dot = [mix(.18, .92, s), .30 - .235 * Math.sin(Math.PI * (.12 + s * .76)), Math.sin(Math.PI * s) ** .5 * 1.1];
    hillside(a, v, dip + night * .9, mix(.142, .005, soft(t, .5, 2.0)), { craft: s > 0 && s < 1 ? dot : [-9, -9, 0] });
    if (go > .55) pass('fill', a * soft(go, .62, 1), v, { color: [.98, .70, .34] });
  },
  moon(t, a) {
    const near = reframe('moon-close', phone ? .40 : .56, .53, phone ? .92 : .80), bench = reframe('moon-close', phone ? .42 : .5, .5, phone ? 1.1 : .98), wide = { x: 0, y: 0, w: rays(EYE['garage-night']).w * (shape() > 16 / 9 ? 1 : shape() * 9 / 16) };
    const c0 = dolly(near, bench, soft(t, 0, .55)), c = dolly(c0, phone ? reframe('garage-night', .62, .53, 1) : wide, soft(t, .5, 1.62));
    pass('plate', a, seen('garage-night', c), { a: 'garage-night', feather: 0 }, 'garage');
    if (c.w < rays(EYE['moon-bench']).w * 1.6) pass('plate', a, seen('moon-bench', c), { a: 'moon-bench', feather: .05 }, 'moon');
    if (c.w < rays(EYE['moon-close']).w * 1.6) pass('plate', a, seen('moon-close', c), { a: 'moon-close', feather: .05 }, 'moon');
    const d = seg(t, 1.60, 1.66); if (d > 0) pass('plate', a * d, cover(tall() ? mix(.42, .55, soft(t, 1.76, 2.42)) : .5, .5, mix(1.10, 1.02, soft(t, 1.6, 2.5)), 'drawing'), { a: 'drawing', feather: 0 }, 'drawing');
  },
  room(t, a) {
    const back = soft(t, 1.22, 1.84), hit = seg(t, 1.84, 2.0), bump = hit > 0 && hit < 1 ? Math.sin(hit * 18) * (1 - hit) * .0035 : 0;
    const v = cover(phone ? .64 : .53, .5, mix(phone ? 1.12 : 1.16, 1.0, back) + bump, 'garage'), on = soft(t, .02, .22);
    if (on < 1) pass('plate', a, v, { a: 'garage-night', feather: 0 }, 'garage');
    pass('plate', a * on, v, { a: 'garage-lit', feather: 0 }, 'garage');
    const s = seg(t, 1.12, 1.80), w = soft(t, 1.88, 2.1) * (1 - soft(t, 2.5, 2.7));
    pass('scan', a, v, { a: 'garage-scan', sweep: s * 1.15, hold: soft(t, 1.66, 1.84) * (1 - soft(t, 2.0, 2.2)) * .55, wall: w }, 'garage');
  },
  light(t, a) { set(a, cover(phone ? .52 : .5, phone ? .5 : mix(.5, .58, soft(t, 0, .3)), mix(1.0, 1.13, soft(t, 0, 1.7)), 'set'), weights); },
  app(t, a) { screen(a, 'app-live', RECT.live, dollyIn(t), v => set(1, v, weights), 0); },
  launch(t, a) {
    // Through the app's picture, until the flour is gone.
    const zoom = soft(t, 0, .42), real = soft(t, .34, .62);
    if (real < 1) screen(a, 'app-live', RECT.live, dollyIn(2.1 + zoom), v => set(1, v, blend(weights, [1, .03, .10], soft(t, 0, .34))), 1);
    if (real <= 0) return;
    const go = seg(t, 1.12, 1.72), lift = go ** 2.1 * 1.25, cam = soft(t, 1.2, 1.74), cut = t >= 1.74;
    if (!cut) {
      const v = cover(phone ? mix(.5, .53, soft(t, .62, 1.1)) : .5, .5, mix(1.0, 1.06, soft(t, .4, 1.1)), 'real'); v[1] -= cam * .62; const shake = go > 0 ? go * .0016 : 0; v[0] += Math.sin(clock * 71) * shake; v[1] += Math.sin(clock * 83 + 2) * shake;
      pass('moonscape', a * real, v, { still: 'real-moon', empty: 'real-empty', fireA: 'real-fire', rocket: 'rocket', fly: go > 0 ? 1 : 0, lift, fire: seg(t, 1.06, 1.16) * (1 - soft(t, 1.5, 1.74) * .85), dust: go, noise: NOISE }, 'real');
    } else flight(a, soft(t, 1.74, 2.8), t);
  },
  edit(t, a) { screen(a, 'app-edit', RECT.edit, dollyOut(t), () => flight(1, 1, 2.8 + t), 1 - soft(t, .5, .72)); },
  orbit(t, a) {
    const up = soft(t, .22, 1.02), v = pose(.575, .5, 1.02); v[1] -= up * 1.15;
    if (up < 1) hillside(a, v, 2, -.2, { spark: [.8505, mix(.322, -.72, ease(seg(t, .16, 1.0))), seg(t, .14, .2)] });
    const s = soft(t, .66, 1.02);
    pass('space', a * s, [0, 0, 1, 1], { ...earth(mix(.42, .08, soft(t, .7, 1.9)), -.125, -.34, 1.6 + clock * .004), climb: 1 - soft(t, .66, 1.12), spark: [.5, mix(.86, .23, ease(seg(t, .94, 1.92))), soft(t, .92, 1.0) * (1 - soft(t, 1.84, 1.96))], ping: seg(t, 1.86, 2), blink: 0, noise: NOISE });
  },
  window(t, a) {
    const home = soft(t, 1.80, 1.98);
    if (home < 1) {
      // Several sunsets pass while the page scrolls, never faster than about one a second, and the last one stays.
      const v = cover(tall() ? mix(.235, .64, soft(t, .84, 1.16)) : .53, .5, mix(1.12, 1.0, soft(t, 0, 1.4)), 'window'), e = dayAt(t), warm = Math.exp(-(((e - .02) / .10) ** 2)), day = soft(e, -.03, .16);
      const b = t > 1.02 && t < 1.98 ? (Math.floor((t - 1.14) / .10) % 2 === 0 || t > 1.66 ? 1 : 0) * soft(t, 1.02, 1.08) : 0;
      pass('window', a * (1 - home), v, { ...earth(mix(.20, .335, soft(t, .86, 1.16)), e, mix(.03, .12, soft(t, 0, .8)), 4.2 + clock * .006), home: [.4755, .628], sunA: 'window-sun', earthA: 'window-earth', inside: 'window-inside', twinSun: 'twin-sun', twinEarth: 'twin-earth', twinInside: 'twin-inside', box: TWIN, floaty: [Math.sin(clock * .31) * .006, Math.sin(clock * .43 + 1) * .010, Math.sin(clock * .27) * .035], warm, day, blink: b, noise: NOISE }, 'window');
    }
    if (home > 0) {
      const s = seg(t, 1.95, 2.95), v = pose(tall() ? .68 : mix(.585, .56, soft(t, 1.8, 3.4)), tall() ? .44 : .5, mix(1.12, 1.0, soft(t, 1.8, 3.2))); v[1] -= .05 * soft(t, 1.95, 2.5);
      const g = Math.exp(-(((s - .52) / .10) ** 2)); hillside(a * home, v, mix(.42, .74, soft(t, 1.9, 3.3)), mix(.115, .055, soft(t, 1.9, 3.4)), { craft: s > 0 && s < 1 ? [mix(.20, .90, s), .27 - .20 * Math.sin(Math.PI * (.12 + s * .76)), Math.sin(Math.PI * s) ** .5 * (1 + g * 3.2)] : [-9, -9, 0] });
    }
  },
};
function set(alpha, view, w) { pass('set', alpha, view, { lampA: 'set-lamp', keyA: T['set-key'] ? 'set-key' : 'set-lamp', rimA: T['set-rim'] ? 'set-rim' : 'set-lamp', rest: 'set-rest', w: T['set-key'] ? w : [w[0], 0, 0] }, 'set'); }
/** The laptop on the bench, with a photo of the app on its screen and a live scene in the app's own picture. */
function screen(alpha, photo, r, view, draw, live) {
  if (live > 0) into(INNER, () => draw([0, 0, 1, 1]));
  pass('app', alpha, view, { laptop: 'laptop', photo, inner: INNER, screenAt: SCREEN, rect: r, live }, 'laptop');
}
const PICTURE = r => [SCREEN[0] + r[0] * SCREEN[2], SCREEN[1] + r[1] * SCREEN[3], r[2] * SCREEN[2], r[3] * SCREEN[3]];
const full = r => { const p = PICTURE(r), a = shape(), k = 16 / 9; return place(p, a > k ? 1.002 : k / a * 1.002, .5, .5); };
const zoomTo = (a, b, k) => { const w = a[2] * (b[2] / a[2]) ** k, m = (w - a[2]) / (b[2] - a[2] || 1e-9); return a.map((v, i) => i === 2 ? w : mix(v, b[i], m)); };
const tall = () => band < 1;
/** The laptop as large as asked, but never so large that the app runs into the caption below it. */
const desk = share => { const a = shape(), s = Math.min(share, (free - .012) * 1.6 / a), h = s * a / 1.6; return place(SCREEN, s, .5, Math.min(.40, free - h / 2)); };
function dollyIn(t) {
  const start = cover(phone ? .64 : .55, .5, 1, 'laptop'), hold = tall() ? place(SCREEN, 1.55, .24, .47) : desk(.70);
  return t < 2.1 ? zoomTo(start, hold, soft(t, .02, .72)) : zoomTo(hold, full(RECT.live), t - 2.1);
}
const dollyOut = t => zoomTo(full(RECT.edit), tall() ? place(SCREEN, 1.55, .36, .47) : desk(.74), soft(t, .02, .62));
function flight(alpha, k, t) { pass('flight', alpha, cover(.5, .5, 1), { ...earth(mix(.10, .16, k), .55, .55, 2.4 + clock * .004), body: 'flight', put: [phone && !target ? .5 : .50 - .03 * k, .52 + Math.sin(clock * .9) * .006, mix(1.12, .94, k)], roll: Math.sin(clock * .5) * .018 - .20, speed: 1, noise: NOISE }); }
/** Sun and view for the live Earth: how far down we look, how high the sun is, where it stands, and how far we have flown. */
const earth = (pitch, sun, side, spin) => ({ pitch, sunAt: [side, sun], spin });
let day = 0;
const dayAt = t => mix(day, .035, soft(t, .52, .78)) - .20 * soft(t, .92, 1.12);

/* ---------- running it ---------- */
let reelY = 0, time = 0, wanted = 0, last = 0, id = 0, visible = true, playing = false, slow = 0, quality = 1, lost = false, live = false, gap = -9, length = 0;
const span = () => reel.offsetHeight - gate.offsetHeight, top = () => reel.getBoundingClientRect().top + scrollY;
const goTo = t => scrollTo({ top: top() + t / total * span(), behavior: 'instant' });
function size() {
  const ratio = Math.min(devicePixelRatio || 1, phone ? 2 : 1.5) * quality, w = Math.round(gate.clientWidth * ratio), h = Math.round(gate.clientHeight * ratio);
  // Tall screens show the picture above the words, and end it where the words begin.
  const tall = gate.clientWidth < gate.clientHeight * .85; gate.classList.toggle('tall', tall);
  const form = [gate.clientWidth, gate.clientHeight, tall, clock > 1.4].join(); if (form !== fitted) { fitted = form; if (tall) fit(); }
  const air = tall ? 1 - notes.reduce((m, c) => Math.max(m, soft(time, c.a - .30, c.a - .08) * (1 - soft(time, c.b + .08, c.b + .30))), 0) : 0;
  if (air !== aired) { aired = air; gate.style.setProperty('--air', air.toFixed(3)); }
  band = tall ? mix(rest, tallest(time), air) : 1; low = clamp(1 - 486 / gate.clientHeight, .3, .46); free = clamp(1 - 205 / gate.clientHeight, .55, .8);
  if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
  W = w; H = h; gl.viewport(0, 0, W, H);
  if (slim && shape() > .95) stop(); // Turned sideways: the slim pictures no longer cover the screen.
}
const hero = cues.find(c => c.el.matches('.say.first')), notes = cues.filter(c => c.el.matches('.crew'));
let fitted = '', aired = -1, rest = .6, grown = .6;
/** Tall screens: where the picture ends above a feature's words, and how far it can grow and a story line can drop while there are none. */
function fit() {
  const h = gate.clientHeight; rest = clamp((beats[1].el.querySelector('.crews').offsetTop - 50) / h, .5, .64); grown = .80;
  for (const b of beats) {
    const says = b.el.querySelector('.says'), crews = b.el.querySelector('.crews'), from = says.offsetParent.offsetTop, end = says.offsetTop + says.offsetHeight, line = Math.max(...[...says.querySelectorAll('p.say')].map(p => p.offsetHeight));
    const drop = Math.max(0, crews.offsetTop + crews.offsetHeight - end - 8); b.el.style.setProperty('--drop', drop + 'px'); grown = Math.min(grown, (from + end + drop - line - 26) / h);
  }
}
/** The hill and the station need width for two things at once, so their pictures grow less. */
const GROW = { hill: .74, window: .70 };
function tallest(t) { const i = Math.max(0, beats.findLastIndex(b => t >= b.start)), g = n => Math.max(rest, Math.min(grown, GROW[beats[n].name] || .80)); return mix(g(Math.max(0, i - 1)), g(i), soft(t, beats[i].start, beats[i].start + .2)); }
const FADE = { moon: .16, room: .0, light: .05, app: .07, launch: 0, edit: 0, orbit: .10, window: .10 };
function draw() {
  gl.clearColor(0, 0, 0, 1); gl.clear(gl.COLOR_BUFFER_BIT);
  const words = cues.reduce((m, c) => Math.max(m, c.on), 0); scrim = band < 1 || film.plain ? 0 : mix(.35, 1, words); opening = band < 1 || film.plain ? 0 : hero.on;
  let i = beats.findLastIndex(b => time >= b.start); i = Math.max(0, i); const b = beats[i], t = time - b.start, f = FADE[b.name] || 0;
  if (i && f && t < f && ready(beats[i - 1].name)) SCENES[beats[i - 1].name](t + beats[i - 1].len, 1);
  // A scene that is still on its way leaves the last picture up, then fades in.
  const here = ready(b.name), since = clock - gap;
  if (!here) gap = clock;
  if (!here || since < .5) { const held = beats.slice(0, i).findLast(b => ready(b.name)); if (held) SCENES[held.name](held.len, 1); }
  if (here) SCENES[b.name](t, Math.min(i && f ? seg(t, 0, f) : 1, soft(since, 0, .5)));
  for (let n = i; n < Math.min(beats.length, i + 3); n++) NEED[beats[n].name].forEach(name => load(name).catch(() => {}));
  uploads.shift()?.();
  // Draw the next scenes once, small and unseen, so their first real frame is not a slow one.
  const cold = beats.slice(i + 1, i + 3).find(b => !warm.has(b.name) && ready(b.name));
  if (cold) { warm.add(cold.name); into(INNER, () => (WARM[cold.name] || [.1]).forEach(t => SCENES[cold.name](t, 1))); }
}
const warm = new Set(['app', 'edit']), WARM = { room: [.5], launch: [.7, 1.4, 2], orbit: [.1, 1.2], window: [.3] };
// Lines about to appear get their own layer, so the browser has drawn them before they fade in.
// At the start each line is drawn once, alone and far too faint to see, so none is drawn for the first time mid-film.
function words() {
  const first = clock < 1.4, slot = Math.floor(clock / 1.4 * cues.length);
  cues.forEach((c, i) => {
    const f = .07, on = Math.max(first && i === slot ? .003 : 0, Math.min(soft(time, c.a - f, c.a), 1 - soft(time, c.b, c.b + f))), soon = first || time > c.a - 1.6 && time < c.b + .4;
    if (soon !== c.soon) { c.soon = soon; c.el.style.willChange = soon ? 'opacity' : ''; }
    if (on === c.on) return; c.on = on; c.el.style.opacity = on; c.el.classList.toggle('off', on < .5);
  });
}
const nav = document.querySelector('.nav');
let seenY = -1, stirred = 0; // Where the last drawn frame was, and when something other than scrolling last moved.
function frame(now) {
  id = requestAnimationFrame(frame);
  const calm = !playing && scrollY === seenY && time === wanted && clock > 1.5 && now - stirred > 400;
  if (calm && now - last < 32) return; // Only clouds and starlight are moving, so 30 frames a second are plenty.
  seenY = scrollY; const raw = Math.min(.4, (now - last) / 1000 || .016), dt = Math.min(.05, raw); last = now;
  size(); if (lost) return;
  const long = span(); if (length && Math.abs(long - length) > 1) goTo(wanted); length = long; // Turned or resized: stay at the same moment.
  if (playing) { reelY = Math.abs(reelY - scrollY) > 3 ? scrollY : reelY; const c = notes.find(c => c.pace && time > c.a - .04 && time < c.b); pace = mix(pace, Math.min(PACE, c?.pace || 1), 1 - Math.exp(-dt * 4)); reelY += dt * pace * span() / total; scrollTo({ top: reelY, behavior: 'instant' }); if (time >= total - .02) play(false); }
  wanted = clamp((scrollY - top()) / span()) * total;
  const far = Math.abs(wanted - time); time = far > 2.5 ? wanted : far < .0005 ? wanted : mix(time, wanted, 1 - Math.exp(-dt * (playing ? 30 : 9)));
  clock += dt; const w = beats.at(-1), tw = time - w.start; if (tw > -.3 && tw < .9) dayTurn(tw, dt);
  words(); draw(); reach();
  nav.classList.toggle('dim', time > .5 && time < total - .5 && !playing ? !up : playing);
  // Drop to fewer pixels if this device cannot keep up.
  if (!calm || raw > .06) slow = mix(slow, raw, .05); if (slow > .040 && quality > .55 && clock > 4) { quality *= .8; slow = .016; }
  if (slow > .11 && clock > 5) stop(); // Too slow to enjoy: show the stills instead.
}
/* Sunsets outside the station: tied to scrolling, but held to a calm pace however fast someone scrolls. */
let turn = 0;
function dayTurn(tw, dt) { const want = clamp((tw + .1) / .72) * 3; if (Math.abs(want - turn) > .001) stirred = performance.now(); turn += clamp(want - turn, -dt * .9, dt * .9); const p = turn % 1; day = turn >= 2.999 ? .035 : mix(.42, -.30, p < .75 ? p / .75 : 1 - (p - .75) / .25); }

const app = document.querySelector('.demo'); // While the app is open over the page, the film waits.
if (app) new MutationObserver(() => wake()).observe(app, { attributeFilter: ['open'] });
// A minute after the reader has moved on, only the first and last scenes stay on the graphics card. The others load again on the way back.
let away = 0;
function unload() {
  const keep = new Set([...NEED.hill, ...NEED.window]);
  for (const n in T) if (!keep.has(n)) { gl.deleteTexture(T[n].tex); delete T[n]; delete loading[n]; }
  for (const n in WARM) warm.delete(n);
}
const wake = () => { const run = live && visible && !document.hidden && !lost && !app?.open; if (run && !id) { last = performance.now(); length = 0; id = requestAnimationFrame(frame); } if (!run && id) { cancelAnimationFrame(id); id = 0; play(false); } };
new IntersectionObserver(e => { visible = e.at(-1).isIntersecting; if (!visible) nav.classList.remove('dim'); clearTimeout(away); if (!visible && live && !lost) away = setTimeout(unload, 60000); wake(); }).observe(reel);
document.addEventListener('visibilitychange', wake);
let y0 = scrollY, up = false; addEventListener('scroll', () => { if (Math.abs(scrollY - y0) > 4) { up = scrollY < y0; y0 = scrollY; } }, { passive: true });

/* Play scrolls for you. Any input of your own takes over. */
gate.tabIndex = -1;
const roll = $('.roll'), hold = $('.hold'), again = $('.again');
const tools = $('.tools'), line = $('.progress');
const PACE = .33; let pace = PACE; // Screens a second. A feature stays up long enough to read at four words a second.
notes.forEach(c => { if (c.a > 0 && c.b < total) c.pace = (c.b - c.a) / (c.el.textContent.trim().split(/\s+/).length / 4 + 1); });
function play(on) { if (playing === on) return; playing = on; hold.hidden = false; hold.classList.toggle('paused', !on); hold.setAttribute('aria-label', on ? 'Pause the film' : 'Play the film'); if (on) { pace = PACE; tools.hidden = false; hold.focus({ preventScroll: true }); } }
/** The small controls are there from the first story line to the last. */
function reach() { const on = playing || time > .4 && time < total - .7; if (tools.hidden === on) { if (!on && tools.contains(document.activeElement)) (time > total - 1 ? again : gate).focus({ preventScroll: true }); tools.hidden = !on; } line.style.transform = `scaleX(${(time / total).toFixed(4)})`; }
roll.hidden = again.hidden = false;
roll.addEventListener('click', () => play(true)); again.addEventListener('click', () => { goTo(0); time = 0; play(true); }); hold.addEventListener('click', () => play(!playing));
for (const type of ['wheel', 'touchstart', 'pointerdown', 'keydown']) addEventListener(type, e => { if (playing && !(hold.contains(e.target) && (type !== 'keydown' || e.key === 'Enter' || e.key === ' '))) play(false); }, { passive: true });
// Moving through links with the keyboard brings their moment into view.
gate.addEventListener('focusin', e => { const c = cues.find(c => c.el.contains(e.target)); if (c && !lost && c.on < .5 && e.target.matches(':focus-visible')) goTo(clamp(Math.min((c.a + Math.min(c.b, total)) / 2, total), 0, total)); });

/* ---------- three lights, and a real search for the best mix ---------- */
const mixer = $('.mixer'), dials = $$('.mixer input'), seek = $('.seek');
mixer.hidden = false;
const setDial = () => { stirred = performance.now(); dials.forEach((d, i) => { d.value = Math.round(weights[i] * 100); d.previousElementSibling.value = d.value; }); };
let search = 0;
dials.forEach((d, i) => d.addEventListener('input', () => { search++; stirred = performance.now(); weights[i] = d.value / 100; d.previousElementSibling.value = d.value; }));
/** Scores a mix on a small copy of the picture: Captain and the rocket bright, their edges clear, the backdrop warm but dark, and nothing burnt out. */
let grid;
function measure(w) {
  if (!grid) {
    const c = document.createElement('canvas'), x = c.getContext('2d', { willReadFrequently: true }); c.width = 96; c.height = 54;
    grid = ['set-lamp', 'set-key', 'set-rim', 'set-rest'].map(n => { x.drawImage(T[n].bitmap, 0, 0, 96, 54); return Float32Array.from(x.getImageData(0, 0, 96, 54).data, v => (v / 255) ** 2.2 * 3); });
  }
  let s = 0, sn = 0, b = 0, bn = 0, burnt = 0, edge = 0, en = 0, red = 0, blue = 0;
  for (let i = 0; i < 96 * 54; i++) {
    const x = (i % 96 + .5) / 96, y = (Math.floor(i / 96) + .5) / 54, k = i * 4, c = n => grid[0][k + n] * w[0] + grid[1][k + n] * w[1] + grid[2][k + n] * w[2] + grid[3][k + n], R = c(0), B = c(2);
    let v = (R * .2126 + c(1) * .7152 + B * .0722) * 1.32; v = v / (v + .32); if (v > .86) burnt++;
    const cap = x > .37 && x < .52 && y > .44 && y < .78, roc = x > .58 && x < .70 && y > .12 && y < .74;
    if (cap || roc) { s += v; sn++; if (cap && x > .47 || roc && x > .66) { edge += v; en++; } } else if (y < .6 && x > .3) { b += v; bn++; red += R; blue += B; }
  }
  const short = (v, need, by) => (Math.min(0, v - need) / by) ** 2;
  return -short(s / sn, .25, .03) - short(edge / en, .155, .03) - short(red / blue, 2.65, .4) - (Math.max(0, b / bn - .035) / .01) ** 2 - Math.max(0, burnt - 30) / 25;
}
seek.addEventListener('click', async () => {
  if (!ready('light')) return;
  const me = ++search; let best = [...weights], score = measure(best), step = .24; seek.textContent = 'Trying';
  while (step > .02 && me === search) {
    let better = false;
    for (let i = 0; i < 3 && me === search; i++) for (const s of [1, -1]) {
      const w = [...best]; w[i] = clamp(w[i] + s * step, 0, 1.5); const v = measure(w);
      const from = [...weights]; for (let k = 1; k <= 4 && me === search; k++) { weights = blend(from, w, k / 4); setDial(); await wait(16); }
      if (me !== search) break;
      if (v > score + 1e-4) { score = v; best = w; better = true; break; }
      weights = [...best]; setDial(); await wait(24);
    }
    if (!better) step /= 2;
  }
  if (me === search) { const from = [...weights]; for (let k = 1; k <= 8 && me === search; k++) { weights = blend(from, best, k / 8); setDial(); await wait(16); } }
  seek.textContent = 'Find the best light';
});

/* ---------- start ---------- */
// The stills carry a description each. While they are hidden, the film says the same to people who listen.
const told = beats.map((b, i) => { const p = Object.assign(document.createElement('p'), { className: 'unseen', textContent: (i ? '' : 'Sixteen Sunsets, a made-up story. ') + b.el.querySelector('.still').alt }); if (i) b.el.prepend(p); else b.el.querySelector('.say.first').after(p); return p; });
const stop = () => {
  if (lost) return;
  const here = visible ? null : [...document.querySelectorAll('main > section, footer')].find(s => s.getBoundingClientRect().bottom > 0), was = here?.getBoundingClientRect().top;
  lost = true; cancelAnimationFrame(id); id = 0; play(false); canvas.hidden = true; root.classList.remove('film'); nav.classList.remove('dim', 'over', 'onfilm'); gate.classList.remove('live'); told.forEach(p => p.remove()); clearTimeout(away); mixer.hidden = roll.hidden = again.hidden = tools.hidden = true; gate.style.removeProperty('--air'); cues.forEach(c => { c.el.style.opacity = c.el.style.willChange = ''; c.el.classList.remove('off'); }); if (time > .3 && visible) beats.findLast(b => time >= b.start).el.scrollIntoView({ behavior: 'instant' });
  if (here) scrollBy({ top: here.getBoundingClientRect().top - was, behavior: 'instant' });
};
matchMedia('(min-height: 560px)').addEventListener('change', e => { if (!e.matches) stop(); }); // Zoomed in or turned: too short for the film's words.
canvas.addEventListener('webglcontextlost', stop);
export const film = { beats, total, goTo, plain: false, get time() { return time; }, jump(t) { goTo(t); time = wanted = t; }, ready, load, stop, unload, measure, get quality() { return quality; }, all: () => Promise.all(Object.keys(FILES).map(load)) };
try {
  for (const name of Object.keys(SHADERS)) program(name);
  size(); slim = phone && shape() < .8;
  await Promise.all(NEED.hill.map(load));
} catch (e) { stop(); throw e; }
live = true; canvas.hidden = false; gate.classList.add('live'); wake();
