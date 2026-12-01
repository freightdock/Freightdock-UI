// What the app knows about who is signed in and what this browser chose. Per-browser choices live in localStorage under
// `freightdock.*`, read in try/catch: blocked storage is a browser that chose nothing.

const read = (k) => { try { return localStorage.getItem('freightdock.' + k); } catch { return null; } };
const write = (k, v) => { try { if (v == null) localStorage.removeItem('freightdock.' + k); else localStorage.setItem('freightdock.' + k, v); } catch { /* not kept */ } };

export const state = {
  status: null,   // { name, version, configured }
  user: null,     // { id, name, role }
};

/** Whether the person's role is Administrator: what they are called, never what they may do (that is `can`). */
export const isAdmin = () => !!state.user && state.user.role === 'admin';

// What the person may do ("Access" 25, docs/permissions.md): the same rules as the server's `access::perm`, from the
// permissions `/api/me` sends. The server holds every request to them; these only decide what is offered.
const perms = () => (state.user && state.user.permissions) || { allow: [], deny: [] };
/** Whether a permission on `on` holds for `path`: the same path or one under it. */
export const covers = (on, path) => on === '/' || path === on || path.startsWith(on + '/');
const tokenLets = (p, x) => (!x.read_only || p.endsWith('.Audit')) && (!x.only || x.only.includes(p));
const denied = (p, path, x) => (x.deny || []).some((d) => d.privs.includes(p) && covers(d.path, path));
/** Whether the person has privilege `p` on `path`. */
export function can(p, path) {
  const x = perms();
  return tokenLets(p, x) && !denied(p, path, x) && (x.allow || []).some((a) => a.privs.includes(p) && covers(a.path, path));
}
/** Whether they have `p` on `path` or on something under it: enough to be shown the list. */
export function canWithin(p, path) {
  const x = perms();
  return can(p, path) || (tokenLets(p, x) && (x.allow || []).some((a) => a.privs.includes(p) && covers(path, a.path) && !denied(p, a.path, x)));
}
/** A stack's permission path: `/stacks/{its number}`, or `/stacks` for one without a number yet. */
export const stackPath = (s) => (s && s.id ? `/stacks/${s.id}` : '/stacks');
/** A node's permission path. */
export const nodePath = (id) => `/nodes/${id}`;

/** 'device', 'light' or 'dark'. */
export function themeChoice() {
  const theme = read('theme');
  return theme === 'light' || theme === 'dark' ? theme : 'device';
}
export function setTheme(theme) {
  write('theme', theme === 'light' || theme === 'dark' ? theme : null);
  if (theme === 'light' || theme === 'dark') document.documentElement.dataset.theme = theme;
  else delete document.documentElement.dataset.theme;
}

// ---- "new version" hint: a dot on Patch notes until the notes of the version running have been opened here
const SEEN_KEY = 'seenVersion';
const versionSubs = new Set();
export function hasUnseenVersion() {
  const v = state.status && state.status.version;
  return !!v && read(SEEN_KEY) !== v;
}
export function markVersionSeen(v) {
  if (v) write(SEEN_KEY, v);
  versionSubs.forEach((fn) => fn());
}
export function onVersionSeen(fn) { versionSubs.add(fn); return () => versionSubs.delete(fn); }
