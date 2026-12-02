// Permissions ("Access" 25, docs/permissions.md): roles (sets of privileges, built in or one's own) given to a person,
// a group or a built-in group on a path, or denied there. The Permissions page holds them all, with the groups and the
// roles; a stack's or a node's page opens the same list for that path only. What a person may do is the server's to decide:
// these pages only offer it.

import { h, mount } from './dom.js';
import { get, post, put, del } from './api.js';
import { can, covers } from './state.js';
import { loadInto, table } from './view.js';
import { openModal } from '../finui/components/modal/modal.js';
import { pageHeader } from '../finui/components/page-header/page-header.js';
import { card } from '../finui/components/card/card.js';
import { button } from '../finui/components/button/button.js';
import { status } from '../finui/components/badge/badge.js';
import { callout } from '../finui/components/callout/callout.js';
import { toast } from '../finui/components/toast/toast.js';
import { confirm } from './confirm.js';
import { pathOptions, matchPaths } from './paths.js';
import { t } from './i18n.js';

const manages = () => can('Access.Modify', '/access');

/** Whom a permission is to, as words. */
export function whom(p) {
  if (p.builtin_group) return t(`perms.builtin.${p.builtin_group}`);
  if (p.team) return t('perms.group', { name: p.team.name || '' });
  return (p.user && p.user.name) || '';
}

/** A select of people, groups and the built-in groups, valued `user:1`, `team:2` or `builtin:users`. */
function whoSelect(id, users, teams) {
  return h('select', { class: 'fui-field__input', id },
    h('option', { value: '' }, t('perms.choose_who')),
    h('optgroup', { label: t('perms.builtin_groups') }, ['admins', 'users'].map((g) => h('option', { value: `builtin:${g}` }, t(`perms.builtin.${g}`)))),
    h('optgroup', { label: t('perms.groups') }, teams.map((x) => h('option', { value: `team:${x.id}` }, x.name))),
    h('optgroup', { label: t('perms.people') }, users.filter((u) => !u.disabled).map((u) => h('option', { value: `user:${u.id}` }, u.name))));
}

function roleSelect(id, roles) {
  return h('select', { class: 'fui-field__input', id }, roles.map((r) => h('option', { value: r.name }, r.builtin ? `${r.name} ${t('perms.builtin_mark')}` : r.name)));
}

function field(id, label, input) {
  return h('div', { class: 'fui-field grow' }, h('label', { htmlFor: id, class: 'fui-field__label' }, label), input);
}

/** The body for POST /api/permissions from a `who` value. */
function subject(value) {
  const [k, v] = value.split(':');
  if (k === 'builtin') return { builtin_group: v };
  if (k === 'team') return { team_id: Number(v) };
  if (k === 'user') return { user_id: Number(v) };
  return null;
}

/** The cluster's nodes, stacks and storage, for the paths; what cannot be read is left out. */
async function clusterPaths() {
  const list = (url) => get(url).then((x) => (Array.isArray(x) ? x : [])).catch(() => []);
  const [nodes, stacks, storage] = await Promise.all([list('/api/cluster/nodes'), list('/api/cluster/stacks'), list('/api/cluster/storage')]);
  return pathOptions({ nodes, stacks, storage }, (key, vars) => t(key, vars));
}

/** A path, typed or picked: the list under the field holds every path there is (each stack by its number and name,
 *  each node and storage), narrowed as one types; a path not in it can still be typed. Arrows and Enter pick. */
function pathPicker(id, start) {
  const input = h('input', { class: 'fui-field__input mono', id, value: start, placeholder: t('perms.path_placeholder'), autocomplete: 'off', spellcheck: false,
    role: 'combobox', 'aria-expanded': 'false', 'aria-autocomplete': 'list', 'aria-controls': `${id}-list` });
  const list = h('ul', { class: 'fui-combobox__list', role: 'listbox', id: `${id}-list` });
  const pop = h('div', { class: 'fui-combobox__pop', hidden: true }, list);
  const root = h('div', { class: 'fui-combobox fd-path-picker' }, input, pop);
  let options = [], shown = [], active = 0, open = false;
  const loaded = clusterPaths().then((o) => { options = o; if (open) draw(); });
  function draw() {
    // Opened on a path already chosen, the whole list shows; typing narrows it.
    shown = matchPaths(options, input.dataset.typed === '1' ? input.value : '');
    active = Math.min(active, Math.max(0, shown.length - 1));
    if (!shown.length) { mount(list, h('li', { class: 'fui-combobox__empty' }, t('perms.no_path'))); input.removeAttribute('aria-activedescendant'); return; }
    mount(list, shown.map((o, i) => h('li', { id: `${id}-o${i}`, role: 'option', class: ['fui-combobox__option', i === active && 'is-active'], 'aria-selected': String(o.path === input.value),
      onPointerdown: (e) => { e.preventDefault(); pick(o); },
      onPointermove: () => { if (active !== i) { active = i; draw(); } } },
      h('span', { class: 'fd-path-picker__path mono' }, o.path),
      h('span', { class: 'fd-path-picker__what sub truncate' }, o.name ? `${o.name} · ${o.what}` : o.what))));
    input.setAttribute('aria-activedescendant', `${id}-o${active}`);
    list.querySelector('.is-active')?.scrollIntoView({ block: 'nearest' });
  }
  function show() {
    if (open) return;
    open = true; pop.hidden = false; input.setAttribute('aria-expanded', 'true');
    draw();
    document.addEventListener('pointerdown', outside, true);
  }
  function hide() {
    if (!open) return;
    open = false; pop.hidden = true; input.setAttribute('aria-expanded', 'false'); input.dataset.typed = '';
    document.removeEventListener('pointerdown', outside, true);
  }
  function pick(o) { input.value = o.path; hide(); }
  const outside = (e) => { if (!root.contains(e.target)) hide(); };
  input.addEventListener('focus', show);
  input.addEventListener('click', show);
  input.addEventListener('input', () => { input.dataset.typed = '1'; active = 0; if (open) draw(); else show(); });
  input.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowDown') { e.preventDefault(); if (!open) show(); else { active = Math.min(shown.length - 1, active + 1); draw(); } }
    else if (e.key === 'ArrowUp') { e.preventDefault(); active = Math.max(0, active - 1); draw(); }
    else if (e.key === 'Enter' && open && shown[active]) { e.preventDefault(); pick(shown[active]); }
    // Escape closes the list and stops there, so the dialog or page under it stays.
    else if (e.key === 'Escape' && open) { e.preventDefault(); e.stopPropagation(); hide(); }
    else if (e.key === 'Tab') hide();
  });
  return { el: root, input, loaded };
}

/** The form that adds a permission: on `path` (fixed), or on a path typed or picked. */
function addForm({ path, users, teams, roles, done }) {
  const picker = path ? null : pathPicker('perm-path', '/');
  const pathIn = picker ? picker.input : null;
  const who = whoSelect('perm-who', users, teams);
  const role = roleSelect('perm-role', roles);
  const deny = h('input', { type: 'checkbox', id: 'perm-deny' });
  const said = h('p', { class: 'sub', 'aria-live': 'polite' });
  const add = button({ variant: 'primary', type: 'submit' }, t('perms.add'));
  const form = h('form', { class: 'stack', novalidate: true },
    h('div', { class: 'row row--bottom wrap' },
      picker ? h('div', { class: 'fui-field grow' }, h('label', { htmlFor: 'perm-path', class: 'fui-field__label' }, t('perms.path')), picker.el) : null,
      field('perm-who', t('perms.who'), who), field('perm-role', t('perms.role'), role)),
    h('label', { class: 'row' }, deny, h('span', null, t('perms.deny_label'))),
    h('div', { class: 'row' }, add), said);
  form.addEventListener('submit', async (e) => {
    e.preventDefault();
    const to = subject(who.value);
    if (!to) { said.textContent = t('perms.choose_who'); return; }
    add.disabled = true;
    said.textContent = '';
    try {
      await post('/api/permissions', { path: path || pathIn.value.trim(), role: role.value, deny: deny.checked, ...to });
      done();
    } catch (x) { said.textContent = x.message; } finally { add.disabled = false; }
  });
  return form;
}

async function removePermission(p, done) {
  if (!(await confirm({ title: t('perms.remove_title'), body: t('perms.remove_body', { role: p.role, path: p.path, who: whom(p) }) }))) return;
  try { await del(`/api/permissions/${p.id}`); done(); } catch (e) { toast({ text: e.message, tone: 'critical' }); }
}

function permissionTable(rows, done, { showPath = true } = {}) {
  return table({
    rows, dense: true, label: t('perms.permissions'), empty: [t('perms.none'), ''],
    columns: [
      showPath ? { label: t('perms.path'), cell: (p) => h('span', { class: 'mono' }, p.path), sort: (p) => p.path } : null,
      { label: t('perms.who'), cell: (p) => whom(p), sort: (p) => whom(p) },
      { label: t('perms.role'), cell: (p) => h('span', { class: 'mono' }, p.role), sort: (p) => p.role },
      { label: '', cell: (p) => p.deny ? status({ tone: 'critical' }, t('perms.denied')) : status({ tone: 'good' }, t('perms.allowed')), sort: (p) => (p.deny ? 0 : 1) },
      manages() ? { label: '', nosort: true, cell: (p) => (p.fixed ? h('span', { class: 'faint', title: t('perms.fixed_title') }, t('perms.fixed'))
        : h('div', { class: 'row row--end' }, button({ size: 'sm', variant: 'danger', onClick: () => removePermission(p, done) }, t('common.remove')))) } : null,
    ].filter(Boolean),
  });
}

/** The permissions that hold on `path` (a stack's or a node's), shown as `label`: its own, and those from above. */
export function permissionsDialog(path, label) {
  const own = h('div'), above = h('div'), form = h('div');
  const body = h('div', { class: 'stack' }, h('p', { class: 'sub' }, t('perms.dialog_text', { path })), own, above, form);
  openModal({ title: t('perms.dialog_title', { name: label }), body });
  async function load() {
    try {
      const [ps, pv, users, teams] = await Promise.all([get('/api/permissions'), get('/api/privileges'), manages() ? get('/api/users') : [], get('/api/teams')]);
      const all = ps.permissions || [];
      mount(own, permissionTable(all.filter((p) => p.path === path), load, { showPath: false }));
      const inherited = all.filter((p) => p.path !== path && covers(p.path, path));
      mount(above, inherited.length ? h('div', { class: 'stack' }, h('p', { class: 'fui-field__label' }, t('perms.from_above')), permissionTable(inherited, load)) : null);
      mount(form, manages() ? addForm({ path, users: users.users || users || [], teams: teams.teams || teams || [], roles: pv.roles || [], done: load }) : null);
    } catch (e) { mount(own, h('p', { class: 'sub' }, e.message)); }
  }
  load();
}

// ---------------------------------------------------------------- the page

/** `/permissions`: the roles, every permission, and what one person ends up with. */
export function permissionsPage({ el, signal }) {
  const head = h('div'), body = h('div');
  el.append(head, body);
  mount(head, pageHeader(t('perms.title'), t('perms.sub')));
  const reload = loadInto(body, {
    signal,
    load: async (s) => {
      const [pv, ps, users, teams] = await Promise.all([get('/api/privileges', { signal: s }), get('/api/permissions', { signal: s }), get('/api/users', { signal: s }), get('/api/teams', { signal: s })]);
      return { pv, ps, users: users.users || users || [], teams: teams.teams || teams || [] };
    },
    draw: ({ pv, ps, users, teams }) => h('div', { class: 'stack' },
      card({ title: t('perms.permissions'), sub: t('perms.permissions_sub'), body: h('div', { class: 'stack' },
        permissionTable(ps.permissions || [], reload),
        manages() ? addForm({ users, teams, roles: pv.roles || [], done: reload }) : null) }),
      card({ title: t('perms.groups_title'), sub: t('perms.groups_sub'),
        actions: manages() ? button({ size: 'sm', onClick: () => groupDialog(null, users, reload) }, t('perms.group_new')) : null,
        body: groupTable(teams, users, ps.permissions || [], reload) }),
      card({ title: t('perms.roles'), sub: t('perms.roles_sub'),
        actions: manages() ? button({ size: 'sm', onClick: () => roleDialog(null, pv.privileges || [], reload) }, t('perms.role_add')) : null,
        body: roleTable(pv.roles || [], pv.privileges || [], reload) }),
      card({ title: t('perms.effective'), sub: t('perms.effective_sub'), body: effective(users) })),
  });
}

// ---------------------------------------------------------------- groups

/** The built-in groups, then one's own: who is in each (and which sign-in provider put them there), and how many
 *  permissions each has. */
function groupTable(teams, users, permissions, reload) {
  const count = (g) => permissions.filter((p) => p.builtin_group === g).length;
  const builtin = [
    { builtin: 'admins', name: t('perms.builtin.admins'), members: t('perms.admins_members'), permissions: count('admins') },
    { builtin: 'users', name: t('perms.builtin.users'), members: t('perms.everyone'), permissions: count('users') },
  ];
  const own = teams.map((g) => ({ ...g, members: g.members || [] }));
  const member = (m) => h('span', { class: 'row nowrap', title: m.synced_by ? t('perms.from_provider', { provider: m.synced_by }) : null },
    h('span', null, m.name), m.synced_by ? status({ tone: 'info', line: true }, t('perms.by_provider', { provider: m.synced_by })) : null);
  return h('div', { class: 'stack' }, table({
    rows: [...builtin, ...own], dense: true, filter: false, label: t('perms.groups_title'), empty: [t('perms.no_groups'), t('perms.no_groups_text')],
    columns: [
      { label: t('common.name'), cell: (g) => h('span', { class: g.builtin ? null : 'mono' }, g.name), sort: (g) => (g.builtin ? '' : g.name) },
      { label: t('perms.members'), cell: (g) => (typeof g.members === 'string' ? h('span', { class: 'sub' }, g.members)
        : g.members.length ? h('div', { class: 'row wrap' }, g.members.map(member)) : h('span', { class: 'faint' }, t('perms.no_members'))) },
      { label: t('perms.group_perms'), cell: (g) => String(g.permissions ?? ''), sort: (g) => g.permissions || 0 },
      manages() ? { label: '', nosort: true, cell: (g) => (g.builtin ? '' : h('div', { class: 'row row--end nowrap' },
        button({ size: 'sm', onClick: () => groupDialog(g, users, reload) }, t('common.edit')),
        button({ size: 'sm', variant: 'danger', onClick: () => removeGroup(g, reload) }, t('common.remove')))) } : null,
    ].filter(Boolean),
  }), own.length ? null : h('p', { class: 'sub' }, t('perms.no_groups_text')), h('p', { class: 'sub' }, t('perms.group_note')));
}

/** Makes a group (`g` null) or changes its name and members; a member a provider put in is marked. */
function groupDialog(g, users, reload) {
  const name = h('input', { class: 'fui-field__input mono', id: 'group-name', value: g ? g.name : '', autocomplete: 'off', placeholder: 'FreightdockGlobalReader' });
  const had = new Map((g ? g.members : []).map((m) => [m.id, m]));
  const boxes = users.filter((u) => !u.disabled || had.has(u.id)).map((u) => ({ id: u.id, box: h('input', { type: 'checkbox', id: `group-m-${u.id}`, checked: had.has(u.id) }), u }));
  const said = h('p', { class: 'sub', 'aria-live': 'polite' });
  const save = button({ variant: 'primary', type: 'submit' }, g ? t('common.save') : t('perms.group_new'));
  const form = h('form', { class: 'stack', novalidate: true },
    field('group-name', t('common.name'), name),
    h('fieldset', { class: 'stack' }, h('legend', { class: 'fui-field__label' }, t('perms.members')),
      boxes.map((b) => {
        const by = had.get(b.id) && had.get(b.id).synced_by;
        return h('label', { class: 'row', htmlFor: `group-m-${b.id}` }, b.box, h('span', null, b.u.name), by ? status({ tone: 'info', line: true, title: t('perms.from_provider', { provider: by }) }, t('perms.by_provider', { provider: by })) : null);
      })),
    h('div', { class: 'row' }, save), said);
  const m = openModal({ title: g ? t('perms.group_edit', { name: g.name }) : t('perms.group_new_title'), body: form, initialFocus: name });
  form.addEventListener('submit', async (e) => {
    e.preventDefault();
    const body = { name: name.value.trim(), members: boxes.filter((b) => b.box.checked).map((b) => b.id) };
    save.disabled = true;
    said.textContent = '';
    try {
      if (g) await put(`/api/teams/${g.id}`, body); else await post('/api/teams', body);
      m.close();
      reload();
    } catch (x) { said.textContent = x.message; } finally { save.disabled = false; }
  });
}

async function removeGroup(g, reload) {
  if (!(await confirm({ title: t('perms.group_remove_title', { name: g.name }), body: t('perms.group_remove_body') }))) return;
  try { await del(`/api/teams/${g.id}`); reload(); } catch (e) { toast({ text: e.message, tone: 'critical' }); }
}

// ---------------------------------------------------------------- roles

function roleTable(roles, privileges, reload) {
  const root = new Set(privileges.filter((p) => p.root).map((p) => p.name));
  return table({
    rows: roles, dense: true, label: t('perms.roles'), empty: [t('perms.no_roles'), ''],
    columns: [
      { label: t('perms.role'), cell: (r) => h('span', { class: 'row nowrap' }, h('span', { class: 'mono' }, r.name), r.builtin ? status({ tone: 'info' }, t('perms.builtin_word')) : null), sort: (r) => r.name },
      { label: t('perms.privileges'), cell: (r) => h('span', { class: 'sub' }, r.privs.length === privileges.length ? t('perms.all') : r.privs.join(', ')) },
      { label: '', cell: (r) => (r.privs.some((p) => root.has(p)) ? status({ tone: 'warning', title: t('perms.root_title') }, t('perms.root')) : '') },
      manages() ? { label: '', nosort: true, cell: (r) => (r.builtin ? '' : h('div', { class: 'row row--end nowrap' },
        button({ size: 'sm', onClick: () => roleDialog(r, privileges, reload) }, t('common.edit')),
        button({ size: 'sm', variant: 'danger', onClick: () => removeRole(r, reload) }, t('common.remove')))) } : null,
    ].filter(Boolean),
  });
}

/** Makes a role (`r` null) or changes one's privileges, ticked from every privilege there is, the root ones marked. */
function roleDialog(r, privileges, reload) {
  const name = h('input', { class: 'fui-field__input mono', id: 'role-name', value: r ? r.name : '', disabled: !!r, autocomplete: 'off' });
  const had = new Set(r ? r.privs : []);
  const boxes = privileges.map((p) => ({ p, box: h('input', { type: 'checkbox', checked: had.has(p.name) }) }));
  const groups = [...new Set(privileges.map((p) => p.name.split('.')[0]))];
  const said = h('p', { class: 'sub', 'aria-live': 'polite' });
  const save = button({ variant: 'primary', type: 'submit' }, r ? t('common.save') : t('perms.role_add'));
  const form = h('form', { class: 'stack', novalidate: true },
    field('role-name', t('perms.role_name'), name),
    callout({ tone: 'info', body: t('perms.root_note') }),
    h('div', { class: 'fd-priv-grid' }, groups.map((g) => h('fieldset', { class: 'stack' }, h('legend', { class: 'fui-field__label' }, g),
      boxes.filter((b) => b.p.name.split('.')[0] === g).map((b) => h('label', { class: 'row' }, b.box, h('span', { class: 'mono' }, b.p.name), b.p.root ? status({ tone: 'warning' }, t('perms.root')) : null))))),
    h('div', { class: 'row' }, save), said);
  const m = openModal({ title: r ? t('perms.role_edit', { name: r.name }) : t('perms.role_add'), body: form, initialFocus: r ? undefined : name });
  form.addEventListener('submit', async (e) => {
    e.preventDefault();
    const privs = boxes.filter((b) => b.box.checked).map((b) => b.p.name);
    save.disabled = true;
    said.textContent = '';
    try {
      if (r) await put(`/api/roles/${encodeURIComponent(r.name)}`, { privs });
      else await post('/api/roles', { name: name.value.trim(), privs });
      m.close();
      reload();
    } catch (x) { said.textContent = x.message; } finally { save.disabled = false; }
  });
}

async function removeRole(r, reload) {
  if (!(await confirm({ title: t('perms.role_remove_title', { name: r.name }), body: t('perms.role_remove_body') }))) return;
  try { await del(`/api/roles/${encodeURIComponent(r.name)}`); reload(); } catch (e) { toast({ text: e.message, tone: 'critical' }); }
}

/** Pick a person: what they end up with, path by path, allowed and denied. */
function effective(users) {
  const who = h('select', { class: 'fui-field__input', id: 'eff-who' }, h('option', { value: '' }, t('perms.choose_person')), users.map((u) => h('option', { value: u.id }, u.name)));
  const out = h('div');
  who.addEventListener('change', async () => {
    if (!who.value) { mount(out, null); return; }
    try {
      const p = await get(`/api/users/${encodeURIComponent(who.value)}/permissions`);
      const rows = [...(p.allow || []).map((x) => ({ ...x, deny: false })), ...(p.deny || []).map((x) => ({ ...x, deny: true }))];
      mount(out, table({
        rows, dense: true, label: t('perms.effective'), empty: [t('perms.nothing'), ''],
        columns: [
          { label: t('perms.path'), cell: (x) => h('span', { class: 'mono' }, x.path), sort: (x) => x.path },
          { label: '', cell: (x) => (x.deny ? status({ tone: 'critical' }, t('perms.denied')) : status({ tone: 'good' }, t('perms.allowed'))) },
          { label: t('perms.privileges'), cell: (x) => h('span', { class: 'sub' }, x.privs.join(', ')) },
        ],
      }));
    } catch (e) { mount(out, h('p', { class: 'sub' }, e.message)); }
  });
  return h('div', { class: 'stack' }, h('p', { class: 'sub' }, t('perms.deny_wins')), field('eff-who', t('perms.person'), who), out);
}
