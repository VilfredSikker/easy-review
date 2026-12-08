import assert from "node:assert/strict";
import { chromium } from "playwright";

const base = process.env.OVERVIEW_STORYBOOK_URL ?? "http://127.0.0.1:6006";
const stories = ["pull-request", "local-branch", "empty-bucket", "bot-comments", "long-content"];
const widths = [320, 480, 640, 800, 1024];

const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH });
try {
  for (const story of stories) {
    for (const width of widths) {
      const page = await browser.newPage({ viewport: { width, height: 900 } });
      await page.goto(`${base}/iframe.html?id=overview-page--${story}&viewMode=story`, { waitUntil: "networkidle" });
      await page.locator('[data-testid="overview-view"]').waitFor();
      const sizes = await page.evaluate(() => {
        const root = document.scrollingElement;
        const el = document.querySelector('[data-testid="overview-view"]');
        return {
          page: [root?.scrollWidth ?? 0, root?.clientWidth ?? 0],
          view: [el?.scrollWidth ?? 0, el?.clientWidth ?? 0],
        };
      });
      assert.ok(sizes.page[0] <= sizes.page[1], `${story} @${width}: page scrolls horizontally ${sizes.page}`);
      assert.ok(sizes.view[0] <= sizes.view[1], `${story} @${width}: overview scrolls horizontally ${sizes.view}`);
      await page.close();
    }
  }
  console.log(`overview: no horizontal overflow across ${stories.length} stories at ${widths.join(", ")} px`);
} finally {
  await browser.close();
}
