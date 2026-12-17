# Zyrax

> Cyberpunk **upscaling** overlay for Linux, inspired by Lossless Scaling.

![status](https://img.shields.io/badge/status-alpha-orange)
![license](https://img.shields.io/badge/license-MIT-00fff9)
![platform](https://img.shields.io/badge/platform-Linux-ff00ff)

Zyrax is an open-source desktop app built with Rust and Tauri, designed as an
upscaling overlay for Linux (inspired by Lossless Scaling). It detects running
games, configures spatial upscaling (AMD **FSR**), and shows a neon **in-game
overlay** — all wrapped in a cyberpunk UI built with Tauri + Rust and a
Vite/TypeScript frontend.

**Not implemented (and not simulated in the UI):** DLSS, the Windows DXGI hook,
and real frame generation. The Vulkan layer targets Linux only. These features
appear in the UI as disabled/unavailable, and the backend never attaches with
frame generation enabled.

---

## Features

- **Game detection** — scans running processes and identifies native and
  Proton/Wine titles by executable path heuristics. A game with a bound profile
  is attached automatically when it starts, and a matching profile can be
  attached automatically on scan (both toggles live next to **SCAN GAMES**).
- **GPU detection** — enumerates GPUs, driver and supported graphics APIs
  (Vulkan, OpenGL on Linux).
- **Upscaling** — FSR is the only backend implemented today; set the scale
  factor and sharpness. Detach the game to play at native resolution.
- **Frame generation** — **not implemented**. The preference can be stored in a
  profile but is never applied; attaching always falls back to FSR only.
- **In-game overlay** — optional 5x7 HUD drawn by the FSR shader with live FPS
  and active scale. Pick which elements to show and place it in any corner.
- **Global hotkey** — configurable system-wide shortcut (default `F11`) to
  toggle the overlay while a game is attached.
- **Profile manager** — create, rename, activate and delete per-game
  configuration profiles (persisted to disk).
- **Layer management** — install, update and uninstall the bundled Vulkan layer
  from Settings, with out-of-date detection. While a game is attached, the
  Settings card refreshes its frame stats every 2 seconds.
- **Shell** — Linux desktop app via Tauri 2 (Vulkan layer is Linux-only).

## Tech stack

| Layer     | Technology                                   |
| --------- | -------------------------------------------- |
| Shell     | [Tauri 2](https://tauri.app/) (Rust)         |
| Backend   | Rust (`sysinfo`, `serde`)                    |
| Frontend  | [Vite](https://vitejs.dev/) + TypeScript     |
| Styling   | [Tailwind CSS 4](https://tailwindcss.com/)   |

## Project status

This is an **alpha**. The application shell, game/GPU detection, profile
management, persistence and the full cyberpunk UI are implemented and working.

On Linux there is a working **Vulkan implicit layer** (see below) that performs
a real, resolution-changing **FSR 1.0** upscale: the game is told to render at
`1 / scale` of the surface, then the layer runs **EASU** (edge-adaptive spatial
upscaling) followed by **RCAS** (robust contrast adaptive sharpening) up to the
full output size. The app detects the layer, attaches to a running Vulkan
process through a small control file, pushes scale/sharpness changes live, and
reads frame stats from it in **Settings**.

The Windows DXGI hook, DLSS and real frame generation are **not implemented**
yet. The layer only targets Vulkan on Linux. These are integration-level
features, not something a present-only layer can provide: DXGI needs a Windows
injection path, DLSS needs the NVIDIA NGX SDK and per-game motion vectors, and
real frame generation needs app-level depth/motion data and swapchain pacing.

## Windows build (UI preview)

The Windows NSIS installer builds and runs, but it is a **UI preview only**.
The Vulkan FSR layer is Linux-only and there is no DXGI hook, so on Windows the
app can detect GPUs and manage profiles, but it cannot attach to a game, upscale
or draw the in-game overlay. Frame generation and DLSS are not implemented
either. The UI marks these features as unavailable instead of simulating them.

## Vulkan layer (Linux, alpha)

Requirements to build from source: `g++`, `glslangValidator`, `spirv-val`,
`xxd` and Vulkan headers.

`bun run tauri dev` and `bun run tauri build` build the layer automatically on
Linux (`scripts/build-layer.mjs`) and bundle `libzyrax_fsr.so`, its manifest and
the shader sources with the app. Use **INSTALL FOR THIS USER** in Settings to
copy it into the user's Vulkan implicit-layer directory; no manual scripts are
needed. When a new build is bundled, Settings shows **UPDATE FOR THIS USER**, and
**UNINSTALL** removes the copy managed by the app.

If a multilib C++ toolchain is available (`g++-multilib` on Debian/Ubuntu), the
build also produces a 32-bit layer (`libzyrax_fsr32.so` + its manifest) and the
installer copies both, so 32-bit games get the same upscaling. Set
`ZYRAX_BUILD_32=0` to skip it. The release bundles include both architectures.

To build or install only the layer:

```bash
cd vk-layer
./build.sh          # shaders + libzyrax_fsr.so (+ libzyrax_fsr32.so if multilib)
./install.sh        # copies both to ~/.local/share/vulkan/implicit_layer.d
bun run layer:smoke # end-to-end vkcube attach + ABI checks
```

`layer:smoke` loads the layer through an isolated manifest, attaches to
`vkcube`, and validates the stats JSON. It then applies a live scale/sharpness
change, detaches back to passthrough, re-attaches, and finally runs a
short-lived `vkcube` that exits on its own to confirm clean teardown, checking
the stats at each step. It also loads each built library directly and checks
loader-interface negotiation. When the 32-bit layer and toolchain are present,
it builds a tiny 32-bit X11 presenter, attaches to it and verifies the upscale
and clean shutdown. If a display, ImageMagick (`import`) and `python3-pil` are
available, it also captures the HUD and checks that each `overlay_pos` value
lands in the corner the UI labels it with. It uses X11/XCB when available to
avoid Wayland focus throttling; set `ZYRAX_SMOKE_WSI=wayland` to exercise the
Wayland path. It skips cleanly when `vkcube`, `python3` or a display is not
available.

The layer is installed **for the current user** as an implicit layer, but it stays in
passthrough until Zyrax attaches to a process. Start the game first, then press
**Attach** in the dashboard. Changes to scale/sharpness and detach apply live.
The layer must already be installed when the game starts; restart the game if
you installed it afterwards.

Manual use without the app (the layer reads this same state):

```bash
ZYRAX_FSR_ENABLE=1 ZYRAX_FSR_DEBUG=1 vkcube
ZYRAX_FSR_OVERLAY=1 ZYRAX_FSR_ENABLE=1 vkcube   # with FPS/scale HUD
```

| Variable | Meaning |
| --- | --- |
| `ZYRAX_FSR_ENABLE=1` | Activate FSR for this process without the app. |
| `ZYRAX_FSR_DISABLE=1` | Force-disable the layer in this process. |
| `ZYRAX_FSR_SCALE` | FSR scale factor `1.0`–`4.0` (default `1.5`). `1.0` = sharpening only. |
| `ZYRAX_FSR_SHARPNESS` | RCAS sharpening strength, `0.0`–`1.0` (default `0.5`). |
| `ZYRAX_FSR_OVERLAY=1` | Draw the in-game FPS/scale HUD. |
| `ZYRAX_FSR_CONTROL` | Control file path (default `$XDG_RUNTIME_DIR/zyrax_fsr_control`, fallback `/tmp/zyrax-<uid>/zyrax_fsr_control`). |
| `ZYRAX_FSR_STATS` | JSON stats path (default `$XDG_RUNTIME_DIR/zyrax_fsr_stats.json`, fallback `/tmp/zyrax-<uid>/zyrax_fsr_stats.json`). |
| `ZYRAX_FSR_DEBUG=1` | Print layer diagnostics to stderr. |

The app writes the control file atomically (`version`, `enabled`, `pid`,
`scale`, `sharpness`, `overlay`, `frame_gen`); the layer re-reads it every
250 ms.

How it works:

1. The layer reports a reduced surface size through
   `vkGetPhysicalDeviceSurfaceCapabilitiesKHR`, so the application renders at
   `output / scale`.
2. `vkCreateSwapchainKHR` is intercepted to add transfer usage and to create
   the real swapchain at the full output size.
3. At present time the layer copies the low-res region into a scratch image,
   runs **EASU** into an intermediate full-size image and **RCAS** into the
   swapchain image. `sc.upscale` / `sc.renderExtent` keep both sizes separate.
4. On Wayland, `currentExtent` is `UINT32_MAX`; the layer learns the window size
   from the first swapchain and requests a single
   `VK_ERROR_OUT_OF_DATE_KHR` recreate so the app switches to the reduced
   extent.
5. Attach/detach and pipeline changes (scale, sharpness, PID) trigger one
   recreate. Overlay toggles and FPS updates use push constants only. On
   detach the layer reports the learned full output size again so the window
   does not stay shrunk.
6. If the swapchain cannot be sampled as a transfer source, lacks the required
   format features, or resource creation fails, the layer disables FSR for that
   surface, presents in passthrough and requests one recreate at the native
   size.

Limitations: no frame generation; only Vulkan swapchains presented on the
hooked queue; swapchain alpha is not preserved (output is opaque); on Wayland,
resizing the window after startup may keep the original internal output
resolution until the app recreates with a new size.
Validated with `vkcube` on RADV under Wayland and X11, with the broken
`VK_LAYER_LSFGVK_frame_generation` implicit layer and other overlays disabled,
including live attach, scale/sharpness changes, HUD toggle and detach.
The 32-bit library is validated both at the loader-ABI level and end-to-end by
`layer:smoke`, which builds a tiny 32-bit X11 presenter, attaches to it and
checks that the upscale engages (`939x1016 <- 626x677`) and that it shuts down
cleanly. It was also validated with a real commercial 32-bit game: Half-Life
(native 32-bit `hl_linux`, OpenGL forced through 32-bit Mesa Zink on RADV),
with attach (`1280x720 <- 853x480`, scale 1.5), live change to scale 2.0
(`1280x720 <- 640x360`) and detach to passthrough.
Flatpak Steam note: its sandbox hides the host implicit-layer directory and
uses a separate PID namespace, so the layer must be made visible inside the
Flatpak home (`VK_IMPLICIT_LAYER_PATH`) and the control file must carry the
sandbox PID (the outermost PID in `/proc/<pid>/status` `NSpid` still matches the
host PID the app sees). Native (non-Flatpak) Steam does not have these issues.
DXVK games should work but have not been exhaustively tested.

## Getting started

```bash
# install dependencies
bun install

# lint the frontend (Biome)
bun run lint

# run in development (opens the desktop window)
bun run tauri dev

# production build
bun run tauri build

# check the produced .deb ships both layer architectures
bun run verify:deb
```

> Requires Rust, Bun and the [Tauri system dependencies](https://tauri.app/start/prerequisites/).

## Architecture

```
src/                     # Vite/TypeScript frontend
  api.ts                 # typed wrappers around Tauri commands
  main.ts                # app shell, routing and views
  style.css              # Tailwind + cyberpunk theme
src-tauri/src/
  main.rs                # binary entry
  lib.rs                 # Tauri builder, command registration
  processes.rs           # process enumeration (sysinfo)
  games.rs               # game detection heuristics
  gpu.rs                 # GPU / API detection (Linux + Windows)
  profiles.rs            # profile persistence (JSON in app config dir)
  runtime.rs             # hook lifecycle & runtime status
  layer.rs               # Vulkan layer discovery, install & live stats
vk-layer/                # Linux Vulkan implicit layer (C++)
  src/layer.cpp          # loader interface, swapchain/present hooks, FSR EASU + RCAS passes
  shaders/               # full-screen triangle + FSR EASU/RCAS shaders
  build.sh               # shader compile + shared library build
  install.sh             # per-user install into ~/.local/share/vulkan
scripts/build-layer.mjs  # builds the layer before Tauri dev/build
src-tauri/tauri.linux.conf.json  # bundles the layer as a Linux resource
```

### How upscaling is applied (design)

1. **Detect** the target game process and its graphics API.
2. **Attach** the Vulkan implicit layer to the game's swapchain / present path
   (Linux only; there is no Windows DXGI hook).
3. **Upscale** the backbuffer with FSR (DLSS is not supported).
4. No frame generation: interpolated frames are never synthesized.
5. **Overlay** a render pass on top with stats and toggles.

## Roadmap

- [x] Cyberpunk UI shell and navigation
- [x] Game detection (native + Proton/Wine)
- [x] GPU & graphics API detection
- [x] Profile management with persistence
- [x] Runtime hook lifecycle & status
- [x] Vulkan implicit layer (Linux) with EASU + RCAS resolution-changing FSR upscale
- [x] Automatic layer build + resource bundling in Tauri (Linux)
- [ ] DXGI swapchain hook (Windows) with FSR
- [ ] DLSS integration
- [ ] Frame generation pipeline
- [x] In-game FPS/scale HUD (drawn by the FSR shader)
- [x] Configurable overlay elements, position and global hotkey
- [x] Layer install, update and uninstall from the app
- [x] CI for Linux packages and Windows compile checks

## CI and releases

`.github/workflows/ci.yml` builds the layer, lints the frontend, runs TypeScript
and Rust tests, checks formatting and clippy, produces a Linux `.deb` and
verifies it contains the 64-bit and 32-bit layers, and compile-checks Windows.
`.github/workflows/release.yml` creates draft releases for tags matching `v*`
with Linux and Windows installers. The Windows installer is a UI preview (no
attach/upscaling); see **Windows build (UI preview)** above.

Packages are currently unsigned. SignPath Foundation signing for the Windows
build is being set up (see **Code signing policy** above); Linux signing would
need a separate certificate or GPG key. No certificate or private key is
committed to this repository.

## Code signing policy

Windows builds (the app executable and the NSIS installer) are code-signed
through [SignPath.io](https://about.signpath.io) using a certificate issued by
[SignPath Foundation](https://signpath.org): **free code signing provided by
SignPath.io, certificate by SignPath Foundation**.

- **Committers and reviewers / approvers:** [1Nahuel1](https://github.com/1Nahuel1)
  (repository owner and sole maintainer).
- **Privacy policy:** this program will not transfer any information to other
  networked systems unless specifically requested by the user or the person
  installing or operating it. The layer management runs locally; the only
  external link opens in the system browser when the user asks for it.
- Only artifacts built by this repository's GitHub Actions workflows are
  submitted for signing.

## Contributing

Issues and PRs are welcome. This project is early — the graphics hook layer is
the area that needs the most help.

## License

MIT © 1Nahuel1
