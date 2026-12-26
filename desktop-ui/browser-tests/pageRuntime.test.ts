import { afterAll, beforeAll, beforeEach, describe, expect, it } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import { handle } from "../../tests/fixtures/browser/serve";

const runtime = await Bun.file(new URL("../../crates/er-desktop/src/page_runtime.js", import.meta.url).pathname).text();
const source = `window.__erSent = []; window.__erFrames = []; window.__erFrame = 0; (function tick() { window.__erFrame += 1; requestAnimationFrame(tick); })(); (${runtime.trimEnd()})((message) => { if (window.__erRefuse) return false; window.__erSent.push(JSON.parse(message)); window.__erFrames.push(window.__erFrame); return true; });`;
const openShadows = `{ const attach = Element.prototype.attachShadow; Element.prototype.attachShadow = function (init) { const root = attach.call(this, { ...init, mode: "open" }); if (this.parentNode === null && !window.__erRoot) window.__erRoot = root; return root; }; }`;

const extra: Record<string, string> = {
  "/link.html": `<!doctype html><body style="margin:0"><p><a id="docs" href="/landing.html"><span class="label">Read the ledger docs</span></a></p></body>`,
  "/big.html": `<!doctype html><body style="margin:0"><article id="big" style="height:300px">${"Northwind ledger entry. ".repeat(4000)}</article></body>`,
  "/leaky.html": `<!doctype html><body style="margin:0"><form id="leaky"><a id="next" href="/reset?email=ada%40northwind.test&amp;sig=f00d#access_token=zzz9">Reset</a><img id="pic" alt="avatar" src="/avatar.png?expires=1&amp;signature=c0ffee" srcset="/a.png?t=5eed 1x, /b.png?ab12cd 2x"><a id="bare" href="/share?9f8e7d6c" ping="/track?u=b1ab">Share</a><button id="key" aria-label="Copy deploy key d3adbeef" role="button">Copy</button><textarea id="note">hunter2-northwind</textarea></form></body>`,
  "/later.html": `<!doctype html><body style="margin:0"><main id="app"></main></body>`,
  "/tall.html": `<!doctype html><body style="margin:0"><div style="height:3000px"></div><p id="far">Far ledger entry</p><div style="height:3000px"></div></body>`,
  "/capture.html": `<!doctype html><body style="margin:0"><button id="pay" style="margin:120px 0 0 80px">Pay invoice</button><button id="void" style="margin:0 0 0 40px">Void</button><div style="height:3000px"></div></body>`,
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
const clear = () =>
  page.evaluate(() => {
    (Reflect.get(window, "__erSent") as Sent[]).splice(0);
    (Reflect.get(window, "__erFrames") as number[]).splice(0);
  });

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

interface Anchor {
  id: string;
  state: "resolved" | "missing" | "ambiguous";
  rect: Target["rect"] | null;
}

const anchors = async () => (await kinds("anchor_update")).flatMap((message) => message.payload.updates as Anchor[]);

async function latest(id: string) {
  const found = (await anchors()).filter((anchor) => anchor.id === id);
  return found[found.length - 1];
}

const markers = (items: { id: string; number: number; locator: Locator }[]) =>
  receive({ v: 1, kind: "markers", doc: "4.2", payload: { items } });

async function selectedLocator(selector: string, frame?: string): Promise<Locator> {
  await clickAt(selector, frame);
  const locator = (await selected()).locator;
  await clear();
  return locator;
}

const locatorOf = (selector: string, fingerprint = ""): Locator => ({ selector, frame_chain: [], shadow_chain: [], fingerprint });

async function until(check: () => Promise<boolean>, ms = 2000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (await check()) return true;
    await page.waitForTimeout(25);
  }
  return check();
}

describe("markers", () => {
  it("find each saved locator again in its own frame after a reload", async () => {
    await open("/frames.html");
    await page.frameLocator('iframe[title="Frame B"]').locator("button.save").waitFor();
    const a = await selectedLocator("button.save", 'iframe[title="Frame A"]');
    const b = await selectedLocator("button.save", 'iframe[title="Frame B"]');
    await open("/frames.html", false);
    await page.frameLocator('iframe[title="Frame B"]').locator("button.save").waitFor();
    await markers([
      { id: "ann-a", number: 1, locator: a },
      { id: "ann-b", number: 2, locator: b },
    ]);
    await settle();
    const boxA = await page.frameLocator('iframe[title="Frame A"]').locator("button.save").boundingBox();
    const boxB = await page.frameLocator('iframe[title="Frame B"]').locator("button.save").boundingBox();
    const first = await latest("ann-a");
    const second = await latest("ann-b");
    expect(first?.state).toBe("resolved");
    expect(second?.state).toBe("resolved");
    near(first?.rect ?? undefined, boxA);
    near(second?.rect ?? undefined, boxB);
  });

  it("find an open shadow root's target again after a reload", async () => {
    await open("/shadow.html");
    const inner = await selectedLocator("open-example >> button.inner");
    await open("/shadow.html", false);
    await markers([{ id: "ann-inner", number: 4, locator: inner }]);
    await settle();
    const box = await page.locator("open-example >> button.inner").boundingBox();
    const anchor = await latest("ann-inner");
    expect(anchor?.state).toBe("resolved");
    near(anchor?.rect ?? undefined, box);
  });

  it("say missing or ambiguous and never take the first match", async () => {
    await open("/nested-scroll.html", false);
    await markers([
      { id: "gone", number: 1, locator: locatorOf("#nowhere") },
      { id: "many", number: 2, locator: locatorOf("button.item") },
      { id: "seventh", number: 3, locator: locatorOf("button.item", "button||Item 7") },
      { id: "framed", number: 4, locator: { ...locatorOf("button"), frame_chain: ["#scroller"] } },
      { id: "bad", number: 5, locator: locatorOf("[[") },
    ]);
    await settle();
    expect((await latest("gone"))?.state).toBe("missing");
    expect((await latest("gone"))?.rect).toBeNull();
    expect((await latest("many"))?.state).toBe("ambiguous");
    expect((await latest("seventh"))?.state).toBe("resolved");
    expect((await latest("framed"))?.state).toBe("missing");
    expect((await latest("bad"))?.state).toBe("missing");
  });

  it("say ambiguous past 64 matches, even with a fingerprint that would pick one", async () => {
    await open("/nested-scroll.html", false);
    await page.evaluate(() => {
      const list = document.createElement("div");
      for (let i = 1; i <= 65; i += 1) {
        const cell = document.createElement("span");
        cell.className = "cell";
        cell.textContent = i === 33 ? "Balance" : `Row ${i}`;
        list.append(cell);
      }
      document.body.append(list);
    });
    await markers([{ id: "crowded", number: 1, locator: locatorOf("span.cell", "span||Balance") }]);
    await settle();
    expect((await latest("crowded"))?.state).toBe("ambiguous");
    await page.evaluate(() => document.querySelector("span.cell")?.remove());
    expect(await until(async () => (await latest("crowded"))?.state === "resolved")).toBe(true);
  });

  it("drop markers sent for another document", async () => {
    await open("/nested-scroll.html", false);
    await receive({ v: 1, kind: "markers", doc: "4.1", payload: { items: [{ id: "old", number: 1, locator: locatorOf("#scroller") }] } });
    await receive({ v: 1, kind: "markers", payload: { items: [{ id: "none", number: 1, locator: locatorOf("#scroller") }] } });
    await settle();
    expect(await kinds("anchor_update")).toEqual([]);
  });

  it("follow a target in a nested scroller with at most one update a frame", async () => {
    await open("/nested-scroll.html", false);
    await markers([{ id: "seventh", number: 1, locator: locatorOf("button.item", "button||Item 7") }]);
    await settle();
    const before = (await latest("seventh"))?.rect?.top ?? 0;
    const box = await page.locator("#scroller").boundingBox();
    if (!box) throw new Error("no scroller");
    await page.mouse.move(box.x + 50, box.y + 50);
    for (let i = 0; i < 8; i += 1) await page.mouse.wheel(0, 40);
    await page.waitForTimeout(200);
    await settle();
    const item = await page.locator("button.item").nth(6).boundingBox();
    const after = await latest("seventh");
    expect(after?.rect?.top).toBeLessThan(before);
    near(after?.rect ?? undefined, item);
    const frames = await page.evaluate(() => {
      const messages = Reflect.get(window, "__erSent") as Sent[];
      const at = Reflect.get(window, "__erFrames") as number[];
      return messages.flatMap((message, i) => (message.kind === "anchor_update" ? [at[i]] : []));
    });
    expect(frames.length).toBeGreaterThan(1);
    expect(new Set(frames).size).toBe(frames.length);
  });

  it("find a target the page renders later", async () => {
    await open("/later.html", false);
    await markers([{ id: "late", number: 1, locator: locatorOf("#total") }]);
    await settle();
    expect((await latest("late"))?.state).toBe("missing");
    await page.evaluate(() => {
      (document.querySelector("#app") as HTMLElement).innerHTML = '<p id="total">Total: 42</p>';
    });
    expect(await until(async () => (await latest("late"))?.state === "resolved")).toBe(true);
    await page.evaluate(() => document.querySelector("#total")?.remove());
    expect(await until(async () => (await latest("late"))?.state === "missing")).toBe(true);
  });

  it("send every anchor again on reanchor, and nothing for markers cleared", async () => {
    await open("/nested-scroll.html", false);
    await markers([{ id: "seventh", number: 1, locator: locatorOf("button.item", "button||Item 7") }]);
    await settle();
    await clear();
    await settle();
    expect(await kinds("anchor_update")).toEqual([]);
    await receive({ v: 1, kind: "reanchor", payload: {} });
    await settle();
    expect((await anchors()).map((anchor) => anchor.id)).toEqual(["seventh"]);
    await markers([]);
    await clear();
    await page.mouse.wheel(0, 200);
    await settle();
    expect(await kinds("anchor_update")).toEqual([]);
  });

  it("ignore an item that is not a marker", async () => {
    await open("/nested-scroll.html", false);
    await receive({
      v: 1,
      kind: "markers",
      doc: "4.2",
      payload: {
        items: [
          { id: "zero", number: 0, locator: locatorOf("#scroller") },
          { id: "nolocator", number: 1 },
          { id: 7, number: 1, locator: locatorOf("#scroller") },
          { id: "ok", number: 2, locator: locatorOf("#scroller") },
        ],
      },
    });
    await settle();
    expect((await anchors()).map((anchor) => anchor.id)).toEqual(["ok"]);
  });

  it("draw the saved number, and the selection gives up its new marker for it", async () => {
    await page.close();
    page = await browser.newPage({ viewport: { width: 1000, height: 800 } });
    await page.addInitScript({ content: openShadows });
    await page.addInitScript({ content: source });
    await open("/link.html");
    const locator = await selectedLocator("span.label");
    const shown = () =>
      page.evaluate(() => {
        const root = Reflect.get(window, "__erRoot") as ShadowRoot;
        return Array.from(root.children)
          .filter((child) => getComputedStyle(child).display !== "none" && child.textContent !== "")
          .map((child) => child.textContent);
      });
    await settle();
    expect(await shown()).toEqual(["new"]);
    await markers([{ id: "ann-docs", number: 3, locator }]);
    await settle();
    expect(await shown()).toEqual(["3"]);
    await markers([]);
    await settle();
    expect(await shown()).toEqual(["new"]);
  });
});

const refuse = (on: boolean) => page.evaluate((value) => Reflect.set(window, "__erRefuse", value), on);

describe("sending to the host", () => {
  it("keeps a message the host refused and sends it once the host takes it", async () => {
    await open("/later.html", false);
    await refuse(true);
    await markers([{ id: "late", number: 1, locator: locatorOf("#total") }]);
    await settle();
    expect(await kinds("anchor_update")).toEqual([]);
    await refuse(false);
    expect(await until(async () => (await latest("late"))?.state === "missing")).toBe(true);
    expect((await anchors()).map((anchor) => anchor.id)).toEqual(["late"]);
  });

  it("drops what it holds past the retry limit, then sends every anchor again", async () => {
    await open("/later.html", false);
    await refuse(true);
    await markers([{ id: "app", number: 1, locator: locatorOf("#app") }]);
    await settle();
    await page.waitForTimeout(2600);
    await refuse(false);
    await page.waitForTimeout(200);
    expect(await kinds("anchor_update")).toEqual([]);
    await page.evaluate(() => document.body.append(document.createElement("span")));
    expect(await until(async () => (await latest("app"))?.state === "resolved")).toBe(true);
  });
});

describe("the selection's anchor", () => {
  it("says missing when the page removes the target and resolved when it renders it again", async () => {
    await open("/later.html");
    await page.evaluate(() => {
      (document.querySelector("#app") as HTMLElement).innerHTML = '<p id="total">Total: 42</p>';
    });
    await clickAt("#total");
    await clear();
    await page.evaluate(() => document.querySelector("#total")?.remove());
    expect(await until(async () => (await latest("selection"))?.state === "missing")).toBe(true);
    await page.evaluate(() => {
      (document.querySelector("#app") as HTMLElement).innerHTML = '<p id="total">Total: 43</p>';
    });
    expect(await until(async () => (await latest("selection"))?.state === "resolved")).toBe(true);
    expect((await anchors()).every((anchor) => anchor.id === "selection" && anchor.rect === null)).toBe(true);
  });
});

describe("scrolling to a marker", () => {
  const inView = () =>
    page.evaluate(() => {
      const box = document.querySelector("#far")?.getBoundingClientRect();
      return box !== undefined && box.top >= 0 && box.bottom <= window.innerHeight;
    });

  it("brings the marker's target into view, only for its own document and a known note", async () => {
    await open("/tall.html", false);
    await markers([{ id: "ui-far", number: 1, locator: locatorOf("#far") }]);
    await settle();
    expect(await inView()).toBe(false);
    await receive({ v: 1, kind: "scroll_to_marker", doc: "4.1", payload: { id: "ui-far" } });
    await receive({ v: 1, kind: "scroll_to_marker", doc: "4.2", payload: { id: "ui-other" } });
    await receive({ v: 1, kind: "scroll_to_marker", doc: "4.2", payload: { id: 7 } });
    await settle();
    expect(await page.evaluate(() => window.scrollY)).toBe(0);
    await receive({ v: 1, kind: "scroll_to_marker", doc: "4.2", payload: { id: "ui-far" } });
    expect(await until(inView)).toBe(true);
  });
});

describe("capture mode", () => {
  const visible = () =>
    page.evaluate(() => {
      const root = Reflect.get(window, "__erRoot") as ShadowRoot;
      const parts = Array.from(root.children).filter((child) => getComputedStyle(child).display !== "none");
      return {
        labels: parts.filter((child) => child.textContent !== "").map((child) => child.textContent),
        hover: parts.some((child) => getComputedStyle(child).borderTopColor === "rgba(99, 179, 237, 0.9)"),
        cursor: parts.map((child) => getComputedStyle(child).cursor).filter((cursor) => cursor !== "auto"),
      };
    });
  const ready = async (req: string) => (await sent()).filter((m) => m.kind === "capture_ready" && Reflect.get(m, "req") === req);
  type Pin = { locator: Locator | null; rect: Target["rect"]; scroll?: { x: number; y: number } };
  let pay: Pin;
  const prepare = (req: string, number: number, doc = "4.2", target: Pin = pay) =>
    receive({ v: 1, kind: "prepare_capture", doc, payload: { req, number, locator: target.locator, rect: target.rect, ...(target.scroll ? { scroll: target.scroll } : {}) } });
  const answered = async (req: string, count = 1) => until(async () => (await ready(req)).length === count);

  async function capturePage() {
    await page.close();
    page = await browser.newPage({ viewport: { width: 1000, height: 800 } });
    await page.addInitScript({ content: openShadows });
    await page.addInitScript({ content: source });
    await open("/capture.html");
    const saved = await selectedLocator("#void");
    await markers([{ id: "ann-void", number: 1, locator: saved }]);
    await clickAt("#pay");
    const picked = await selected();
    pay = { locator: picked.locator, rect: picked.rect };
    await clear();
    const box = await page.locator("#void").boundingBox();
    if (box) await page.mouse.move(box.x + 2, box.y + 2);
    await settle();
  }

  it("hides the hover box, the cursor and every other marker, then replies with the page's geometry", async () => {
    await capturePage();
    const before = await visible();
    expect(before.labels.sort()).toEqual(["1", "new"]);
    expect(before.hover).toBe(true);
    expect(before.cursor).toContain("crosshair");
    await prepare("cap-1", 4);
    expect(await answered("cap-1")).toBe(true);
    const during = await visible();
    expect(during.labels).toEqual(["4"]);
    expect(during.hover).toBe(false);
    expect(during.cursor).not.toContain("crosshair");
    const reply = (await ready("cap-1"))[0];
    const payload = reply.payload as Record<string, unknown>;
    expect(reply.doc).toBe("4.2");
    expect(payload.skip).toBeNull();
    const size = await page.evaluate(() => ({ width: innerWidth, height: innerHeight }));
    expect(payload.viewport).toEqual(size);
    near(payload.target_rect as Target["rect"], await page.locator("#pay").boundingBox());
    const marker = payload.marker_rect as Target["rect"];
    expect(marker.width).toBeGreaterThan(0);
    expect(typeof payload.geometry_rev).toBe("number");
    expect(payload.scale).toBe(await page.evaluate(() => devicePixelRatio));
  });

  it("pictures the draft's own target after another click and after the selection clears", async () => {
    await capturePage();
    await clickAt("#void");
    await clear();
    await prepare("cap-6", 2);
    expect(await answered("cap-6")).toBe(true);
    near((await ready("cap-6"))[0].payload.target_rect as Target["rect"], await page.locator("#pay").boundingBox());
    await receive({ v: 1, kind: "clear_capture", payload: { req: "cap-6" } });
    await receive({ v: 1, kind: "selection_cleared", payload: {} });
    await settle();
    await prepare("cap-7", 2);
    expect(await answered("cap-7")).toBe(true);
    const again = (await ready("cap-7"))[0].payload;
    expect(again.skip).toBeNull();
    near(again.target_rect as Target["rect"], await page.locator("#pay").boundingBox());
  });

  it("refuses a target that no longer resolves", async () => {
    await capturePage();
    await prepare("cap-8", 2, "4.2", { locator: locatorOf("#gone"), rect: pay.rect });
    expect(await answered("cap-8")).toBe(true);
    expect((await ready("cap-8"))[0].payload.skip).toBe("target_missing");
    await prepare("cap-9", 2, "4.2", { locator: null, rect: { left: 1, top: 2, width: 3, height: 4 } });
    expect(await answered("cap-9")).toBe(true);
    expect((await ready("cap-9"))[0].payload.skip).toBe("target_missing");
  });

  it("keeps a region where the page put it when the page scrolls", async () => {
    await capturePage();
    await page.mouse.move(400, 300);
    await page.mouse.down();
    await page.mouse.move(500, 360, { steps: 5 });
    await page.mouse.up();
    await settle();
    const region = (await kinds("region_select"))[0].payload.rect as Target["rect"];
    await clear();
    await page.evaluate(() => window.scrollBy(0, 40));
    await settle();
    await prepare("cap-10", 2, "4.2", { locator: null, rect: region });
    expect(await answered("cap-10")).toBe(true);
    const payload = (await ready("cap-10"))[0].payload;
    expect(payload.skip).toBeNull();
    near(payload.target_rect as Target["rect"], { x: region.left, y: region.top - 40, width: region.width, height: region.height });
  });

  it("tells two regions with the same rect apart by the scroll they were drawn at", async () => {
    await capturePage();
    const drag = async () => {
      await page.mouse.move(400, 300);
      await page.mouse.down();
      await page.mouse.move(500, 360, { steps: 5 });
      await page.mouse.up();
      await settle();
    };
    await drag();
    await page.evaluate(() => window.scrollBy(0, 40));
    await settle();
    await drag();
    const [first, later] = (await kinds("region_select")).map((m) => m.payload as { rect: Target["rect"]; scroll: { x: number; y: number } });
    expect(later.rect).toEqual(first.rect);
    expect(later.scroll.y - first.scroll.y).toBe(40);
    await prepare("cap-12", 2, "4.2", { locator: null, rect: first.rect, scroll: first.scroll });
    expect(await answered("cap-12")).toBe(true);
    const payload = (await ready("cap-12"))[0].payload;
    expect(payload.skip).toBeNull();
    near(payload.target_rect as Target["rect"], { x: first.rect.left, y: first.rect.top - 40, width: first.rect.width, height: first.rect.height });
  });

  it("ignores an older request once a newer one owns capture mode", async () => {
    await capturePage();
    await prepare("cap-a", 4);
    expect(await answered("cap-a")).toBe(true);
    await prepare("cap-b", 5);
    expect(await answered("cap-b")).toBe(true);
    await prepare("cap-a", 4);
    await settle();
    await settle();
    expect(await ready("cap-a")).toHaveLength(1);
    expect((await visible()).labels).toEqual(["5"]);
    await receive({ v: 1, kind: "clear_capture", payload: { req: "cap-a" } });
    await settle();
    expect((await visible()).labels).toEqual(["5"]);
    await receive({ v: 1, kind: "clear_capture", payload: { req: "cap-b" } });
    await settle();
    expect((await visible()).labels.sort()).toEqual(["1", "new"]);
    await prepare("cap-a", 4);
    await settle();
    await settle();
    expect(await ready("cap-a")).toHaveLength(1);
    expect((await visible()).labels.sort()).toEqual(["1", "new"]);
  });

  it("restores the page on clear_capture for its own request only", async () => {
    await capturePage();
    await prepare("cap-2", 4);
    expect(await answered("cap-2")).toBe(true);
    await receive({ v: 1, kind: "clear_capture", payload: { req: "cap-other" } });
    await settle();
    expect((await visible()).labels).toEqual(["4"]);
    await receive({ v: 1, kind: "clear_capture", payload: { req: "cap-2" } });
    await settle();
    const after = await visible();
    expect(after.labels.sort()).toEqual(["1", "new"]);
    expect(after.cursor).toContain("crosshair");
  });

  it("restores the page by itself when the host never clears it", async () => {
    await capturePage();
    await page.clock.install();
    await prepare("cap-11", 4);
    await page.clock.runFor(100);
    expect(await ready("cap-11")).toHaveLength(1);
    expect((await visible()).labels).toEqual(["4"]);
    await page.clock.runFor(7000);
    expect((await visible()).labels).toEqual(["4"]);
    await page.clock.runFor(1100);
    const after = await visible();
    expect(after.labels.sort()).toEqual(["1", "new"]);
    expect(after.cursor).toContain("crosshair");
  });

  it("bumps geometry_rev when the page scrolls during a capture", async () => {
    await capturePage();
    await prepare("cap-3", 2);
    expect(await answered("cap-3")).toBe(true);
    const first = (await ready("cap-3"))[0].payload.geometry_rev as number;
    await prepare("cap-3", 2);
    expect(await answered("cap-3", 2)).toBe(true);
    expect((await ready("cap-3"))[1].payload.geometry_rev).toBe(first);
    await page.evaluate(() => window.scrollBy(0, 40));
    await settle();
    await prepare("cap-3", 2);
    expect(await answered("cap-3", 3)).toBe(true);
    expect((await ready("cap-3"))[2].payload.geometry_rev as number).toBeGreaterThan(first);
  });

  it("skips a target that is off screen and ignores a capture for another document", async () => {
    await capturePage();
    await prepare("cap-4", 1, "4.1");
    await settle();
    await settle();
    expect(await ready("cap-4")).toEqual([]);
    expect((await visible()).labels.sort()).toEqual(["1", "new"]);
    await page.evaluate(() => window.scrollTo(0, 2000));
    await settle();
    await prepare("cap-5", 1);
    expect(await answered("cap-5")).toBe(true);
    expect((await ready("cap-5"))[0].payload.skip).toBe("offscreen");
  });
});
