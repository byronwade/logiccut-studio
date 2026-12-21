// LogicCut Studio v3 — Interactive Framer-style Studio Showcase, Live Canvas & Animations
(() => {
  const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  // ---------------------------------------------------------------------------
  // 1. Scroll-triggered reveals
  // ---------------------------------------------------------------------------
  const revealEls = Array.from(document.querySelectorAll('.reveal'));
  if (!reducedMotion && 'IntersectionObserver' in window) {
    document.documentElement.classList.add('js-reveal');
    const checkVisible = () => {
      const vh = window.innerHeight || 900;
      for (const el of revealEls) {
        if (el.classList.contains('is-visible')) continue;
        const r = el.getBoundingClientRect();
        if (r.top <= vh + 80) el.classList.add('is-visible');
      }
    };
    const io = new IntersectionObserver((entries) => {
      for (const e of entries) {
        if (e.isIntersecting || e.boundingClientRect.top <= window.innerHeight + 80) {
          e.target.classList.add('is-visible');
          io.unobserve(e.target);
        }
      }
    }, { threshold: 0, rootMargin: '80px 0px 80px 0px' });
    revealEls.forEach((el) => io.observe(el));
    window.addEventListener('scroll', checkVisible, { passive: true });
    checkVisible();
  } else {
    revealEls.forEach((el) => el.classList.add('is-visible'));
  }

  // ---------------------------------------------------------------------------
  // 2. Studio State
  // ---------------------------------------------------------------------------
  const state = {
    scene: 'main', // main | closeup | screen
    feedMode: 'program', // program | preview
    resolution: '1080p60',
    shortsCrop: false,
    recording: false,
    recSeconds: 0,
    live: false,
    liveSeconds: 0,
    countdownTimer: null,
    selectedLayer: 'camA',
    activeCamLabel: 'Camera A · Sony/C922',
    layers: {
      camA: { name: 'Camera A · Sony/C922', visible: true, locked: false },
      droidcam: { name: 'DroidCam iPhone', visible: true, locked: false },
      lowerthirds: { name: 'Nested Lower Thirds Scene', visible: true, locked: false },
      screen: { name: 'Screen Capture · Display 1', visible: false, locked: false },
      audio: { name: 'AI Audio Master · MV7+', visible: true, locked: false },
    },
    grade: { look: 'Neutral', exposure: 0, temp: 0, contrast: 100, sat: 100 },
    playing: true,
    playhead: 0.4, // 0..1 of 6.00s clip
    audioCleaned: false,
    t: 0,
  };

  // DOM refs
  const shell = document.getElementById('studio-shell');
  const studioBody = document.getElementById('studio-body');
  const studioRight = document.getElementById('studio-right');
  const canvas = document.getElementById('studio-canvas');
  const ctx = canvas ? canvas.getContext('2d') : null;
  const wfCanvas = document.getElementById('waveform-canvas');
  const wfCtx = wfCanvas ? wfCanvas.getContext('2d') : null;
  const canvasStage = document.getElementById('canvas-stage');
  const ctxMenu = document.getElementById('ctx-menu');
  const ctxTargetLabel = document.getElementById('ctx-target-label');
  const liveHud = document.getElementById('live-hud');
  const hudRes = document.getElementById('hud-res');
  const hudUptime = document.getElementById('hud-uptime');
  const countdownOverlay = document.getElementById('countdown-overlay');
  const countdownNum = document.getElementById('countdown-num');
  const btnGoLive = document.getElementById('btn-golive');
  const goLiveLabel = document.getElementById('golive-label');
  const btnRecord = document.getElementById('btn-record');
  const recLabel = document.getElementById('rec-label');
  const feedBadge = document.getElementById('canvas-feed-badge');
  const gradeBadge = document.getElementById('canvas-grade-badge');
  const resPill = document.getElementById('sh-res-pill');
  const btnShortsCrop = document.getElementById('btn-shorts-crop');
  const tlPlayhead = document.getElementById('tl-playhead');
  const tlTimecode = document.getElementById('tl-timecode');
  const tlTrack = document.getElementById('tl-track');
  const btnTlPlay = document.getElementById('btn-tl-play');
  const micMeterFill = document.getElementById('mic-meter-fill');
  const micDb = document.getElementById('mic-db');

  // ---------------------------------------------------------------------------
  // 3. Left Rail, Scenes, Layers, Inputs, Settings
  // ---------------------------------------------------------------------------
  document.querySelectorAll('.rail-btn').forEach((btn) => {
    btn.addEventListener('click', () => {
      const target = btn.dataset.rail;
      document.querySelectorAll('.rail-btn').forEach((b) => b.classList.toggle('active', b === btn));
      document.querySelectorAll('.sidebar-pane').forEach((p) => p.classList.toggle('active', p.dataset.pane === target));
    });
  });

  document.querySelectorAll('.scene-pill').forEach((pill) => {
    pill.addEventListener('click', () => {
      state.scene = pill.dataset.scene;
      document.querySelectorAll('.scene-pill').forEach((p) => p.classList.toggle('active', p === pill));
      if (state.scene === 'screen') {
        state.layers.screen.visible = true;
      } else if (state.scene === 'closeup') {
        state.layers.screen.visible = false;
      }
      syncLayerUI();
    });
  });

  const layerSearch = document.getElementById('layer-search');
  if (layerSearch) {
    layerSearch.addEventListener('input', () => {
      const q = layerSearch.value.trim().toLowerCase();
      document.querySelectorAll('.layer-item').forEach((li) => {
        const text = li.textContent.toLowerCase();
        li.style.display = !q || text.includes(q) ? '' : 'none';
      });
    });
  }

  function syncLayerUI() {
    document.querySelectorAll('.layer-item').forEach((li) => {
      const key = li.dataset.layer;
      const layer = state.layers[key];
      if (!layer) return;
      li.classList.toggle('selected', state.selectedLayer === key);
      li.classList.toggle('is-hidden', !layer.visible);
      const visBtn = li.querySelector('[data-action="vis"]');
      const lockBtn = li.querySelector('[data-action="lock"]');
      if (visBtn) visBtn.textContent = key === 'audio' ? (layer.visible ? '🔊' : '🔇') : (layer.visible ? '👁' : '🚫');
      if (lockBtn) lockBtn.textContent = layer.locked ? '🔒' : '🔓';
    });
  }

  document.querySelectorAll('.layer-item').forEach((li) => {
    li.addEventListener('click', (e) => {
      const key = li.dataset.layer;
      const actionBtn = e.target.closest('.layer-toggle');
      if (actionBtn) {
        const action = actionBtn.dataset.action;
        if (action === 'vis') state.layers[key].visible = !state.layers[key].visible;
        if (action === 'lock') state.layers[key].locked = !state.layers[key].locked;
      } else {
        state.selectedLayer = key;
      }
      syncLayerUI();
    });
  });
  syncLayerUI();

  // Inputs 6-cam multiview switcher
  document.querySelectorAll('.mv-tile').forEach((tile) => {
    tile.addEventListener('click', () => {
      document.querySelectorAll('.mv-tile').forEach((t) => t.classList.toggle('active', t === tile));
      state.activeCamLabel = tile.dataset.cam;
      if (tile.dataset.cam.includes('Display')) {
        state.layers.screen.visible = true;
        state.scene = 'screen';
      } else {
        state.scene = 'main';
      }
      syncLayerUI();
    });
  });

  // Theme switcher
  document.querySelectorAll('.theme-opt').forEach((btn) => {
    btn.addEventListener('click', () => {
      document.querySelectorAll('.theme-opt').forEach((b) => b.classList.toggle('active', b === btn));
      if (shell) shell.dataset.theme = btn.dataset.setTheme;
    });
  });

  // Resolution pill toggle
  if (resPill) {
    resPill.addEventListener('click', () => {
      state.resolution = state.resolution === '1080p60' ? '4K 60fps' : '1080p60';
      resPill.textContent = state.resolution;
      if (hudRes) hudRes.textContent = state.resolution;
    });
  }

  // Feed mode (Program vs Preview)
  document.querySelectorAll('[data-feed-mode]').forEach((btn) => {
    btn.addEventListener('click', () => {
      state.feedMode = btn.dataset.feedMode;
      document.querySelectorAll('[data-feed-mode]').forEach((b) => b.classList.toggle('active', b === btn));
      if (feedBadge) {
        feedBadge.textContent = state.feedMode === 'program'
          ? 'PROGRAM · LIVE COMPOSITOR'
          : 'PREVIEW · SOLO-STREAMER STAGING';
      }
    });
  });

  const btnTakeLive = document.getElementById('btn-take-live');
  if (btnTakeLive) {
    btnTakeLive.addEventListener('click', () => {
      state.feedMode = 'program';
      document.querySelectorAll('[data-feed-mode]').forEach((b) => b.classList.toggle('active', b.dataset.feedMode === 'program'));
      if (feedBadge) feedBadge.textContent = 'PROGRAM · TRANSITIONED LIVE';
      appendChat('ai', 'Cut Preview → Program cleanly (16.4ms frame sync, 0 dropped frames).', 'scene.transition({ mode: "cut", target: "program" })');
    });
  }

  // 9:16 Shorts Crop toggle
  function setShortsCrop(enabled) {
    state.shortsCrop = enabled;
    if (btnShortsCrop) {
      btnShortsCrop.textContent = enabled ? '9:16 Crop: Fill' : '9:16 Crop: Off';
      btnShortsCrop.classList.toggle('active', enabled);
    }
  }
  if (btnShortsCrop) {
    btnShortsCrop.addEventListener('click', () => setShortsCrop(!state.shortsCrop));
  }

  // Detachable AI / Color Panel
  const btnDetach = document.getElementById('btn-detach-panel');
  const btnRedock = document.getElementById('btn-redock-panel');
  function setDetached(detached) {
    if (!studioBody || !studioRight) return;
    studioBody.classList.toggle('panel-detached', detached);
    studioRight.classList.toggle('detached', detached);
    if (btnRedock) btnRedock.hidden = !detached;
  }
  if (btnDetach) btnDetach.addEventListener('click', () => setDetached(!studioRight.classList.contains('detached')));
  if (btnRedock) btnRedock.addEventListener('click', () => setDetached(false));

  // Right Tabs (Agent | Color)
  function switchRightTab(tabName) {
    document.querySelectorAll('.rtab').forEach((t) => {
      const active = t.dataset.rtab === tabName;
      t.classList.toggle('active', active);
      t.setAttribute('aria-selected', String(active));
    });
    document.querySelectorAll('.right-pane').forEach((p) => p.classList.toggle('active', p.dataset.rpane === tabName));
  }
  document.querySelectorAll('.rtab').forEach((t) => t.addEventListener('click', () => switchRightTab(t.dataset.rtab)));

  // ---------------------------------------------------------------------------
  // 4. Record & Go Live Cancellable 3-2-1 Countdown + Telemetry HUD
  // ---------------------------------------------------------------------------
  function fmtHMS(secs) {
    const h = String(Math.floor(secs / 3600)).padStart(2, '0');
    const m = String(Math.floor((secs % 3600) / 60)).padStart(2, '0');
    const s = String(secs % 60).padStart(2, '0');
    return `${h}:${m}:${s}`;
  }

  if (btnRecord) {
    btnRecord.addEventListener('click', () => {
      state.recording = !state.recording;
      if (!state.recording) state.recSeconds = 0;
      btnRecord.classList.toggle('active', state.recording);
      if (recLabel) recLabel.textContent = state.recording ? 'REC 00:00:00' : 'Record';
    });
  }

  function cancelCountdown() {
    if (state.countdownTimer) {
      clearInterval(state.countdownTimer);
      state.countdownTimer = null;
    }
    if (countdownOverlay) countdownOverlay.hidden = true;
  }

  function startGoLive() {
    if (state.live) {
      state.live = false;
      state.liveSeconds = 0;
      if (liveHud) liveHud.hidden = true;
      if (btnGoLive) btnGoLive.classList.remove('is-live');
      if (goLiveLabel) goLiveLabel.textContent = 'Go Live';
      return;
    }
    cancelCountdown();
    let n = 3;
    if (countdownNum) countdownNum.textContent = String(n);
    if (countdownOverlay) countdownOverlay.hidden = false;
    state.countdownTimer = setInterval(() => {
      n -= 1;
      if (n > 0) {
        if (countdownNum) countdownNum.textContent = String(n);
      } else {
        cancelCountdown();
        state.live = true;
        state.liveSeconds = 0;
        if (hudRes) hudRes.textContent = state.resolution;
        if (hudUptime) hudUptime.textContent = '00:00:00';
        if (liveHud) liveHud.hidden = false;
        if (btnGoLive) btnGoLive.classList.add('is-live');
        if (goLiveLabel) goLiveLabel.textContent = 'End Live';
      }
    }, 850);
  }

  if (btnGoLive) btnGoLive.addEventListener('click', startGoLive);
  const btnCancelCountdown = document.getElementById('btn-cancel-countdown');
  if (btnCancelCountdown) btnCancelCountdown.addEventListener('click', cancelCountdown);

  setInterval(() => {
    if (state.recording) {
      state.recSeconds += 1;
      if (recLabel) recLabel.textContent = `REC ${fmtHMS(state.recSeconds)}`;
    }
    if (state.live) {
      state.liveSeconds += 1;
      if (hudUptime) hudUptime.textContent = fmtHMS(state.liveSeconds);
    }
  }, 1000);

  // ---------------------------------------------------------------------------
  // 5. Real-Time Color Grading Sliders & Look Presets
  // ---------------------------------------------------------------------------
  const slExp = document.getElementById('sl-exposure');
  const slTemp = document.getElementById('sl-temp');
  const slCon = document.getElementById('sl-contrast');
  const slSat = document.getElementById('sl-sat');
  const valExp = document.getElementById('val-exposure');
  const valTemp = document.getElementById('val-temp');
  const valCon = document.getElementById('val-contrast');
  const valSat = document.getElementById('val-sat');

  const LOOKS = {
    neutral: { label: 'Neutral', exposure: 0, temp: 0, contrast: 100, sat: 100 },
    dusk: { label: 'Cinematic Dusk', exposure: -8, temp: 18, contrast: 118, sat: 112 },
    warm: { label: 'Warm Studio', exposure: 6, temp: 24, contrast: 108, sat: 118 },
    noir: { label: 'Noir', exposure: -6, temp: -10, contrast: 132, sat: 18 },
  };

  function syncColorUI() {
    if (slExp) slExp.value = String(state.grade.exposure);
    if (slTemp) slTemp.value = String(state.grade.temp);
    if (slCon) slCon.value = String(state.grade.contrast);
    if (slSat) slSat.value = String(state.grade.sat);
    if (valExp) valExp.textContent = `${(state.grade.exposure / 20).toFixed(2)} EV`;
    if (valTemp) valTemp.textContent = `${5600 + state.grade.temp * 45} K`;
    if (valCon) valCon.textContent = `${state.grade.contrast}%`;
    if (valSat) valSat.textContent = `${state.grade.sat}%`;
    if (gradeBadge) gradeBadge.textContent = `Grade: ${state.grade.look} · 60.0 fps · p99 16.4ms`;
  }

  function applyLook(key) {
    const preset = LOOKS[key];
    if (!preset) return;
    state.grade = { look: preset.label, exposure: preset.exposure, temp: preset.temp, contrast: preset.contrast, sat: preset.sat };
    document.querySelectorAll('.preset-btn').forEach((b) => b.classList.toggle('active', b.dataset.look === key));
    syncColorUI();
  }

  document.querySelectorAll('.preset-btn').forEach((b) => b.addEventListener('click', () => applyLook(b.dataset.look)));
  [slExp, slTemp, slCon, slSat].forEach((sl) => {
    if (!sl) return;
    sl.addEventListener('input', () => {
      state.grade.look = 'Custom';
      state.grade.exposure = Number(slExp.value);
      state.grade.temp = Number(slTemp.value);
      state.grade.contrast = Number(slCon.value);
      state.grade.sat = Number(slSat.value);
      document.querySelectorAll('.preset-btn').forEach((b) => b.classList.remove('active'));
      syncColorUI();
    });
  });
  const btnResetColor = document.getElementById('btn-reset-color');
  if (btnResetColor) btnResetColor.addEventListener('click', () => applyLook('neutral'));
  syncColorUI();

  // ---------------------------------------------------------------------------
  // 6. Real Custom Right-Click Context Menu on Canvas
  // ---------------------------------------------------------------------------
  function closeCtxMenu() {
    if (ctxMenu) ctxMenu.hidden = true;
  }

  if (canvasStage && ctxMenu) {
    canvasStage.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      const rect = canvasStage.getBoundingClientRect();
      const x = Math.min(Math.max(e.clientX - rect.left, 8), Math.max(8, rect.width - 248));
      const y = Math.min(Math.max(e.clientY - rect.top, 8), Math.max(8, rect.height - 270));
      ctxMenu.style.left = `${x}px`;
      ctxMenu.style.top = `${y}px`;
      if (ctxTargetLabel) ctxTargetLabel.textContent = state.layers[state.selectedLayer]?.name || 'Active Scene';
      ctxMenu.hidden = false;
    });

    document.addEventListener('click', (e) => {
      if (!ctxMenu.hidden && !ctxMenu.contains(e.target)) closeCtxMenu();
    });
    document.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') {
        closeCtxMenu();
        cancelCountdown();
      }
    });

    ctxMenu.querySelectorAll('button[data-ctx]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const act = btn.dataset.ctx;
        const lyr = state.layers[state.selectedLayer];
        const agentInput = document.getElementById('agent-input');
        if (act === 'toggle-vis' && lyr) { lyr.visible = !lyr.visible; syncLayerUI(); }
        if (act === 'toggle-lock' && lyr) { lyr.locked = !lyr.locked; syncLayerUI(); }
        if (act === 'toggle-crop') setShortsCrop(!state.shortsCrop);
        if (act === 'bring-front') appendChat('ai', `Brought ${lyr?.name} to top of scene stack.`, 'layer.reorder({ target: "' + state.selectedLayer + '", z: "top" })');
        if (act === 'reuse-scene') appendChat('ai', `Linked ${lyr?.name} into Closeup scene (single hardware device connection, independent framing).`, 'scene.reuseSource({ targetScene: "closeup" })');
        if (act === 'ai-grade' && agentInput) { switchRightTab('agent'); agentInput.value = 'Apply Cinematic Dusk grade to @Camera A'; agentInput.focus(); }
        if (act === 'ai-audio' && agentInput) { switchRightTab('agent'); agentInput.value = 'Run CrispVoice cleanup on @Shure MV7+ and mark silences'; agentInput.focus(); }
        if (act === 'ai-shorts' && agentInput) { switchRightTab('agent'); agentInput.value = 'Frame 9:16 Fill Shorts crop for 2.00s–4.25s range'; agentInput.focus(); }
        closeCtxMenu();
      });
    });
  }

  // ---------------------------------------------------------------------------
  // 7. Floating / Docked AI Chat Agent + One-Click Prompt Chips
  // ---------------------------------------------------------------------------
  const agentFeed = document.getElementById('agent-feed');
  const agentForm = document.getElementById('agent-form');
  const agentInput = document.getElementById('agent-input');

  function appendChat(role, text, diff) {
    if (!agentFeed) return;
    const div = document.createElement('div');
    div.className = `chat-msg ${role === 'user' ? 'chat-user' : 'chat-ai'}`;
    if (role === 'ai') {
      const meta = document.createElement('div');
      meta.className = 'chat-meta mono';
      meta.textContent = 'Director · Applied Non-Destructively';
      div.appendChild(meta);
    }
    const p = document.createElement('p');
    p.textContent = text;
    div.appendChild(p);
    if (diff) {
      const d = document.createElement('div');
      d.className = 'chat-diff';
      d.textContent = diff;
      div.appendChild(d);
    }
    agentFeed.appendChild(div);
    agentFeed.scrollTop = agentFeed.scrollHeight;
  }

  function runAgentPrompt(kind, rawText) {
    if (kind === 'grade') {
      appendChat('user', rawText || 'Apply a warm cinematic dusk grade to @Camera A');
      applyLook('dusk');
      appendChat('ai', 'Applied Cinematic Dusk LUT parameters to preview and export render.', 'color.setGrade({ exp: -0.40, temp: 6410K, contrast: 118% })');
    } else if (kind === 'shorts') {
      appendChat('user', rawText || 'Switch to 9:16 Shorts Fill crop for 2.00s–4.25s');
      setShortsCrop(true);
      appendChat('ai', 'Enabled 9:16 Fill guide locked to your 2.25s In/Out timeline range.', 'export.setFraming({ aspect: "9:16", mode: "fill", range: [2.0, 4.25] })');
    } else if (kind === 'audio') {
      appendChat('user', rawText || 'Clean @Shure MV7+ dialogue and mark silences');
      state.audioCleaned = true;
      appendChat('ai', 'CrispVoice normalized @Shure MV7+ to -14 LUFS and highlighted 2 silence intervals for your review.', 'audio.crispVoice({ targetLufs: -14, approvedFillersOnly: true })');
    } else if (kind === 'golive') {
      appendChat('user', rawText || 'Prep Go Live at 1080p60');
      state.resolution = '1080p60';
      if (resPill) resPill.textContent = '1080p60';
      startGoLive();
      appendChat('ai', 'Preflight passed. Starting cancellable 3-2-1 countdown to YouTube + Twitch.', 'stream.preflight({ res: "1080p60", cancellable: true })');
    } else {
      appendChat('user', rawText);
      const low = rawText.toLowerCase();
      if (low.includes('dusk') || low.includes('warm') || low.includes('color') || low.includes('grade')) {
        applyLook('dusk');
        appendChat('ai', 'Updated live GPU color grade parameters (non-destructive, synced to export).', 'color.setGrade({ preset: "Cinematic Dusk" })');
      } else if (low.includes('9:16') || low.includes('short') || low.includes('crop')) {
        setShortsCrop(true);
        appendChat('ai', 'Enabled 9:16 Shorts Fill framing guide on the active canvas.', 'export.setFraming({ aspect: "9:16", mode: "fill" })');
      } else if (low.includes('audio') || low.includes('mv7') || low.includes('silence') || low.includes('clean')) {
        state.audioCleaned = true;
        appendChat('ai', 'Queued CrispVoice cleanup and marked quiet spans on the waveform timeline.', 'audio.crispVoice({ targetLufs: -14 })');
      } else {
        appendChat('ai', 'Planned reversible studio command on Main Desk. Review diff or undo anytime.', 'studio.plan({ target: "' + state.selectedLayer + '", reversible: true })');
      }
    }
  }

  document.querySelectorAll('.prompt-chip').forEach((chip) => {
    chip.addEventListener('click', () => runAgentPrompt(chip.dataset.prompt, chip.textContent));
  });

  document.querySelectorAll('.mention-chip').forEach((chip) => {
    chip.addEventListener('click', () => {
      if (!agentInput) return;
      agentInput.value = `${agentInput.value ? agentInput.value + ' ' : ''}${chip.dataset.mention} `;
      agentInput.focus();
    });
  });

  document.querySelectorAll('.plugin-run-btn').forEach((btn) => {
    btn.addEventListener('click', () => {
      switchRightTab('agent');
      if (btn.dataset.plugin === 'polish') {
        applyLook('dusk');
        state.audioCleaned = true;
        appendChat('ai', 'Plugin "Studio Polish Pass" completed (review-gated, no external send).', 'plugin.run("studio-polish-pass")');
      } else {
        setShortsCrop(true);
        appendChat('ai', 'Plugin "9:16 Shorts Prep" framed 2.00s–4.25s with Fill crop.', 'plugin.run("shorts-prep-9x16")');
      }
    });
  });

  if (agentForm && agentInput) {
    agentForm.addEventListener('submit', (e) => {
      e.preventDefault();
      const val = agentInput.value.trim();
      if (!val) return;
      agentInput.value = '';
      runAgentPrompt('custom', val);
    });
  }

  // ---------------------------------------------------------------------------
  // 8. Interactive Waveform Timeline Scrubbing
  // ---------------------------------------------------------------------------
  if (btnTlPlay) {
    btnTlPlay.addEventListener('click', () => {
      state.playing = !state.playing;
      btnTlPlay.textContent = state.playing ? '⏸' : '▶';
    });
  }

  let scrubbing = false;
  function updateScrub(clientX) {
    if (!tlTrack) return;
    const rect = tlTrack.getBoundingClientRect();
    state.playhead = Math.min(1, Math.max(0, (clientX - rect.left) / rect.width));
  }
  if (tlTrack) {
    tlTrack.addEventListener('pointerdown', (e) => { scrubbing = true; updateScrub(e.clientX); });
    window.addEventListener('pointermove', (e) => { if (scrubbing) updateScrub(e.clientX); });
    window.addEventListener('pointerup', () => { scrubbing = false; });
  }

  // ---------------------------------------------------------------------------
  // 9. 60fps Live Animated Studio Canvas + Waveform Renderer
  // ---------------------------------------------------------------------------
  const bars = Array.from({ length: 120 }, (_, i) => {
    const silence = (i > 22 && i < 31) || (i > 78 && i < 86);
    const filler = i > 52 && i < 57;
    const base = silence ? 0.08 : filler ? 0.55 : 0.25 + 0.65 * Math.abs(Math.sin(i * 0.37) * Math.cos(i * 0.13));
    return { amp: base, silence, filler };
  });

  function drawStudioFrame(ts) {
    state.t = ts * 0.001;
    if (state.playing && !scrubbing && !reducedMotion) {
      state.playhead = (state.playhead + 0.0012) % 1;
    }

    // Update timeline playhead & timecode
    if (tlPlayhead) tlPlayhead.style.left = `${(state.playhead * 100).toFixed(2)}%`;
    if (tlTimecode) {
      const cur = (state.playhead * 6).toFixed(2).padStart(5, '0');
      tlTimecode.textContent = `00:00:${cur} / 00:00:06.00`;
    }

    // Animate mic meter
    if (micMeterFill && micDb) {
      const lvl = state.layers.audio.visible ? 52 + 24 * Math.sin(state.t * 4.5) + 10 * Math.cos(state.t * 9.2) : 4;
      micMeterFill.style.width = `${Math.max(4, Math.min(96, lvl)).toFixed(0)}%`;
      micDb.textContent = state.layers.audio.visible ? `${(-26 + lvl * 0.18).toFixed(1)} dB` : 'Muted';
    }

    // Draw Main Video Canvas with live color grading
    if (ctx && canvas) {
      const w = canvas.width;
      const h = canvas.height;
      const brightness = 100 + state.grade.exposure * 1.1;
      const sepia = state.grade.temp > 0 ? state.grade.temp * 0.9 : 0;
      const hue = state.grade.temp < 0 ? state.grade.temp * 0.8 : 0;
      ctx.filter = `brightness(${brightness}%) contrast(${state.grade.contrast}%) saturate(${state.grade.sat}%) sepia(${sepia}%) hue-rotate(${hue}deg)`;

      // Studio backdrop
      const bgGrad = ctx.createLinearGradient(0, 0, w, h);
      bgGrad.addColorStop(0, '#10141f');
      bgGrad.addColorStop(0.55, '#191d2b');
      bgGrad.addColorStop(1, '#0c0e14');
      ctx.fillStyle = bgGrad;
      ctx.fillRect(0, 0, w, h);

      // Animated studio key-light & rim-light beams
      const lx = w * (0.32 + 0.05 * Math.sin(state.t * 0.6));
      const ly = h * (0.34 + 0.04 * Math.cos(state.t * 0.5));
      const keyLight = ctx.createRadialGradient(lx, ly, 20, lx, ly, w * 0.55);
      keyLight.addColorStop(0, 'rgba(249, 115, 22, 0.34)');
      keyLight.addColorStop(0.5, 'rgba(56, 189, 248, 0.12)');
      keyLight.addColorStop(1, 'rgba(0, 0, 0, 0)');
      ctx.fillStyle = keyLight;
      ctx.fillRect(0, 0, w, h);

      // Camera A Studio Subject Silhouette & Desk Composition
      if (state.layers.camA.visible) {
        const scale = state.scene === 'closeup' ? 1.22 : 1.0;
        ctx.save();
        ctx.translate(w * 0.5, h * 0.56);
        ctx.scale(scale, scale);

        // Soft studio monitor glow behind desk
        ctx.fillStyle = 'rgba(56, 189, 248, 0.12)';
        ctx.fillRect(-260, -140, 520, 170);
        ctx.strokeStyle = 'rgba(255,255,255,0.08)';
        ctx.lineWidth = 1.5;
        ctx.strokeRect(-260, -140, 520, 170);

        // Presenter silhouette + Shure MV7+ boom mic
        ctx.fillStyle = '#1f2433';
        ctx.beginPath();
        ctx.arc(0, -56, 46, 0, Math.PI * 2);
        ctx.fill();
        ctx.beginPath();
        ctx.roundRect(-92, 4, 184, 130, [48, 48, 0, 0]);
        ctx.fill();

        // Warm rim light on shoulder
        ctx.strokeStyle = 'rgba(249, 115, 22, 0.72)';
        ctx.lineWidth = 3;
        ctx.beginPath();
        ctx.arc(0, -56, 46, -0.8, 0.7);
        ctx.stroke();

        // Shure MV7+ mic arm
        ctx.strokeStyle = '#333b4f';
        ctx.lineWidth = 6;
        ctx.beginPath();
        ctx.moveTo(-210, 120);
        ctx.lineTo(-90, 28);
        ctx.stroke();
        ctx.fillStyle = '#0f1219';
        ctx.beginPath();
        ctx.roundRect(-96, 12, 46, 22, 8);
        ctx.fill();
        ctx.fillStyle = '#22c55e';
        ctx.fillRect(-84, 21, 18, 3);

        ctx.restore();
      }

      // Screen Capture layer (DXGI)
      if (state.layers.screen.visible) {
        const sx = state.scene === 'screen' ? 36 : w - 310;
        const sy = state.scene === 'screen' ? 34 : 36;
        const sw = state.scene === 'screen' ? 560 : 274;
        const sh = state.scene === 'screen' ? 320 : 162;
        ctx.fillStyle = 'rgba(13, 16, 24, 0.94)';
        ctx.strokeStyle = 'rgba(34, 197, 94, 0.6)';
        ctx.lineWidth = 2;
        ctx.beginPath();
        ctx.roundRect(sx, sy, sw, sh, 10);
        ctx.fill();
        ctx.stroke();
        ctx.fillStyle = '#22c55e';
        ctx.font = '600 13px "JetBrains Mono", monospace';
        ctx.fillText('DXGI · DISPLAY 1 CAPTURE', sx + 14, sy + 24);
        // Animated code/timeline bars inside screen capture
        for (let r = 0; r < 6; r++) {
          ctx.fillStyle = r === 2 ? 'rgba(249,115,22,0.55)' : 'rgba(255,255,255,0.12)';
          const bw = (sw - 40) * (0.35 + 0.45 * Math.abs(Math.sin(r * 1.4 + state.t * 0.4)));
          ctx.fillRect(sx + 14, sy + 42 + r * 18, bw, 8);
        }
      }

      // DroidCam iPhone PiP overlay
      if (state.layers.droidcam.visible) {
        const px = w - 214;
        const py = h - 156;
        ctx.fillStyle = 'rgba(16, 18, 28, 0.92)';
        ctx.strokeStyle = state.selectedLayer === 'droidcam' ? '#f97316' : 'rgba(167, 139, 250, 0.75)';
        ctx.lineWidth = 2;
        ctx.beginPath();
        ctx.roundRect(px, py, 186, 112, 10);
        ctx.fill();
        ctx.stroke();
        ctx.fillStyle = '#a78bfa';
        ctx.font = '600 11px "JetBrains Mono", monospace';
        ctx.fillText('DROIDCAM · IPHONE USB', px + 12, py + 22);
        // Bench prop graphic
        ctx.fillStyle = 'rgba(249, 115, 22, 0.25)';
        ctx.fillRect(px + 12, py + 34, 162, 64);
        ctx.fillStyle = '#e2e8f0';
        ctx.font = '500 12px Inter, sans-serif';
        ctx.fillText('Overhead B-Cam · 60fps', px + 22, py + 70);
      }

      // Nested Lower Thirds Scene
      if (state.layers.lowerthirds.visible) {
        const slide = Math.min(1, 0.85 + 0.15 * Math.sin(state.t * 1.2));
        ctx.save();
        ctx.globalAlpha = slide;
        ctx.fillStyle = 'rgba(10, 12, 18, 0.88)';
        ctx.strokeStyle = 'rgba(249, 115, 22, 0.65)';
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.roundRect(28, h - 104, 332, 66, 10);
        ctx.fill();
        ctx.stroke();
        ctx.fillStyle = '#f97316';
        ctx.fillRect(28, h - 104, 5, 66);
        ctx.fillStyle = '#ffffff';
        ctx.font = '700 16px Inter, sans-serif';
        ctx.fillText('BYRON WADE · LEAKS & LOGIC', 46, h - 76);
        ctx.fillStyle = '#98a1b3';
        ctx.font = '500 12px "JetBrains Mono", monospace';
        ctx.fillText(`NESTED SCENE · ${state.activeCamLabel.toUpperCase()}`, 46, h - 54);
        ctx.restore();
      }

      // Reset filter for HUD guides & scopes
      ctx.filter = 'none';

      // Rule-of-thirds subtle composition lines
      ctx.strokeStyle = 'rgba(255,255,255,0.06)';
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(w / 3, 0); ctx.lineTo(w / 3, h);
      ctx.moveTo((2 * w) / 3, 0); ctx.lineTo((2 * w) / 3, h);
      ctx.moveTo(0, h / 3); ctx.lineTo(w, h / 3);
      ctx.moveTo(0, (2 * h) / 3); ctx.lineTo(w, (2 * h) / 3);
      ctx.stroke();

      // 9:16 Shorts Crop Guide overlay
      if (state.shortsCrop) {
        const cw = h * (9 / 16);
        const cx = (w - cw) / 2;
        ctx.fillStyle = 'rgba(0,0,0,0.58)';
        ctx.fillRect(0, 0, cx, h);
        ctx.fillRect(cx + cw, 0, cx, h);
        ctx.strokeStyle = '#f97316';
        ctx.lineWidth = 2;
        ctx.setLineDash([6, 4]);
        ctx.strokeRect(cx, 2, cw, h - 4);
        ctx.setLineDash([]);
        ctx.fillStyle = '#f97316';
        ctx.font = '600 11px "JetBrains Mono", monospace';
        ctx.fillText('9:16 SHORTS FILL CROP', cx + 10, 22);
      }

      // Preview mode border indicator
      if (state.feedMode === 'preview') {
        ctx.strokeStyle = '#38bdf8';
        ctx.lineWidth = 4;
        ctx.strokeRect(2, 2, w - 4, h - 4);
      }
    }

    // Draw Waveform Timeline
    if (wfCtx && wfCanvas) {
      const w = wfCanvas.width;
      const h = wfCanvas.height;
      wfCtx.clearRect(0, 0, w, h);
      const step = w / bars.length;
      bars.forEach((b, i) => {
        const x = i * step;
        const bh = Math.max(4, b.amp * (h - 12));
        const y = (h - bh) / 2;
        if (b.silence) wfCtx.fillStyle = state.audioCleaned ? 'rgba(34,197,94,0.35)' : 'rgba(148,163,184,0.35)';
        else if (b.filler) wfCtx.fillStyle = '#f59e0b';
        else wfCtx.fillStyle = i / bars.length < state.playhead ? '#f97316' : 'rgba(255,255,255,0.28)';
        wfCtx.fillRect(x + 1, y, Math.max(2, step - 2), bh);
      });
    }

    if (!reducedMotion) requestAnimationFrame(drawStudioFrame);
  }
  requestAnimationFrame(drawStudioFrame);

  // ---------------------------------------------------------------------------
  // 10. Interactive Roadmap Phase Explorer
  // ---------------------------------------------------------------------------
  document.querySelectorAll('.rm-tab').forEach((tab) => {
    tab.addEventListener('click', () => {
      const phase = tab.dataset.phase;
      document.querySelectorAll('.rm-tab').forEach((t) => {
        const active = t === tab;
        t.classList.toggle('active', active);
        t.setAttribute('aria-selected', String(active));
      });
      document.querySelectorAll('.rm-pane').forEach((p) => p.classList.toggle('active', p.dataset.phasePane === phase));
    });
  });

  // ---------------------------------------------------------------------------
  // 11. Comparison Matrix Category Filter
  // ---------------------------------------------------------------------------
  document.querySelectorAll('.chip-filter').forEach((btn) => {
    btn.addEventListener('click', () => {
      const cat = btn.dataset.filter;
      document.querySelectorAll('.chip-filter').forEach((b) => b.classList.toggle('active', b === btn));
      document.querySelectorAll('#compare-matrix tbody tr').forEach((tr) => {
        const show = cat === 'all' || tr.dataset.cat === cat;
        tr.classList.toggle('is-hidden-row', !show);
      });
    });
  });
})();
