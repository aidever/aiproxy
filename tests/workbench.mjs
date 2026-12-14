// Browser smoke against a freshly started jingd on a disposable state directory.
// JING_PUPPETEER points to an installed puppeteer-core module entry, CHROME to Chromium.
import assert from "node:assert/strict";
const {default: puppeteer} = await import(process.env.JING_PUPPETEER ?? "puppeteer-core");
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME,
  headless: true,
  args: process.env.BROWSER_SANDBOXLESS === "1" ? ["--no-sandbox", "--disable-dev-shm-usage"] : [],
});

try {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  for (const width of [1280, 390]) {
    await page.setViewport({width, height: 850});
    await page.goto(process.argv[2], {waitUntil: "networkidle0"});
    await page.waitForSelector("#generate:not([disabled])");
    assert(await page.evaluate(() => document.documentElement.scrollWidth === window.innerWidth));
    await page.type("#question", "让 example.com 走 REJECT");
    await page.click("#generate");
    await page.waitForSelector("#preview:not([hidden])");
    assert.match(await page.$eval("#diff", e => e.textContent), /DOMAIN,example.com,REJECT/);
    assert.equal(await page.evaluate(() => document.activeElement.id), "preview-title");
    assert.match(await page.$eval("#feedback", e => e.textContent), /未改动/);
    await page.click("#cancel");
    await page.waitForSelector("#preview[hidden]");
    assert.equal(await page.evaluate(() => document.activeElement.id), "question");
    await page.click("#generate");
    await page.waitForSelector("#apply:not([disabled])", {visible: true});
    await page.click("#apply");
    await page.waitForFunction(() => document.querySelector("#feedback").textContent.includes("已应用"));
    assert.match(await page.$eval("#revision", e => e.textContent), width === 1280 ? / · 1$/ : / · 3$/);
    await page.click("#undo");
    await page.waitForFunction(() => document.querySelector("#feedback").textContent.includes("已回到"));
    assert.match(await page.$eval("#revision", e => e.textContent), width === 1280 ? / · 2$/ : / · 4$/);
  }
  assert.deepEqual(errors, []);
  console.log("Pass: 1280px/390px workbench with real API, focus, preview, discard, apply, undo.");
} finally {
  await browser.close();
}
