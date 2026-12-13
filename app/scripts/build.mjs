// AI-DRAFT: review and understand before use (rule A3.3).
// Zero-dependency "build": strips TypeScript types from src/*.ts with Node's built-in
// module.stripTypeScriptTypes and writes plain ES modules to dist/*.js (browsers cannot run .ts).
// Import specifiers "./x.ts" are rewritten to "./x.js". No type checking happens here.
import { mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const srcDir = join(root, "src");
const outDir = join(root, "dist");

rmSync(outDir, { recursive: true, force: true });
mkdirSync(outDir, { recursive: true });

const emitted = [];
for (const name of readdirSync(srcDir).filter((n) => n.endsWith(".ts")).sort()) {
  const code = readFileSync(join(srcDir, name), "utf8");
  const js = stripTypeScriptTypes(code, { mode: "strip" }).replace(/(from\s+["']\.\/[^"']+)\.ts(["'])/g, "$1.js$2");
  const outName = name.replace(/\.ts$/, ".js");
  writeFileSync(join(outDir, outName), js);
  emitted.push(`./dist/${outName}`);
}
writeFileSync(join(outDir, "precache.json"), JSON.stringify(emitted));
console.log(`built ${emitted.length} modules into dist/`);
