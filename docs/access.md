# Users, teams and roles

## Administrators and users

Everybody is an **Administrator** or a **user**, and that puts them in a built-in group: Administrators may do
everything, Users read the cluster. What anybody else may do, more or less, is given with **permissions**, as in
Proxmox: a role (a set of privileges) on a path, to a person or a group, or denied there. See
[permissions.md](permissions.md) for every privilege, path and built-in role, with examples.

**Users** (administrators): make a local user with a name and a password (at least 12 characters), set the role, rename,
disable and enable, give a new password, remove. Disabling and a new password end that person's sessions at once.
The last administrator who is not disabled cannot be demoted, disabled or removed, and nobody can demote, disable or
remove themselves.

Anybody changes their own password in **Account**, with the one it replaces; their other sessions end, and their API
tokens are revoked.

People who sign in through single sign-on or a directory are users too ([sso.md](sso.md)); they have no password here,
and their provider's groups can make them Administrators.

## Teams

**Users**, the teams part: make a team, name its members. A person sees the names of the teams they are in. A sign-in
provider can put people in teams from its groups ([sso.md](sso.md)).

A team is a group for permissions: give it a role on a path on the **Permissions** page, and every member has it. A
sign-in provider's groups can put people in teams at every sign-in, so membership is kept in the provider
([sso.md](sso.md)).

## API tokens

In **Account**, anybody makes API tokens for scripts: shown once, good for 30, 90 or 365 days or until revoked, and
read-only, or narrowed to a role, if you like. A token may do what its owner may, as they are now, or less: a
read-only one only reads, and one narrowed to a role has only that role's privileges where its owner has them. See
[reference/api.md](reference/api.md).

## Logs

- **Activity log** (administrators): every change made through Freightdock, with who, what, which and from where, and
  which API token when one was used.
- **Auth log** (administrators): every sign-in and failed one, sign-out, SSO sign-in and refusal, account linked, and
  API token use.

Both filter by kind, person and time, and export as CSV.
