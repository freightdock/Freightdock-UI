// The browser's `can` follows the server's rules (crates/server/src/access/perm.rs): run by qa/js-check.sh.
import test from 'node:test';
import assert from 'node:assert/strict';
import { state, can, canWithin, covers } from '../web/assets/js/state.js';

const as = (permissions) => { state.user = { id: 1, role: 'user', permissions }; };

test('a path covers itself and what is under it, and nothing beside it', () => {
  assert.ok(covers('/', '/stacks/105'));
  assert.ok(covers('/stacks', '/stacks/105'));
  assert.ok(!covers('/stacks/10', '/stacks/105'));
  assert.ok(!covers('/stacks/105', '/stacks'));
});

test('a deny wins wherever it is', () => {
  as({ allow: [{ path: '/', privs: ['Network.Pool', 'Stack.Deploy'] }], deny: [{ path: '/', privs: ['Network.Pool'] }] });
  assert.ok(can('Stack.Deploy', '/stacks/105'));
  assert.ok(!can('Network.Pool', '/network'));
});

test('a list is offered to whoever has the privilege on something in it', () => {
  as({ allow: [{ path: '/stacks/105', privs: ['Stack.Audit'] }], deny: [] });
  assert.ok(canWithin('Stack.Audit', '/stacks'));
  assert.ok(!can('Stack.Audit', '/stacks'));
  assert.ok(!canWithin('Node.Audit', '/nodes'));
});

test('a token narrows its owner', () => {
  as({ allow: [{ path: '/', privs: ['Stack.Audit', 'Stack.Operate'] }], deny: [], read_only: true });
  assert.ok(can('Stack.Audit', '/stacks/1'));
  assert.ok(!can('Stack.Operate', '/stacks/1'));
  as({ allow: [{ path: '/', privs: ['Stack.Audit', 'Stack.Operate'] }], deny: [], only: ['Stack.Audit'] });
  assert.ok(!can('Stack.Operate', '/stacks/1'));
});
