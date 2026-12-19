/* Project rules UI: write down a decision so the map stops reporting it as broken.
   A rule allows references from one part to another (optionally of one kind), with the reason in words. */
const PRJF = { open: null };
function prjInspHtml(it) {
  if (it.boundary || it.from.startsWith('g:') || it.to.startsWith('g:')) return '';
  const rule = it.cls && it.cls.prj ? prjRules().find(r => r.id === it.cls.prj) : null;
  if (rule) return `<div class="prj-box"><div class="eyebrow">Project rule</div><p style="color:var(--tx)">${esc(rule.why)}</p><p class="note">Allows ${esc(rule.fromName)} → ${esc(rule.toName)}${rule.kind ? ' (' + esc(rule.kind) + ' only)' : ''}. Written ${esc(rule.at)}.</p><button type="button" class="linkbtn" data-prjdel="${esc(rule.id)}">Remove the rule</button></div>`;
  if (!isEx(it.cat) && !(it.cls && it.cls.evup)) return '';
  const kinds = Object.keys(it.kinds || {}), key = it.key;
  if (PRJF.open !== key) return `<button type="button" class="openbtn" data-prjopen="${esc(key)}">${it.cls && it.cls.evup ? 'Name the decision behind this…' : 'This is on purpose: write a rule…'}</button>`;
  return `<form class="prj-box" data-prjform="${esc(key)}"><div class="eyebrow">New project rule</div><p class="note">Allow references from <b>${esc(nameOf(it.from))}</b> to <b>${esc(nameOf(it.to))}</b>. The map will show them as allowed, with your reason, on every branch and import of ${esc(S.repo ? S.repo.name : S.label)}.</p>
    <label class="bl-f">Why it is allowed<input name="why" required maxlength="300" placeholder="e.g. ADR 0011: the backend pushes revision events up to the UI"></label>
    <label class="bl-f">Applies to<select name="kind"><option value="">every kind of reference</option>${kinds.map(k => `<option value="${esc(k)}" ${kinds.length === 1 ? 'selected' : ''}>${esc(k)} only</option>`).join('')}</select></label>
    <div class="row"><button type="submit" class="openbtn">Save the rule</button><button type="button" class="linkbtn" data-prjcancel>Cancel</button></div></form>`;
}
function prjAdd(from, to, kind, why, by) {
  const r = { id: 'r' + Date.now().toString(36), from, to, fromName: nameOf(from), toName: nameOf(to), kind: kind || '', why: String(why).slice(0, 300), by: by || 'you', at: new Date().toISOString().slice(0, 10) };
  prjRules().push(r); prjSave(); return r;
}
function prjSectionHtml() {
  const rs = prjRules(), modelExc = (S.modelExceptions || []);
  return `<section><h2>Project rules</h2><p class="sub">Decisions written down for ${esc(S.repo ? S.repo.name : S.label)}. References they cover show as allowed, with the reason, instead of broken. Write one from any flagged reference on the Map. They live in this browser; copy them into architecture.json to share them.</p>
    ${rs.length ? `<div class="tblwrap"><table><thead><tr><th>Allows</th><th>Why</th><th>Written</th><th></th></tr></thead><tbody>${rs.map(r => `<tr><td class="mono" style="white-space:nowrap">${esc(r.fromName)} → ${esc(r.toName)}${r.kind ? ` <span class="note">(${esc(r.kind)})</span>` : ''}</td><td>${esc(r.why)}</td><td class="num">${esc(r.at)}${r.by === 'claude' ? ' · Claude' : ''}</td><td><button type="button" class="linkbtn" data-prjdel="${esc(r.id)}">Remove</button></td></tr>`).join('')}</tbody></table></div><div class="row"><button type="button" class="openbtn" data-prjcopy>Copy as architecture.json exceptions</button><span class="note" id="prjCopied"></span></div>` : '<p class="note">No project rules yet.</p>'}</section>`;
}
function prjJson() { return JSON.stringify({ rules: { exceptions: prjRules().map(r => Object.assign({ from: r.fromName, to: r.toName }, r.kind ? { kind: r.kind } : {}, { why: r.why })) } }, null, 2); }
function prjRerender() { cache = new Map(); if (S) { S.recCache = null; S.planCache = null; S.preCache = null; } render(); }
document.addEventListener('click', ev => {
  if (typeof state === 'undefined') return; const q = s => ev.target.closest && ev.target.closest(s); let el;
  if ((el = q('[data-prjopen]'))) { PRJF.open = el.dataset.prjopen; renderInsp(); const i = document.querySelector('[data-prjform] input[name="why"]'); if (i) i.focus(); return; }
  if ((el = q('[data-prjcancel]'))) { PRJF.open = null; renderInsp(); return; }
  if ((el = q('[data-prjdel]'))) { if (!confirm('Remove this rule? The references it covers will be checked again.')) return; PRJ.list = prjRules().filter(r => r.id !== el.dataset.prjdel); prjSave(); prjRerender(); return; }
  if ((el = q('[data-prjcopy]'))) { const t = prjJson(); (navigator.clipboard ? navigator.clipboard.writeText(t) : Promise.reject()).then(() => { $('prjCopied').textContent = 'Copied.'; }, () => { $('prjCopied').innerHTML = `<textarea class="bl-out" readonly>${esc(t)}</textarea>`; }); return; }
  if ((el = q('[data-prjrule]'))) { const r = typeof CHT !== 'undefined' && CHT.pay[+el.dataset.prjrule]; if (!r) return; prjAdd(r.from, r.to, r.kind, r.why, 'claude'); el.closest('.ch-card').querySelector('.ch-k').textContent = 'Rule added'; el.remove(); prjRerender(); return; }
});
document.addEventListener('submit', ev => {
  const f = ev.target; if (!f.dataset || !f.dataset.prjform) return; ev.preventDefault();
  const it = VW.items.get(f.dataset.prjform); if (!it) return; const why = f.why.value.trim(); if (!why) return;
  prjAdd(it.from, it.to, f.kind.value, why, 'you'); PRJF.open = null; prjRerender();
});
(function () { const st = document.createElement('style'); st.textContent = `.prj-box{border:1px solid color-mix(in srgb,var(--sanc) 45%,transparent);border-radius:8px;padding:10px 12px;display:flex;flex-direction:column;gap:8px;background:color-mix(in srgb,var(--sanc) 6%,transparent)}`; document.head.appendChild(st); })();
