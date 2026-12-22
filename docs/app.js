// Theme, opening shot, room switcher, live grade, and comparison filters. No dependencies.
const root = document.documentElement;
const $ = (s, el = document) => el.querySelector(s);
const $$ = (s, el = document) => [...el.querySelectorAll(s)];

/* Theme: follows the system until someone picks one. App screens follow it too. */
const system = matchMedia('(prefers-color-scheme: light)');
function applyTheme(theme) {
  root.dataset.theme = theme;
  $('meta[name=theme-color]').content = theme === 'light' ? '#f7f4ee' : '#0a0a0a';
  $$('source[data-light]').forEach(s => { s.media = theme === 'light' ? s.dataset.light : 'not all'; });
  $('.theme').setAttribute('aria-label', theme === 'light' ? 'Use dark theme' : 'Use light theme');
}
function savedTheme() { try { return localStorage.getItem('theme'); } catch { return null; } }
applyTheme(root.dataset.theme || 'dark');
system.addEventListener('change', e => { if (!savedTheme()) applyTheme(e.matches ? 'light' : 'dark'); });
$('.theme').addEventListener('click', () => {
  const next = root.dataset.theme === 'light' ? 'dark' : 'light';
  try { localStorage.setItem('theme', next); } catch { /* Private mode: applies to this page only. */ }
  applyTheme(next);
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

/* Living scenes. Each one draws only while it is on screen. */
const films = $$('canvas.scene');
if (films.length) import(new URL('scene.js' + new URL(import.meta.url).search, import.meta.url)).then(({ createScene, sunAt, lightAt, DAWN, MOON }) => {
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  const clamp = (v, lo = 0, hi = 1) => Math.min(hi, Math.max(lo, v));
  const phone = () => innerWidth <= 700;
  const look = { x: 0, y: 0, toX: 0, toY: 0 };
  let moves = 0;
  const stir = () => { moves++; };
  for (const t of ['scroll', 'resize', 'roomchange']) addEventListener(t, stir, { passive: true });
  if (!calm.matches) addEventListener('pointermove', e => {
    if (e.pointerType !== 'mouse') return;
    look.toX = e.clientX / innerWidth * 2 - 1; look.toY = e.clientY / innerHeight * 2 - 1;
  }, { passive: true });

  // Every frame when something moved, 30 a second otherwise. Slow devices get a softer picture instead of a slower one.
  function play(section, draw, frame) {
    let on = false, id = 0, last = 0, seen = -1, late = 0;
    const loop = now => {
      id = requestAnimationFrame(loop);
      const settling = Math.abs(look.toX - look.x) + Math.abs(look.toY - look.y) > .002, gap = now - last;
      if (seen === moves && !settling && (calm.matches || gap < 32)) return;
      if (seen !== moves && gap < 200) {
        late = gap > 26 ? late + 1 : Math.max(0, late - 1);
        if (late > 14 && draw.limit > .8) { draw.limit = Math.max(.8, Math.min(draw.limit, devicePixelRatio || 1) * .75); late = 0; }
      }
      look.x += (look.toX - look.x) * .06; look.y += (look.toY - look.y) * .06;
      last = now; seen = moves;
      frame(calm.matches ? 8 : now / 1000);
    };
    const set = () => {
      const run = on && !document.hidden;
      if (run && !id) id = requestAnimationFrame(loop);
      if (!run && id) { cancelAnimationFrame(id); id = 0; }
    };
    new IntersectionObserver(e => { on = e.at(-1).isIntersecting; set(); }).observe(section);
    document.addEventListener('visibilitychange', set);
  }
  // Sets a scene up shortly before it is needed.
  function soon(section, start) {
    const canvas = $('.scene', section);
    new IntersectionObserver((e, o) => {
      if (!e.some(x => x.isIntersecting)) return;
      o.disconnect();
      canvas.hidden = false;
      const draw = createScene(canvas), extras = $$('.needs-gl', section);
      if (!draw) { canvas.hidden = true; return; }
      extras.forEach(el => { el.hidden = false; });
      canvas.addEventListener('webglcontextlost', () => { canvas.hidden = true; extras.forEach(el => { el.hidden = true; }); });
      start(draw, canvas);
    }, { rootMargin: '900px' }).observe(section);
  }
  // Fits the picture over a frame, closer by `zoom`, keeping one point of it at one point of the frame.
  function cover(W, H, zoom = 1, fx = .66, fy = .5, sx = .66, sy = .5) {
    const k = Math.max(W / 1440, H / 810) * 1.002 * zoom, w = 1440 * k, h = 810 * k;
    return { x: clamp(W * sx - w * fx, W - w, 0), y: clamp(H * sy - h * fy, H - h, 0), w, h };
  }
  // Stops the browser's own text and image dragging from taking over.
  const grab = el => el.addEventListener('mousedown', e => { if (e.button) return; e.preventDefault(); if (el.tabIndex >= 0) el.focus({ preventScroll: true }); });
  const lookAt = (n = 1) => ({ lookX: look.x * n, lookY: look.y * n });

  /* The navigation turns clear while it sits over a scene. */
  const nav = $('.nav');
  let overHero = root.classList.contains('film') && !(phone() && innerHeight < 700);
  const clearNav = () => {
    const over = overHero || innerHeight >= 700 && $$('[data-clear]').some(s => { const r = s.getBoundingClientRect(); return r.top <= 1 && r.bottom > 56; });
    nav.classList.toggle('over', over); nav.classList.toggle('onfilm', over);
  };
  addEventListener('scroll', clearNav, { passive: true }); addEventListener('resize', clearNav);

  /* Opening: hold the sun, then pull back until the scene is the picture inside the app. */
  const open = $('.open'), stops = [];
  const stop = () => { root.classList.remove('film'); overHero = false; stops.forEach(f => f()); clearNav(); };
  if (open && root.classList.contains('film')) {
    const pin = $('.pin'), canvas = $('.scene', open), front = $('.front'), copy = $('.open-copy'), poster = $('.poster');
    const box = $('.window'), tabList = $('.show .tabs'), caption = $('.window-foot'), rail = $('.rail'), sun = $('.sunlight');
    canvas.hidden = false;
    const draw = createScene(canvas);
    stops.push(() => {
      canvas.hidden = true; sun.hidden = true;
      for (const el of [box, tabList, caption, copy, rail, front, poster]) el.removeAttribute('style');
    });
    const travel = () => (open.offsetHeight - pin.offsetHeight) * .88; // Steady while a phone's address bar moves.
    const land = e => { if (e.target.matches(':focus-visible') && scrollY < travel()) scrollTo({ top: travel() + 2, behavior: 'instant' }); };
    let start = 0, day = .5, toDay = .5, shot = { x: 0, y: 0, k: 1 };
    const sway = () => phone() ? .12 : 1;

    const words = ['Daylight', 'Afternoon', 'Golden hour', 'Sunset', 'Dusk', 'Night'];
    const setDay = v => {
      toDay = clamp(v); stir();
      sun.setAttribute('aria-valuenow', Math.round((1 - toDay) * 100));
      sun.setAttribute('aria-valuetext', words[Math.min(5, Math.floor(toDay * 5 + .5))]);
      if (Math.abs(toDay - .5) > .02) sun.classList.add('used');
    };
    let held = null;
    grab(sun);
    if (phone() || matchMedia('(pointer: coarse)').matches) sun.firstElementChild.textContent = 'Drag sideways';
    sun.addEventListener('pointerdown', e => { if (e.button) return; sun.setPointerCapture(e.pointerId); held = { x: e.clientX, y: e.clientY }; sun.classList.add('held'); });
    sun.addEventListener('pointermove', e => {
      if (!held) return;
      const dx = e.clientX - held.x, dy = e.clientY - held.y;
      held = { x: e.clientX, y: e.clientY };
      // Phones scroll on a vertical swipe, so there the sun follows a sideways one.
      if (phone() || e.pointerType === 'touch') { setDay(toDay + dx / (innerWidth * .6)); return; }
      // Otherwise it follows the pointer along its path across the sky.
      const from = toDay < .5 || (toDay === .5 && dx + dy < 0) ? 0 : .5, a = sunAt(from), b = sunAt(from + .5), X = b[0] - a[0], Y = b[1] - a[1];
      setDay(toDay + (dx * X + dy * Y) / shot.k / (X * X + Y * Y) * .5);
    });
    for (const t of ['pointerup', 'pointercancel']) sun.addEventListener(t, () => { held = null; sun.classList.remove('held'); });
    sun.addEventListener('keydown', e => {
      const to = { ArrowUp: toDay - .05, ArrowRight: toDay - .05, ArrowDown: toDay + .05, ArrowLeft: toDay + .05, PageUp: toDay - .2, PageDown: toDay + .2, Home: 1, End: 0 }[e.key];
      if (to === undefined) return;
      e.preventDefault(); setDay(to);
    });

    const frame = time => {
      if (!root.classList.contains('film')) return;
      start ||= time;
      day += (toDay - day) * .22;
      if (Math.abs(toDay - day) > .001) stir();
      const p = clamp(scrollY / travel()), e = p * p * (3 - 2 * p), W = pin.clientWidth, H = pin.clientHeight, small = phone();
      if (p < .7 && $('#room-inputs').hidden) show(tabs[0]);
      // Where the picture sits in the app, taken from the two captures.
      const img = $('#room-inputs img');
      const [a, b, c, d] = small ? [66 / 700, 181.6875 / 700, 634 / 700, 356.625 / 700] : [330 / 1440, 147.8125 / 900, 1110 / 1440, 624.375 / 900];
      const host = box.offsetParent, wx = host.offsetLeft + box.offsetLeft, wy = host.offsetTop + box.offsetTop;
      const iw = img.clientWidth, ih = img.clientHeight; // Both are 0 while another room is open.
      const X = wx + 1 + a * iw, Y = wy + 1 + b * ih, w = c * iw, h = d * ih;
      const gone = clamp(p / .2), here = clamp((p - .8) / .18);
      if (h) {
        // Start with the picture covering the screen, then zoom out around one fixed point.
        // Phones start closer and lower, so the headline sits on the dark ridges.
        const big = Math.max(W / w, H / h * (small ? 1.3 + Math.max(0, 1 - H / 760) * 1.7 : 1)) * 1.002, bx = (W - w * big) * .66, by = (H - h * big) * (small ? 1 : .5);
        const k = big ** (1 - e), fx = (bx - X * big) / (1 - big), fy = (by - Y * big) / (1 - big);
        const at = (v, f) => (v - f) * k + f;
        box.style.transform = p === 1 ? 'none' : `translate(${at(wx, fx) - wx}px,${at(wy, fy) - wy}px) scale(${k})`;
        const rise = 1 - (1 - clamp((time - start) / 1.8)) ** 3, x = at(X, fx), y = at(Y, fy), k1 = h * k / 810;
        // Tall screens crop the sky, so keep the sun and moon below the navigation.
        const lid = r => Math.max(0, 68 - y) / k1 + r, [sx, sy] = sunAt(day, sway());
        const spot = [sx, day < .5 ? Math.max(sy, Math.min(lid(small ? 84 : 54), 396.9)) : sy], high = [MOON[0], Math.max(MOON[1], lid(38))];
        // After sunset the moon becomes the handle.
        const m = clamp((day - .7) / .15), grip = [spot[0] + (high[0] - spot[0]) * m, spot[1] + (high[1] - spot[1]) * m];
        draw({ x, y, w: w * k, h: h * k, time, light: lightAt(day), sun: spot, high, near: (1 - e) * rise * (small ? H < 700 ? 3 : 1.8 : 1), air: 1 - e * .35, ...lookAt(1 - e * .6) });
        shot = { x, y, k: h * k / 810 };
        const size = Math.max(72, 128 * shot.k);
        sun.style.width = sun.style.height = size + 'px';
        sun.style.transform = `translate(${x + grip[0] * shot.k - size / 2}px,${y + grip[1] * shot.k - size / 2}px)`;
        const over = y < 24 && !(small && H < 700); // On small phones the sun sits right behind the links.
        if (over !== overHero) { overHero = over; clearNav(); }
        poster.style.opacity = 0;
      } else draw({ x: 0, y: 0, w: 0, h: 0, time });
      copy.style.opacity = 1 - gone; copy.style.transform = `translateY(${-gone * 40}px)`;
      sun.style.opacity = 1 - gone;
      front.style.pointerEvents = gone > .5 ? 'none' : ''; sun.style.pointerEvents = gone > .5 ? 'none' : '';
      tabList.style.opacity = caption.style.opacity = here;
      rail.style.pointerEvents = tabList.style.pointerEvents = here < 1 ? 'none' : '';
    };
    if (!draw) stop();
    else {
      sun.hidden = false; setDay(.5);
      play(pin, draw, frame);
      $('.show').addEventListener('focusin', land);
      front.addEventListener('focusin', () => { if (scrollY > travel() * .1) scrollTo({ top: 0, behavior: 'instant' }); });
      canvas.addEventListener('webglcontextlost', stop);
      calm.addEventListener('change', () => calm.matches && stop());
      const short = matchMedia('(max-height: 559px)');
      short.addEventListener('change', () => short.matches && stop());
    }
  }

  /* Streamers: four live shots, and the cut or fade between them. */
  const live = $('.switcher');
  if (live) soon(live, (draw, canvas) => {
    const copy = $('.shot-copy', live);
    // Small screens move in until the ridges sit behind the words: `low` is where the sun ends in the picture.
    const frame = (low, zoom, fx, fy, sx, sy) => {
      const W = canvas.clientWidth, H = canvas.clientHeight, words = copy.offsetTop + parseFloat(getComputedStyle(copy).paddingTop);
      return phone() || H < 700 ? cover(W, H, Math.max(zoom, (H - words) / (1 - low) / (Math.max(W / 1440, H / 810) * 810)), fx, low, sx, words / H) : cover(W, H, zoom, fx, fy, sx, sy);
    };
    const shots = {
      wide: () => ({ ...frame(.6, 1, .66, .5, .66, .5), t: .5 }),
      close: () => ({ ...frame(phone() ? .56 : .68, 1.6, .4, .42, .6, .42), t: .36, sun: [600, 352] }),
      dawn: () => ({ ...frame(.64, 1.25, .6, .5, .36, .42), light: DAWN, sun: [900, 330], flip: true }),
      night: () => ({ ...frame(.5, 1.12, .66, .3, .6, .28), t: 1 }),
    };
    const picks = $$('[data-shot]', live), ways = $$('[data-way]', live);
    let now = 'dawn', was = null, from = 0, way = 'fade';
    const press = (list, key, v) => list.forEach(b => b.setAttribute('aria-pressed', b.dataset[key] === v));
    picks.forEach(b => b.addEventListener('click', () => {
      if (b.dataset.shot === now) return;
      was = way === 'fade' ? now : null; now = b.dataset.shot; from = performance.now();
      press(picks, 'shot', now); stir();
    }));
    ways.forEach(b => b.addEventListener('click', () => { way = b.dataset.way; press(ways, 'way', way); }));
    play(live, draw, time => {
      const rest = { time, near: phone() ? 2.4 : .9, ...lookAt() }, mix = was ? clamp((performance.now() - from) / 300) : 1;
      if (mix < 1) { draw({ ...shots[was](), ...rest }); draw({ ...shots[now](), ...rest, fade: mix }); stir(); }
      else { was = null; draw({ ...shots[now](), ...rest }); }
    });
  });

  /* YouTubers: the Color room's five primaries on a moving picture. */
  const stage = $('.stage');
  if (stage) soon($('#color'), (draw, canvas) => {
    const wipe = $('#wipe'), inputs = $$('[data-grade]');
    const labels = () => inputs.forEach(i => { i.previousElementSibling.value = Number(i.value).toFixed(2); });
    const setWipe = v => { wipe.value = v; stage.style.setProperty('--wipe', wipe.value + '%'); stir(); };
    inputs.forEach(i => i.addEventListener('input', () => { labels(); stir(); }));
    wipe.addEventListener('input', () => setWipe(wipe.value));
    $('#grade-reset').addEventListener('click', () => { inputs.forEach(i => { i.value = 0; }); labels(); stir(); });
    grab(stage);
    const drag = e => setWipe((e.clientX - stage.getBoundingClientRect().left) / stage.clientWidth * 100);
    stage.addEventListener('pointerdown', e => { if (e.button === 0 && !canvas.hidden) { stage.setPointerCapture(e.pointerId); drag(e); } });
    stage.addEventListener('pointermove', e => { if (stage.hasPointerCapture(e.pointerId)) drag(e); });
    labels(); setWipe(wipe.value);
    play(stage, draw, time => draw({ ...cover(canvas.clientWidth, canvas.clientHeight), time, near: .3, wipe: wipe.value / 100, grade: inputs.map(i => Number(i.value)), ...lookAt(.6) }));
  });

  /* Moviemakers: the frame narrows to widescreen while the camera moves over the ridges. */
  const movie = $('.movie');
  if (movie && root.classList.contains('film')) soon(movie, (draw, canvas) => {
    const reel = $('.reel', movie), copy = $('.reel-copy', movie);
    stops.push(() => { canvas.hidden = true; copy.removeAttribute('style'); });
    play(movie, draw, time => {
      if (!root.classList.contains('film')) return;
      const W = reel.clientWidth, H = reel.clientHeight, p = clamp(-movie.getBoundingClientRect().top / (movie.offsetHeight - H)), n = clamp(p / .45), e = n * n * (3 - 2 * n);
      const tall = Math.max(Math.min(W / 2.39, H - 56 - copy.offsetHeight), H * .4), small = phone();
      // Phones stack the caption right under the frame, with the bars above and below both.
      const rest = small ? Math.max(0, H - 56 - tall - copy.offsetHeight) * .4 : 0, top = (56 + rest) * e, high = H + (tall - H) * e;
      const s = cover(W, Math.max(high, 1), 1, .66, .5, .66, .45), t = .3 + p * .24;
      // The canvas is only as tall as the frame, so the bars are the page itself.
      canvas.style.top = top + 'px'; canvas.style.height = high + 'px';
      draw({ ...s, time, t, sun: [950, 300 + p * 90], near: .9 * (1 - e), dolly: p, ...lookAt() });
      copy.style.top = small ? 56 + rest + tall + 'px' : ''; copy.style.bottom = small ? 'auto' : '';
      copy.style.opacity = small ? clamp((e - .93) / .06) : clamp((e - .55) / .4);
    });
  });

  /* The ending: the same ridges after dark. */
  const story = $('.story');
  if (story && !calm.matches) soon(story, (draw, canvas) => play(story, draw, time => {
    const come = clamp(story.getBoundingClientRect().top / innerHeight);
    draw({ ...cover(canvas.clientWidth, canvas.clientHeight, phone() ? 1.1 : 1, .66, phone() ? 1 : .5, .66, phone() ? 1 : .5), time, t: 1, near: .55 - come * .9, ...lookAt() });
  }));
  clearNav();
}).catch(() => root.classList.remove('film'));

/* Comparison filters */
$$('[data-filter]').forEach(b => b.addEventListener('click', () => {
  $$('[data-filter]').forEach(x => x.setAttribute('aria-pressed', x === b));
  $$('tbody[data-cat]').forEach(t => { t.hidden = b.dataset.filter !== 'all' && t.dataset.cat !== b.dataset.filter; });
}));
