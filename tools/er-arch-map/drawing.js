/* Drawing: a C4-style container drawing generated from the map, so it cannot drift from the code.
   Two levels at once: each part is a titled container showing what it holds; layers are titled frames; outside systems
   get shapes (stores are cylinders). Arrows connect containers, not files, say what flows, and only the strongest
   references are drawn: exceptions always, then each part's main dependencies. Layout by ELK (Eclipse Layout Kernel),
   layered top to bottom with right-angle routing. Exports as Mermaid.
   The drawing shows the design layer too (new parts, removed parts, designed arrows, placed patterns), and can show a
   preview of a proposed change and a highlight, which is how Claude's chat shows its suggestions. */
const DR = { all: false, elk: null, loading: null, seq: 0, last: null, nodes: {}, preview: null, hl: null };
const DR_KIND = { import: '', ipc: 'commands', event: 'events', net: 'network', spawn: 'runs', fs: 'files' };
const DR_REV = { c: 'import', m: 'ipc', e: 'event', n: 'net', d: 'fs' };
const DR_STORE = /disk|storage|database|\bdb\b|supabase|postgres|sqlite|redis|mongo|files/i;
function drLoadElk() {
  if (DR.elk) return Promise.resolve(DR.elk);
  if (DR.loading) return DR.loading;
  DR.loading = new Promise((res, rej) => { if (window.ELK) { DR.elk = new window.ELK(); res(DR.elk); return; } const s = document.createElement('script'); s.src = 'https://cdn.jsdelivr.net/npm/elkjs@0.9.3/lib/elk.bundled.js'; s.onload = () => { try { DR.elk = new window.ELK(); res(DR.elk); } catch (e) { rej(e); } }; s.onerror = () => { DR.loading = null; rej(new Error('The layout library could not be loaded.')); }; document.head.appendChild(s); });
  return DR.loading;
}
const dn = id => DR.nodes[id] || byId[id] || { id, name: id, kind: 'part', layer: 0 };
const drFold = n => (n.children || []).filter(k => !k.virtual);
/* the design model of a level: the code as built, the saved design, or a preview of a proposal */
function drDesignModel(level) {
  return verModel(level);
}
/* the model of one drawing: containers, their contents, outside systems, and the arrows worth drawing */
function drModel(level) {
  const m = drDesignModel(level), base = m.base, bn = new Map(base.nodes.map(n => [n.id, n])), v = view(level, null), ck = bCheck(m);
  const dm = verCompare(level), dn0 = dm ? new Map(dm.nodes.map(n => [n.id, n])) : null, de = dm ? new Set(dm.edges.map(ek)) : null, lidOf = (mm, i) => (mm.layers[i] || {}).id;
  // with a suggestion showing, anything it changes beyond your design is "proposed"; your own design keeps its marks
  const mark = (n, b0) => { const own = !b0 ? 'new' : lidOf(base, b0.layer) !== lidOf(m, n.layer) ? 'moved' : n.name !== b0.name ? 'renamed' : ''; if (!dm || !own) return own; const d0 = dn0.get(n.id); if (!d0) return 'proposed'; if (lidOf(dm, d0.layer) !== lidOf(m, n.layer) || d0.name !== n.name) return 'proposed'; return own; };
  DR.nodes = {};
  const mk = n => { const real = n.ref && byId[n.ref], b0 = bn.get(n.id);
    const o = Object.assign(real ? Object.create(real) : { children: [], loc: 0 }, { id: n.id, ref: n.ref || '', name: n.name, layer: n.layer, kind: n.kind === 'ext' ? 'external' : real && real.kind !== 'external' ? real.kind : 'part', design: mark(n, b0), note: n.note || '' });
    DR.nodes[n.id] = o; return o; };
  const all = m.nodes.map(mk), parts = all.filter(p => p.kind !== 'external'), outs = all.filter(p => p.kind === 'external');
  const gone = base.nodes.filter(n => !m.nodes.some(x => x.id === n.id)).map(n => { const o = mk(n); o.design = dm && dn0.has(n.id) ? 'removes' : 'gone'; o.layer = Math.min(n.layer, m.layers.length - 1); return o; });
  const layers = m.layers.map((l, i) => ({ i, name: l.name, parts: parts.concat(gone.filter(g => g.kind !== 'external')).filter(p => (p.layer || 0) === i) })).filter(l => l.parts.length);
  const upIds = new Set(ck.up.map(e => e.id).concat(ck.loopEdges.map(e => e.id))), edges = [];
  for (const e of m.edges) {
    const real = e.id.startsWith('b:') ? v.items.get(e.id.slice(2)) : null;
    edges.push({ key: e.id, from: e.a, to: e.b, w: e.w || (real ? real.w : 1), kinds: real ? Object.assign({}, real.kinds) : { [DR_REV[e.kind] || 'import']: 1 }, cat: real ? (real.cat === 'break' || real.cat === 'bend' ? real.cat : 'follow') : upIds.has(e.id) ? 'break' : 'follow', cls: real ? real.cls : null, design: !real, proposed: !real && !!dm && !de.has(ek(e)), label: e.label || '' });
  }
  const bad = it => it.cat === 'break' || it.cat === 'bend';
  // keep: every exception, everything designed, every arrow to an outside system, and each part's two strongest dependencies
  const keep = new Set(), bySrc = {};
  edges.forEach(it => { if (bad(it) || it.design || dn(it.to).kind === 'external') keep.add(it.key); (bySrc[it.from] = bySrc[it.from] || []).push(it); });
  Object.values(bySrc).forEach(list => list.filter(it => !keep.has(it.key)).sort((a, b) => b.w - a.w).slice(0, 2).forEach(it => keep.add(it.key)));
  let implied = 0; if (!DR.all) { const inner = edges.filter(it => keep.has(it.key) && !bad(it) && !it.design && dn(it.to).kind !== 'external'), has = new Set(inner.map(it => it.from + '>' + it.to));
    inner.forEach(it => { if (inner.some(x => x.from === it.from && x.to !== it.to && has.has(x.to + '>' + it.to))) { keep.delete(it.key); implied++; } }); }
  const shown = DR.all ? edges : edges.filter(it => keep.has(it.key));
  const pair = new Map(); // merge A→B and B→A into one two-headed arrow when neither is an exception or designed
  shown.forEach(it => { const k = [it.from, it.to].sort().join('|'), o = pair.get(k); if (o && !bad(o) && !bad(it) && !o.design && !it.design) { o.both = true; o.w += it.w; Object.entries(it.kinds || {}).forEach(([kk, w]) => { o.kinds[kk] = (o.kinds[kk] || 0) + w; }); } else pair.set(o ? k + '|r' + it.key : k, { from: it.from, to: it.to, w: it.w, kinds: Object.assign({}, it.kinds), bad: bad(it), both: false, why: it.cls && it.cls.short, design: it.design, proposed: it.proposed, label: it.label }); });
  return { m, parts: parts.concat(gone.filter(g => g.kind !== 'external')), outs: outs.concat(gone.filter(g => g.kind === 'external')), layers, arrows: [...pair.values()], hidden: edges.length - shown.length, implied, total: edges.length, inst: m.inst || [], ck };
}
function drLabel(a) {
  if (a.label) return a.label;
  if (dn(a.to).kind === 'external') return '';
  const ks = Object.entries(a.kinds || {}).filter(([k]) => DR_KIND[k]).sort((x, y) => y[1] - x[1]).map(([k]) => DR_KIND[k]);
  return [...new Set(ks)].slice(0, 2).join(' · ');
}
const drName = n => n.name.replace(/^src\/lib\//, '').replace(/^src\//, '');
const CH = { w: 96, h: 22, gap: 5, cols: 3, max: 6 };
function drContents(p) { const kids = p.design === 'new' ? [] : drFold(p).sort((a, b) => (b.loc || 0) - (a.loc || 0)); const show = kids.slice(0, kids.length > CH.max ? CH.max - 1 : CH.max); return { show, more: kids.length - show.length }; }
function drSize(p) { const { show, more } = drContents(p), n = show.length + (more ? 1 : 0), nw = drName(p).length * 7.6 + 36 + (p.design ? 44 : 0); if (!n) return { w: Math.max(150, nw), h: p.note ? 62 : 54 }; const cols = Math.min(CH.cols, n), rows = Math.ceil(n / cols); return { w: Math.max(cols * (CH.w + CH.gap) + 18, nw), h: 38 + rows * (CH.h + CH.gap) + 8 }; }
const DR_MAX = 200;
function drCap(M) {
  const boxes = M.parts.concat(M.outs); if (boxes.length <= DR_MAX) return 0;
  const hl = new Set(DR.hl && DR.hl.level === state.path ? DR.hl.ids.flatMap(id => [id, 'p:' + id]) : []);
  const rank = p => p.design || hl.has(p.id) ? Infinity : p.kind === 'external' ? Number.MAX_VALUE : (p.loc || 0);
  const keep = new Set(boxes.slice().sort((a, b) => rank(b) - rank(a)).slice(0, DR_MAX).map(p => p.id)), on = p => keep.has(p.id);
  M.parts = M.parts.filter(on); M.outs = M.outs.filter(on);
  M.layers = M.layers.map(l => Object.assign({}, l, { parts: l.parts.filter(on) })).filter(l => l.parts.length);
  M.arrows = M.arrows.filter(a => keep.has(a.from) && keep.has(a.to));
  return boxes.length - keep.size;
}
async function renderDrawing(host) {
  const seq = ++DR.seq, M = drModel(state.path), folded = drCap(M), pv = sgCurrent() && sgCurrent().level === state.path, d = bDiff(M.m), nd = d.added.length + d.removed.length + d.moved.length + d.eAdded.length + d.eRemoved.length;
  host.innerHTML = `${verBarHtml(state.path)}<div class="dr-bar"><span class="dr-t">${esc(fullName(state.path) || (S.repo ? S.repo.name : S.label))}</span><span class="note">${M.parts.length} parts · ${M.outs.length} outside systems · ${M.arrows.length} arrows${M.hidden ? ` · ${M.hidden} weaker or implied reference${M.hidden > 1 ? 's' : ''} not drawn` : ''}${folded ? ` · <span style="color:var(--bend)">${folded} smaller part${folded > 1 ? 's' : ''} folded: only the ${DR_MAX} largest are drawn</span>` : ''}${VER.cur === 'design' && nd ? ` · <span style="color:var(--accent)">${nd} design change${nd > 1 ? 's' : ''} shown</span>` : ''}${pv ? ' · <span style="color:var(--sanc)">violet, dotted: what the suggestion changes beyond your design</span>' : ''}</span><span class="grow"></span>${DR.hl && DR.hl.level === state.path ? '<button type="button" class="bl-btn" data-drclearhl>Clear highlight</button>' : ''}<label class="bl-lbl"><input type="checkbox" data-drall ${DR.all ? 'checked' : ''}> Every reference</label><button type="button" class="bl-btn" data-drexp>Copy as Mermaid</button></div><div class="dr-stage" id="drStage"><p class="note" style="padding:20px">Laying out…</p></div><div class="dr-foot" id="drFoot"></div>`;
  let elk; try { elk = await drLoadElk(); } catch (e) { $('drStage').innerHTML = `<p class="note" style="padding:20px">${esc(e.message)} The Map view still works.</p>`; return; }
  if (seq !== DR.seq) return;
  const g = { id: 'root', layoutOptions: { 'elk.algorithm': 'layered', 'elk.direction': 'DOWN', 'elk.edgeRouting': 'ORTHOGONAL', 'elk.layered.spacing.nodeNodeBetweenLayers': '72', 'elk.spacing.nodeNode': '28', 'elk.spacing.edgeNode': '22', 'elk.spacing.edgeEdge': '14', 'elk.partitioning.activate': 'true', 'elk.separateConnectedComponents': 'false', 'elk.layered.considerModelOrder.strategy': 'NODES_AND_EDGES', 'elk.layered.nodePlacement.strategy': 'NETWORK_SIMPLEX', 'elk.edgeLabels.inline': 'false', 'elk.layered.edgeLabels.sideSelection': 'ALWAYS_UP' }, children: [], edges: [] };
  const maxL = Math.max(0, ...M.parts.map(p => p.layer || 0));
  M.parts.forEach(p => { const s = drSize(p); g.children.push({ id: p.id, width: s.w, height: s.h, layoutOptions: { 'elk.partitioning.partition': String(p.layer || 0) } }); });
  M.outs.forEach(o => g.children.push({ id: o.id, width: Math.max(120, drName(o).length * 7.4 + 34 + (o.design ? 40 : 0)), height: DR_STORE.test(o.name + ' ' + o.id) ? 62 : 44, layoutOptions: { 'elk.partitioning.partition': String(maxL + 1) } }));
  const lay = id => dn(id).kind === 'external' ? maxL + 1 : (dn(id).layer || 0);
  M.arrows.forEach((a, i) => { a.side = lay(a.from) === lay(a.to); if (a.side) return; const t = drLabel(a); g.edges.push({ id: 'e' + i, sources: [a.from], targets: [a.to], labels: t ? [{ text: t, width: t.length * 6.3 + 10, height: 15 }] : [] }); });
  const gk = JSON.stringify(g); let L;
  if (DR.lay && DR.lay.key === gk) L = DR.lay.L;
  else { try { L = await elk.layout(g); } catch (e) { if (seq === DR.seq) $('drStage').innerHTML = `<p class="note" style="padding:20px">Layout failed: ${esc(e.message || e)}</p>`; return; } DR.lay = { key: gk, L }; }
  if (seq !== DR.seq) return;
  DR.last = { M, L, level: state.path }; drPaint(M, L);
}
function drPaint(M, L) {
  const pos = Object.fromEntries(L.children.map(c => [c.id, c])), padX = 28, W = L.width + padX * 2, H = L.height + 34, o = [];
  const inf = byId[state.path] && byId[state.path].source && byId[state.path].source.kind !== 'declared';
  const frames = M.layers.map(l => ({ name: l.name + (inf ? ' · inferred' : ''), ys: l.parts.map(p => pos[p.id]).filter(Boolean) })).concat(M.outs.length ? [{ name: 'Outside systems', ys: M.outs.map(x => pos[x.id]).filter(Boolean), out: true }] : []);
  frames.forEach(f => { if (!f.ys.length) return; const y1 = Math.min(...f.ys.map(r => r.y)) + 15 - 26, y2 = Math.max(...f.ys.map(r => r.y + r.height)) + 15 + 10; o.push(`<g class="dr-frame ${f.out ? 'out' : ''}"><rect x="6" y="${y1}" width="${W - 12}" height="${y2 - y1}" rx="10"/><text x="16" y="${y1 + 15}">${esc(f.name)}</text></g>`); });
  // outlines: placed patterns, and whatever Claude is pointing at
  const hullOf = (ids, pad) => { const rs = ids.map(id => pos[id]).filter(Boolean); if (!rs.length) return null; return { x: Math.min(...rs.map(r => r.x)) + padX - pad, y: Math.min(...rs.map(r => r.y)) + 15 - pad, x2: Math.max(...rs.map(r => r.x + r.width)) + padX + pad, y2: Math.max(...rs.map(r => r.y + r.height)) + 15 + pad }; };
  const hulls = M.inst.map((inst, i) => { const r = M.ck.rules[i], h = hullOf(Object.values(inst.roles).flat(), 10 + i * 4); if (!h) return ''; const lab = `${PL_BY[inst.pat].name} · ${r.ok ? 'holds' : r.viol.length + ' broken'}`; return `<g class="dr-hull ${r.ok ? 'ok' : 'bad'}"><rect x="${h.x}" y="${h.y}" width="${h.x2 - h.x}" height="${h.y2 - h.y}" rx="14"/><g transform="translate(${h.x + 10},${h.y - 8})"><rect width="${lab.length * 6.2 + 12}" height="16" rx="4"/><text x="6" y="11.5">${esc(lab)}</text></g></g>`; }).join('');
  const hlIds = DR.hl && DR.hl.level === state.path ? DR.hl.ids.map(id => pos[id] ? id : pos['p:' + id] ? 'p:' + id : null).filter(Boolean) : [];
  const hl = hlIds.map(id => { const r = pos[id]; return `<rect class="dr-hl" x="${r.x + padX - 6}" y="${r.y + 15 - 6}" width="${r.width + 12}" height="${r.height + 12}" rx="12"/>`; }).join('') + (hlIds.length && DR.hl.label ? (() => { const h = hullOf(hlIds, 6), t = DR.hl.label; return `<g class="dr-hll" transform="translate(${h.x},${h.y2 + 6})"><rect width="${Math.min(520, t.length * 6.4 + 14)}" height="18" rx="4"/><text x="7" y="13">${esc(t.length > 80 ? t.slice(0, 79) + '…' : t)}</text></g>`; })() : '');
  const route = e => { const sec = (e.sections || [])[0]; if (!sec) return ''; const pts = [sec.startPoint, ...(sec.bendPoints || []), sec.endPoint].map(p => [p.x + padX, p.y + 15]); let d = `M${pts[0][0]},${pts[0][1]}`; for (let i = 1; i < pts.length; i++) { const [x, y] = pts[i], [px, py] = pts[i - 1]; if (i < pts.length - 1) { const [nx, ny] = pts[i + 1], r = 8, dx1 = Math.sign(x - px), dy1 = Math.sign(y - py), dx2 = Math.sign(nx - x), dy2 = Math.sign(ny - y); d += ` L${x - dx1 * r},${y - dy1 * r} Q${x},${y} ${x + dx2 * r},${y + dy2 * r}`; } else d += ` L${x},${y}`; } return d; };
  const byE = Object.fromEntries(L.edges.map(e => [e.id, e])), mk = a => a.bad ? 'bad' : a.proposed ? 'pz' : a.design ? 'dz' : 'ok', tip = a => esc(drName(dn(a.from)) + (a.both ? ' ⇄ ' : ' → ') + drName(dn(a.to)) + (a.design ? ' · designed' : ' · ' + a.w + ' reference' + (a.w > 1 ? 's' : '')) + (a.why && a.bad ? ' · ' + a.why : ''));
  const side = M.arrows.map(a => { if (!a.side) return ''; const s0 = pos[a.from], t0 = pos[a.to]; if (!s0 || !t0) return ''; const left = s0.x < t0.x, x1 = (left ? s0.x + s0.width : s0.x) + padX, x2 = (left ? t0.x : t0.x + t0.width) + padX, y1 = s0.y + 15 + 14 + (left ? 0 : 12), y2 = t0.y + 15 + 14 + (left ? 0 : 12), lift = Math.min(60, 18 + Math.abs(x2 - x1) * .12);
    const d = Math.abs(x2 - x1) < 50 ? `M${x1},${y1} L${x2},${y2}` : `M${x1},${y1} C${x1 + (left ? 30 : -30)},${y1 - lift} ${x2 + (left ? -30 : 30)},${y2 - lift} ${x2},${y2}`;
    return `<g class="dr-a side ${a.bad ? 'bad' : a.proposed ? 'pz' : a.design ? 'dz' : ''}"><title>${tip(a)}</title><path d="${d}" marker-end="url(#dra-${mk(a)})" ${a.both ? `marker-start="url(#dra-${mk(a)})"` : ''}/></g>`; }).join('');
  const arrows = side + M.arrows.map((a, i) => { if (a.side) return ''; const e = byE['e' + i]; if (!e) return ''; const d = route(e); if (!d) return ''; const cls = a.bad ? 'bad' : a.proposed ? 'pz' : a.design ? 'dz' : dn(a.to).kind === 'external' ? 'ext' : ''; const lb = (e.labels || [])[0];
    return `<g class="dr-a ${cls}"><title>${tip(a)}</title><path d="${d}" marker-end="url(#dra-${mk(a)})" ${a.both ? `marker-start="url(#dra-${mk(a)})"` : ''}/>${lb ? `<g class="dr-l"><rect x="${lb.x + padX - 2}" y="${lb.y + 15 - 1}" width="${lb.width + 4}" height="${lb.height + 2}" rx="4"/><text x="${lb.x + padX + lb.width / 2}" y="${lb.y + 15 + 11}" text-anchor="middle">${esc(lb.text)}</text></g>` : ''}</g>`; }).join('');
  const tag = p => p.design ? `<g class="dr-tag ${p.design}"><rect width="${p.design.length * 6.4 + 10}" height="15" rx="4"/><text x="5" y="11">${p.design}</text></g>` : '';
  const boxes = M.parts.map(p => { const r = pos[p.id]; if (!r) return ''; const x = r.x + padX, y = r.y + 15, { show, more } = drContents(p), cols = Math.min(CH.cols, show.length + (more ? 1 : 0)) || 1, tool = p.kind === 'tool', open = p.ref && byId[p.ref] && byId[p.ref].children && byId[p.ref].children.length;
    const chips = show.map((c, i) => { const cx = x + 9 + (i % cols) * (CH.w + CH.gap), cy = y + 34 + Math.floor(i / cols) * (CH.h + CH.gap), nm = drName(c), t = nm.length > 13 ? nm.slice(0, 12) + '…' : nm; return `<g class="dr-chip" data-drgo="${esc(c.children && c.children.length ? c.id : p.ref || '')}"><title>${esc(nm)}${c.loc ? ' · ' + fmt(c.loc) + ' lines' : ''}</title><rect x="${cx}" y="${cy}" width="${CH.w}" height="${CH.h}" rx="5"/><text x="${cx + CH.w / 2}" y="${cy + 15}" text-anchor="middle">${esc(t)}</text></g>`; }).join('');
    const mi = show.length, moreChip = more ? (() => { const cx = x + 9 + (mi % cols) * (CH.w + CH.gap), cy = y + 34 + Math.floor(mi / cols) * (CH.h + CH.gap); return `<g class="dr-chip more" data-drgo="${esc(p.ref || '')}"><rect x="${cx}" y="${cy}" width="${CH.w}" height="${CH.h}" rx="5"/><text x="${cx + CH.w / 2}" y="${cy + 15}" text-anchor="middle">+${more} more</text></g>`; })() : '';
    const worst = !p.design && VW && VW.worst && p.ref ? VW.worst.get(p.ref) : null, nm = drName(p);
    return `<g class="dr-box ${tool ? 'tool' : ''} ${worst ? 'w-' + worst : ''} ${p.design ? 'd-' + p.design : ''}" data-drgo="${esc(open ? p.ref : '')}"><title>${esc(nm)}${p.loc ? ' · ' + fmt(p.loc) + ' lines' : ''}${p.note ? ' · ' + esc(p.note) : ''}${open ? ' · click to open' : ''}</title><rect x="${x}" y="${y}" width="${r.width}" height="${r.height}" rx="9" class="dr-c"/><text x="${x + 12}" y="${y + 22}" class="dr-n">${esc(nm)}</text><g transform="translate(${x + 12 + nm.length * 7.6 + 6},${y + 10})">${tag(p)}</g><text x="${x + r.width - 10}" y="${y + 22}" text-anchor="end" class="dr-m">${p.loc && !p.design ? fmt(p.loc) : ''}</text>${!show.length && p.note ? `<text x="${x + 12}" y="${y + 42}" class="dr-note">${esc(p.note.length > 40 ? p.note.slice(0, 39) + '…' : p.note)}</text>` : ''}${chips}${moreChip}</g>`; }).join('');
  const outs = M.outs.map(xn => { const r = pos[xn.id]; if (!r) return ''; const x = r.x + padX, y = r.y + 15, w = r.width, h = r.height, nm = drName(xn), store = DR_STORE.test(xn.name + ' ' + xn.id);
    return store ? `<g class="dr-out store ${xn.design ? 'd-' + xn.design : ''}"><title>${esc(nm)}: data store</title><path d="M${x},${y + 9} a${w / 2},9 0 0,0 ${w},0 a${w / 2},9 0 0,0 ${-w},0 v${h - 18} a${w / 2},9 0 0,0 ${w},0 v${-(h - 18)}"/><text x="${x + w / 2}" y="${y + h / 2 + 8}" text-anchor="middle">${esc(nm)}</text></g>`
      : `<g class="dr-out ${xn.design ? 'd-' + xn.design : ''}"><title>${esc(nm)}: outside system</title><rect x="${x}" y="${y}" width="${w}" height="${h}" rx="9"/><text x="${x + w / 2}" y="${y + h / 2 + 4}" text-anchor="middle">${esc(nm)}</text></g>`; }).join('');
  const marker = (id, cls) => `<marker id="dra-${id}" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="8" markerHeight="8" orient="auto-start-reverse"><path d="M0,1 L9,5 L0,9 z" class="${cls}"/></marker>`;
  const defs = `<defs>${marker('ok', 'dra-ok')}${marker('bad', 'dra-bad')}${marker('dz', 'dra-dz')}${marker('pz', 'dra-pz')}</defs>`;
  const stage = $('drStage'); if (!stage) return;
  const k = Math.max(.82, Math.min(1, (stage.clientWidth - 32) / W)); stage.innerHTML = `<svg class="dr" viewBox="0 0 ${W} ${H}" width="${Math.round(W * k)}" height="${Math.round(H * k)}" role="img" aria-label="Container drawing of ${esc(fullName(state.path) || 'the system')}">${defs}${o.join('')}${hulls}${arrows}${outs}${boxes}${hl}</svg>`;
  const hasD = M.parts.some(p => p.design) || M.arrows.some(a => a.design), hasP = M.parts.concat(M.outs).some(p => p.design === 'proposed' || p.design === 'removes') || M.arrows.some(a => a.proposed);
  $('drFoot').innerHTML = `<span class="lg"><i></i>depends on</span><span class="lg" style="color:var(--break)"><i></i>points up or closes a loop</span>${hasD ? '<span class="lg" style="color:var(--accent)"><i style="border-top-style:dashed"></i>your design</span>' : ''}${hasP ? '<span class="lg" style="color:var(--sanc)"><i style="border-top-style:dotted"></i>suggested</span>' : ''}<span class="lg"><b>⇄</b> both ways</span><span class="lg">▭ part, with what it holds · ⛁ data store · ▢ outside system</span><span class="grow"></span><span>Generated from the code at ${esc(S.repo ? S.repo.commit.slice(0, 7) : S.ver || '')}${hasD ? ', with your design' : ''}. Click a part or a folder to open it.</span>`;
  const h0 = stage.querySelector('.dr-hl'); if (h0 && DR.hl && DR.hl.scroll) { DR.hl.scroll = false; h0.scrollIntoView({ block: 'center', inline: 'center', behavior: 'smooth' }); }
}
/* Mermaid: so the same drawing can live in a README or an ADR and be regenerated */
function drMermaid() {
  if (!DR.last) return ''; const { M } = DR.last, id = s => 'n_' + String(s).replace(/[^A-Za-z0-9]/g, '_'), q = s => '"' + String(s).replace(/"/g, "'") + '"';
  const out = ['flowchart TB'];
  M.layers.forEach((l, i) => { out.push(`  subgraph L${i}[${q(l.name)}]`); l.parts.filter(p => p.design !== 'gone').forEach(p => { const { show, more } = drContents(p); out.push(`    subgraph ${id(p.id)}[${q(drName(p))}]`); out.push('      direction LR'); show.forEach(c => out.push(`      ${id(c.id)}[${q(drName(c))}]`)); if (more) out.push(`      ${id(p.id)}_more[${q('+' + more + ' more')}]`); if (!show.length) out.push(`      ${id(p.id)}_self[${q(drName(p))}]`); out.push('    end'); }); out.push('  end'); });
  if (M.outs.length) { out.push(`  subgraph OUT[${q('Outside systems')}]`); M.outs.filter(x => x.design !== 'gone').forEach(x => out.push(`    ${id(x.id)}${DR_STORE.test(x.name + ' ' + x.id) ? `[(${q(drName(x))})]` : `[${q(drName(x))}]`}`)); out.push('  end'); }
  const ar = M.arrows.filter(a => dn(a.from).design !== 'gone' && dn(a.to).design !== 'gone');
  ar.forEach(a => { const t = drLabel(a); out.push(`  ${id(a.from)} ${a.both ? '<-->' : '-->'}${t ? '|' + q(t) + '|' : ''} ${id(a.to)}`); });
  const bad = ar.map((a, i) => a.bad ? i : -1).filter(i => i >= 0); if (bad.length) out.push(`  linkStyle ${bad.join(',')} stroke:#ef5f5b,stroke-width:2px`);
  return out.join('\n') + '\n';
}
/* used by the chat: point at parts, optionally on another level, and say why */
function drShow(level, ids, label) {
  if (!byId[level]) level = '';
  DR.hl = { level, ids: ids || [], label: label || '', scroll: true };
  state.mode = 'map'; if (state.view !== 'drw' && state.view !== 'map') state.view = 'drw'; state.path = level; state.sel = null;
  try { localStorage.setItem('er-map-view', state.view); } catch (_) {}
  if (typeof B !== 'undefined') B.ctxKey = '';
  render();
}
document.addEventListener('click', ev => {
  const host = $('drw'); if (!host || !host.contains(ev.target)) return; const q = s => ev.target.closest(s); let el;
  if ((el = q('[data-drexp]'))) { const t = drMermaid(); (navigator.clipboard ? navigator.clipboard.writeText(t) : Promise.reject()).then(() => { el.textContent = 'Copied'; setTimeout(() => { el.textContent = 'Copy as Mermaid'; }, 1500); }, () => { $('drFoot').innerHTML = `<textarea class="bl-out" readonly>${esc(t)}</textarea>`; }); return; }
  if ((el = q('[data-drclearhl]'))) { DR.hl = null; render(); return; }
  if ((el = q('[data-drgo]'))) { const id = el.dataset.drgo, n = byId[id]; if (n && n.children && n.children.length && id !== state.path) { state.path = id; state.sel = null; render(); } return; }
});
document.addEventListener('keydown', ev => { if (ev.key === 'Escape' && typeof state !== 'undefined' && state.mode === 'map' && state.view === 'drw' && state.path && !/^(INPUT|TEXTAREA|SELECT)$/.test(ev.target.tagName) && $('impDlg').hidden) { ev.stopPropagation(); state.path = parentOf(state.path); render(); } }, true);
document.addEventListener('change', ev => { if (ev.target.matches && ev.target.matches('[data-drall]')) { DR.all = ev.target.checked; render(); } });
(function () {
  const css = `
#drw{flex:1;min-height:0;min-width:0;max-width:100%;overflow:hidden;display:flex;flex-direction:column}
.dr-bar{display:flex;align-items:center;gap:12px;flex-wrap:wrap;padding:7px 16px;border-bottom:1px solid var(--line);font-size:12.5px}
.dr-pv{display:flex;align-items:center;gap:10px;flex-wrap:wrap;padding:7px 16px;background:var(--accent-tint);border-bottom:1px solid color-mix(in srgb,var(--accent) 45%,transparent);font-size:12.5px;color:var(--tx)}
.dr-pv b{color:var(--accent)}
.dr-t{font:600 13px var(--mono)}
.dr-stage{flex:1;overflow:auto;min-height:0;padding:12px 16px;background:var(--bg)}
.dr-foot{display:flex;align-items:center;gap:14px;flex-wrap:wrap;border-top:1px solid var(--line);padding:6px 16px;font-size:11.5px;color:var(--tx3)}
.dr-foot .lg i{display:inline-block;width:16px;border-top:2px solid currentColor;vertical-align:middle;margin-right:6px}
svg.dr{display:block;margin:0 auto}
.dr-frame rect{fill:var(--band);stroke:var(--line)} .dr-frame text{font:600 10.5px var(--sans);letter-spacing:.09em;text-transform:uppercase;fill:var(--tx3)}
.dr-frame.out rect{fill:none;stroke-dasharray:4 4}
.dr-box{cursor:pointer} .dr-box .dr-c{fill:var(--bg1);stroke:var(--line2);stroke-width:1.2} .dr-box:hover .dr-c{stroke:var(--tx2)}
.dr-box.tool .dr-c{stroke-dasharray:4 3;fill:var(--bg)} .dr-box.w-break .dr-c{stroke:var(--break)} .dr-box.w-bend .dr-c{stroke:var(--bend)}
.dr-box.d-new .dr-c{stroke:var(--accent);stroke-width:1.8;fill:var(--accent-tint)} .dr-box.d-moved .dr-c{stroke:var(--side);stroke-width:1.6}
.dr-box.d-gone{opacity:.45} .dr-box.d-gone .dr-c{stroke-dasharray:3 4;fill:none} .dr-box.d-gone .dr-n{text-decoration:line-through}
.dr-out.d-new rect,.dr-out.d-new path{stroke:var(--accent)} .dr-out.d-gone{opacity:.4}
.dr-box.d-proposed .dr-c{stroke:var(--sanc);stroke-width:1.8;stroke-dasharray:2 3;fill:color-mix(in srgb,var(--sanc) 10%,var(--bg1))}
.dr-box.d-removes{opacity:.6} .dr-box.d-removes .dr-c{stroke:var(--sanc);stroke-dasharray:2 3;fill:none} .dr-box.d-removes .dr-n{text-decoration:line-through}
.dr-out.d-proposed rect,.dr-out.d-proposed path{stroke:var(--sanc);stroke-dasharray:2 3}
.dr-a.pz path{stroke:var(--sanc);stroke-width:2;stroke-dasharray:2 4;stroke-linecap:round} .dra-pz{fill:var(--sanc)}
.dr-tag.proposed rect,.dr-tag.removes rect{fill:var(--sanc)} .dr-tag.proposed text,.dr-tag.removes text{fill:#fff}
.dr-tag rect{fill:var(--accent)} .dr-tag text{font:700 9px var(--mono);fill:var(--on-accent)} .dr-tag.moved rect{fill:var(--side)} .dr-tag.moved text{fill:#fff} .dr-tag.gone rect{fill:var(--tx3)} .dr-tag.renamed rect{fill:var(--bg3)} .dr-tag.renamed text{fill:var(--tx2)}
.dr-n{font:600 13px var(--mono);fill:var(--tx)} .dr-m{font:500 10.5px var(--mono);fill:var(--tx3)} .dr-note{font:400 11px var(--sans);fill:var(--tx2)}
.dr-chip rect{fill:var(--bg3);stroke:transparent} .dr-chip text{font:500 10.5px var(--mono);fill:var(--tx2)} .dr-chip:hover rect{stroke:var(--accent)} .dr-chip.more text{fill:var(--tx3)}
.dr-out rect,.dr-out path{fill:var(--bg);stroke:var(--tx3);stroke-width:1.2} .dr-out rect{stroke-dasharray:4 3} .dr-out text{font:600 11.5px var(--mono);fill:var(--tx2)}
.dr-out.store path{fill:var(--bg2)}
.dr-a path{fill:none;stroke:var(--tx3);stroke-width:1.5} .dr-a.ext path{stroke-dasharray:5 4} .dr-a.bad path{stroke:var(--break);stroke-width:2} .dr-a.dz path{stroke:var(--accent);stroke-width:2;stroke-dasharray:6 4}
.dr-a:hover path{stroke:var(--tx);stroke-width:2.2}
.dra-ok{fill:var(--tx3)} .dra-bad{fill:var(--break)} .dra-dz{fill:var(--accent)}
.dr-l rect{fill:var(--bg)} .dr-l text{font:600 10px var(--mono);fill:var(--tx2)}
.dr-hull > rect{fill:color-mix(in srgb,var(--good) 4%,transparent);stroke:var(--good);stroke-dasharray:6 4;stroke-width:1.4} .dr-hull.bad > rect{stroke:var(--break);fill:color-mix(in srgb,var(--break) 4%,transparent)}
.dr-hull g rect{fill:var(--good)} .dr-hull.bad g rect{fill:var(--break)} .dr-hull text{font:700 9.5px var(--mono);fill:var(--bg)}
.dr-hl{fill:none;stroke:var(--sanc);stroke-width:2.5;animation:drpulse 1.6s ease-in-out 3}
.dr-hll rect{fill:var(--sanc)} .dr-hll text{font:600 10.5px var(--sans);fill:#fff}
@keyframes drpulse{50%{stroke-opacity:.35}}
@media (prefers-reduced-motion:reduce){.dr-hl{animation:none}}
@media (max-width:900px){#drw{display:block}.dr-stage{height:70vh}}
`;
  const s = document.createElement('style'); s.id = 'dr-css'; s.textContent = css; document.head.appendChild(s);
})();
