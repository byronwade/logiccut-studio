/* The live pieces of "Whatever you're making": a picture going to four places, a clip reframed by LogicCut's own tool, a robot you direct, and four cameras to cut between.
   Each one starts when it comes near, stops when it leaves, and leaves its picture in place if it can't run. */
const $ = (s, el = document) => el.querySelector(s), $$ = (s, el = document) => [...el.querySelectorAll(s)];
const still = matchMedia('(prefers-reduced-motion: reduce)'), version = new URL(import.meta.url).search, clamp = (n, a, b) => Math.min(b, Math.max(a, n));
const make = (tag, props) => Object.assign(document.createElement(tag), props);

/** Runs `step` every frame while enough of `el` is on screen, the tab is open, and `go` is true. */
function runner(el, step, threshold = 0) {
  let seen = false, go = false, id = 0, last = 0;
  const loop = now => { id = requestAnimationFrame(loop); step(Math.min(.1, (now - last) / 1000)); last = now; };
  const set = () => { const run = seen && go && !document.hidden; if (run && !id) { last = performance.now(); id = requestAnimationFrame(loop); } if (!run && id) { cancelAnimationFrame(id); id = 0; } run_.change?.(run); };
  new IntersectionObserver(e => { seen = e.at(-1).isIntersecting; set(); }, { threshold }).observe(el);
  document.addEventListener('visibilitychange', set);
  const run_ = { get on() { return go; }, set on(v) { go = v; set(); }, change: null };
  return run_;
}
/** A pause button that says what it will do. */
function holder(button, run, name) {
  const show = () => { button.classList.toggle('paused', !run.on); button.setAttribute('aria-label', (run.on ? 'Pause ' : 'Play ') + name); };
  button.hidden = false; button.addEventListener('click', () => { run.on = !run.on; show(); }); show();
  return show;
}

// Ready to draw. A picture that fails to arrive is asked for once more.
const ready = async i => { try { await i.decode(); } catch { await new Promise(r => setTimeout(r, 1500)); i.src = i.src; await i.decode(); } return i; };

/* One picture, a recording, and three streams. Every second is numbered, so an unplugged stream shows exactly what it missed. */
const PATCH = { x: .11, y: .1, w: .42, h: .88 }, CAPTAIN = { x: .325, y: .17, h: .8 }, POSES = 8, OUTAGE = 3.2;
async function streams(el) {
  const base = $('.onair img', el), over = $('.onair canvas', el), count = $('.count', el), said = $('.said', el), names = ['Your recording', 'Stream one', 'Stream two', 'Stream three'];
  const load = src => { const i = new Image(); i.src = src; return ready(i); };
  base.loading = 'eager'; await ready(base);
  const patches = [null, ...await Promise.all(Array.from({ length: POSES - 1 }, (_, i) => load(`assets/make/live-${i + 1}.webp${version}`)))];
  const lanes = $$('.lanes li', el).map(li => ({ li, canvas: $('canvas', li), state: $('.state', li), button: $('button', li), gaps: [] }));
  let now = 65.2, pose = -1, second = -1, tiles = [], W = 56, H = 84, ink = '#fff', faint = '#aaa', dpr = 1;
  lanes[2].gaps.push({ from: 60, to: 64 }); // One has just come back, so even a still view tells the story.
  over.width = patches[1].naturalWidth; over.height = patches[1].naturalHeight; over.hidden = count.hidden = false;
  const poseAt = t => Math.floor(t * 3) % POSES, clock = t => `${Math.floor(t / 60)}:${String(Math.floor(t % 60)).padStart(2, '0')}`;
  // One small upright picture of each pose, ready to be numbered.
  const cut = () => patches.map(patch => {
    const c = make('canvas', { width: Math.round((W - 3) * dpr), height: Math.round(H * dpr) }), g = c.getContext('2d'), bw = base.naturalWidth, bh = base.naturalHeight, k = c.height / (CAPTAIN.h * bh), x = c.width / 2 - CAPTAIN.x * bw * k, y = -CAPTAIN.y * bh * k;
    g.beginPath(); g.roundRect(0, 0, c.width, c.height, 5 * dpr); g.clip(); g.drawImage(base, x, y, bw * k, bh * k);
    if (patch) g.drawImage(patch, x + PATCH.x * bw * k, y + PATCH.y * bh * k, PATCH.w * bw * k, PATCH.h * bh * k);
    const dim = g.createLinearGradient(0, c.height * .45, 0, c.height); dim.addColorStop(0, '#04060c00'); dim.addColorStop(.55, '#04060cb8'); dim.addColorStop(1, '#04060cf0'); g.fillStyle = dim; g.fillRect(0, 0, c.width, c.height); return c;
  });
  const size = () => {
    dpr = Math.min(devicePixelRatio || 1, 2); const r = lanes[0].canvas; if (!r.clientWidth) return; H = r.clientHeight; W = Math.round(H * .67) + 3;
    for (const l of lanes) { l.canvas.width = Math.round(l.canvas.clientWidth * dpr); l.canvas.height = Math.round(H * dpr); } tiles = cut(); const c = getComputedStyle(el); ink = c.color; faint = c.getPropertyValue('--marker'); draw();
  };
  const lane = ({ canvas, gaps }) => {
    const g = canvas.getContext('2d'), wide = canvas.width / dpr; g.setTransform(dpr, 0, 0, dpr, 0, 0); g.clearRect(0, 0, wide, H); g.textAlign = 'center'; g.font = `500 ${H > 60 ? 14 : 13}px "Inter Variable",sans-serif`; g.fillStyle = '#f7f4ee';
    for (let s = Math.floor(now), x; (x = (now - s - 1) * W) < wide && s >= 0; s--) { if (gaps.some(a => s >= a.from && s + 1 <= (a.to ?? Infinity))) continue; g.drawImage(tiles[poseAt(s)], x, 0, W - 3, H); g.fillText(W > 40 ? clock(s) : String(s % 60).padStart(2, '0'), x + (W - 3) / 2, H - 8); }
    for (const a of gaps) {
      const x = Math.max(-9, (now - (a.to ?? now + 1)) * W), end = (now - a.from) * W - 3, w = end - x; if (x > wide || w < 2) continue; g.clearRect(x, 0, w + 3, H);
      g.strokeStyle = faint; g.lineWidth = 1; g.setLineDash([4, 4]); g.beginPath(); g.roundRect(x + .5, .5, Math.max(1, w - 1), H - 1, 5); g.stroke();
      const missed = Math.max(1, Math.round((a.to ?? now) - a.from)), text = `${missed} s missed`, left = Math.max(0, x); if (end - left > 78) { g.fillStyle = ink; g.fillText(text, (left + end) / 2, H / 2 + 5); g.fillStyle = '#f7f4ee'; }
    }
  };
  const draw = () => {
    if (!tiles.length) return; const p = poseAt(now), s = Math.floor(now);
    if (p !== pose) { pose = p; const g = over.getContext('2d'); g.clearRect(0, 0, over.width, over.height); if (patches[p]) g.drawImage(patches[p], 0, 0); }
    if (s !== second) { second = s; count.textContent = clock(s); } lanes.forEach(lane);
  };
  const out = () => lanes.filter(l => l.gaps.at(-1)?.to === null);
  const back = list => {
    for (const l of list) { l.state.textContent = 'Live'; l.li.classList.remove('out'); l.button.removeAttribute('aria-disabled'); }
    const l = list[0], a = l.gaps.at(-1), alone = lanes.slice(1).every(o => o === l || !o.gaps.some(b => (b.to ?? Infinity) > a.from));
    said.textContent = list.length > 1 ? `${list.length === 3 ? 'All three' : 'Both'} are back. Your recording kept going.` : `${names[lanes.indexOf(l)]} is back. It missed ${Math.round(a.to - a.from)} seconds. ${alone ? 'Your recording and the other two kept going.' : 'Your recording kept going.'}`;
  };
  const step = dt => {
    now += dt; const due = out().filter(l => now >= l.gaps.at(-1).due); if (due.length) { for (const l of due) { const a = l.gaps.at(-1); a.to = a.due; } back(due); }
    for (const l of lanes) if (l.gaps[0]?.to && (now - l.gaps[0].to) * W > 4000) l.gaps.shift(); draw();
  };
  const run = runner($('.air', el), step, .3);
  lanes.forEach((l, i) => l.button?.addEventListener('click', () => {
    if (l.button.getAttribute('aria-disabled')) return; l.gaps.push({ from: now, to: null, due: Math.ceil(now + OUTAGE) }); l.state.textContent = 'Reconnecting'; l.li.classList.add('out'); l.button.setAttribute('aria-disabled', 'true');
    said.textContent = out().length === 3 ? 'All three are unplugged. Your recording keeps going.' : `${names[i]} is unplugged. It keeps trying to reconnect.`; draw();
    if (!run.on) setTimeout(() => { if (!run.on && l.gaps.at(-1).to === null) step(l.gaps.at(-1).due - now + 2.2); }, 900); // Paused: show the result without the motion.
  }));
  el.classList.add('alive'); new ResizeObserver(size).observe(lanes[0].canvas); new MutationObserver(size).observe(document.documentElement, { attributeFilter: ['data-theme'] }); document.fonts.ready.then(draw); size();
  run.on = !still.matches; holder($('.hold', el), run, 'the stream');
}

/* The wide clip, the crop the tool chose for every frame, and the vertical clip it made. */
const CROP = [.041, .058, .075, .097, .12, .146, .173, .202, .231, .26, .288, .317, .346, .375, .403, .432, .461, .49, .518, .546, .571, .594, .613, .63, .644];
function pair(el) {
  const [wide, tall] = $$('video', el), crop = $('.crop', el), both = f => { f(wide); f(tall); };
  both(v => { v.controls = false; v.muted = true; });
  const POSTER = 62 / 24; // The still that shows until the clips play.
  const place = () => { const x = (wide.played.length ? wide.currentTime : POSTER) * 4, i = clamp(Math.floor(x), 0, CROP.length - 2); crop.style.translate = (CROP[i] + (CROP[i + 1] - CROP[i]) * clamp(x - i, 0, 1)) / .31641 * 100 + '%'; };
  const run = runner(el, place), again = () => { both(v => { v.currentTime = 0; }); if (run.on) both(v => v.play().catch(() => {})); };
  run.change = on => both(v => on ? v.play().catch(() => {}) : v.pause());
  wide.addEventListener('ended', again); wide.addEventListener('playing', () => { if (Math.abs(tall.currentTime - wide.currentTime) > .05) tall.currentTime = wide.currentTime; });
  crop.hidden = false; place(); run.on = !still.matches; holder($('.hold', el), run, 'the clips');
}

/* Kite: the app's own choreography and pose solver, drawn the way its quick preview draws them. */
const TAKE = { subject: 'rig3d', name: 'Kite', camera: 'locked', light: 'studio', lens: 54, color: '#48b8b1', accent: '#ffb566', fps: 24, seconds: 5, width: 960, motion: 'still', objects: [], keys: [], face: [], reach: [], track: [], sequence: [] };
const FIRST = 'Walk in from the left, wave, then look at the camera';
const IDEAS = ['Make the wave slower', 'Then jump twice', 'Smile and blink during the wave', 'Follow the walk with the camera', 'Dance for three seconds', 'Run across, jump, then bow', 'Walk in from the right while waving, then bow'];
async function robot(el) {
  const [{ default: score }, { poses }, { kite }] = await Promise.all(['choreography', 'pose', 'draw'].map(n => import(`./kite/${n}.js${version}`)));
  const canvas = $('canvas', el), view = kite(canvas); if (!view) return;
  const rail = $('.rail', el), head = $('.rail i', el), shade = $('.shade', el), form = $('form', el), field = $('input', form), said = $('.said', el), ideas = $('.ideas', el), used = new Set(), blocks = new Map();
  let take, table, frame = 1, look = 0, alive = true, out = false;
  const count = () => take.seconds * take.fps, direct = text => score.direct(take, text, undefined);
  const pose = f => { const i = clamp(Math.floor(f) - 1, 0, table.length - 1), a = table[i], b = table[Math.min(table.length - 1, i + 1)], t = f - Math.floor(f); return a.map((x, j) => { let d = b[j] - x; if (j === 3 && Math.abs(d) > 180) d -= 360 * Math.sign(d); return x + d * t; }); };
  const draw = () => {
    if (!alive) return; const s = Math.min(devicePixelRatio || 1, 2), w = Math.round(canvas.clientWidth * s), h = Math.round(canvas.clientHeight * s); if (!w || !h) return;
    if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
    const at = view.draw(take, frame, pose(frame), look); out = at.x < -.1 || at.x > 1.1; shade.style.transform = `translate(${at.x * w / s}px,${at.y * h / s}px) scale(${1 / (1 + at.lift * 1.6)})`; head.style.left = (frame - 1) / count() * 100 + '%';
  };
  const run = runner(canvas, dt => { frame += dt * take.fps * (out ? 5 : 1); if (frame > count() + 8) frame = 1; draw(); });
  const show = chosen => {
    table = poses(take); const n = count(), seen = new Set();
    for (const c of take.sequence) {
      let li = blocks.get(c.id); if (!li) { li = make('li', {}); blocks.set(c.id, li); rail.append(li); } seen.add(c.id);
      li.textContent = score.names[c.action] + (c.gesture ? ' + ' + score.names[c.gesture.action].toLowerCase() : ''); li.style.left = (c.start - 1) / n * 100 + '%'; li.style.width = `calc(${(c.end - c.start + 1) / n * 100}% - 3px)`; li.classList.toggle('new', used.size > 0 && c.id === chosen);
    }
    for (const [id, li] of blocks) if (!seen.has(id)) { li.remove(); blocks.delete(id); }
    const has = name => take.sequence.some(c => c.action === name || c.gesture?.action === name);
    const fits = q => { if (/the wave/.test(q) && !has('wave') || /the walk/.test(q) && !has('walk')) return false; try { return !!direct(q); } catch { return false; } }, list = IDEAS.filter(fits).sort((a, b) => used.has(a) - used.has(b)).slice(0, 3);
    ideas.replaceChildren(...list.map(q => make('button', { type: 'button', className: 'quiet', textContent: q })), ...used.size ? [make('button', { type: 'button', className: 'quiet', textContent: 'Start over' })] : []);
    const c = take.sequence.find(x => x.id === chosen); frame = still.matches && c ? (c.start + c.end) / 2 : c && used.size ? Math.max(1, c.start - 12) : 1; draw();
  };
  const tell = text => {
    let done; try { done = direct(text); } catch (e) { said.textContent = e.message; return false; }
    if (!done) { said.textContent = 'This page only knows the built-in moves, so try one of these. In the next version, harder ones go to Codex, with your ChatGPT account. You can undo them.'; return false; }
    take = done.draft; said.textContent = done.message; used.add(text); show(done.selected); return true;
  };
  const reset = () => { take = structuredClone(TAKE); used.clear(); const d = direct(FIRST); take = d.draft; said.textContent = d.message; show(take.sequence.find(c => c.action === 'wave').id); };
  form.addEventListener('submit', e => { e.preventDefault(); const text = field.value.trim(); if (!text) { field.focus(); return; } if (tell(text)) { field.value = ''; if (!run.on && !still.matches) button.click(); } });
  ideas.addEventListener('click', e => { const b = e.target.closest('button'); if (!b) return; if (b.textContent === 'Start over') reset(); else tell(b.textContent); ideas.querySelector('button')?.focus({ preventScroll: true }); });
  // Drag to look around. Kite's own directions stay as they are.
  let from = null; canvas.addEventListener('pointerdown', e => { if (e.button) return; from = e.clientX + look * 3; canvas.setPointerCapture(e.pointerId); });
  canvas.addEventListener('pointermove', e => { if (from === null) return; look = (from - e.clientX) / 3; if (!run.on) draw(); }); for (const t of ['pointerup', 'pointercancel']) canvas.addEventListener(t, () => { from = null; });
  const photo = () => { alive = false; run.on = false; el.classList.remove('alive'); };
  canvas.addEventListener('webglcontextlost', photo);
  el.classList.add('alive'); reset(); new ResizeObserver(draw).observe(canvas); const button = $('.hold', el); run.on = !still.matches; holder(button, run, 'Kite');
}

/* Four cameras. Press Record, cut between them, and the cut is finished when you stop. */
function switcher(el) {
  const LONGEST = 20, shots = $$('.program img', el), cams = $$('.cams button', el), rec = $('.rec', el), strip = $('.cut', el), said = $('.said', el), replay = $('.replay', el), program = $('.program', el), names = cams.map(b => b.textContent.trim());
  let live = 0, mode = 'idle', time = 0, cuts = [];
  const secs = t => t.toFixed(1), clock = t => `0:${String(Math.floor(t)).padStart(2, '0')}`;
  const put = i => { live = i; shots.forEach((s, j) => s.classList.toggle('on', i === j)); cams.forEach((b, j) => b.setAttribute('aria-pressed', i === j)); };
  const lay = total => { const scale = mode === 'rec' ? Math.max(8, total) : total; cuts.forEach((c, i) => { const li = strip.children[i] || strip.appendChild(make('li', {})), end = cuts[i + 1]?.at ?? total; li.style.backgroundImage = `url(${cams[c.cam].querySelector('img').currentSrc})`; li.style.width = `${(end - c.at) / scale * 100}%`; li.dataset.name = names[c.cam]; }); while (strip.children.length > cuts.length) strip.lastChild.remove(); };
  const name = total => cuts.forEach((c, i) => { strip.children[i].textContent = `${names[c.cam]}, ${secs((cuts[i + 1]?.at ?? total) - c.at)} seconds`; });
  let total = 0;
  const run = runner(program, dt => {
    time += dt;
    if (mode === 'rec') { lay(time); rec.lastChild.textContent = 'Stop ' + clock(time); if (time >= LONGEST) stop(); }
    if (mode === 'play') { const c = cuts.findLast(c => c.at <= time); if (c && c.cam !== live) put(c.cam); strip.style.setProperty('--at', Math.min(1, time / total)); if (time >= total) end(); }
  });
  const to = m => { mode = m; el.dataset.mode = m; run.on = m === 'rec' || m === 'play'; };
  const stop = () => { total = Math.max(.5, time); to('done'); lay(total); name(total); rec.lastChild.textContent = 'Record again'; replay.hidden = false; said.textContent = cuts.length > 1 ? `Your cut is done: ${cuts.length} shots, ${secs(total)} seconds.` : `One shot, ${secs(total)} seconds. Next time, pick another camera while it records.`; };
  const end = () => { to('done'); strip.style.removeProperty('--at'); replay.textContent = 'Play it back'; };
  rec.addEventListener('click', () => { if (mode === 'rec') return stop(); if (mode === 'play') end(); time = 0; cuts = [{ cam: live, at: 0 }]; replay.hidden = true; to('rec'); said.textContent = 'Recording. Pick another camera to cut to it.'; });
  replay.addEventListener('click', () => { if (mode === 'play') return end(); time = 0; put(cuts[0].cam); to('play'); replay.textContent = 'Stop'; });
  cams.forEach((b, i) => b.addEventListener('click', () => { if (mode === 'play') end(); if (mode === 'rec' && i !== live) cuts.push({ cam: i, at: time }); put(i); }));
  for (const i of $$('img', el)) { const again = () => setTimeout(() => { i.src = i.src; }, 1500); if (i.complete && i.currentSrc && !i.naturalWidth) again(); else i.addEventListener('error', again, { once: true }); }
  for (const s of shots) s.loading = 'eager'; $('.desk', el).hidden = false; to('idle'); put(0);
}

for (const [name, start] of Object.entries({ streams, pair, robot, switcher })) for (const el of $$(`[data-live=${name}]`)) {
  const near = new IntersectionObserver(e => { if (!e.at(-1).isIntersecting) return; near.disconnect(); Promise.resolve().then(() => start(el)).catch(e => { el.classList.add('plain'); console.warn(e); }); }, { rootMargin: '700px' }); near.observe(el);
}
