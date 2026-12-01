# Permissions

Freightdock's permissions work as Proxmox's do: **privileges** are the smallest rights, a **role** is a set of
privileges, and a **permission** gives a role to a user or a group **on a path**. A permission on a path holds for
everything under it (`/stacks` covers `/stacks/105`).

One thing is Freightdock's own: a permission can **deny**. A denied privilege is gone on that path and everything
under it, whatever else allows it, even a permission on `/` and even for an Administrator. So "an administrator who
may not touch the network" is the Administrators' role plus a deny of networking.

## Paths

| Path | What is there |
| --- | --- |
| `/` | everything |
| `/access` | users, groups, roles and permissions |
| `/settings` | Freightdock's own settings: sign-in providers, two-factor, appearance, MCP |
| `/logs` | the activity log and the auth log |
| `/cluster` | the managers, the cluster's name and settings, fencing, releases and upgrades, backups, join tokens |
| `/nodes`, `/nodes/{node id}` | the nodes, or one |
| `/stacks`, `/stacks/{stack id}` | the stacks, or one, by its number (from 100, as a Proxmox VM's) |
| `/network` | the floating address pool and the traffic map |
| `/storage`, `/storage/{name}` | the cluster's storage, or one storage; Ceph's setup is on `/storage` |
| `/integrations/registries` | registry logins |
| `/integrations/notifications` | where the cluster's news goes |
| `/integrations/portainer` | importing from Portainer |

A stack's number never changes and is never given to another stack, so a permission on `/stacks/105` never reaches
a stack made later under the same name.

## Privileges

Every privilege that ends in `.Audit` only reads. **Root** marks a privilege that gives root on the nodes, or a way
to get every other privilege: give it as you would give an Administrator's role.

### Freightdock itself

| Privilege | Path | Allows | Root |
| --- | --- | --- | --- |
| `Access.Audit` | `/access` | see users, groups, roles and permissions | |
| `Access.Modify` | `/access` | make, change and remove users, groups, roles and permissions; new passwords; turn off someone's two-factor | **root**: one can give oneself anything |
| `Settings.Audit` | `/settings` | see Freightdock's settings (never a secret) | |
| `Settings.Modify` | `/settings` | appearance, the two-factor policy, MCP on or off and its tokens | |
| `Settings.SSO` | `/settings` | sign-in providers and their group rules | **root**: a provider's groups can make anybody an Administrator |
| `Logs.Audit` | `/logs` | the activity log and the auth log | |

### The cluster

| Privilege | Path | Allows | Root |
| --- | --- | --- | --- |
| `Sys.Audit` | `/cluster` | the managers, events, recoveries, releases and the upgrade, the cluster's settings (never a secret) | |
| `Sys.Modify` | `/cluster` | the cluster's and managers' names, the cluster's settings, fencing and its providers (Proxmox, Redfish) | |
| `Sys.Managers` | `/cluster` | remove a manager | |
| `Sys.Join` | `/cluster` | make join tokens for workers and managers | **root**: a manager holds the cluster's CA, a worker runs workloads |
| `Sys.Upgrade` | `/cluster` | give the cluster a release and roll it out | **root**: every node runs the release as root |
| `Sys.Backup` | `/cluster` | take, list and download backups | **root**: a backup holds the whole cluster and its CA |

### Nodes

| Privilege | Path | Allows | Root |
| --- | --- | --- | --- |
| `Node.Audit` | `/nodes/{id}` | see the node: its health, report, labels, drain | |
| `Node.Modify` | `/nodes/{id}` | name, labels, drain and end a drain, let a fenced node back in | |
| `Node.Remove` | `/nodes/{id}` | take the node out of the cluster | |
| `Node.Docker.Audit` | `/nodes/{id}` | the node's Docker pages: containers, logs, inspect, images, volumes, networks (environments and logs can hold secrets) | |
| `Node.Docker.Operate` | `/nodes/{id}` | start, stop and restart its containers | |
| `Node.Docker.Modify` | `/nodes/{id}` | remove containers and images, pull, prune | |
| `Node.Shell` | `/nodes/{id}` | a shell on the node, or in its containers | **root** |
| `Node.Commands` | `/nodes/{id}` | send the node's worker a command (it can run any container) | **root** |

### Stacks

| Privilege | Path | Allows | Root |
| --- | --- | --- | --- |
| `Stack.Audit` | `/stacks/{id}` | see the stack: its file, workloads and recoveries | |
| `Stack.Operate` | `/stacks/{id}` | start, stop and restart it | |
| `Stack.Deploy` | `/stacks/{id}`, `/stacks` to make one | make or change the stack from its Compose file, without host paths | |
| `Stack.HostMount` | `/stacks/{id}`, `/stacks` | a Compose file that mounts a path of the node (`/srv/x:/x`); also needs `Stack.Deploy` | **root**: `/:/host` is the whole node |
| `Stack.Move` | `/stacks/{id}` | move its workloads to other nodes | |
| `Stack.Remove` | `/stacks/{id}` | remove it | |

A stack's Compose file is the only way a stack reaches its node: the managers refuse `privileged`, devices, extra
capabilities and the host's network. So deploying is not root, and mounting a host path is.

### Network

| Privilege | Path | Allows | Root |
| --- | --- | --- | --- |
| `Network.Audit` | `/network` | the floating address pool and the traffic map | |
| `Network.Pool` | `/network` | add and remove floating addresses | |
| `Network.Expose` | `/stacks/{id}` | what a stack exposes on the pool's addresses | |

### Storage

| Privilege | Path | Allows | Root |
| --- | --- | --- | --- |
| `Storage.Audit` | `/storage/{name}` | the storages, what they hold and how they are doing; Ceph's setup | |
| `Storage.Modify` | `/storage/{name}`, `/storage` to add one | add and remove a storage, set its keys or password | |
| `Storage.Ceph` | `/storage` | set Ceph up on the nodes' disks | **root**: it wipes the disks it is given |

### Integrations

| Privilege | Path | Allows | Root |
| --- | --- | --- | --- |
| `Registry.Audit` | `/integrations/registries` | the registry logins (never their passwords) | |
| `Registry.Modify` | `/integrations/registries` | add, test and remove them | |
| `Notify.Audit` | `/integrations/notifications` | where the cluster's news goes | |
| `Notify.Modify` | `/integrations/notifications` | add, test and remove channels | |
| `Portainer.Import` | `/integrations/portainer` | connect to a Portainer and import its stacks (each import also needs `Stack.Deploy` on `/stacks`, and `Stack.HostMount` for a file that mounts a host path) | |

Everybody signed in manages their own account, two-factor and API tokens, and sees the patch notes: no privilege
is needed.

## Built-in roles

| Role | Privileges |
| --- | --- |
| `Administrator` | all of them |
| `Viewer` | `Sys.Audit`, `Node.Audit`, `Stack.Audit`, `Network.Audit`, `Storage.Audit` |
| `Auditor` | every `.Audit` privilege |
| `StackOperator` | `Stack.Audit`, `Stack.Operate` |
| `NodeOperator` | `Node.Audit`, `Node.Docker.Audit`, `Node.Docker.Operate` |

The built-in roles cannot be changed or removed; make your own beside them.

## Groups

There are two built-in groups: **Administrators** (the users whose role is Administrator) have `Administrator` on `/`,
and **Users** (everybody) have `Viewer` on `/`. The Administrators' permission cannot be removed. The Users'
can: then a user sees only what a permission gives them.

Every other group is yours: make it by hand, or let a sign-in provider make it and put people in it from their
groups at every sign-in ([sso.md](sso.md)). A provider's group rule `/^Freightdock(.+)$/` to `Freightdock$1` keeps the
names the same on both sides.

## Examples

| Who | Groups | Permissions | Gets |
| --- | --- | --- | --- |
| Bob | Users, `freightdockGlobalReader` | `freightdockGlobalReader`: `Auditor` on `/` | reads everything, changes nothing |
| Mike | Users, `FreightdockCephAdmin` | `FreightdockCephAdmin`: a role `CephAdmin` (`Storage.Audit`, `Storage.Modify`, `Storage.Ceph`) on `/storage` | runs the cluster's storage and Ceph |
| Daniel | Administrators, `FreightdockDisallowNetworking` | `FreightdockDisallowNetworking`: **deny** a role `Networking` (`Network.Pool`, `Network.Expose`) on `/` | everything but the pool and exposures |
| Eva | Users | Eva: `StackOperator` on `/stacks/105` | starts, stops and restarts that one stack |

## Nobody is locked out

A change is refused when it would leave no enabled user with `Access.Modify` on `/access`: a deny, a role changed, a
permission removed or a user disabled. The local sign-in stays as the way in when a provider is down.

## API and MCP tokens

A token belongs to the user who made it, and can never do more than that user can do now: when the user loses a
privilege, so do their tokens. A token can be narrowed further:

- **read-only**: only the `.Audit` privileges of its user;
- **a role**: only the privileges in that role, where its user has them.

MCP uses the same tokens, so an agent can do what its token allows and nothing more.

The managers' own admin API (`freightdock-manager` on a manager's host, and Freightdock talking to the managers)
keeps one token with full access: it is the cluster's control channel, and whoever holds it is root on a manager's
host already. People and scripts go through Freightdock's API, where these permissions hold.
