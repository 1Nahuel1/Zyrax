#!/usr/bin/env bash
# Build the Zyrax Vulkan implicit layer (Linux).
#
# Builds the 64-bit layer always and the 32-bit layer when a multilib C++
# toolchain is available. Set ZYRAX_BUILD_32=0 to skip the 32-bit build.
set -euo pipefail
cd "$(dirname "$0")"

OUT=build
mkdir -p "$OUT"

GLSLANG=${GLSLANG:-glslangValidator}
CXX=${CXX:-g++}
# -Bsymbolic-functions keeps internal calls to our own vulkan entry points
# (vkGetInstanceProcAddr et al.) from being preempted by the loader's global
# symbols. Without it the 32-bit loader recursed into vkCreateInstance.
CXXFLAGS=(-O2 -std=c++17 -fPIC -shared -Wl,-Bsymbolic-functions -Wall -Wextra -Wno-unused-function -Wno-missing-field-initializers)

echo "[1/5] compiling FSR shaders"
compile_shader() {
  local src="$1" name="$2"
  "$GLSLANG" -V -Ithird_party "shaders/$src" -o "$OUT/$name.spv" >/dev/null
  spirv-val "$OUT/$name.spv"
  ( cd "$OUT" && xxd -i "$name.spv" > "$name.h" )
  echo "      -> $name.spv"
}

compile_shader fsr_easu.frag fsr_easu_frag
compile_shader fsr_rcas.frag fsr_rcas_frag
compile_shader rcas.vert rcas_vert

echo "[2/5] compiling layer (64-bit)"
"$CXX" "${CXXFLAGS[@]}" -I"$OUT" -Ithird_party \
  -o "$OUT/libzyrax_fsr.so" \
  src/layer.cpp -ldl

echo "[3/5] compiling layer (32-bit)"
build32=0
if [ "${ZYRAX_BUILD_32:-auto}" = "0" ]; then
  rm -f "$OUT/libzyrax_fsr32.so" "$OUT/VkLayer_zyrax_fsr32.json"
  echo "      -> skipped (ZYRAX_BUILD_32=0)"
elif printf 'int main(void){return 0;}\n' | "$CXX" -m32 -x c++ - -o "$OUT/.probe32" >/dev/null 2>&1; then
  rm -f "$OUT/.probe32"
  "$CXX" "${CXXFLAGS[@]}" -m32 -I"$OUT" -Ithird_party \
    -o "$OUT/libzyrax_fsr32.so" \
    src/layer.cpp -ldl
  sed 's/"VK_LAYER_ZYRAX_fsr"/"VK_LAYER_ZYRAX_fsr32"/; s#"./libzyrax_fsr.so"#"./libzyrax_fsr32.so"#' \
    VkLayer_zyrax_fsr.json > "$OUT/VkLayer_zyrax_fsr32.json"
  build32=1
  echo "      -> $OUT/libzyrax_fsr32.so"
else
  rm -f "$OUT/.probe32"
  # Drop a stale 32-bit layer from a previous build so it cannot be bundled by
  # mistake when this run cannot produce a fresh one.
  rm -f "$OUT/libzyrax_fsr32.so" "$OUT/VkLayer_zyrax_fsr32.json"
  echo "      -> skipped: install g++-multilib to build the 32-bit layer"
fi

echo "[4/5] copying manifest"
cp VkLayer_zyrax_fsr.json "$OUT/"

echo "[5/5] done"
echo "      -> $OUT/libzyrax_fsr.so"
if [ "$build32" = "1" ]; then
  echo "      -> $OUT/libzyrax_fsr32.so"
fi
