//! Permissions as Proxmox has them ("Access" 25, docs/permissions.md): privileges, roles (sets of privileges), and
//! permissions that give a role to a user or a group on a path, for that path and everything under it. A permission
//! can deny instead: a denied privilege is gone on its path and under it, whatever allows it elsewhere.
//!
//! This module is the rules alone: what a person's permissions are (`Perms`), read from the database by `load`.

use std::collections::BTreeSet;

use crate::auth::User;
use crate::db::rusqlite::{self, Connection, OptionalExtension, params};

/// Every privilege: its name, and whether it gives root on the nodes or a way to every other privilege.
pub const PRIVS: &[(&str, bool)] = &[
    ("Access.Audit", false),
    ("Access.Modify", true),
    ("Settings.Audit", false),
    ("Settings.Modify", false),
    ("Settings.SSO", true),
    ("Logs.Audit", false),
    ("Sys.Audit", false),
    ("Sys.Modify", false),
    ("Sys.Managers", false),
    ("Sys.Join", true),
    ("Sys.Upgrade", true),
    ("Sys.Backup", true),
    ("Node.Audit", false),
    ("Node.Modify", false),
    ("Node.Remove", false),
    ("Node.Docker.Audit", false),
    ("Node.Docker.Operate", false),
    ("Node.Docker.Modify", false),
    ("Node.Shell", true),
    ("Node.Commands", true),
    ("Stack.Audit", false),
    ("Stack.Operate", false),
    ("Stack.Deploy", false),
    ("Stack.HostMount", true),
    ("Stack.Move", false),
    ("Stack.Remove", false),
    ("Network.Audit", false),
    ("Network.Pool", false),
    ("Network.Expose", false),
    ("Storage.Audit", false),
    ("Storage.Modify", false),
    ("Storage.Ceph", true),
    ("Registry.Audit", false),
    ("Registry.Modify", false),
    ("Notify.Audit", false),
    ("Notify.Modify", false),
    ("Portainer.Import", false),
];

/// Whether `p` is a privilege.
pub fn known(p: &str) -> bool {
    PRIVS.iter().any(|(n, _)| *n == p)
}

/// A privilege that only reads.
pub fn reads(p: &str) -> bool {
    p.ends_with(".Audit")
}

/// The built-in roles, which cannot be changed: their names and privileges.
pub fn builtin_role(name: &str) -> Option<BTreeSet<String>> {
    let set = |ps: &[&str]| ps.iter().map(|p| p.to_string()).collect();
    Some(match name {
        "Administrator" => PRIVS.iter().map(|(p, _)| p.to_string()).collect(),
        "Viewer" => set(&["Sys.Audit", "Node.Audit", "Stack.Audit", "Network.Audit", "Storage.Audit"]),
        "Auditor" => PRIVS.iter().map(|(p, _)| *p).filter(|p| reads(p)).map(str::to_string).collect(),
        "StackOperator" => set(&["Stack.Audit", "Stack.Operate"]),
        "NodeOperator" => set(&["Node.Audit", "Node.Docker.Audit", "Node.Docker.Operate"]),
        _ => return None,
    })
}

pub const BUILTIN_ROLES: [&str; 5] = ["Administrator", "Viewer", "Auditor", "StackOperator", "NodeOperator"];

/// A path a permission may be on: `/`, or `/` and segments of letters, digits, `.`, `_` and `-`, at most 200 long.
pub fn valid_path(p: &str) -> bool {
    p == "/"
        || (p.len() <= 200
            && p.starts_with('/')
            && !p.ends_with('/')
            && p[1..].split('/').all(|s| !s.is_empty() && s != "." && s != ".." && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))))
}

/// Whether a permission on `on` holds for `path`: the same path or one under it.
pub fn covers(on: &str, path: &str) -> bool {
    on == "/" || path == on || path.strip_prefix(on).is_some_and(|rest| rest.starts_with('/'))
}

/// One person's permissions, as they are now, with the token they came with if any.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Perms {
    /// Privileges allowed on a path (and under it).
    pub allow: Vec<(String, BTreeSet<String>)>,
    /// Privileges denied on a path (and under it), whatever allows them.
    pub deny: Vec<(String, BTreeSet<String>)>,
    /// A token narrowed to a role: only these privileges.
    pub only: Option<BTreeSet<String>>,
    /// A read-only token: only the privileges that read.
    pub read_only: bool,
}

impl Perms {
    /// Whether the token (if any) lets `p` through at all.
    fn token_lets(&self, p: &str) -> bool {
        (!self.read_only || reads(p)) && self.only.as_ref().is_none_or(|o| o.contains(p))
    }

    fn denied(&self, p: &str, path: &str) -> bool {
        self.deny.iter().any(|(on, ps)| ps.contains(p) && covers(on, path))
    }

    /// Whether privilege `p` is had on `path`.
    pub fn has(&self, p: &str, path: &str) -> bool {
        self.token_lets(p) && !self.denied(p, path) && self.allow.iter().any(|(on, ps)| ps.contains(p) && covers(on, path))
    }

    /// Whether `p` is had on `path` or on some path under it: what a list or a page needs to be shown at all (its
    /// rows are then each held to `has`).
    pub fn has_within(&self, p: &str, path: &str) -> bool {
        self.has(p, path) || (self.token_lets(p) && self.allow.iter().any(|(on, ps)| ps.contains(p) && covers(path, on) && !self.denied(p, on)))
    }
}

/// A role's privileges: a built-in one's, else one's own from `roles` (none for a role that is not there).
pub fn role_privs(c: &Connection, name: &str) -> rusqlite::Result<BTreeSet<String>> {
    if let Some(b) = builtin_role(name) {
        return Ok(b);
    }
    let privs: Option<String> = c.query_row("SELECT privs FROM roles WHERE name = ?1", [name], |r| r.get(0)).optional()?;
    Ok(privs.unwrap_or_default().split_whitespace().filter(|p| known(p)).map(str::to_string).collect())
}

/// A person's permissions as they are now: their own, their groups', the built-in groups' they are in (everybody is
/// in Users, an Administrator in Administrators too), and what the token they came with leaves of them.
pub fn load(c: &Connection, user: &User) -> rusqlite::Result<Perms> {
    let mut st = c.prepare(
        "SELECT path, role, deny FROM permissions
         WHERE user_id = ?1 OR team_id IN (SELECT team_id FROM team_members WHERE user_id = ?1)
            OR builtin_group = 'users' OR (builtin_group = 'admins' AND ?2)",
    )?;
    let rows: Vec<(String, String, bool)> = st.query_map(params![user.id, user.is_admin()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
    let mut p = Perms::default();
    for (path, role, deny) in rows {
        let privs = role_privs(c, &role)?;
        if deny { p.deny.push((path, privs)) } else { p.allow.push((path, privs)) }
    }
    if let Some(t) = &user.token {
        p.read_only = t.read_only;
        if let Some(r) = &t.role {
            p.only = Some(role_privs(c, r)?);
        }
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_person_s_permissions_are_their_own_their_groups_and_the_built_in_groups() {
        let db = crate::db::Db::open_in_memory().unwrap();
        let (admin, bob) = db
            .call(|c| {
                c.execute_batch(
                    "INSERT INTO users (id, name, password_hash, role, created_at) VALUES (1, 'daniel', 'x', 'admin', 0), (2, 'bob', 'x', 'user', 0), (3, 'eva', 'x', 'user', 0);
                     INSERT INTO teams (id, name, created_at) VALUES (7, 'freightdockGlobalReader', 0), (8, 'FreightdockDisallowNetworking', 0);
                     INSERT INTO team_members (team_id, user_id) VALUES (7, 2), (8, 1);
                     INSERT INTO roles (name, privs, created_at) VALUES ('Networking', 'Network.Pool Network.Expose Not.APrivilege', 0);
                     INSERT INTO permissions (path, role, team_id, created_at) VALUES ('/', 'Auditor', 7, 0);
                     INSERT INTO permissions (path, role, team_id, deny, created_at) VALUES ('/', 'Networking', 8, 1, 0);
                     INSERT INTO permissions (path, role, user_id, created_at) VALUES ('/stacks/105', 'StackOperator', 3, 0);",
                )?;
                let u = |id: i64, role: &str| User { id, name: String::new(), role: role.into(), token: None };
                Ok((load(c, &u(1, "admin"))?, load(c, &u(2, "user"))?))
            })
            .await
            .unwrap();
        assert!(admin.has("Access.Modify", "/") && admin.has("Stack.HostMount", "/stacks/105"), "Administrators: all on /");
        assert!(!admin.has("Network.Pool", "/network") && !admin.has("Network.Expose", "/stacks/105"), "but networking denied");
        assert!(bob.has("Logs.Audit", "/logs") && bob.has("Node.Docker.Audit", "/nodes/x"), "his group reads everything");
        assert!(bob.has("Stack.Audit", "/stacks/1") && !bob.has("Stack.Operate", "/stacks/105"), "and Users' look, nothing more");
        assert!(!bob.has("Access.Modify", "/"));
    }

    #[tokio::test]
    async fn a_token_is_its_owner_s_permissions_narrowed() {
        let db = crate::db::Db::open_in_memory().unwrap();
        let p = db
            .call(|c| {
                c.execute_batch("INSERT INTO users (id, name, password_hash, role, created_at) VALUES (1, 'a', 'x', 'admin', 0);")?;
                let t = crate::tokens::TokenUse { id: 1, name: "ci".into(), read_only: false, role: Some("StackOperator".into()) };
                Ok(load(c, &User { id: 1, name: "a".into(), role: "admin".into(), token: Some(t) })?)
            })
            .await
            .unwrap();
        assert!(p.has("Stack.Operate", "/stacks/105"));
        assert!(!p.has("Stack.Deploy", "/stacks/105"), "the token's role, not its owner's");
    }

    fn set(ps: &[&str]) -> BTreeSet<String> {
        ps.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn a_path_covers_itself_and_what_is_under_it_and_nothing_beside_it() {
        assert!(covers("/", "/stacks/105"));
        assert!(covers("/stacks", "/stacks/105"));
        assert!(covers("/stacks/105", "/stacks/105"));
        assert!(!covers("/stacks/10", "/stacks/105"), "a segment, not a prefix of letters");
        assert!(!covers("/stacks/105", "/stacks"));
        assert!(!covers("/storage", "/stacks"));
    }

    #[test]
    fn a_path_is_slash_and_plain_segments() {
        for p in ["/", "/stacks", "/stacks/105", "/storage/ceph-a", "/nodes/6f1c7c2e-0000-4000-8000-000000000001", "/integrations/registries"] {
            assert!(valid_path(p), "{p}");
        }
        for p in ["", "stacks", "/stacks/", "//", "/a//b", "/a/../b", "/a b", "/a?b"] {
            assert!(!valid_path(p), "{p}");
        }
    }

    #[test]
    fn a_permission_holds_under_its_path_and_a_deny_wins_wherever_it_is() {
        // Daniel: an Administrator, with networking denied on `/`.
        let daniel = Perms { allow: vec![("/".into(), builtin_role("Administrator").unwrap())], deny: vec![("/".into(), set(&["Network.Pool", "Network.Expose"]))], ..Default::default() };
        assert!(daniel.has("Stack.Deploy", "/stacks/105"));
        assert!(!daniel.has("Network.Expose", "/stacks/105"));
        assert!(!daniel.has("Network.Pool", "/network"));
        assert!(daniel.has("Network.Audit", "/network"), "only what was denied");

        // A deny on one stack: the others are still allowed.
        let p = Perms { allow: vec![("/stacks".into(), set(&["Stack.Operate"]))], deny: vec![("/stacks/105".into(), set(&["Stack.Operate"]))], ..Default::default() };
        assert!(p.has("Stack.Operate", "/stacks/106"));
        assert!(!p.has("Stack.Operate", "/stacks/105"));

        // A deny above wins over an allow below.
        let p = Perms { allow: vec![("/stacks/105".into(), set(&["Stack.Operate"]))], deny: vec![("/stacks".into(), set(&["Stack.Operate"]))], ..Default::default() };
        assert!(!p.has("Stack.Operate", "/stacks/105"));
    }

    #[test]
    fn a_list_is_shown_to_whoever_has_the_privilege_on_something_in_it() {
        // Eva operates one stack: she sees the stacks page, and only that stack's row is hers.
        let eva = Perms { allow: vec![("/stacks/105".into(), builtin_role("StackOperator").unwrap())], ..Default::default() };
        assert!(eva.has_within("Stack.Audit", "/stacks"));
        assert!(!eva.has("Stack.Audit", "/stacks"));
        assert!(eva.has("Stack.Audit", "/stacks/105"));
        assert!(!eva.has("Stack.Audit", "/stacks/106"));
        assert!(!eva.has_within("Node.Audit", "/nodes"));
        let denied = Perms { deny: vec![("/stacks/105".into(), set(&["Stack.Audit"]))], ..eva.clone() };
        assert!(!denied.has_within("Stack.Audit", "/stacks"), "nothing left in it");
    }

    #[test]
    fn a_token_does_at_most_what_its_owner_does_and_less_when_narrowed() {
        let admin = Perms { allow: vec![("/".into(), builtin_role("Administrator").unwrap())], ..Default::default() };
        let ro = Perms { read_only: true, ..admin.clone() };
        assert!(ro.has("Stack.Audit", "/stacks/105"));
        assert!(!ro.has("Stack.Operate", "/stacks/105"));
        let ops = Perms { only: Some(builtin_role("StackOperator").unwrap()), ..admin.clone() };
        assert!(ops.has("Stack.Operate", "/stacks/105"));
        assert!(!ops.has("Stack.Deploy", "/stacks/105"));
        // Narrowed to a role its owner does not have: nothing more than the owner.
        let viewer = Perms { allow: vec![("/".into(), builtin_role("Viewer").unwrap())], only: Some(builtin_role("Administrator").unwrap()), ..Default::default() };
        assert!(!viewer.has("Stack.Operate", "/stacks/105"));
        assert!(viewer.has("Stack.Audit", "/stacks/105"));
    }

    #[test]
    fn the_built_in_roles_name_only_privileges_there_are() {
        for r in BUILTIN_ROLES {
            let ps = builtin_role(r).unwrap();
            assert!(!ps.is_empty() && ps.iter().all(|p| known(p)), "{r}");
        }
        assert_eq!(builtin_role("Administrator").unwrap().len(), PRIVS.len());
        assert!(builtin_role("Auditor").unwrap().iter().all(|p| reads(p)));
        assert!(builtin_role("Nope").is_none());
    }
}
