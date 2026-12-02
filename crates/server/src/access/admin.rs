//! The routes of roles and permissions ("Access" 25, docs/permissions.md): the privileges there are, roles of one's
//! own, the permissions, and what a person ends up with. Every change is on record, and a change that would leave no
//! enabled person with `Access.Modify` on `/access` is refused, so nobody locks the way in.

use std::collections::BTreeSet;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::perm::{self, BUILTIN_ROLES, PRIVS, Perms};
use crate::api::{Admin, Authed};
use crate::audit::{self, Entry};
use crate::db::now;
use crate::db::rusqlite::{self, Connection, OptionalExtension, params};
use crate::error::{ApiError, ApiResult};
use crate::state::App;

pub fn router() -> Router<App> {
    Router::new()
        .route("/api/privileges", get(privileges))
        .route("/api/me/permissions", get(mine))
        .route("/api/roles", get(roles).post(create_role))
        .route("/api/roles/{name}", put(update_role).delete(remove_role))
        .route("/api/permissions", get(list).post(add))
        .route("/api/permissions/{id}", delete(remove))
        .route("/api/users/{id}/permissions", get(of_user))
}

/// What a change that ends in this is refused with.
pub const LOCKED_OUT: &str = "That would leave nobody who may manage access (Access.Modify on /access). Give it to somebody else first.";

/// Whether an enabled person still has `Access.Modify` on `/access`, where the routes need it.
pub fn someone_manages_access(c: &Connection) -> rusqlite::Result<bool> {
    let mut st = c.prepare("SELECT id, name, role FROM users WHERE disabled = 0")?;
    let users: Vec<crate::auth::User> = st.query_map([], |r| Ok(crate::auth::User { id: r.get(0)?, name: r.get(1)?, role: r.get(2)?, token: None }))?.collect::<Result<_, _>>()?;
    for u in users {
        if perm::load(c, &u)?.has("Access.Modify", "/access") {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Runs a change in a transaction and keeps it only if somebody may still manage access; `Ok(false)` when not.
pub fn guarded<T>(c: &mut Connection, change: impl FnOnce(&rusqlite::Transaction) -> rusqlite::Result<T>) -> rusqlite::Result<Result<T, ()>> {
    let tx = c.transaction()?;
    let out = change(&tx)?;
    if !someone_manages_access(&tx)? {
        return Ok(Err(()));
    }
    tx.commit()?;
    Ok(Ok(out))
}

pub fn perms_json(p: &Perms) -> Value {
    let list = |l: &[(String, BTreeSet<String>)]| l.iter().map(|(path, ps)| json!({ "path": path, "privs": ps })).collect::<Vec<_>>();
    json!({ "allow": list(&p.allow), "deny": list(&p.deny), "read_only": p.read_only, "only": p.only })
}

/// `GET /api/privileges`: every privilege (and which give root) and every role, for the pages to offer.
async fn privileges(State(app): State<App>, _a: Authed) -> ApiResult<Json<Value>> {
    let roles = all_roles(&app).await?;
    Ok(Json(json!({ "privileges": PRIVS.iter().map(|(n, root)| json!({ "name": n, "root": root })).collect::<Vec<_>>(), "roles": roles })))
}

/// `GET /api/me/permissions`: what the one asking may do, for the pages to show only that.
async fn mine(a: Authed) -> Json<Value> {
    Json(perms_json(&a.perms))
}

/// `GET /api/users/{id}/permissions`: what that person ends up with, without a token.
async fn of_user(State(app): State<App>, _a: Admin, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let p = app
        .db
        .call(move |c| {
            let u = c.query_row("SELECT id, name, role FROM users WHERE id = ?1", [id], |r| Ok(crate::auth::User { id: r.get(0)?, name: r.get(1)?, role: r.get(2)?, token: None })).optional()?;
            Ok(match u {
                Some(u) => Some(perm::load(c, &u)?),
                None => None,
            })
        })
        .await?
        .ok_or_else(|| ApiError::not_found("user"))?;
    Ok(Json(perms_json(&p)))
}

async fn all_roles(app: &App) -> ApiResult<Vec<Value>> {
    let own: Vec<(String, String)> = app.db.call(|c| Ok(c.prepare("SELECT name, privs FROM roles ORDER BY name COLLATE NOCASE")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?)).await?;
    let mut out: Vec<Value> = BUILTIN_ROLES.iter().map(|n| json!({ "name": n, "builtin": true, "privs": perm::builtin_role(n).unwrap_or_default() })).collect();
    out.extend(own.into_iter().map(|(n, p)| json!({ "name": n, "builtin": false, "privs": p.split_whitespace().collect::<Vec<_>>() })));
    Ok(out)
}

/// `GET /api/roles`.
async fn roles(State(app): State<App>, _a: Admin) -> ApiResult<Json<Value>> {
    Ok(Json(json!({ "roles": all_roles(&app).await? })))
}

#[derive(Deserialize)]
struct RoleBody {
    #[serde(default)]
    name: String,
    #[serde(default)]
    privs: Vec<String>,
}

fn role_name_ok(n: &str) -> bool {
    !n.is_empty() && n.len() <= 40 && n.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn builtin(n: &str) -> bool {
    BUILTIN_ROLES.iter().any(|b| b.eq_ignore_ascii_case(n))
}

/// The privileges asked for, each one there is, sorted; refused when empty or naming one there is not.
fn privs_of(asked: &[String]) -> ApiResult<BTreeSet<String>> {
    if let Some(p) = asked.iter().find(|p| !perm::known(p)) {
        return Err(ApiError::bad(format!("There is no privilege {p}.")).field("privs"));
    }
    let set: BTreeSet<String> = asked.iter().cloned().collect();
    if set.is_empty() {
        return Err(ApiError::bad("A role has at least one privilege.").field("privs"));
    }
    Ok(set)
}

/// `POST /api/roles`: a role of one's own.
async fn create_role(State(app): State<App>, a: Admin, Json(b): Json<RoleBody>) -> ApiResult<(StatusCode, Json<Value>)> {
    let name = b.name.trim().to_string();
    if !role_name_ok(&name) {
        return Err(ApiError::bad("A role's name is 1 to 40 letters, digits, . _ and -.").field("name"));
    }
    if builtin(&name) {
        return Err(ApiError::bad("That is a built-in role's name.").field("name"));
    }
    let privs = privs_of(&b.privs)?;
    let (n, text) = (name.clone(), privs.iter().cloned().collect::<Vec<_>>().join(" "));
    let made = app.db.call(move |c| Ok(c.execute("INSERT OR IGNORE INTO roles (name, privs, created_at) VALUES (?1, ?2, ?3)", params![n, text, now()])? == 1)).await?;
    if !made {
        return Err(ApiError::conflict("There is a role of that name.").field("name"));
    }
    let detail = privs.iter().cloned().collect::<Vec<_>>().join(", ");
    audit::record(&app.db, Some(&a.0.session.user), a.0.ip.clone(), Entry { action: "access.role.create", target: Some(name.clone()), detail: Some(detail) }).await;
    Ok((StatusCode::CREATED, Json(json!({ "name": name, "builtin": false, "privs": privs }))))
}

/// `PUT /api/roles/{name}`: its privileges, as given; every permission with it changes with it.
async fn update_role(State(app): State<App>, a: Admin, Path(name): Path<String>, Json(b): Json<RoleBody>) -> ApiResult<Json<Value>> {
    if builtin(&name) {
        return Err(ApiError::bad("A built-in role stays as it is: make a role of your own."));
    }
    let privs = privs_of(&b.privs)?;
    let (n, text) = (name.clone(), privs.iter().cloned().collect::<Vec<_>>().join(" "));
    let r = app.db.call(move |c| Ok(guarded(c, |tx| tx.execute("UPDATE roles SET privs = ?1 WHERE name = ?2", params![text, n]))?)).await?;
    match r {
        Err(()) => return Err(ApiError::conflict(LOCKED_OUT)),
        Ok(0) => return Err(ApiError::not_found("role")),
        Ok(_) => {}
    }
    let detail = privs.iter().cloned().collect::<Vec<_>>().join(", ");
    audit::record(&app.db, Some(&a.0.session.user), a.0.ip.clone(), Entry { action: "access.role.update", target: Some(name.clone()), detail: Some(detail) }).await;
    Ok(Json(json!({ "name": name, "builtin": false, "privs": privs })))
}

/// `DELETE /api/roles/{name}`: refused while a permission or a token has it.
async fn remove_role(State(app): State<App>, a: Admin, Path(name): Path<String>) -> ApiResult<StatusCode> {
    if builtin(&name) {
        return Err(ApiError::bad("A built-in role stays."));
    }
    let n = name.clone();
    let r: Option<bool> = app
        .db
        .call(move |c| {
            let used: bool = c.query_row(
                "SELECT EXISTS (SELECT 1 FROM permissions WHERE role = ?1) OR EXISTS (SELECT 1 FROM api_tokens WHERE role = ?1 COLLATE NOCASE)",
                [&n],
                |r| r.get(0),
            )?;
            if used {
                return Ok(Some(false));
            }
            Ok((c.execute("DELETE FROM roles WHERE name = ?1", [&n])? == 1).then_some(true))
        })
        .await?;
    match r {
        None => Err(ApiError::not_found("role")),
        Some(false) => Err(ApiError::conflict("A permission or an API token has that role: take it from them first.")),
        Some(true) => {
            audit::record(&app.db, Some(&a.0.session.user), a.0.ip.clone(), audit::entry("access.role.remove", name)).await;
            Ok(StatusCode::NO_CONTENT)
        }
    }
}

/// The permission that makes the Administrators what they are: `Administrator` on `/`, allowed. It is never removed,
/// whoever else manages access ("Access" 25).
const FIXED: &str = "builtin_group = 'admins' AND path = '/' AND role = 'Administrator' AND deny = 0";

/// `GET /api/permissions`: every permission, with whom it is to, and whether it is the one that stays (`fixed`).
async fn list(State(app): State<App>, _a: Admin) -> ApiResult<Json<Value>> {
    let rows = app
        .db
        .call(|c| {
            let rows: Vec<Value> = c
                .prepare(
                    &format!(
                        "SELECT p.id, p.path, p.role, p.user_id, u.name, p.team_id, t.name, p.builtin_group, p.deny, p.created_at,
                                p.id IN (SELECT id FROM permissions WHERE {FIXED}) FROM permissions p
                         LEFT JOIN users u ON u.id = p.user_id LEFT JOIN teams t ON t.id = p.team_id ORDER BY p.path, p.id"
                    ),
                )?
                .query_map([], |r| {
                    Ok(json!({ "id": r.get::<_, i64>(0)?, "path": r.get::<_, String>(1)?, "role": r.get::<_, String>(2)?,
                        "user": r.get::<_, Option<i64>>(3)?.map(|id| json!({ "id": id, "name": r.get::<_, Option<String>>(4).ok().flatten() })),
                        "team": r.get::<_, Option<i64>>(5)?.map(|id| json!({ "id": id, "name": r.get::<_, Option<String>>(6).ok().flatten() })),
                        "builtin_group": r.get::<_, Option<String>>(7)?, "deny": r.get::<_, bool>(8)?, "created_at": r.get::<_, i64>(9)?, "fixed": r.get::<_, bool>(10)? }))
                })?
                .collect::<Result<_, _>>()?;
            Ok(rows)
        })
        .await?;
    Ok(Json(json!({ "permissions": rows })))
}

#[derive(Deserialize)]
struct PermBody {
    #[serde(default)]
    path: String,
    #[serde(default)]
    role: String,
    user_id: Option<i64>,
    team_id: Option<i64>,
    builtin_group: Option<String>,
    #[serde(default)]
    deny: bool,
}

enum Added {
    Made(i64),
    NoRole,
    NoOne,
    Twice,
    LockedOut,
}

/// `POST /api/permissions`: a role (or a deny of it) on a path, to one person, group or built-in group.
async fn add(State(app): State<App>, a: Admin, Json(b): Json<PermBody>) -> ApiResult<(StatusCode, Json<Value>)> {
    let path = b.path.trim().to_string();
    if !perm::valid_path(&path) {
        return Err(ApiError::bad("A path is / or /segments, such as /stacks/105 or /storage.").field("path"));
    }
    let to = [b.user_id.is_some(), b.team_id.is_some(), b.builtin_group.is_some()].iter().filter(|x| **x).count();
    if to != 1 {
        return Err(ApiError::bad("A permission is to one person, one group or one built-in group."));
    }
    if b.builtin_group.as_deref().is_some_and(|g| g != "admins" && g != "users") {
        return Err(ApiError::bad("The built-in groups are admins and users.").field("builtin_group"));
    }
    let role = b.role.trim().to_string();
    let (p, r, uid, tid, bg, deny) = (path.clone(), role.clone(), b.user_id, b.team_id, b.builtin_group.clone(), b.deny);
    let out = app
        .db
        .call(move |c| {
            let role = match perm::builtin_role(&r).map(|_| r.clone()) {
                Some(n) => Some(n),
                None => c.query_row("SELECT name FROM roles WHERE name = ?1", [&r], |x| x.get::<_, String>(0)).optional()?,
            };
            let Some(role) = role else { return Ok(Added::NoRole) };
            let someone: bool = match (uid, tid) {
                (Some(u), _) => c.query_row("SELECT EXISTS (SELECT 1 FROM users WHERE id = ?1)", [u], |x| x.get(0))?,
                (_, Some(t)) => c.query_row("SELECT EXISTS (SELECT 1 FROM teams WHERE id = ?1)", [t], |x| x.get(0))?,
                _ => true,
            };
            if !someone {
                return Ok(Added::NoOne);
            }
            let r = guarded(c, |tx| {
                tx.execute(
                    "INSERT OR IGNORE INTO permissions (path, role, user_id, team_id, builtin_group, deny, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![p, role, uid, tid, bg, deny, now()],
                )
                .map(|n| (n, tx.last_insert_rowid()))
            })?;
            Ok(match r {
                Err(()) => Added::LockedOut,
                Ok((0, _)) => Added::Twice,
                Ok((_, id)) => Added::Made(id),
            })
        })
        .await?;
    let id = match out {
        Added::Made(id) => id,
        Added::NoRole => return Err(ApiError::bad("There is no role of that name.").field("role")),
        Added::NoOne => return Err(ApiError::not_found("user or group")),
        Added::Twice => return Err(ApiError::conflict("That permission is there already.")),
        Added::LockedOut => return Err(ApiError::conflict(LOCKED_OUT)),
    };
    let whom = match (b.user_id, b.team_id, &b.builtin_group) {
        (Some(u), _, _) => format!("user {u}"),
        (_, Some(t), _) => format!("group {t}"),
        (_, _, Some(g)) => format!("built-in group {g}"),
        _ => String::new(),
    };
    let detail = format!("{} {role} to {whom}", if b.deny { "deny" } else { "allow" });
    audit::record(&app.db, Some(&a.0.session.user), a.0.ip.clone(), Entry { action: "access.permission.add", target: Some(path.clone()), detail: Some(detail) }).await;
    Ok((StatusCode::CREATED, Json(json!({ "id": id, "path": path, "role": role, "deny": b.deny }))))
}

/// `DELETE /api/permissions/{id}`. The Administrators' own stays (`FIXED`), and none goes that would lock everybody
/// out.
async fn remove(State(app): State<App>, a: Admin, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    let (path, role) = app
        .db
        .call(move |c| {
            let was: Option<(String, String, bool)> = c
                .query_row(&format!("SELECT path, role, id IN (SELECT id FROM permissions WHERE {FIXED}) FROM permissions WHERE id = ?1"), [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .optional()?;
            Ok(match was {
                None => Err(ApiError::not_found("permission")),
                Some((_, _, true)) => Err(ApiError::conflict("The Administrators' permission on / stays: it is what makes them Administrators.")),
                Some((path, role, false)) => match guarded(c, |tx| tx.execute("DELETE FROM permissions WHERE id = ?1", [id]))? {
                    Err(()) => Err(ApiError::conflict(LOCKED_OUT)),
                    Ok(_) => Ok((path, role)),
                },
            })
        })
        .await??;
    audit::record(&app.db, Some(&a.0.session.user), a.0.ip.clone(), Entry { action: "access.permission.remove", target: Some(path), detail: Some(role) }).await;
    Ok(StatusCode::NO_CONTENT)
}
