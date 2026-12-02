//! In-process tests of the guard: an Administrator and people who are not, each signed in, against the routes.

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use serde_json::Value;

use crate::api::tests::{call, json_body, signed_in};
use crate::state::App;

/// An app with an Administrator (`admin`) and people who are not (`deckhand`, `operator`, `helpdesk`, `nobody`, ids 11 to 14), each signed in.
pub struct World {
    pub app: App,
    pub people: Vec<(&'static str, String, String)>,
}

pub const PEOPLE: [&str; 5] = ["admin", "deckhand", "operator", "helpdesk", "nobody"];

impl World {
    pub async fn new() -> World {
        let db = crate::db::Db::open_in_memory().unwrap();
        let app = crate::state::AppState::new(db, false, crate::secret::Sealer::for_test());
        let (cookie, csrf) = signed_in(&app).await;
        let mut people = vec![("admin", cookie, csrf)];
        for (i, name) in PEOPLE.iter().enumerate().skip(1) {
            let (id, name) = (10 + i as i64, name.to_string());
            app.db.call(move |c| Ok(c.execute("INSERT INTO users (id, name, password_hash, role, created_at) VALUES (?1, ?2, 'x', 'user', 0)", crate::db::rusqlite::params![id, name])?)).await.unwrap();
            let token = crate::auth::start(&app.db, id, None, None).await.unwrap();
            let csrf = crate::auth::lookup(&app.db, &token).await.unwrap().unwrap().csrf;
            people.push((PEOPLE[i], format!("freightdock_session={token}"), csrf));
        }
        World { app, people }
    }

    pub async fn as_(&self, who: &str, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let (_, cookie, csrf) = self.people.iter().find(|p| p.0 == who).unwrap();
        let r = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, "freightdock.test")
            .header(header::ORIGIN, "https://freightdock.test")
            .header(header::COOKIE, cookie)
            .header("x-csrf-token", csrf)
            .header(header::CONTENT_TYPE, "application/json");
        let (s, _, b) = call(&self.app, r.body(body.map_or(Body::empty(), json_body)).unwrap()).await;
        (s, b)
    }
}

#[tokio::test]
async fn an_administrator_s_routes_refuse_the_rest_and_a_session_s_take_anybody_signed_in() {
    let w = World::new().await;
    for (method, path) in [("GET", "/api/users"), ("GET", "/api/audit"), ("GET", "/api/settings/sso"), ("POST", "/api/cluster/join-tokens")] {
        assert_eq!(w.as_("nobody", method, path, None).await.0, StatusCode::FORBIDDEN, "{method} {path}");
        assert_ne!(w.as_("admin", method, path, None).await.0, StatusCode::FORBIDDEN, "{method} {path}");
    }
    for who in PEOPLE {
        assert_eq!(w.as_(who, "GET", "/api/me", None).await.0, StatusCode::OK, "{who}");
    }
    let anon = Request::get("/api/me").header(header::HOST, "freightdock.test").body(Body::empty()).unwrap();
    assert_eq!(call(&w.app, anon).await.0, StatusCode::UNAUTHORIZED);
}

// Permissions ("Access" 25, docs/permissions.md).

use serde_json::json;

/// Makes a group with these members; answers its id.
async fn group(w: &World, name: &str, members: &[i64]) -> i64 {
    let (s, b) = w.as_("admin", "POST", "/api/teams", Some(json!({ "name": name, "members": members }))).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    b["id"].as_i64().unwrap()
}

/// Whether the guard lets `who` through (the routes behind it may still answer otherwise: no cluster here).
async fn through(w: &World, who: &str, method: &str, path: &str) -> bool {
    w.as_(who, method, path, Some(json!({}))).await.0 != StatusCode::FORBIDDEN
}

#[tokio::test]
async fn a_group_given_a_role_on_a_path_gives_its_members_that_and_no_more() {
    let w = World::new().await;
    // Bob (deckhand) reads everything through his group.
    let readers = group(&w, "freightdockGlobalReader", &[11]).await;
    assert!(!through(&w, "deckhand", "GET", "/api/audit").await, "not before");
    let (s, b) = w.as_("admin", "POST", "/api/permissions", Some(json!({ "path": "/", "role": "Auditor", "team_id": readers }))).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    assert!(through(&w, "deckhand", "GET", "/api/audit").await);
    assert!(through(&w, "deckhand", "GET", "/api/cluster/registries").await);
    assert!(!through(&w, "deckhand", "POST", "/api/cluster/join-tokens").await, "reads only");
    assert!(!through(&w, "nobody", "GET", "/api/audit").await, "not anybody else");

    // Mike (operator) runs the storage and Ceph, with a role of the administrator's making.
    let (s, b) = w.as_("admin", "POST", "/api/roles", Some(json!({ "name": "CephAdmin", "privs": ["Storage.Audit", "Storage.Modify", "Storage.Ceph"] }))).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let ceph = group(&w, "FreightdockCephAdmin", &[12]).await;
    assert_eq!(w.as_("admin", "POST", "/api/permissions", Some(json!({ "path": "/storage", "role": "CephAdmin", "team_id": ceph }))).await.0, StatusCode::CREATED);
    assert!(through(&w, "operator", "POST", "/api/cluster/ceph/setup").await);
    assert!(through(&w, "operator", "DELETE", "/api/cluster/storage/nas").await);
    assert!(!through(&w, "operator", "POST", "/api/cluster/floating").await);
    assert!(!through(&w, "operator", "GET", "/api/users").await);
    let (s, b) = w.as_("admin", "GET", "/api/users/12/permissions", None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(b["allow"].as_array().unwrap().iter().any(|p| p["path"] == "/storage" && p["privs"].as_array().unwrap().contains(&json!("Storage.Ceph"))), "{b}");
    let actions: Vec<String> = w.app.db.call(|c| Ok(c.prepare("SELECT action FROM audit ORDER BY id")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?)).await.unwrap();
    assert!(actions.contains(&"access.role.create".to_string()) && actions.contains(&"access.permission.add".to_string()), "{actions:?}");
}

#[tokio::test]
async fn a_deny_takes_a_privilege_from_even_an_administrator() {
    let w = World::new().await;
    // Daniel (helpdesk) is an administrator who may not touch the network.
    w.app.db.call(|c| Ok(c.execute("UPDATE users SET role = 'admin' WHERE id = 13", [])?)).await.unwrap();
    assert_eq!(w.as_("admin", "POST", "/api/roles", Some(json!({ "name": "Networking", "privs": ["Network.Pool", "Network.Expose"] }))).await.0, StatusCode::CREATED);
    let no_net = group(&w, "FreightdockDisallowNetworking", &[13]).await;
    let (s, b) = w.as_("admin", "POST", "/api/permissions", Some(json!({ "path": "/", "role": "Networking", "team_id": no_net, "deny": true }))).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    assert!(!through(&w, "helpdesk", "POST", "/api/cluster/floating").await);
    assert!(!through(&w, "helpdesk", "PUT", "/api/cluster/stacks/web/exposures").await);
    assert!(through(&w, "helpdesk", "GET", "/api/cluster/floating").await, "a look is not denied");
    assert!(through(&w, "helpdesk", "GET", "/api/users").await, "the rest of an administrator's");
    assert!(through(&w, "admin", "POST", "/api/cluster/floating").await, "the other administrator keeps it");
}

#[tokio::test]
async fn nobody_is_left_without_a_way_to_manage_access() {
    let w = World::new().await;
    let (_, b) = w.as_("admin", "GET", "/api/permissions", None).await;
    let admins = b["permissions"].as_array().unwrap().iter().find(|p| p["builtin_group"] == "admins").unwrap()["id"].as_i64().unwrap();
    let (s, b) = w.as_("admin", "DELETE", &format!("/api/permissions/{admins}"), None).await;
    assert_eq!(s, StatusCode::CONFLICT, "{b}");
    let (s, _) = w.as_("admin", "POST", "/api/permissions", Some(json!({ "path": "/access", "role": "Administrator", "builtin_group": "admins", "deny": true }))).await;
    assert_eq!(s, StatusCode::CONFLICT, "a deny that leaves nobody with Access.Modify on /access");
    assert!(through(&w, "admin", "GET", "/api/users").await, "nothing changed");
    // With somebody else who has it, the same deny on one person is fine.
    assert_eq!(w.as_("admin", "POST", "/api/permissions", Some(json!({ "path": "/", "role": "Administrator", "user_id": 14 }))).await.0, StatusCode::CREATED);
    assert_eq!(w.as_("admin", "POST", "/api/permissions", Some(json!({ "path": "/access", "role": "Administrator", "builtin_group": "admins", "deny": true }))).await.0, StatusCode::CREATED);
    assert!(!through(&w, "admin", "GET", "/api/users").await);
    assert!(through(&w, "nobody", "GET", "/api/users").await);
}

#[tokio::test]
async fn roles_are_checked_and_the_built_in_ones_stay_as_they_are() {
    let w = World::new().await;
    for (body, why) in [
        (json!({ "name": "Ops", "privs": ["Stack.Operate", "Stack.Fly"] }), "a privilege there is not"),
        (json!({ "name": "Viewer", "privs": ["Stack.Audit"] }), "a built-in role's name"),
        (json!({ "name": "a b", "privs": ["Stack.Audit"] }), "a name of letters, digits, . _ -"),
        (json!({ "name": "Ops", "privs": [] }), "no privileges"),
    ] {
        assert_eq!(w.as_("admin", "POST", "/api/roles", Some(body)).await.0, StatusCode::BAD_REQUEST, "{why}");
    }
    assert_eq!(w.as_("admin", "PUT", "/api/roles/Administrator", Some(json!({ "privs": ["Stack.Audit"] }))).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(w.as_("admin", "POST", "/api/roles", Some(json!({ "name": "Ops", "privs": ["Stack.Operate"] }))).await.0, StatusCode::CREATED);
    let (s, b) = w.as_("admin", "PUT", "/api/roles/Ops", Some(json!({ "privs": ["Stack.Operate", "Stack.Audit"] }))).await;
    assert_eq!((s, b["privs"].clone()), (StatusCode::OK, json!(["Stack.Audit", "Stack.Operate"])));
    assert_eq!(w.as_("admin", "POST", "/api/permissions", Some(json!({ "path": "/stacks/105", "role": "Ops", "user_id": 14 }))).await.0, StatusCode::CREATED);
    assert_eq!(w.as_("admin", "DELETE", "/api/roles/Ops", None).await.0, StatusCode::CONFLICT, "in use");
    for (body, why) in [
        (json!({ "path": "stacks", "role": "Ops", "user_id": 14 }), "a path"),
        (json!({ "path": "/", "role": "Nope", "user_id": 14 }), "a role there is"),
        (json!({ "path": "/", "role": "Ops" }), "to somebody"),
        (json!({ "path": "/", "role": "Ops", "user_id": 14, "team_id": 1 }), "to one only"),
        (json!({ "path": "/", "role": "Ops", "user_id": 999 }), "somebody there is"),
    ] {
        let s = w.as_("admin", "POST", "/api/permissions", Some(body)).await.0;
        assert!(s == StatusCode::BAD_REQUEST || s == StatusCode::NOT_FOUND, "{why}: {s}");
    }
    let (s, b) = w.as_("nobody", "GET", "/api/privileges", None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(b["privileges"].as_array().unwrap().iter().any(|p| p["name"] == "Node.Shell" && p["root"] == true), "{b}");
    assert!(b["roles"].as_array().unwrap().iter().any(|r| r["name"] == "Viewer" && r["builtin"] == true));
}

#[tokio::test]
async fn a_token_does_what_its_owner_does_or_less_never_more() {
    let w = World::new().await;
    let (s, b) = w.as_("admin", "POST", "/api/tokens", Some(json!({ "name": "ops", "role": "StackOperator" }))).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let token = b["token"].as_str().unwrap().to_string();
    let with = |method: &str, path: &str| Request::builder().method(method).uri(path).header(header::HOST, "freightdock.test").header(header::AUTHORIZATION, format!("Bearer {token}")).header(header::CONTENT_TYPE, "application/json").body(Body::from("{}")).unwrap();
    assert_eq!(call(&w.app, with("GET", "/api/users")).await.0, StatusCode::FORBIDDEN, "its owner may, the token not");
    assert_ne!(call(&w.app, with("GET", "/api/cluster/stacks")).await.0, StatusCode::FORBIDDEN);
    assert_eq!(w.as_("admin", "POST", "/api/tokens", Some(json!({ "name": "x", "role": "Nope" }))).await.0, StatusCode::BAD_REQUEST);
    // A plain person's token narrowed to Administrator is still only that person.
    let (_, b) = w.as_("nobody", "POST", "/api/tokens", Some(json!({ "name": "big", "role": "Administrator" }))).await;
    let t2 = b["token"].as_str().unwrap().to_string();
    let r = Request::get("/api/users").header(header::HOST, "freightdock.test").header(header::AUTHORIZATION, format!("Bearer {t2}")).body(Body::empty()).unwrap();
    assert_eq!(call(&w.app, r).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_person_sees_their_own_permissions() {
    let w = World::new().await;
    let (s, b) = w.as_("nobody", "GET", "/api/me/permissions", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b["allow"][0]["path"], "/");
    assert!(b["allow"][0]["privs"].as_array().unwrap().contains(&json!("Stack.Audit")), "Users' look: {b}");
    assert_eq!(w.as_("nobody", "GET", "/api/users/1/permissions", None).await.0, StatusCode::FORBIDDEN, "another's is Access.Audit");
}

#[tokio::test]
async fn a_person_or_group_change_that_leaves_nobody_to_manage_access_is_refused() {
    let w = World::new().await;
    // Only "nobody" (14), through a group, may manage access; the Administrators may not.
    let keepers = group(&w, "keepers", &[14]).await;
    assert_eq!(w.as_("admin", "POST", "/api/permissions", Some(json!({ "path": "/", "role": "Administrator", "team_id": keepers }))).await.0, StatusCode::CREATED);
    assert_eq!(w.as_("admin", "POST", "/api/permissions", Some(json!({ "path": "/access", "role": "Administrator", "builtin_group": "admins", "deny": true }))).await.0, StatusCode::CREATED);
    assert_eq!(w.as_("nobody", "PUT", "/api/users/14", Some(json!({ "disabled": true }))).await.0, StatusCode::CONFLICT, "disabling themselves");
    assert_eq!(w.as_("nobody", "PUT", "/api/users/13", Some(json!({ "role": "admin" }))).await.0, StatusCode::OK, "a change that keeps somebody is fine");
    assert_eq!(w.as_("nobody", "PUT", &format!("/api/teams/{keepers}"), Some(json!({ "members": [] }))).await.0, StatusCode::CONFLICT, "emptying the group");
    assert_eq!(w.as_("nobody", "DELETE", &format!("/api/teams/{keepers}"), None).await.0, StatusCode::CONFLICT, "removing the group");
    assert!(through(&w, "nobody", "GET", "/api/users").await, "nothing changed");
}

#[tokio::test]
async fn the_administrators_permission_on_the_root_stays_even_when_somebody_else_manages_access() {
    let w = World::new().await;
    // Somebody else may manage access, so taking the Administrators' away would lock nobody out: it stays all the same.
    assert_eq!(w.as_("admin", "POST", "/api/permissions", Some(json!({ "path": "/", "role": "Administrator", "user_id": 11 }))).await.0, StatusCode::CREATED);
    let (_, list) = w.as_("admin", "GET", "/api/permissions", None).await;
    let rows = list["permissions"].as_array().unwrap();
    let admins = rows.iter().find(|p| p["builtin_group"] == "admins").unwrap();
    assert_eq!(admins["fixed"], true, "the list says so, for the page to offer no Remove");
    assert!(rows.iter().filter(|p| p["builtin_group"] != "admins").all(|p| p["fixed"] == false), "{list}");
    let (s, b) = w.as_("admin", "DELETE", &format!("/api/permissions/{}", admins["id"]), None).await;
    assert_eq!(s, StatusCode::CONFLICT, "{b}");
    let users = rows.iter().find(|p| p["builtin_group"] == "users").unwrap();
    assert_eq!(w.as_("admin", "DELETE", &format!("/api/permissions/{}", users["id"]), None).await.0, StatusCode::NO_CONTENT, "the Users' can go");
}
