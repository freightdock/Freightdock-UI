// The paths the Permissions page offers, and how typing narrows them: run by qa/js-check.sh.
import test from 'node:test';
import assert from 'node:assert/strict';
import { pathOptions, matchPaths } from '../web/assets/js/paths.js';

const said = (key, vars) => (vars ? `${key} ${Object.values(vars).join(' ')}` : key);
const cluster = {
  nodes: [{ id: 'aaaa-1', name: 'vm1' }, { id: 'bbbb-2', hostname: 'docker' }],
  stacks: [{ id: 106, name: 'other' }, { id: 105, name: 'web' }, { id: 0, name: 'old' }],
  storage: [{ name: 'nas' }],
};

test('every path there is, in the order of the tree, each stack by its number', () => {
  const paths = pathOptions(cluster, said).map((o) => o.path);
  assert.deepEqual(paths, [
    '/', '/access', '/settings', '/logs', '/cluster',
    '/nodes', '/nodes/aaaa-1', '/nodes/bbbb-2',
    '/stacks', '/stacks/105', '/stacks/106',
    '/network',
    '/storage', '/storage/nas',
    '/integrations', '/integrations/registries', '/integrations/notifications', '/integrations/portainer',
  ]);
});

test('a stack, node or storage is named beside its path', () => {
  const o = pathOptions(cluster, said);
  assert.equal(o.find((x) => x.path === '/stacks/105').name, 'web');
  assert.equal(o.find((x) => x.path === '/nodes/bbbb-2').name, 'docker');
  assert.equal(o.find((x) => x.path === '/storage/nas').name, 'nas');
  assert.ok(o.every((x) => x.what), 'and every path says what is there');
});

test('typing narrows the list by path, name or what is there, the paths that start with it first', () => {
  const o = pathOptions(cluster, said);
  assert.deepEqual(matchPaths(o, 'web').map((x) => x.path), ['/stacks/105']);
  assert.deepEqual(matchPaths(o, '/stacks').map((x) => x.path), ['/stacks', '/stacks/105', '/stacks/106']);
  assert.deepEqual(matchPaths(o, 'STACKS/10').map((x) => x.path), ['/stacks/105', '/stacks/106'], 'case ignored');
  assert.deepEqual(matchPaths(o, 'docker').map((x) => x.path), ['/nodes/bbbb-2']);
  assert.deepEqual(matchPaths(o, 'node vm1').map((x) => x.path), ['/nodes/aaaa-1'], 'every word');
  assert.equal(matchPaths(o, '').length, o.length, 'nothing typed is everything');
  assert.deepEqual(matchPaths(o, 'nowhere'), []);
  const s = matchPaths(o, 'storage').map((x) => x.path);
  assert.deepEqual(s.slice(0, 2), ['/storage', '/storage/nas'], 'the paths that start with it come before the ones that only mention it');
});
