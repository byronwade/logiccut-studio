/* Runs the LogicCut Studio 1.0.1 interface in a web page.
   The app talks to one address, /api. This answers it with sample data, draws the picture, and turns down anything a page can't do. */
'use strict';
(() => {
  const query = new URLSearchParams(location.search);
  const theme = query.get('theme') === 'light' ? 'light' : 'dark';
  const room = ['inputs', 'edit', 'live', 'color', 'audio', 'deliver'].includes(query.get('room')) ? query.get('room') : 'inputs';
  const only = what => { throw Error(`${what} isn’t part of this web demo.`); };
  const close = () => window.dispatchEvent(new Event('demo-close'));

  /* Out of sight, the app holds still. Its timers and drawing wait here until the window opens again. */
  const later = window.setTimeout.bind(window), next = window.requestAnimationFrame.bind(window);
  let asleep = false, waiting = [];
  window.setTimeout = (run, ms, ...rest) => later(() => { if (asleep) waiting.push(() => run(...rest)); else run(...rest); }, ms);
  window.requestAnimationFrame = run => { if (!asleep) return next(run); waiting.push(() => next(run)); return 0; };
  const sleep = on => { asleep = on; if (!on) { const all = waiting; waiting = []; all.forEach(run => run()); } };

  // This page only makes sense inside the site, where it is labeled as a demo.
  if (window.top === window) location.replace(`../?app=${room}`);

  /* Sample session. */
  let ids = 0;
  const audio = (tracks = [1]) => ({ muted: false, sync_offset_ms: 0, tracks, volume_db: 0 });
  const source = (name, kind, filters = []) => ({ id: 'source-' + ++ids, name, kind, settings: { width: 1920, height: 1080 }, filters: filters.map(f => ({ name: f, kind: f.toLowerCase().replaceAll(' ', '_'), enabled: true, settings: {} })), audio: audio() });
  const item = (s, visible = true) => ({ id: 'item-' + s.id, source: s, transform: { pos: [0, 0], scale: [1, 1], rot: 0, bounds: [1920, 1080], bounds_type: 'scale_inner', crop: { left: 0, right: 0, top: 0, bottom: 0 }, order: 0, visible } });
  const scenes = [
    ['Main camera', [['Main camera', 'camera_dshow', 'ridge'], ['Lower third', 'text', 'title']]],
    ['Close-up', [['Second camera', 'camera_dshow', 'close']]],
    ['Screen + camera', [['Display 1', 'display_capture', 'screen'], ['Camera inset', 'camera_dshow', 'inset'], ['Lower third 2', 'text', 'title']]],
    ['Intro slate', [['Slate', 'color', 'slate'], ['Countdown', 'media', 'count']]],
  ].map(([name, list], i) => ({ id: 'scene-' + (i + 1), name, items: list.map(([n, kind, paint]) => { const it = item(source(n, kind)); it.paint = paint; return it; }) }));
  const mics = [['Shotgun mic', 'audio_input', [1, 2]], ['Lavalier', 'audio_input', [1, 3]], ['Desktop audio', 'audio_output', [1, 4]], ['Music', 'audio_input', [1, 5]]].map(([n, kind, tracks]) => ({ ...source(n, kind), audio: audio(tracks) }));
  const grades = new Map();
  const live = { scene: scenes[0].name, from: null, at: 0, way: 'fade', ms: 300, studio: false, preview: null };
  const locks = {};
  const settings = {
    appearance: { accent: 'amber', cinema: false, density: 'comfortable', preset: 'Director', room, theme },
    layout: { bottom_open: true, left: 264, left_open: true, mixer: 210, right: 320, right_open: false },
    shortcuts: { ai: 'Ctrl+Shift+A', ai_alt: 'Ctrl+/', cinema: 'F', help: '?', left_drawer: '[', mute: 'Ctrl+M', palette: 'Ctrl+K', record: 'Ctrl+Shift+R', right_drawer: ']', room_audio: '5', room_color: '4', room_deliver: '6', room_edit: '2', room_inputs: '1', room_live: '3', stream: 'Ctrl+Shift+S', studio: 'Ctrl+Shift+T', theme: 'T', transition: 'Space' },
  };
  const subscription = { account_label: 'Not in the web demo', auth_mode: 'none', availability: 'unavailable', connected: false, models: [], needs_refresh: false, plan: null, status: 'The assistant isn’t part of this web demo' };
  const logiccut = { available: false, message: "Editing presets are not set up on this PC. They need a separate engine that is not part of this download. If you have it, set LOGICCUT_PROCESSING_FOLDER to its folder, then open Studio again.", environments: [], module_ready: false, outputs: '', path: '', presets: [], python: '', repo_health: 'not included', writes_to_repo: false };
  const types = ['cut_transition', 'fade_transition'];
  const transitions = () => ({ current: { kind: live.way === 'cut' ? 'cut_transition' : 'fade_transition', duration_ms: live.ms, settings: {} }, preview: live.studio ? live.preview : null, program: live.scene, studio_mode: live.studio, supported: types, types });
  const status = () => ({ encoder: {}, hotkeys: {}, mixers: {}, profile: null, replay_buffer: { active: false }, scene_items: Object.fromEntries(scenes.flatMap(s => s.items).map(i => [i.id, { locked: !!locks[i.id] }])), simulated: true, stream: { active: false }, video: {}, virtual_cam: { active: false } });
  const sceneOf = name => scenes.find(s => s.name === name) || scenes[0];
  const strip = i => ({ id: i.id, source: i.source, transform: i.transform });
  const studio = () => ({
    active_camera: {}, active_scene: live.scene, active_scene_index: scenes.indexOf(sceneOf(live.scene)),
    audio_tracks: [1, 2, 3, 4, 5, 6].map(n => ({ track: n, name: 'Track ' + n })), camera_defaults: {}, camera_status: '', camera_status_subtitle: '', connected_cameras: [], core_plugins: [],
    logiccut_available: false, obs_live: false, obs_mode: 'demo', obs_running: false, preview_url: null, recording: null, handoffs: {},
    scenes: scenes.map(s => ({ id: s.id, name: s.name, items: s.items.map(strip) })), sources: scenes.flatMap(s => s.items.map(i => i.source)),
    studio: { audio_sources: mics, capabilities: {}, profiles: { current: null, list: [] }, status: status(), transitions: transitions() },
  });

  /* Sample levels: speech-like bursts, not measurements. */
  const holds = new Map();
  function level(m, i, now) {
    if (m.audio.muted) return { id: m.id, available: true, db: -96, smooth_db: -96, peak_hold_db: -96, clipping: false, device_state: 'Sample level', av_sync_offset_ms: 0 };
    const t = now / 1000 + i * 9.7, talk = Math.max(0, Math.sin(t * .9) + .5 * Math.sin(t * 2.3 + i)) / 1.5;
    const db = [-46, -50, -54, -34][i] + [32, 30, 12, 10][i] * talk + 4 * Math.sin(t * 11) * talk + 1.5 * Math.sin(t * 5.3);
    const hold = holds.get(m.id) || { db: -96, at: 0 };
    if (db > hold.db || now - hold.at > 1500) holds.set(m.id, { db, at: now });
    return { id: m.id, available: true, db, smooth_db: db - 1, peak_hold_db: holds.get(m.id).db, clipping: false, device_state: 'Sample level', av_sync_offset_ms: 0 };
  }

  const cutTo = (name, way = live.way) => {
    if (name === live.scene) return;
    live.from = way === 'cut' ? null : live.scene; live.at = performance.now(); live.scene = sceneOf(name).name;
  };
  const tools = {
    obs_select_scene: a => cutTo(a.name),
    obs_set_preview_scene: a => { live.preview = sceneOf(a.name).name; },
    obs_set_studio_mode: a => { live.studio = a.enabled; live.preview = a.enabled ? scenes[(scenes.indexOf(sceneOf(live.scene)) + 1) % scenes.length].name : null; },
    obs_set_transition: a => { live.way = a.kind === 'cut_transition' ? 'cut' : 'fade'; if (a.duration_ms) live.ms = a.duration_ms; },
    obs_transition_to_program: () => {
      // Without Studio mode there is no Preview to take, so step to the next scene.
      const next = live.studio ? live.preview : scenes[(scenes.indexOf(sceneOf(live.scene)) + 1) % scenes.length].name, was = live.scene;
      cutTo(next); if (live.studio) live.preview = was;
    },
    obs_set_scene_item_state: a => {
      const it = sceneOf(a.scene).items.find(i => i.source.name === a.source);
      if (a.state.visible !== undefined) it.transform.visible = a.state.visible;
      if (a.state.locked !== undefined) locks[it.id] = a.state.locked;
    },
    obs_set_audio_mixer: a => { Object.assign(mics.find(m => m.name === a.source).audio, a.patch || { ...(a.muted !== undefined && { muted: a.muted }), ...(a.tracks && { tracks: a.tracks }) }); },
    obs_create_scene: a => { scenes.push({ id: 'scene-' + (scenes.length + 1), name: a.name, items: [] }); cutTo(a.name, 'cut'); },
    obs_manage_filter: () => only('Speech repair'),
    obs_get_stats: () => ({ active_fps: 30, cpu_percent: 0, memory_mb: 0, outputs: {} }),
    obs_list_scenes: () => ({ scenes: scenes.map(s => s.name) }),
    obs_list_cameras: () => ({ connected_cameras: [] }),
    obs_start_recording: () => only('Recording'),
    obs_configure_replay_buffer: () => only('The replay buffer'),
  };
  const operations = {
    bootstrap: () => ({ catalog: [{ name: 'obs_list_scenes', description: 'List scenes', inputSchema: { type: 'object', properties: {} } }], destinations: { active: [], targets: [] }, logiccut, settings, studio: studio(), subscription }),
    preview: () => {
      const s = studio(), now = performance.now();
      return {
        ...s, scene: live.scene, layers: sceneOf(live.scene).items.map(strip), has_non_black_frame: false, scene_preview: null, width: 1920, height: 1080, fps: 30,
        audio_levels_db: [], source_levels_db: mics.map((m, i) => level(m, i, now)), studio: { status: status(), transitions: transitions() },
      };
    },
    tool: a => { const run = tools[a.tool]; if (!run) only('That'); return run(a.arguments || {}) ?? { ok: true }; },
    grade: a => { grades.set(a.source, a); return { ok: true }; },
    settings: a => { Object.assign(settings, a); return settings; },
    subscription: () => subscription, subscription_probe: () => subscription, ai_events: () => [], proposal: a => a && a.preset ? only('Editing media') : null,
    destinations: () => ({ active: [], targets: [] }), recordings: () => [], logiccut_jobs: () => [], logiccut_inspect: () => logiccut, microphones: () => [],
    auth: () => only('Signing in'), chat: () => only('The assistant'), destination_save: () => only('Streaming'), destination_start: () => only('Streaming'), destination_test: () => only('Streaming'),
    export: () => only('Exporting'), logiccut_run: () => only('Processing'), connect_microphone: () => only('Connecting a microphone'), shutdown: () => close(),
  };
  const real = window.fetch.bind(window);
  window.fetch = async (url, options) => {
    if (!String(url).startsWith('/api')) return real(url, options);
    const { op, args } = JSON.parse(options.body);
    let answer;
    try { answer = { ok: true, result: structuredClone((operations[op] || (() => only('That')))(args) ?? null) }; } catch (e) { answer = { ok: false, error: e.message }; }
    // Chat is a stream in the app. A plain refusal reads better than an empty one.
    if (String(url).startsWith('/api/chat')) only('The assistant');
    return { ok: true, status: 200, json: async () => answer };
  };

  /* The picture. The app paints a still sunset on this canvas; this keeps drawing on it. */
  addEventListener('load', async () => {
    const { createScene, DAWN } = await import(new URL('../scene.js' + location.search.replace(/.*[?&](v=\w+).*/, '?$1'), location.href));
    const canvas = document.getElementById('landscape'), ctx = canvas.getContext('2d'), W = 1440, H = 810;
    const gl = document.createElement('canvas');
    gl.style.cssText = `position:fixed;left:0;top:0;width:${W}px;height:${H}px;visibility:hidden;pointer-events:none`;
    document.body.append(gl);
    const land = createScene(gl, 1), calm = matchMedia('(prefers-reduced-motion: reduce)');
    const wipe = document.getElementById('wipeSlider');
    const look = { neutral: [0, 0, 0, 0, 0], warm: [.05, .06, .35, .05, .08], cool: [0, .04, -.35, 0, -.05] };
    const gradeOf = name => { const g = grades.get(name); if (!g) return null; const l = look[g.look] || look.neutral; return ['exposure', 'contrast', 'temperature', 'tint', 'saturation'].map((k, i) => (g[k] || 0) + l[i]); };
    const inColor = () => document.documentElement.dataset.room === 'color';
    const views = {
      ridge: { x: 0, y: 0, w: W, h: H, t: .5, near: .2 },
      close: { x: -W * .25, y: -H * .36, w: W * 1.75, h: H * 1.75, t: .36, sun: [640, 330], near: .7 },
      inset: { x: -W * .1, y: 0, w: W * 1.1, h: H * 1.1, light: DAWN, sun: [900, 330], flip: true, near: .5 },
    };
    function camera(view, name, time, x, y, w, h) {
      if (!land) return;
      const grade = gradeOf(name);
      // Before on the left of the Compare line, after on the right, as in the Color room.
      land({ ...views[view], time, grade: grade || undefined, wipe: grade && inColor() ? wipe.value / 100 : 0 });
      ctx.drawImage(gl, x, y, w, h);
    }
    const text = (s, x, y, size, color, weight = 500, align = 'left') => { ctx.font = `${weight} ${size}px Inter, sans-serif`; ctx.fillStyle = color; ctx.textAlign = align; ctx.textBaseline = 'middle'; ctx.fillText(s, x, y); };
    const plate = (x, y, w, h, r, color) => { ctx.fillStyle = color; ctx.beginPath(); ctx.roundRect(x, y, w, h, r); ctx.fill(); };
    const paint = {
      ridge: (n, t) => camera('ridge', n, t, 0, 0, W, H),
      close: (n, t) => camera('close', n, t, 0, 0, W, H),
      title: () => { plate(72, 640, 430, 104, 12, '#0b0d12'); text('Leaks & Logic', 100, 678, 32, '#f7f4ee', 600); text('Sample lower third', 100, 716, 20, '#b9b6b0', 400); },
      screen: (n, t) => {
        // A camera test chart, the thing you would really point a new setup at.
        ctx.fillStyle = '#20242b'; ctx.fillRect(0, 0, W, H);
        ctx.strokeStyle = '#ffffff1f'; ctx.lineWidth = 2; ctx.beginPath();
        for (let x = 0; x <= W; x += 90) { ctx.moveTo(x, 0); ctx.lineTo(x, H); }
        for (let y = 0; y <= H; y += 90) { ctx.moveTo(0, y); ctx.lineTo(W, y); }
        ctx.stroke();
        ['#c8c8c8', '#c9c33c', '#37bdc0', '#38b544', '#b53cb0', '#b9322c', '#2f3fb2'].forEach((c, i) => { ctx.fillStyle = c; ctx.fillRect(180 + i * 154.3, 180, 155, 290); });
        for (let i = 0; i < 12; i++) { const v = Math.round(i / 11 * 255); ctx.fillStyle = `rgb(${v},${v},${v})`; ctx.fillRect(180 + i * 90, 470, 91, 90); }
        ctx.fillStyle = '#f7f4ee'; ctx.fillRect(180 + (t * 120 % 1072), 560, 8, 70);
      },
      inset: (n, t) => { ctx.save(); ctx.beginPath(); ctx.roundRect(1000, 520, 384, 216, 14); ctx.clip(); camera('inset', n, t, 1000, 520, 384, 216); ctx.restore(); },
      slate: () => { ctx.fillStyle = '#ece6da'; ctx.fillRect(0, 0, W, H); text('Leaks & Logic', 96, 340, 128, '#15130f', 600); text('Take 1', 100, 446, 44, '#5f5a50', 400); },
      count: (n, t) => {
        const left = 5 - Math.floor(t % 5), turn = t % 1, x = 1130, y = 405;
        ctx.lineWidth = 6; ctx.strokeStyle = '#15130f'; ctx.beginPath(); ctx.arc(x, y, 190, 0, 7); ctx.stroke();
        ctx.fillStyle = '#15130f1f'; ctx.beginPath(); ctx.moveTo(x, y); ctx.arc(x, y, 190, -Math.PI / 2, -Math.PI / 2 + turn * Math.PI * 2); ctx.fill();
        text(String(left), x, y + 8, 200, '#15130f', 600, 'center');
      },
    };
    function compose(name, time, alpha) {
      ctx.globalAlpha = alpha;
      for (const i of sceneOf(name).items) if (i.transform.visible) paint[i.paint](i.source.name, time);
      ctx.globalAlpha = 1;
    }
    let last = 0;
    (function frame(now) {
      requestAnimationFrame(frame);
      if (now - last < 32 || !canvas.getClientRects().length) return;
      last = now;
      const time = calm.matches ? 3 : now / 1000, mix = live.from ? Math.min(1, (performance.now() - live.at) / live.ms) : 1;
      ctx.fillStyle = '#000'; ctx.fillRect(0, 0, W, H);
      if (mix < 1) compose(live.from, time, 1); else live.from = null;
      compose(live.scene, time, mix);
    })(0);
  });

  /* Fields for keys, addresses, and files stay closed: nothing typed here should be real. */
  addEventListener('DOMContentLoaded', () => {
    for (const id of ['streamKey', 'destinationUrl', 'destinationName', 'logiccutFile', 'exportFile', 'chatPrompt', 'toolArgs', 'ingestMapping', 'popPrompt']) {
      const field = document.getElementById(id);
      if (field) { field.disabled = true; field.placeholder = 'Not in the web demo'; }
    }
  });

  /* Lets the page around it choose a room, a theme, or a starting point. */
  const ready = new Promise(done => { const look = setInterval(() => { if (window.studio) { clearInterval(look); done(window.studio); } }, 40); });
  const $ = id => document.getElementById(id);
  window.demo = {
    ready, sleep,
    room: async name => (await ready).showRoom(name),
    theme: async name => { (await ready).state.settings.appearance.theme = name; document.documentElement.dataset.theme = name; },
    async start(name) {
      const app = await ready;
      if (name === 'live') { app.showRoom('live'); cutTo(scenes[2].name, 'cut'); await app.fullRefresh(); }
      if (['audio', 'inputs', 'edit', 'deliver'].includes(name)) app.showRoom(name);
      if (name === 'color') {
        app.showRoom('color'); cutTo(scenes[0].name, 'cut');
        await app.fullRefresh(); app.selectSource(scenes[0].items[0].source);
        for (const [id, v] of [['gradeExposure', -.7], ['gradeContrast', .12], ['gradeTemperature', -.95], ['gradeTint', .7], ['gradeSaturation', -.75]]) { $(id).value = v; $(id).dispatchEvent(new Event('input')); }
        $('applyGrade').click();
      }
    },
  };
  ready.then(() => {
    const rooms = $('rooms'), tell = () => window.dispatchEvent(new CustomEvent('demo-room', { detail: rooms.querySelector('[aria-current=page]')?.dataset.room }));
    new MutationObserver(tell).observe(rooms, { subtree: true, attributes: true, attributeFilter: ['aria-current'] });
  });
})();
