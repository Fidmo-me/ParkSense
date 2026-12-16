// AI-DRAFT: renders the film in headless Chrome and pipes the frames into ffmpeg.
//   node render.mjs stills 1.2 3.4 ...   JPEG frames into build/stills, for checking
//   node render.mjs shots                one frame from the middle of every shot
//   node render.mjs film                 build/picture.mp4 and build/cues.json
// NODE_LIBS points to a node_modules folder with playwright-core and three; CHROME to the browser.
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { extname, join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const build = join(root, "build");
const libs = resolve(process.env.NODE_LIBS ?? "node_modules");
const { chromium } = createRequire(import.meta.url)(join(libs, "playwright-core"));
const FPS = 30;
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".json": "application/json" };

const browser = await chromium.launch({
  executablePath: process.env.CHROME ?? "C:/Program Files/Google/Chrome/Application/chrome.exe",
  headless: true,
  args: ["--use-angle=d3d11", "--enable-gpu", "--ignore-gpu-blocklist"],
});
const page = await browser.newPage({ viewport: { width: 540, height: 960 } });
page.on("console", (m) => m.type() === "error" && console.log("page:", m.text().slice(0, 600)));
page.on("pageerror", (e) => console.log("page error:", e.stack?.slice(0, 800)));
await page.route("http://film/**", (route) => {
  const p = new URL(route.request().url()).pathname;
  const file = p.startsWith("/three/") ? join(libs, p) : join(root, p);
  try {
    route.fulfill({ body: readFileSync(file), contentType: TYPES[extname(file)] ?? "application/octet-stream" });
  } catch {
    route.fulfill({ status: 404 });
  }
});
await page.goto("http://film/src/film/index.html");
await page.waitForFunction(() => window.film, null, { timeout: 60000 });
const { duration, cues, starts } = await page.evaluate(() => ({ duration: film.duration, cues: film.cues, starts: film.starts }));
const grab = async (t) => Buffer.from(await page.evaluate((x) => film.shot(x), t), "base64");

const [mode, ...rest] = process.argv.slice(2);
mkdirSync(join(build, "stills"), { recursive: true });
writeFileSync(join(build, "cues.json"), JSON.stringify({ duration, cues, starts }));
if (mode === "film") {
  const ff = spawn("ffmpeg", ["-y", "-loglevel", "error", "-f", "image2pipe", "-c:v", "mjpeg", "-r", String(FPS), "-i", "-",
    "-c:v", "libx264", "-preset", "slow", "-crf", "19", "-pix_fmt", "yuv420p", "-r", String(FPS), join(build, "picture.mp4")], { stdio: ["pipe", "inherit", "inherit"] });
  const n = Math.round(duration * FPS), t0 = Date.now();
  for (let i = 0; i < n; i++) {
    if (!ff.stdin.write(await grab(i / FPS))) await once(ff.stdin, "drain");
    if (i % 150 === 0) console.log(`${i}/${n} frames, ${((Date.now() - t0) / 1000).toFixed(0)} s`);
  }
  ff.stdin.end();
  const [code] = await once(ff, "close");
  console.log("ffmpeg exit", code);
} else {
  const times = mode === "shots" ? starts.map((s, i) => s + 0.62 * ((starts[i + 1] ?? duration) - s)) : rest.map(Number);
  for (const [i, t] of times.entries()) {
    const t0 = Date.now();
    writeFileSync(join(build, "stills", `${String(i).padStart(2, "0")}_${t.toFixed(2)}.jpg`), await grab(t));
    console.log(i, t.toFixed(2), `${Date.now() - t0} ms`);
  }
}
await browser.close();
