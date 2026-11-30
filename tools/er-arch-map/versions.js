/* Versions of one import: the code as built, your design, and saved suggestions.
   A suggestion is a whole design for one level (stored as a diff against the code, like the design), so it survives
   a reload and a re-import. It is drawn against your design: what it adds or removes is violet and dotted, your own
   design stays orange. Accepting replaces your design at that level; discarding keeps it for the record. */
const VER = { cur: 'design' };
function sgList() { const d = dsDoc(); d.sugs = d.sugs || []; return d.sugs; }
function sgGet(id) { return sgList().find(s => s.id === id); }
const sgKey = lv => JSON.stringify(dsDoc().levels[lv] || null);
function sgAdd({ level, title, why, m, before, by, steps, results }) {
  const rel = before ? Object.assign({}, m, { base: { layers: before.layers, nodes: before.nodes, edges: before.edges, inst: before.inst || [] } }) : m, L = bLedger(rel), t = ledgerText(L);
  steps = bSteps(rel, bDiff(rel));
  const s = { id: 's' + Date.now().toString(36) + Math.random().toString(36).slice(2, 5), level, title: String(title || 'Suggestion').slice(0, 120), why: String(why || '').slice(0, 600), by: by || 'claude', at: new Date().toISOString().slice(0, 16).replace('T', ' '), diff: dsDiff(m), baseKey: sgKey(level), ledger: `Adds ${t.inv}; ${t.ex}.`, verdict: L.verdict, steps: (steps || bSteps(m, bDiff(m))).slice(0, 12), errors: (results || []).filter(r => /^Error/.test(r)), state: 'open' };
  sgList().push(s); dsPersist(); return s;
}
function sgModel(s) { const m = dsApply(bFromMap(s.level), s.diff); m.origin = { kind: 'map', level: s.level, name: fullName(s.level) || 'whole system' }; return m; }
const sgStale = s => s.state === 'open' && sgKey(s.level) !== s.baseKey;
function sgOpen(id) { const s = sgGet(id); if (!s) return; VER.cur = 'sug:' + id; drShow(s.level, [], ''); }
function sgAccept(id) { const s = sgGet(id); if (!s) return; const d = dsDoc(); d.levels[s.level] = s.diff; s.state = 'accepted'; s.done = new Date().toISOString().slice(0, 10); dsPersist(); if (typeof B !== 'undefined') B.ctxKey = ''; VER.cur = 'design'; }
function sgDiscard(id) { const s = sgGet(id); if (!s) return; s.state = 'discarded'; dsPersist(); if (VER.cur === 'sug:' + id) VER.cur = 'design'; }
function sgCurrent() { return VER.cur.startsWith('sug:') ? sgGet(VER.cur.slice(4)) : null; }
/* the model the Drawing shows at a level, for the chosen version */
function verModel(level) {
  if (VER.cur === 'built') return dsApply(bFromMap(level), null);
  const s = sgCurrent(); if (s && s.level === level) return sgModel(s);
  return dsApply(bFromMap(level), dsDoc().levels[level]);
}
/* the design a suggestion is compared with, when a suggestion is showing at this level */
function verCompare(level) { const s = sgCurrent(); return s && s.level === level ? dsApply(bFromMap(level), dsDoc().levels[level]) : null; }
const sgCountFor = k => { try { const d = k === state.snap ? dsDoc() : JSON.parse(localStorage.getItem('er-design:' + k) || 'null'); return d && d.sugs ? d.sugs.filter(s => s.state === 'open').length : 0; } catch (_) { return 0; } };
function verBarHtml(level) {
  const d = dsDoc(), x = d.levels[level], m = dsApply(bFromMap(level), x), df = bDiff(m), n = df.added.length + df.removed.length + df.moved.length + df.renamed.length + df.eAdded.length + df.eRemoved.length + (m.inst || []).length;
  const open = sgList().filter(s => s.state === 'open'), here = open.filter(s => s.level === level), else_ = open.filter(s => s.level !== level), s = sgCurrent();
  const opt = (v, label) => `<option value="${esc(v)}" ${VER.cur === v ? 'selected' : ''}>${esc(label)}</option>`;
  const sel = `<select class="bl-sel ver-sel" data-ver aria-label="Version to show">${opt('built', 'As built')}${opt('design', `Your design${n ? ' · ' + n + ' change' + (n > 1 ? 's' : '') : ''}`)}${here.length ? `<optgroup label="Suggestions here">${here.map(x => opt('sug:' + x.id, x.title)).join('')}</optgroup>` : ''}${else_.length ? `<optgroup label="Suggestions at other levels">${else_.map(x => opt('sug:' + x.id, `${x.title} · ${fullName(x.level) || 'root'}`)).join('')}</optgroup>` : ''}</select>`;
  const act = s ? `<span class="ver-meta">${esc(s.by === 'claude' ? 'Claude' : 'You')} · ${esc(s.at)} · <span class="bl-led ${s.verdict}">${esc(s.ledger)}</span></span>${s.state === 'open' ? `${sgStale(s) ? '<span class="ver-warn" title="Accepting replaces your design at this level with this suggestion, which was built on an older version of it.">Your design changed since</span>' : ''}<button type="button" class="bl-btn ver-ok" data-sgact="accept" data-id="${s.id}">Accept into design</button><button type="button" class="bl-btn" data-sgact="discard" data-id="${s.id}">Discard</button>` : `<span class="stt s-${s.state === 'accepted' ? 'holds' : 'neutral'}">${s.state === 'accepted' ? 'Accepted' : 'Discarded'}</span>`}` : '';
  const st = !s && VER.cur === 'design' && m.stale && m.stale.n ? `<span class="ver-warn" title="${esc(m.stale.what.join('; '))}">${m.stale.n} stale change${m.stale.n > 1 ? 's' : ''} from an earlier import: open the Diagram to clean up</span>` : '';
  return `<div class="ver ${s ? 'on' : ''}"><span class="ver-l">Showing</span>${sel}${act}${st}</div>`;
}
document.addEventListener('change', ev => {
  if (typeof state === 'undefined' || !ev.target.matches || !ev.target.matches('[data-ver]')) return;
  const v = ev.target.value; VER.cur = v; const s = sgCurrent(); if (s && s.level !== state.path) { drShow(s.level, [], ''); return; } render();
});
document.addEventListener('click', ev => {
  if (typeof state === 'undefined') return; const el = ev.target.closest && ev.target.closest('[data-sgact]'); if (!el) return;
  const id = el.dataset.id; if (el.dataset.sgact === 'accept') { const s = sgGet(id); if (s && sgStale(s) && !confirm('Your design at this level changed after this suggestion was made. Accepting replaces it with the suggestion. Continue?')) return; sgAccept(id); } else sgDiscard(id);
  render(); if (typeof chRender === 'function') chRender();
});
(function () {
  const css = `
.ver{display:flex;align-items:center;gap:10px;flex-wrap:wrap;padding:7px 16px;border-bottom:1px solid var(--line);font-size:12.5px}
.ver.on{background:color-mix(in srgb,var(--sanc) 10%,var(--bg));border-bottom-color:color-mix(in srgb,var(--sanc) 45%,transparent)}
.ver-l{font:600 10.5px var(--sans);letter-spacing:.08em;text-transform:uppercase;color:var(--tx3)}
.ver-sel{max-width:min(420px,100%);font-weight:600}
.ver.on .ver-sel{border-color:var(--sanc)}
.ver-meta{color:var(--tx3);font-size:12px} .ver-meta .bl-led{display:inline}
.ver-warn{font-size:12px;color:var(--bend)}
.ver-ok{border-color:var(--sanc);color:var(--tx)}
`;
  const st = document.createElement('style'); st.id = 'ver-css'; st.textContent = css; document.head.appendChild(st);
})();
