// Run against a built, locally served site. See README.md for setup.
const { chromium } = require("playwright-core");
const assert = require("node:assert/strict");
const path = require("node:path");

async function check(browser, width, height) {
  const page = await browser.newPage({ viewport: { width, height }, reducedMotion: "reduce" });
  page.setDefaultTimeout(4500);
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("response", response => {
    if (response.status() >= 400) errors.push(response.url());
  });
  await page.goto(process.argv[2] || "http://127.0.0.1:8000/");
  const get = selector => page.locator(selector);
  const click = selector => get(selector).click();
  const layout = await page.evaluate(async () => {
    await document.fonts.ready;
    const title = document.querySelector("h1");
    return {
      overflow: document.documentElement.scrollWidth > innerWidth,
      lines: Math.round(title.clientHeight / parseFloat(getComputedStyle(title).lineHeight)),
      animations: document.getAnimations().length,
      missing: [...document.links].filter(a => a.hash && a.origin === location.origin &&
        !document.getElementById(a.hash.slice(1))).map(a => a.hash),
    };
  });
  assert.deepEqual(layout, { overflow: false, lines: 2, animations: 0, missing: [] });
  if (process.env.SNAPSHOTS) {
    await page.screenshot({ path: path.join(process.env.SNAPSHOTS, 'site-' + width + '.png') });
  }
  await click("#expand-photo");
  assert(await get("#photo").isVisible());
  await page.keyboard.press("Escape");
  await click("#screen");
  assert(await get(".members").isVisible());
  assert(await get(".shared").isHidden());
  await click("#screen");
  await click("#microphone");
  assert.equal(await get("#microphone").getAttribute("aria-pressed"), "false");
  await click(".controls .noise");
  assert.equal(await get(".audio-panel .noise").getAttribute("aria-checked"), "false");
  await click("#leave");
  await click(".disconnected .back");
  assert(await get(".members").isVisible());
  if (await get("#channels").isVisible()) await click("#channels");
  await click('[data-chat="photos"]');
  await click(".thumbnail");
  await click("#photo .dismiss");
  await get(".composer input").fill("摄影频道的测试消息");
  await click(".composer button");
  assert.equal(await get(".message p").last().innerText(), "摄影频道的测试消息");
  await click(".chat .back");
  if (await get("#conversation").isHidden()) await click("#show-chat");
  assert.equal(await get(".messages").getByText("摄影频道的测试消息").count(), 0);
  await click("#close-chat");
  assert(await get(".call").isVisible());
  if (await get("#menu").isVisible()) {
    await click("#menu");
    await click('#nav [href="#guide"]');
    assert(await get("#nav").isHidden());
  }
  await click(".meta");
  assert(await get("#verify").evaluate(el => el.open));
  await click('[data-access="register"]');
  await get("#address").fill("tls://chat.example.com:47830");
  await click("#access form button");
  assert(await get("#access [role=alert]").innerText());
  await page.keyboard.press("Escape");
  assert(await get('[data-access="register"]').evaluate(el => el === document.activeElement));
  // Exercise the handoff without contacting an external community.
  await page.route("https://chat.example.com/**", route => route.fulfill({
    contentType: "text/html", body: "<title>Community</title>",
  }));
  await click('[data-access="register"]');
  await get("#address").fill("chat.example.com/#join=hike-88");
  await Promise.all([
    page.waitForURL("https://chat.example.com/?register=1#join=hike-88"),
    page.keyboard.press("Enter"),
  ]);
  assert.deepEqual(errors, []);
  console.log(width, "passed");
  await page.close();
}

(async () => {
  const browser = await chromium.launch(process.env.CHROMIUM ?
    { executablePath: process.env.CHROMIUM } : { channel: "chrome" });
  try {
    for (const size of [[1440, 1100], [1280, 1024], [768, 1024], [390, 844], [320, 740]]) {
      await check(browser, ...size);
    }
  } finally {
    await browser.close();
  }
})().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
