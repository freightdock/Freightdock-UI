//! What is left of the grants of "Access" 24, now permissions ("Access" 25): a stack's grants, kept by name, become
//! `StackOperator` on `/stacks/{its number}` once the managers have given it one (`move_stack_grants`); a node's
//! moved over with the migration. And a stack or node that goes takes its permissions with it (`forget`).

use crate::db::{now, rusqlite::params};
use crate::state::App;

/// Moves the stack grants still kept by name to permissions on the stacks' numbers; answers how many are left (a
/// stack with no number yet, or the managers not answering). A grant on a stack there is not any more goes.
pub async fn move_stack_grants(app: &App) -> usize {
    let left: Vec<(i64, String)> = app
        .db
        .call(|c| Ok(c.prepare("SELECT id, target FROM cluster_grants WHERE kind = 'stack'")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?))
        .await
        .unwrap_or_default();
    if left.is_empty() {
        return 0;
    }
    let Ok(cluster) = crate::cluster::cluster(app) else { return left.len() };
    let Ok((_, stacks)) = cluster.call(reqwest::Method::GET, "/v1/stacks", None).await else { return left.len() };
    let id_of = |name: &str| stacks.as_array().into_iter().flatten().find(|s| s["name"] == name).map(|s| s["id"].as_u64().unwrap_or(0));
    let mut waiting = 0;
    for (gid, name) in left {
        let path = match id_of(&name) {
            Some(0) => {
                waiting += 1;
                continue;
            }
            Some(id) => Some(format!("/stacks/{id}")),
            None => None,
        };
        let r = app
            .db
            .call(move |c| {
                let tx = c.transaction()?;
                if let Some(path) = path {
                    tx.execute(
                        "INSERT OR IGNORE INTO permissions (path, role, user_id, team_id, created_at)
                         SELECT ?1, 'StackOperator', user_id, team_id, ?2 FROM cluster_grants WHERE id = ?3",
                        params![path, now(), gid],
                    )?;
                }
                tx.execute("DELETE FROM cluster_grants WHERE id = ?1", [gid])?;
                tx.commit()?;
                Ok(())
            })
            .await;
        if let Err(e) = r {
            tracing::warn!("moving the grant on stack {name} to a permission: {e:#}");
            waiting += 1;
        }
    }
    waiting
}

/// The permissions on `path` and under it go: the stack or node there is gone, and its number is never given again.
pub async fn forget(app: &App, path: String) {
    let p = path.clone();
    if let Err(e) = app.db.call(move |c| Ok(c.execute("DELETE FROM permissions WHERE path = ?1 OR path LIKE ?1 || '/%'", [p])?)).await {
        tracing::warn!("forgetting the permissions on {path}: {e:#}");
    }
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use serde_json::{Value, json};

    use crate::api::tests::{call, json_body, post, signed_in};
    use crate::state::App;

    const NODE: &str = "6f1c7c2e-0000-4000-8000-000000000001";

    /// A plain person, `deck` (id 20), signed in, with Users' look taken away: their cookie and CSRF token.
    async fn deckhand(app: &App) -> (String, String) {
        app.db.call(|c| Ok(c.execute_batch("INSERT INTO users (id, name, password_hash, role, created_at) VALUES (20, 'deck', 'x', 'user', 0); DELETE FROM permissions WHERE builtin_group = 'users';")?)).await.unwrap();
        let token = crate::auth::start(&app.db, 20, None, None).await.unwrap();
        let csrf = crate::auth::lookup(&app.db, &token).await.unwrap().unwrap().csrf;
        (format!("freightdock_session={token}"), csrf)
    }

    fn send(method: &str, path: &str, (cookie, csrf): &(String, String), body: Value) -> Request<Body> {
        post(path).method(method).header(header::ORIGIN, "https://freightdock.test").header(header::COOKIE, cookie).header("x-csrf-token", csrf).body(json_body(body)).unwrap()
    }

    fn read(path: &str, (cookie, _): &(String, String)) -> Request<Body> {
        Request::get(path).header(header::COOKIE, cookie).body(Body::empty()).unwrap()
    }

    #[tokio::test]
    async fn a_stack_operator_starts_stops_and_restarts_that_stack_and_no_other() {
        let (app, _asked, _d) = crate::cluster::tests::connected("t0k3n").await;
        let admin = signed_in(&app).await;
        let deck = deckhand(&app).await;
        assert_eq!(call(&app, send("POST", "/api/cluster/stacks/web/restart", &deck, json!({}))).await.0, StatusCode::FORBIDDEN);
        let (s, _, b) = call(&app, send("POST", "/api/permissions", &admin, json!({ "path": "/stacks/105", "role": "StackOperator", "user_id": 20 }))).await;
        assert_eq!(s, StatusCode::CREATED, "{b}");
        let (s, _, b) = call(&app, send("POST", "/api/cluster/stacks/web/restart", &deck, json!({}))).await;
        assert_eq!((s, b["restarting"].clone()), (StatusCode::OK, json!(1)), "web is stack 105: {b}");
        assert_eq!(call(&app, send("POST", "/api/cluster/stacks/other/restart", &deck, json!({}))).await.0, StatusCode::FORBIDDEN, "only that stack");
        assert_eq!(call(&app, send("DELETE", "/api/cluster/stacks/web", &deck, json!({}))).await.0, StatusCode::FORBIDDEN, "not removing it");
        assert_eq!(call(&app, send("POST", "/api/cluster/stacks", &deck, json!({ "name": "web", "compose": "services: {}" }))).await.0, StatusCode::FORBIDDEN, "nor deploying");
        let (_, _, b) = call(&app, read("/api/cluster/stacks", &deck)).await;
        assert_eq!(b.as_array().map(|l| l.iter().map(|s| s["name"].clone()).collect::<Vec<_>>()), Some(vec![json!("web")]), "the stacks they may see");
    }

    #[tokio::test]
    async fn a_stack_s_permissions_go_with_it_and_its_number_is_not_given_again() {
        let (app, _asked, _d) = crate::cluster::tests::connected("t0k3n").await;
        let admin = signed_in(&app).await;
        deckhand(&app).await;
        assert_eq!(call(&app, send("POST", "/api/permissions", &admin, json!({ "path": "/stacks/105", "role": "StackOperator", "user_id": 20 }))).await.0, StatusCode::CREATED);
        assert_eq!(call(&app, send("DELETE", "/api/cluster/stacks/web", &admin, json!({}))).await.0, StatusCode::NO_CONTENT);
        let left: i64 = app.db.call(|c| Ok(c.query_row("SELECT COUNT(*) FROM permissions WHERE path LIKE '/stacks/%'", [], |r| r.get(0))?)).await.unwrap();
        assert_eq!(left, 0);
    }

    #[tokio::test]
    async fn a_node_operator_sees_its_docker_and_starts_stops_and_restarts_its_containers_and_nothing_more() {
        let (app, asked, _d) = crate::cluster::tests::connected("t0k3n").await;
        let admin = signed_in(&app).await;
        let deck = deckhand(&app).await;
        let logs = format!("/api/cluster/nodes/{NODE}/docker?action=logs&target=web&tail=50");
        assert_eq!(call(&app, read(&logs, &deck)).await.0, StatusCode::FORBIDDEN);
        assert_eq!(call(&app, send("POST", "/api/permissions", &admin, json!({ "path": format!("/nodes/{NODE}"), "role": "NodeOperator", "user_id": 20 }))).await.0, StatusCode::CREATED);
        let (s, _, b) = call(&app, read(&logs, &deck)).await;
        assert_eq!((s, b["lines"].clone()), (StatusCode::OK, json!(["hi"])), "{b}");
        let docker = format!("/api/cluster/nodes/{NODE}/docker");
        assert_eq!(call(&app, send("POST", &docker, &deck, json!({ "action": "container.restart", "target": "web" }))).await.0, StatusCode::OK);
        let before = asked.lock().unwrap().len();
        for action in ["container.remove", "image.pull", "images.prune", "volume.remove"] {
            assert_eq!(call(&app, send("POST", &docker, &deck, json!({ "action": action, "target": "web" }))).await.0, StatusCode::FORBIDDEN, "{action}: Node.Docker.Modify");
        }
        assert_eq!(asked.lock().unwrap().len(), before, "the manager is not asked");
        assert_eq!(call(&app, read(&format!("/api/cluster/nodes/{NODE}/shell?container=web"), &deck)).await.0, StatusCode::FORBIDDEN, "a shell is Node.Shell");
    }

    #[tokio::test]
    async fn mounting_a_path_of_the_node_needs_stack_host_mount_besides_stack_deploy() {
        let (app, _asked, _d) = crate::cluster::tests::connected("t0k3n").await;
        let admin = signed_in(&app).await;
        let deck = deckhand(&app).await;
        let plain = json!({ "name": "new", "compose": "services: {web: {image: nginx}}" });
        let binds = json!({ "name": "new", "compose": "services: {web: {image: nginx, volumes: [\"/srv/x:/x\"]}}" });
        assert_eq!(call(&app, send("POST", "/api/cluster/stacks", &deck, plain.clone())).await.0, StatusCode::FORBIDDEN);
        assert_eq!(call(&app, send("POST", "/api/roles", &admin, json!({ "name": "Deployer", "privs": ["Stack.Deploy"] }))).await.0, StatusCode::CREATED);
        assert_eq!(call(&app, send("POST", "/api/permissions", &admin, json!({ "path": "/stacks", "role": "Deployer", "user_id": 20 }))).await.0, StatusCode::CREATED);
        assert_ne!(call(&app, send("POST", "/api/cluster/stacks", &deck, plain)).await.0, StatusCode::FORBIDDEN);
        let (s, _, b) = call(&app, send("POST", "/api/cluster/stacks", &deck, binds.clone())).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{b}");
        assert!(b["error"].as_str().unwrap().contains("Stack.HostMount"), "{b}");
        assert_eq!(call(&app, send("PUT", "/api/roles/Deployer", &admin, json!({ "privs": ["Stack.Deploy", "Stack.HostMount"] }))).await.0, StatusCode::OK);
        assert_ne!(call(&app, send("POST", "/api/cluster/stacks", &deck, binds)).await.0, StatusCode::FORBIDDEN);
        // A stack there is (web, 105) is held to its own path: Deploy on /stacks covers it, none below does not.
        assert_ne!(call(&app, send("POST", "/api/cluster/stacks", &deck, json!({ "name": "web", "compose": "services: {}" }))).await.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn a_stack_s_grant_by_name_becomes_a_permission_on_its_number() {
        let (app, _asked, _d) = crate::cluster::tests::connected("t0k3n").await;
        deckhand(&app).await;
        app.db
            .call(|c| Ok(c.execute_batch("INSERT INTO cluster_grants (kind, target, user_id, created_at) VALUES ('stack', 'web', 20, 1), ('stack', 'gone', 20, 1);")?))
            .await
            .unwrap();
        assert_eq!(super::move_stack_grants(&app).await, 0);
        let rows: Vec<(String, String, i64)> = app.db.call(|c| Ok(c.prepare("SELECT path, role, user_id FROM permissions WHERE user_id = 20")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?)).await.unwrap();
        assert_eq!(rows, [("/stacks/105".to_string(), "StackOperator".to_string(), 20)], "a stack there is not any more takes its grant with it");
        let grants: i64 = app.db.call(|c| Ok(c.query_row("SELECT COUNT(*) FROM cluster_grants", [], |r| r.get(0))?)).await.unwrap();
        assert_eq!(grants, 0);
    }
}
