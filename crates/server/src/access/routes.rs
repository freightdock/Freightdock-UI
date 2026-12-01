//! The guard every API route passes through (`api::router` puts it on as a route layer), and the rule each route is
//! held to: [`RULES`], one line a route, by method and the path as the router writes it. A route with no line is
//! refused, so a route added without one cannot be reached until it has one, and a test reads every `.route(` in the
//! source and fails for any without a line ("Access" 5).
//!
//! The guard signs the person in (`Authed`), holds them to the rule, and leaves the `Authed` on the request for the
//! handler, so it is looked up once.

use axum::extract::{FromRequestParts, MatchedPath, Request, State};
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::api::Authed;
use crate::error::{ApiError, ApiResult};
use crate::state::App;

/// What a route needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Nobody signed in: status, setup, sign-in, SSO, health, the TLS CA.
    Public,
    /// Anybody signed in: their own account, tokens and two-factor.
    Session,
    /// A privilege on a path ("Access" 25, docs/permissions.md).
    Priv(&'static str, On),
}

/// Where a route's privilege is needed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    /// On this path.
    At(&'static str),
    /// On this path or anything under it: a list, each of whose rows the handler holds to the privilege again.
    Within(&'static str),
    /// On the stack named in `{name}`: `/stacks/{its number}`.
    Stack,
    /// On the stack of the workload in `{id}` (`<stack>.<service>.<slot>`).
    Workload,
    /// On the node in `{id}`: `/nodes/{id}`.
    Node,
    /// On the storage named in `{name}`: `/storage/{name}`.
    Storage,
}

use On::{At, Within};
use Rule::{Priv, Public, Session};

const fn at(p: &'static str, path: &'static str) -> Rule {
    Priv(p, At(path))
}

const fn within(p: &'static str, path: &'static str) -> Rule {
    Priv(p, Within(path))
}

const fn stack(p: &'static str) -> Rule {
    Priv(p, On::Stack)
}

const fn node(p: &'static str) -> Rule {
    Priv(p, On::Node)
}

/// Every route there is, and its rule.
pub const RULES: &[(&str, &str, Rule)] = &[
    // Freightdock's own
    ("GET", "/api/health", Public),
    ("GET", "/api/status", Public),
    ("POST", "/api/setup", Public),
    ("POST", "/api/login", Public),
    ("POST", "/api/logout", Session),
    ("GET", "/api/me", Session),
    ("POST", "/api/me/confirm", Session),
    ("GET", "/api/users/{id}/avatar", Session),
    ("PUT", "/api/me/password", Session),
    ("POST", "/api/me/sso-link", Session),
    ("GET", "/api/audit", at("Logs.Audit", "/logs")),
    ("GET", "/api/auth-log", at("Logs.Audit", "/logs")),
    ("GET", "/api/changelog", Session),
    ("GET", "/api/auth/oidc/login", Public),
    ("GET", "/api/auth/oidc/callback", Public),
    ("GET", "/api/auth/sso/{id}/login", Public),
    ("GET", "/api/auth/sso/{id}/callback", Public),
    // The code step of a sign-in: its ticket is what the right password earned ("Two-factor" 2).
    ("POST", "/api/login/totp", Public),
    ("POST", "/api/login/totp/enrol", Public),
    ("GET", "/api/me/totp", Session),
    ("POST", "/api/me/totp", Session),
    ("POST", "/api/me/totp/confirm", Session),
    ("POST", "/api/me/totp/off", Session),
    ("POST", "/api/me/totp/recovery", Session),
    ("DELETE", "/api/users/{id}/totp", at("Access.Modify", "/access")),
    ("GET", "/api/settings/two-factor", at("Settings.Audit", "/settings")),
    ("PUT", "/api/settings/two-factor", at("Settings.Modify", "/settings")),
    ("GET", "/api/settings/sso", at("Settings.Audit", "/settings")),
    ("POST", "/api/settings/sso/test", at("Settings.SSO", "/settings")),
    ("PUT", "/api/settings/sso/{id}", at("Settings.SSO", "/settings")),
    ("DELETE", "/api/settings/sso/{id}", at("Settings.SSO", "/settings")),
    ("POST", "/api/settings/sso/{id}/ldap-test", at("Settings.SSO", "/settings")),
    ("GET", "/api/settings/appearance", at("Settings.Audit", "/settings")),
    ("PUT", "/api/settings/appearance", at("Settings.Modify", "/settings")),
    ("GET", "/api/users", at("Access.Audit", "/access")),
    ("POST", "/api/users", at("Access.Modify", "/access")),
    ("PUT", "/api/users/{id}", at("Access.Modify", "/access")),
    ("DELETE", "/api/users/{id}", at("Access.Modify", "/access")),
    ("POST", "/api/users/{id}/password", at("Access.Modify", "/access")),
    // A person sees the groups they are in; with Access.Audit, every group.
    ("GET", "/api/teams", Session),
    ("POST", "/api/teams", at("Access.Modify", "/access")),
    ("PUT", "/api/teams/{id}", at("Access.Modify", "/access")),
    ("DELETE", "/api/teams/{id}", at("Access.Modify", "/access")),
    ("GET", "/api/tokens", Session),
    ("POST", "/api/tokens", Session),
    ("DELETE", "/api/tokens/{id}", Session),
    // Roles and permissions ("Access" 25). What one may do oneself is anybody's to see.
    ("GET", "/api/privileges", Session),
    ("GET", "/api/me/permissions", Session),
    ("GET", "/api/roles", at("Access.Audit", "/access")),
    ("POST", "/api/roles", at("Access.Modify", "/access")),
    ("PUT", "/api/roles/{name}", at("Access.Modify", "/access")),
    ("DELETE", "/api/roles/{name}", at("Access.Modify", "/access")),
    ("GET", "/api/permissions", at("Access.Audit", "/access")),
    ("POST", "/api/permissions", at("Access.Modify", "/access")),
    ("DELETE", "/api/permissions/{id}", at("Access.Modify", "/access")),
    ("GET", "/api/users/{id}/permissions", at("Access.Audit", "/access")),
    // The cluster
    ("GET", "/api/cluster", at("Sys.Audit", "/cluster")),
    ("GET", "/api/cluster/nodes", within("Node.Audit", "/nodes")),
    ("GET", "/api/cluster/nodes/{id}", node("Node.Audit")),
    ("DELETE", "/api/cluster/nodes/{id}", node("Node.Remove")),
    ("PUT", "/api/cluster/nodes/{id}/name", node("Node.Modify")),
    ("PUT", "/api/cluster/managers/{id}/name", at("Sys.Modify", "/cluster")),
    ("DELETE", "/api/cluster/managers/{id}", at("Sys.Managers", "/cluster")),
    ("PUT", "/api/cluster/name", at("Sys.Modify", "/cluster")),
    ("POST", "/api/cluster/nodes/{id}/commands", node("Node.Commands")),
    ("PUT", "/api/cluster/nodes/{id}/labels", node("Node.Modify")),
    ("POST", "/api/cluster/nodes/{id}/authorize", node("Node.Modify")),
    ("GET", "/api/cluster/nodes/{id}/drain", node("Node.Audit")),
    ("POST", "/api/cluster/nodes/{id}/drain", node("Node.Modify")),
    ("DELETE", "/api/cluster/nodes/{id}/drain", node("Node.Modify")),
    ("POST", "/api/cluster/workloads/{id}/move", Priv("Stack.Move", On::Workload)),
    // A node's Docker: its containers' environment and logs may hold secrets. Starting, stopping and restarting a
    // container is Node.Docker.Operate; the handler holds the rest to Node.Docker.Modify.
    ("GET", "/api/cluster/nodes/{id}/docker", node("Node.Docker.Audit")),
    ("GET", "/api/cluster/nodes/{id}/shell", node("Node.Shell")),
    ("POST", "/api/cluster/nodes/{id}/docker", node("Node.Docker.Operate")),
    ("GET", "/api/cluster/commands/{id}", Session),
    ("GET", "/api/cluster/events", at("Sys.Audit", "/cluster")),
    // One stack's (the handler holds it to that stack), or all of them (Sys.Audit).
    ("GET", "/api/cluster/recoveries", within("Stack.Audit", "/stacks")),
    ("POST", "/api/cluster/join-tokens", at("Sys.Join", "/cluster")),
    ("GET", "/api/cluster/stacks", within("Stack.Audit", "/stacks")),
    // A new stack needs Stack.Deploy on /stacks, a change on that stack; the handler holds it to which.
    ("POST", "/api/cluster/stacks", within("Stack.Deploy", "/stacks")),
    ("POST", "/api/cluster/stack-check", within("Stack.Deploy", "/stacks")),
    ("GET", "/api/cluster/stacks/{name}", stack("Stack.Audit")),
    ("DELETE", "/api/cluster/stacks/{name}", stack("Stack.Remove")),
    ("POST", "/api/cluster/stacks/{name}/{action}", stack("Stack.Operate")),
    ("PUT", "/api/cluster/stacks/{name}/exposures", stack("Network.Expose")),
    ("GET", "/api/cluster/floating", at("Network.Audit", "/network")),
    ("GET", "/api/cluster/traffic", at("Network.Audit", "/network")),
    ("POST", "/api/cluster/floating", at("Network.Pool", "/network")),
    ("DELETE", "/api/cluster/floating/{address}", at("Network.Pool", "/network")),
    ("GET", "/api/cluster/storage", within("Storage.Audit", "/storage")),
    ("GET", "/api/cluster/usage", at("Storage.Audit", "/storage")),
    ("POST", "/api/cluster/storage", at("Storage.Modify", "/storage")),
    ("DELETE", "/api/cluster/storage/{name}", Priv("Storage.Modify", On::Storage)),
    ("PUT", "/api/cluster/storage/{name}/keys", Priv("Storage.Modify", On::Storage)),
    ("PUT", "/api/cluster/storage/{name}/password", Priv("Storage.Modify", On::Storage)),
    ("GET", "/api/cluster/ceph/setup", at("Storage.Audit", "/storage")),
    ("POST", "/api/cluster/ceph/setup", at("Storage.Ceph", "/storage")),
    ("DELETE", "/api/cluster/ceph/setup", at("Storage.Ceph", "/storage")),
    ("POST", "/api/cluster/ceph/setup/retry", at("Storage.Ceph", "/storage")),
    ("GET", "/api/cluster/release", at("Sys.Audit", "/cluster")),
    ("PUT", "/api/cluster/release/{part}", at("Sys.Upgrade", "/cluster")),
    ("POST", "/api/cluster/release/fetch", at("Sys.Upgrade", "/cluster")),
    ("POST", "/api/cluster/upgrade", at("Sys.Upgrade", "/cluster")),
    ("POST", "/api/cluster/upgrade/stop", at("Sys.Upgrade", "/cluster")),
    ("GET", "/api/cluster/settings", at("Sys.Audit", "/cluster")),
    ("PUT", "/api/cluster/settings", at("Sys.Modify", "/cluster")),
    ("POST", "/api/cluster/settings/proxmox/fingerprint", at("Sys.Modify", "/cluster")),
    ("POST", "/api/cluster/settings/proxmox/test", at("Sys.Modify", "/cluster")),
    ("POST", "/api/cluster/settings/redfish/fingerprint", at("Sys.Modify", "/cluster")),
    ("POST", "/api/cluster/settings/redfish/test", at("Sys.Modify", "/cluster")),
    // `/mcp` signs in by itself, with an API token only, and calls back through this router ("MCP" 3).
    ("POST", "/mcp", Public),
    ("GET", "/mcp", Public),
    ("DELETE", "/mcp", Public),
    ("GET", "/api/settings/mcp", at("Settings.Audit", "/settings")),
    ("PUT", "/api/settings/mcp", at("Settings.Modify", "/settings")),
    ("DELETE", "/api/settings/mcp/tokens/{id}", at("Settings.Modify", "/settings")),
    ("GET", "/api/mcp/status", Session),
    // Importing deploys stacks: the handler holds each to Stack.Deploy (and Stack.HostMount) as a deploy is.
    ("GET", "/api/portainer", at("Portainer.Import", "/integrations/portainer")),
    ("PUT", "/api/portainer", at("Portainer.Import", "/integrations/portainer")),
    ("DELETE", "/api/portainer", at("Portainer.Import", "/integrations/portainer")),
    ("POST", "/api/portainer/scan", at("Portainer.Import", "/integrations/portainer")),
    ("POST", "/api/portainer/import", at("Portainer.Import", "/integrations/portainer")),
    // A backup holds the whole cluster (sealed): even the list is Sys.Backup.
    ("POST", "/api/cluster/backup", at("Sys.Backup", "/cluster")),
    ("GET", "/api/cluster/backups", at("Sys.Backup", "/cluster")),
    ("GET", "/api/cluster/backups/{name}", at("Sys.Backup", "/cluster")),
    // A registry's login: who the cluster pulls as.
    ("GET", "/api/cluster/registries", at("Registry.Audit", "/integrations/registries")),
    ("PUT", "/api/cluster/registries/{host}", at("Registry.Modify", "/integrations/registries")),
    ("DELETE", "/api/cluster/registries/{host}", at("Registry.Modify", "/integrations/registries")),
    ("POST", "/api/cluster/registries/{host}/test", at("Registry.Modify", "/integrations/registries")),
    // Where the cluster's news goes, and the secrets to get it there.
    ("GET", "/api/cluster/notifications", at("Notify.Audit", "/integrations/notifications")),
    ("PUT", "/api/cluster/notifications/{name}", at("Notify.Modify", "/integrations/notifications")),
    ("DELETE", "/api/cluster/notifications/{name}", at("Notify.Modify", "/integrations/notifications")),
    ("POST", "/api/cluster/notifications/{name}/test", at("Notify.Modify", "/integrations/notifications")),
    // The CA that signed the web server's certificate: a certificate, public, fetched before anybody trusts it.
    ("GET", "/api/tls/ca.pem", Public),
];

/// The rule for a request, by its method and the path the router matched. `HEAD` is a `GET`.
pub fn rule(method: &Method, path: &str) -> Option<Rule> {
    let m = if method == Method::HEAD { "GET" } else { method.as_str() };
    RULES.iter().find(|(rm, rp, _)| *rm == m && *rp == path).map(|(_, _, r)| *r)
}

/// The guard: see the module's comment.
pub async fn guard(State(app): State<App>, req: Request, next: Next) -> Response {
    let (mut parts, body) = req.into_parts();
    match check(&app, &mut parts).await {
        Ok(()) => next.run(Request::from_parts(parts, body)).await,
        Err(e) => e.into_response(),
    }
}

async fn check(app: &App, parts: &mut axum::http::request::Parts) -> ApiResult<()> {
    let path = parts.extensions.get::<MatchedPath>().map(|m| m.as_str().to_string()).unwrap_or_default();
    let Some(rule) = rule(&parts.method, &path) else {
        tracing::error!("{} {path} has no rule in access::routes::RULES, so it is refused", parts.method);
        return Err(ApiError::new(StatusCode::FORBIDDEN, "This route has no permission rule yet."));
    };
    if rule == Public {
        return Ok(());
    }
    let a = Authed::from_request_parts(parts, app).await?;
    parts.extensions.insert(a.clone());
    let Priv(p, on) = rule else { return Ok(()) };
    let raw = axum::extract::RawPathParams::from_request_parts(parts, app).await.ok();
    let arg = |name: &str| raw.as_ref().and_then(|r| r.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string())).unwrap_or_default();
    let ok = match on {
        On::At(on) => a.can(p, on),
        On::Within(on) => a.perms.has_within(p, on),
        // A name that could not be a path's segment is held to the whole list: the handler refuses it then.
        On::Node => a.can(p, &segment(&arg("id")).map_or("/nodes".into(), |id| format!("/nodes/{id}"))),
        On::Storage => a.can(p, &segment(&arg("name")).map_or("/storage".into(), |n| format!("/storage/{n}"))),
        On::Stack => a.can(p, &stack_path(app, &arg("name")).await),
        On::Workload => {
            let w = arg("id");
            a.can(p, &stack_path(app, w.split('.').next().unwrap_or_default()).await)
        }
    };
    if ok { Ok(()) } else { Err(ApiError::new(StatusCode::FORBIDDEN, format!("You need {p} for that."))) }
}

/// A path parameter as one segment of a permission's path, or `None` for one that could not be.
fn segment(s: &str) -> Option<&str> {
    crate::access::perm::valid_path(&format!("/{s}")).then_some(s).filter(|s| !s.contains('/'))
}

/// The permission path of the stack named `name`: `/stacks/{its number}`, or `/stacks` for one there is not (yet),
/// so only a privilege on every stack reaches it.
pub async fn stack_path(app: &App, name: &str) -> String {
    match crate::cluster::stack_id(app, name).await {
        Some(id) => format!("/stacks/{id}"),
        None => "/stacks".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every `.route(` in the server's source, as (method, path): read from the files, so that a route added anywhere
    /// is seen here without anybody listing it. Test-only routers (fake providers and registries) are left out by
    /// being inside `mod tests` or under a path that is not Freightdock's.
    fn routes_in_source() -> Vec<(String, String)> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = vec![];
        let mut dirs = vec![root];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    files.push(p);
                }
            }
        }
        let mut out = vec![];
        for f in files {
            let src = std::fs::read_to_string(&f).unwrap();
            // Only the code before the tests.
            let src = src.split("#[cfg(test)]").next().unwrap_or_default();
            let src: String = src.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
            let src = src.as_str();
            // A file's `e` helper: `let e = |p: &str| format!("/api/envs/{{env}}{p}");`
            let prefix = src.find("let e = |p: &str| format!(\"").map(|i| {
                let rest = &src[i + "let e = |p: &str| format!(\"".len()..];
                rest[..rest.find("{p}").unwrap()].replace("{{", "{").replace("}}", "}")
            });
            let mut rest = src;
            while let Some(i) = rest.find(".route(") {
                rest = &rest[i + ".route(".len()..];
                // The call's text, to its closing parenthesis.
                let (mut depth, mut end) = (1, 0);
                for (j, ch) in rest.char_indices() {
                    match ch {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                end = j;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                let call = &rest[..end];
                let path = if let Some(p) = call.strip_prefix("&e(\"") {
                    format!("{}{}", prefix.clone().unwrap_or_else(|| panic!("{} uses e() without one", f.display())), &p[..p.find('"').unwrap()])
                } else if let Some(p) = call.strip_prefix('"') {
                    p[..p.find('"').unwrap()].to_string()
                } else if call.starts_with("PATH_") {
                    continue; // the agent endpoint's own listener, not the API
                } else {
                    panic!("{}: a route whose path this test cannot read: {call}", f.display());
                };
                let handlers = &call[call.find(',').unwrap()..];
                let mut found = false;
                for m in ["get", "post", "put", "delete", "patch"] {
                    let mut h = handlers;
                    while let Some(k) = h.find(&format!("{m}(")) {
                        let before = h[..k].chars().last().unwrap_or(' ');
                        if !(before.is_alphanumeric() || before == '_') || h[..k].ends_with("routing::") {
                            out.push((m.to_uppercase(), path.clone()));
                            found = true;
                            break;
                        }
                        h = &h[k + 1..];
                    }
                }
                assert!(found, "{}: no method in {call}", f.display());
            }
        }
        out.sort();
        out.dedup();
        out
    }

    #[test]
    fn every_route_in_the_source_has_a_rule_and_every_rule_a_route() {
        let routes = routes_in_source();
        assert!(routes.len() > 50, "the routes are found: {}", routes.len());
        let missing: Vec<_> = routes.iter().filter(|(m, p)| rule(&m.parse().unwrap(), p).is_none()).collect();
        assert!(missing.is_empty(), "routes without a rule in access::routes::RULES: {missing:#?}");
        let stale: Vec<_> = RULES.iter().filter(|(m, p, _)| !routes.iter().any(|(rm, rp)| rm == m && rp == p)).map(|(m, p, _)| (m, p)).collect();
        assert!(stale.is_empty(), "rules for routes that are not there: {stale:#?}");
    }
}
