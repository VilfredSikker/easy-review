import { afterAll, beforeAll, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";

let browser: Browser;
let page: Page;
let server: ReturnType<typeof Bun.serve>;

beforeAll(async () => {
  const build = await Bun.build({
    entrypoints: [new URL("../src/lib/prDescription.ts", import.meta.url).pathname],
    target: "browser",
  });
  if (!build.success) throw new Error(String(build.logs));
  const bundle = await build.outputs[0].text();
  server = Bun.serve({ port: 0, fetch(request) {
    if (new URL(request.url).pathname === "/renderer.js") {
      return new Response(bundle, { headers: { "Content-Type": "text/javascript" } });
    }
    return new Response('<script type="module">import {renderPrDescription} from "/renderer.js"; window.renderPrDescription=renderPrDescription;</script>', {
      headers: { "Content-Type": "text/html" },
    });
  } });
  browser = await chromium.launch({ headless: true });
  page = await browser.newPage();
  await page.goto(server.url.toString());
  await page.waitForFunction(() => "renderPrDescription" in window);
}, 20_000);

afterAll(async () => {
  await browser?.close();
  server?.stop(true);
});

async function render(text: string): Promise<string> {
  return page.evaluate((source) => {
    const renderBody = Reflect.get(window, "renderPrDescription") as (source: string) => string;
    return renderBody(source);
  }, text);
}

describe("PR description images", () => {
  it("shows a link in place of an image from a host other than GitHub's", async () => {
    const html = await render('![pixel](https://tracker.test/p.gif?pr=42)\n\n<img src="https://img.shields.test/badge.svg" alt="badge">');
    expect(html).not.toContain("<img");
    expect(html).toContain("Image from tracker.test not loaded");
    expect(html).toContain("Image from img.shields.test not loaded");
    expect(html).toContain('href="https://tracker.test/p.gif?pr=42"');
  });

  it("labels a blocked image inside a link without nesting a second link", async () => {
    const html = await render("[![build](https://img.shields.test/badge.svg)](https://ci.test/northwind/ledger)");
    expect(html).toContain("Image from img.shields.test not loaded");
    expect(html.match(/<a /g)?.length).toBe(1);
    expect(html).toContain('href="https://ci.test/northwind/ledger"');
  });

  it("keeps GitHub's own images, attachments behind the backend fetch", async () => {
    const html = await render("![avatar](https://avatars.githubusercontent.com/u/1) ![shot](https://github.com/user-attachments/assets/abc)");
    expect(html).toContain('src="https://avatars.githubusercontent.com/u/1"');
    expect(html).toContain('data-er-src="https://github.com/user-attachments/assets/abc"');
    expect(html).not.toContain("not loaded");
  });
});
