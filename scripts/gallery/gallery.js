// Opens the real screens (apps/ui/frontend, file://) in headless Chrome with the agent's API
// answered from fixtures (states.js), and saves one PNG per state in target/gallery/.
// Exits non-zero when any state can't be reached. Usage: node gallery.js [state names...]
const puppeteer = require("puppeteer-core");
const fs = require("fs");
const path = require("path");
const { NOW, states, fixtures, baseApi } = require("./states");

const REPO = path.resolve(__dirname, "../..");
const PAGE = "file://" + path.join(REPO, "apps/ui/frontend/index.html");
const OUT = path.join(REPO, "target/gallery");
// The agent's real passphrase sheets, there when written by
// `AEGIS_SHEET_PREVIEW=1 cargo test -p aegis-agent sheet`; captured as `sheet-<file>`.
const SHEETS = path.join(REPO, "target/sheet-preview");
const sheets = fs.existsSync(SHEETS)
  ? fs.readdirSync(SHEETS).filter((f) => f.endsWith(".html")).map((f) => `sheet-${path.basename(f, ".html")}`)
  : [];
const API = "http://127.0.0.1:7878/v1";
const CHROME = process.env.CHROME || "/usr/bin/google-chrome";
const STEP_TIMEOUT = 5000;
// Progress lines for whoever runs it (a terminal or the CI log).
const say = (line) => process.stdout.write(line + "\n");
const CORS = { "Access-Control-Allow-Origin": "*", "Access-Control-Allow-Headers": "*" };

// Answers the page's calls to the agent from `api` ("GET /status" -> JSON, or a function of the
// request body and `api` that returns JSON). Anything else bound for the agent is a failure.
// Each POST goes in `sent` (passphrases blanked) so the log shows what a click asked for.
function stubAgent(page, api, problems, sent) {
  page.on("request", (req) => {
    if (!req.url().startsWith(API)) return req.continue();
    if (req.method() === "OPTIONS") return req.respond({ status: 204, headers: CORS });
    const key = `${req.method()} ${new URL(req.url()).pathname.slice("/v1".length)}`;
    const body = JSON.parse(req.postData() || "{}");
    if (req.method() === "POST") sent.push(`${key} ${JSON.stringify(body, (k, v) => (/passphrase/i.test(k) && typeof v === "string" ? "***" : v))}`);
    let answer = api[key];
    if (typeof answer === "function") answer = answer(body, api);
    if (answer === undefined) {
      problems.push(`no fixture for ${key}`);
      return req.respond({ status: 404, headers: CORS, body: "no fixture" });
    }
    req.respond({ status: 200, headers: CORS, contentType: "application/json", body: JSON.stringify(answer) });
  });
}

// What a state's `go` can do. Each step waits up to STEP_TIMEOUT for a visible element.
function helpers(page) {
  const see = (sel) => page.waitForSelector(sel, { visible: true, timeout: STEP_TIMEOUT });
  return {
    page,
    see,
    click: async (sel) => (await see(sel)).click(),
    // Replaces the field's text.
    type: async (sel, text) => {
      const el = await see(sel);
      await el.click({ count: 3 });
      await page.keyboard.press("Backspace");
      await el.type(text);
    },
  };
}

async function capture(browser, state) {
  const [width, height] = state.size || [960, 640];
  const f = fixtures(state.lang || "en");
  const api = { ...baseApi(f), ...(state.api ? state.api(f) : {}) };
  const problems = [];
  const sent = [];
  const file = path.join(OUT, `${state.name}.png`);
  fs.rmSync(file, { force: true }); // a failed state leaves no old picture behind
  const context = await browser.createBrowserContext();
  try {
    const page = await context.newPage();
    await page.setViewport({ width, height, deviceScaleFactor: 1 });
    await page.emulateMediaFeatures([{ name: "prefers-color-scheme", value: state.dark ? "dark" : "light" }]);
    await page.emulateTimezone("UTC");
    await page.evaluateOnNewDocument((now) => {
      const Real = Date;
      globalThis.Date = class extends Real {
        constructor(...args) {
          super(...(args.length ? args : [now]));
        }
        static now() {
          return now;
        }
      };
    }, NOW * 1000);
    // The desktop app's commands, answered as it would on success; the page offers what only
    // the app can do (Save as PDF).
    if (state.inApp) {
      await page.evaluateOnNewDocument((saved) => {
        window.__TAURI__ = {
          core: { invoke: async (cmd) => (cmd === "save_sheet_pdf" ? saved : null) },
          app: { getVersion: async () => "1.1.0" },
        };
      }, state.inApp.savedPdf || null);
    }
    page.on("pageerror", (e) => problems.push(`page error: ${e.message}`));
    page.on("console", (m) => m.type() === "error" && problems.push(`console error: ${m.text()}`));
    await page.setRequestInterception(true);
    stubAgent(page, api, problems, sent);

    await page.goto(PAGE);
    await page.addStyleTag({
      content: "*, *::before, *::after { animation: none !important; transition: none !important; caret-color: transparent !important; }",
    });
    await page.waitForNetworkIdle({ idleTime: 300, timeout: 10000 });
    await state.go(helpers(page));
    await page.waitForNetworkIdle({ idleTime: 300, timeout: 10000 });
    if (await page.$("#status-banner.alert:not(.hidden)")) problems.push("the offline banner is showing");
    if (problems.length) throw new Error(problems.join("; "));
    await page.screenshot({ path: file, fullPage: !state.size });
    return sent;
  } finally {
    await context.close();
  }
}

// A sheet as the app's preview shows it, at A4 width (96 dpi). Fails if it loads anything
// (it must print offline) or doesn't print on one A4 page and one Letter page.
async function captureSheet(browser, name) {
  const file = path.join(OUT, `${name}.png`);
  fs.rmSync(file, { force: true });
  const html = "file://" + path.join(SHEETS, `${name.slice("sheet-".length)}.html`);
  const context = await browser.createBrowserContext();
  try {
    const page = await context.newPage();
    const problems = [];
    await page.setRequestInterception(true);
    page.on("request", (req) => {
      if (req.url() === html) return req.continue();
      problems.push(`loads ${req.url()}`);
      req.abort();
    });
    page.on("pageerror", (e) => problems.push(`page error: ${e.message}`));
    await page.setViewport({ width: 794, height: 1123, deviceScaleFactor: 1 });
    await page.goto(html);
    for (const format of ["A4", "Letter"]) {
      const pdf = Buffer.from(await page.pdf({ format })).toString("latin1");
      const pages = (pdf.match(/\/Type\s*\/Page(?!s)/g) || []).length;
      if (pages !== 1) problems.push(`${pages} pages on ${format}`);
    }
    if (problems.length) throw new Error(problems.join("; "));
    await page.screenshot({ path: file, fullPage: true });
  } finally {
    await context.close();
  }
}

(async () => {
  const wanted = process.argv.slice(2);
  const unknown = wanted.filter((n) => !states.some((s) => s.name === n) && !sheets.includes(n));
  if (unknown.length) throw new Error(`unknown state: ${unknown.join(", ")}`);
  const todo = wanted.length ? states.filter((s) => wanted.includes(s.name)) : states;
  const todoSheets = wanted.length ? sheets.filter((n) => wanted.includes(n)) : sheets;
  if (!wanted.length) fs.rmSync(OUT, { recursive: true, force: true });
  fs.mkdirSync(OUT, { recursive: true });

  const browser = await puppeteer.launch({
    executablePath: CHROME,
    headless: true,
    args: ["--no-sandbox", "--disable-web-security", "--hide-scrollbars", "--lang=en-US", "--font-render-hinting=none"],
  });
  const failed = [];
  for (const state of todo) {
    try {
      const sent = await capture(browser, state);
      say(`ok   ${state.name}.png`);
      sent.forEach((line) => say(`       ${line}`));
    } catch (e) {
      failed.push(state.name);
      say(`FAIL ${state.name}: ${e.message.split("\n")[0]}`);
    }
  }
  for (const name of todoSheets) {
    try {
      await captureSheet(browser, name);
      say(`ok   ${name}.png`);
    } catch (e) {
      failed.push(name);
      say(`FAIL ${name}: ${e.message.split("\n")[0]}`);
    }
  }
  await browser.close();
  const total = todo.length + todoSheets.length;
  say(`${total - failed.length} of ${total} states saved in ${OUT}`);
  if (failed.length) process.exit(1);
})().catch((e) => {
  console.error("FAILED", e);
  process.exit(1);
});
