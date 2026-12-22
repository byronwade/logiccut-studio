// Theme, opening shot, room switcher, live grade, and comparison filters. No dependencies.
const root = document.documentElement;
const $ = (s, el = document) => el.querySelector(s);
const $$ = (s, el = document) => [...el.querySelectorAll(s)];

// Runs a change inside a view transition where the browser has them and motion is welcome.
const still = matchMedia('(prefers-reduced-motion: reduce)');
function morph(change) {
  if (!document.startViewTransition || still.matches) { change(); return Promise.resolve(); }
  return document.startViewTransition(change).finished.catch(() => {});
}

/* Theme: follows the system until someone picks one. App screens follow it too. */
const system = matchMedia('(prefers-color-scheme: light)');
function applyTheme(theme) {
  root.dataset.theme = theme;
  $('meta[name=theme-color]').content = theme === 'light' ? '#f7f4ee' : '#0a0a0a';
  $$('source[data-light]').forEach(s => { s.media = theme === 'light' ? s.dataset.light : 'not all'; });
  dispatchEvent(new Event('themechange'));
  $('.theme').setAttribute('aria-label', theme === 'light' ? 'Use dark theme' : 'Use light theme');
}
function savedTheme() { try { return localStorage.getItem('theme'); } catch { return null; } }
applyTheme(root.dataset.theme || 'dark');
system.addEventListener('change', e => { if (!savedTheme()) applyTheme(e.matches ? 'light' : 'dark'); });
$('.theme').addEventListener('click', () => {
  const next = root.dataset.theme === 'light' ? 'dark' : 'light';
  try { localStorage.setItem('theme', next); } catch { /* Private mode: applies to this page only. */ }
  const at = $('.theme').getBoundingClientRect();
  root.style.setProperty('--from', `${at.x + at.width / 2}px ${at.y + at.height / 2}px`);
  root.classList.add('retheme');
  morph(() => applyTheme(next)).then(() => root.classList.remove('retheme'));
});

/* Rooms: a tab list, plus the app's own rail in the picture. */
const tabs = $$('[role=tab]');
let show;
if (tabs.length) {
  show = (tab, focus) => {
    tabs.forEach(t => {
      const on = t === tab;
      t.setAttribute('aria-selected', on);
      t.tabIndex = on ? 0 : -1;
      $('#' + t.getAttribute('aria-controls')).hidden = !on;
    });
    $('#room-copy').textContent = tab.dataset.copy;
    if (focus) tab.focus({ preventScroll: true });
    const list = tab.parentElement;
    list.scrollLeft = tab.offsetLeft - (list.clientWidth - tab.offsetWidth) / 2;
    dispatchEvent(new Event('roomchange'));
  };
  tabs.forEach((tab, i) => {
    tab.addEventListener('click', () => show(tab));
    tab.addEventListener('keydown', e => {
      const to = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: tabs.length - 1 }[e.key];
      if (to === undefined) return;
      e.preventDefault();
      show(tabs[(to + tabs.length) % tabs.length], true);
    });
  });
  $$('.rail button').forEach((b, i) => b.addEventListener('click', () => show(tabs[i])));
  // Fetch the other rooms once the page has settled, so switching never flashes.
  addEventListener('load', () => (window.requestIdleCallback || setTimeout)(() =>
    $$('.room img').forEach(img => { img.loading = 'eager'; })));
}

/* Footage of the rooms: plays only on screen, in the page's theme, until someone pauses it. */
$$('.run').forEach(run => {
  const button = $('.pause', run), video = document.createElement('video');
  const small = matchMedia('(max-width: 700px)');
  let near = false, held = still.matches;
  Object.assign(video, { muted: true, loop: true, playsInline: true, preload: 'none' });
  video.setAttribute('aria-hidden', 'true'); video.hidden = true;
  $('picture', run).after(video);
  const label = () => button.setAttribute('aria-label', held ? 'Play' : 'Pause');
  const sync = () => {
    const file = `assets/app/run-${run.dataset.run}-${root.dataset.theme}${small.matches ? '-m' : ''}.mp4`;
    if (near && !held) {
      if (video.getAttribute('src') !== file) { video.hidden = true; video.src = file; }
      video.play().catch(() => {});
    } else video.pause();
    label();
  };
  video.addEventListener('playing', () => { video.hidden = false; });
  video.addEventListener('error', () => { video.hidden = button.hidden = true; });
  button.hidden = false;
  button.addEventListener('click', () => { held = !held; sync(); });
  addEventListener('themechange', () => { if (video.getAttribute('src')) { video.hidden = true; video.removeAttribute('src'); } sync(); });
  small.addEventListener('change', sync);
  still.addEventListener('change', () => { held = still.matches; sync(); });
  new IntersectionObserver(e => { near = e.at(-1).isIntersecting; sync(); }, { threshold: .25 }).observe(run);
});

/* What a subscription adds up to. */
const years = $('#cost-years');
if (years) {
  years.parentElement.hidden = false;
  years.addEventListener('input', () => {
    const n = Number(years.value);
    years.previousElementSibling.value = n;
    $('#cost-total').value = '$' + Math.round(n * 12 * 22.99).toLocaleString('en-US');
    $('#cost-label').textContent = n === 1 ? '1 year' : n + ' years';
  });
}

/* The app: the real 1.0.0 interface in a dialog, loaded the first time someone reaches for it. */
const demo = $('.demo');
if (demo) {
  const links = $$('[data-app]'), fits = matchMedia('(min-width: 900px) and (min-height: 560px)');
  const version = new URL(import.meta.url).search.slice(1);
  let frame, loaded, from, busy = false;
  const load = () => loaded ||= new Promise((done, fail) => {
    frame = document.createElement('iframe');
    frame.title = 'LogicCut Studio 1.0.0 with sample data';
    frame.addEventListener('load', async () => {
      const inside = frame.contentWindow;
      if (!inside.demo) return fail(Error('The demo did not load'));
      await inside.demo.ready;
      inside.addEventListener('demo-close', () => close());
      done(inside.demo);
    });
    frame.src = `studio/index.html?${version}&theme=${root.dataset.theme}`;
    demo.append(frame);
    setTimeout(() => fail(Error('The demo took too long')), 15000);
  });
  // The picture the app grows out of, and shrinks back into.
  const source = link => link.closest('.show') ? $('.window') : $('.run', link.closest('.maker')) || $('.stage');
  const seen = el => { const r = el.getBoundingClientRect(); return r.bottom > 0 && r.top < innerHeight; };
  async function open(room, link, push = true) {
    if (busy || demo.open) return;
    busy = true; from = link;
    const text = link?.textContent;
    if (link) link.textContent = 'Opening';
    let app;
    try { app = await load(); } catch { loaded = null; frame?.remove(); }
    if (link) link.textContent = text;
    if (!app) { busy = false; if (link) link.textContent = 'Couldn’t open. Try again'; return; }
    app.theme(root.dataset.theme);
    await app.start(room);
    const el = link && source(link);
    if (el && seen(el)) el.style.viewTransitionName = 'studio';
    await morph(() => {
      if (el) el.style.viewTransitionName = '';
      demo.showModal(); demo.style.viewTransitionName = 'studio';
    });
    if (push) history.pushState({ app: room }, '', '?app=' + room);
    busy = false;
  }
  function shut() {
    if (!demo.open) return;
    const el = from && source(from);
    morph(() => {
      demo.close(); demo.style.viewTransitionName = '';
      if (el && seen(el)) el.style.viewTransitionName = 'studio';
    }).then(() => { if (el) el.style.viewTransitionName = ''; });
    from?.focus({ preventScroll: true });
  }
  // Closing goes through the browser's Back, so both do the same thing.
  const close = () => { if (history.state?.app) history.back(); else { history.replaceState(null, '', location.pathname); shut(); } };
  const room = () => { const r = new URLSearchParams(location.search).get('app'); return r && /^(inputs|edit|live|color|audio|deliver)$/.test(r) ? r : null; };
  links.forEach(link => {
    for (const hint of ['pointerenter', 'focus']) link.addEventListener(hint, () => { if (fits.matches) load().catch(() => {}); }, { once: true });
    link.addEventListener('click', e => {
      if (e.metaKey || e.ctrlKey || e.shiftKey || e.button) return;
      e.preventDefault();
      open(link.dataset.app || $('[role=tab][aria-selected=true]').id.slice(4), link);
    });
  });
  $('.demo-bar button').addEventListener('click', close);
  demo.addEventListener('cancel', e => { e.preventDefault(); close(); });
  addEventListener('popstate', () => { const r = room(); if (r && fits.matches) open(r, from, false); else shut(); });
  if (room()) { if (fits.matches) open(room(), null, false); else history.replaceState(null, '', location.pathname); }
}

/* Living scenes: the opening shot, and the same ridges at night. */
const films = $$('.open .scene, .story .scene');
if (films.length) import(new URL('scene.js' + new URL(import.meta.url).search, import.meta.url)).then(({ createScene }) => {
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  const clamp = v => Math.min(1, Math.max(0, v));
  const look = { x: 0, y: 0, toX: 0, toY: 0 };
  addEventListener('pointermove', e => {
    if (e.pointerType !== 'mouse') return;
    look.toX = e.clientX / innerWidth * 2 - 1; look.toY = e.clientY / innerHeight * 2 - 1;
  }, { passive: true });

  // Runs one scene while it is on screen: every frame when something moved, 30 a second otherwise.
  function play(section, frame) {
    let on = false, id = 0, last = 0, moved = true;
    const loop = now => {
      id = requestAnimationFrame(loop);
      const settling = Math.abs(look.toX - look.x) + Math.abs(look.toY - look.y) > .002;
      if (!moved && !settling && now - last < 32) return;
      look.x += (look.toX - look.x) * .06; look.y += (look.toY - look.y) * .06;
      last = now; moved = false; frame(now / 1000);
    };
    const set = () => {
      const run = on && !document.hidden;
      if (run && !id) id = requestAnimationFrame(loop);
      if (!run && id) { cancelAnimationFrame(id); id = 0; }
    };
    new IntersectionObserver(e => { on = e.at(-1).isIntersecting; set(); }).observe(section);
    document.addEventListener('visibilitychange', set);
    const touch = () => { moved = true; };
    for (const t of ['scroll', 'resize', 'roomchange']) addEventListener(t, touch, { passive: true });
  }

  const open = $('.open'), story = $('.story');
  if (root.classList.contains('film')) {
    const pin = $('.pin'), canvas = $('.scene', open), front = $('.front'), copy = $('.open-copy'), poster = $('.poster');
    const box = $('.window'), tabList = $('.show-head'), caption = $('.window-foot'), rail = $('.rail'), nav = $('.nav');
    canvas.hidden = false;
    const draw = createScene(canvas);
    const stop = () => {
      root.classList.remove('film'); nav.classList.remove('over', 'onfilm'); canvas.hidden = true;
      for (const el of [box, tabList, caption, copy, rail, front, poster]) el.removeAttribute('style');
    };
    const travel = () => (open.offsetHeight - pin.offsetHeight) * .88; // Steady while a phone's address bar moves.
    const land = e => { if (e.target.matches(':focus-visible') && scrollY < travel()) scrollTo({ top: travel() + 2, behavior: 'instant' }); };
    const short = matchMedia('(max-height: 559px)');
    let start = 0;
    const frame = time => {
      if (!root.classList.contains('film')) return;
      start ||= time;
      const p = clamp(scrollY / travel()), e = p * p * (3 - 2 * p), W = pin.clientWidth, H = pin.clientHeight;
      if (p < .7 && $('#room-inputs').hidden) show(tabs[0]);
      // Where the picture sits in the app, taken from the two captures.
      const img = $('#room-inputs img'), phone = innerWidth <= 700;
      const [a, b, c, d] = phone ? [66 / 700, 181.6875 / 700, 634 / 700, 356.625 / 700] : [330 / 1440, 147.8125 / 900, 1110 / 1440, 624.375 / 900];
      const host = box.offsetParent, wx = host.offsetLeft + box.offsetLeft, wy = host.offsetTop + box.offsetTop;
      const iw = img.clientWidth, ih = img.clientHeight; // Both are 0 while another room is open.
      const X = wx + 1 + a * iw, Y = wy + 1 + b * ih, w = c * iw, h = d * ih;
      if (h) {
        // Start with the picture covering the screen, then zoom out around one fixed point.
        // Phones start closer and lower, so the headline sits on the dark ridges.
        const big = Math.max(W / w, H / h * (phone ? 1.3 + Math.max(0, 1 - H / 760) * 1.7 : 1)) * 1.002, bx = (W - w * big) * .66, by = (H - h * big) * (phone ? 1 : .5);
        const k = big ** (1 - e), fx = (bx - X * big) / (1 - big), fy = (by - Y * big) / (1 - big);
        const at = (v, f) => (v - f) * k + f;
        box.style.transform = p === 1 ? 'none' : `translate(${at(wx, fx) - wx}px,${at(wy, fy) - wy}px) scale(${k})`;
        const rise = 1 - (1 - clamp((time - start) / 1.8)) ** 3, y = at(Y, fy);
        draw({ x: at(X, fx), y, w: w * k, h: h * k, time, near: (1 - e) * rise, air: 1 - e * .35, lookX: look.x * (1 - e * .6), lookY: look.y * (1 - e * .6) });
        const over = y < 24 && !(phone && H < 700); // On small phones the sun sits right behind the links.
        nav.classList.toggle('over', over); nav.classList.toggle('onfilm', over);
        poster.style.opacity = 0;
      } else draw({ x: 0, y: 0, w: 0, h: 0, time });
      const gone = clamp(p / .2), here = clamp((p - .8) / .18);
      copy.style.opacity = 1 - gone; copy.style.transform = `translateY(${-gone * 40}px)`;
      front.style.pointerEvents = gone > .5 ? 'none' : '';
      tabList.style.opacity = caption.style.opacity = here;
      rail.style.pointerEvents = tabList.style.pointerEvents = here < 1 ? 'none' : '';
    };
    if (!draw) stop();
    else {
      play(pin, frame);
      $('.show').addEventListener('focusin', land);
      front.addEventListener('focusin', () => { if (scrollY > travel() * .1) scrollTo({ top: 0, behavior: 'instant' }); });
      canvas.addEventListener('webglcontextlost', stop);
      calm.addEventListener('change', () => calm.matches && stop());
      short.addEventListener('change', () => short.matches && stop());
    }
  }

  if (story && !calm.matches) {
    const canvas = $('.scene', story);
    let draw, tried = false;
    play(story, time => {
      if (!tried) { tried = true; draw = createScene(canvas); if (!draw) canvas.hidden = true; }
      if (!draw || calm.matches) return;
      const W = canvas.clientWidth, H = canvas.clientHeight, phone = innerWidth <= 700, k = Math.max(W / 1440, H / 810 * (phone ? 1.1 : 1)) * 1.002, r = story.getBoundingClientRect();
      const come = clamp(r.top / innerHeight);
      draw({ x: (W - 1440 * k) * .66, y: (H - 810 * k) * (phone ? 1 : .5), w: 1440 * k, h: 810 * k, time, t: 1, near: .55 - come * .9, lookX: look.x, lookY: look.y });
    });
    canvas.addEventListener('webglcontextlost', () => { draw = null; canvas.hidden = true; });
  }
}).catch(() => root.classList.remove('film'));

/* Grade: the Color room's five primaries, approximated in a shader. */
const stage = $('.stage');
if (stage) {
  const canvas = $('canvas', stage), picture = $('img', stage), wipe = $('#wipe');
  const inputs = $$('[data-grade]');
  const gl = canvas.getContext('webgl', { antialias: false });
  let program, ready = false, queued = false;
  const at = {};

  const setWipe = v => {
    wipe.value = v;
    stage.style.setProperty('--wipe', wipe.value + '%');
    draw();
  };
  const labels = () => inputs.forEach(i => { i.previousElementSibling.value = Number(i.value).toFixed(2); });

  function build() {
    const make = (type, text) => {
      const s = gl.createShader(type);
      gl.shaderSource(s, text); gl.compileShader(s); gl.attachShader(program, s);
    };
    program = gl.createProgram();
    make(gl.VERTEX_SHADER, 'attribute vec2 p;varying vec2 v;void main(){v=p*.5+.5;gl_Position=vec4(p,0.,1.);}');
    make(gl.FRAGMENT_SHADER, `precision highp float;
      varying vec2 v;uniform sampler2D t;uniform vec2 size;uniform float wipe,exposure,contrast,saturation,temperature,tint;
      float noise(vec2 p){return fract(sin(dot(p,vec2(12.9898,78.233)))*43758.5453);}
      void main(){
        float view=size.x/size.y,art=16./9.;vec2 k=view<art?vec2(view/art,1.):vec2(1.,art/view);
        vec2 uv=vec2(v.x*k.x+(1.-k.x)*.66,(1.-v.y)*k.y+(1.-k.y)*.5);
        vec3 c=texture2D(t,uv).rgb;
        if(v.x>wipe){
          c=(c-.5)*(contrast<0.?1./(1.-contrast):1.+contrast)+.5+exposure*.15;
          c=mix(vec3(dot(c,vec3(.299,.587,.114))),c,1.+saturation);
          c*=vec3(1.-max(-temperature,0.)*.3-max(tint,0.)*.1,1.-abs(tint)*.25,1.-max(temperature,0.)*.3-max(-tint,0.)*.1);
        }
        gl_FragColor=vec4(c+(noise(gl_FragCoord.xy)-.5)*.035,1.);
      }`);
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return false;
    gl.useProgram(program);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0); gl.bindAttribLocation(program, 0, 'p');
    gl.vertexAttribPointer(gl.getAttribLocation(program, 'p'), 2, gl.FLOAT, false, 0, 0);
    gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB, gl.RGB, gl.UNSIGNED_BYTE, picture);
    for (const [k, v] of [['WRAP_S', 'CLAMP_TO_EDGE'], ['WRAP_T', 'CLAMP_TO_EDGE'], ['MIN_FILTER', 'LINEAR'], ['MAG_FILTER', 'LINEAR']])
      gl.texParameteri(gl.TEXTURE_2D, gl['TEXTURE_' + k], gl[v]);
    for (const k of ['size', 'wipe', ...inputs.map(i => i.dataset.grade)]) at[k] = gl.getUniformLocation(program, k);
    return true;
  }
  function draw() {
    if (!ready || queued) return;
    queued = true;
    requestAnimationFrame(() => {
      queued = false;
      const scale = Math.min(devicePixelRatio || 1, 2), w = Math.round(stage.clientWidth * scale), h = Math.round(stage.clientHeight * scale);
      if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
      gl.viewport(0, 0, w, h);
      gl.uniform2f(at.size, w, h);
      gl.uniform1f(at.wipe, wipe.value / 100);
      inputs.forEach(i => gl.uniform1f(at[i.dataset.grade], i.value));
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    });
  }
  async function start() {
    try { await picture.decode(); } catch { return; }
    if (!gl || !build()) return;
    ready = true;
    $$('.needs-gl').forEach(el => { el.hidden = false; });
    labels(); setWipe(wipe.value);
    new ResizeObserver(draw).observe(stage);
  }
  new IntersectionObserver((entries, o) => {
    if (entries.some(e => e.isIntersecting)) { o.disconnect(); picture.loading = 'eager'; start(); }
  }, { rootMargin: '800px' }).observe(stage);

  inputs.forEach(i => i.addEventListener('input', () => { labels(); draw(); }));
  wipe.addEventListener('input', () => setWipe(wipe.value));
  $('#grade-reset').addEventListener('click', () => { inputs.forEach(i => { i.value = 0; }); labels(); draw(); });
  const drag = e => setWipe((e.clientX - stage.getBoundingClientRect().left) / stage.clientWidth * 100);
  stage.addEventListener('pointerdown', e => {
    if (e.button !== 0 || !ready) return;
    stage.setPointerCapture(e.pointerId); drag(e);
  });
  stage.addEventListener('pointermove', e => { if (stage.hasPointerCapture(e.pointerId)) drag(e); });
  canvas.addEventListener('webglcontextlost', () => { ready = false; canvas.hidden = true; $$('.needs-gl').forEach(el => { el.hidden = true; }); });
}

/* Comparison filters */
$$('[data-filter]').forEach(b => b.addEventListener('click', () => {
  $$('[data-filter]').forEach(x => x.setAttribute('aria-pressed', x === b));
  $$('tbody[data-cat]').forEach(t => { t.hidden = b.dataset.filter !== 'all' && t.dataset.cat !== b.dataset.filter; });
}));
