/* Export only formatted, tracked public Rust source; no compiler or machine logs. */
"use strict";
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const zlib = require("node:zlib");
const { spawnSync } = require("node:child_process");

const source = process.cwd();
const env = { ...process.env, RUSTUP_AUTO_INSTALL: "0", CARGO_NET_OFFLINE: "true",
    CARGO_TERM_COLOR: "never", GIT_TERMINAL_PROMPT: "0", GCM_INTERACTIVE: "Never" };
let stage = "preflight";
function requireThat(value) {
    if (!value) throw new Error("Formatting request failed");
}
function run(exe, args) {
    const result = spawnSync(exe, args, { cwd: source, env, windowsHide: true,
        encoding: "utf8", maxBuffer: 8 * 1024 * 1024, timeout: 120000 });
    requireThat(!result.error && result.status === 0);
    return result.stdout.trim();
}
function rustTool(toolchain, name) {
    const resolved = run("rustup.exe", ["which", "--toolchain", toolchain, name]);
    requireThat(path.isAbsolute(resolved) && resolved.toLowerCase().endsWith(".exe")
        && fs.statSync(resolved).isFile());
    return resolved;
}
function git(...args) {
    return run("git.exe", ["-c", "core.hooksPath=NUL", "-c", "core.autocrlf=false", ...args]);
}
function lines(value) { return value ? value.split(/\r?\n/) : []; }
function publicRustPath(value) {
    return /^(?:src-tauri\/(?:build\.rs|src\/[A-Za-z0-9_]+\.rs)|crates\/opensill-core\/src\/[A-Za-z0-9_]+\.rs)$/.test(value);
}
function main() {
    requireThat(process.platform === "win32" && process.env.GITHUB_REPOSITORY === "lgg/opensill"
        && process.env.GITHUB_REF === "refs/heads/refactor/post-mvp-quality");
    requireThat(git("rev-parse", "HEAD") === process.env.GITHUB_SHA);
    requireThat(!git("status", "--porcelain", "--untracked-files=all"));
    const tracked = new Set(lines(git("ls-files", "--", "*.rs")));
    requireThat(tracked.size > 0 && [...tracked].every(publicRustPath));
    const installed = lines(run("rustup.exe", ["toolchain", "list"])).filter(line =>
        /^[A-Za-z0-9._-]+-x86_64-pc-windows-msvc(?:\s|$)/.test(line));
    const chosen = installed.find(line => /\(.*default.*\)/.test(line))
        || installed.find(line => line.startsWith("stable-")) || installed[0];
    requireThat(chosen);
    const toolchain = chosen.split(/\s+/)[0];
    const cargo = rustTool(toolchain, "cargo");
    rustTool(toolchain, "cargo-fmt");
    env.RUSTFMT = rustTool(toolchain, "rustfmt");
    env.RUSTC = rustTool(toolchain, "rustc");
    env.RUSTUP_TOOLCHAIN = toolchain;
    // Process-only PATH; prefer the already installed matching cargo-fmt.
    const pathKey = Object.keys(env).find(key => key.toLowerCase() === "path") || "Path";
    env[pathKey] = path.dirname(cargo) + path.delimiter + (env[pathKey] || "");
    stage = "format";
    run(cargo, ["fmt", "--all", "--", "--config", "newline_style=Unix"]);
    stage = "format-check";
    run(cargo, ["fmt", "--all", "--", "--check", "--config", "newline_style=Unix"]);
    const changed = lines(git("diff", "--name-only", "--no-ext-diff", "--no-textconv", "HEAD", "--"));
    requireThat(changed.every(name => tracked.has(name) && publicRustPath(name)));
    requireThat(!git("ls-files", "--others", "--exclude-standard"));
    // Read only regular public source files from the exact isolated checkout.
    // Encode bytes and their Git object ID; never print paths from the host.
    stage = "public-source-export";
    const records = changed.map(name => {
        const file = path.join(source, name);
        requireThat(fs.lstatSync(file).isFile());
        const bytes = fs.readFileSync(file);
        requireThat(bytes.length > 0 && bytes.length <= 512 * 1024);
        const blob = crypto.createHash("sha1").update("blob " + bytes.length + "\0").update(bytes).digest("hex");
        const encoded = zlib.deflateRawSync(bytes).toString("base64");
        const chunks = encoded.match(/.{1,960}/g) || [];
        requireThat(chunks.length > 0 && chunks.length <= 1024);
        return { name, blob, length: bytes.length, chunks };
    });
    console.log("FORMAT-PASS " + records.length);
    for (const {name, blob, length, chunks} of records) {
        console.log("FORMAT-FILE " + name + " " + blob + " " + length + " " + chunks.length);
        chunks.forEach((chunk, index) => console.log("FORMAT-DATA " + name + " " + index + " " + chunk));
    }
    console.log("FORMAT-END " + records.length);
}
try { main(); }
catch (_) { console.log("FORMAT-BLOCKED " + stage); process.exitCode = 1; }
