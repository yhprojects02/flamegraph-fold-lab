const state = {
  presets: [],
  activePresetId: null,
  primaryFile: null,
  baselineFile: null,
  primaryFilename: "profile.folded",
  baselineFilename: "",
  result: null,
  zoomNodeId: 0,
  searchQuery: "",
};

const SUBSYSTEM_COLORS = {
  "Memory & Alloc": "#DC2626",
  "Locks & Sync": "#D97706",
  "Kernel & Syscall": "#7C3AED",
  "Parsing & Regex": "#0284C7",
  "I/O, Net & TLS": "#0D9488",
  Application: "#2346FF",
  Root: "#1E293B",
};

const $ = (id) => document.getElementById(id);

function escapeHtml(str) {
  return String(str)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

function downloadText(filename, content, mime) {
  const blob = new Blob([content], { type: mime });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
}

async function copyText(btn, content) {
  try {
    await navigator.clipboard.writeText(content);
    const prev = btn.textContent;
    btn.textContent = "Copied";
    setTimeout(() => {
      btn.textContent = prev;
    }, 1200);
  } catch {
    btn.textContent = "Copy failed";
  }
}

function setupDropzone(zoneEl, inputEl, labelEl, isBaseline) {
  zoneEl.addEventListener("click", () => inputEl.click());
  zoneEl.addEventListener("keydown", (e) => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      inputEl.click();
    }
  });
  zoneEl.addEventListener("dragover", (e) => {
    e.preventDefault();
    zoneEl.classList.add("dragover");
  });
  zoneEl.addEventListener("dragleave", () => zoneEl.classList.remove("dragover"));
  zoneEl.addEventListener("drop", (e) => {
    e.preventDefault();
    zoneEl.classList.remove("dragover");
    if (e.dataTransfer.files && e.dataTransfer.files[0]) {
      handleFileSelection(e.dataTransfer.files[0], labelEl, isBaseline);
    }
  });
  inputEl.addEventListener("change", () => {
    if (inputEl.files && inputEl.files[0]) {
      handleFileSelection(inputEl.files[0], labelEl, isBaseline);
    }
  });
}

function handleFileSelection(file, labelEl, isBaseline) {
  state.activePresetId = null;
  renderPresets();
  if (isBaseline) {
    state.baselineFile = file;
    state.baselineFilename = file.name;
    labelEl.textContent = `Baseline: ${file.name}`;
  } else {
    state.primaryFile = file;
    state.primaryFilename = file.name;
    labelEl.textContent = `Loaded: ${file.name}`;
  }
  runAnalysis();
}

async function loadPresets() {
  const res = await fetch("/api/presets");
  const data = await res.json();
  state.presets = data.presets || [];
  renderPresets();
  if (state.presets.length > 0) {
    selectPreset(state.presets[0].id);
  }
}

function renderPresets() {
  const list = $("preset-list");
  list.innerHTML = state.presets
    .map(
      (p) => `
      <button type="button" class="preset-item ${state.activePresetId === p.id ? "active" : ""}" data-preset="${escapeHtml(p.id)}">
        <div class="preset-name">${escapeHtml(p.name)}</div>
        <div class="preset-sub">${escapeHtml(p.subtitle)}</div>
      </button>`
    )
    .join("");
  list.querySelectorAll(".preset-item").forEach((btn) => {
    btn.addEventListener("click", () => selectPreset(btn.dataset.preset));
  });
}

function selectPreset(id) {
  const p = state.presets.find((x) => x.id === id);
  if (!p) return;
  state.activePresetId = id;
  state.primaryFile = null;
  state.baselineFile = null;
  state.primaryFilename = p.filename;
  state.baselineFilename = p.baselineFilename || "";
  $("primary-textarea").value = p.content;
  $("baseline-textarea").value = p.baselineContent || "";
  $("primary-file-label").textContent = "Drop .folded, perf script, or .csv";
  $("baseline-file-label").textContent = p.baselineFilename
    ? `Preset baseline: ${p.baselineFilename}`
    : "Optional baseline for diff mode";
  renderPresets();
  runAnalysis();
}

async function runAnalysis() {
  const errEl = $("error-banner");
  errEl.hidden = true;
  const collapseRecursion = $("opt-recursion").checked;
  const stripAddresses = $("opt-addresses").checked;
  const minSamplePct = parseFloat($("opt-min-pct").value) || 0.25;

  let res;
  try {
    if (state.primaryFile || state.baselineFile) {
      const form = new FormData();
      if (state.primaryFile) {
        form.append("file", state.primaryFile);
      } else {
        form.append("content", $("primary-textarea").value);
        form.append("filename", state.primaryFilename);
      }
      if (state.baselineFile) {
        form.append("baseline", state.baselineFile);
      } else if ($("baseline-textarea").value.trim()) {
        form.append("baselineContent", $("baseline-textarea").value);
        form.append("baselineFilename", state.baselineFilename || "baseline.folded");
      }
      form.append("collapseRecursion", String(collapseRecursion));
      form.append("stripAddresses", String(stripAddresses));
      form.append("minSamplePct", String(minSamplePct));
      res = await fetch("/api/analyze", { method: "POST", body: form });
    } else {
      res = await fetch("/api/analyze", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          content: $("primary-textarea").value,
          baselineContent: $("baseline-textarea").value,
          filename: state.primaryFilename,
          baselineFilename: state.baselineFilename,
          collapseRecursion,
          stripAddresses,
          minSamplePct,
        }),
      });
    }
    const data = await res.json();
    if (!res.ok) {
      errEl.textContent = data.error || "Analysis failed";
      errEl.hidden = false;
      return;
    }
    state.result = data;
    state.zoomNodeId = 0;
    renderResult();
  } catch (e) {
    errEl.textContent = `Request error: ${e.message}`;
    errEl.hidden = false;
  }
}

function renderResult() {
  const r = state.result;
  if (!r) return;

  $("meta-format").textContent = `${r.detectedFormat}${r.diffMode ? " (Diff)" : ""}`;
  $("meta-samples").textContent = `${r.totalSamples.toLocaleString()} samples`;

  const verdictEl = $("verdict-text");
  verdictEl.textContent = r.verdict.replaceAll("_", " ");
  verdictEl.className = "verdict-value " + (
    r.verdict === "HOTSPOT_CRITICAL" ? "critical" :
    r.verdict === "OPTIMIZE_RECOMMENDED" ? "warn" : "ok"
  );
  $("score-text").textContent = `${r.healthScore}/100`;

  $("subsystem-bar").innerHTML = r.subsystems
    .map((s) => `<div class="proportion-seg" style="width:${s.pct}%;background:${s.color}" title="${escapeHtml(s.name)}: ${s.pct.toFixed(1)}%"></div>`)
    .join("");
  $("subsystem-legend").innerHTML = r.subsystems
    .map(
      (s) => `<span class="legend-item"><span class="legend-dot" style="background:${s.color}"></span>${escapeHtml(s.name)} ${s.pct.toFixed(1)}%</span>`
    )
    .join("");

  $("count-findings").textContent = r.findings.length;
  $("count-hotspots").textContent = r.hotspots.length;
  $("stat-samples").textContent = r.totalSamples.toLocaleString();
  $("stat-stacks").textContent = r.uniqueStacks.toLocaleString();
  $("stat-frames").textContent = r.uniqueFrames.toLocaleString();
  $("stat-depth").textContent = r.maxDepth;

  renderFlameGraph();
  renderFindings();
  renderHotspots();
  renderExports();
}

function getFrameColor(node, diffMode, matchesSearch) {
  if (state.searchQuery && !matchesSearch) {
    return "#CBD5E1";
  }
  if (node.depth === 0) return "#1E293B";
  if (diffMode) {
    if (node.deltaPct >= 5) return "#DC2626";
    if (node.deltaPct >= 1.5) return "#EA580C";
    if (node.deltaPct <= -5) return "#1D4ED8";
    if (node.deltaPct <= -1.5) return "#0284C7";
    return "#64748B";
  }
  return SUBSYSTEM_COLORS[node.subsystem] || "#2346FF";
}

function renderFlameGraph() {
  const r = state.result;
  if (!r) return;
  const nodes = r.flameNodes || [];
  const zoomNode = nodes.find((n) => n.id === state.zoomNodeId) || nodes[0];
  if (!zoomNode) return;

  const zoomStart = zoomNode.start;
  const zoomEnd = zoomNode.start + zoomNode.value;
  const zoomSpan = Math.max(zoomNode.value, 1);

  const visible = nodes.filter(
    (n) => n.depth >= zoomNode.depth && n.start + n.value > zoomStart && n.start < zoomEnd
  );
  const maxRelDepth = visible.reduce((m, n) => Math.max(m, n.depth - zoomNode.depth), 0);

  const width = 1040;
  const rowH = 26;
  const gap = 2;
  const pad = 8;
  const usableW = width - pad * 2;
  const height = (maxRelDepth + 1) * (rowH + gap) + 18;
  const baseY = height - 8;
  const q = state.searchQuery.trim().toLowerCase();

  let rects = "";
  for (const n of visible) {
    const clampedStart = Math.max(n.start, zoomStart);
    const clampedEnd = Math.min(n.start + n.value, zoomEnd);
    const x = pad + ((clampedStart - zoomStart) / zoomSpan) * usableW;
    const w = ((clampedEnd - clampedStart) / zoomSpan) * usableW;
    if (w < 1.5) continue;
    const relDepth = n.depth - zoomNode.depth;
    const y = baseY - (relDepth + 1) * (rowH + gap);
    const matches = q ? n.name.toLowerCase().includes(q) : true;
    const fill = getFrameColor(n, r.diffMode, matches);
    const maxChars = Math.floor((w - 10) / 7);
    const label = w >= 48
      ? (n.name.length > maxChars && maxChars > 3 ? n.name.slice(0, maxChars - 3) + "..." : n.name)
      : "";
    rects += `<g class="flame-frame" data-id="${n.id}">
      <rect x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${Math.max(w - 1, 1).toFixed(1)}" height="${rowH}" rx="2" fill="${fill}" fill-opacity="0.9" stroke="#FFFFFF" stroke-width="1"/>
      ${label ? `<text x="${(x + 5).toFixed(1)}" y="${(y + 16.5).toFixed(1)}" font-size="11.5" font-weight="500" fill="#FFFFFF">${escapeHtml(label)}</text>` : ""}
    </g>`;
  }

  $("flame-canvas").innerHTML = `<svg class="flame-svg" viewBox="0 0 ${width} ${height}">${rects}</svg>`;
  $("flame-canvas").querySelectorAll(".flame-frame").forEach((g) => {
    const id = Number(g.dataset.id);
    const node = nodes.find((n) => n.id === id);
    g.addEventListener("mouseenter", () => {
      if (!node) return;
      const diffTxt = r.diffMode && node.depth > 0
        ? ` | Baseline ${node.baselinePct.toFixed(1)}% | Delta ${node.deltaPct >= 0 ? "+" : ""}${node.deltaPct.toFixed(1)}%`
        : "";
      $("frame-inspector").textContent = `${node.name} — Total ${node.pct.toFixed(1)}% (${node.value}) | Self ${node.selfPct.toFixed(1)}% (${node.selfValue}) | ${node.subsystem}${diffTxt}`;
    });
    g.addEventListener("click", () => {
      state.zoomNodeId = id;
      renderFlameGraph();
    });
  });
}

function renderFindings() {
  const r = state.result;
  $("findings-list").innerHTML = r.findings
    .map(
      (f) => `
      <article class="finding-row ${escapeHtml(f.severity)}">
        <div class="finding-top">
          <div class="finding-title">${escapeHtml(f.title)}</div>
          <div class="finding-code">${escapeHtml(f.severity)} · ${escapeHtml(f.code)}</div>
        </div>
        <div class="finding-grid">
          <div><strong>Root cause:</strong> ${escapeHtml(f.detail)}</div>
          <div><strong>Recommended fix:</strong> ${escapeHtml(f.recommendation)}</div>
        </div>
      </article>`
    )
    .join("");
}

function renderHotspots() {
  const r = state.result;
  $("col-delta-head").textContent = r.diffMode ? "Delta %" : "Call sites";
  $("hotspots-list").innerHTML = r.hotspots
    .map((h) => {
      const col4 = r.diffMode
        ? `<span class="${h.deltaTotalPct > 0.4 ? "delta-pos" : h.deltaTotalPct < -0.4 ? "delta-neg" : ""}">${h.deltaTotalPct >= 0 ? "+" : ""}${h.deltaTotalPct.toFixed(1)}%</span>`
        : `${h.callSites}`;
      return `
        <div class="hotspot-row">
          <div>
            <div class="hotspot-symbol">${escapeHtml(h.name)}</div>
            <div class="hotspot-sub">${escapeHtml(h.subsystem)}</div>
          </div>
          <div>${h.selfPct.toFixed(1)}%</div>
          <div>${h.totalPct.toFixed(1)}%</div>
          <div>${col4}</div>
        </div>`;
    })
    .join("");
}

function renderExports() {
  const r = state.result;
  $("export-md-preview").textContent = r.markdownReport;
  const slimJson = JSON.stringify(
    {
      filename: r.filename,
      detectedFormat: r.detectedFormat,
      diffMode: r.diffMode,
      verdict: r.verdict,
      healthScore: r.healthScore,
      totalSamples: r.totalSamples,
      uniqueStacks: r.uniqueStacks,
      uniqueFrames: r.uniqueFrames,
      maxDepth: r.maxDepth,
      subsystems: r.subsystems,
      findings: r.findings,
      topHotspots: r.hotspots.slice(0, 15),
    },
    null,
    2
  );
  $("export-json-preview").textContent = slimJson;
}

function initTabs() {
  document.querySelectorAll(".tab-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll(".tab-btn").forEach((b) => {
        b.classList.remove("active");
        b.setAttribute("aria-selected", "false");
      });
      document.querySelectorAll(".tab-panel").forEach((p) => {
        p.classList.remove("active");
        p.hidden = true;
      });
      btn.classList.add("active");
      btn.setAttribute("aria-selected", "true");
      const target = $(`panel-${btn.dataset.tab}`);
      target.classList.add("active");
      target.hidden = false;
    });
  });
}

function init() {
  setupDropzone($("primary-dropzone"), $("primary-file"), $("primary-file-label"), false);
  setupDropzone($("baseline-dropzone"), $("baseline-file"), $("baseline-file-label"), true);
  initTabs();

  $("analyze-btn").addEventListener("click", runAnalysis);
  $("opt-recursion").addEventListener("change", runAnalysis);
  $("opt-addresses").addEventListener("change", runAnalysis);
  $("reset-zoom-btn").addEventListener("click", () => {
    state.zoomNodeId = 0;
    renderFlameGraph();
  });
  $("symbol-search").addEventListener("input", (e) => {
    state.searchQuery = e.target.value;
    renderFlameGraph();
  });
  $("download-svg-btn").addEventListener("click", () => {
    if (state.result) downloadText(`${state.result.filename}.svg`, state.result.svg, "image/svg+xml");
  });
  $("download-folded-btn").addEventListener("click", () => {
    if (state.result) downloadText(`${state.result.filename}.folded`, state.result.normalizedFolded, "text/plain");
  });
  $("copy-md-btn").addEventListener("click", () => {
    if (state.result) copyText($("copy-md-btn"), state.result.markdownReport);
  });
  $("download-md-btn").addEventListener("click", () => {
    if (state.result) downloadText(`${state.result.filename}-audit.md`, state.result.markdownReport, "text/markdown");
  });
  $("copy-json-btn").addEventListener("click", () => {
    copyText($("copy-json-btn"), $("export-json-preview").textContent);
  });
  $("download-json-btn").addEventListener("click", () => {
    if (state.result) downloadText(`${state.result.filename}-telemetry.json`, $("export-json-preview").textContent, "application/json");
  });

  loadPresets();
}

init();
