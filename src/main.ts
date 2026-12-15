import "./style.css";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  api,
  type DetectedGame,
  type GpuInfo,
  type LayerStatus,
  type Profile,
  type RunningProcess,
  type RuntimeStatus,
} from "./api";
import {
  cleanProfileName,
  escapeHtml,
  escapeAttr,
  findProfileMatch,
  liveOverlayEnabled,
  normalizeExe,
  shouldAutoAttachOnLaunch,
  shouldAutoAttachOnScan,
  shouldPollLiveStats,
  shouldSyncOverlayProfile,
} from "./lib";

type View = "dashboard" | "upscaling" | "framegen" | "overlay" | "profiles" | "settings";

interface State {
  view: View;
  games: DetectedGame[];
  gpus: GpuInfo[];
  profiles: Profile[];
  activeProfileId: string | null;
  runtime: RuntimeStatus;
  layer: LayerStatus | null;
  selectedPid: number | null;
  scanning: boolean;
  autoAttachOnScan: boolean;
  autoAttachOnLaunch: boolean;
  processes: RunningProcess[];
  processesLoading: boolean;
  processFilter: string;
  pendingDeleteId: string | null;
  toast: string | null;
}

const AUTO_ATTACH_KEY = "zyrax.autoAttachOnScan";
const AUTO_ATTACH_LAUNCH_KEY = "zyrax.autoAttachOnLaunch";

/// Both auto-attach modes are on by default: they only act on games the user
/// already bound to a profile.
function loadBooleanPreference(key: string, fallback: boolean): boolean {
  try {
    const raw = window.localStorage.getItem(key);
    return raw === null ? fallback : raw === "1";
  } catch {
    return fallback;
  }
}

function saveBooleanPreference(key: string, value: boolean): void {
  try {
    window.localStorage.setItem(key, value ? "1" : "0");
  } catch {
    // Storage unavailable: keep the in-memory value for this session.
  }
}

function loadAutoAttachPreference(): boolean {
  return loadBooleanPreference(AUTO_ATTACH_KEY, true);
}

function saveAutoAttachPreference(enabled: boolean): void {
  saveBooleanPreference(AUTO_ATTACH_KEY, enabled);
}

function loadAutoAttachLaunchPreference(): boolean {
  return loadBooleanPreference(AUTO_ATTACH_LAUNCH_KEY, true);
}

function saveAutoAttachLaunchPreference(enabled: boolean): void {
  saveBooleanPreference(AUTO_ATTACH_LAUNCH_KEY, enabled);
}

const state: State = {
  view: "dashboard",
  games: [],
  gpus: [],
  profiles: [],
  activeProfileId: null,
  runtime: {
    state: "idle",
    pid: null,
    gameName: null,
    upscaler: null,
    scaleFactor: 1.5,
    sharpness: 0.5,
    frameGeneration: false,
    overlayEnabled: false,
    overlayShowFps: true,
    overlayShowScale: true,
    overlayPosition: "bottom-left",
    injectedAt: null,
    message: "Ready. Select a game to attach Zyrax.",
  },
  layer: null,
  selectedPid: null,
  scanning: false,
  autoAttachOnScan: loadAutoAttachPreference(),
  autoAttachOnLaunch: loadAutoAttachLaunchPreference(),
  processes: [],
  processesLoading: false,
  processFilter: "",
  pendingDeleteId: null,
  toast: null,
};

const appWindow = getCurrentWindow();

interface NavItem {
  id: View;
  label: string;
  active: string;
  idle: string;
}

const NAV: NavItem[] = [
  {
    id: "dashboard",
    label: "DASHBOARD",
    active: "bg-cyber-neon/10 border-cyber-neon/60 text-cyber-neon shadow-neon-cyan",
    idle: "border-cyber-neon/25 text-cyber-neon/70 hover:bg-cyber-neon/10 hover:border-cyber-neon/50",
  },
  {
    id: "upscaling",
    label: "UPSCALING",
    active: "bg-cyber-cyan/10 border-cyber-cyan/60 text-cyber-cyan shadow-neon-cyan",
    idle: "border-cyber-cyan/25 text-cyber-cyan/70 hover:bg-cyber-cyan/10 hover:border-cyber-cyan/50",
  },
  {
    id: "framegen",
    label: "FRAME GEN",
    active: "bg-cyber-magenta/10 border-cyber-magenta/60 text-cyber-magenta shadow-neon-magenta",
    idle: "border-cyber-magenta/25 text-cyber-magenta/70 hover:bg-cyber-magenta/10 hover:border-cyber-magenta/50",
  },
  {
    id: "overlay",
    label: "OVERLAY",
    active: "bg-cyber-green/10 border-cyber-green/60 text-cyber-green shadow-neon-green",
    idle: "border-cyber-green/25 text-cyber-green/70 hover:bg-cyber-green/10 hover:border-cyber-green/50",
  },
  {
    id: "profiles",
    label: "PROFILES",
    active: "bg-cyber-orange/10 border-cyber-orange/60 text-cyber-orange shadow-neon-orange",
    idle: "border-cyber-orange/25 text-cyber-orange/70 hover:bg-cyber-orange/10 hover:border-cyber-orange/50",
  },
  {
    id: "settings",
    label: "SETTINGS",
    active: "bg-white/5 border-white/40 text-gray-200 shadow-neon-cyan",
    idle: "border-white/15 text-gray-400 hover:bg-white/5 hover:border-white/30",
  },
];

function activeProfile(): Profile | null {
  return state.profiles.find((p) => p.id === state.activeProfileId) ?? state.profiles[0] ?? null;
}

/// True when the current build cannot attach at all (Windows: no DXGI hook).
function layerUnavailable(): boolean {
  return state.layer != null && !state.layer.supported;
}

/// Platform banner shown when the FSR layer cannot run in this build.
function platformNotice(): string {
  const msg =
    state.layer?.message ??
    "The Vulkan FSR layer is not available on this platform.";
  return `<div class="border border-cyber-orange/40 bg-cyber-orange/5 px-3 py-2 mb-4 text-[11px] text-cyber-orange">
    ${escapeHtml(msg)}
  </div>`;
}

function uid(): string {
  return `p_${Date.now()}_${Math.floor(Math.random() * 1000)}`;
}

let toastSeq = 0;

function toast(msg: string) {
  // A new toast replaces the previous one, so the older timer must not clear
  // the newer message just because the text happens to be identical.
  const seq = ++toastSeq;
  state.toast = msg;
  render();
  window.setTimeout(() => {
    if (toastSeq === seq) {
      state.toast = null;
      render();
    }
  }, 2600);
}

function hookBadge(): string {
  const map: Record<string, [string, string]> = {
    idle: ["IDLE", "text-gray-400 border-gray-500/40"],
    attaching: ["ATTACHING", "text-cyber-orange border-cyber-orange/50 pulse-glow"],
    active: ["ACTIVE", "text-cyber-green border-cyber-green/60"],
    failed: ["FAILED", "text-cyber-pink border-cyber-pink/60"],
  };
  const [label, cls] = map[state.runtime.state] ?? map.idle;
  return `<span class="px-2 py-0.5 text-[10px] border ${cls}">${label}</span>`;
}

function statusDot(on: boolean): string {
  return `<span class="inline-block w-2 h-2 rounded-full ${on ? "bg-cyber-green shadow-[0_0_8px_#00ff88]" : "bg-gray-600"}"></span>`;
}

function filteredProcesses(): RunningProcess[] {
  const query = state.processFilter.trim().toLowerCase();
  if (!query) return state.processes;
  return state.processes.filter(
    (p) =>
      p.name.toLowerCase().includes(query) ||
      String(p.pid).includes(query) ||
      (p.exe ?? "").toLowerCase().includes(query)
  );
}

/// Inner HTML of the manual attach list. Kept separate so the filter can update
/// only this node instead of re-rendering the whole dashboard.
function renderProcessList(): string {
  if (state.processesLoading) {
    return `<div class="text-xs text-gray-500 py-2">Loading processes...</div>`;
  }
  if (state.processes.length === 0) {
    return `<div class="text-xs text-gray-500 py-2">No process list yet. Press LIST PROCESSES.</div>`;
  }
  const processes = filteredProcesses();
  if (processes.length === 0) {
    return `<div class="text-xs text-gray-500 py-2">No process matches "${escapeHtml(
      state.processFilter
    )}".</div>`;
  }
  return `<div class="space-y-1 max-h-56 overflow-auto">
    ${processes
      .map(
        (p) => `
      <div class="flex items-center justify-between px-2 py-1.5 border ${
        state.selectedPid === p.pid
          ? "border-cyber-neon/60 bg-cyber-neon/10"
          : "border-white/5 hover:border-cyber-cyan/30"
      } transition-all">
        <div class="min-w-0">
          <div class="text-sm text-white truncate">${escapeHtml(p.name)}${
            state.runtime.pid === p.pid && state.runtime.state === "active"
              ? ` <span class="text-[9px] px-1 border border-cyber-green/50 text-cyber-green">ATTACHED</span>`
              : ""
          }</div>
          <div class="text-[10px] text-gray-500 truncate">pid ${p.pid} · ${p.cpuUsage.toFixed(
            1
          )}% CPU · ${p.memoryMb} MB</div>
        </div>
        <button data-action="attach-process" data-pid="${p.pid}" ${
          layerUnavailable() ? "disabled" : ""
        } class="ml-3 px-3 py-1 text-xs border border-cyber-cyan/40 text-cyber-cyan hover:bg-cyber-cyan/10 transition-all ${
          layerUnavailable() ? "opacity-40 cursor-not-allowed" : ""
        }">${layerUnavailable() ? "UNAVAILABLE" : "ATTACH"}</button>
      </div>`
      )
      .join("")}
  </div>`;
}

function renderDashboard(): string {
  const gpu = state.gpus[0];
  const active = activeProfile();
  const attached = state.runtime.state === "active";

  const gpuCard = gpu
    ? `
      <div class="flex items-start justify-between">
        <div>
          <div class="text-xs text-cyber-neon/70 mb-1">GPU DETECTED</div>
          <div class="text-lg text-white">${escapeHtml(gpu.name)}</div>
          <div class="text-xs text-gray-400 mt-1">${escapeHtml(gpu.vendor)} · driver: ${escapeHtml(gpu.driver)}${
        gpu.vramMb ? ` · ${gpu.vramMb} MB VRAM` : ""
      }</div>
        </div>
        <div class="flex flex-wrap gap-1 justify-end max-w-[45%]">
          ${gpu.apiSupport
            .map(
              (a) =>
                `<span class="px-1.5 py-0.5 text-[10px] border border-cyber-cyan/40 text-cyber-cyan">${escapeHtml(
                  a
                )}</span>`
            )
            .join("")}
        </div>
      </div>
      ${
        layerUnavailable()
          ? '<div class="mt-2 text-[10px] text-gray-500">DirectX entries are hardware capabilities. This build only implements FSR on Linux.</div>'
          : ""
      }`
    : `<div class="text-sm text-gray-500">No GPU detected.</div>`;

  return `
    <h1 class="text-xl font-bold text-cyber-neon cyber-glow mb-1">[ SYSTEM STATUS ]</h1>
    <div class="h-px bg-gradient-to-r from-cyber-neon via-cyber-magenta to-transparent mb-6"></div>
    ${layerUnavailable() ? platformNotice() : ""}

    <div class="grid grid-cols-1 xl:grid-cols-2 gap-4 mb-4">
      <div class="bg-cyber-panel/60 border border-cyber-neon/40 p-4 hover:shadow-neon-cyan transition-all">${gpuCard}</div>

      <div class="bg-cyber-panel/60 border ${
        attached ? "border-cyber-green/50" : "border-cyber-pink/40"
      } p-4 transition-all">
        <div class="flex items-center justify-between mb-3">
          <div class="text-xs text-gray-400">RUNTIME</div>
          ${hookBadge()}
        </div>
        <div class="text-lg text-white">${
          escapeHtml(state.runtime.gameName ?? "NO GAME ATTACHED")
        }</div>
        <div class="text-xs text-gray-400 mt-1">${escapeHtml(state.runtime.message)}</div>
        ${
          attached
            ? `<div class="mt-3 text-xs text-cyber-cyan/80">
                UPSCALER: <span class="text-cyber-cyan">${escapeHtml(
                  (state.runtime.upscaler ?? "none").toUpperCase()
                )}</span>
                · FRAMEGEN: <span class="${state.runtime.frameGeneration ? "text-cyber-green" : "text-gray-500"}">${
                state.runtime.frameGeneration ? "ON" : "OFF"
              }</span>
                · OVERLAY: <span class="${state.runtime.overlayEnabled ? "text-cyber-green" : "text-gray-500"}">${
                state.runtime.overlayEnabled ? "ON" : "OFF"
              }</span>
              </div>
              <button data-action="detach" class="mt-3 w-full px-3 py-1.5 border border-cyber-pink/50 text-cyber-pink text-xs hover:bg-cyber-pink/10 transition-all">DETACH</button>`
            : ""
        }
      </div>
    </div>

    <div class="bg-cyber-panel/60 border border-cyber-cyan/40 p-4 mb-4">
      <div class="flex flex-wrap items-center justify-between gap-2 mb-3">
        <div class="text-sm text-cyber-cyan">[ RUNNING GAMES ]</div>
        <div class="flex flex-wrap items-center gap-2">
          <button data-action="toggle-auto-attach" aria-pressed="${state.autoAttachOnScan}" title="Attach the matching profile when you press SCAN GAMES" class="px-3 py-1 border text-[11px] transition-all ${
            state.autoAttachOnScan
              ? "border-cyber-green/50 text-cyber-green bg-cyber-green/10"
              : "border-white/10 text-gray-400 hover:border-cyber-green/30"
          }">SCAN ATTACH: ${state.autoAttachOnScan ? "ON" : "OFF"}</button>
          <button data-action="toggle-auto-attach-launch" aria-pressed="${state.autoAttachOnLaunch}" title="Attach the profile bound to a game when that game starts" class="px-3 py-1 border text-[11px] transition-all ${
            state.autoAttachOnLaunch
              ? "border-cyber-green/50 text-cyber-green bg-cyber-green/10"
              : "border-white/10 text-gray-400 hover:border-cyber-green/30"
          }">LAUNCH ATTACH: ${state.autoAttachOnLaunch ? "ON" : "OFF"}</button>
          <button data-action="scan" class="px-3 py-1 border border-cyber-green/50 text-cyber-green hover:bg-cyber-green/10 text-xs transition-all ${
            state.scanning ? "opacity-50 pointer-events-none" : ""
          }">${state.scanning ? "SCANNING..." : "SCAN GAMES"}</button>
        </div>
      </div>
      ${
        state.games.length === 0
          ? `<div class="text-xs text-gray-500 py-2">${
              state.scanning ? "Scanning processes..." : "No games detected. Launch a game and scan."
            }</div>`
          : `<div class="space-y-1 max-h-56 overflow-auto">
              ${state.games
                .map(
                  (g) => `
                <div class="flex items-center justify-between px-2 py-1.5 border ${
                  state.selectedPid === g.pid
                    ? "border-cyber-neon/60 bg-cyber-neon/10"
                    : "border-white/5 hover:border-cyber-cyan/30"
                } transition-all">
                  <div class="min-w-0">
                    <div class="text-sm text-white truncate">${escapeHtml(
                      g.name
                    )}</div>
                    <div class="text-[10px] text-gray-500 truncate">pid ${g.pid} · ${
                      escapeHtml(g.source)
                    }${g.launcher ? ` · ${escapeHtml(g.launcher)}` : ""}</div>
                  </div>
                  <button data-action="select-game" data-pid="${g.pid}" class="ml-3 px-3 py-1 text-xs border ${
                    state.selectedPid === g.pid
                      ? "border-cyber-neon text-cyber-neon"
                      : "border-cyber-cyan/40 text-cyber-cyan hover:bg-cyber-cyan/10"
                  } transition-all">${state.selectedPid === g.pid ? "SELECTED" : "SELECT"}</button>
                </div>`
                )
                .join("")}
            </div>`
      }
    </div>

    <div class="bg-cyber-panel/60 border border-cyber-cyan/40 p-4 mb-4">
      <div class="flex items-center justify-between mb-3">
        <div class="text-sm text-cyber-cyan">[ ATTACH MANUALLY ]</div>
        <button data-action="list-processes" class="px-3 py-1 border border-cyber-cyan/50 text-cyber-cyan hover:bg-cyber-cyan/10 text-xs transition-all ${
          state.processesLoading ? "opacity-50 pointer-events-none" : ""
        }">${state.processesLoading ? "LOADING..." : "LIST PROCESSES"}</button>
      </div>
      <input data-action="process-filter" type="text" value="${escapeAttr(
        state.processFilter
      )}" placeholder="Filter by name, exe or PID" maxlength="120"
        class="w-full bg-black/40 border border-cyber-cyan/30 text-gray-200 px-3 py-1.5 text-xs mb-2 outline-none focus:border-cyber-cyan" />
      <div id="process-list">${renderProcessList()}</div>
      <div class="text-[10px] text-gray-500 mt-2">
        ${
          layerUnavailable()
            ? "Attach is not available in this build: the Vulkan layer and DXGI hook are Linux-only."
            : "The game must already have loaded the Vulkan layer. If it was running before you installed the layer, restart it."
        }
      </div>
    </div>

    <div class="bg-cyber-panel/60 border border-cyber-orange/40 p-4">
      <div class="text-sm text-cyber-orange mb-3">[ ACTIVE PROFILE ]</div>
      <div class="flex items-center justify-between">
        <div>
          <div class="text-lg text-white">${active ? escapeHtml(active.name) : "NONE"}</div>
          <div class="text-xs text-gray-400">${
            active
              ? `Upscaler: ${escapeHtml(active.upscaler.toUpperCase())} · x${active.scaleFactor} · FrameGen: ${
                  active.frameGeneration ? "ON" : "OFF"
                }`
              : "Create a profile to get started"
          }</div>
          ${
            active?.gameExe
              ? `<div class="text-[10px] text-cyber-cyan/80 mt-1">BOUND TO: ${escapeHtml(
                  active.gameExe
                )}</div>`
              : ""
          }
        </div>
        <button data-action="apply" ${
          layerUnavailable() ? "disabled" : ""
        } class="px-4 py-2 border border-cyber-green/50 text-cyber-green hover:bg-cyber-green/10 text-sm transition-all ${
          state.selectedPid === null || layerUnavailable() ? "opacity-40 pointer-events-none" : ""
        }">${layerUnavailable() ? "NOT AVAILABLE" : attached ? "RE-APPLY" : "APPLY TO GAME"}</button>
      </div>
    </div>
  `;
}

function renderUpscaling(): string {
  const p = activeProfile();
  const upscalers = [
    {
      id: "fsr",
      label: "FSR",
      desc: "AMD FidelityFX Super Resolution (the only backend implemented)",
      active: "border-cyber-neon/70 bg-cyber-neon/10 shadow-neon-cyan",
      idle: "border-white/10 hover:border-cyber-neon/40",
      title: "text-cyber-neon",
    },
  ];
  return `
    <h1 class="text-xl font-bold text-cyber-cyan cyber-glow mb-1">[ UPSCALING ]</h1>
    <div class="h-px bg-gradient-to-r from-cyber-cyan via-cyber-neon to-transparent mb-6"></div>
    ${layerUnavailable() ? platformNotice() : ""}
    ${
      !p
        ? `<div class="text-sm text-gray-500">Create a profile first.</div>`
        : `
      <fieldset ${layerUnavailable() ? "disabled" : ""} class="border-0 p-0 m-0 min-w-0 ${
        layerUnavailable() ? "opacity-50" : ""
      }">
      <div class="grid grid-cols-1 gap-3 mb-3">
        ${upscalers
          .map(
            (u) => `
          <button data-action="set-upscaler" data-value="${u.id}" class="text-left p-4 border transition-all ${
            p.upscaler === u.id ? u.active : u.idle
          }">
            <div class="text-lg font-bold ${u.title}">${u.label}</div>
            <div class="text-[11px] text-gray-400 mt-1">${u.desc}</div>
          </button>`
          )
          .join("")}
      </div>
      <div class="text-[11px] text-gray-500 mb-3">
        OFF is not a mode: detach the game to play at native resolution.
      </div>

      <div class="bg-cyber-panel/60 border border-cyber-cyan/30 p-5 space-y-6">
        <div>
          <div class="flex justify-between text-sm mb-2">
            <span class="text-cyber-cyan">SCALE FACTOR</span>
            <span id="scale-factor-value" class="text-white">x${p.scaleFactor.toFixed(2)}</span>
          </div>
          <input data-action="scale-factor" type="range" min="1" max="4" step="0.25" value="${p.scaleFactor}"
            class="w-full accent-cyber-cyan" />
          <div class="text-[10px] text-gray-500 mt-1">Internal resolution multiplier applied before presentation.</div>
        </div>
        <div>
          <div class="flex justify-between text-sm mb-2">
            <span class="text-cyber-cyan">SHARPNESS</span>
            <span id="sharpness-value" class="text-white">${Math.round(p.sharpness * 100)}%</span>
          </div>
          <input data-action="sharpness" type="range" min="0" max="1" step="0.05" value="${p.sharpness}"
            class="w-full accent-cyber-cyan" />
          <div class="text-[10px] text-gray-500 mt-1">Contrast-adaptive sharpening strength.</div>
        </div>
      </div>
      </fieldset>
    `
    }
  `;
}

function renderFramegen(): string {
  const p = activeProfile();
  return `
    <h1 class="text-xl font-bold text-cyber-magenta cyber-glow mb-1">[ FRAME GENERATION ]</h1>
    <div class="h-px bg-gradient-to-r from-cyber-magenta via-cyber-pink to-transparent mb-6"></div>
    ${layerUnavailable() ? platformNotice() : ""}
    ${
      !p
        ? `<div class="text-sm text-gray-500">Create a profile first.</div>`
        : `
      <div class="text-[11px] text-cyber-orange border border-cyber-orange/30 bg-cyber-orange/5 px-3 py-2 mb-3">
        Frame generation is not implemented; attached with FSR only. This preference is stored but never applied.
      </div>
      <div class="bg-cyber-panel/60 border border-cyber-magenta/40 p-5 mb-4 opacity-50 pointer-events-none">
        <div class="flex items-center justify-between">
          <div>
            <div class="text-sm text-white">ENABLE FRAME GENERATION</div>
            <div class="text-xs text-gray-400 mt-1">Interpolates synthetic frames between rendered frames.</div>
          </div>
          <button aria-label="Frame generation (not implemented)" aria-pressed="false" class="w-14 h-7 border border-gray-600 bg-transparent relative transition-all disabled">
            <span class="absolute top-0.5 left-0.5 bg-gray-500 w-6 h-6"></span>
          </button>
        </div>
      </div>

      <div class="bg-cyber-panel/60 border border-cyber-pink/30 p-5 opacity-50 pointer-events-none">
        <div class="text-sm text-cyber-pink mb-3">MULTIPLIER</div>
        <div class="grid grid-cols-3 gap-3">
          ${[2, 3, 4]
            .map(
              (m) => `
            <button class="py-3 border border-white/10 text-gray-400 disabled">
              <div class="text-xl font-bold">${m}x</div>
              <div class="text-[10px] mt-1">${m === 2 ? "Balanced" : m === 3 ? "Aggressive" : "Extreme"}</div>
            </button>`
            )
            .join("")}
        </div>
        <div class="text-[10px] text-gray-500 mt-3">
          Higher multipliers increase perceived smoothness but add latency and artifacts.
        </div>
      </div>
    `
    }
  `;
}

function renderOverlay(): string {
  const p = activeProfile();
  // While a game is attached the runtime owns the live overlay flag; a failed
  // profile save or a hotkey toggle must not make the UI show a stale value.
  const overlayOn = p
    ? liveOverlayEnabled(state.runtime.state, state.runtime.overlayEnabled, p.overlayEnabled)
    : false;
  const positions = [
    ["bottom-left", "BOTTOM LEFT"],
    ["bottom-right", "BOTTOM RIGHT"],
    ["top-left", "TOP LEFT"],
    ["top-right", "TOP RIGHT"],
  ] as const;

  return `
    <h1 class="text-xl font-bold text-cyber-green cyber-glow mb-1">[ OVERLAY ]</h1>
    <div class="h-px bg-gradient-to-r from-cyber-green via-cyber-cyan to-transparent mb-6"></div>
    ${layerUnavailable() ? platformNotice() : ""}
    ${
      !p
        ? `<div class="text-sm text-gray-500">Create a profile first.</div>`
        : `
      <fieldset ${layerUnavailable() ? "disabled" : ""} class="border-0 p-0 m-0 min-w-0 ${
        layerUnavailable() ? "opacity-50" : ""
      }">
      <div class="bg-cyber-panel/60 border border-cyber-green/40 p-5 mb-4">
        <div class="flex items-center justify-between">
          <div>
            <div class="text-sm text-white">IN-GAME OVERLAY</div>
            <div class="text-xs text-gray-400 mt-1">Draws a live HUD with the FSR shader.</div>
          </div>
          <button data-action="toggle-overlay" aria-label="Toggle in-game overlay" aria-pressed="${overlayOn}" class="w-14 h-7 border ${
            overlayOn
              ? "border-cyber-green/60 bg-cyber-green/20"
              : "border-gray-600 bg-transparent"
          } relative transition-all">
            <span class="absolute top-0.5 ${
              overlayOn ? "left-7 bg-cyber-green" : "left-0.5 bg-gray-500"
            } w-6 h-6 transition-all"></span>
          </button>
        </div>
      </div>

      <div class="bg-cyber-panel/60 border border-cyber-cyan/30 p-5 mb-4 ${
        overlayOn ? "" : "opacity-50"
      }">
        <div class="text-sm text-cyber-cyan mb-3">HUD ELEMENTS</div>
        <div class="grid grid-cols-2 gap-3">
          <button data-action="toggle-overlay-fps" class="px-3 py-2 border text-xs transition-all ${
            p.overlayShowFps
              ? "border-cyber-green/60 text-cyber-green bg-cyber-green/10"
              : "border-white/10 text-gray-400"
          }">FPS COUNTER: ${p.overlayShowFps ? "ON" : "OFF"}</button>
          <button data-action="toggle-overlay-scale" class="px-3 py-2 border text-xs transition-all ${
            p.overlayShowScale
              ? "border-cyber-green/60 text-cyber-green bg-cyber-green/10"
              : "border-white/10 text-gray-400"
          }">SCALE: ${p.overlayShowScale ? "ON" : "OFF"}</button>
        </div>
      </div>

      <div class="bg-cyber-panel/60 border border-cyber-cyan/30 p-5 mb-4 ${
        overlayOn ? "" : "opacity-50"
      }">
        <div class="text-sm text-cyber-cyan mb-3">POSITION</div>
        <div class="grid grid-cols-2 gap-3">
          ${positions
            .map(
              ([value, label]) => `
            <button data-action="set-overlay-position" data-value="${value}" class="px-3 py-2 border text-xs transition-all ${
              p.overlayPosition === value
                ? "border-cyber-cyan text-cyber-cyan bg-cyber-cyan/10"
                : "border-white/10 text-gray-400 hover:border-cyber-cyan/40"
            }">${label}</button>`
            )
            .join("")}
        </div>
      </div>

      <div class="bg-cyber-panel/60 border border-cyber-cyan/30 p-5">
        <div class="text-sm text-cyber-cyan mb-3">TOGGLE HOTKEY</div>
        <div class="flex items-center gap-3">
          <input data-action="hotkey" value="${escapeAttr(p.hotkeyToggle)}" maxlength="32"
            class="bg-black/40 border border-cyber-cyan/40 text-cyber-cyan px-3 py-2 text-sm w-48 outline-none focus:border-cyber-cyan" />
          <span class="text-[11px] text-gray-500">Global shortcut. Examples: F11, Ctrl+Shift+Z.</span>
        </div>
      </div>
      </fieldset>
    `
    }
  `;
}

function renderProfiles(): string {
  return `
    <h1 class="text-xl font-bold text-cyber-orange cyber-glow mb-1">[ PROFILES ]</h1>
    <div class="h-px bg-gradient-to-r from-cyber-orange via-cyber-pink to-transparent mb-6"></div>

    <div class="flex justify-end mb-3">
      <button data-action="new-profile" class="px-3 py-1.5 border border-cyber-green/50 text-cyber-green text-xs hover:bg-cyber-green/10 transition-all">+ NEW PROFILE</button>
    </div>

    ${
      state.profiles.length === 0
        ? `<div class="text-sm text-gray-500">No profiles yet.</div>`
        : `<div class="space-y-2">
            ${state.profiles
              .map(
                (p) => `
              <div class="flex items-center justify-between p-3 border ${
                p.id === state.activeProfileId
                  ? "border-cyber-neon/60 bg-cyber-neon/5"
                  : "border-white/10"
              }">
                <div class="min-w-0">
                  <div class="flex items-center gap-2">
                    <input data-action="rename-profile" data-id="${escapeAttr(p.id)}"
                      value="${escapeAttr(p.name)}" maxlength="48" aria-label="Profile name"
                      class="bg-transparent border-b border-transparent hover:border-cyber-orange/40 focus:border-cyber-orange text-sm text-white w-52 outline-none" />
                    ${
                      p.id === state.activeProfileId
                        ? `<span class="text-[9px] px-1.5 py-0.5 border border-cyber-neon/50 text-cyber-neon">ACTIVE</span>`
                        : ""
                    }
                  </div>
                  <div class="text-[10px] text-gray-500 mt-0.5">
                    ${escapeHtml(p.upscaler.toUpperCase())} x${p.scaleFactor} · FrameGen ${p.frameGeneration ? "ON" : "OFF"} · Overlay ${
                  p.overlayEnabled ? "ON" : "OFF"
                }
                  </div>
                  ${
                    p.gameExe
                      ? `<div class="text-[10px] text-cyber-cyan/80 mt-0.5">BOUND TO: ${escapeHtml(
                          p.gameExe
                        )}</div>`
                      : ""
                  }
                </div>
                <div class="flex gap-2 shrink-0">
                  ${
                    p.gameExe
                      ? `<button data-action="clear-game-binding" data-id="${escapeAttr(p.id)}" class="px-2 py-1 text-[11px] border border-cyber-orange/40 text-cyber-orange hover:bg-cyber-orange/10">CLEAR GAME BINDING</button>`
                      : ""
                  }
                  <button data-action="activate-profile" data-id="${escapeAttr(p.id)}" class="px-2 py-1 text-[11px] border border-cyber-cyan/40 text-cyber-cyan hover:bg-cyber-cyan/10">ACTIVATE</button>
                  <button data-action="delete-profile" data-id="${escapeAttr(p.id)}" class="px-2 py-1 text-[11px] border transition-all ${
                    state.pendingDeleteId === p.id
                      ? "border-cyber-pink text-white bg-cyber-pink/30"
                      : "border-cyber-pink/40 text-cyber-pink hover:bg-cyber-pink/10"
                  }">${state.pendingDeleteId === p.id ? "CONFIRM?" : "DEL"}</button>
                </div>
              </div>`
              )
              .join("")}
          </div>`
    }
  `;
}

function formatLabel(format: number): string {
  const map: Record<number, string> = {
    44: "B8G8R8A8_UNORM",
    50: "B8G8R8A8_SRGB",
    97: "R16G16B16A16_SFLOAT",
  };
  return map[format] ?? `VkFormat ${format}`;
}

function renderLayerCard(): string {
  const layer = state.layer;
  const shell = (body: string) => `
      <div class="bg-cyber-panel/60 border border-white/10 p-4">
        <div class="text-sm text-cyber-cyan mb-2">VULKAN FSR LAYER</div>
        ${body}
      </div>`;

  if (!layer) return shell('<div class="text-xs text-gray-400">Checking layer status...</div>');

  if (!layer.supported) {
    return shell(`
      <div class="flex items-center justify-between mb-2">
        <div class="text-xs text-gray-400">${escapeHtml(layer.message)}</div>
        <div class="text-xs font-bold shrink-0 ml-3 text-cyber-orange">NOT AVAILABLE</div>
      </div>
      <div class="mt-3 text-xs text-gray-500">
        This build ships the UI only. The Vulkan FSR layer, DXGI attach and frame generation are Linux-only.
      </div>
      <div class="mt-3 flex flex-wrap gap-2">
        <button data-action="refresh-layer" class="px-3 py-1 border border-cyber-cyan/50 text-cyber-cyan text-xs hover:bg-cyber-cyan/10 hover:shadow-neon-cyan transition-all">REFRESH</button>
      </div>`);
  }

  const installBtn = layer.installed && layer.updateAvailable
    ? '<button data-action="update-layer" class="px-3 py-1 border border-cyber-magenta/50 text-cyber-magenta text-xs hover:bg-cyber-magenta/10 hover:shadow-neon-magenta transition-all">UPDATE FOR THIS USER</button>'
    : layer.installed && !layer.installedForGames
      ? '<button data-action="install-layer" class="px-3 py-1 border border-cyber-magenta/50 text-cyber-magenta text-xs hover:bg-cyber-magenta/10 hover:shadow-neon-magenta transition-all">INSTALL FOR THIS USER</button>'
      : "";
  const uninstallBtn = layer.managedInstall
    ? '<button data-action="uninstall-layer" class="px-3 py-1 border border-cyber-pink/50 text-cyber-pink text-xs hover:bg-cyber-pink/10 transition-all">UNINSTALL</button>'
    : "";

  return shell(`
      <div id="layer-live">${renderLayerLive(layer)}</div>
      <div class="mt-3 flex flex-wrap gap-2">
        <button data-action="refresh-layer" class="px-3 py-1 border border-cyber-cyan/50 text-cyber-cyan text-xs hover:bg-cyber-cyan/10 hover:shadow-neon-cyan transition-all">REFRESH</button>
        ${installBtn}
        ${uninstallBtn}
      </div>`);
}

/// Live part of the layer card: message, badge, paths and stats. It lives in
/// its own element so polling can refresh it without rebuilding the buttons.
function renderLayerLive(layer: LayerStatus): string {
  const badge = layer.active
    ? '<span class="text-cyber-green">ACTIVE</span>'
    : layer.updateAvailable
      ? '<span class="text-cyber-magenta">UPDATE</span>'
      : layer.installedForGames
        ? '<span class="text-cyber-orange">READY</span>'
        : layer.installed
          ? '<span class="text-cyber-orange">AVAILABLE</span>'
          : '<span class="text-cyber-pink">NOT FOUND</span>';

  const paths = layer.sourceDir
    ? `<div class="mt-2 text-[11px] text-gray-500 break-all">${escapeHtml(
        layer.sourceDir
      )}</div>`
    : "";

  return `
      <div class="flex items-center justify-between mb-2">
        <div class="text-xs text-gray-400">${escapeHtml(layer.message)}</div>
        <div class="text-xs font-bold shrink-0 ml-3">${badge}</div>
      </div>
      ${paths}
      ${renderLayerStats(layer)}`;
}

function renderLayerStats(layer: LayerStatus): string {
  const stats = layer.stats;
  // The stats file outlives the process that wrote it, so `enabled` alone does
  // not mean the attachment is live. Only show it while the layer reports an
  // active attachment; otherwise Settings would keep presenting a dead game's
  // frame count and PID as if they were current.
  if (!layer.active || !stats?.enabled) {
    // Distinguish an attached game that has not presented yet (loading screen,
    // paused) from no attachment at all.
    return state.runtime.state === "active"
      ? '<div class="mt-3 text-xs text-gray-500">Attached. Waiting for the game to present frames...</div>'
      : '<div class="mt-3 text-xs text-gray-500">No active attachment. Launch a Vulkan game, then attach it from the dashboard.</div>';
  }
  return `<div class="mt-3 grid grid-cols-2 gap-x-4 gap-y-1 text-xs text-gray-400">
         <div>Frames: <span class="text-cyber-cyan">${stats.presents}</span></div>
         <div>Output: <span class="text-cyber-cyan">${stats.width}x${stats.height}</span></div>
         <div>Render: <span class="text-cyber-cyan">${stats.renderWidth}x${stats.renderHeight}</span></div>
         <div>Mode: <span class="text-cyber-cyan">${stats.upscale ? `FSR x${stats.scale.toFixed(2)}` : "RCAS only"}</span></div>
         <div>Sharpness: <span class="text-cyber-cyan">${stats.sharpness.toFixed(2)}</span></div>
         <div>Format: <span class="text-cyber-cyan">${formatLabel(stats.format)}</span></div>
         <div>PID: <span class="text-cyber-cyan">${stats.pid}</span></div>
         <div>Updated: <span class="text-cyber-cyan">${new Date(stats.timestamp * 1000).toLocaleTimeString()}</span></div>
       </div>`;
}

function renderSettings(): string {
  return `
    <h1 class="text-xl font-bold text-gray-300 cyber-glow mb-1">[ SETTINGS ]</h1>
    <div class="h-px bg-gradient-to-r from-gray-500 via-cyber-cyan to-transparent mb-6"></div>

    <div class="space-y-3">
      <div class="bg-cyber-panel/60 border border-white/10 p-4">
        <div class="text-sm text-cyber-cyan mb-1">ABOUT ZYRAX</div>
        <div class="text-xs text-gray-400 leading-relaxed">
          Zyrax is an open-source spatial upscaler inspired by Lossless Scaling.
          On Linux it uses a Vulkan implicit layer that implements FSR 1.0.
          The Windows build is a UI preview: the DXGI hook, DLSS and frame
          generation are not implemented yet.
        </div>
      </div>
      <div class="bg-cyber-panel/60 border border-white/10 p-4">
        <div class="text-sm text-cyber-cyan mb-2">SYSTEM INFO</div>
        <div class="text-xs text-gray-400 space-y-1">
          <div>Platform: ${escapeHtml(navigator.platform || "unknown")}</div>
          <div>GPUs detected: ${state.gpus.length}</div>
          <div>Profiles: ${state.profiles.length}</div>
          <div>FSR layer: ${
            layerUnavailable()
              ? "not available (Linux-only)"
              : state.layer?.supported
                ? "available"
                : "checking..."
          }</div>
          <div>Hook state: ${state.runtime.state.toUpperCase()}</div>
        </div>
      </div>
      ${renderLayerCard()}
      <div class="bg-cyber-panel/60 border border-white/10 p-4">
        <div class="text-sm text-cyber-cyan mb-2">LINKS</div>
        <button data-action="open-repo" class="text-xs text-cyber-magenta underline hover:text-cyber-pink">github.com/1Nahuel1/Zyrax</button>
      </div>
    </div>
  `;
}

const VIEWS: Record<View, () => string> = {
  dashboard: renderDashboard,
  upscaling: renderUpscaling,
  framegen: renderFramegen,
  overlay: renderOverlay,
  profiles: renderProfiles,
  settings: renderSettings,
};

interface FocusSnapshot {
  action: string;
  id?: string;
  pid?: string;
  value: string | null;
  selectionStart: number | null;
  selectionEnd: number | null;
}

/// Remember the focused field across a full re-render. Toasts and runtime
/// events rebuild the DOM; without this, text typed into a profile name or the
/// hotkey field is silently lost.
function captureFocus(): FocusSnapshot | null {
  const active = document.activeElement;
  if (!(active instanceof HTMLElement)) return null;
  const action = active.dataset.action;
  if (!action) return null;
  const textField =
    active instanceof HTMLTextAreaElement ||
    (active instanceof HTMLInputElement &&
      !["range", "checkbox", "radio", "button", "submit"].includes(active.type));
  const selectionStart = textField ? active.selectionStart : null;
  const selectionEnd = textField ? active.selectionEnd : null;
  return {
    action,
    id: active.dataset.id,
    pid: active.dataset.pid,
    value: textField ? active.value : null,
    selectionStart,
    selectionEnd,
  };
}

function restoreFocus(app: HTMLDivElement, snapshot: FocusSnapshot | null): void {
  if (!snapshot) return;
  const next = Array.from(app.querySelectorAll<HTMLElement>("[data-action]")).find(
    (el) =>
      el.dataset.action === snapshot.action &&
      el.dataset.id === snapshot.id &&
      el.dataset.pid === snapshot.pid
  );
  if (!next) return;
  if (
    snapshot.value !== null &&
    (next instanceof HTMLInputElement || next instanceof HTMLTextAreaElement)
  ) {
    next.value = snapshot.value;
  }
  next.focus();
  if (
    snapshot.selectionStart !== null &&
    snapshot.selectionEnd !== null &&
    (next instanceof HTMLInputElement || next instanceof HTMLTextAreaElement)
  ) {
    try {
      next.setSelectionRange(snapshot.selectionStart, snapshot.selectionEnd);
    } catch {
      // Some input types reject selection ranges; focus is still preserved.
    }
  }
}

function render(): void {
  const app = document.querySelector<HTMLDivElement>("#app");
  if (!app) return;
  const focus = captureFocus();

  const navHtml = NAV.map(
    (n) => `
      <button data-nav="${n.id}" aria-current="${state.view === n.id ? "page" : "false"}" class="w-full text-left px-4 py-2 border text-sm transition-all ${
        state.view === n.id ? n.active : n.idle
      }">[ ${n.label} ]</button>`
  ).join("");

  app.innerHTML = `
  <div class="h-screen flex flex-col scanline">
    <header data-tauri-drag-region class="bg-cyber-panel/80 backdrop-blur border-b border-cyber-neon/30 px-6 py-3 flex items-center justify-between select-none">
      <div class="flex items-center gap-3 pointer-events-none">
        <div class="text-2xl font-bold tracking-widest cyber-glow text-cyber-neon">ZYRAX</div>
        <div class="text-xs text-cyber-magenta/70">v0.1.0</div>
      </div>
      <div class="flex gap-2 text-xs">
        <button data-win="min" aria-label="Minimize window" class="px-3 py-1 border border-cyber-neon/50 hover:bg-cyber-neon/10 hover:shadow-neon-cyan transition-all">_</button>
        <button data-win="max" aria-label="Maximize window" class="px-3 py-1 border border-cyber-magenta/50 hover:bg-cyber-magenta/10 hover:shadow-neon-magenta transition-all">□</button>
        <button data-win="close" aria-label="Close window" class="px-3 py-1 border border-cyber-pink/50 hover:bg-cyber-pink/20 transition-all">×</button>
      </div>
    </header>

    <main class="flex-1 flex overflow-hidden">
      <aside class="w-56 bg-cyber-panel/60 border-r border-cyber-cyan/30 flex flex-col shrink-0">
        <nav class="flex-1 p-4 space-y-2">${navHtml}</nav>
        <div class="p-4 border-t border-cyber-cyan/30 text-xs space-y-1">
          <div class="flex items-center gap-2 text-gray-400">${statusDot(state.runtime.state === "active")} HOOK: <span class="text-cyber-cyan">${state.runtime.state.toUpperCase()}</span></div>
          <div class="flex items-center gap-2 text-gray-400">${statusDot(state.gpus.length > 0)} GPU: <span class="text-cyber-cyan">${state.gpus.length > 0 ? "DETECTED" : "NONE"}</span></div>
          <div class="flex items-center gap-2 text-gray-400">${statusDot(state.layer?.installed ?? false)} LAYER: <span class="text-cyber-cyan">${state.layer?.active ? "ACTIVE" : state.layer?.installed ? "READY" : "NONE"}</span></div>
        </div>
      </aside>

      <section class="flex-1 p-6 overflow-auto">${VIEWS[state.view]()}</section>
    </main>

    ${
      state.toast
        ? `<div class="absolute bottom-4 right-4 max-w-sm bg-cyber-panel border border-cyber-green/50 text-cyber-green text-xs px-4 py-2 shadow-[0_0_20px_#00ff8855]">${escapeHtml(
            state.toast
          )}</div>`
        : ""
    }
  </div>
  `;

  bindActions();
  restoreFocus(app, focus);
}

function updateSliderLabel(el: HTMLElement): void {
  const value = Number((el as HTMLInputElement).value);
  if (el.dataset.action === "scale-factor") {
    const label = document.querySelector<HTMLElement>("#scale-factor-value");
    if (label) label.textContent = `x${value.toFixed(2)}`;
  } else if (el.dataset.action === "sharpness") {
    const label = document.querySelector<HTMLElement>("#sharpness-value");
    if (label) label.textContent = `${Math.round(value * 100)}%`;
  }
}

/// Run an action and surface backend failures instead of leaving an unhandled
/// promise rejection with a UI that looks like the action succeeded.
function runAction(el: HTMLElement): void {
  void handleAction(el).catch((error) => {
    console.error(error);
    toast(`Action failed: ${error}`);
  });
}

/// Bind events inside `root`. Called with the whole document after a full
/// render, or with just `#process-list` when the process filter changes.
function bindActions(root: ParentNode = document): void {
  root.querySelectorAll<HTMLElement>("[data-nav]").forEach((el) => {
    el.addEventListener("click", () => {
      state.view = el.dataset.nav as View;
      render();
      if (state.view === "settings") void pollLiveStats();
    });
  });

  root.querySelectorAll<HTMLElement>("[data-win]").forEach((el) => {
    el.addEventListener("click", async () => {
      const action = el.dataset.win;
      if (action === "min") await appWindow.minimize();
      else if (action === "max") await appWindow.toggleMaximize();
      else if (action === "close") await appWindow.close();
    });
  });

  root.querySelectorAll<HTMLElement>("[data-action]").forEach((el) => {
    const action = el.dataset.action;

    // Sliders update their label while dragging and persist once on release,
    // so the view is not rebuilt on every pixel of movement.
    if (action === "scale-factor" || action === "sharpness") {
      el.addEventListener("input", () => updateSliderLabel(el));
      el.addEventListener("change", () => runAction(el));
      return;
    }

    // Filtering only touches the process list, never the whole view.
    if (action === "process-filter") {
      el.addEventListener("input", () => {
        state.processFilter = (el as HTMLInputElement).value;
        const list = document.querySelector<HTMLElement>("#process-list");
        if (!list) return;
        list.innerHTML = renderProcessList();
        bindActions(list);
      });
      return;
    }

    // Enter commits the profile rename without requiring a click elsewhere.
    if (action === "rename-profile" && el instanceof HTMLInputElement) {
      el.addEventListener("keydown", (event) => {
        if (event.key === "Enter") {
          event.preventDefault();
          el.blur();
        }
      });
    }

    // Text inputs (e.g. the hotkey field) commit on change, not on click.
    if (
      el instanceof HTMLInputElement ||
      el instanceof HTMLTextAreaElement ||
      el instanceof HTMLSelectElement
    ) {
      el.addEventListener("change", () => runAction(el));
      return;
    }

    el.addEventListener("click", () => runAction(el));
  });
}

let syncTimer: number | null = null;

async function syncRuntimeProfile(): Promise<void> {
  const p = activeProfile();
  if (!p || state.runtime.state !== "active" || state.runtime.pid == null) return;
  try {
    state.runtime = await api.attachToGame({
      pid: state.runtime.pid,
      gameName: state.runtime.gameName ?? "Running game",
      upscaler: p.upscaler,
      scaleFactor: p.scaleFactor,
      sharpness: p.sharpness,
      frameGeneration: false,
      overlayEnabled: p.overlayEnabled,
      overlayShowFps: p.overlayShowFps,
      overlayShowScale: p.overlayShowScale,
      overlayPosition: p.overlayPosition,
    });
    if (state.runtime.state === "failed") toast(state.runtime.message);
    render();
  } catch (e) {
    toast(`Layer update failed: ${e}`);
  }
}

function scheduleRuntimeSync(): void {
  if (state.runtime.state !== "active" || state.runtime.pid == null) return;
  if (syncTimer != null) window.clearTimeout(syncTimer);
  syncTimer = window.setTimeout(() => {
    syncTimer = null;
    void syncRuntimeProfile();
  }, 350);
}

/// Detach automatically when the attached game process disappears, so the
/// dashboard never shows a stale "active" hook.
async function checkGameAlive(): Promise<void> {
  if (state.runtime.state !== "active" || state.runtime.pid == null) return;
  const pid = state.runtime.pid;
  try {
    const process = await api.getProcessStats(pid);
    if (process) return;
    // The state may have changed while the request was in flight.
    if (state.runtime.pid !== pid || state.runtime.state !== "active") return;
    state.runtime = await api.detachFromGame();
    toast(
      state.runtime.state === "idle"
        ? "Game exited. Detached automatically."
        : state.runtime.message
    );
    render();
  } catch {
    // Transient backend error; retry on the next tick.
  }
}

async function persistActive(mutate: (p: Profile) => void) {
  const p = activeProfile();
  if (!p) return;
  const before: Profile = { ...p };
  mutate(p);
  try {
    const data = await api.saveProfile(p);
    state.profiles = data.profiles;
    state.activeProfileId = data.activeProfileId;
    render();
    scheduleRuntimeSync();
  } catch (error) {
    // Do not leave the UI showing a value the backend rejected.
    Object.assign(p, before);
    render();
    throw error;
  }
}

/// Apply an overlay toggle from the UI: update the live layer through the
/// dedicated command (no swapchain recreate) and persist the active profile.
async function applyOverlayToggle(enabled: boolean): Promise<void> {
  state.runtime = await api.setOverlayEnabled(enabled);
  // The backend reverts the live flag when the layer control write fails. Do
  // not persist a value the layer never applied.
  if (state.runtime.overlayEnabled !== enabled) {
    toast(state.runtime.message);
    render();
    return;
  }
  const p = activeProfile();
  if (p) {
    p.overlayEnabled = enabled;
    // The live toggle already happened; a profile persistence failure must not
    // be reported as an overlay failure.
    try {
      const data = await api.saveProfile(p);
      state.profiles = data.profiles;
      state.activeProfileId = data.activeProfileId;
    } catch (error) {
      console.warn("persist overlay toggle:", error);
      toast("Overlay changed, but saving the profile failed");
    }
  }
  render();
}

/// Persist an overlay toggle that came from the global hotkey. The backend
/// already updated the runtime state and emitted `runtime-status`; without
/// this the next scale/sharpness change would re-apply the stale profile value
/// and revert the toggle.
async function syncOverlayProfile(enabled: boolean): Promise<void> {
  const p = activeProfile();
  // Only trust the runtime overlay flag while a game is actually attached;
  // the "hotkey with no game" event carries an idle/default status.
  if (!p || !shouldSyncOverlayProfile(state.runtime.state, p.overlayEnabled, enabled)) return;
  p.overlayEnabled = enabled;
  try {
    const data = await api.saveProfile(p);
    state.profiles = data.profiles;
    state.activeProfileId = data.activeProfileId;
    render();
  } catch (e) {
    p.overlayEnabled = !enabled;
    console.warn("sync overlay profile:", e);
    toast("Overlay changed, but saving the profile failed");
  }
}

let framesTimer: number | null = null;

/// After attaching, verify that the layer is really presenting frames for this
/// PID. Attaching a process that never loaded the layer looks successful but
/// produces no upscaling, so warn the user instead of staying silent.
function scheduleFramesCheck(pid: number): void {
  if (framesTimer != null) window.clearTimeout(framesTimer);
  framesTimer = window.setTimeout(() => {
    framesTimer = null;
    void checkFrames(pid);
  }, 5000);
}

async function checkFrames(pid: number): Promise<void> {
  if (state.runtime.state !== "active" || state.runtime.pid !== pid) return;
  try {
    const layer = await api.getLayerStatus();
    state.layer = layer;
    if (state.runtime.state !== "active" || state.runtime.pid !== pid) return;
    const stats = layer.stats;
    const fresh =
      stats != null &&
      stats.pid === pid &&
      stats.presents > 0 &&
      Math.abs(Date.now() / 1000 - stats.timestamp) < 15;
    if (!fresh) {
      toast(
        "No frames detected yet. The game must use Vulkan; if it was already running, restart it after installing the layer."
      );
    }
    render();
  } catch {
    // A transient stats read failure is not worth interrupting the user.
  }
}

let liveStatsInFlight = false;

/// Refresh the layer stats card while a game is attached and the settings view
/// is visible. Only `#layer-live` is replaced, so the buttons keep their
/// listeners and no input loses focus.
async function pollLiveStats(): Promise<void> {
  if (!shouldPollLiveStats(state.runtime.state, state.view)) return;
  const pid = state.runtime.pid;
  if (pid == null || liveStatsInFlight) return;
  liveStatsInFlight = true;
  try {
    const layer = await api.getLayerStatus();
    if (state.runtime.state !== "active" || state.runtime.pid !== pid) return;
    state.layer = layer;
    const live = document.querySelector<HTMLElement>("#layer-live");
    if (live) live.innerHTML = renderLayerLive(layer);
  } catch {
    // Transient read failure; retry on the next tick.
  } finally {
    liveStatsInFlight = false;
  }
}

/// Attach the active profile to any PID, binding the executable to the profile.
async function attachToTarget(
  pid: number,
  name: string,
  exe: string | null
): Promise<boolean> {
  if (layerUnavailable()) {
    toast("Attach is not available in this build (Linux-only layer)");
    return false;
  }
  const p = activeProfile();
  if (!p) {
    toast("Create a profile first");
    return false;
  }
  try {
    state.runtime = await api.attachToGame({
      pid,
      gameName: name,
      upscaler: p.upscaler,
      scaleFactor: p.scaleFactor,
      sharpness: p.sharpness,
      frameGeneration: false,
      overlayEnabled: p.overlayEnabled,
      overlayShowFps: p.overlayShowFps,
      overlayShowScale: p.overlayShowScale,
      overlayPosition: p.overlayPosition,
    });
    if (state.runtime.state === "failed") {
      toast(state.runtime.message);
      return false;
    }
    state.selectedPid = pid;
    const boundExe = normalizeExe(exe);
    if (p.gameExe !== (boundExe || null)) {
      p.gameExe = boundExe || null;
      // The game is already attached at this point. A failure to persist the
      // binding must not be reported as an attach failure.
      try {
        const data = await api.saveProfile(p);
        state.profiles = data.profiles;
        state.activeProfileId = data.activeProfileId;
      } catch (error) {
        console.warn("bind game to profile:", error);
      }
    }
    toast(`Applied to ${name}`);
    scheduleFramesCheck(pid);
    return true;
  } catch (e) {
    toast(`Attach failed: ${e}`);
    return false;
  }
}

let autoAttachBaselineDone = false;
let autoAttachKnownPids = new Set<number>();
let autoAttachInFlight = false;

function runtimeBusy(): boolean {
  return state.runtime.state === "active" || state.runtime.state === "attaching";
}

/// Attach a bound profile when its game appears. Each pass records the current
/// game PIDs and only considers new ones, so a game that was already running
/// when the watcher was armed (or one the user detached on purpose) is never
/// stolen back. The first pass after enabling is baseline-only.
async function checkAutoAttachOnLaunch(): Promise<void> {
  if (!state.autoAttachOnLaunch || autoAttachInFlight) return;
  if (runtimeBusy()) return;
  if (state.scanning || layerUnavailable()) return;
  if (state.layer?.installedForGames !== true) return;

  autoAttachInFlight = true;
  try {
    const games = await api.scanGames();
    state.games = games;
    if (!games.some((game) => game.pid === state.selectedPid)) {
      state.selectedPid = null;
    }
    const pids = new Set(games.map((game) => game.pid));
    if (!autoAttachBaselineDone) {
      autoAttachKnownPids = pids;
      autoAttachBaselineDone = true;
      return;
    }
    const newGames = games.filter((game) => !autoAttachKnownPids.has(game.pid));
    autoAttachKnownPids = pids;
    const match = findProfileMatch(state.profiles, state.activeProfileId, newGames);
    if (
      !shouldAutoAttachOnLaunch(
        state.autoAttachOnLaunch,
        state.runtime.state,
        match !== null
      ) ||
      !match
    ) {
      return;
    }

    // The bound profile becomes active so the attached game uses its settings
    // (and the UI edits what is actually attached).
    if (state.activeProfileId !== match.profile.id) {
      const data = await api.setActiveProfile(match.profile.id);
      state.profiles = data.profiles;
      state.activeProfileId = data.activeProfileId;
    }
    // A manual attach/detach may have won the race while we were waiting.
    if (runtimeBusy()) return;
    const profile = activeProfile();
    if (!profile || profile.id !== match.profile.id) return;
    try {
      await api.setGlobalHotkey(profile.hotkeyToggle);
    } catch (e) {
      console.warn("auto-attach hotkey:", e);
    }
    await attachToTarget(match.game.pid, match.game.name, match.game.exe);
  } catch (e) {
    // Scanning every few seconds must not spam toasts on transient failures.
    console.warn("auto-attach on launch:", e);
  } finally {
    autoAttachInFlight = false;
  }
}

async function handleAction(el: HTMLElement): Promise<void> {
  const action = el.dataset.action;
  if (action !== "delete-profile") state.pendingDeleteId = null;

  switch (action) {
    case "toggle-auto-attach": {
      state.autoAttachOnScan = !state.autoAttachOnScan;
      saveAutoAttachPreference(state.autoAttachOnScan);
      toast(`Auto-attach on scan ${state.autoAttachOnScan ? "enabled" : "disabled"}`);
      break;
    }
    case "toggle-auto-attach-launch": {
      state.autoAttachOnLaunch = !state.autoAttachOnLaunch;
      saveAutoAttachLaunchPreference(state.autoAttachOnLaunch);
      // Re-baseline when re-enabled: games already running must not be
      // attached just because the preference was turned on.
      if (state.autoAttachOnLaunch) autoAttachBaselineDone = false;
      toast(
        `Auto-attach on launch ${state.autoAttachOnLaunch ? "enabled" : "disabled"}`
      );
      break;
    }
    case "scan": {
      state.scanning = true;
      render();
      try {
        state.games = await api.scanGames();
        if (!state.games.some((g) => g.pid === state.selectedPid)) {
          state.selectedPid = null;
        }
        const preferred = findProfileMatch(
          state.profiles,
          state.activeProfileId,
          state.games
        );
        if (preferred) {
          if (state.activeProfileId !== preferred.profile.id) {
            try {
              const data = await api.setActiveProfile(preferred.profile.id);
              state.profiles = data.profiles;
              state.activeProfileId = data.activeProfileId;
              await api.setGlobalHotkey(preferred.profile.hotkeyToggle);
            } catch (e) {
              console.warn("auto-select profile:", e);
            }
            // If a game is already attached, switching the active profile must
            // re-apply it: otherwise the UI shows one profile while the game
            // keeps the previous one until the next setting change. Hotkey
            // errors must not block this.
            if (state.activeProfileId === preferred.profile.id) scheduleRuntimeSync();
          }
          state.selectedPid = preferred.game.pid;
          if (shouldAutoAttachOnScan(state.autoAttachOnScan, state.runtime.state)) {
            await attachToTarget(
              preferred.game.pid,
              preferred.game.name,
              preferred.game.exe
            );
          } else {
            toast(
              `Found ${state.games.length} game process(es); selected "${preferred.profile.name}" for ${preferred.game.name}`
            );
          }
        } else {
          toast(
            state.games.length > 0
              ? `Found ${state.games.length} game process(es)`
              : "No games detected"
          );
        }
      } catch (e) {
        toast(`Scan failed: ${e}`);
      } finally {
        state.scanning = false;
        render();
      }
      break;
    }
    case "select-game": {
      state.selectedPid = Number(el.dataset.pid);
      render();
      break;
    }
    case "list-processes": {
      state.processesLoading = true;
      render();
      try {
        state.processes = await api.listProcesses();
        state.processes.sort(
          (a, b) => b.cpuUsage - a.cpuUsage || b.memoryMb - a.memoryMb
        );
        toast(`${state.processes.length} process(es) found`);
      } catch (e) {
        toast(`Process list failed: ${e}`);
      } finally {
        state.processesLoading = false;
        render();
      }
      break;
    }
    case "attach-process": {
      if (layerUnavailable()) {
        toast("Attach is not available in this build (Linux-only layer)");
        break;
      }
      const pid = Number(el.dataset.pid);
      const process = state.processes.find((p) => p.pid === pid);
      if (!process) {
        toast("That process is no longer running");
        break;
      }
      await attachToTarget(process.pid, process.name, process.exe);
      break;
    }
    case "detach": {
      state.runtime = await api.detachFromGame();
      // A failed control-file write keeps the attached state and explains why;
      // do not claim success in that case.
      toast(state.runtime.state === "idle" ? "Detached from game" : state.runtime.message);
      break;
    }
    case "apply": {
      if (layerUnavailable()) {
        toast("Attach is not available in this build (Linux-only layer)");
        break;
      }
      const game = state.games.find((g) => g.pid === state.selectedPid);
      if (!game) {
        toast("Select a running game first");
        break;
      }
      await attachToTarget(game.pid, game.name, game.exe);
      break;
    }
    case "set-upscaler": {
      const value = el.dataset.value;
      if (!value) break;
      if (value !== "fsr") {
        toast("Only FSR is implemented by the Linux Vulkan layer.");
        break;
      }
      await persistActive((p) => (p.upscaler = value));
      toast("Upscaler set to FSR");
      break;
    }
    case "scale-factor": {
      const value = Number((el as HTMLInputElement).value);
      await persistActive((p) => (p.scaleFactor = value));
      break;
    }
    case "sharpness": {
      const value = Number((el as HTMLInputElement).value);
      await persistActive((p) => (p.sharpness = value));
      break;
    }
    case "toggle-framegen": {
      await persistActive((p) => (p.frameGeneration = !p.frameGeneration));
      break;
    }
    case "set-multiplier": {
      const value = Number(el.dataset.value);
      await persistActive((p) => (p.frameGenMultiplier = value));
      break;
    }
    case "toggle-overlay": {
      const p = activeProfile();
      if (!p) break;
      // Toggle the value the user can see: the live runtime flag while
      // attached, the profile value otherwise.
      const current = liveOverlayEnabled(
        state.runtime.state,
        state.runtime.overlayEnabled,
        p.overlayEnabled
      );
      try {
        await applyOverlayToggle(!current);
      } catch (e) {
        toast(`Overlay update failed: ${e}`);
      }
      break;
    }
    case "hotkey": {
      const value = (el as HTMLInputElement).value.trim();
      if (!value) {
        toast("Hotkey cannot be empty");
        render();
        return;
      }
      const previous = activeProfile()?.hotkeyToggle ?? "F11";
      try {
        await api.setGlobalHotkey(value);
        await persistActive((p) => (p.hotkeyToggle = value));
        toast(`Hotkey set to ${value}`);
      } catch (e) {
        // The accelerator may have registered before the profile save failed;
        // restore the stored one so the shortcut matches the profile again.
        try {
          await api.setGlobalHotkey(previous);
        } catch (restoreError) {
          console.warn("restore hotkey:", restoreError);
        }
        toast(`Hotkey failed: ${e}`);
        render();
      }
      break;
    }
    case "toggle-overlay-fps": {
      await persistActive((p) => (p.overlayShowFps = !p.overlayShowFps));
      break;
    }
    case "toggle-overlay-scale": {
      await persistActive((p) => (p.overlayShowScale = !p.overlayShowScale));
      break;
    }
    case "set-overlay-position": {
      const value = el.dataset.value;
      if (!value) break;
      await persistActive((p) => (p.overlayPosition = value));
      break;
    }
    case "new-profile": {
      const profile: Profile = {
        id: uid(),
        name: `Profile ${state.profiles.length + 1}`,
        gameExe: null,
        upscaler: "fsr",
        scaleFactor: 1.5,
        sharpness: 0.5,
        frameGeneration: false,
        frameGenMultiplier: 2,
        overlayEnabled: true,
        overlayShowFps: true,
        overlayShowScale: true,
        overlayPosition: "bottom-left",
        hotkeyToggle: "F11",
      };
      let data = await api.saveProfile(profile);
      // Publish the saved profile before trying to activate it. If activation
      // fails, the profile exists on disk and must stay visible instead of
      // disappearing from the list until the next reload.
      state.profiles = data.profiles;
      state.activeProfileId = data.activeProfileId;
      let activationError: string | null = null;
      // A new profile becomes the active one immediately, so the controls on
      // the other views edit what the user just created.
      if (data.activeProfileId !== profile.id) {
        try {
          data = await api.setActiveProfile(profile.id);
          state.profiles = data.profiles;
          state.activeProfileId = data.activeProfileId;
        } catch (e) {
          activationError = String(e);
        }
      }
      // Register the hotkey of the profile that actually ended up active; if
      // activation failed that is still the previous profile.
      const current = activeProfile();
      if (current) {
        try {
          await api.setGlobalHotkey(current.hotkeyToggle);
        } catch (e) {
          console.warn("hotkey for new profile:", e);
        }
      }
      scheduleRuntimeSync();
      toast(
        activationError
          ? `Profile created, but activation failed: ${activationError}`
          : "Profile created and activated"
      );
      break;
    }
    case "rename-profile": {
      const id = el.dataset.id;
      if (!id) break;
      const profile = state.profiles.find((p) => p.id === id);
      if (!profile) break;
      const previous = profile.name;
      const name = cleanProfileName((el as HTMLInputElement).value);
      if (!name) {
        toast("Profile name cannot be empty");
        render();
        break;
      }
      if (name === previous) {
        render();
        break;
      }
      profile.name = name;
      try {
        const data = await api.saveProfile(profile);
        state.profiles = data.profiles;
        state.activeProfileId = data.activeProfileId;
        toast(`Profile renamed to "${name}"`);
      } catch (e) {
        profile.name = previous;
        render();
        toast(`Rename failed: ${e}`);
      }
      break;
    }
    case "activate-profile": {
      const id = el.dataset.id;
      if (!id) break;
      const data = await api.setActiveProfile(id);
      state.profiles = data.profiles;
      state.activeProfileId = data.activeProfileId;
      const profile = activeProfile();
      if (profile) {
        try {
          await api.setGlobalHotkey(profile.hotkeyToggle);
        } catch (e) {
          toast(`Hotkey failed: ${e}`);
        }
      }
      scheduleRuntimeSync();
      toast("Profile activated");
      break;
    }
    case "clear-game-binding": {
      const id = el.dataset.id;
      if (!id) break;
      const profile = state.profiles.find((p) => p.id === id);
      if (!profile) break;
      const previous = profile.gameExe;
      profile.gameExe = null;
      try {
        const data = await api.saveProfile(profile);
        state.profiles = data.profiles;
        state.activeProfileId = data.activeProfileId;
        toast("Game binding cleared");
      } catch (e) {
        // Keep the UI and the backend in agreement: the binding is still saved.
        profile.gameExe = previous;
        toast(`Could not clear binding: ${e}`);
      }
      break;
    }
    case "delete-profile": {
      const id = el.dataset.id;
      if (!id) break;
      const profile = state.profiles.find((p) => p.id === id);
      if (!profile) break;
      // Two-step confirmation: the first click arms the button, the second
      // deletes. This avoids window.confirm, which some webviews ignore.
      if (state.pendingDeleteId !== id) {
        state.pendingDeleteId = id;
        toast(`Press DEL again to delete "${profile.name}"`);
        break;
      }
      const wasActive = id === state.activeProfileId;
      state.pendingDeleteId = null;
      const data = await api.deleteProfile(id);
      state.profiles = data.profiles;
      state.activeProfileId = data.activeProfileId;
      if (wasActive) {
        const next = activeProfile();
        try {
          await api.setGlobalHotkey(next?.hotkeyToggle || "F11");
        } catch (e) {
          console.warn("hotkey after delete:", e);
        }
        // The attached game must not keep the deleted profile's settings.
        scheduleRuntimeSync();
      }
      render();
      toast("Profile deleted");
      break;
    }
    case "refresh-layer": {
      state.layer = await api.getLayerStatus();
      toast(
        !state.layer.supported
          ? "FSR layer not available on this platform"
          : state.layer.installed
            ? "Layer status refreshed"
            : "Layer not found"
      );
      break;
    }
    case "install-layer":
    case "update-layer": {
      try {
        state.layer = await api.installLayer();
        toast("Layer installed for this user");
        render();
      } catch (e) {
        toast(`Install failed: ${e}`);
      }
      break;
    }
    case "uninstall-layer": {
      try {
        state.layer = await api.uninstallLayer();
        toast("Layer removed from the user install directory");
        render();
      } catch (e) {
        toast(`Uninstall failed: ${e}`);
      }
      break;
    }
    case "open-repo": {
      try {
        await openUrl("https://github.com/1Nahuel1/Zyrax");
      } catch {
        toast("Could not open browser");
      }
      break;
    }
  }
}

async function init(): Promise<void> {
  render();
  const failures: string[] = [];

  // Load each subsystem independently: a failing GPU probe (for example on a
  // machine without lspci) must not leave the whole app without profiles,
  // runtime updates or the game-alive watcher.
  const [profiles, gpus, runtime, layer] = await Promise.allSettled([
    api.getProfiles(),
    api.detectGpu(),
    api.getRuntimeStatus(),
    api.getLayerStatus(),
  ]);

  if (profiles.status === "fulfilled") {
    state.profiles = profiles.value.profiles;
    state.activeProfileId =
      profiles.value.activeProfileId ?? profiles.value.profiles[0]?.id ?? null;
  } else {
    failures.push(`profiles: ${profiles.reason}`);
  }
  if (gpus.status === "fulfilled") {
    state.gpus = gpus.value;
  } else {
    failures.push(`GPU: ${gpus.reason}`);
  }
  if (runtime.status === "fulfilled") {
    state.runtime = runtime.value;
  } else {
    failures.push(`runtime: ${runtime.reason}`);
  }
  if (layer.status === "fulfilled") {
    state.layer = layer.value;
  } else {
    failures.push(`layer: ${layer.reason}`);
  }

  try {
    await listen<RuntimeStatus>("runtime-status", (event) => {
      state.runtime = event.payload;
      void syncOverlayProfile(event.payload.overlayEnabled);
      render();
    });
  } catch (error) {
    failures.push(`events: ${error}`);
  }

  const profile = activeProfile();
  if (profile) {
    try {
      await api.setGlobalHotkey(profile.hotkeyToggle);
    } catch (e) {
      console.warn("global hotkey:", e);
    }
  }

  window.setInterval(() => {
    void checkGameAlive();
    void pollLiveStats();
  }, 2000);
  window.setInterval(() => {
    void checkAutoAttachOnLaunch();
  }, 5000);
  // Arm the launch watcher after recording what is already running.
  void checkAutoAttachOnLaunch();
  render();
  if (failures.length > 0) {
    toast(`Init warnings: ${failures.join("; ")}`);
  }
}

init();
