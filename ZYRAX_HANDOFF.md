# Zyrax — Handoff para continuar en otra sesión

## Regla de oro

- Repo activo: `/home/nahuel/Zyrax`
- **NO tocar** `/home/nahuel/Proyectos/Zyrax`: es una copia vieja con cambios sin
  commitear y la capa Vulkan rota (`ffx_fsr1.h:40: syntax error`).
- No hacer `git commit`, `git push` ni `amend` salvo pedido explícito.
- Hacer **una fase por sesión**. Al terminar una fase, actualizar este archivo y
  dejar el repo compilando.
- No simular features. Si algo no está implementado, decirlo y deshabilitarlo en
  la UI.

## Estado actual (fin de Fase 8 + lotes §39–§46)

- HEAD: `d6ada98 ci: configurar GitHub Actions para compilar paquetes nativos
  automáticamente` (sin commits nuevos; todo quedó en el working tree).
- `git status --short` es la lista canónica de archivos modificados/nuevos.
- `bun run layer:build`: OK (64-bit + 32-bit).
- `bun run build`: OK.
- `bun test`: OK (41 tests).
- `cargo test --manifest-path src-tauri/Cargo.toml`: OK (36 tests).
- `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`: OK.
- `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`: OK.
- `bun run layer:smoke`: OK (adjunto, cambio en vivo, detach, re-attach,
  teardown, ABI 64/32, upscale 32-bit y HUD en las 4 esquinas).
- CI: jobs `checks` (lint, typecheck, bun test, fmt, clippy, cargo test),
  `build-linux`, `build-windows` (clippy + NSIS nativo + captura de la UI) y
  `layer-smoke` (obligatorio, Xvfb + lavapipe). Los últimos runs
  `49456212572` y `50097820642` quedaron verdes; ver §45.
- **Seguridad:** el PAT clásico (`ghp_`, scopes `repo, workflow`) que estaba en
  `.git/config` fue revocado el 14-dic-2026 con `POST /credentials/revoke`
  (HTTP 202) y verificado: el token ya devuelve 401. El remoto `origin` no
  contiene token, `~/.git-credentials` está vacío y `git` usa el helper de `gh`
  (keyring).
- **Capa instalada:** `~/.local/share/vulkan/implicit_layer.d/` quedó
  actualizada con los binarios nuevos (64-bit y 32-bit, hashes idénticos al
  build). Verificada con `vulkaninfo` y con presenters 64/32 reales usando la
  copia instalada (`upscale=true`, 939x1016 <- 626x677). Si se reconstruye la
  capa, hay que reinstalarla desde la app.

## Progreso por fase

- [x] Fase 1: HUD y ajustes del overlay (PushConstants + `ui2` con `static_assert` 112 bytes,
  `ControlState` con `overlayFps`/`overlayScale`/`overlayPos` (fps y scale default `true`),
  parseo de `overlay_fps`/`overlay_scale`/`overlay_pos` en el control file,
  helpers `overlayShowFps()`/`overlayShowScale()`/`overlayPosition()` que respetan
  `ZYRAX_FSR_OVERLAY_FPS`/`ZYRAX_FSR_OVERLAY_SCALE`/`ZYRAX_FSR_OVERLAY_POS`,
  `processFrame()` escribe `flags` en `ui[3]` y `ui2` con extent; sin recreate de pipeline).
  Verificado: `layer:build`, `build`, `cargo test` OK.
- [x] Fase 2: Features no implementadas (DLSS, Windows DXGI, frame generation).
  - UI (`src/main.ts`): DLSS eliminado del selector de upscalers (solo off/fsr); frame generation mostrado como no disponible y controles deshabilitados; `attachToGame` siempre envía `frameGeneration: false`.
  - Backend (`src-tauri/src/runtime.rs`): si llega `frame_generation == true`, se deja en false y se advierte "Frame generation is not implemented; attached with FSR only."
  - Backend (`src-tauri/src/runtime.rs`): en plataformas no Linux, `attach_to_game` devuelve temprano "The DXGI hook is not implemented; the Zyrax Vulkan layer is Linux-only." antes de comprobar si la capa está instalada.
  - Backend (`src-tauri/src/layer.rs`): `write_layer_control` también devuelve ese mensaje en plataformas no Linux como segunda barrera.
  - `README.md`: título, features, diseño y roadmap corregidos; DLSS/DXGI/frame generation marcados como no implementados, sin simular.
  Verificado: `layer:build`, `build`, `cargo test` OK. El target Windows no está instalado en esta máquina, así que el bloque `#[cfg(not(target_os = "linux"))]` no se compiló localmente; revisar en CI.
- [x] Fase 3: Perfiles por juego.
  - `src/lib.ts` (nuevo): `normalizeExe`, `profileMatchesGame` y `escapeHtml`.
  - `src/main.ts`: al aplicar un perfil guarda `gameExe` normalizado; al escanear auto-selecciona el perfil que coincide y el juego, sin auto-attach; dashboard y perfiles muestran `BOUND TO: …`; botón `CLEAR GAME BINDING`.
  Verificado: `layer:build`, `build`, `cargo test` OK. Sin tests TS todavía (Fase 5).
- [x] Fase 4: XSS / CSP.
  - `src/lib.ts`: agregado `escapeAttr` (delegates a `escapeHtml`).
  - `src/main.ts`: todos los valores dinámicos en `innerHTML` usan `escapeHtml` (incluidos `runtime.message`, `runtime.upscaler`, `active.name`/`upscaler`, `g.name/source/launcher`, GPU, `layer.message`); atributos dinámicos (`p.id`, `hotkey`) usan `escapeAttr`.
  - `src-tauri/tauri.conf.json`: `withGlobalTauri: false`; CSP restrictiva con `default-src 'self'`, `script-src 'self'`, `object-src 'none'`, `frame-ancestors 'none'`, etc.; `connect-src` incluye `ipc:` y `http://ipc.localhost` para que funcione el IPC de Tauri; `devCsp` permite Vite HMR en `localhost:5173`.
  - `src/lib.test.ts` (nuevo): 18 tests de `escapeHtml`, `escapeAttr`, `normalizeExe`, `profileMatchesGame`.
  - `src/bun-test.d.ts` (nuevo): declaraciones de tipos para `bun:test` para que `tsc` compile.
  - `package.json`: agregado script `test: "bun test"`.
  Verificado: `layer:build`, `build`, `cargo test`, `bun test` OK; `bun run tauri info` parsea la CSP e incluye `ipc:`/`http://ipc.localhost`.
- [x] Fase 5: Clippy, tests, scripts y CI.
  - `src-tauri/src/layer.rs`: struct `LayerControl`; `write_layer_control(&LayerControl)`.
  - `src-tauri/src/runtime.rs`: struct `AttachRequest` (`camelCase`); `attach_to_game(state, request)`.
  - `src-tauri/src/processes.rs`: `sort_by_key(|p| Reverse(p.memory_mb))`.
  - Tests Rust de `games.rs`, `layer.rs` (control file y parseo de stats) y ahora `gpu.rs`/`processes.rs`.
  - `src/lib.test.ts` (18 tests) con `bun:test`; scripts `typecheck`, `test`, `check`.
  - `cargo fmt` aplicado (el `--check` fallaba en `runtime.rs`).
  - **CI (resuelto en Fase 7):** `.github/workflows/ci.yml` tiene un job
    `checks` (`bun run typecheck`, `bun test`, `cargo fmt --check`,
    `cargo clippy -D warnings`, `cargo test`), `build-linux` y
    `build-windows` (compile check).
- [x] Fase 6: Stats atómicos, GPU honesta, CPU fiable.
  - `vk-layer/src/layer.cpp`: `writeStats()` escribe en
    `<stats>.tmp.<pid>`, hace `fflush` y `rename` sobre el path final; si falla,
    borra el temporal. Los lectores ya no ven JSON truncado.
  - `src-tauri/src/gpu.rs`: `apis_for_platform(vendor, is_linux)`.
    Linux → `Vulkan`, `OpenGL`, `FSR (Vulkan layer)`; Windows → `Vulkan`,
    `OpenGL`, `DirectX 11`, `DirectX 12`. Ya no anuncia DirectX ni DLSS en Linux.
    Tests para ambas ramas.
  - `src-tauri/src/processes.rs`: `ProcessSampler` con `Mutex<System>` y refresh
    cada 500 ms; `list_processes`/`get_process_stats` reciben
    `tauri::State<ProcessSampler>` y comparten las muestras, así `cpu_usage`
    refleja el delta real. Registrado con `.manage(...)` en `lib.rs`.
    Test de blocklist y de consultas repetidas.
  - Verificado: `layer:build`, `build`, `bun test`, `cargo test`, `clippy -D warnings` y `fmt --check` OK.
- [x] Fase 7: Limpieza.
  - Eliminado `src/vulkan/layer.cpp` (0 bytes, duplicado obsoleto).
  - Textos “SYSTEM-WIDE” → “FOR THIS USER” en `src/main.ts` (botones y toasts),
    `README.md` y mensajes de `src-tauri/src/layer.rs`.
  - CI restaurado: job `checks` + `build-linux` + `build-windows`.
  - `src-tauri/tauri.conf.json`: `devUrl` vuelve a `http://localhost:5173`
    (coincide con `vite.config.ts` y `devCsp`); se agregó el newline final.
  - `src-tauri/Cargo.toml`: descripción honesta (“Vulkan FSR upscaling overlay
    for Linux”), sin DLSS ni frame generation.
  - `src-tauri/src/profiles.rs`: `sanitize_profile`/`sanitize` fuerzan FSR,
    `frame_generation = false`, clamps de escala/sharpness, posición y hotkey
    válidos; `save` escribe con tmp + rename. Tests nuevos.
  - `src-tauri/src/hotkeys.rs`: valida el atajo antes de desregistrar y
    restaura el anterior si el nuevo falla.
  - `src-tauri/src/gpu.rs`: `detect_gpus_windows` pasa `false` explícito.
  - Verificado: `layer:build`, `build`, `bun test` (18), `cargo test` (12),
    `clippy -D warnings` y `fmt --check` OK.
- [x] Fase 8: Coherencia de OFF y perfiles.
  - UI sin la opción OFF (solo FSR) y nota de resolución nativa.
  - Perfil nuevo activo al crearse; perfiles renombrables inline.
  - `cleanProfileName` + saneo de nombre en Rust (trim, 48 caracteres).
  - Verificado: `bun test` (30) y `cargo test` (34), lint/typecheck/build/
    layer build/smoke/clippy/fmt OK. Detalle en §38.

## Alcance

Implementar las correcciones reales y dejar la app honesta, testeada y con CI
verde.

**Fuera de alcance / no simular:**
- DLSS.
- Hook DXGI / soporte real de Windows.
- Frame generation real.

Para esas tres: deshabilitarlas o marcarlas como no implementadas en UI/README.

---

## Hallazgos y archivos clave

### 1. HUD roto (Fase 1)

- `vk-layer/src/layer.cpp:109` define `PushConstants` con 6 `uvec4`
  (`con0..con3`, `rcas`, `ui`), pero el shader declara 7 (`ui` + `ui2`).
- `vk-layer/shaders/fsr_rcas.frag:18-19` declara `uvec4 ui; uvec4 ui2;`.
- `vk-layer/src/layer.cpp:876` pone `sc->pc.ui[3] = sc->extent.height`, pero el
  shader lee `pc.ui.w` como flags (`fsr_rcas.frag:53`).
- `ui2` nunca se rellena; el shader usa `pc.ui2.x/y` como tamaño
  (`fsr_rcas.frag:80`), así que el HUD cree que la pantalla es 0x0.
- El layer escribe `overlay_fps`, `overlay_scale` y `overlay_pos` en el control
  (`src-tauri/src/layer.rs:214`), pero `refreshControl()` solo parsea
  `enabled`, `pid`, `scale`, `sharpness`, `overlay` y `frame_gen`
  (`vk-layer/src/layer.cpp:313-329`). Los ajustes de elementos/posición se
  ignoran.

**Fix esperado:**
- Añadir `uint32_t ui2[4];` a `PushConstants` y `static_assert` de 112 bytes.
- Añadir a `ControlState`: `overlayFps`, `overlayScale`, `overlayPos`.
- Parsear `overlay_fps`, `overlay_scale`, `overlay_pos` (clamp 0..3).
- Incluirlos en `anyChanged`, no en `pipelineChanged` (sin recreate).
- Helpers `overlayShowFps()`, `overlayShowScale()`, `overlayPosition()`.
- En `processFrame()`:
  - `flags = (fps?1:0) | (scale?2:0) | ((pos & 3) << 2)`
  - `ui[0] = overlayEnabled() ? 1 : 0`
  - `ui[1] = fps`
  - `ui[2] = scale * 100`
  - `ui[3] = flags`
  - `ui2[0] = extent.width`
  - `ui2[1] = extent.height`
  - `ui2[2] = ui2[3] = 0`
- Mapeo de posición: 0 bottom-left, 1 top-left, 2 bottom-right, 3 top-right.
  Ya coincide con el writer de Rust.

### 2. Features no implementadas (Fase 2)

- DLSS: `src-tauri/src/runtime.rs:84` rechaza todo lo que no sea FSR.
- Windows: `src-tauri/src/layer.rs:186` devuelve error porque la capa es Linux.
- Frame generation: `frame_gen` se parsea en `layer.cpp:329` pero nunca se usa;
  `frameGenMultiplier` solo se guarda (`src-tauri/src/profiles.rs:16`,
  `src/main.ts:843`).

**Fix esperado:**
- UI: DLSS y frame generation marcados como no disponibles; no permitir
  seleccionarlos ni enviar `frameGeneration: true`.
- Backend: si llega `frame_generation == true`, dejarlo en false y avisar
  “Frame generation is not implemented; attached with FSR only.”
- Windows: mensaje claro de que el hook DXGI no está implementado.
- README/roadmap: corregir promesas y marcar solo lo que funciona.

### 3. Perfiles por juego (Fase 3)

- `src-tauri/src/profiles.rs:11` tiene `game_exe`, pero nunca se asigna ni se usa.
- `src/main.ts:884` crea perfiles con `gameExe: null`.
- No hay matching entre juego detectado y perfil.

**Fix esperado:**
- Helpers puros en `src/lib.ts`: `normalizeExe`, `profileMatchesGame`.
- Al aplicar un perfil a un juego, guardar `gameExe`.
- Al escanear, seleccionar automáticamente el perfil que coincida (sin
  auto-attach).
- Mostrar “BOUND TO: …” y botón “CLEAR GAME BINDING”.

### 4. XSS / CSP (Fase 4)

- `src/main.ts:181,221,505,680` insertan valores dinámicos con `innerHTML` sin
  escapar.
- `src-tauri/tauri.conf.json:13` tiene `withGlobalTauri: true`.
- `src-tauri/tauri.conf.json:27` tiene `csp: null`.

**Fix esperado:**
- `escapeHtml` ya existe en `src/lib.ts`; agregar `escapeAttr` y usar ambos en todo valor dinámico.
- `withGlobalTauri: false`.
- CSP restrictiva; `devCsp` para Vite HMR si hace falta.
- Tests de escape en `src/lib.test.ts`.

### 5. Clippy, tests, scripts y CI (Fase 5)

Errores actuales de clippy:
- `src-tauri/src/layer.rs:174`: demasiados argumentos en `write_layer_control`.
- `src-tauri/src/runtime.rs:71`: demasiados argumentos en `attach_to_game`.
- `src-tauri/src/processes.rs:70`: usar `sort_by_key` con `Reverse`.

**Fix esperado:**
- Struct `LayerControl` para el control file.
- Struct `AttachRequest` con `#[serde(rename_all = "camelCase")]`; actualizar
  `src/api.ts` y `src/main.ts`.
- `processes.sort_by_key(|p| std::cmp::Reverse(p.memory_mb))`.
- Tests Rust para heurísticas de `games.rs`, validaciones y control file.
- `src/lib.test.ts` con `bun:test`.
- Scripts en `package.json`: `typecheck`, `test`, `check`.
- CI Linux/Windows: `bun test`, `cargo clippy --all-targets -- -D warnings`,
  `cargo fmt --check`, `cargo test`.

### 6. Stats atómicos, GPU honesta, CPU fiable (Fase 6) — HECHO

- `vk-layer/src/layer.cpp`: `writeStats()` ahora escribe a
  `<path>.tmp.<pid>`, hace `fflush` y `rename` sobre el path final; borra el
  temporal si algo falla. Los lectores nunca ven JSON truncado.
- `src-tauri/src/gpu.rs`: `apis_for_platform(vendor, is_linux)`.
  Linux → `Vulkan`, `OpenGL`, `FSR (Vulkan layer)`; Windows → `Vulkan`,
  `OpenGL`, `DirectX 11`, `DirectX 12`. Sin DirectX ni DLSS en Linux.
  Tests para ambas ramas.
- `src-tauri/src/processes.rs`: `ProcessSampler` con `Mutex<System>`,
  `last_refresh` y refresh cada 500 ms; `list_processes`/`get_process_stats`
  reciben `tauri::State<ProcessSampler>`. Registrado con `.manage(...)` en
  `lib.rs`. Test de blocklist y de consultas repetidas.

### 7. Limpieza (Fase 7) — hecho

- `src/vulkan/layer.cpp` (0 bytes) eliminado.
- “SYSTEM-WIDE” → “FOR THIS USER” en `src/main.ts`, `README.md` y
  `src-tauri/src/layer.rs`.
- CI de validación (`checks`) y compile de Windows restaurados.
- `src-tauri/tauri.conf.json`: `devUrl` alineado a `5173` y newline final.
- `src-tauri/Cargo.toml`: descripción sin DLSS/frame generation.
- `src-tauri/src/profiles.rs`: sanea configs viejas y guarda con tmp + rename.
- `src-tauri/src/hotkeys.rs`: conserva el atajo anterior si el nuevo falla.

### 8. Próximos pasos sugeridos (post-Fase 7)

- **Seguridad:** PAT de `.git/config` revocado (verificado 401); `origin` sin
  token y git usa el credential helper de `gh`. Opcional: migrar `origin` a SSH.
- **Capa Vulkan:** sincronización de semáforos hecha (ver §12).
- Rutas `$XDG_RUNTIME_DIR` con fallback a `/tmp` hechas (ver §13).
- `list_processes`/`get_process_stats` ya se usan en el dashboard (attach
  manual y auto-detach), así que no hay que eliminarlos.
- Test no-op de `detect_launcher_matches_known_launchers` reemplazado por
  asserts reales (ver §14).
- Empaquetado Windows presentado como preview de UI (ver §15).
- No tocar la copia vieja `/home/nahuel/Proyectos/Zyrax`.

### 9. Robustez de la capa Vulkan (lote 1) — hecho

- `vkGetDeviceQueue2` cargado y usado como fallback al enumerar colas en
  `vkCreateDevice` (colas creadas con flags, p. ej. protegidas, solo las
  devuelve `vkGetDeviceQueue2`).
- `LayerQueuePresentKHR` ya no devuelve `VK_ERROR_INITIALIZATION_FAILED` si la
  cola no está mapeada: usa `fallbackPresent()` resuelto desde el siguiente
  layer/loader y presenta igual.
- `deviceFor()` y la búsqueda en `g_queueDevice` ahora toman `g_mutex`; se
  eliminó la carrera de lectura sobre los mapas globales.
- El log de creación de swapchain se emite antes del `std::move(sc)` (ya no se
  lee el objeto movido).
- **Ojo al probar:** el loader carga la capa implícita instalada en
  `~/.local/share/vulkan/implicit_layer.d/` aunque se pase `VK_LAYER_PATH`, así
  que una prueba ingenua ejecuta el `.so` viejo. Para validar el build hay que
  aislarlo con un manifiesto temporal de otro nombre
  (`VK_LAYER_ZYRAX_fsr_test`), `VK_LOADER_LAYERS_DISABLE=VK_LAYER_ZYRAX_fsr` y
  `VK_LAYER_PATH` apuntando a ese manifiesto.
- Con ese aislamiento, `vkcube` real (RADV RX 6700 XT, Wayland) da 950x511 de
  salida desde 633x341, ~478-625 presents en 6-8 s, sin crashes.
  Stats: `{"enabled":true,...,"upscale":true,"scale":1.501,...}`.
- En ese momento la capa instalada en `~/.local/share/...` era del 29/10 y no
  incluía estos cambios; el 14-dic-2026 se reinstaló el build nuevo (64/32-bit)
  y se verificó (ver "Estado actual"). Si se reconstruye, reinstalarla desde la
  app (`INSTALL FOR THIS USER`).

### 10. Ciclo de vida (lote 2) — hecho

- **Auto-detach:** `src/main.ts` consulta `get_process_stats(pid)` cada 2 s
  mientras el estado es `active`; si el proceso desapareció, llama a
  `detach_from_game`, avisa y refresca la UI. `src/api.ts` expone
  `getProcessStats`.
- **Limpieza al salir:** `lib.rs` usa `app.run(...)` y en `RunEvent::Exit`
  llama a `runtime::shutdown`, que escribe el control file con `enabled=0`.
- **Reset al iniciar:** `runtime::reset_control()` en `setup` escribe un control
  neutral (`pid=0`, `enabled=0`) para no heredar un attach viejo tras un crash.
- **Single instance:** `tauri-plugin-single-instance` (2.5.5); una segunda
  instancia muestra y enfoca la ventana existente y sale.
- Verificado: `cargo test` (12), `clippy -D warnings`, `fmt --check`,
  `bun run typecheck`, `bun test` (18) y `bun run build` OK.

### 11. UX (lote 3) — hecho

- **Attach manual:** tarjeta `[ ATTACH MANUALLY ]` en el dashboard con
  `list_processes`, filtro por nombre/exe/PID y botón ATTACH por proceso.
  `attachToTarget()` centraliza el attach y lo reutilizan el botón APPLY y el
  attach manual; también liga el `.exe` al perfil activo.
- **Aviso de "no frames":** 5 s después de adjuntar se consulta
  `get_layer_status`; si no hay `stats` frescos del mismo PID con
  `presents > 0`, se avisa que el juego debe usar Vulkan y que puede necesitar
  reinicio tras instalar la capa.
- **Sliders:** el valor se actualiza en `input` sin re-render y se persiste en
  `change`, así que arrastrar ya no reconstruye la vista.
- **Filtro de procesos:** sólo reemplaza `#process-list` y re-engancha sus
  botones, sin tocar el resto del dashboard.
- **Borrar perfil:** confirmación en dos pasos (DEL → CONFIRM?); al borrar el
  perfil activo se re-registra el hotkey del nuevo perfil (o `F11`). Se evitó
  `window.confirm` porque algunos webviews lo ignoran.
- **Tipografía local:** `public/fonts/JetBrainsMono.woff2` (variable, 100–800)
  + `OFL.txt`, `@font-face` en `src/style.css`. Se quitaron Google Fonts de
  `index.html` y del CSP (`style-src`/`font-src` ahora sólo `'self'`).
- **Favicon:** `public/favicon.png` (32×32 desde `src-tauri/icons`), referenciado
  en `index.html` en lugar de `/vite.svg`.
- `bindEvents()` → `bindActions(root)`: delegación reutilizable; los
  `input`/`textarea`/`select` se comprometen en `change` y no en `click`.
- Verificado: `bun run typecheck`, `bun test` (18), `bun run build`,
  `bun run layer:build`, `cargo test` (12), `clippy -D warnings`,
  `fmt --check` y `git diff --check` OK.

### 12. Sincronización de semáforos (capa) — hecho

- `processFrame` ahora recibe `waitCount`/`waits` y los pone en el
  `VkSubmitInfo` del pase FSR con `pWaitDstStageMask =
  VK_PIPELINE_STAGE_ALL_COMMANDS_BIT`. Antes la capa leía la imagen del
  swapchain sin esperar el render del juego (riesgo de tearing o contenido
  incompleto).
- Los semáforos de `VkPresentInfoKHR` se consumen **una sola vez**: en el
  primer swapchain habilitado del present. Los submits posteriores en la misma
  cola quedan ordenados detrás de esa espera.
- Si el submit de la capa falla antes de consumirlos, el present real recibe
  los semáforos originales; si se consumieron, se llama al present con
  `waitSemaphoreCount=0` para no esperar dos veces un semáforo binario.
- Verificado con `vkcube` aislado: el juego pasa `waitSemaphores=1`; 478-625
  presents en 6-8 s, upscale 950x511 ← 633x341, sin cuelgues. También se probó
  el modo passthrough (sin `ZYRAX_FSR_ENABLE`): `enabled=0` y present normal.
- Reproducir la prueba aislada (evita la capa instalada vieja):

```bash
cd /home/nahuel/Zyrax/vk-layer/build
mkdir -p /tmp/zyrax-layer-test
sed 's/"VK_LAYER_ZYRAX_fsr"/"VK_LAYER_ZYRAX_fsr_test"/; s#"./libzyrax_fsr.so"#"'$PWD'/libzyrax_fsr.so"#' \
  VkLayer_zyrax_fsr.json > /tmp/zyrax-layer-test/VkLayer_zyrax_fsr_test.json
VK_LOADER_LAYERS_DISABLE=VK_LAYER_ZYRAX_fsr \
VK_LAYER_PATH=/tmp/zyrax-layer-test \
VK_INSTANCE_LAYERS=VK_LAYER_ZYRAX_fsr_test \
ZYRAX_FSR_ENABLE=1 ZYRAX_FSR_DEBUG=1 timeout 7 vkcube
```

### 13. Rutas en `$XDG_RUNTIME_DIR` — hecho

- App (`src-tauri/src/layer.rs`): `runtime_dir()` usa `$XDG_RUNTIME_DIR` si
  existe y es un directorio; si no, `/tmp/zyrax-<uid>` en Linux (en otros SO,
  `std::env::temp_dir()`). `control_path()` y `stats_path()` cuelgan de ahí
  salvo que `ZYRAX_FSR_CONTROL`/`ZYRAX_FSR_STATS` estén definidos.
- Capa (`vk-layer/src/layer.cpp`): misma lógica (`runtimeDir()` con
  `stat`/`S_ISDIR` y fallback `/tmp/zyrax-<uid>`); los defaults pasan a
  `$XDG_RUNTIME_DIR/zyrax_fsr_control` y `.../zyrax_fsr_stats.json`.
- El fallback ya no escribe directo en `/tmp`: ver §17.
- README actualizado con los nuevos defaults.
- Verificado con `vkcube` aislado y `XDG_RUNTIME_DIR=/run/user/1000`:
  - attach en caliente escribiendo el control con el PID: la capa pasa a
    `active=1`, recrea el swapchain a 939x1016 ← 626x677 y escribe 293
    presents en stats;
  - los archivos aparecen en `$XDG_RUNTIME_DIR`, no en `/tmp`.
- Nota: si un juego corre en un sandbox con otro `XDG_RUNTIME_DIR`, hay que
  apuntar `ZYRAX_FSR_CONTROL`/`ZYRAX_FSR_STATS` a una ruta compartida.

### 14. Test real de `detect_launcher` — hecho

- `detect_launcher` ahora elige la coincidencia **más específica** (más larga),
  así `wine64` no se reporta como `wine` y `steam.exe` no se reporta como
  `steam`.
- El test no-op se reemplazó por asserts reales: binarios exactos, match más
  específico, nombres en directorios padre, case-insensitive y ejecutables no
  relacionados (`glxgears`, `notepad` → `None`).
- Verificado: `cargo test` (12), `clippy -D warnings` y `fmt --check` OK.

### 15. Empaquetado Windows y honestidad de plataforma — hecho

- El build de Windows ya funcionaba (`scripts/build-layer.mjs` sale con 0 fuera
  de Linux), pero la UI y el NSIS prometían attach/DXGI/FSR. Ahora:
  - `LayerStatus.supported` (Rust + `api.ts`): `false` fuera de Linux.
  - `get_layer_status` devuelve
    `"The Vulkan FSR layer is Linux-only. Windows DXGI is not implemented in this build."`
    y `installed=false` fuera de Linux.
  - `install_layer`/`uninstall_layer` devuelven un error claro fuera de Linux
    en vez de intentar copiar archivos.
  - `src/main.ts` (`layerUnavailable()`): banner de plataforma no soportada en
    Dashboard/Upscaling/Overlay, `ATTACH` y `APPLY TO GAME` deshabilitados
    (`UNAVAILABLE`/`NOT AVAILABLE`), tarjeta de capa con badge `NOT AVAILABLE`
    y sin botones install/uninstall, nota en la tarjeta de GPU aclarando que
    DirectX es una capacidad del hardware y no una función de Zyrax, y textos
    honestos en `ABOUT ZYRAX` y `SYSTEM INFO`.
  - `README.md`: nueva sección **Windows build (UI preview)** y se quitó la
    limitación obsoleta sobre falta de sincronización de semáforos.
  - `release.yml`: `releaseBody` aclara que Linux trae la capa FSR y que el
    instalador Windows es solo preview de UI.
- Correcciones de compilación específicas de Windows detectadas con
  `cargo check`/`clippy --target x86_64-pc-windows-gnu`:
  - `runtime.rs`: el cuerpo Linux de `attach_to_game` ahora vive en un bloque
    `#[cfg(target_os = "linux")]`, y el bloque no-Linux es la expresión final;
    se eliminó el `return` que generaba `unreachable_code` en Windows.
  - `runtime.rs`: imports de `sysinfo` y campos no usados de `AttachRequest`
    con `cfg`/`cfg_attr(allow(dead_code))` fuera de Linux.
  - `layer.rs`: `LayerControl` con `cfg_attr(not(linux), allow(dead_code))` y
    `write_layer_control` sin `return` innecesario (lo marcaba clippy en
    Windows).
- Verificado en Linux: `typecheck`, `bun test` (18), `bun run build`,
  `cargo test` (12), `clippy -D warnings`, `fmt --check` y `git diff --check`.
- Verificado para Windows: `cargo check` y `cargo clippy -D warnings` con
  `--target x86_64-pc-windows-gnu`, sin warnings. Para que el build script de
  Tauri no abortara por falta de MinGW en esta máquina se usó un `windres` de
  prueba en `PATH`; eso valida el código Rust, no el empaquetado NSIS real
  (eso lo hace el CI en `windows-latest`).

### 16. Seguridad, `public/` y bug del hotkey — hecho

- **Token del remoto:** `origin` estaba en
  `https://<PAT clásico>@github.com/...`. Se cambió a
  `https://github.com/1Nahuel1/Zyrax.git`; no queda token en `.git/config`.
- **`~/.git-credentials`:** contenía un token OAuth (`gho_`) en texto plano; se
  vació. Git ahora autentica con el helper de `gh` (keyring), verificado con
  `git ls-remote origin HEAD` usando `env -u GITHUB_TOKEN`.
- **PAT clásico:** revocado el 14-dic-2026 con `POST /credentials/revoke`
  (HTTP 202) y verificado (401); ver "Estado actual". El `GITHUB_TOKEN` inválido
  del entorno sigue conviniendo quitarlo para no confundir a `gh`.
- **`public/`:** se agregó al índice (`git add public`, sin commit):
  `favicon.png`, `fonts/JetBrainsMono.woff2` y `fonts/OFL.txt`. Antes CI y
  release los omitían (favicon 404 y fuente fallback).
- **Bug del hotkey:** al togglear el overlay con el atajo global, el backend
  actualizaba `runtime.overlay_enabled` pero el perfil quedaba viejo; el
  siguiente cambio de escala/sharpness revertía el toggle. Ahora:
  - el evento `runtime-status` llama a `syncOverlayProfile()` (solo si el
    estado es `active`) y persiste el perfil;
  - el toggle de la UI usa `set_overlay_enabled` (comando que antes estaba sin
    uso) y guarda el perfil, sin recrear el swapchain.
- Verificado: `typecheck`, `bun test` (21), `bun run build`, `cargo test` (13),
  `clippy -D warnings`, `fmt --check` y `git diff --check`.

### 17. Fallback fuera de `$XDG_RUNTIME_DIR` endurecido — hecho

- **Problema:** si `$XDG_RUNTIME_DIR` no existía, app y capa escribían directo
  en `/tmp`. Otro usuario local podía plantar un symlink con el nombre del
  control o del stats y redirigir la escritura.
- **Solución (app, `src-tauri/src/layer.rs`):**
  - `runtime_dir()` ahora devuelve `Result` y usa
    `/tmp/zyrax-<uid>` como fallback.
  - `ensure_private_dir()` crea el directorio con modo `0700`, verifica que
    sea un directorio real (no symlink), que pertenezca al uid actual y
    corrige permisos demasiado abiertos.
  - `write_layer_control()` escribe en un temporal con
    `OpenOptions::create_new` (nunca sigue symlinks) y modo `0600`, hace
    `sync_all` y luego `rename` atómico.
  - `stats_path()` devuelve `Option`; si el fallback no se puede asegurar, no
    se leen stats en vez de usar una ruta insegura.
- **Solución (capa, `vk-layer/src/layer.cpp`):**
  - `ensurePrivateDir()` replica las comprobaciones con `lstat`/`mkdir`/`chmod`.
  - `runtimeDir()` solo acepta `$XDG_RUNTIME_DIR` si pertenece al usuario;
    si no, usa `/tmp/zyrax-<uid>`.
  - `controlPath()`/`statsPath()` devuelven `nullptr` si no hay directorio
    seguro, y los llamadores omiten la operación.
  - `writeStats()` usa `mkstemp(3)` (creación exclusiva, modo `0600`) y
    `rename(2)` atómico; un symlink plantado no puede redirigir la escritura.
- Dependencia nueva: `libc` solo para Linux (`getuid`).
- Test nuevo: `private_fallback_dir_is_locked_down` (crea `0700`, corrige
  `0755`, rechaza un symlink). `cargo test` pasa a 13 tests.
- README y comentarios de la capa actualizados con `/tmp/zyrax-<uid>/...`.

### 18. Mutexes y dependencia `tokio` — hecho

- `runtime.rs`: nuevo `RuntimeState::lock_status()` que recupera el guard con
  `unwrap_or_else(|error| error.into_inner())`; reemplaza los cinco
  `lock().unwrap()` (status, attach, detach, overlay y hotkey).
- `hotkeys.rs`: `LAST_HOTKEY` ya no paniquea si el mutex quedó envenenado.
- `processes.rs`: `ProcessSampler::with_system` usa la misma recuperación.
- `Cargo.toml`: eliminado `tokio` como dependencia directa (no se usaba);
  sigue presente como dependencia transitiva de Tauri.
- Verificado: `cargo test` (13), `clippy -D warnings` en Linux y en
  `x86_64-pc-windows-gnu`, `fmt --check` y `git diff --check`.

### 19. CI de Windows con clippy — hecho

- `.github/workflows/ci.yml`: el job `build-windows` ahora instala el
  componente `clippy` y ejecuta
  `cargo clippy --all-targets -- -D warnings` en lugar de solo
  `cargo check`.
- Validado localmente con `cargo clippy --target x86_64-pc-windows-gnu`
  (usando un `windres` de prueba en `PATH`) y el YAML parsea correctamente.
- El empaquetado NSIS real sigue probándose solo en `release.yml` sobre
  `windows-latest`.

### 20. Stats en vivo y controles bloqueados en Windows preview — hecho

- **Stats en vivo:** mientras hay un juego adjunto y la vista **Settings**
  está visible, `pollLiveStats()` consulta `getLayerStatus()` cada 2 s y
  reemplaza solo `#layer-live` (mensaje, badge, rutas y stats). No se
  re-renderiza la vista completa, así que los botones conservan sus listeners
  y ningún input pierde el foco.
- La condición vive en `shouldPollLiveStats(runtimeState, view)` (función
  pura) con 3 tests nuevos: `bun test` pasa a **24**.
- **Windows preview:** las vistas **Upscaling** y **Overlay** envuelven sus
  controles en un `<fieldset disabled>` cuando `layerUnavailable()` es true,
  con `opacity-50`. En Linux el fieldset no cambia nada; en Windows ya no se
  pueden editar escala, sharpness, overlay, posición ni hotkey como si fueran
  a aplicarse.
- **Frame Gen** ya estaba bloqueado con `opacity-50 pointer-events-none` y
  botones `disabled`.
- Verificado: `typecheck`, `bun test` (24), `bun run build` y
  `git diff --check`.

### 21. Auto-attach al escanear — hecho

- Nuevo botón **AUTO-ATTACH: ON/OFF** junto a **SCAN GAMES**, persistido en
  `localStorage` (`zyrax.autoAttachOnScan`). Por defecto está **ON**: pulsar
  SCAN ya es una acción explícita.
- Al escanear, si hay un perfil que coincide con un juego y el runtime no está
  `active`/`attaching`, se llama a `attachToTarget()` directamente. No roba
  una partida ya adjunta.
- La condición está en `shouldAutoAttachOnScan(enabled, runtimeState)`, con 3
  tests nuevos: `bun test` pasa a **27**.
- Si el auto-attach falla, se muestra el error y no se pierde la selección
  manual.
- **Limpieza de idioma:** el único string español de la UI
  (`solo backend implementado`) pasó a inglés. El primer párrafo del README
  también se unificó en inglés.
- README actualizado con auto-attach y stats en vivo.
- **Accesibilidad:** `aria-label` en los botones de ventana y en el toggle de
  frame gen, `aria-pressed` en overlay/auto-attach y `aria-current` en la
  navegación.
- Verificado: `typecheck`, `bun test` (27), `bun run build` y
  `git diff --check`.

### 22. Smoke test de la capa — hecho

- `vk-layer/smoke-test.sh` + `bun run layer:smoke`: compila si hace falta,
  crea un manifiesto aislado con nombre único, arranca `vkcube`, escribe el
  control file con el PID, espera stats activos y valida con `python3`:
  `enabled`, `presents > 0`, `upscale` y `renderWidth/Height < width/height`.
- Si faltan `vkcube`, `python3` o un display, sale con código 0 y un mensaje
  `skip:` (no rompe máquinas sin GPU/entorno gráfico).
- Para evitar el throttling de una ventana Wayland sin foco, usa **X11/XCB**
  por defecto cuando hay `DISPLAY`; `ZYRAX_SMOKE_WSI=wayland` fuerza Wayland.
  `vkcube` se lanza con `--wsi ... --c 3000` como tope de seguridad.
- Verificado localmente con RADV: 3 corridas seguidas y 2 más tras quitar el
  log de diagnóstico, siempre `ok: 52-53 presents, 939x1016 <- 626x677`.
- **Cableado al CI** como job `layer-smoke` (Ubuntu 24.04): instala
  `vulkan-tools`, `mesa-vulkan-drivers` y `xvfb` y corre
  `xvfb-run -a bun run layer:smoke`. El ICD de lavapipe se resuelve en el paso
  `Select lavapipe Vulkan driver` (`lvp_icd*.json`): en Ubuntu 24.04 el archivo
  es `lvp_icd.json` (sin sufijo de arquitectura), no `lvp_icd.x86_64.json`; con
  la ruta equivocada el loader no encuentra driver y `vkcube` falla antes de
  adjuntar. Verificado end-to-end en Docker `ubuntu:24.04` y en el runner de
  GitHub; el job ya no es advisory (§45).

### 23. Detección de juegos más precisa — hecho

- `detect_launcher` ahora compara **componentes de ruta completos** (separando
  `/` y `\`) en vez de substrings: una carpeta `steamworlddig` o `winetasting`
  ya no se marca como Steam/Wine. Sigue eligiendo la coincidencia más larga
  (`steam.exe` sobre `steam`, `wine64` sobre `wine`).
- Nuevo `is_wine_runtime`: clasifica como `proton` cualquier exe dentro de
  `compatdata`, `pfx`, `drive_c`, `wine` o `proton`, aunque el launcher
  detectado sea `steam`. Antes un juego de Proton salía como `native`.
- Nuevo `is_system_process`: filtra los helpers de Windows/Proton que viven en
  el prefix (`explorer.exe`, `services.exe`, `wineboot.exe`, `steamwebhelper.exe`,
  `cmd.exe`, etc.) y que antes aparecían como juegos por estar en `drive_c`.
- `looks_like_game` normaliza `\` a `/`, así `C:\Games\Foo\foo.exe` también
  coincide con el hint `games/`.
- Tests nuevos (3): no-match por substring, detección de prefix Wine/Proton y
  filtrado de procesos de sistema. `cargo test` pasa de 13 a **16**.

### 24. Capa 32-bit — hecho

- `vk-layer/build.sh` compila siempre la capa 64-bit y, si `g++ -m32` funciona,
  también `libzyrax_fsr32.so` + `VkLayer_zyrax_fsr32.json` (nombre de capa
  `VK_LAYER_ZYRAX_fsr32`). `ZYRAX_BUILD_32=0` lo desactiva; sin multilib se
  salta con un mensaje claro y el build sigue OK.
- `vk-layer/abi-check.c`: carga la `.so` con `dlopen`, llama a
  `vkNegotiateLoaderLayerInterfaceVersion`, valida versión 2 y resuelve
  `vkCreateInstance`, `vkCreateSwapchainKHR` y `vkQueuePresentKHR`.
- `smoke-test.sh` corre el ABI check para 64-bit y, si existe la capa 32-bit y
  hay toolchain `-m32`, también para 32-bit. Verificado:
  `ok: negotiated v2, hooks resolve` en ambas.
- `install.sh` copia los cuatro archivos (64 + 32) y `--uninstall` borra ambos.
- App (`layer.rs`): `find_layer32`, `update_available32`, `copy_pair`; install
  copia la 32 si está bundleada, uninstall borra las cuatro. Test nuevo de
  copia de ambas arquitecturas. `cargo test` pasa a **17**.
- Empaquetado: `tauri.linux.conf.json` sigue 64-only; el release usa
  `tauri.linux32.conf.json` (`--config`) e instala `g++-multilib`. El job
  `layer-smoke` del CI también instala `g++-multilib` para ejercitar la 32.
- **Empaquetado Linux verificado localmente:**
  `bun run tauri build --config src-tauri/tauri.linux32.conf.json --bundles deb`
  generó `Zyrax_0.1.0_amd64.deb` (2.77 MiB). Inspeccionado con `ar`/`tar`:
  incluye `usr/lib/Zyrax/vk-layer/libzyrax_fsr.so` (ELF 64-bit) y
  `libzyrax_fsr32.so` (ELF 32-bit), más `VkLayer_zyrax_fsr.json` y
  `VkLayer_zyrax_fsr32.json`. `dpkg-deb` no está en esta máquina, por eso la
  inspección fue con `ar` + `tar`.
- **Límite honesto:** la 32-bit está validada a nivel ABI (carga, negociación y
  hooks). No hay un juego Vulkan 32-bit en esta máquina, así que no se validó
  renderizado end-to-end con ella. El crash que apareció durante la
  investigación era de `VK_LAYER_MESA_device_select` de este sistema, no de
  Zyrax.

### 25. Lint de frontend con Biome — hecho

- `@biomejs/biome` 2.6.10 como devDependency; `biome.json` con `vcs.useIgnoreFile`
  (respeta `.gitignore`), formatter y assist desactivados para no reformatear el
  repo, preset `recommended` y `css.parser.tailwindDirectives` para `@theme`.
- Script nuevo `bun run lint` (`biome lint .`) y agregado al script `check` y al
  job `checks` del CI antes del typecheck.
- Se corrigieron los 6 diagnósticos reales que encontró:
  - 5 `noNonNullAssertion` en `src/main.ts` (`el.dataset.value!` / `el.dataset.id!`)
    reemplazados por chequeos explícitos `if (!value) break;`.
  - 1 `useOptionalChain` en `renderLayerStats` (`stats && stats.enabled` →
    `stats?.enabled`).
- Verificado: `bun install --frozen-lockfile`, `bun run lint` (26 archivos, 0
  diagnósticos), `bun run typecheck`, `bun test` (27) y `bun run build` OK.

### 26. Smoke test de ciclo completo (cambio en vivo, detach, re-attach) — hecho

- `vk-layer/smoke-test.sh` ahora, después del attach inicial, ejerce el ciclo
  real que usa la app:
  1. **Cambio en vivo**: escribe `scale=2.0`, `sharpness=0.1` en el control
     file y espera a que las stats reporten `scale≈2.0` y `sharpness≈0.1` con
     `renderWidth≈width/2` (verificado: `939x1016 <- 470x508`).
  2. **Detach**: escribe `enabled=0` con el mismo pid y espera
     `enabled=false` y `upscale=false` sin que `vkcube` muera.
  3. **Re-attach**: vuelve a `enabled=1`, `scale=1.5`, `sharpness=0.5` y
     verifica que el upscale vuelve.
- Helpers nuevos: `write_control` (temp + `mv`, igual que la app, para que la
  capa nunca lea un archivo a medio escribir) y `wait_stats` (poll con
  predicado Python y timeout de 10 s, con chequeo de que `vkcube` siga vivo).
- El attach inicial ahora usa el mismo `wait_stats`, así el test falla con un
  mensaje claro en vez de repetir el loop.
- **Teardown limpio:** tras el ciclo, mata el `vkcube` de larga duración y lanza
  uno corto (`--c 30`) que destruye swapchain, device e instancia por sí solo.
  Exige exit code 0, así un crash al destruir la instancia (que el `vkcube`
  largo matado no detectaría) hace fallar el test.
- Estable en 5 corridas consecutivas (`27-28 presents`, cambio en vivo, detach,
  re-attach y teardown limpio OK). Sin procesos `vkcube` residuales.
- **Nota de entorno:** un probe mínimo que crea una instancia sin device ni
  extensión WSI crashea en las capas implícitas de este sistema incluso sin
  Zyrax; `vkcube` y `vulkaninfo` (que sí son apps reales) crean y destruyen la
  instancia sin problema con la capa cargada. Por eso el chequeo se hace con
  `vkcube`, no con el probe.

### 27. Capa 32-bit end-to-end y bug de símbolos — hecho

- **Bug real encontrado:** la capa 32-bit recursaba infinitamente en
  `vkCreateInstance` dentro del loader. Causa: el loader carga la capa con sus
  símbolos globales, y `pfnGetInstanceProcAddr = vkGetInstanceProcAddr` dentro
  de la capa se resolvía al `vkGetInstanceProcAddr` **del loader** por
  interposición ELF, no al de la capa. El loader volvía a entrar a su propio
  `vkCreateInstance` y recursaba hasta el segfault. En 64-bit funcionaba por
  casualidad del orden de resolución.
- **Fix:** `-Wl,-Bsymbolic-functions` en `CXXFLAGS` de `vk-layer/build.sh`, para
  que las llamadas internas a los entry points propios no sean preemptadas.
  Verificado con gdb: antes el stack era solo `libvulkan.so.1` recursando; con
  el flag, `LayerCreateInstance`/`LayerCreateDevice` se ejecutan y la capa
  upscala.
- **Presenter 32-bit:** nuevo `vk-layer/present-smoke.c` (X11 + Vulkan). Crea
  ventana, surface, device, swapchain y render pass con clear; presenta N frames
  y **recrea la swapchain en `VK_ERROR_OUT_OF_DATE_KHR`**, que es lo que pide la
  capa al attach. Compila con `c++ -m32 -lX11 -lvulkan`.
- **`smoke-test.sh`:** nueva sección `[32-bit]` que compila el presenter,
  arranca la capa 32-bit con manifiesto aislado, attach por control file y
  valida las stats: `939x1016 <- 626x677`, `upscale=true`, `presents>0`.
  Además exige teardown limpio (`exit 0`). Se salta si falta toolchain, DISPLAY
  o libs 32-bit.
- **Resultado real:** `ok: 32-bit upscale engaged (939x1016 <- 626x677, 28
  presents)` y `ok: 32-bit clean teardown`, estable en 3 corridas.
- La 32-bit ahora está validada end-to-end con un presentador Vulkan real
  (no un juego comercial), además de la ABI y del empaquetado `.deb`.

### 28. Verificación automática del `.deb` — hecho

- Nuevo `scripts/verify-deb.mjs` + `bun run verify:deb`. Toma el `.deb` más
  reciente de `src-tauri/target/release/bundle/deb` (o una ruta por argumento),
  lo extrae con `dpkg-deb -x` o, si no existe, con `ar` + `tar`, y verifica:
  - `libzyrax_fsr.so` es ELF64 y `libzyrax_fsr32.so` es ELF32 (por bytes, sin
    depender de `file`).
  - existen los dos manifiestos y los shaders.
  - `library_path` de cada manifiesto apunta a la librería correcta y los
    nombres de capa son distintos.
- CI `build-linux` ahora instala `g++-multilib`, construye con
  `--config src-tauri/tauri.linux32.conf.json --bundles deb` (la misma config
  que el release, antes usaba la 64-only) y corre `bun run verify:deb`.
- `release.yml` corre `bun run verify:deb` después de `tauri-action` en Linux.
- Verificado localmente con un `.deb` recién generado:
  `verify-deb: ok (64-bit + 32-bit layers, manifests and shaders present)`.

### 29. Tests de validación del attach — hecho

- Se extrajo de `attach_to_game` la lógica pura de validación a tres helpers
  (`normalize_upscaler`, `clamp_finite`, `normalize_overlay_position`), sin
  cambiar el comportamiento: upscaler trim + minúsculas, escala a `[1.0, 4.0]`,
  sharpness a `[0.0, 1.0]` con fallback ante NaN/∞, y posición de overlay
  desconocida → `bottom-left`.
- 5 tests nuevos en `runtime.rs` (total Rust: **17 → 22**): normalización de
  upscaler, clamping (incluye NaN e infinito), posiciones de overlay, defaults
  seguros y serialización camelCase/lowercase del estado.
- `cargo test`, `clippy -D warnings` (Linux y `x86_64-pc-windows-gnu`) y
  `fmt --check` OK.

### 30. Build e instalación reproducibles sin la capa 32-bit — hecho

- `vk-layer/build.sh` ahora **borra** `libzyrax_fsr32.so` y
  `VkLayer_zyrax_fsr32.json` cuando la 32-bit se salta (por
  `ZYRAX_BUILD_32=0` o por falta de toolchain). Antes quedaban de una corrida
  anterior y `tauri.linux32.conf.json` podía empaquetar una 32-bit vieja.
- `install_layer` (Rust) y `vk-layer/install.sh` ahora **eliminan** la 32-bit
  instalada cuando el build actual no incluye una (`remove_managed_32`), para
  que la instalación del usuario coincida exactamente con lo que se compiló.
- Test nuevo `removes_stale_32_bit_layer_only` (total Rust **23**): borra solo
  el par 32-bit, conserva 64-bit y archivos ajenos, y es idempotente.
- Verificado: build normal genera ambos; `ZYRAX_BUILD_32=0` elimina los
  artefactos 32-bit; el siguiente build normal los vuelve a generar.
  `install.sh` en un `XDG_DATA_HOME` temporal: instala ambos, limpia un par
  32-bit viejo al instalar solo 64, y `--uninstall` deja el directorio vacío.

### 31. Robustez del estado "activo" con stats malformadas — hecho

- Antes: `active = s.enabled && now_unix() - s.timestamp <= 3`. Con un
  `timestamp` extremo (`i64::MIN`/`i64::MAX`) la resta podía desbordar (panic
  en debug) y un timestamp futuro se trataba como inactivo.
- Ahora: helper `stats_are_active(now, stats)` con `saturating_sub` +
  `unsigned_abs`, que:
  - requiere `enabled` y `timestamp != 0`,
  - acepta una ventana de ±3 s (tolera pequeño skew de reloj),
  - nunca desborda ni entra en panic con valores extremos.
- Test nuevo `stats_are_active_only_when_recent_and_enabled` (total Rust
  **24**): cubre reciente, límite ±3/±4, deshabilitado, timestamp 0 y
  `i64::MIN`/`i64::MAX`.

### 32. Idioma del documento y esquema de color — hecho

- `index.html` declaraba `lang="es"` pero toda la UI está en inglés; ahora es
  `lang="en"`, que es lo correcto para lectores de pantalla y traducción.
- Se agregó `<meta name="color-scheme" content="dark">` porque la app es
  dark-only, para que los controles nativos y scrollbars no aparezcan claros.
- Verificado en `dist/index.html`: `lang="en"` y `color-scheme=dark`.

### 33. `HookState` alineado con el backend — hecho

- `src/api.ts` declaraba `HookState = "idle" | "active" | "hooked" | "failed" |
  "error"`, pero el enum Rust `HookState` se serializa como `idle`,
  `attaching`, `active`, `failed`. Faltaba `attaching` y sobraban `hooked` y
  `error`, lo que podía ocultar comparaciones inválidas.
- Corregido a `"idle" | "attaching" | "active" | "failed"`.
- `shouldPollLiveStats`, `shouldAutoAttachOnScan` y `shouldSyncOverlayProfile`
  ahora reciben `HookState` en vez de `string`, así TypeScript valida las
  llamadas desde `main.ts`. El test que usaba `"error"` pasó a `"attaching"`.
- `bun run typecheck` y los 27 tests OK.

### 34. Posición del overlay corregida y build más limpio — hecho

- **Bug real:** la posición del HUD estaba invertida verticalmente. En Vulkan
  `gl_FragCoord.y` crece hacia **abajo** (origen arriba-izquierda), pero
  `fsr_rcas.frag` mapeaba `pos=0` a `(margin, margin)` (arriba) mientras
  `write_layer_control` mapea `0 = bottom-left`. Resultado: "bottom-left"
  aparecía arriba-izquierda, "top-left" abajo, etc.
- Corregido el shader para que coincida con la convención del backend y del
  perfil por defecto: `0=bottom-left`, `1=top-left`, `2=bottom-right`,
  `3=top-right`, con comentario que documenta la convención.
- `build.sh` agrega `-Wno-missing-field-initializers`: los structs de Vulkan se
  inicializan con `{}` (el resto queda en cero), así que el warning de GCC era
  ruido. Ahora `layer.cpp` compila sin warnings propios (quedan solo los de
  `third_party/ffx_a.h`).
- **Validación visual real:** nuevo chequeo `[overlay]` en `smoke-test.sh`.
  `present-smoke.c` ahora setea el título y reporta su window id; el test
  captura la ventana con ImageMagick `import` y detecta los píxeles del HUD
  (verde/teal) con PIL, verificando para `overlay_pos=0..3` que el centroide cae
  en `left-bottom`, `left-top`, `right-bottom`, `right-top`. Tras cada cambio
  de posición espera 0.5 s y exige frames nuevos para no capturar la posición
  anterior.
- Resultado real, estable en 2 corridas:
  `ok: overlay pos=0..3` en las 4 esquinas.
- El chequeo se salta si faltan `DISPLAY`, `import` o `python3-pil`. El job
  advisory `layer-smoke` del CI ahora instala `libx11-dev`, `imagemagick` y
  `python3-pil` para ejercitarlo también ahí.
- Smoke test completo OK tras recompilar los shaders.

### 35. Detección de GPU en Windows corregida — hecho

- **Bug real:** `detect_gpus_windows` asumía que `wmic ... /format:csv`
  devolvía `Node,Name,AdapterRAM,DriverVersion`, pero WMIC emite las columnas
  en orden **alfabético** con `Node` primero:
  `Node,AdapterRAM,DriverVersion,Name`, y además antepone una línea en blanco.
  Con el parser anterior el "nombre" era el tamaño de VRAM y la VRAM se leía
  de la versión del driver, así que la lista de GPUs en Windows salía basura.
- Nuevo `parse_wmic_gpu_csv`: localiza `Name`, `AdapterRAM` y `DriverVersion`
  por encabezado (no por posición), ignora líneas vacías y tolera `\r\n`.
- `AdapterRAM` es de 32 bits: las GPUs de 4 GiB o más reportan `u32::MAX`.
  `adapter_ram_to_mb` trata ese centinela como desconocido (0) en vez de
  mostrar 4095 MB falsos.
- Fallback a `Get-CimInstance Win32_VideoController | ConvertTo-Json` porque
  WMIC está deprecado y ya no viene en Windows 11 reciente. `parse_cim_gpu_json`
  acepta tanto el objeto único como el array de `ConvertTo-Json`.
- 5 tests nuevos (total Rust **29**): orden por encabezado con salto inicial,
  columnas reordenadas, sin encabezado, JSON array/objeto y basura/filas vacías.
  Clippy Linux y Windows OK.

### 36. `activeProfileId` consistente entre backend y UI — hecho

- **Bug real:** el backend podía guardar `activeProfileId: null` aunque la UI
  usa el primer perfil como activo (`activeProfile()` cae a `profiles[0]`).
  `get_profiles` no fijaba un id por defecto, así que tras cualquier
  `save_profile` el backend devolvía `null`. Consecuencia visible: al borrar el
  perfil que la UI consideraba activo, `state.activeProfileId` era `null` y no
  se refrescaba el hotkey global, quedando registrado el atajo del perfil
  borrado.
- Nuevo `ensure_active_profile`: mantiene el invariante "el id activo apunta a
  un perfil existente, o es `None` solo si no hay perfiles". Se aplica en
  `get_profiles`, `save_profile`, `delete_profile` y `set_active_profile`.
- 3 tests nuevos (total Rust **32**): selecciona el primero, reemplaza un id
  colgante y limpia el id cuando no quedan perfiles.

### 37. Instalación de la capa atómica — hecho

- `copy_if_needed` usaba `fs::copy` directamente sobre el archivo instalado.
  Eso trunca y reescribe la `.so` en uso: un juego que tenga la capa mapeada
  puede recibir SIGBUS o leer código a medio escribir durante una
  actualización.
- Ahora copia a un temporal oculto en el mismo directorio y hace `rename`
  sobre el destino. El reemplazo es atómico, el inodo viejo sigue mapeado hasta
  que el juego termine, y un fallo a mitad de copia deja intacta la capa
  instalada. El temporal se borra si la copia o el rename fallan.
- Test nuevo `copy_replaces_atomically_and_leaves_no_temps`: verifica el
  reemplazo, que no queden temporales y que un fallo deje el destino intacto
  (total Rust **33**).

### 38. Coherencia del upscaler OFF y gestión de perfiles — hecho

- **Bug real:** la UI ofrecía `OFF` como upscaler y el README decía
  "FSR / Off", pero el backend rechaza todo lo que no sea FSR y
  `sanitize_profile` lo convertía de vuelta a `fsr`. Elegir OFF mostraba un
  toast de éxito y el perfil seguía en FSR.
- `src/main.ts`: se eliminó la tarjeta OFF; la vista **Upscaling** muestra solo
  FSR y una nota que aclara que para jugar a resolución nativa hay que
  desconectar el juego. El estado del dashboard sin upscaler muestra `NONE`
  en vez de `OFF` para no sugerir un modo inexistente.
- `src/main.ts`: el perfil recién creado pasa a ser el activo (antes quedaba
  en segundo plano), registra su hotkey y sincroniza el juego adjunto.
- `src/main.ts`: los perfiles ahora se renombran con un input inline
  (`data-action="rename-profile"`), con validación de nombre vacío y
  restauración del nombre anterior si falla el guardado. El nombre se escapa
  con `escapeAttr`.
- `src/lib.ts`: helper `cleanProfileName` (trim + tope de 48 caracteres) con 3
  tests nuevos. `bun test` pasa a **30**.
- `src-tauri/src/profiles.rs`: `sanitize_profile` también recorta espacios y
  limita el nombre a 48 caracteres (por `chars`, sin romper UTF-8). Test nuevo
  `sanitize_trims_and_caps_profile_names`; `cargo test` pasa a **34**.
- `README.md`: la feature de upscaling ya no promete OFF y el gestor de
  perfiles menciona renombrar.
- Verificado: `bun run lint`, `bun run typecheck`, `bun test` (30),
  `cargo test` (34), `clippy -D warnings`, `fmt --check`, `bun run build`,
  `bun run layer:build` y `bun run layer:smoke` (attach, cambio en vivo,
  detach, re-attach, teardown, ABI 64/32, upscale 32-bit y HUD en 4 esquinas)
  OK.

### 39. Fuentes de capa, estado vivo del overlay y foco en la UI — hecho

- **Bug real (instalación):** `find_layer32` incluía `managed_install_dir()` entre
  los directorios de búsqueda. Una capa 32-bit vieja ya instalada se encontraba a
  sí misma como "fuente", así que `install_layer` la copiaba sobre sí misma y la
  rama que debía borrarla (`remove_managed_32`) nunca se alcanzaba. Ahora
  `find_layer_in` recibe el directorio gestionado y lo omite, y
  `stale_managed_32` fuerza `updateAvailable` cuando hay una 32-bit vieja para
  que la limpieza sea alcanzable. Test
  `layer_sources_skip_the_managed_install_dir`.
- **Bug real (overlay):** con un juego adjunto, el hotkey cambia el overlay en
  vivo sin pasar por el perfil. Si el guardado del perfil fallaba, la vista
  Overlay seguía mostrando `p.overlayEnabled` y el toggle invertía ese valor
  viejo. Nuevo helper puro `liveOverlayEnabled` en `src/lib.ts` (el runtime manda
  mientras `state === "active"`), usado por el render y por el toggle; 2 tests
  nuevos.
- `applyOverlayToggle`: un fallo al persistir el perfil ya no se reporta como
  fallo del overlay (el cambio en vivo sí ocurrió); avisa con un toast aparte.
- Al borrar el perfil activo se llama a `scheduleRuntimeSync()` para que el juego
  adjunto no siga con la configuración del perfil borrado.
- **Bug real (foco):** `toast()` y los eventos `runtime-status` reconstruyen todo
  el DOM, borrando lo que el usuario estaba escribiendo en el nombre del perfil o
  el hotkey. `render()` ahora captura el elemento enfocado (acción, `id`/`pid`,
  valor y selección) y lo restaura después de `bindActions()`.
- Robustez frontend acumulada: `runAction` centraliza errores con toast,
  `persistActive` hace rollback, `attachToTarget` respeta `layerUnavailable()`,
  un fallo de binding ya no se reporta como attach fallido, `checkFrames` tolera
  timestamps futuros, `init` usa `Promise.allSettled` y Enter commitea el
  renombrado.
- **Flake del smoke visual:** las stats de la capa ahora incluyen `overlayPos`.
  El smoke espera a que la capa reporte la posición nueva, exige 2 presents más
  y reintenta la captura (XGetImage puede devolver un buffer anterior de una
  ventana Vulkan compuesta). Antes `pos=2` fallaba de forma intermitente.
- Verificado: `bun run lint`, `bun run typecheck`, `bun test` (32),
  `cargo test` (35), `cargo fmt --check`, `clippy -D warnings`,
  `bun run build`, `bun run layer:build` y `bun run layer:smoke` (3 corridas
  seguidas, HUD en las 4 esquinas) OK.

### 40. Sincronización al escanear, fallos de la capa y hotkey — hecho

- **Bug real (perfil activo vs juego adjunto):** con un juego ya adjunto, al
  pulsar SCAN GAMES el escaneo puede elegir otro perfil (el ligado al juego
  encontrado). La UI cambiaba `activeProfileId` pero el runtime seguía con la
  configuración del perfil anterior hasta que el usuario tocara un slider.
  Ahora, tras cambiar el perfil activo, se llama a `scheduleRuntimeSync()`; solo
  si el cambio se guardó y sin que un fallo al re-registrar el hotkey lo
  bloquee.
- **Bug real (fallos silenciosos de la capa):** `set_overlay_enabled` y
  `toggle_overlay` dejaban `overlay_enabled` en el valor nuevo aunque fallara la
  escritura del control file, y el frontend guardaba el perfil como si el
  overlay se hubiera aplicado. Ahora el backend revierte el flag y devuelve
  `Overlay toggle failed: ...`; `applyOverlayToggle` no persiste el perfil si el
  valor devuelto no coincide con el pedido.
- `detach_from_game` ya no descarta el error de la escritura: si no puede
  liberar la capa, mantiene el estado adjunto con `Could not detach: ...` para
  poder reintentar. DETACH y el auto-detach al cerrar el juego muestran ese
  mensaje en vez de afirmar que se desconectó.
- **Bug real (hotkey):** el campo hotkey registraba el acelerador global y
  después guardaba el perfil; si el guardado fallaba, el atajo quedaba
  registrado pero el perfil conservaba el viejo. Ahora se restaura el atajo
  anterior.
- `vk-layer/install.sh`: la ayuda de uso manual mostraba los defaults viejos
  `/tmp/zyrax_fsr_*`; ahora muestra `$XDG_RUNTIME_DIR/...`, igual que la capa y
  el README.
- Verificado: `bun run lint`, `bun run typecheck`, `bun test` (32),
  `cargo test` (35), `cargo fmt --check`, `clippy -D warnings`,
  `bun run build`, `cargo check --target x86_64-pc-windows-gnu` (rama no-Linux),
  `bun run layer:build` y `bun run layer:smoke` (HUD en las 4 esquinas) OK.

### 41. Consistencia de perfiles y stats muertas — hecho

- **`clear-game-binding`:** si fallaba el guardado, el perfil quedaba sin binding
  solo en memoria y la UI mostraba el cambio como aplicado. Ahora se restaura el
  valor anterior y se avisa del fallo.
- **`new-profile`:** si el perfil se guardaba pero fallaba `set_active_profile`,
  la UI nunca incorporaba el perfil recién creado (desaparecía hasta recargar).
  Ahora se publica el resultado del guardado antes de activar; si la activación
  falla, el perfil sigue visible, se registra el hotkey del perfil que quedó
  activo y se avisa.
- **Stats muertas en Settings:** la tarjeta mostraba el JSON de stats mientras
  `stats.enabled` fuera true, aunque el proceso ya no existiera (el archivo
  sobrevive al juego). Ahora solo muestra stats si `layer.active`; si hay un
  juego adjunto pero todavía no presenta, dice "Attached. Waiting for frames...";
  si no hay adjunto, "No active attachment".
- Verificado: `bun run lint`, `bun run typecheck`, `bun test` (41),
  `cargo test` (35), `cargo fmt --check`, `clippy -D warnings`, `bun run build`,
  `bun run layer:build` y `bun run layer:smoke` OK.

### 42. Auto-attach al iniciar un juego — hecho

- **Detección:** un watcher cada 5 s escanea juegos solo mientras no hay nada
  adjunto, la capa está instalada para juegos y la preferencia está activa. La
  primera pasada (al arrancar o al reactivar el toggle) solo registra los PIDs
  que ya estaban corriendo: no roba una partida abierta. Después, solo los PIDs
  nuevos con un perfil vinculado son candidatos.
- Si el perfil vinculado no es el activo, se activa (y se re-registra su hotkey)
  antes de adjuntar; si el usuario adjunta o desadjunta mientras tanto, se
  aborta.
- Un DETACH manual no se revierte: el PID sigue en el set conocido, así que el
  watcher no vuelve a adjuntarlo. Si el juego se reinicia cambia el PID y se
  vuelve a aplicar.
- Toggle **LAUNCH ATTACH** junto a **SCAN GAMES**, persistido en localStorage
  (`zyrax.autoAttachOnLaunch`, default ON). El toggle existente pasó a llamarse
  **SCAN ATTACH** para distinguirlos.
- Helpers puros nuevos en `src/lib.ts`: `profileForGame`, `findProfileMatch`,
  `shouldAutoAttachOnLaunch`; `scan` ahora usa `findProfileMatch`. 9 tests
  nuevos (`bun test`: 41).
- Verificado: `bun run lint`, `bun run typecheck`, `bun test` (41),
  `cargo test` (35), `cargo fmt --check`, `clippy -D warnings`,
  `bun run build`, `bun run layer:build` y `bun run layer:smoke` OK.

### 43. Hilos listados como juegos (attach a un TID) — hecho

- **Bug real encontrado en la verificación end-to-end del §42:** `sysinfo`
  enumera también los *tasks* de Linux (`/proc/[PID]/task`) y los devuelve en
  `processes()`, con el nombre del hilo (`WSI swapchain e`, `vkcube:disk$0`).
  `scan_games` los trataba como juegos y el attach usaba el TID. La capa compara
  el PID del control file contra `getpid()`, así que nunca activaba: la UI decía
  "attached" pero no había upscale ni stats. El bug ya existía para el flujo
  manual (SCAN GAMES → SELECT → ATTACH) y el watcher del §42 lo hacía más
  probable al elegir el primero por orden alfabético.
- **Fix:** helper `processes::is_main_process` (filtra `thread_kind().is_some()`)
  usado en `scan_games`, en `list_processes` y como validación defensiva en
  `attach_to_game` (si el PID es un hilo, falla con
  "Process N is a thread, not a process. Select the game itself.").
- Test nuevo `threads_are_not_main_processes` (Linux): lanza un hilo con nombre,
  refresca sysinfo y comprueba que el proceso principal pasa el filtro y el hilo
  no. `cargo test`: 36.
- **Verificación real end-to-end** (X real `DISPLAY=:1`, binario debug con
  assets embebidos): perfil con `gameExe=vkcube`, app arrancada primero,
  `vkcube` copiado a `.../steamapps/common/ZyraxFake/` lanzado 8 s después. El
  watcher lo adjuntó solo: control file `enabled=1 pid=<pid real>`, stats
  `presents=895, upscale=true, 939x500 <- 626x333, pid=<pid real>`. Antes del
  fix el control apuntaba a un TID y no había stats.
- Verificado: `bun run lint`, `bun run typecheck`, `bun test` (41),
  `cargo test` (36), `cargo fmt --check`, `clippy -D warnings`,
  `cargo check --target x86_64-pc-windows-gnu`, `bun run build`,
  `bun run layer:build` y `bun run layer:smoke` OK.

### 44. Instalador NSIS real cross-compilado — hecho (verificación local)

- **Toolchain:** `rustup target add x86_64-pc-windows-msvc`,
  `cargo install --locked cargo-xwin` (0.25.0), clang/lld/llvm-rc del sistema
  y NSIS 3.11 nativo extraído del paquete Debian (`nsis_3.11-1_amd64.deb` +
  `nsis-common_3.11-1_all.deb`, sin root). Tauri no hereda `NSISDIR`, así que
  `makensis` se invoca con un wrapper que lo exporta.
- **Build:** `bunx tauri build --runner cargo-xwin --target
  x86_64-pc-windows-msvc --bundles nsis` (el frontend y la capa Linux se
  reconstruyen en el `beforeBuildCommand`).
- **Resultado:** `src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/
  Zyrax_0.1.0_x64-setup.exe`, 1.899.956 bytes, SHA-256
  `aa17c63b8ebe8a35684ec8b1b567ac45d7a7873fc22d036bd65e62e3cb981720`,
  PE32 NSIS Unicode (LZMA). Contiene `zyrax.exe` (PE32+ x86-64 GUI,
  6.697.984 bytes) y `uninstall.exe`.
- **Instalación:** el instalador real intenta instalar WebView2 y en Wine falla
  (Wine no tiene WebView2 ni RpcSs). Con una variante
  `webviewInstallMode: skip` (solo para la prueba, vía `--config` temporal, sin
  tocar `tauri.conf.json`) se instala en silencio con exit 0 y crea
  `zyrax.exe`, `uninstall.exe` y el acceso del menú Inicio. En Windows real usa
  el bootstrapper de WebView2 (default de Tauri).
- **No firmado:** Tauri no firma en host no-Windows sin `sign_command`;
  SmartScreen puede avisar. El workflow de release de GitHub sigue siendo el
  camino para el artefacto oficial.
- **Pendiente:** confirmación visual de "NOT AVAILABLE" en un Windows real. El
  string está en el frontend empaquetado y el backend Windows devuelve
  `supported=false`, pero la ventana no se puede ver sin WebView2.

### 45. CI en Windows real + `layer-smoke` obligatorio — hecho

- **Commit/push:** todo lo pendiente (28 archivos, §39–§44) se commiteó en
  `c6b641e` y se pusheó a `origin/main` (repo público).
- **Windows en CI (`build-windows`):** el job ahora corre
  `bunx tauri build --bundles nsis` en `windows-latest`, sube el artefacto
  `zyrax-windows-nsis`, instala el NSIS en silencio (`/S`), lo lanza y captura
  una screenshot real de la pantalla (`windows-preview.png`). El script
  `scripts/windows-preview.ps1` cambia a la vista **Settings**, donde está la
  card del layer.
- **Confirmación visual:** la captura real de Windows muestra
  `VULKAN FSR LAYER — NOT AVAILABLE` y el texto
  `Windows DXGI is not implemented` (además del banner de plataforma). Antes se
  había capturado el Dashboard y confirmado que la app corre en Windows real con
  los toggles nuevos.
- **Artefactos oficiales:** run `49456212572` (commit `745b3f2`), instalador
  `Zyrax_0.1.0_x64-setup.exe` 1.802.935 bytes, SHA-256
  `701c1647fb359cd6de3badb5a291e6ea91379572896c0fd806e94f6cd2304ab3`
  (`windows-latest`, sin firmar porque no hay `sign_command`).
- **`layer-smoke` (advisory → obligatorio):** fallaba en el runner porque
  `VK_DRIVER_FILES` apuntaba a `/usr/share/vulkan/icd.d/lvp_icd.x86_64.json`,
  que en Ubuntu 24.04 no existe (el archivo es `lvp_icd.json`). Reproducido en
  Docker `ubuntu:24.04`: sin capa, `vkcube` ya fallaba con
  `vkEnumerateInstanceExtensionProperties failed to find the VK_KHR_surface`.
  Arreglado en `.github/workflows/ci.yml` resolviendo `lvp_icd*.json` en
  `$GITHUB_ENV`; en el run `50097820642` el job pasó verde (incluye upscale
  real, cambio en vivo, detach/re-attach, teardown y ABI 64/32; el presenter
  32-bit end-to-end se saltea en el runner porque faltan `libX11`/`libvulkan`
  i386, pero la capa 32-bit ya está validada localmente con `smoke-test.sh`).
  Se quitó `continue-on-error` y se renombró a `Layer smoke test`.
- **Verificado localmente:** `bun run lint` (27 archivos), `bun run typecheck`,
  `bun test` (41), `cargo test` (36), `cargo fmt --check`,
  `cargo clippy -D warnings`, `bun run build`, `bun run layer:build`,
  `bun run layer:smoke` y `git diff --check` OK; CI verde en los runs
  `49456212572` y `50097820642`.

### 46. Capa 32-bit validada con un juego comercial 32-bit — hecho

- **Juego:** Half-Life (Steam, `hl_linux` ELF 32-bit nativo), lanzado vía
  Steam/Flatpak. Half-Life usa OpenGL, así que se forzó Vulkan con Mesa Zink
  32-bit (`MESA_LOADER_DRIVER_OVERRIDE=zink`) sobre RADV (RX 6700 XT).
- **Carga de la capa:** dentro del sandbox de Flatpak Steam `~` es el home de
  la app (`~/.var/app/com.valvesoftware.Steam`) y el runtime fija
  `VK_IMPLICIT_LAYER_PATH`, por lo que la capa host no se ve. Para la prueba
  (temporal, `hl.sh` respaldado y restaurado) se copió `libzyrax_fsr32.so` +
  manifest al home del Flatpak y se sobrescribió `VK_IMPLICIT_LAYER_PATH` con
  esa carpeta + la del runtime. El loader la cargó (`Insert instance layer
  VK_LAYER_ZYRAX_fsr32`) y el juego la mapeó (`libzyrax_fsr32.so`).
- **PID namespace:** el juego dentro de pressure-vessel tiene otro PID (host
  `26952` → sandbox `3153`, visto en `NSpid`). El control file con el PID del
  sandbox activó la capa.
- **Resultados reales** (stats del layer en `~/.var/app/.../zyrax-hl/stats.json`):
  - attach: `enabled=true, presents=22, 1280x720 <- 853x480, upscale=true,
    scale=1.501, sharpness=0.6, pid=3153`.
  - cambio en vivo: `scale=2.0/sharpness=0.1` → `presents=3291,
    1280x720 <- 640x360, upscale=true`.
  - detach: `enabled=false, upscale=false`, el juego sigue vivo.
- **Limitación detectada (Flatpak Steam):** el app no maneja Flatpak Steam; con
  Steam nativo (no Flatpak) no hay problema. En Flatpak hacen falta (1) exponer
  la capa en su home con `VK_IMPLICIT_LAYER_PATH` y (2) que el control file use
  el PID del namespace (o que la capa compare contra `NSpid`). Documentado en
  README.
- **Limpieza:** `hl.sh` y `valve/config.cfg` restaurados desde backup, juego
  cerrado, `~/.var/app/com.valvesoftware.Steam/zyrax-hl` y temporales borrados.
- **Firma del instalador:** bloqueada hasta contar con un certificado de
  code-signing real (no hay secretos en GitHub ni certificado en la máquina);
  no se puede firmar de forma válida para SmartScreen sin uno. Se eligió el
  camino gratuito de SignPath Foundation para el repo MIT público; la solicitud
  en `signpath.org/apply` la tiene que hacer el titular (login GitHub, MFA,
  términos y GitHub App). Preparado en el repo: sección **Code signing policy**
  en README y en el cuerpo del release, con texto requerido, roles y privacidad
  (§47). Pendientes del lado del usuario: publicar un release (los `v1.0.0` a
  `v1.0.2` están en draft), aplicar a SignPath Foundation, crear proyecto y
  configs, aprobar y pasar los slugs/token.

### 47. Preparación de SignPath Foundation (política de code signing) — hecho lo del repo

- **Investigado:** SignPath Foundation no tiene API de postulación; el formulario
  está embebido en `signpath.org/apply` y requiere iniciar sesión con GitHub,
  aceptar términos/código de conducta, MFA y aprobación manual. No lo puede
  hacer un agente sin las credenciales del titular.
- **Condiciones verificadas:** licencia MIT y repo público cumplen; el repo
  tiene 0 estrellas/0 forks y los 3 releases existentes están en draft, así que
  conviene publicar un release antes de aplicar (SignPath exige que el proyecto
  ya esté publicado en la forma a firmar).
- **Agregado en el repo:** sección `## Code signing policy` en README con el
  texto exigido ("Free code signing provided by SignPath.io, certificate by
  SignPath Foundation"), roles (1Nahuel1 como committer/reviewer/approver) y
  política de privacidad, y referencia en el cuerpo del release de
  `.github/workflows/release.yml`. Los paquetes siguen sin firmar hasta la
  aprobación.
- **Plan de integración:** cuando SignPath asigne organización/proyecto/slugs y
  el token, firmar el `.exe` de la app y el instalador NSIS en dos pasos
  (SignPath no deep-signa NSIS): `tauri build --no-bundle` → firmar exe →
  reemplazar exe → `tauri bundle --bundles nsis` → firmar instalador → verificar
  `Get-AuthenticodeSignature` y publicar.

---

## Orden de trabajo y verificación

Después de cada fase:

```bash
cd /home/nahuel/Zyrax
git status --short
git diff --stat
bun run layer:build
bun run build
cargo test --manifest-path src-tauri/Cargo.toml
```

Al final de Fase 5 en adelante:

```bash
bun run lint
bun run typecheck
bun test
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

Prueba manual del HUD (si hay entorno Vulkan):

```bash
cd /home/nahuel/Zyrax
bun run layer:build
cd vk-layer && ./install.sh
ZYRAX_FSR_ENABLE=1 ZYRAX_FSR_OVERLAY=1 ZYRAX_FSR_DEBUG=1 vkcube
```

Control file de prueba:

```ini
version=1
enabled=1
pid=<pid de vkcube>
scale=1.5
sharpness=0.5
overlay=1
overlay_fps=1
overlay_scale=1
overlay_pos=3
frame_gen=0
```

Verificar HUD arriba a la derecha y cambios en caliente de `overlay_*`.

---

## Mensaje para la próxima sesión

Fase 7 + lotes 1 (robustez de la capa), 2 (ciclo de vida), 3 (UX), la
sincronización de semáforos, las rutas en `$XDG_RUNTIME_DIR`, el test real de
`detect_launcher`, el empaquetado Windows honesto (preview de UI), la limpieza
del token del remoto, `public/` trackeado, el fix del hotkey de overlay, el
fallback seguro fuera de `$XDG_RUNTIME_DIR`, la recuperación de mutexes
envenenados (más la limpieza de `tokio`), clippy en el CI de Windows, stats en
vivo, controles bloqueados en Windows preview, auto-attach al escanear,
smoke test de la capa, detección de juegos más precisa, capa 32-bit, lint de
frontend con Biome y smoke test de ciclo completo (cambio en vivo, detach,
re-attach y teardown limpio) completos y verificados (incluido el `.deb` con
ambas arquitecturas). La capa 32-bit quedó además validada end-to-end con un
presenter Vulkan 32-bit (`ok: 32-bit upscale engaged`). El smoke test quedó
cableado al CI en `layer-smoke` (Xvfb + lavapipe) y ya es **obligatorio**:
`lint`, `layer:build`, `build`, `bun test` (41), `cargo test` (36),
`clippy -D warnings` y `fmt --check` OK, `vkcube` real (build aislado) con
upscale, attach en caliente, detach y re-attach por control file, y
`cargo check`/`clippy` para Windows sin warnings. Todo está commiteado y
pusheado a `origin/main` (commit `9b2472a` y posteriores).

Copiar y pegar:

```text
Estoy en /home/nahuel/Zyrax. Leé ZYRAX_HANDOFF.md completo y revisá
`git status --short` y `git diff`. La Fase 7, la Fase 8 (coherencia de OFF y
perfiles), los lotes 1 (capa Vulkan), 2 (ciclo de vida), 3 (UX), la
sincronización de semáforos, las rutas en
$XDG_RUNTIME_DIR, el test real de detect_launcher, el empaquetado Windows como
preview de UI, la limpieza del token del remoto, `public/` trackeado, el fix
del hotkey de overlay, el fallback seguro fuera de `$XDG_RUNTIME_DIR`, la
recuperación de mutexes envenenados, las stats en vivo, el bloqueo de
controles en Windows preview, el auto-attach al escanear y al iniciar un juego,
y el smoke test de la capa están completos, commiteados y pusheados a
`origin/main`. El job `layer-smoke` del CI es obligatorio y está
verde en el runner (Xvfb + lavapipe, con el ICD `lvp_icd.json` de Ubuntu 24.04).
El job de Windows compila el NSIS nativo, lo instala y captura la UI real; la
captura confirma `VULKAN FSR LAYER — NOT AVAILABLE` y `Windows DXGI is not
implemented`. La detección de
juegos ahora compara componentes de ruta, clasifica Proton por prefix, filtra
los helpers del prefix y descarta los hilos (TIDs) que `sysinfo` lista como
procesos. La capa ahora también se compila e instala en 32-bit
cuando hay `g++-multilib`; está validada end-to-end con un presenter Vulkan
32-bit (upscale real y teardown limpio) y además con un juego comercial 32-bit
real (Half-Life 32-bit nativo, OpenGL→Vulkan vía Zink en RADV: attach
`1280x720 <- 853x480`, cambio en vivo a scale 2.0 `1280x720 <- 640x360` y
detach, §46). Flatpak Steam aísla la capa host y usa otro PID namespace; eso
está documentado como limitación (no afecta a Steam nativo). El `.deb` de
release se generó y se verificó que incluye las
dos arquitecturas; ahora `bun run verify:deb` lo chequea automáticamente en el
CI y en el release. El frontend ahora tiene lint con Biome (`bun run lint`),
integrado en `bun run check` y en el CI. El smoke test ahora también prueba
cambio de escala/sharpness en vivo, detach a passthrough, re-attach y teardown
limpio, no solo el attach inicial, y la variante 32-bit end-to-end.
La Fase 8 ya está hecha: la UI no ofrece OFF (solo FSR), el perfil nuevo queda
activo y los perfiles se pueden renombrar inline. El lote §39 arregló la fuente
de la capa 32-bit (se copiaba sobre sí misma), el estado vivo del overlay con un
juego adjunto, el foco al re-renderizar y el flake del smoke visual del HUD.
`bun test` 41 y `cargo test` 36. El lote §40 sincroniza el perfil activo con el
juego adjunto al escanear y deja de reportar éxito cuando falla la escritura del
control file (overlay y detach), además de restaurar el hotkey si falla el
guardado del perfil. El lote §41 corrige la consistencia al limpiar el binding de
un perfil, al crear un perfil que no llega a activarse y al mostrar stats de un
juego que ya no está adjunto. El lote §42 implementa el auto-attach al iniciar un
juego: watcher cada 5 s, solo PIDs nuevos con perfil vinculado, sin robar una
partida ya abierta ni revertir un DETACH manual. El lote §43 corrige el bug que
la verificación end-to-end del §42 destapó: `sysinfo` lista los hilos de Linux
como procesos y el attach usaba el TID, así que la capa nunca activaba (la UI
decía "attached" sin upscale ni stats). Ahora `scan_games`, `list_processes` y
`attach_to_game` filtran los hilos, y el auto-attach quedó verificado de punta a
punta con `vkcube` (control file con el PID real y stats de upscale reales).
El instalador NSIS real se generó localmente por cross-build (§44) y además lo
genera, instala y ejecuta el CI en `windows-latest` (§45). La confirmación
visual de "NOT AVAILABLE" ya está hecha en Windows real vía CI. La capa 32-bit
quedó validada con un juego comercial 32-bit (§46). Lo único
opcional pendiente es firmar el instalador si se distribuye (configurar
`sign_command` con un certificado de code-signing real; no hay certificado ni
secretos disponibles en la máquina/GitHub).
El PAT clásico (`ghp_`) que estaba en `.git/config` ya fue revocado con la API
de revocación de credenciales (`POST /credentials/revoke`, HTTP 202) y
verificado: el token devuelve 401. Ya no está en el repo local, el remoto no lo
tiene, `~/.git-credentials` está vacío y git autentica con el helper de `gh`
(keyring).
Las ramas cfg no-Linux ya pasan `cargo check` y `cargo clippy -D warnings` para
`x86_64-pc-windows-gnu`. El NSIS real se generó por cross-build (§44) y el CI
de Windows lo genera, instala y captura la UI con "NOT AVAILABLE" (§45). El job
`layer-smoke` es obligatorio y verde. La capa 32-bit se validó con Half-Life
como juego comercial 32-bit (§46). Queda opcional firmar el instalador si hay
certificado.
La capa instalada en ~/.local/share/vulkan/implicit_layer.d/ ya se actualizó a
los binarios nuevos y se verificó en 64-bit y 32-bit con la copia instalada
(upscale real). Si reconstruís la capa, reinstalala desde la app. No toques
/home/nahuel/Proyectos/Zyrax. No hagas commit salvo pedido explícito. Verificá
con `bun run typecheck`, `bun test`, `cargo fmt --check`,
`cargo clippy -D warnings`, `cargo test`, `bun run layer:build`,
`bun run layer:smoke` y `bun run build`, y pegá la salida real.
```

Cuando termines una fase, actualizá este archivo: marcá lo hecho, lo pendiente y
la próxima fase. Así cada sesión arranca sin arrastrar contexto.
