/* Drawing: a C4-style container drawing generated from the map, so it cannot drift from the code.
   Two levels at once: each part is a titled container showing what it holds; layers are titled frames; outside systems
   get shapes (stores are cylinders). Arrows connect containers, not files, say what flows, and only the strongest
   references are drawn: exceptions always, then each part's main dependencies. Layout by ELK (Eclipse Layout Kernel),
   layered top to bottom with right-angle routing. Exports as Mermaid. */
const DR = { all: false, elk: null, loading: null, seq: 0, last: null };
const DR_KIND = { import: '', ipc: 'commands', event: 'events', net: 'network', spawn: 'runs', fs: 'files' };
const DR_STORE = /disk|storage|database|\bdb\b|supabase|postgres|sqlite|redis|mongo|files/i;
function drLoadElk() {
  if (DR.elk) return Promise.resolve(DR.elk);
  if (DR.loading) return DR.loading;
  DR.loading = new Promise((res, rej) => { if (window.ELK) { DR.elk = new window.ELK(); res(DR.elk); return; } const s = document.createElement('script'); s.src = 'https://cdn.jsdelivr.net/npm/elkjs@0.9.3/lib/elk.bundled.js'; s.onload = () => { try { DR.elk = new window.ELK(); res(DR.elk); } catch (e) { rej(e); } }; s.onerror = () => rej(new Error('The layout library could not be loaded.')); document.head.appendChild(s); });
  return DR.loading;
}
const drFold = n => { let c = n.children ? n.children.filter(k => !k.virtual) : []; return c; };
/* the model of one drawing: containers, their contents, outside systems, and the arrows worth drawing */
function drModel(level) {
  const V = byId[level], kids = (V.children || []).filter(c => !c.virtual), parts = kids.filter(c => c.kind !== 'external'), outs = kids.filter(c => c.kind === 'external');
  const layers = (V.layers || []).map((n, i) => ({ i, name: n, parts: parts.filter(p => (p.layer || 0) === i) })).filter(l => l.parts.length);
  const v = view(level, null), edges = [];
  for (const it of v.items.values()) { if (it.w <= 0 || it.boundary || it.from.startsWith('g:') || it.to.startsWith('g:')) continue; edges.push(it); }
  const bad = it => it.cat === 'break' || it.cat === 'bend';
  // keep: every exception, every arrow to an outside system, and each part's three strongest dependencies
  const keep = new Set(), bySrc = {};
  edges.forEach(it => { if (bad(it) || byId[it.to].kind === 'external') keep.add(it.key); (bySrc[it.from] = bySrc[it.from] || []).push(it); });
  Object.values(bySrc).forEach(list => list.filter(it => !keep.has(it.key)).sort((a, b) => b.w - a.w).slice(0, 2).forEach(it => keep.add(it.key)));
  let implied = 0; if (!DR.all) { const inner = edges.filter(it => keep.has(it.key) && !bad(it) && byId[it.to].kind !== 'external'), has = new Set(inner.map(it => it.from + '>' + it.to));
    inner.forEach(it => { if (inner.some(m => m.from === it.from && m.to !== it.to && has.has(m.to + '>' + it.to))) { keep.delete(it.key); implied++; } }); }
  const shown = DR.all ? edges : edges.filter(it => keep.has(it.key));
  const pair = new Map(); // merge A→B and B→A into one two-headed arrow when neither is an exception
  shown.forEach(it => { const k = [it.from, it.to].sort().join('|'), o = pair.get(k); if (o && !bad(o) && !bad(it)) { o.both = true; o.w += it.w; Object.entries(it.kinds || {}).forEach(([kk, w]) => { o.kinds[kk] = (o.kinds[kk] || 0) + w; }); } else pair.set(o ? k + '|r' : k, { from: it.from, to: it.to, w: it.w, kinds: Object.assign({}, it.kinds), bad: bad(it), loop: !!(it.cls && it.cls.loop), both: false, why: it.cls && it.cls.short }); });
  return { V, parts, outs, layers, arrows: [...pair.values()], hidden: edges.length - shown.length, implied, total: edges.length };
}
function drLabel(a) {
  if (byId[a.to] && byId[a.to].kind === 'external') return '';
  const ks = Object.entries(a.kinds || {}).filter(([k]) => DR_KIND[k]).sort((x, y) => y[1] - x[1]).map(([k]) => DR_KIND[k]);
  return [...new Set(ks)].slice(0, 2).join(' · ');
}
const drName = n => n.name.replace(/^src\/lib\//, '').replace(/^src\//, '');
const CH = { w: 96, h: 22, gap: 5, cols: 3, max: 6 };
function drContents(p) { const kids = drFold(p).sort((a, b) => (b.loc || 0) - (a.loc || 0)); const show = kids.slice(0, kids.length > CH.max ? CH.max - 1 : CH.max); return { show, more: kids.length - show.length }; }
function drSize(p) { const { show, more } = drContents(p), n = show.length + (more ? 1 : 0); if (!n) return { w: Math.max(150, drName(p).length * 7.6 + 36), h: 54 }; const cols = Math.min(CH.cols, n), rows = Math.ceil(n / cols); return { w: Math.max(cols * (CH.w + CH.gap) + 18, drName(p).length * 7.6 + 36), h: 38 + rows * (CH.h + CH.gap) + 8 }; }
async function renderDrawing(host) {
  const seq = ++DR.seq, M = drModel(state.path);
  host.innerHTML = `<div class="dr-bar"><span class="dr-t">${esc(fullName(state.path) || (S.repo ? S.repo.name : S.label))}</span><span class="note">${M.parts.length} parts · ${M.outs.length} outside systems · ${M.arrows.length} arrows${M.hidden ? ` · ${M.hidden} weaker or implied reference${M.hidden > 1 ? 's' : ''} not drawn` : ''}</span><span class="grow"></span><label class="bl-lbl"><input type="checkbox" data-drall ${DR.all ? 'checked' : ''}> Every reference</label><button type="button" class="bl-btn" data-drexp>Copy as Mermaid</button></div><div class="dr-stage" id="drStage"><p class="note" style="padding:20px">Laying out…</p></div><div class="dr-foot" id="drFoot"></div>`;
  let elk; try { elk = await drLoadElk(); } catch (e) { $('drStage').innerHTML = `<p class="note" style="padding:20px">${esc(e.message)} The Map and Diagram views still work.</p>`; return; }
  if (seq !== DR.seq) return;
  const lab = a => drLabel(a), g = { id: 'root', layoutOptions: { 'elk.algorithm': 'layered', 'elk.direction': 'DOWN', 'elk.edgeRouting': 'ORTHOGONAL', 'elk.layered.spacing.nodeNodeBetweenLayers': '72', 'elk.spacing.nodeNode': '28', 'elk.spacing.edgeNode': '22', 'elk.spacing.edgeEdge': '14', 'elk.partitioning.activate': 'true', 'elk.separateConnectedComponents': 'false', 'elk.layered.considerModelOrder.strategy': 'NODES_AND_EDGES', 'elk.layered.nodePlacement.strategy': 'NETWORK_SIMPLEX', 'elk.layered.crossingMinimization.semiInteractive': 'false', 'elk.edgeLabels.inline': 'false', 'elk.layered.edgeLabels.sideSelection': 'ALWAYS_UP' }, children: [], edges: [] };
  const maxL = Math.max(0, ...M.parts.map(p => p.layer || 0));
  M.parts.forEach(p => { const s = drSize(p); g.children.push({ id: p.id, width: s.w, height: s.h, layoutOptions: { 'elk.partitioning.partition': String(p.layer || 0) } }); });
  M.outs.forEach(o => g.children.push({ id: o.id, width: Math.max(120, drName(o).length * 7.4 + 34), height: DR_STORE.test(o.name + ' ' + o.id) ? 62 : 44, layoutOptions: { 'elk.partitioning.partition': String(maxL + 1) } }));
  const lay = id => byId[id].kind === 'external' ? maxL + 1 : (byId[id].layer || 0);
  M.arrows.forEach((a, i) => { a.side = lay(a.from) === lay(a.to); if (a.side) return; const t = lab(a); g.edges.push({ id: 'e' + i, sources: [a.from], targets: [a.to], labels: t ? [{ text: t, width: t.length * 6.3 + 10, height: 15 }] : [] }); });
  let L; try { L = await elk.layout(g); } catch (e) { $('drStage').innerHTML = `<p class="note" style="padding:20px">Layout failed: ${esc(e.message || e)}</p>`; return; }
  if (seq !== DR.seq) return;
  DR.last = { M, L }; drPaint(M, L);
}
function drPaint(M, L) {
  const pos = Object.fromEntries(L.children.map(c => [c.id, c])), padX = 28, W = L.width + padX * 2, H = L.height + 34, o = [];
  // layer frames: a titled band behind each layer's parts
  const frames = M.layers.map(l => ({ name: l.name, ys: l.parts.map(p => pos[p.id]) })).concat(M.outs.length ? [{ name: 'Outside systems', ys: M.outs.map(x => pos[x.id]), out: true }] : []);
  frames.forEach(f => { const y1 = Math.min(...f.ys.map(r => r.y)) + 15 - 26, y2 = Math.max(...f.ys.map(r => r.y + r.height)) + 15 + 10; o.push(`<g class="dr-frame ${f.out ? 'out' : ''}"><rect x="6" y="${y1}" width="${W - 12}" height="${y2 - y1}" rx="10"/><text x="16" y="${y1 + 15}">${esc(f.name)}</text></g>`); });
  // arrows
  const route = e => { const sec = (e.sections || [])[0]; if (!sec) return ''; const pts = [sec.startPoint, ...(sec.bendPoints || []), sec.endPoint].map(p => [p.x + padX, p.y + 15]); let d = `M${pts[0][0]},${pts[0][1]}`; for (let i = 1; i < pts.length; i++) { const [x, y] = pts[i], [px, py] = pts[i - 1]; if (i < pts.length - 1) { const [nx, ny] = pts[i + 1], r = 8, dx1 = Math.sign(x - px), dy1 = Math.sign(y - py), dx2 = Math.sign(nx - x), dy2 = Math.sign(ny - y); d += ` L${x - dx1 * r},${y - dy1 * r} Q${x},${y} ${x + dx2 * r},${y + dy2 * r}`; } else d += ` L${x},${y}`; } return d; };
  const byE = Object.fromEntries(L.edges.map(e => [e.id, e]));
  const side = M.arrows.map((a, i) => { if (!a.side) return ''; const s0 = pos[a.from], t0 = pos[a.to]; if (!s0 || !t0) return ''; const left = s0.x < t0.x, x1 = (left ? s0.x + s0.width : s0.x) + padX, x2 = (left ? t0.x : t0.x + t0.width) + padX, y1 = s0.y + 15 + 14 + (left ? 0 : 12), y2 = t0.y + 15 + 14 + (left ? 0 : 12), lift = Math.min(60, 18 + Math.abs(x2 - x1) * .12);
    const d = Math.abs(x2 - x1) < 50 ? `M${x1},${y1} L${x2},${y2}` : `M${x1},${y1} C${x1 + (left ? 30 : -30)},${y1 - lift} ${x2 + (left ? -30 : 30)},${y2 - lift} ${x2},${y2}`;
    return `<g class="dr-a side ${a.bad ? 'bad' : ''}"><title>${esc(drName(byId[a.from]) + (a.both ? ' ⇄ ' : ' → ') + drName(byId[a.to]) + ' · ' + a.w + ' reference' + (a.w > 1 ? 's' : '') + ' · same layer' + (a.why && a.bad ? ' · ' + a.why : ''))}</title><path d="${d}" marker-end="url(#dra-${a.bad ? 'bad' : 'ok'})" ${a.both ? `marker-start="url(#dra-${a.bad ? 'bad' : 'ok'})"` : ''}/></g>`; }).join('');
  const arrows = side + M.arrows.map((a, i) => { if (a.side) return ''; const e = byE['e' + i]; if (!e) return ''; const d = route(e); if (!d) return ''; const cls = a.bad ? 'bad' : byId[a.to].kind === 'external' ? 'ext' : ''; const lb = (e.labels || [])[0];
    return `<g class="dr-a ${cls}" data-drfrom="${esc(a.from)}" data-drto="${esc(a.to)}"><title>${esc(drName(byId[a.from]) + (a.both ? ' ⇄ ' : ' → ') + drName(byId[a.to]) + ' · ' + a.w + ' reference' + (a.w > 1 ? 's' : '') + (a.why && a.bad ? ' · ' + a.why : ''))}</title><path d="${d}" marker-end="url(#dra-${a.bad ? 'bad' : 'ok'})" ${a.both ? `marker-start="url(#dra-${a.bad ? 'bad' : 'ok'})"` : ''}/>${lb ? `<g class="dr-l"><rect x="${lb.x + padX - 2}" y="${lb.y + 15 - 1}" width="${lb.width + 4}" height="${lb.height + 2}" rx="4"/><text x="${lb.x + padX + lb.width / 2}" y="${lb.y + 15 + 11}" text-anchor="middle">${esc(lb.text)}</text></g>` : ''}</g>`; }).join('');
  // containers with what they hold
  const boxes = M.parts.map(p => { const r = pos[p.id], x = r.x + padX, y = r.y + 15, { show, more } = drContents(p), cols = Math.min(CH.cols, show.length + (more ? 1 : 0)) || 1, tool = p.kind === 'tool';
    const chips = show.map((c, i) => { const cx = x + 9 + (i % cols) * (CH.w + CH.gap), cy = y + 34 + Math.floor(i / cols) * (CH.h + CH.gap), nm = drName(c), t = nm.length > 13 ? nm.slice(0, 12) + '…' : nm; return `<g class="dr-chip" data-drgo="${esc(c.children && c.children.length ? c.id : p.id)}"><title>${esc(nm)}${c.loc ? ' · ' + fmt(c.loc) + ' lines' : ''}</title><rect x="${cx}" y="${cy}" width="${CH.w}" height="${CH.h}" rx="5"/><text x="${cx + CH.w / 2}" y="${cy + 15}" text-anchor="middle">${esc(t)}</text></g>`; }).join('');
    const mi = show.length; const moreChip = more ? (() => { const cx = x + 9 + (mi % cols) * (CH.w + CH.gap), cy = y + 34 + Math.floor(mi / cols) * (CH.h + CH.gap); return `<g class="dr-chip more" data-drgo="${esc(p.id)}"><rect x="${cx}" y="${cy}" width="${CH.w}" height="${CH.h}" rx="5"/><text x="${cx + CH.w / 2}" y="${cy + 15}" text-anchor="middle">+${more} more</text></g>`; })() : '';
    const worst = VW && VW.worst ? VW.worst.get(p.id) : null;
    return `<g class="dr-box ${tool ? 'tool' : ''} ${worst ? 'w-' + worst : ''}" data-drgo="${esc(p.id)}"><title>${esc(drName(p))}${p.loc ? ' · ' + fmt(p.loc) + ' lines' : ''}${p.children && p.children.length ? ' · click to open' : ''}</title><rect x="${x}" y="${y}" width="${r.width}" height="${r.height}" rx="9" class="dr-c"/><text x="${x + 12}" y="${y + 22}" class="dr-n">${esc(drName(p))}</text><text x="${x + r.width - 10}" y="${y + 22}" text-anchor="end" class="dr-m">${p.loc ? fmt(p.loc) : ''}</text>${chips}${moreChip}</g>`; }).join('');
  const outs = M.outs.map(xn => { const r = pos[xn.id], x = r.x + padX, y = r.y + 15, w = r.width, h = r.height, nm = drName(xn), store = DR_STORE.test(xn.name + ' ' + xn.id);
    return store ? `<g class="dr-out store"><title>${esc(nm)}: data store</title><path d="M${x},${y + 9} a${w / 2},9 0 0,0 ${w},0 a${w / 2},9 0 0,0 ${-w},0 v${h - 18} a${w / 2},9 0 0,0 ${w},0 v${-(h - 18)}"/><text x="${x + w / 2}" y="${y + h / 2 + 8}" text-anchor="middle">${esc(nm)}</text></g>`
      : `<g class="dr-out"><title>${esc(nm)}: outside system</title><rect x="${x}" y="${y}" width="${w}" height="${h}" rx="9"/><text x="${x + w / 2}" y="${y + h / 2 + 4}" text-anchor="middle">${esc(nm)}</text></g>`; }).join('');
  const defs = `<defs><marker id="dra-ok" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="8" markerHeight="8" orient="auto-start-reverse"><path d="M0,1 L9,5 L0,9 z" class="dra-ok"/></marker><marker id="dra-bad" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="8" markerHeight="8" orient="auto-start-reverse"><path d="M0,1 L9,5 L0,9 z" class="dra-bad"/></marker></defs>`;
  const stage = $('drStage'); if (!stage) return;
  const k = Math.max(.82, Math.min(1, (stage.clientWidth - 32) / W)); stage.innerHTML = `<svg class="dr" viewBox="0 0 ${W} ${H}" width="${Math.round(W * k)}" height="${Math.round(H * k)}" role="img" aria-label="Container drawing of ${esc(fullName(state.path) || 'the system')}">${defs}${o.join('')}${arrows}${outs}${boxes}</svg>`;
  $('drFoot').innerHTML = `<span class="lg"><i></i>depends on</span><span class="lg" style="color:var(--break)"><i></i>points up or closes a loop</span><span class="lg"><b>⇄</b> both ways</span><span class="lg">▭ part, with what it holds · ⛁ data store · ▢ outside system</span><span class="grow"></span><span>Generated from the code at ${esc(S.repo ? S.repo.commit.slice(0, 7) : S.ver || '')}. Click a part or a folder to open it.</span>`;
}
/* Mermaid: so the same drawing can live in a README or an ADR and be regenerated */
function drMermaid() {
  if (!DR.last) return ''; const { M } = DR.last, id = s => 'n_' + String(s).replace(/[^A-Za-z0-9]/g, '_'), q = s => '"' + String(s).replace(/"/g, "'") + '"';
  const out = ['flowchart TB'];
  M.layers.forEach((l, i) => { out.push(`  subgraph L${i}[${q(l.name)}]`); l.parts.forEach(p => { const { show, more } = drContents(p); out.push(`    subgraph ${id(p.id)}[${q(drName(p))}]`); out.push('      direction LR'); show.forEach(c => out.push(`      ${id(c.id)}[${q(drName(c))}]`)); if (more) out.push(`      ${id(p.id)}_more[${q('+' + more + ' more')}]`); if (!show.length) out.push(`      ${id(p.id)}_self[${q(drName(p))}]`); out.push('    end'); }); out.push('  end'); });
  if (M.outs.length) { out.push(`  subgraph OUT[${q('Outside systems')}]`); M.outs.forEach(x => out.push(`    ${id(x.id)}${DR_STORE.test(x.name + ' ' + x.id) ? `[(${q(drName(x))})]` : `[${q(drName(x))}]`}`)); out.push('  end'); }
  M.arrows.forEach(a => { const t = drLabel(a); out.push(`  ${id(a.from)} ${a.both ? '<-->' : '-->'}${t ? '|' + q(t) + '|' : ''} ${id(a.to)}`); });
  const bad = M.arrows.map((a, i) => a.bad ? i : -1).filter(i => i >= 0); if (bad.length) out.push(`  linkStyle ${bad.join(',')} stroke:#ef5f5b,stroke-width:2px`);
  return out.join('\n') + '\n';
}
document.addEventListener('click', ev => {
  const host = $('drw'); if (!host || !host.contains(ev.target)) return; const q = s => ev.target.closest(s); let el;
  if ((el = q('[data-drexp]'))) { const t = drMermaid(); (navigator.clipboard ? navigator.clipboard.writeText(t) : Promise.reject()).then(() => { el.textContent = 'Copied'; setTimeout(() => { el.textContent = 'Copy as Mermaid'; }, 1500); }, () => { $('drFoot').innerHTML = `<textarea class="bl-out" readonly>${esc(t)}</textarea>`; }); return; }
  if ((el = q('[data-drgo]'))) { const id = el.dataset.drgo, n = byId[id]; if (n && n.children && n.children.length && id !== state.path) { state.path = id; state.sel = null; render(); } return; }
});
document.addEventListener('keydown', ev => { if (ev.key === 'Escape' && typeof state !== 'undefined' && state.mode === 'map' && state.view === 'drw' && state.path && !/^(INPUT|TEXTAREA|SELECT)$/.test(ev.target.tagName) && $('impDlg').hidden) { ev.stopPropagation(); state.path = parentOf(state.path); render(); } }, true);
document.addEventListener('change', ev => { if (ev.target.matches && ev.target.matches('[data-drall]')) { DR.all = ev.target.checked; render(); } });
(function () {
  const css = `
#drw{flex:1;min-height:0;min-width:0;max-width:100%;overflow:hidden;display:flex;flex-direction:column}
.dr-bar{display:flex;align-items:center;gap:12px;flex-wrap:wrap;padding:7px 16px;border-bottom:1px solid var(--line);font-size:12.5px}
.dr-t{font:600 13px var(--mono)}
.dr-stage{flex:1;overflow:auto;min-height:0;padding:12px 16px;background:var(--bg)}
.dr-foot{display:flex;align-items:center;gap:14px;flex-wrap:wrap;border-top:1px solid var(--line);padding:6px 16px;font-size:11.5px;color:var(--tx3)}
.dr-foot .lg i{display:inline-block;width:16px;border-top:2px solid currentColor;vertical-align:middle;margin-right:6px}
svg.dr{display:block;margin:0 auto}
.dr-frame rect{fill:var(--band);stroke:var(--line)} .dr-frame text{font:600 10.5px var(--sans);letter-spacing:.09em;text-transform:uppercase;fill:var(--tx3)}
.dr-frame.out rect{fill:none;stroke-dasharray:4 4}
.dr-box{cursor:pointer} .dr-box .dr-c{fill:var(--bg1);stroke:var(--line2);stroke-width:1.2} .dr-box:hover .dr-c{stroke:var(--tx2)}
.dr-box.tool .dr-c{stroke-dasharray:4 3;fill:var(--bg)} .dr-box.w-break .dr-c{stroke:var(--break)} .dr-box.w-bend .dr-c{stroke:var(--bend)}
.dr-n{font:600 13px var(--mono);fill:var(--tx)} .dr-m{font:500 10.5px var(--mono);fill:var(--tx3)}
.dr-chip rect{fill:var(--bg3);stroke:transparent} .dr-chip text{font:500 10.5px var(--mono);fill:var(--tx2)} .dr-chip:hover rect{stroke:var(--accent)} .dr-chip.more text{fill:var(--tx3)}
.dr-out rect,.dr-out path{fill:var(--bg);stroke:var(--tx3);stroke-width:1.2} .dr-out rect{stroke-dasharray:4 3} .dr-out text{font:600 11.5px var(--mono);fill:var(--tx2)}
.dr-out.store path{fill:var(--bg2)}
.dr-a path{fill:none;stroke:var(--tx3);stroke-width:1.5} .dr-a.ext path{stroke-dasharray:5 4} .dr-a.bad path{stroke:var(--break);stroke-width:2}
.dr-a:hover path{stroke:var(--tx);stroke-width:2.2}
.dra-ok{fill:var(--tx3)} .dra-bad{fill:var(--break)}
.dr-l rect{fill:var(--bg)} .dr-l text{font:600 10px var(--mono);fill:var(--tx2)}
@media (max-width:900px){#drw{display:block}.dr-stage{height:70vh}}
`;
  const s = document.createElement('style'); s.id = 'dr-css'; s.textContent = css; document.head.appendChild(s);
})();
