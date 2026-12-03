// Plays the built web game in headless Chromium the way a player starts it:
// waits for the page, clicks the veil, starts a run, and fails unless the
// first stage is playing within the time budget. Catches anything that
// stops the browser build short of play: a panic, a missing asset, or work
// that freezes the page.
//
//   node web/smoke.mjs <dir with the built game>
//
// Needs the Playwright library and a Chromium: either Playwright's own (npx
// playwright install chromium) or any Chrome given as SMOKE_CHROME. Budgets are seconds, overridable from the environment:
// SMOKE_READY (page up), SMOKE_PLAY (Start pressed -> stage playing).
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { extname, join, normalize } from "node:path";
import { chromium } from "playwright";

const dir = process.argv[2];
if (!dir) {
  console.error("usage: node web/smoke.mjs <dist dir>");
  process.exit(2);
}
const READY = Number(process.env.SMOKE_READY ?? 120);
const PLAY = Number(process.env.SMOKE_PLAY ?? 20);

const types = {
  ".html": "text/html",
  ".js": "text/javascript",
  ".wasm": "application/wasm",
  ".gz": "application/gzip",
};
const server = createServer(async (req, res) => {
  let path = normalize(decodeURIComponent(new URL(req.url, "http://x").pathname));
  if (path.endsWith("/")) path += "index.html";
  try {
    const body = await readFile(join(dir, path));
    res.writeHead(200, { "content-type": types[extname(path)] ?? "application/octet-stream" });
    res.end(body);
  } catch {
    res.writeHead(404).end();
  }
});
await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
const url = `http://127.0.0.1:${server.address().port}/`;

const browser = await chromium.launch({
  // A Chrome already on the machine (CI runners have one), else Playwright's.
  executablePath: process.env.SMOKE_CHROME || undefined,
  args: ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
});
const page = await browser.newPage();
const t0 = Date.now();
const secs = () => ((Date.now() - t0) / 1000).toFixed(1);
const failures = [];
let screen = null;
let resolveScreen = null;
page.on("console", (m) => {
  const text = m.text().replace(/%c/g, "");
  if (/panicked/.test(text)) failures.push(text);
  if (/WARN|ERROR/.test(text)) console.log(`${secs()} s: ${text.slice(0, 300)}`);
  const seen = text.match(/run: (\w+)/);
  if (seen) {
    screen = seen[1];
    console.log(`${secs()} s: ${screen}`);
    resolveScreen?.();
  }
});
page.on("pageerror", (e) => failures.push(String(e.message || e)));

/// Waits until the game logs `want` as its screen, or `budget` seconds pass.
async function screenIs(want, budget) {
  const until = Date.now() + budget * 1000;
  while (screen !== want && failures.length === 0 && Date.now() < until) {
    await new Promise((ok) => {
      resolveScreen = ok;
      setTimeout(ok, 250);
    });
  }
  return screen === want;
}

let ok = false;
try {
  await page.goto(url);
  await page.waitForSelector("#veil.ready", { timeout: READY * 1000 });
  console.log(`${secs()} s: page ready`);
  await page.click("#veil");
  // The start screen is up once the page is; its first item starts a run.
  let pressed = 0;
  const started = () => screen === "Loading" || screen === "Playing";
  for (let tries = 0; tries < 5 && !started(); tries++) {
    await page.keyboard.press("Enter");
    pressed = Date.now();
    await screenIs("Loading", 2);
  }
  if (!started()) throw new Error("Start didn't begin loading a stage");
  if (!(await screenIs("Playing", PLAY))) {
    throw new Error(`still on ${screen} ${PLAY} s after Start (the page is frozen or loading failed)`);
  }
  console.log(`playing ${((Date.now() - pressed) / 1000).toFixed(1)} s after Start`);
  await page.waitForTimeout(2000); // a moment of play, for panics on the first frames
  ok = failures.length === 0;
} catch (e) {
  failures.push(String(e.message || e));
}
if (!ok) {
  await page.screenshot({ path: join(dir, "..", "smoke-failure.png") }).catch(() => {});
  console.error("Web smoke test failed:\n" + failures.map((f) => "  " + f.slice(0, 2000)).join("\n"));
}
await browser.close();
server.close();
process.exit(ok ? 0 : 1);
