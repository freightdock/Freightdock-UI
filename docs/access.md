# Users, groups and roles

## Administrators and users

Everybody is an **Administrator** or a **user**, and that puts them in a built-in group: Administrators may do
everything, Users read the cluster. What anybody else may do, more or less, is given with **permissions**: a role
(a set of privileges) on a path, to a person or a group, or denied there. See
[permissions.md](permissions.md) for every privilege, path and built-in role, with examples.

**Users** (administrators): make a local user with a name and a password (at least 12 characters), set the role, rename,
disable and enable, give a new password, remove. Disabling and a new password end that person's sessions at once.
The last administrator who is not disabled cannot be demoted, disabled or removed, and nobody can demote, disable or
remove themselves.

Anybody changes their own password in **Account**, with the one it replaces; their other sessions end, and their API
tokens are revoked.

People who sign in through single sign-on or a directory are users too ([sso.md](sso.md)); they have no password here,
and their provider's groups can make them Administrators.

## Groups

On the **Permissions** page, **Groups**: make a group, name its members, and give it permissions there; every member
has them. Besides the built-in Administrators and Users, the groups are yours. A person sees the names of the groups
they are in. (The code and API call them teams: `/api/teams`.)

A sign-in provider can put people in groups at every sign-in: in each group named as one of their provider's groups,
or by its rules, and out again when they leave the provider's group ([sso.md](sso.md)). A member put in by hand stays.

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
