#!/usr/bin/env bun
// Verify that the packaged Linux .deb contains the Vulkan layer for both
// architectures (64-bit and 32-bit), its manifests and the shader sources.
//
// Usage: bun scripts/verify-deb.mjs [path/to/file.deb]
// Defaults to the newest .deb under src-tauri/target/release/bundle/deb.
//
// Uses `dpkg-deb -x` when available and falls back to `ar` + `tar`, so it also
// works on machines without dpkg (like the development container).
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const root = path.resolve(import.meta.dir, "..");
const bundleDir = path.join(root, "src-tauri/target/release/bundle/deb");

function fail(message) {
  console.error(`verify-deb: ${message}`);
  process.exit(1);
}

function findDeb() {
  const explicit = process.argv[2];
  if (explicit) return path.resolve(explicit);
  if (!fs.existsSync(bundleDir)) fail(`bundle directory not found: ${bundleDir}`);
  const debs = fs
    .readdirSync(bundleDir)
    .filter((name) => name.endsWith(".deb"))
    .map((name) => path.join(bundleDir, name));
  if (debs.length === 0) fail(`no .deb files in ${bundleDir}`);
  debs.sort((a, b) => fs.statSync(b).mtimeMs - fs.statSync(a).mtimeMs);
  return debs[0];
}

function hasCommand(name) {
  try {
    execFileSync(name, ["--version"], { stdio: "ignore" });
    return true;
  } catch {
    return false;
  }
}

function extractDeb(deb, dest) {
  if (hasCommand("dpkg-deb")) {
    execFileSync("dpkg-deb", ["-x", deb, dest], { stdio: "inherit" });
    return;
  }
  const arDir = path.join(dest, ".ar");
  fs.mkdirSync(arDir, { recursive: true });
  execFileSync("ar", ["x", deb], { cwd: arDir, stdio: "inherit" });
  const dataMember = fs
    .readdirSync(arDir)
    .find((name) => name.startsWith("data.tar"));
  if (!dataMember) fail("no data.tar member in the .deb");
  execFileSync("tar", ["-xf", path.join(arDir, dataMember), "-C", dest], {
    stdio: "inherit",
  });
}

function elfClass(file) {
  const fd = fs.openSync(file, "r");
  const header = Buffer.alloc(5);
  try {
    fs.readSync(fd, header, 0, 5, 0);
  } finally {
    fs.closeSync(fd);
  }
  if (header[0] !== 0x7f || header[1] !== 0x45 || header[2] !== 0x4c || header[3] !== 0x46) {
    fail(`${file} is not an ELF file`);
  }
  return header[4]; // 1 = ELFCLASS32, 2 = ELFCLASS64
}

const deb = findDeb();
if (!fs.existsSync(deb)) fail(`file not found: ${deb}`);
console.log(`verify-deb: inspecting ${deb}`);

const work = fs.mkdtempSync(path.join(os.tmpdir(), "zyrax-deb-"));
try {
  extractDeb(deb, work);
  const layerDir = path.join(work, "usr/lib/Zyrax/vk-layer");
  const required = {
    "libzyrax_fsr.so": 2,
    "libzyrax_fsr32.so": 1,
    "VkLayer_zyrax_fsr.json": null,
    "VkLayer_zyrax_fsr32.json": null,
    "shaders/fsr_easu.frag": null,
    "shaders/fsr_rcas.frag": null,
    "shaders/rcas.vert": null,
  };

  for (const [relative, elfClassExpected] of Object.entries(required)) {
    const file = path.join(layerDir, relative);
    if (!fs.existsSync(file)) fail(`missing in package: usr/lib/Zyrax/vk-layer/${relative}`);
    if (elfClassExpected !== null) {
      const actual = elfClass(file);
      if (actual !== elfClassExpected) {
        fail(
          `${relative} has ELF class ${actual}, expected ${elfClassExpected} ` +
            `(${elfClassExpected === 2 ? "64-bit" : "32-bit"})`,
        );
      }
    }
  }

  // The manifests must point at the matching library and use distinct names.
  const manifest64 = JSON.parse(
    fs.readFileSync(path.join(layerDir, "VkLayer_zyrax_fsr.json"), "utf8"),
  );
  const manifest32 = JSON.parse(
    fs.readFileSync(path.join(layerDir, "VkLayer_zyrax_fsr32.json"), "utf8"),
  );
  if (manifest64.layer.library_path !== "./libzyrax_fsr.so") {
    fail(`64-bit manifest library_path is ${manifest64.layer.library_path}`);
  }
  if (manifest32.layer.library_path !== "./libzyrax_fsr32.so") {
    fail(`32-bit manifest library_path is ${manifest32.layer.library_path}`);
  }
  if (manifest64.layer.name === manifest32.layer.name) {
    fail("64-bit and 32-bit manifests must use different layer names");
  }

  console.log("verify-deb: ok (64-bit + 32-bit layers, manifests and shaders present)");
} finally {
  fs.rmSync(work, { recursive: true, force: true });
}
