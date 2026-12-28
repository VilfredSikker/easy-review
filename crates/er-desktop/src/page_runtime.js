(function (send) {
  "use strict";
  if (window !== window.top) return;
  if (Object.prototype.hasOwnProperty.call(window, "__erRuntime")) return;

  const VERSION = 1;
  const DRAG_PX = 4;
  const STRING_BYTES = 4096;
  const DOM_CONTEXT_BYTES = 24 * 1024;
  const MAX_COORDINATE = 1e6;
  const MAX_CHAIN = 32;
  const LOCATION_POLL_MS = 500;
  const RETRY_MS = 50;
  const RETRY_LIMIT = 40;
  const PENDING_LIMIT = 32;
  const SVG_NS = "http://www.w3.org/2000/svg";
  const INTERACTIVE = [
    "a[href]",
    "button",
    "input",
    "select",
    "textarea",
    "summary",
    "label",
    "[role=button]",
    "[role=link]",
    "[role=checkbox]",
    "[role=radio]",
    "[role=switch]",
    "[role=tab]",
    "[role=menuitem]",
    "[role=option]",
    "[contenteditable='']",
    "[contenteditable=true]",
  ].join(",");
  const KEPT_ATTRIBUTES = [
    "id",
    "class",
    "role",
    "aria-label",
    "aria-describedby",
    "aria-labelledby",
    "title",
    "placeholder",
    "name",
    "type",
    "href",
    "src",
    "alt",
    "data-testid",
    "data-test",
    "data-cy",
  ];
  const SECRET = /pass|secret|token|auth|session|csrf|xsrf|nonce|credential|api[-_]?key|private|otp|cookie|jwt|bearer/i;
  const SECRET_WORD = /(?:^|[^a-z])(?:key|sig|signature|code|access)(?:[^a-z]|$)/i;
  const URL_ATTRIBUTES = new Set(["href", "src", "action", "formaction", "poster", "data", "xlink:href", "srcset", "ping"]);
  const RESTORE_LIMIT = 20;
  const RESTORE_WINDOW_MS = 1000;
  const MARKER_LIMIT = 256;
  const RESOLVE_MS = 100;
  const MATCH_LIMIT = 64;
  const SELECTION_ID = "selection";
  const CAPTURE_LIMIT_MS = 8000;
  const REGION_LIMIT = 8;
  const RETIRED_LIMIT = 16;
  const encoder = new TextEncoder();

  const state = {
    doc: "",
    href: location.href,
    active: false,
    suspended: false,
    press: null,
    hover: null,
    selection: null,
    point: null,
    frame: 0,
    markers: [],
    resolveDue: false,
    resolvedAt: 0,
    resolveTimer: 0,
    pending: [],
    retries: 0,
    retryTimer: 0,
    capture: null,
    geometryRev: 0,
    regions: [],
    retired: [],
  };

  function bytes(text) {
    return encoder.encode(text).length;
  }

  function flush() {
    state.retryTimer = 0;
    while (state.pending.length > 0) {
      if (send(state.pending[0]) === false) {
        state.retries += 1;
        if (state.retries > RETRY_LIMIT) {
          state.pending.length = 0;
          forgetSent();
          return;
        }
        state.retryTimer = setTimeout(flush, RETRY_MS);
        return;
      }
      state.pending.shift();
      state.retries = 0;
    }
  }

  function post(kind, payload, req) {
    if (kind !== "hello" && state.doc === "") return false;
    if (state.pending.length >= PENDING_LIMIT && state.pending.shift().includes('"kind":"anchor_update"')) {
      forgetSent();
    }
    const envelope = { v: VERSION, kind, doc: state.doc, payload };
    if (typeof req === "string") envelope.req = req;
    state.pending.push(JSON.stringify(envelope));
    if (state.retryTimer === 0) flush();
    return true;
  }

  function forgetSent() {
    for (const marker of state.markers) marker.sent = null;
    if (state.selection) state.selection.sent = null;
  }

  function coordinate(value) {
    const rounded = Math.round(value * 100) / 100;
    if (!Number.isFinite(rounded)) return 0;
    return Math.max(-MAX_COORDINATE, Math.min(MAX_COORDINATE, rounded));
  }

  function size(value) {
    return Math.max(0, coordinate(value));
  }

  function wireRect(rect) {
    return {
      left: coordinate(rect.left),
      top: coordinate(rect.top),
      width: size(rect.width),
      height: size(rect.height),
    };
  }

  function cleanText(value, max) {
    const text = String(value || "").replace(/\s+/g, " ").trim();
    return text.length > max ? `${text.slice(0, max - 1)}…` : text;
  }

  function isElement(node) {
    return Boolean(node) && node.nodeType === 1;
  }

  function isFrame(element) {
    return element.localName === "iframe" || element.localName === "frame";
  }

  function isEditable(element) {
    if (!isElement(element)) return false;
    if (element.isContentEditable) return true;
    return element.localName === "input" || element.localName === "textarea" || element.localName === "select";
  }

  function frameDocument(frame) {
    try {
      const inner = frame.contentDocument;
      return inner && inner.documentElement ? inner : null;
    } catch {
      return null;
    }
  }

  function isClosedHost(element) {
    if (!element.localName.includes("-") || element.shadowRoot) return false;
    if (element.childNodes.length > 0) return false;
    const rect = element.getBoundingClientRect();
    return rect.width > 0 && rect.height > 0;
  }

  function contentOffset(frame) {
    const rect = frame.getBoundingClientRect();
    const style = frame.ownerDocument.defaultView.getComputedStyle(frame);
    return {
      left: rect.left + frame.clientLeft + (parseFloat(style.paddingLeft) || 0),
      top: rect.top + frame.clientTop + (parseFloat(style.paddingTop) || 0),
    };
  }

  function framesOffset(frames) {
    let left = 0;
    let top = 0;
    for (const frame of frames) {
      const offset = contentOffset(frame);
      left += offset.left;
      top += offset.top;
    }
    return { left, top };
  }

  function topRect(element, frames) {
    const rect = element.getBoundingClientRect();
    const offset = framesOffset(frames);
    return { left: rect.left + offset.left, top: rect.top + offset.top, width: rect.width, height: rect.height };
  }

  function promote(element) {
    const interactive = element.closest(INTERACTIVE);
    if (interactive) return interactive;
    if (element.namespaceURI === SVG_NS && element.localName !== "svg") {
      let svg = element.ownerSVGElement;
      while (svg && svg.ownerSVGElement) svg = svg.ownerSVGElement;
      return svg || element;
    }
    return element;
  }

  function topmost(scope, x, y) {
    const inner = scope.nodeType === 11;
    for (const hit of scope.elementsFromPoint(x, y)) {
      if (hit === host) continue;
      if (inner && !scope.contains(hit)) continue;
      return hit;
    }
    return null;
  }

  function pick(x, y) {
    const frames = [];
    const shadows = [];
    let left = 0;
    let top = 0;
    let element = topmost(document, x, y);
    while (element && frames.length + shadows.length < MAX_CHAIN) {
      if (element.shadowRoot) {
        const inner = topmost(element.shadowRoot, x - left, y - top);
        if (inner) {
          shadows.push(element);
          element = inner;
          continue;
        }
      }
      if (isClosedHost(element)) return { element, frames, shadows, limitation: "closed_shadow_root" };
      if (isFrame(element) && shadows.length === 0) {
        const inner = frameDocument(element);
        if (!inner) return { element, frames, shadows, limitation: "cross_origin_frame" };
        const offset = contentOffset(element);
        left += offset.left;
        top += offset.top;
        frames.push(element);
        element = topmost(inner, x - left, y - top);
        continue;
      }
      return { element: promote(element), frames, shadows, limitation: null };
    }
    return null;
  }

  function unique(scope, selector) {
    try {
      return scope.querySelectorAll(selector).length === 1;
    } catch {
      return false;
    }
  }

  function segment(element) {
    let part = CSS.escape(element.localName);
    for (const name of Array.from(element.classList).slice(0, 2)) part += `.${CSS.escape(name)}`;
    const parent = element.parentNode;
    if (parent && parent.children) {
      const same = Array.from(parent.children).filter((child) => child.localName === element.localName);
      if (same.length > 1) part += `:nth-of-type(${same.indexOf(element) + 1})`;
    }
    return part;
  }

  function selectorIn(element) {
    const scope = element.getRootNode();
    const parts = [];
    let current = element;
    while (isElement(current)) {
      const id = current.getAttribute("id");
      if (id) {
        const byId = `#${CSS.escape(id)}`;
        if (unique(scope, byId)) {
          parts.unshift(byId);
          return parts.join(" > ");
        }
      }
      parts.unshift(segment(current));
      const candidate = parts.join(" > ");
      if (unique(scope, candidate)) return candidate;
      current = current.parentElement;
    }
    return parts.join(" > ");
  }

  function ownText(element, max) {
    if (element.localName === "input" || element.localName === "textarea") return "";
    return cleanText(element.innerText || element.textContent || "", max);
  }

  function visibleText(element) {
    return ownText(element, 180);
  }

  function summary(element) {
    const tag = element.localName;
    const label =
      safeText(element.getAttribute("aria-label")) ||
      safeText(element.getAttribute("title")) ||
      safeText(element.getAttribute("placeholder")) ||
      ownText(element, 80);
    return label ? `${tag}: ${cleanText(label, 160)}` : tag;
  }

  function fingerprint(element) {
    return [element.localName, element.getAttribute("role") || "", ownText(element, 64)].join("|");
  }

  function secret(text) {
    return SECRET.test(text) || SECRET_WORD.test(text.replace(/([a-z])([A-Z])/g, "$1 $2"));
  }

  function withoutValues(part) {
    return part
      .split("&")
      .map((pair) => (pair.includes("=") ? `${pair.slice(0, pair.indexOf("="))}=` : ""))
      .join("&");
  }

  function scrubUrl(value) {
    const hashAt = value.indexOf("#");
    let rest = hashAt < 0 ? value : value.slice(0, hashAt);
    let hash = hashAt < 0 ? null : value.slice(hashAt + 1);
    const queryAt = rest.indexOf("?");
    if (queryAt >= 0) rest = `${rest.slice(0, queryAt)}?${withoutValues(rest.slice(queryAt + 1))}`;
    if (hash !== null && hash.includes("=")) hash = withoutValues(hash);
    return hash === null ? rest : `${rest}#${hash}`;
  }

  function cleanAttribute(name, value) {
    if (name === "srcset") {
      return value
        .split(",")
        .map((candidate) => candidate.trim().replace(/^\S+/, (url) => scrubUrl(url)))
        .join(", ");
    }
    if (name === "ping") return value.split(/\s+/).map(scrubUrl).join(" ");
    return URL_ATTRIBUTES.has(name) ? scrubUrl(value) : value;
  }

  function secretAttribute(name, value) {
    return secret(URL_ATTRIBUTES.has(name) ? value.replace(/[?#][^\s,]*/g, "") : value);
  }

  function keptAttributes(element) {
    const out = {};
    for (const name of KEPT_ATTRIBUTES) {
      const value = element.getAttribute(name);
      if (value === null || value === "") continue;
      const kept = cleanAttribute(name, value);
      if (secretAttribute(name, kept) && name !== "class" && name !== "type") continue;
      out[name] = cleanText(kept, 240);
    }
    return out;
  }

  function safeText(value) {
    if (value === null || value === "" || secret(value)) return null;
    return cleanText(value, 240);
  }

  function shortNode(element) {
    return {
      tag: element.localName,
      id: element.getAttribute("id") || null,
      classes: Array.from(element.classList).slice(0, 8),
      role: safeText(element.getAttribute("role")),
      aria_label: safeText(element.getAttribute("aria-label")),
      text: visibleText(element),
      attrs: keptAttributes(element),
    };
  }

  function parentChain(element) {
    const chain = [];
    let current = element.parentElement;
    while (current && chain.length < 5) {
      chain.push(shortNode(current));
      current = current.parentElement;
    }
    return chain;
  }

  function scrubbed(element) {
    const copy = element.cloneNode(true);
    const nodes = [copy, ...copy.querySelectorAll("*")];
    for (const node of nodes) {
      if (node.localName === "script" || node.localName === "style" || node.localName === "textarea") {
        node.textContent = "";
      }
      for (const attribute of Array.from(node.attributes)) {
        const name = attribute.name;
        const value = cleanAttribute(name, attribute.value);
        if (name === "value" || name.startsWith("on") || secret(name) || secretAttribute(name, value)) {
          node.removeAttribute(name);
        } else if (value !== attribute.value) {
          node.setAttribute(name, value);
        }
      }
    }
    return copy.outerHTML;
  }

  function domContext(element, selector, rect) {
    const parent = element.parentElement;
    const context = {
      selector,
      summary: summary(element),
      node: shortNode(element),
      rect,
      parent_chain: parentChain(element),
      nearby_text: cleanText(parent ? parent.innerText || parent.textContent || "" : "", 500),
      outer_html: element.getElementsByTagName("*").length > 400 ? null : cleanText(scrubbed(element), 1200),
    };
    for (const field of ["outer_html", "nearby_text", "parent_chain"]) {
      const json = JSON.stringify(context);
      if (bytes(json) <= DOM_CONTEXT_BYTES) return json;
      context[field] = field === "parent_chain" ? [] : null;
    }
    const json = JSON.stringify(context);
    return bytes(json) <= DOM_CONTEXT_BYTES ? json : null;
  }

  function describe(hit, withContext) {
    const element = hit.element;
    const locator = {
      selector: selectorIn(element),
      frame_chain: hit.frames.map(selectorIn),
      shadow_chain: hit.shadows.map(selectorIn),
      fingerprint: cleanText(fingerprint(element), 1024),
    };
    const strings = [locator.selector, ...locator.frame_chain, ...locator.shadow_chain];
    if (strings.some((text) => bytes(text) > STRING_BYTES)) return null;
    const rect = wireRect(topRect(element, hit.frames));
    return {
      locator,
      description: summary(element),
      rect,
      dom_context: withContext ? domContext(element, locator.selector, rect) : null,
    };
  }

  const host = document.createElement("div");
  const root = host.attachShadow({ mode: "closed" });

  function paint(element, styles) {
    for (const name of Object.keys(styles)) element.style.setProperty(name, styles[name], "important");
  }

  function part(styles) {
    const element = document.createElement("div");
    paint(element, { all: "initial", position: "absolute", "box-sizing": "border-box", "pointer-events": "none", display: "none" });
    paint(element, styles);
    root.appendChild(element);
    return element;
  }

  host.setAttribute("popover", "manual");
  paint(host, {
    all: "initial",
    position: "fixed",
    inset: "0",
    width: "100vw",
    height: "100vh",
    "max-width": "none",
    "max-height": "none",
    margin: "0",
    padding: "0",
    border: "0",
    background: "transparent",
    overflow: "visible",
    "pointer-events": "none",
    "z-index": "2147483647",
    display: "block",
  });
  const HOST_STYLE = host.style.cssText;
  const layer = part({ inset: "0", display: "block", cursor: "crosshair" });
  const hoverBox = part({ border: "2px solid rgba(99,179,237,0.9)", background: "rgba(99,179,237,0.08)", "border-radius": "2px" });
  const selectionBox = part({ border: "2px solid #f2843c", "border-radius": "2px" });
  const regionBox = part({ border: "2px dashed #f2843c", background: "rgba(242,132,60,0.08)" });
  const newMarker = part({
    "min-width": "22px",
    height: "18px",
    padding: "0 6px",
    "border-radius": "9px",
    background: "#f2843c",
    color: "#1a0e05",
    font: "600 11px/18px -apple-system, BlinkMacSystemFont, sans-serif",
    "text-align": "center",
    "white-space": "nowrap",
  });
  newMarker.textContent = "new";

  function place(element, rect) {
    if (!rect) {
      element.style.setProperty("display", "none", "important");
      return;
    }
    paint(element, {
      display: "block",
      left: `${rect.left}px`,
      top: `${rect.top}px`,
      width: `${rect.width}px`,
      height: `${rect.height}px`,
    });
  }

  function placeMarker(rect) {
    if (!rect) {
      newMarker.style.setProperty("display", "none", "important");
      return;
    }
    paint(newMarker, {
      display: "block",
      left: `${Math.max(0, rect.left + rect.width - 12)}px`,
      top: `${Math.max(0, rect.top - 9)}px`,
    });
  }

  function isOpen() {
    try {
      return host.matches(":popover-open");
    } catch {
      return false;
    }
  }

  function show() {
    try {
      if (!isOpen()) host.showPopover();
    } catch {
      return;
    }
  }

  let observed = null;
  let restores = { since: 0, count: 0, timer: 0 };
  const watcher = new MutationObserver(restore);

  function intact() {
    const html = document.documentElement;
    return (
      host.parentNode === html &&
      isOpen() &&
      host.getAttribute("popover") === "manual" &&
      !host.hasAttribute("inert") &&
      !host.hasAttribute("hidden") &&
      host.style.cssText === HOST_STYLE
    );
  }

  function restore() {
    if (intact()) return;
    const now = Date.now();
    if (now - restores.since > RESTORE_WINDOW_MS) restores = { since: now, count: 0, timer: restores.timer };
    if (restores.count >= RESTORE_LIMIT) {
      if (!restores.timer) {
        restores.timer = setTimeout(() => {
          restores.timer = 0;
          restore();
        }, RESTORE_WINDOW_MS);
      }
      return;
    }
    restores.count += 1;
    mount();
  }

  function mount() {
    const html = document.documentElement;
    if (!html) return;
    if (host.getAttribute("popover") !== "manual") host.setAttribute("popover", "manual");
    host.removeAttribute("inert");
    host.removeAttribute("hidden");
    if (host.style.cssText !== HOST_STYLE) host.style.cssText = HOST_STYLE;
    if (host.parentNode !== html) html.appendChild(host);
    show();
    if (observed !== html) {
      watcher.observe(html, { childList: true });
      watcher.observe(host, { attributes: true, attributeFilter: ["style", "popover", "inert", "hidden"] });
      observed = html;
    }
  }

  function raise() {
    if (!host.isConnected) {
      mount();
      return;
    }
    try {
      if (isOpen()) host.hidePopover();
      host.showPopover();
    } catch {
      return;
    }
  }

  watcher.observe(document, { childList: true });
  mount();

  function selectionRect(selection) {
    if (!selection.element) return selection.locator ? null : selection.rect;
    if (!selection.element.isConnected) return null;
    return wireRect(topRect(selection.element, selection.frames));
  }

  function draw() {
    state.frame = 0;
    const capturing = state.capture !== null;
    if (state.press && state.press.dragging && !capturing) {
      place(regionBox, state.press.rect);
    } else {
      place(regionBox, null);
    }
    if (state.active && !state.suspended && !state.press && state.point && !capturing) {
      hoverAt(state.point.x, state.point.y);
    }
    place(hoverBox, state.hover && !capturing ? wireRect(topRect(state.hover.element, state.hover.frames)) : null);
    let rect = state.selection ? selectionRect(state.selection) : null;
    if (capturing) rect = captureRect(state.capture);
    place(selectionBox, rect);
    placeMarker(state.selection && state.selection.saved && !capturing ? null : rect);
    if (state.resolveDue) resolveMarkers();
    drawMarkers();
  }

  function schedule() {
    if (state.frame === 0) state.frame = requestAnimationFrame(draw);
  }

  function sameLocator(a, b) {
    return (
      Boolean(a) &&
      Boolean(b) &&
      a.selector === b.selector &&
      a.frame_chain.length === b.frame_chain.length &&
      a.shadow_chain.length === b.shadow_chain.length &&
      a.frame_chain.every((part, i) => part === b.frame_chain[i]) &&
      a.shadow_chain.every((part, i) => part === b.shadow_chain[i])
    );
  }

  function matches(scope, selector) {
    try {
      return Array.from(scope.querySelectorAll(selector));
    } catch {
      return [];
    }
  }

  function single(candidates) {
    if (candidates.length === 0) return { state: "missing" };
    if (candidates.length > 1) return { state: "ambiguous" };
    return { state: "resolved", element: candidates[0] };
  }

  function resolve(locator) {
    const frames = [];
    let scope = document;
    for (const selector of locator.frame_chain) {
      const found = single(matches(scope, selector).filter(isFrame));
      if (found.state !== "resolved") return found;
      const inner = frameDocument(found.element);
      if (!inner) return { state: "missing" };
      frames.push(found.element);
      scope = inner;
    }
    for (const selector of locator.shadow_chain) {
      const found = single(matches(scope, selector));
      if (found.state !== "resolved") return found;
      if (!found.element.shadowRoot) return { state: "missing" };
      scope = found.element.shadowRoot;
    }
    let candidates = matches(scope, locator.selector);
    if (candidates.length > MATCH_LIMIT) return { state: "ambiguous" };
    if (candidates.length > 1 && locator.fingerprint) {
      candidates = candidates.filter((element) => cleanText(fingerprint(element), 1024) === locator.fingerprint);
    }
    const found = single(candidates);
    return found.state === "resolved" ? { state: "resolved", element: found.element, frames } : found;
  }

  function markerPart() {
    return part({
      "min-width": "18px",
      height: "18px",
      padding: "0 5px",
      "border-radius": "9px",
      background: "#63b3ed",
      color: "#04101c",
      font: "600 11px/18px -apple-system, BlinkMacSystemFont, sans-serif",
      "text-align": "center",
      "white-space": "nowrap",
    });
  }

  function resolveMarkers() {
    state.resolveDue = false;
    state.resolvedAt = Date.now();
    for (const marker of state.markers) {
      const found = resolve(marker.locator);
      marker.state = found.state;
      marker.element = found.element || null;
      marker.frames = found.frames || [];
    }
    const selection = state.selection;
    if (selection && selection.locator && !(selection.element && selection.element.isConnected)) {
      const found = resolve(selection.locator);
      selection.element = found.element || null;
      selection.frames = found.frames || [];
      selection.anchor = found.state;
    }
  }

  function requestResolve(now) {
    if (now) {
      state.resolveDue = true;
      schedule();
      return;
    }
    if (state.resolveTimer) return;
    const wait = Math.max(0, state.resolvedAt + RESOLVE_MS - Date.now());
    state.resolveTimer = setTimeout(() => {
      state.resolveTimer = 0;
      state.resolveDue = true;
      schedule();
    }, wait);
  }

  function drawMarkers() {
    const updates = [];
    const keys = [];
    for (const marker of state.markers) {
      if (marker.element && !marker.element.isConnected) {
        marker.part.style.setProperty("display", "none", "important");
        requestResolve(false);
        continue;
      }
      const rect = marker.state === "resolved" && marker.element ? wireRect(topRect(marker.element, marker.frames)) : null;
      if (rect && state.capture === null) {
        paint(marker.part, {
          display: "block",
          left: `${Math.max(0, rect.left + rect.width - 9)}px`,
          top: `${Math.max(0, rect.top - 9)}px`,
        });
      } else {
        marker.part.style.setProperty("display", "none", "important");
      }
      const key = JSON.stringify([marker.state, rect]);
      if (key !== marker.sent) {
        keys.push([marker, key]);
        updates.push({ id: marker.id, state: marker.state, rect });
      }
    }
    const selection = state.selection && state.selection.locator ? state.selection : null;
    if (selection && selection.element && !selection.element.isConnected) {
      selection.anchor = "missing";
      requestResolve(false);
    }
    const selectionChanged = Boolean(selection) && selection.anchor !== selection.sent;
    if (selectionChanged) updates.push({ id: SELECTION_ID, state: selection.anchor, rect: null });
    if (updates.length > 0 && post("anchor_update", { updates })) {
      for (const [marker, key] of keys) marker.sent = key;
      if (selectionChanged) selection.sent = selection.anchor;
    }
  }

  function matchSelection() {
    const selection = state.selection;
    if (!selection || !selection.locator) return;
    selection.saved = state.markers.some((marker) => sameLocator(marker.locator, selection.locator));
  }

  function validLocator(locator) {
    return (
      locator &&
      typeof locator.selector === "string" &&
      typeof locator.fingerprint === "string" &&
      Array.isArray(locator.frame_chain) &&
      Array.isArray(locator.shadow_chain) &&
      locator.frame_chain.length <= MAX_CHAIN &&
      locator.shadow_chain.length <= MAX_CHAIN &&
      [...locator.frame_chain, ...locator.shadow_chain].every((part) => typeof part === "string")
    );
  }

  function setMarkers(items) {
    for (const marker of state.markers) marker.part.remove();
    state.markers = [];
    if (!Array.isArray(items)) items = [];
    for (const item of items.slice(0, MARKER_LIMIT)) {
      if (!item || typeof item.id !== "string" || !Number.isInteger(item.number) || item.number < 1) continue;
      if (!validLocator(item.locator)) continue;
      const marker = {
        id: item.id,
        number: item.number,
        locator: item.locator,
        state: "missing",
        element: null,
        frames: [],
        sent: null,
        part: markerPart(),
      };
      marker.part.textContent = String(item.number);
      state.markers.push(marker);
    }
    matchSelection();
    requestResolve(true);
  }

  function scrollToMarker(id) {
    const marker = state.markers.find((item) => item.id === id);
    if (!marker) return;
    const found = resolve(marker.locator);
    if (found.state !== "resolved") return;
    found.element.scrollIntoView({ block: "center", inline: "nearest" });
    schedule();
  }

  function reanchor() {
    for (const marker of state.markers) marker.sent = null;
    requestResolve(true);
  }

  const anchorWatcher = new MutationObserver((records) => {
    if (state.markers.length === 0 && !(state.selection && state.selection.locator)) return;
    if (records.every((record) => record.target === host || host.contains(record.target))) return;
    requestResolve(false);
  });
  anchorWatcher.observe(document, { childList: true, subtree: true, attributes: true, attributeFilter: ["id", "class"] });

  function hoverAt(x, y) {
    const hit = pick(x, y);
    const element = hit ? hit.element : null;
    if (state.hover && state.hover.element === element) return;
    state.hover = element ? { element, frames: hit.frames } : null;
    post("hover", { target: hit ? describe(hit, false) : null });
  }

  function clearHover() {
    state.point = null;
    if (state.hover) {
      state.hover = null;
      post("hover", { target: null });
    }
    schedule();
  }

  function clearSelection() {
    state.selection = null;
    schedule();
  }

  function cancelPress() {
    if (state.press && layer.hasPointerCapture && layer.hasPointerCapture(state.press.id)) {
      layer.releasePointerCapture(state.press.id);
    }
    state.press = null;
    schedule();
  }

  function regionSelect(rect, limitation, element, frames) {
    const wire = wireRect(rect);
    const at = { x: coordinate(scrollX), y: coordinate(scrollY) };
    state.selection = element ? { element, frames } : { rect: wire };
    state.regions.unshift({ rect: wire, scroll: { x: scrollX, y: scrollY }, at, element, frames });
    state.regions.length = Math.min(state.regions.length, REGION_LIMIT);
    post("region_select", { rect: wire, limitation, scroll: at });
    schedule();
  }

  function selectAt(x, y) {
    const hit = pick(x, y);
    if (!hit) return;
    if (hit.limitation) {
      regionSelect(topRect(hit.element, hit.frames), hit.limitation, hit.element, hit.frames);
      return;
    }
    const target = describe(hit, true);
    if (!target) {
      regionSelect(topRect(hit.element, hit.frames), null, hit.element, hit.frames);
      return;
    }
    state.selection = {
      element: hit.element,
      frames: hit.frames,
      locator: target.locator,
      saved: false,
      anchor: "resolved",
      sent: "resolved",
    };
    matchSelection();
    post("select", { target });
    schedule();
  }

  function applyLayer() {
    const taking = state.active && !state.suspended;
    layer.style.setProperty("pointer-events", taking ? "auto" : "none", "important");
  }

  function setActive(active) {
    state.active = active;
    if (!active) {
      state.suspended = false;
      cancelPress();
      clearHover();
      clearSelection();
    }
    applyLayer();
  }

  function setSuspended(suspended) {
    if (state.suspended === suspended) return;
    state.suspended = suspended;
    if (suspended) {
      cancelPress();
      clearHover();
    }
    applyLayer();
  }

  function taking(event) {
    return event.isTrusted && state.active && !state.suspended;
  }

  layer.addEventListener("pointerdown", (event) => {
    if (!taking(event)) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.button !== 0) return;
    state.press = { id: event.pointerId, x: event.clientX, y: event.clientY, dragging: false, rect: null };
    if (layer.setPointerCapture) layer.setPointerCapture(event.pointerId);
  });

  layer.addEventListener("pointermove", (event) => {
    if (!taking(event)) return;
    event.stopPropagation();
    state.point = { x: event.clientX, y: event.clientY };
    const press = state.press;
    if (press && press.id === event.pointerId) {
      const dx = event.clientX - press.x;
      const dy = event.clientY - press.y;
      if (!press.dragging && Math.hypot(dx, dy) >= DRAG_PX) {
        press.dragging = true;
        if (state.hover) clearHover();
      }
      if (press.dragging) {
        press.rect = {
          left: Math.min(press.x, event.clientX),
          top: Math.min(press.y, event.clientY),
          width: Math.abs(dx),
          height: Math.abs(dy),
        };
      }
    }
    schedule();
  });

  layer.addEventListener("pointerup", (event) => {
    if (!taking(event)) return;
    event.preventDefault();
    event.stopPropagation();
    const press = state.press;
    if (!press || press.id !== event.pointerId) return;
    cancelPress();
    if (press.dragging && press.rect) {
      regionSelect(press.rect, null, null, []);
    } else {
      selectAt(event.clientX, event.clientY);
    }
  });

  layer.addEventListener("pointercancel", (event) => {
    if (!event.isTrusted) return;
    cancelPress();
  });

  layer.addEventListener("pointerleave", (event) => {
    if (!event.isTrusted || state.press) return;
    clearHover();
  });

  for (const type of ["click", "auxclick", "dblclick", "contextmenu", "mousedown", "mouseup"]) {
    layer.addEventListener(type, (event) => {
      if (!taking(event)) return;
      event.preventDefault();
      event.stopPropagation();
    });
  }

  function isSpace(event) {
    return event.key === " " || event.code === "Space";
  }

  window.addEventListener(
    "keydown",
    (event) => {
      if (!event.isTrusted || !state.active) return;
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopImmediatePropagation();
        if (state.press) {
          cancelPress();
        } else if (state.selection) {
          clearSelection();
        } else {
          setActive(false);
          post("exit_annotate", {});
        }
        return;
      }
      if (isSpace(event) && !isEditable(document.activeElement) && document.hasFocus()) {
        event.preventDefault();
        event.stopImmediatePropagation();
        if (!event.repeat) setSuspended(true);
      }
    },
    true,
  );

  window.addEventListener(
    "keyup",
    (event) => {
      if (!event.isTrusted || !isSpace(event) || !state.suspended) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      setSuspended(false);
    },
    true,
  );

  window.addEventListener("blur", (event) => {
    if (!event.isTrusted) return;
    setSuspended(false);
    cancelPress();
  });

  host.addEventListener("toggle", (event) => {
    if (event.newState === "closed") restore();
  });

  function onTopLayerChange(event) {
    if (!event.isTrusted || event.target === host) return;
    if (event.type === "toggle" && event.newState !== "open") return;
    raise();
  }

  for (const type of ["toggle", "fullscreenchange", "webkitfullscreenchange"]) {
    document.addEventListener(type, onTopLayerChange, true);
  }

  for (const type of ["scroll", "resize"]) {
    window.addEventListener(
      type,
      (event) => {
        if (!event.isTrusted) return;
        bumpGeometry();
        schedule();
      },
      { capture: true, passive: true },
    );
  }

  if (window.visualViewport) {
    for (const type of ["scroll", "resize"]) {
      window.visualViewport.addEventListener(type, (event) => {
        if (event.isTrusted) bumpGeometry();
      });
    }
  }

  function reportLocation() {
    if (location.href === state.href) return;
    state.href = location.href;
    post("location", { href: state.href });
  }

  function hello() {
    state.href = location.href;
    post("hello", { href: state.href });
  }

  window.addEventListener("popstate", reportLocation);
  window.addEventListener("hashchange", reportLocation);
  window.addEventListener("pageshow", (event) => {
    if (event.persisted) hello();
  });
  setInterval(reportLocation, LOCATION_POLL_MS);

  function bumpGeometry() {
    state.geometryRev += 1;
  }

  const captureWatcher = new MutationObserver((records) => {
    const found = state.capture && state.capture.target;
    const target = found && found.element;
    if (!target) return;
    for (const record of records) {
      const node = record.target;
      if (node === host || host.contains(node)) continue;
      if (node === target || target.contains(node) || node.contains(target)) {
        bumpGeometry();
        return;
      }
    }
  });

  function intersects(rect) {
    return rect.left < innerWidth && rect.top < innerHeight && rect.left + rect.width > 0 && rect.top + rect.height > 0;
  }

  const NO_RECT = { left: 0, top: 0, width: 0, height: 0 };

  function validRect(rect) {
    return (
      Boolean(rect) &&
      typeof rect === "object" &&
      ["left", "top", "width", "height"].every((key) => Number.isFinite(rect[key])) &&
      rect.width >= 0 &&
      rect.height >= 0
    );
  }

  function sameRect(a, b) {
    return a.left === b.left && a.top === b.top && a.width === b.width && a.height === b.height;
  }

  function validPoint(point) {
    return Boolean(point) && typeof point === "object" && Number.isFinite(point.x) && Number.isFinite(point.y);
  }

  function sameRegion(region, rect, scroll) {
    if (!sameRect(region.rect, rect)) return false;
    return scroll === null || (region.at.x === scroll.x && region.at.y === scroll.y);
  }

  function findCaptureTarget(locator, rect, scroll) {
    if (locator) {
      const selection = state.selection;
      if (
        selection &&
        selection.locator &&
        sameLocator(selection.locator, locator) &&
        selection.element &&
        selection.element.isConnected
      ) {
        return { element: selection.element, frames: selection.frames };
      }
      const found = resolve(locator);
      return found.state === "resolved" ? { element: found.element, frames: found.frames } : null;
    }
    const pin = state.regions.find((region) => sameRegion(region, rect, scroll));
    if (!pin) return null;
    return pin.element ? { element: pin.element, frames: pin.frames } : { pin };
  }

  function captureRect(capture) {
    const target = capture.target;
    if (!target) return null;
    if (target.element) {
      return target.element.isConnected ? wireRect(topRect(target.element, target.frames)) : null;
    }
    const { rect, scroll } = target.pin;
    return wireRect({
      left: rect.left + scroll.x - scrollX,
      top: rect.top + scroll.y - scrollY,
      width: rect.width,
      height: rect.height,
    });
  }

  function measureCapture() {
    const rect = captureRect(state.capture);
    let skip = null;
    let markerRect = NO_RECT;
    if (!rect) {
      skip = "target_missing";
    } else if (!intersects(rect)) {
      skip = "offscreen";
    } else {
      markerRect = wireRect(newMarker.getBoundingClientRect());
    }
    const scale = Number.isFinite(devicePixelRatio) && devicePixelRatio > 0 ? devicePixelRatio : 1;
    const zoom = window.visualViewport && window.visualViewport.scale > 0 ? window.visualViewport.scale : 1;
    const payload = {
      target_rect: rect ? wireRect(rect) : NO_RECT,
      marker_rect: markerRect,
      viewport: { width: size(innerWidth), height: size(innerHeight) },
      scroll: { x: coordinate(scrollX), y: coordinate(scrollY) },
      scale: size(scale),
      zoom: size(zoom),
      geometry_rev: 0,
      skip,
    };
    const shape = JSON.stringify([payload.target_rect, payload.marker_rect, payload.viewport, payload.scroll, scale, zoom]);
    if (state.capture.shape !== null && state.capture.shape !== shape) bumpGeometry();
    state.capture.shape = shape;
    payload.geometry_rev = state.geometryRev;
    return payload;
  }

  function retire(req) {
    state.retired.unshift(req);
    state.retired.length = Math.min(state.retired.length, RETIRED_LIMIT);
  }

  function prepareCapture(req, number, locator, rect, scroll) {
    if (state.retired.includes(req)) return;
    if (state.capture === null || state.capture.req !== req) {
      if (state.capture !== null) {
        clearTimeout(state.capture.timer);
        retire(state.capture.req);
      }
      state.capture = { req, shape: null, timer: 0, target: findCaptureTarget(locator, rect, scroll) };
      captureWatcher.disconnect();
      captureWatcher.observe(document, { childList: true, subtree: true, attributes: true, characterData: true });
    }
    clearTimeout(state.capture.timer);
    state.capture.timer = setTimeout(() => clearCapture(req), CAPTURE_LIMIT_MS);
    newMarker.textContent = String(number);
    layer.style.setProperty("cursor", "none", "important");
    if (state.frame !== 0) {
      cancelAnimationFrame(state.frame);
      state.frame = 0;
    }
    draw();
    requestAnimationFrame(() =>
      requestAnimationFrame(() => {
        if (state.capture === null || state.capture.req !== req) return;
        draw();
        post("capture_ready", measureCapture(), req);
      }),
    );
  }

  function clearCapture(req) {
    if (state.capture === null || state.capture.req !== req) return;
    clearTimeout(state.capture.timer);
    retire(req);
    state.capture = null;
    captureWatcher.disconnect();
    newMarker.textContent = "new";
    layer.style.setProperty("cursor", "crosshair", "important");
    schedule();
  }

  function adopt(doc) {
    if (typeof doc !== "string" || doc === "" || doc === state.doc) return;
    state.doc = doc;
    state.href = location.href;
    post("ready", { href: state.href });
  }

  function receive(message) {
    if (!message || typeof message !== "object" || message.v !== VERSION) return;
    const payload = message.payload && typeof message.payload === "object" ? message.payload : {};
    switch (message.kind) {
      case "document":
        adopt(message.doc);
        break;
      case "annotate":
        setActive(payload.active === true);
        break;
      case "selection_cleared":
        clearSelection();
        break;
      case "markers":
        if (state.doc !== "" && message.doc === state.doc) setMarkers(payload.items);
        break;
      case "reanchor":
        reanchor();
        break;
      case "prepare_capture":
        if (
          state.doc !== "" &&
          message.doc === state.doc &&
          typeof payload.req === "string" &&
          payload.req !== "" &&
          Number.isInteger(payload.number) &&
          payload.number > 0 &&
          validRect(payload.rect) &&
          (payload.scroll === undefined || validPoint(payload.scroll)) &&
          (payload.locator === null || payload.locator === undefined || validLocator(payload.locator))
        ) {
          prepareCapture(payload.req, payload.number, payload.locator || null, payload.rect, payload.scroll || null);
        }
        break;
      case "clear_capture":
        if (typeof payload.req === "string") clearCapture(payload.req);
        break;
      case "scroll_to_marker":
        if (state.doc !== "" && message.doc === state.doc && typeof payload.id === "string") scrollToMarker(payload.id);
        break;
      default:
        break;
    }
  }

  Object.defineProperty(window, "__erRuntime", { value: Object.freeze({ receive }) });
  hello();
})
