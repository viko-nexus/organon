// Usage: ELECTRON_RUN_AS_NODE=1 /Applications/Organon.app/Contents/MacOS/Organon app-rs/scripts/ts-floor.cjs [module ...]
// Idle TypeScript-runtime floor: Electron run as Node, optionally with the agent modules loaded.
const fs = require("node:fs");
const base = "/Applications/Organon.app/Contents/Resources/app.asar/node_modules/";
const mods = process.argv.slice(2);
(async () => {
  for (const m of mods) {
    const dir = base + m;
    const pkg = JSON.parse(fs.readFileSync(dir + "/package.json", "utf8"));
    const entry = pkg.exports?.["."]?.import ?? pkg.exports?.["."]?.default ?? pkg.exports?.["."] ?? pkg.module ?? pkg.main ?? "index.js";
    const target = typeof entry === "string" ? entry : entry.default;
    await import(dir + "/" + target.replace(/^\.\//, ""));
    console.log("loaded", m, target);
  }
  console.log("ready", process.pid);
  setInterval(() => {}, 1 << 30);
})().catch((e) => { console.error("load failed:", e.message); process.exit(1); });
