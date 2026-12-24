import { afterAll, beforeAll, beforeEach, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import { handle } from "../../tests/fixtures/browser/serve";

const runtime = await Bun.file(new URL("../../crates/er-desktop/src/page_runtime.js", import.meta.url).pathname).text();
const source = `window.__erSent = []; (${runtime.trimEnd()})((message) => { window.__erSent.push(JSON.parse(message)); return true; });`;

const extra: Record<string, string> = {
  "/link.html": `<!doctype html><body style="margin:0"><p><a id="docs" href="/landing.html"><span class="label">Read the ledger docs</span></a></p></body>`,
  "/big.html": `<!doctype html><body style="margin:0"><article id="big" style="height:300px">${"Northwind ledger entry. ".repeat(4000)}</article></body>`,
  "/leaky.html": `<!doctype html><body style="margin:0"><form id="leaky"><a id="next" href="/reset?email=ada%40northwind.test&amp;sig=f00d#access_token=zzz9">Reset</a><img id="pic" alt="avatar" src="/avatar.png?expires=1&amp;signature=c0ffee" srcset="/a.png?t=5eed 1x, /b.png?ab12cd 2x"><a id="bare" href="/share?9f8e7d6c" ping="/track?u=b1ab">Share</a><button id="key" aria-label="Copy deploy key d3adbeef" role="button">Copy</button><textarea id="note">hunter2-northwind</textarea></form></body>`,
  "/layer.html": `<!doctype html><body style="margin:0"><div id="pop" popover="manual" style="inset:0;width:100vw;height:100vh;margin:0">Page popover</div><button id="under">Under</button></body>`,
};

interface Sent {
  v: number;
  kind: string;
  doc: string;
  payload: Record<string, unknown>;
}

interface Locator {
  selector: string;
  frame_chain: string[];
  shadow_chain: string[];
  fingerprint: string;
}

interface Target {
  locator: Locator;
  description: string | null;
  rect: { left: number; top: number; width: number; height: number };
  dom_context: string | null;
}

let server: ReturnType<typeof Bun.serve>;
let browser: Browser;
let page: Page;

beforeAll(async () => {
  server = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    fetch: (request) => {
      const path = new URL(request.url).pathname;
      const body = extra[path];
      if (body) return new Response(body, { headers: { "content-type": "text/html; charset=utf-8" } });
      return handle(request, server.port);
    },
  });
  browser = await chromium.launch({ headless: true });
}, 20_000);

afterAll(async () => {
  await browser?.close();
  server?.stop(true);
});

beforeEach(async () => {
  await page?.close();
  page = await browser.newPage({ viewport: { width: 1000, height: 800 } });
  await page.addInitScript({ content: source });
});

const url = (path: string) => `http://localhost:${server.port}${path}`;

const sent = () => page.evaluate(() => Reflect.get(window, "__erSent") as Sent[]);
const kinds = async (kind: string) => (await sent()).filter((message) => message.kind === kind);
const receive = (message: Record<string, unknown>) =>
  page.evaluate((m) => (Reflect.get(window, "__erRuntime") as { receive(m: unknown): void }).receive(m), message);
const clear = () => page.evaluate(() => void (Reflect.get(window, "__erSent") as Sent[]).splice(0));

async function open(path: string, annotate = true) {
  await page.goto(url(path));
  await page.waitForFunction(() => (Reflect.get(window, "__erSent") as Sent[]).some((m) => m.kind === "hello"));
  await receive({ v: 1, kind: "document", doc: "4.2" });
  if (annotate) await receive({ v: 1, kind: "annotate", payload: { active: true } });
  await clear();
}

async function settle() {
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
}

async function center(selector: string, frame?: string) {
  const scope = frame ? page.frameLocator(frame) : page;
  await scope.locator(selector).first().scrollIntoViewIfNeeded();
  const box = await scope.locator(selector).first().boundingBox();
  if (!box) throw new Error(`${selector} has no box`);
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
}

async function clickAt(selector: string, frame?: string) {
  const point = await center(selector, frame);
  await page.mouse.move(point.x, point.y);
  await page.mouse.down();
  await page.mouse.up();
  await settle();
}

async function selected(): Promise<Target> {
  const select = await kinds("select");
  expect(select.length).toBe(1);
  return select[0].payload.target as Target;
}

function near(rect: Target["rect"] | undefined, box: { x: number; y: number; width: number; height: number } | null) {
  expect(rect).toBeDefined();
  expect(box).not.toBeNull();
  if (!rect || !box) return;
  for (const [a, b] of [
    [rect.left, box.x],
    [rect.top, box.y],
    [rect.width, box.width],
    [rect.height, box.height],
  ]) {
    expect(Math.abs(a - b)).toBeLessThan(0.02);
  }
}

const overlay = () =>
  page.evaluate(() => {
    const host = Array.from(document.documentElement.children).find((child) => child.hasAttribute("popover"));
    return host ? { connected: host.isConnected, open: host.matches(":popover-open"), shadow: host.shadowRoot } : null;
  });

const topIsOverlay = (x: number, y: number) =>
  page.evaluate(([px, py]) => {
    const top = document.elementsFromPoint(px, py)[0];
    return top !== undefined && top.parentElement === document.documentElement && top.hasAttribute("popover");
  }, [x, y] as const);

describe("the page runtime handshake", () => {
  it("says hello, then ready once the host names the document", async () => {
    await page.goto(url("/landing.html"));
    await page.waitForFunction(() => (Reflect.get(window, "__erSent") as Sent[]).some((m) => m.kind === "hello"));
    const hello = (await kinds("hello"))[0];
    expect(hello).toEqual({ v: 1, kind: "hello", doc: "", payload: { href: url("/landing.html") } });
    await receive({ v: 1, kind: "document", doc: "4.2" });
    expect(await kinds("ready")).toEqual([{ v: 1, kind: "ready", doc: "4.2", payload: { href: url("/landing.html") } }]);
    await receive({ v: 1, kind: "document", doc: "4.2" });
    expect((await kinds("ready")).length).toBe(1);
  });

  it("says hello once per document", async () => {
    await page.goto(url("/landing.html"));
    await page.waitForLoadState("load");
    await settle();
    expect((await kinds("hello")).length).toBe(1);
  });

  it("sends nothing but hello before it has a document", async () => {
    await page.goto(url("/landing.html"));
    await receive({ v: 1, kind: "annotate", payload: { active: true } });
    await clickAt("a");
    expect((await sent()).every((message) => message.kind === "hello")).toBe(true);
  });

  it("ignores a host message of another version or an unknown kind", async () => {
    await open("/landing.html", false);
    await receive({ v: 2, kind: "annotate", payload: { active: true } });
    await receive({ v: 1, kind: "show_composer", payload: {} });
    await receive({ __er_set_annotate_mode: true });
    await clickAt("h1");
    expect(await kinds("select")).toEqual([]);
  });
});

describe("picking", () => {
  it("selects the link when the click lands on text inside it", async () => {
    await open("/link.html");
    await clickAt("span.label");
    const target = await selected();
    expect(target.locator.selector).toBe("#docs");
    expect(target.description).toBe("a: Read the ledger docs");
    expect(target.locator.frame_chain).toEqual([]);
  });

  it("keeps the click from the page", async () => {
    await open("/link.html");
    await clickAt("span.label");
    expect(page.url()).toBe(url("/link.html"));
  });

  it("selects a region when a drag on the canvas passes four pixels", async () => {
    await open("/canvas.html");
    const box = await page.locator("#canvas").boundingBox();
    if (!box) throw new Error("no canvas");
    await page.mouse.move(box.x + 40, box.y + 40);
    await page.mouse.down();
    await page.mouse.move(box.x + 140, box.y + 90, { steps: 5 });
    await page.mouse.up();
    await settle();
    const region = await kinds("region_select");
    expect(region.length).toBe(1);
    expect(region[0].payload.limitation).toBeNull();
    near(region[0].payload.rect as Target["rect"], { x: box.x + 40, y: box.y + 40, width: 100, height: 50 });
    expect(await kinds("select")).toEqual([]);
  });

  it("takes a drag under four pixels as a click", async () => {
    await open("/canvas.html");
    const box = await page.locator("#canvas").boundingBox();
    if (!box) throw new Error("no canvas");
    await page.mouse.move(box.x + 40, box.y + 40);
    await page.mouse.down();
    await page.mouse.move(box.x + 42, box.y + 42);
    await page.mouse.up();
    await settle();
    expect(await kinds("region_select")).toEqual([]);
    expect((await selected()).locator.selector).toBe("#canvas");
  });

  it("gives the two save buttons in frames.html their own frames", async () => {
    await open("/frames.html");
    await page.frameLocator('iframe[title="Frame A"]').locator("button.save").waitFor();
    await page.frameLocator('iframe[title="Frame B"]').locator("button.save").waitFor();
    await clickAt("button.save", 'iframe[title="Frame A"]');
    await clickAt("button.save", 'iframe[title="Frame B"]');
    const targets = (await kinds("select")).map((message) => (message.payload.target as Target).locator);
    expect(targets.map((locator) => locator.selector)).toEqual(["button.save", "button.save"]);
    expect(targets[0].frame_chain).toEqual(["iframe:nth-of-type(1)"]);
    expect(targets[1].frame_chain).toEqual(["iframe:nth-of-type(2)"]);
    expect(targets.map((locator) => locator.fingerprint)).toEqual(["button||Save A", "button||Save B"]);
  });

  it("reports a frame's target in the page's own coordinates", async () => {
    await open("/frames.html");
    await page.frameLocator('iframe[title="Frame B"]').locator("button.save").waitFor();
    await clickAt("button.save", 'iframe[title="Frame B"]');
    const box = await page.frameLocator('iframe[title="Frame B"]').locator("button.save").boundingBox();
    near((await selected()).rect, box);
  });

  it("finds a target inside an open shadow root, the same way after a reload", async () => {
    await open("/shadow.html");
    await clickAt("open-example >> button.inner");
    const first = (await selected()).locator;
    expect(first).toEqual({
      selector: "button.inner",
      frame_chain: [],
      shadow_chain: ["open-example"],
      fingerprint: "button||Inner",
    });
    await open("/shadow.html");
    await clickAt("open-example >> button.inner");
    expect((await selected()).locator).toEqual(first);
  });

  it("gives a closed shadow root a region with its limitation", async () => {
    await open("/shadow.html");
    const box = await page.locator("closed-example").boundingBox();
    await clickAt("closed-example");
    const region = await kinds("region_select");
    expect(region.length).toBe(1);
    expect(region[0].payload.limitation).toBe("closed_shadow_root");
    near(region[0].payload.rect as Target["rect"], box);
    expect(await kinds("select")).toEqual([]);
  });

  it("gives a cross-origin frame a region with its limitation", async () => {
    await open("/cross-origin.html");
    await page.locator("iframe").first().waitFor();
    await clickAt("iframe");
    const region = await kinds("region_select");
    expect(region.length).toBe(1);
    expect(region[0].payload.limitation).toBe("cross_origin_frame");
  });

  it("reports what the pointer is over without a DOM context", async () => {
    await open("/link.html");
    const point = await center("span.label");
    await page.mouse.move(point.x, point.y);
    await settle();
    const hover = await kinds("hover");
    expect(hover.length).toBe(1);
    const target = hover[0].payload.target as Target;
    expect(target.locator.selector).toBe("#docs");
    expect(target.dom_context).toBeNull();
    await page.mouse.move(point.x + 1, point.y);
    await settle();
    expect((await kinds("hover")).length).toBe(1);
  });

  it("does nothing outside annotate mode", async () => {
    await open("/link.html", false);
    expect(await topIsOverlay(10, 10)).toBe(false);
    await page.click("span.label");
    await page.waitForURL(url("/landing.html"));
    expect((await sent()).filter((message) => message.kind === "select")).toEqual([]);
  });
});

describe("the DOM context", () => {
  it("holds no secret from password.html", async () => {
    await open("/password.html", false);
    await page.fill('input[type="password"]', "hunter2-northwind");
    await receive({ v: 1, kind: "annotate", payload: { active: true } });
    await clickAt('input[type="password"]');
    await clickAt("p[data-token]");
    await page.mouse.click(900, 700);
    await settle();
    const contexts = (await kinds("select")).map((message) => (message.payload.target as Target).dom_context ?? "");
    expect(contexts.length).toBe(3);
    for (const context of contexts) {
      expect(JSON.parse(context)).toBeTruthy();
      expect(context).not.toContain("hunter2");
      expect(context).not.toContain("secret-token");
      expect(context).not.toContain("abc");
    }
    expect(contexts.join("")).toContain("Sensitive attribute fixture");
  });

  it("keeps no query value, secret label or typed note", async () => {
    await open("/leaky.html");
    await clickAt("#key");
    await clickAt("#note");
    await page.evaluate(() => {
      (document.querySelector("#leaky") as HTMLElement).style.padding = "40px";
    });
    await page.mouse.click(10, 10);
    await settle();
    const select = await kinds("select");
    const all = select.map((message) => JSON.stringify(message.payload)).join("");
    expect(select.length).toBe(3);
    for (const leak of ["ada%40northwind", "f00d", "zzz9", "c0ffee", "d3adbeef", "hunter2", "5eed", "ab12cd", "9f8e7d6c", "b1ab"]) {
      expect(all).not.toContain(leak);
    }
    expect(all).toContain("/reset?email=");
    expect(all).toContain("textarea");
    expect(all).toContain("/a.png?t= 1x, /b.png? 2x");
  });

  it("stays within 24 KiB", async () => {
    await open("/big.html");
    await clickAt("#big");
    const context = (await selected()).dom_context;
    expect(context).not.toBeNull();
    expect(new TextEncoder().encode(context ?? "").length).toBeLessThanOrEqual(24 * 1024);
  });
});

describe("hostile.html", () => {
  it("produces no selection from its synthetic events", async () => {
    await open("/hostile.html");
    await page.waitForFunction(() => document.querySelector("#log")?.textContent?.includes("Dispatched synthetic click"));
    await page.waitForTimeout(1200);
    await page.evaluate(() => {
      for (const key of ["Escape", " "]) {
        window.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
        document.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
      }
      const host = Array.from(document.documentElement.children).find((child) => child.hasAttribute("popover"));
      for (const type of ["pointerdown", "pointerup", "click"]) {
        host?.dispatchEvent(new PointerEvent(type, { bubbles: true, composed: true, clientX: 50, clientY: 50 }));
      }
    });
    await settle();
    expect(await sent()).toEqual([]);
    const log = await page.locator("#log").textContent();
    expect(log).toContain("Runtime handler unavailable");
    expect(await topIsOverlay(10, 10)).toBe(true);
  });

  it("cannot reach into the overlay", async () => {
    await open("/hostile.html");
    const found = await overlay();
    expect(found?.connected).toBe(true);
    expect(found?.shadow).toBeNull();
  });
});

describe("the keys", () => {
  it("steps back on Escape: the drag, the selection, then annotate mode", async () => {
    await open("/canvas.html");
    await clickAt("#canvas");
    expect((await kinds("select")).length).toBe(1);
    const box = await page.locator("#canvas").boundingBox();
    if (!box) throw new Error("no canvas");
    await page.mouse.move(box.x + 40, box.y + 40);
    await page.mouse.down();
    await page.mouse.move(box.x + 140, box.y + 90, { steps: 5 });
    await page.keyboard.press("Escape");
    await page.mouse.up();
    await settle();
    expect(await kinds("region_select")).toEqual([]);
    expect(await kinds("exit_annotate")).toEqual([]);
    await page.keyboard.press("Escape");
    expect(await kinds("exit_annotate")).toEqual([]);
    await page.keyboard.press("Escape");
    expect(await kinds("exit_annotate")).toEqual([{ v: 1, kind: "exit_annotate", doc: "4.2", payload: {} }]);
    expect(await topIsOverlay(10, 10)).toBe(false);
  });

  it("hands the page back while Space is held", async () => {
    await open("/link.html");
    expect(await topIsOverlay(10, 10)).toBe(true);
    await page.keyboard.down(" ");
    expect(await topIsOverlay(10, 10)).toBe(false);
    await page.keyboard.up(" ");
    expect(await topIsOverlay(10, 10)).toBe(true);
  });

  it("turns off with the host's annotate message", async () => {
    await open("/link.html");
    await receive({ v: 1, kind: "annotate", payload: { active: false } });
    expect(await topIsOverlay(10, 10)).toBe(false);
  });
});

describe("the overlay", () => {
  it("comes back within one frame when the page removes it", async () => {
    await open("/landing.html");
    const back = await page.evaluate(
      () =>
        new Promise<boolean>((resolve) => {
          const host = Array.from(document.documentElement.children).find((child) => child.hasAttribute("popover"));
          host?.remove();
          requestAnimationFrame(() => resolve(Boolean(host?.isConnected && host.matches(":popover-open"))));
        }),
    );
    expect(back).toBe(true);
  });

  it("rises above a popover the page opens later", async () => {
    await open("/layer.html");
    await page.evaluate(() => (document.querySelector("#pop") as HTMLElement).showPopover());
    await settle();
    expect(await topIsOverlay(500, 400)).toBe(true);
  });

  it("undoes what the page does to its host", async () => {
    await open("/landing.html");
    const restored = await page.evaluate(
      () =>
        new Promise<boolean>((resolve) => {
          const host = Array.from(document.documentElement.children).find((child) => child.hasAttribute("popover")) as HTMLElement;
          host.setAttribute("inert", "");
          host.setAttribute("hidden", "");
          host.style.setProperty("display", "none", "important");
          host.setAttribute("popover", "auto");
          host.hidePopover();
          requestAnimationFrame(() =>
            resolve(
              host.matches(":popover-open") &&
                !host.hasAttribute("inert") &&
                !host.hasAttribute("hidden") &&
                host.getAttribute("popover") === "manual" &&
                getComputedStyle(host).display === "block",
            ),
          );
        }),
    );
    expect(restored).toBe(true);
    expect(await topIsOverlay(10, 10)).toBe(true);
  });

  it("stops fighting a page that removes it in a loop, then comes back", async () => {
    await open("/landing.html");
    const removals = await page.evaluate(
      () =>
        new Promise<number>((resolve) => {
          const host = Array.from(document.documentElement.children).find((child) => child.hasAttribute("popover"));
          let count = 0;
          const fight = new MutationObserver(() => {
            if (host?.isConnected) {
              count += 1;
              host.remove();
            }
          });
          fight.observe(document.documentElement, { childList: true });
          host?.remove();
          setTimeout(() => {
            fight.disconnect();
            resolve(count);
          }, 300);
        }),
    );
    expect(removals).toBeGreaterThan(0);
    expect(removals).toBeLessThanOrEqual(20);
    await page.waitForFunction(
      () => Array.from(document.documentElement.children).some((child) => child.matches(":popover-open")),
      undefined,
      { timeout: 3000 },
    );
  });

  it("is in the top layer from the start", async () => {
    await open("/landing.html");
    expect(await overlay()).toEqual({ connected: true, open: true, shadow: null });
  });
});
