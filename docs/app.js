(() => {
  const ROOM_COPY = {
    inputs: { desc: "Lock cameras, microphones, and framing presets before rolling.", mode: "Director", hue: 24 },
    edit: { desc: "Review takes, drop markers, and hand clips directly to LogicCut.", mode: "Timeline", hue: 210 },
    live: { desc: "Dual Preview/Program switcher, RTMP stream health, and instant cut.", mode: "Live Switcher", hue: 12 },
    color: { desc: "Apply real-time 3D LUTs, exposure balance, and cinema framing.", mode: "Colorist", hue: 36 },
    audio: { desc: "Tune WASAPI gain, noise gates, peak hold meters, and A/V sync.", mode: "Audio & Mix", hue: 155 },
    deliver: { desc: "Export recordings, push to LogicCut, and archive session metadata.", mode: "Deliver", hue: 265 },
  };

  let activeRoom = "inputs";
  let activeScene = "Main Desk Cam";
  let studioMode = false;
  let warmLut = false;
  let t = 0;

  const canvas = document.getElementById("studio-canvas");
  const ctx = canvas ? canvas.getContext("2d") : null;
  const pacingCanvas = document.getElementById("pacing-canvas");
  const pctx = pacingCanvas ? pacingCanvas.getContext("2d") : null;
  const pacingHistory = Array.from({ length: 44 }, () => 16.6);

  const stageLabel = document.getElementById("stage-scene-label");
  const timecodeEl = document.getElementById("stage-timecode");
  const roomSummaryEl = document.getElementById("room-summary");
  const roomModeEl = document.getElementById("hud-room-mode");
  const fpsEl = document.getElementById("hud-fps");
  const syncEl = document.getElementById("hud-sync");
  const p99El = document.getElementById("hud-p99");

  const meters = {
    mic: { el: document.getElementById("meter-mic"), peakEl: document.getElementById("peak-mic"), dbEl: document.getElementById("db-mic"), peak: 62 },
    desk: { el: document.getElementById("meter-desk"), peakEl: document.getElementById("peak-desk"), dbEl: document.getElementById("db-desk"), peak: 38 },
    master: { el: document.getElementById("meter-master"), peakEl: document.getElementById("peak-master"), dbEl: document.getElementById("db-master"), peak: 66 },
  };

  document.querySelectorAll(".room-tab").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll(".room-tab").forEach((b) => { b.classList.remove("active"); b.setAttribute("aria-selected", "false"); });
      btn.classList.add("active");
      btn.setAttribute("aria-selected", "true");
      activeRoom = btn.dataset.room;
      const cfg = ROOM_COPY[activeRoom];
      if (roomSummaryEl) roomSummaryEl.textContent = cfg.desc;
      if (roomModeEl) roomModeEl.textContent = cfg.mode;
    });
  });

  document.querySelectorAll(".rail-item").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll(".rail-item").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      activeScene = btn.dataset.scene;
      updateStageLabel();
    });
  });

  const studioModeBtn = document.getElementById("toggle-studio-mode");
  if (studioModeBtn) {
    studioModeBtn.addEventListener("click", () => {
      studioMode = !studioMode;
      studioModeBtn.classList.toggle("active", studioMode);
      updateStageLabel();
    });
  }

  function updateStageLabel() {
    if (!stageLabel) return;
    stageLabel.textContent = studioMode
      ? "PREVIEW / PROGRAM · " + activeScene.toUpperCase()
      : "PROGRAM · " + activeScene.toUpperCase() + (warmLut ? " · WARM LUT" : "");
  }

  // AI Command Bar Demo
  const aiInput = document.getElementById("ai-command-input");
  const aiRunBtn = document.getElementById("ai-run-btn");
  const aiStatus = document.getElementById("ai-status");

  function runAiCommand(cmd) {
    const lower = cmd.toLowerCase();
    let tool = "studio.exec";
    let msg = "Executed: " + cmd;

    if (lower.includes("wide")) {
      activeScene = "Wide Workshop";
      tool = "scene.switch";
      msg = "Switched program to Wide Workshop";
    } else if (lower.includes("screen") || lower.includes("pip")) {
      activeScene = "Screen + PIP";
      tool = "scene.switch";
      msg = "Switched to Screen + PIP and raised Shure MV7+ +2.0 dB";
    }
    if (lower.includes("lut") || lower.includes("warm")) {
      warmLut = true;
      tool = "color.apply_lut";
      msg += " with Warm Film LUT active";
    }
    if (lower.includes("studio mode")) {
      studioMode = !studioMode;
      if (studioModeBtn) studioModeBtn.classList.toggle("active", studioMode);
      tool = "studio.mode";
      msg = studioMode ? "Enabled dual Preview/Program Studio Mode" : "Returned to single Program canvas";
    }
    if (lower.includes("health") || lower.includes("sync")) {
      tool = "telemetry.inspect";
      msg = "60.0 FPS steady · 0 dropped frames · WASAPI drift 0.2 ms";
    }
    if (lower.includes("logiccut") || lower.includes("clean-cut")) {
      tool = "logiccut.handoff";
      msg = "Queued latest take for LogicCut clean-cut workflow";
    }

    document.querySelectorAll(".rail-item").forEach((b) => {
      b.classList.toggle("active", b.dataset.scene === activeScene);
    });
    updateStageLabel();
    if (aiStatus) {
      aiStatus.innerHTML = '<span class="tool-pill">' + tool + '</span><span>' + msg + '</span>';
    }
  }

  if (aiRunBtn && aiInput) {
    aiRunBtn.addEventListener("click", () => runAiCommand(aiInput.value.trim() || "Check stream health"));
    aiInput.addEventListener("keydown", (e) => {
      if (e.key === "Enter") runAiCommand(aiInput.value.trim() || "Check stream health");
    });
  }

  document.querySelectorAll(".ai-chip").forEach((chip) => {
    chip.addEventListener("click", () => {
      const cmd = chip.dataset.cmd || "";
      if (aiInput) aiInput.value = cmd;
      runAiCommand(cmd);
    });
  });

  // Copy SHA-256
  const copyBtn = document.getElementById("copy-sha");
  const shaEl = document.getElementById("sha256-value");
  if (copyBtn && shaEl) {
    copyBtn.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(shaEl.textContent.trim());
        copyBtn.textContent = "Copied";
        setTimeout(() => { copyBtn.textContent = "Copy"; }, 1600);
      } catch {
        copyBtn.textContent = "Select & Copy";
      }
    });
  }

  // 60fps Studio Canvas Renderer
  function drawStudioFrame() {
    t += 0.016;
    if (ctx && canvas) {
      const w = canvas.width;
      const h = canvas.height;
      const hue = warmLut ? 28 : ROOM_COPY[activeRoom].hue;

      ctx.fillStyle = "#06080c";
      ctx.fillRect(0, 0, w, h);

      const panes = studioMode ? [0, w / 2] : [0];
      const pw = studioMode ? w / 2 : w;

      panes.forEach((ox, idx) => {
        ctx.save();
        ctx.beginPath();
        ctx.rect(ox, 0, pw, h);
        ctx.clip();

        // Ambient studio key light
        const gx = ox + pw * (0.5 + 0.16 * Math.sin(t * 0.7 + idx));
        const gy = h * (0.42 + 0.08 * Math.cos(t * 0.5));
        const grad = ctx.createRadialGradient(gx, gy, 18, gx, gy, pw * 0.65);
        grad.addColorStop(0, "hsla(" + hue + ", 88%, 55%, 0.24)");
        grad.addColorStop(0.5, "hsla(" + ((hue + 190) % 360) + ", 55%, 35%, 0.10)");
        grad.addColorStop(1, "rgba(6, 8, 12, 0)");
        ctx.fillStyle = grad;
        ctx.fillRect(ox, 0, pw, h);

        // Rule-of-thirds cinematic safe guides
        ctx.strokeStyle = "rgba(255,255,255,0.05)";
        ctx.lineWidth = 1;
        for (let i = 1; i <= 2; i++) {
          ctx.beginPath();
          ctx.moveTo(ox + (pw / 3) * i, 0);
          ctx.lineTo(ox + (pw / 3) * i, h);
          ctx.stroke();
          ctx.beginPath();
          ctx.moveTo(ox, (h / 3) * i);
          ctx.lineTo(ox + pw, (h / 3) * i);
          ctx.stroke();
        }

        // Animated audio/signal horizon waves
        for (let layer = 0; layer < 3; layer++) {
          ctx.beginPath();
          for (let x = 0; x <= pw; x += 8) {
            const nx = x / pw;
            const y = h * 0.54
              + Math.sin(nx * 7 + t * (1.8 + layer * 0.4) + layer) * (24 - layer * 5)
              + Math.cos(nx * 13 - t * 1.1) * (10 - layer * 2);
            if (x === 0) ctx.moveTo(ox + x, y);
            else ctx.lineTo(ox + x, y);
          }
          ctx.strokeStyle = layer === 0
            ? "hsla(" + hue + ", 92%, 60%, 0.72)"
            : "rgba(148, 163, 184, " + (0.28 - layer * 0.08) + ")";
          ctx.lineWidth = layer === 0 ? 2.2 : 1.2;
          ctx.stroke();
        }

        // Center framing reticle
        const cx = ox + pw / 2;
        const cy = h / 2;
        ctx.strokeStyle = "rgba(255,255,255,0.18)";
        ctx.lineWidth = 1.2;
        ctx.beginPath();
        ctx.moveTo(cx - 14, cy); ctx.lineTo(cx - 5, cy);
        ctx.moveTo(cx + 5, cy); ctx.lineTo(cx + 14, cy);
        ctx.moveTo(cx, cy - 14); ctx.lineTo(cx, cy - 5);
        ctx.moveTo(cx, cy + 5); ctx.lineTo(cx, cy + 14);
        ctx.stroke();

        if (studioMode) {
          ctx.fillStyle = idx === 0 ? "rgba(34,197,94,0.85)" : "rgba(249,115,22,0.9)";
          ctx.font = "600 12px 'JetBrains Mono', monospace";
          ctx.fillText(idx === 0 ? "PREVIEW" : "PROGRAM", ox + 16, h - 56);
        }

        ctx.restore();
      });

      if (studioMode) {
        ctx.strokeStyle = "rgba(255,255,255,0.18)";
        ctx.lineWidth = 2;
        ctx.beginPath();
        ctx.moveTo(w / 2, 0);
        ctx.lineTo(w / 2, h);
        ctx.stroke();
      }
    }

    // Update live meters
    const micVal = 52 + Math.sin(t * 7.3) * 14 + Math.sin(t * 17.1) * 9;
    const deskVal = 26 + Math.sin(t * 3.9 + 1.2) * 10 + Math.cos(t * 11.4) * 5;
    const masterVal = Math.min(92, Math.max(micVal, deskVal) + 5);
    [
      ["mic", micVal],
      ["desk", deskVal],
      ["master", masterVal],
    ].forEach(([key, val]) => {
      const m = meters[key];
      if (!m || !m.el) return;
      const pct = Math.max(6, Math.min(96, val));
      m.peak = Math.max(pct, m.peak - 0.35);
      m.el.style.width = pct.toFixed(1) + "%";
      if (m.peakEl) m.peakEl.style.left = m.peak.toFixed(1) + "%";
      if (m.dbEl) {
        const db = (-48 + (pct / 100) * 48).toFixed(1);
        m.dbEl.textContent = db + " dB";
      }
    });

    // Update frame pacing sparkline every ~8 frames
    if (Math.floor(t * 60) % 6 === 0 && pctx && pacingCanvas) {
      const frameMs = 16.6 + (Math.sin(t * 4.2) * 0.18) + (Math.random() - 0.5) * 0.16;
      pacingHistory.push(frameMs);
      if (pacingHistory.length > 44) pacingHistory.shift();

      const w = pacingCanvas.width;
      const h = pacingCanvas.height;
      pctx.clearRect(0, 0, w, h);
      pctx.strokeStyle = "rgba(255,255,255,0.06)";
      pctx.beginPath();
      pctx.moveTo(0, h / 2);
      pctx.lineTo(w, h / 2);
      pctx.stroke();

      pctx.beginPath();
      pacingHistory.forEach((v, i) => {
        const x = (i / (pacingHistory.length - 1)) * w;
        const y = h / 2 - (v - 16.6) * 28;
        if (i === 0) pctx.moveTo(x, y);
        else pctx.lineTo(x, y);
      });
      pctx.strokeStyle = "#f97316";
      pctx.lineWidth = 1.8;
      pctx.stroke();

      if (p99El) p99El.textContent = Math.max(...pacingHistory).toFixed(1) + " ms";
      if (fpsEl) fpsEl.textContent = (1000 / frameMs).toFixed(1) + " FPS";
      if (syncEl) syncEl.textContent = "A/V " + (0.15 + Math.abs(Math.sin(t)) * 0.12).toFixed(1) + "ms";
    }

    // Update timecode
    if (timecodeEl) {
      const totalFrames = Math.floor((868 + t) * 60);
      const ff = String(totalFrames % 60).padStart(2, "0");
      const ss = String(Math.floor(totalFrames / 60) % 60).padStart(2, "0");
      const mm = String(Math.floor(totalFrames / 3600) % 60).padStart(2, "0");
      timecodeEl.textContent = "00:" + mm + ":" + ss + ":" + ff;
    }

    requestAnimationFrame(drawStudioFrame);
  }

  requestAnimationFrame(drawStudioFrame);
})();

// Comparison matrix category filter
(() => {
  const buttons = Array.from(document.querySelectorAll(".chip-filter"));
  const rows = Array.from(document.querySelectorAll("#compare-matrix tbody tr"));
  if (!buttons.length || !rows.length) return;
  buttons.forEach((btn) => {
    btn.addEventListener("click", () => {
      const f = btn.dataset.filter;
      buttons.forEach((b) => b.classList.toggle("active", b === btn));
      rows.forEach((r) => {
        r.hidden = !(f === "all" || r.dataset.cat === f);
      });
    });
  });
})();
