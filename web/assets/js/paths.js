// The paths a permission can be on ("Access" 25, docs/permissions.md), for the Permissions page to offer as one types:
// the fixed ones, and each node, stack (by its number) and storage the cluster has. No DOM here, so qa/ tests it.

/** Every path, in the order of the tree: `{ path, name, what }`, `name` the node's, stack's or storage's own.
 *  `say(key, vars)` gives the words (i18n's `t`). */
export function pathOptions({ nodes = [], stacks = [], storage = [] }, say) {
  const fixed = (path, key) => ({ path, name: '', what: say(`perms.paths.${key}`) });
  const nodeName = (n) => n.name || n.hostname || n.id;
  return [
    fixed('/', 'root'), fixed('/access', 'access'), fixed('/settings', 'settings'), fixed('/logs', 'logs'), fixed('/cluster', 'cluster'),
    fixed('/nodes', 'nodes'),
    ...nodes.map((n) => ({ path: `/nodes/${n.id}`, name: nodeName(n), what: say('perms.paths.node') })),
    fixed('/stacks', 'stacks'),
    ...stacks.filter((s) => s.id).sort((a, b) => a.id - b.id).map((s) => ({ path: `/stacks/${s.id}`, name: s.name, what: say('perms.paths.stack') })),
    fixed('/network', 'network'),
    fixed('/storage', 'storage'),
    ...storage.map((s) => ({ path: `/storage/${s.name}`, name: s.name, what: say('perms.paths.one_storage') })),
    fixed('/integrations', 'integrations'), fixed('/integrations/registries', 'registries'),
    fixed('/integrations/notifications', 'notifications'), fixed('/integrations/portainer', 'portainer'),
  ];
}

/** The options that hold every word typed, in their path, name or description, case ignored; the paths that start
 *  with what was typed first, each group in the tree's order. */
export function matchPaths(options, typed) {
  const q = String(typed || '').trim().toLowerCase();
  if (!q) return options;
  const words = q.split(/\s+/);
  const hit = options.filter((o) => {
    const text = `${o.path} ${o.name} ${o.what}`.toLowerCase();
    return words.every((w) => text.includes(w));
  });
  const starts = (o) => o.path.toLowerCase().startsWith(q);
  return [...hit.filter(starts), ...hit.filter((o) => !starts(o))];
}
