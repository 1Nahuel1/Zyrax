#!/usr/bin/env bash
# End-to-end smoke test for the Zyrax Vulkan layer.
#
# Builds the layer if needed, loads it through an isolated manifest, runs
# vkcube, attaches through the control file, applies a live scale/sharpness
# change, detaches back to passthrough and re-attaches, validating the stats
# JSON at each step. Skips cleanly when vkcube/python3 or a display is
# unavailable.
set -euo pipefail
cd "$(dirname "$0")"

if [[ ! -f build/libzyrax_fsr.so || ! -f build/VkLayer_zyrax_fsr.json ]]; then
  ./build.sh
fi

if ! command -v vkcube >/dev/null 2>&1; then
  echo "skip: vkcube is not installed (package vulkan-tools)"
  exit 0
fi
if ! command -v python3 >/dev/null 2>&1; then
  echo "skip: python3 is not installed"
  exit 0
fi
# Prefer X11/XCB when available: Wayland compositors may throttle an
# unfocused vkcube window and make the test flaky. Override with
# ZYRAX_SMOKE_WSI=wayland to exercise the Wayland path.
wsi="${ZYRAX_SMOKE_WSI:-}"
if [[ -z "$wsi" ]]; then
  if [[ -n "${DISPLAY:-}" ]]; then
    wsi="xcb"
  else
    wsi="wayland"
  fi
fi
case "$wsi" in
  xcb | xlib)
    if [[ -z "${DISPLAY:-}" ]]; then
      echo "skip: ZYRAX_SMOKE_WSI=$wsi but DISPLAY is not set"
      exit 0
    fi
    ;;
  wayland)
    if [[ -z "${WAYLAND_DISPLAY:-}" ]]; then
      echo "skip: ZYRAX_SMOKE_WSI=wayland but WAYLAND_DISPLAY is not set"
      exit 0
    fi
    ;;
  *)
    echo "invalid ZYRAX_SMOKE_WSI=$wsi (use xcb, xlib or wayland)"
    exit 2
    ;;
esac

# Older vkcube builds (for example Ubuntu 24.04's vulkan-tools) do not accept
# --wsi and default to XCB under X11. Only pass it when the binary knows it.
# `vkcube --help` exits non-zero, so capture its output instead of piping it
# (the script runs with pipefail).
vkcube_help="$(vkcube --help 2>&1 || true)"
vkcube_wsi_args=()
if [[ "$vkcube_help" == *"--wsi"* ]]; then
  vkcube_wsi_args=(--wsi "$wsi")
fi

work="$(mktemp -d "${TMPDIR:-/tmp}/zyrax-smoke.XXXXXX")"
vkcube_pid=""

cleanup() {
  if [[ -n "$vkcube_pid" ]]; then
    kill "$vkcube_pid" 2>/dev/null || true
    wait "$vkcube_pid" 2>/dev/null || true
  fi
  rm -rf "$work"
}
trap cleanup EXIT

# Isolated manifest: unique layer name and an absolute library path.
sed 's/"VK_LAYER_ZYRAX_fsr"/"VK_LAYER_ZYRAX_fsr_smoke"/; s#"./libzyrax_fsr.so"#"'$PWD'/build/libzyrax_fsr.so"#' \
  build/VkLayer_zyrax_fsr.json > "$work/VkLayer_zyrax_fsr_smoke.json"

stats="$work/stats.json"
control="$work/control"

# Write the control file atomically (temp + rename), like the app does, so the
# layer never reads a half-written file.
write_control_at() {
  local control_path="$1" pid="$2" enabled="$3" scale="$4" sharpness="$5"
  local tmp="$control_path.tmp"
  printf 'version=1\nenabled=%s\npid=%s\nscale=%s\nsharpness=%s\noverlay=0\noverlay_fps=1\noverlay_scale=1\noverlay_pos=0\nframe_gen=0\n' \
    "$enabled" "$pid" "$scale" "$sharpness" > "$tmp"
  mv -f "$tmp" "$control_path"
}
write_control() { write_control_at "$control" "$vkcube_pid" "$1" "$2" "$3"; }

# Poll a stats file until the given Python predicate succeeds.
wait_stats_at() {
  local label="$1" predicate="$2" stats_path="$3" pid="$4" log="$5"
  local deadline=$((SECONDS + 10))
  while ((SECONDS < deadline)); do
    if [[ -s "$stats_path" ]] && python3 -c "$predicate" "$stats_path" 2>/dev/null; then
      return 0
    fi
    if ! kill -0 "$pid" 2>/dev/null; then
      echo "FAIL: process $pid exited while waiting for $label"
      cat "$log"
      exit 1
    fi
    sleep 0.2
  done
  echo "FAIL: timed out waiting for $label"
  [[ -s "$stats_path" ]] && cat "$stats_path"
  exit 1
}
wait_stats() { wait_stats_at "$1" "$2" "$stats" "$vkcube_pid" "$work/vkcube.log"; }

VK_LOADER_LAYERS_DISABLE=VK_LAYER_ZYRAX_fsr \
VK_LAYER_PATH="$work" \
VK_INSTANCE_LAYERS=VK_LAYER_ZYRAX_fsr_smoke \
ZYRAX_FSR_STATS="$stats" \
ZYRAX_FSR_CONTROL="$control" \
ZYRAX_FSR_DEBUG=1 \
vkcube "${vkcube_wsi_args[@]}" --width 640 --height 480 --c 3000 > "$work/vkcube.log" 2>&1 &
vkcube_pid=$!

# vkcube needs a moment to create its swapchain before we can attach.
sleep 1
if ! kill -0 "$vkcube_pid" 2>/dev/null; then
  echo "FAIL: vkcube exited before attaching"
  cat "$work/vkcube.log"
  exit 1
fi
write_control 1 1.5 0.6

wait_stats "attach" '
import json, sys
s = json.load(open(sys.argv[1]))
sys.exit(0 if s.get("enabled") and s.get("presents", 0) > 0 else 1)
'

python3 - "$stats" <<'PY'
import json
import sys

stats = json.load(open(sys.argv[1]))
assert stats["enabled"] is True, stats
assert stats["presents"] > 0, stats
assert stats["upscale"] is True, stats
assert stats["renderWidth"] < stats["width"], stats
assert stats["renderHeight"] < stats["height"], stats
print(
    "ok: {presents} presents, {width}x{height} <- {renderWidth}x{renderHeight}".format(
        **stats
    )
)
PY

echo "ok: 64-bit upscale verified"

# Live change: raise the scale and drop sharpness while vkcube keeps running.
# The layer polls the control file and recreates the swapchain in place.
echo "[live] changing scale to 2.0 and sharpness to 0.1"
write_control 1 2.0 0.1
wait_stats "live scale/sharpness change" '
import json, sys
s = json.load(open(sys.argv[1]))
ok = (
    s.get("enabled")
    and s.get("upscale")
    and abs(s.get("scale", 0.0) - 2.0) < 0.05
    and abs(s.get("sharpness", 0.0) - 0.1) < 0.01
)
sys.exit(0 if ok else 1)
'
python3 - "$stats" <<'PY'
import json
import sys

stats = json.load(open(sys.argv[1]))
ratio = stats["width"] / stats["renderWidth"]
assert abs(ratio - 2.0) < 0.05, stats
assert abs(stats["sharpness"] - 0.1) < 0.01, stats
print("ok: live change applied ({}x{} <- {}x{}, scale {:.2f})".format(
    stats["width"], stats["height"], stats["renderWidth"], stats["renderHeight"], ratio
))
PY

# Detach: the layer must fall back to passthrough without killing the app.
echo "[detach] disabling the layer"
write_control 0 2.0 0.1
wait_stats "detach to passthrough" '
import json, sys
s = json.load(open(sys.argv[1]))
sys.exit(0 if not s.get("enabled") and not s.get("upscale") else 1)
'
echo "ok: detach returned to passthrough"

# Re-attach after detach to prove the cycle is repeatable.
echo "[re-attach] enabling the layer again"
write_control 1 1.5 0.5
wait_stats "re-attach" '
import json, sys
s = json.load(open(sys.argv[1]))
ok = (
    s.get("enabled")
    and s.get("upscale")
    and abs(s.get("scale", 0.0) - 1.5) < 0.05
    and abs(s.get("sharpness", 0.0) - 0.5) < 0.01
)
sys.exit(0 if ok else 1)
'
echo "ok: re-attach works"

# Clean teardown: run a short-lived instance that destroys its swapchain,
# device and instance on its own and require exit code 0, so a crash during
# teardown is caught (the long-running vkcube above is killed instead).
echo "[shutdown] verifying clean teardown"
kill "$vkcube_pid" 2>/dev/null || true
wait "$vkcube_pid" 2>/dev/null || true
vkcube_pid=""
shutdown_status=0
VK_LOADER_LAYERS_DISABLE=VK_LAYER_ZYRAX_fsr \
VK_LAYER_PATH="$work" \
VK_INSTANCE_LAYERS=VK_LAYER_ZYRAX_fsr_smoke \
timeout 60 vkcube "${vkcube_wsi_args[@]}" --width 320 --height 240 --c 30 \
  > "$work/shutdown.log" 2>&1 || shutdown_status=$?
if [[ "$shutdown_status" -ne 0 ]]; then
  echo "FAIL: vkcube did not exit cleanly (status $shutdown_status)"
  cat "$work/shutdown.log"
  exit 1
fi
echo "ok: clean teardown"

# ABI checks: load each built library directly and verify loader negotiation.
abi_check() {
  local lib="$1" out="$2"
  shift 2
  "${CC:-cc}" "$@" -O2 -o "$out" abi-check.c -ldl >/dev/null 2>&1 || return 1
  "$out" "$lib"
}

echo "[abi] checking 64-bit layer"
if ! abi_check "$PWD/build/libzyrax_fsr.so" "$work/abi64"; then
  echo "FAIL: 64-bit ABI check failed"
  exit 1
fi

if [[ -f build/libzyrax_fsr32.so ]]; then
  echo "[abi] checking 32-bit layer"
  if ! printf 'int main(void){return 0;}\n' | "${CC:-cc}" -m32 -x c - -o "$work/probe32" >/dev/null 2>&1; then
    echo "skip: no 32-bit C toolchain (install g++-multilib)"
  elif ! abi_check "$PWD/build/libzyrax_fsr32.so" "$work/abi32" -m32; then
    echo "FAIL: 32-bit ABI check failed"
    exit 1
  fi
else
  echo "skip: 32-bit layer not built (install g++-multilib)"
fi

# End-to-end 32-bit check: build a tiny presenter (X11 + swapchain) and run it
# with the 32-bit layer, verifying that the upscale actually engages.
echo "[32-bit] checking end-to-end present"
if [[ ! -f build/libzyrax_fsr32.so ]]; then
  echo "skip: 32-bit layer not built (install g++-multilib)"
elif [[ -z "${DISPLAY:-}" ]]; then
  echo "skip: 32-bit presenter needs X11 (DISPLAY not set)"
elif ! printf 'int main(void){return 0;}\n' | "${CXX:-c++}" -m32 -x c++ - -o "$work/probe32" >/dev/null 2>&1; then
  echo "skip: no 32-bit C++ toolchain (install g++-multilib)"
elif ! "${CXX:-c++}" -m32 -O2 -o "$work/present32" present-smoke.c -lX11 -lvulkan >"$work/build32.log" 2>&1; then
  echo "skip: cannot link a 32-bit presenter (need 32-bit libX11 and libvulkan)"
else
  sed 's/"VK_LAYER_ZYRAX_fsr"/"VK_LAYER_ZYRAX_fsr32_smoke"/; s#"./libzyrax_fsr.so"#"'$PWD'/build/libzyrax_fsr32.so"#' \
    build/VkLayer_zyrax_fsr.json > "$work/VkLayer_zyrax_fsr32_smoke.json"
  stats32="$work/stats32.json"
  control32="$work/control32"
  DISPLAY="$DISPLAY" VK_LOADER_LAYERS_DISABLE=VK_LAYER_ZYRAX_fsr \
    VK_LAYER_PATH="$work" VK_INSTANCE_LAYERS=VK_LAYER_ZYRAX_fsr32_smoke \
    ZYRAX_FSR_STATS="$stats32" ZYRAX_FSR_CONTROL="$control32" ZYRAX_FSR_DEBUG=1 \
    "$work/present32" 0 > "$work/present32.log" 2>&1 &
  pid32=$!
  vkcube_pid="$pid32"
  sleep 1
  if ! kill -0 "$pid32" 2>/dev/null; then
    echo "FAIL: 32-bit presenter exited before attaching"
    cat "$work/present32.log"
    exit 1
  fi
  write_control_at "$control32" "$pid32" 1 1.5 0.6
  wait_stats_at "32-bit attach" '
import json, sys
s = json.load(open(sys.argv[1]))
sys.exit(0 if s.get("enabled") and s.get("upscale") and s.get("presents", 0) > 0 else 1)
' "$stats32" "$pid32" "$work/present32.log"
  python3 - "$stats32" <<'PY'
import json
import sys

s = json.load(open(sys.argv[1]))
assert s["enabled"] is True, s
assert s["upscale"] is True, s
assert s["presents"] > 0, s
assert s["renderWidth"] < s["width"], s
assert s["renderHeight"] < s["height"], s
print(
    "ok: 32-bit upscale engaged ({}x{} <- {}x{}, {} presents)".format(
        s["width"], s["height"], s["renderWidth"], s["renderHeight"], s["presents"]
    )
)
PY
  kill "$pid32" 2>/dev/null || true
  wait "$pid32" 2>/dev/null || true
  vkcube_pid=""

  echo "[32-bit] checking clean teardown"
  clean_status=0
  DISPLAY="$DISPLAY" VK_LOADER_LAYERS_DISABLE=VK_LAYER_ZYRAX_fsr \
    VK_LAYER_PATH="$work" VK_INSTANCE_LAYERS=VK_LAYER_ZYRAX_fsr32_smoke \
    timeout 60 "$work/present32" 30 > "$work/present32-exit.log" 2>&1 || clean_status=$?
  if [[ "$clean_status" -ne 0 ]]; then
    echo "FAIL: 32-bit presenter did not exit cleanly (status $clean_status)"
    cat "$work/present32-exit.log"
    exit 1
  fi
  echo "ok: 32-bit clean teardown"
fi

# Optional visual check: capture the HUD with ImageMagick and verify that each
# overlay_pos value lands in the corner the app labels it with. This catches
# orientation bugs that the JSON stats cannot show (gl_FragCoord.y grows down).
echo "[overlay] checking HUD position"
if [[ ! -f build/libzyrax_fsr.so ]]; then
  echo "skip: 64-bit layer not built"
elif [[ -z "${DISPLAY:-}" ]]; then
  echo "skip: overlay visual check needs X11 (DISPLAY not set)"
elif ! command -v import >/dev/null 2>&1; then
  echo "skip: overlay visual check needs ImageMagick (import)"
elif ! python3 -c 'import PIL' >/dev/null 2>&1; then
  echo "skip: overlay visual check needs python3-pil"
elif ! "${CXX:-c++}" -O2 -o "$work/present64" present-smoke.c -lX11 -lvulkan >"$work/build64.log" 2>&1; then
  echo "skip: cannot build the 64-bit presenter"
else
  sed 's/"VK_LAYER_ZYRAX_fsr"/"VK_LAYER_ZYRAX_fsr_vis"/; s#"./libzyrax_fsr.so"#"'"$PWD"'/build/libzyrax_fsr.so"#' \
    build/VkLayer_zyrax_fsr.json > "$work/VkLayer_zyrax_fsr_vis.json"
  vis_stats="$work/vis-stats.json"
  vis_control="$work/vis-control"
  DISPLAY="$DISPLAY" VK_LOADER_LAYERS_DISABLE=VK_LAYER_ZYRAX_fsr \
    VK_LAYER_PATH="$work" VK_INSTANCE_LAYERS=VK_LAYER_ZYRAX_fsr_vis \
    ZYRAX_FSR_STATS="$vis_stats" ZYRAX_FSR_CONTROL="$vis_control" \
    "$work/present64" 0 > "$work/present64.log" 2>&1 &
  vis_pid=$!
  winid=""
  for _ in $(seq 1 50); do
    winid=$(grep -o 'window=0x[0-9a-f]*' "$work/present64.log" 2>/dev/null | head -1 | cut -d= -f2 || true)
    [[ -n "$winid" ]] && break
    if ! kill -0 "$vis_pid" 2>/dev/null; then break; fi
    sleep 0.2
  done
  if [[ -z "$winid" ]]; then
    echo "FAIL: presenter did not report a window id"
    cat "$work/present64.log"
    kill "$vis_pid" 2>/dev/null || true
    exit 1
  fi
  pos_expected=(left-bottom left-top right-bottom right-top)
  for vis_pos in 0 1 2 3; do
    # Write the control file with the HUD visible in the requested corner.
    printf 'version=1\nenabled=1\npid=%s\nscale=1.5\nsharpness=0.5\noverlay=1\noverlay_fps=1\noverlay_scale=1\noverlay_pos=%s\nframe_gen=0\n' \
      "$vis_pid" "$vis_pos" > "$vis_control.tmp"
    mv -f "$vis_control.tmp" "$vis_control"
    # Wait until the layer reports the new position before sampling anything:
    # the screenshot must not capture the previous corner simply because the
    # control file had not been polled yet.
    wait_stats_at "overlay pos $vis_pos applied" "
import json, sys
s = json.load(open(sys.argv[1]))
sys.exit(0 if s.get('overlayPos') == $vis_pos else 1)
" "$vis_stats" "$vis_pid" "$work/present64.log"
    base_presents=$(python3 -c 'import json,sys
try:
    print(json.load(open(sys.argv[1])).get("presents", 0))
except Exception:
    print(0)' "$vis_stats" 2>/dev/null || echo 0)
    wait_stats_at "overlay pos $vis_pos" "
import json, sys
s = json.load(open(sys.argv[1]))
sys.exit(0 if s.get('overlayPos') == $vis_pos and s.get('enabled') and s.get('upscale') and s.get('presents', 0) >= $((base_presents + 2)) else 1)
" "$vis_stats" "$vis_pid" "$work/present64.log"
    # XGetImage (what ImageMagick's import uses) can return a previously
    # presented buffer for a composited Vulkan window, so retry until the fresh
    # frame shows up. A genuinely misplaced HUD never converges and still
    # fails after the loop.
    expected="${pos_expected[$vis_pos]}"
    observed=""
    matched=0
    for _ in $(seq 1 20); do
      DISPLAY="$DISPLAY" import -window "$winid" "$work/overlay-$vis_pos.png" 2>/dev/null || {
        echo "FAIL: could not capture the window"
        kill "$vis_pid" 2>/dev/null || true
        exit 1
      }
      if observed=$(python3 - "$work/overlay-$vis_pos.png" "$vis_pos" <<'PY'
import sys
from PIL import Image

path, pos = sys.argv[1], int(sys.argv[2])
im = Image.open(path).convert("RGB")
w, h = im.size
px = im.load()
xs, ys = [], []
for y in range(h):
    for x in range(w):
        r, g, b = px[x, y]
        if g > 140 and b > 80 and r < 120:
            xs.append(x)
            ys.append(y)
if not xs:
    print("none")
    sys.exit(1)
cx = sum(xs) / len(xs)
cy = sum(ys) / len(ys)
quad = ("left" if cx < w / 2 else "right") + "-" + ("top" if cy < h / 2 else "bottom")
expected = {0: "left-bottom", 1: "left-top", 2: "right-bottom", 3: "right-top"}[pos]
print(quad)
sys.exit(0 if quad == expected else 1)
PY
      ); then
        matched=1
        break
      fi
      sleep 0.2
    done
    if [[ "$matched" -ne 1 ]]; then
      echo "FAIL: pos=$vis_pos: HUD in ${observed:-none}, expected $expected"
      kill "$vis_pid" 2>/dev/null || true
      exit 1
    fi
    echo "ok: overlay pos=$vis_pos in $observed"
  done
  kill "$vis_pid" 2>/dev/null || true
  wait "$vis_pid" 2>/dev/null || true
fi

echo "layer smoke test passed"

