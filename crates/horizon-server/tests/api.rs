use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use horizon_server::app::{self, AppState};
use horizon_server::config::Config;
use horizon_server::db::Db;
use serde_json::{Value, json};

struct TestApp {
    router: axum::Router,
    base: Arc<str>,
}

impl TestApp {
    fn new(base_path: &str) -> Self {
        let config = Config::for_tests(base_path);
        let base: Arc<str> = Arc::from(config.base_path.as_str());
        let state = AppState::new(config, Db::open_in_memory().unwrap());
        Self {
            router: app::router(state),
            base,
        }
    }

    async fn send(&self, req: Request<Body>) -> Response {
        app::dispatch(self.router.clone(), Arc::clone(&self.base), req)
            .await
            .unwrap()
    }

    async fn get(&self, uri: &str, cookie: Option<&str>) -> Response {
        let mut req = Request::get(uri);
        if let Some(c) = cookie {
            req = req.header(header::COOKIE, c);
        }
        self.send(req.body(Body::empty()).unwrap()).await
    }

    async fn post(&self, uri: &str, body: Value, cookie: Option<&str>) -> Response {
        self.json("POST", uri, body, cookie).await
    }

    async fn json(&self, method: &str, uri: &str, body: Value, cookie: Option<&str>) -> Response {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(c) = cookie {
            req = req.header(header::COOKIE, c);
        }
        self.send(req.body(Body::from(body.to_string())).unwrap()).await
    }

    async fn delete(&self, uri: &str, cookie: &str) -> Response {
        let req = Request::delete(uri).header(header::COOKIE, cookie);
        self.send(req.body(Body::empty()).unwrap()).await
    }

    async fn upload(&self, data: &[u8], content_type: &str, cookie: &str) -> Response {
        let req = Request::post("/api/icons")
            .header(header::CONTENT_TYPE, content_type)
            .header(header::COOKIE, cookie);
        self.send(req.body(Body::from(data.to_vec())).unwrap()).await
    }

    async fn admin(&self) -> String {
        let response = self
            .post(
                "/api/setup",
                json!({ "username": "admin", "password": "motdepasse" }),
                None,
            )
            .await;
        session_cookie(&response)
    }
}

async fn json_body(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

/// Renvoie `horizon_session=<valeur>` tel que le navigateur le renverrait.
fn session_cookie(response: &Response) -> String {
    let raw = response
        .headers()
        .get(header::SET_COOKIE)
        .expect("cookie posé")
        .to_str()
        .unwrap();
    raw.split(';').next().unwrap().to_owned()
}

#[tokio::test]
async fn first_run_creates_a_single_admin() {
    let app = TestApp::new("/");

    let session = json_body(app.get("/api/session", None).await).await;
    assert_eq!(session["needs_setup"], true);
    assert_eq!(session["user"], Value::Null);

    let response = app
        .post(
            "/api/setup",
            json!({ "username": " admin ", "display_name": "Camille", "password": "motdepasse" }),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = session_cookie(&response);
    let body = json_body(response).await;
    assert_eq!(body["user"]["username"], "admin");
    assert_eq!(body["user"]["display_name"], "Camille");
    assert_eq!(body["user"]["is_admin"], true);

    let session = json_body(app.get("/api/session", Some(&cookie)).await).await;
    assert_eq!(session["needs_setup"], false);
    assert_eq!(session["user"]["username"], "admin");

    let again = app
        .post(
            "/api/setup",
            json!({ "username": "pirate", "password": "motdepasse" }),
            None,
        )
        .await;
    assert_eq!(again.status(), StatusCode::CONFLICT);
    assert_eq!(json_body(again).await["error"], "already_setup");
}

#[tokio::test]
async fn setup_validates_input() {
    let app = TestApp::new("/");
    let short = app
        .post("/api/setup", json!({ "username": "admin", "password": "court" }), None)
        .await;
    assert_eq!(short.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json_body(short).await["error"], "password_too_short");

    let spaces = app
        .post(
            "/api/setup",
            json!({ "username": "mon admin", "password": "motdepasse" }),
            None,
        )
        .await;
    assert_eq!(json_body(spaces).await["error"], "username_invalid");

    let form = app
        .send(
            Request::post("/api/setup")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("username=admin&password=motdepasse"))
                .unwrap(),
        )
        .await;
    assert_eq!(form.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(json_body(form).await["error"], "json_required");

    let session = json_body(app.get("/api/session", None).await).await;
    assert_eq!(session["needs_setup"], true);
}

#[tokio::test]
async fn login_and_logout() {
    let app = TestApp::new("/");
    app.post(
        "/api/setup",
        json!({ "username": "admin", "password": "motdepasse" }),
        None,
    )
    .await;

    let wrong = app
        .post(
            "/api/login",
            json!({ "username": "admin", "password": "mauvais!" }),
            None,
        )
        .await;
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(json_body(wrong).await["error"], "invalid_credentials");

    let unknown = app
        .post(
            "/api/login",
            json!({ "username": "personne", "password": "motdepasse" }),
            None,
        )
        .await;
    assert_eq!(unknown.status(), StatusCode::UNAUTHORIZED);

    let ok = app
        .post(
            "/api/login",
            json!({ "username": "ADMIN", "password": "motdepasse" }),
            None,
        )
        .await;
    assert_eq!(ok.status(), StatusCode::OK);
    let cookie = session_cookie(&ok);

    let logout = app.post("/api/logout", json!({}), Some(&cookie)).await;
    assert_eq!(logout.status(), StatusCode::NO_CONTENT);
    let cleared = logout.headers().get(header::SET_COOKIE).unwrap().to_str().unwrap();
    assert!(cleared.contains("Max-Age=0"));

    let session = json_body(app.get("/api/session", Some(&cookie)).await).await;
    assert_eq!(
        session["user"],
        Value::Null,
        "la session supprimée ne doit plus être valable"
    );
}

#[tokio::test]
async fn base_path_is_honoured() {
    let app = TestApp::new("/horizon");

    let health = app.get("/horizon/api/health", None).await;
    assert_eq!(health.status(), StatusCode::OK);
    assert_eq!(json_body(health).await["status"], "ok");

    let bare = app.get("/horizon?x=1", None).await;
    assert_eq!(bare.status(), StatusCode::PERMANENT_REDIRECT);
    assert_eq!(bare.headers()[header::LOCATION], "/horizon/?x=1");

    let root = app.get("/", None).await;
    assert_eq!(root.status(), StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(root.headers()[header::LOCATION], "/horizon/");

    assert_eq!(app.get("/api/health", None).await.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        app.get("/horizonx/api/health", None).await.status(),
        StatusCode::NOT_FOUND
    );

    let setup = app
        .post(
            "/horizon/api/setup",
            json!({ "username": "admin", "password": "motdepasse" }),
            None,
        )
        .await;
    let cookie = setup.headers().get(header::SET_COOKIE).unwrap().to_str().unwrap();
    assert!(cookie.contains("Path=/horizon/"));
}

#[tokio::test]
async fn unknown_api_routes_answer_json_404() {
    let app = TestApp::new("/");
    let response = app.get("/api/nope", None).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(json_body(response).await["error"], "not_found");
    assert_eq!(
        app.get("/assets/missing.js", None).await.status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn secure_cookie_behind_https_proxy() {
    let app = TestApp::new("/");
    let response = app
        .send(
            Request::post("/api/setup")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-forwarded-proto", "https")
                .body(Body::from(
                    json!({ "username": "admin", "password": "motdepasse" }).to_string(),
                ))
                .unwrap(),
        )
        .await;
    let cookie = response.headers().get(header::SET_COOKIE).unwrap().to_str().unwrap();
    assert!(cookie.ends_with("; Secure"));
}

#[tokio::test]
async fn dashboard_requires_a_session() {
    let app = TestApp::new("/");
    assert_eq!(app.get("/api/dashboard", None).await.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(app.get("/api/catalog", None).await.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn boards_sections_and_tiles() {
    let app = TestApp::new("/");
    let c = app.admin().await;

    let d = json_body(app.get("/api/dashboard", Some(&c)).await).await;
    assert_eq!(d["boards"].as_array().unwrap().len(), 1);
    assert_eq!(d["appearance"]["background"], "horizon");
    let board = d["boards"][0]["id"].as_i64().unwrap();

    let d = json_body(
        app.post("/api/sections", json!({ "board_id": board, "name": "" }), Some(&c))
            .await,
    )
    .await;
    let s1 = d["boards"][0]["sections"][0]["id"].as_i64().unwrap();
    let d = json_body(
        app.post(
            "/api/sections",
            json!({ "board_id": board, "name": "Médias" }),
            Some(&c),
        )
        .await,
    )
    .await;
    let s2 = d["boards"][0]["sections"][1]["id"].as_i64().unwrap();

    let jellyfin = json!({ "section_id": s1, "name": "Jellyfin", "url": "http://tower:8096/",
        "app_id": "jellyfin", "icon": "catalog:jellyfin" });
    app.post("/api/tiles", jellyfin, Some(&c)).await;
    let d = json_body(
        app.post(
            "/api/tiles",
            json!({ "section_id": s1, "name": "Wiki", "url": "https://fr.wikipedia.org" }),
            Some(&c),
        )
        .await,
    )
    .await;
    let tiles = &d["boards"][0]["sections"][0]["tiles"];
    assert_eq!(tiles[0]["name"], "Jellyfin");
    assert_eq!(tiles[1]["new_tab"], true);
    let (t1, t2) = (tiles[0]["id"].as_i64().unwrap(), tiles[1]["id"].as_i64().unwrap());

    for bad in [
        json!({ "section_id": s1, "name": "X", "url": "javascript:alert(1)" }),
        json!({ "section_id": s1, "name": "", "url": "http://x" }),
        json!({ "section_id": s1, "name": "X", "url": "http://x", "app_id": "inconnue" }),
        json!({ "section_id": s1, "name": "X", "url": "http://x", "icon": "catalog:../LICENSE" }),
        json!({ "section_id": s1, "name": "X", "url": "http://x", "icon": format!("upload:{}", "a".repeat(64)) }),
    ] {
        assert_eq!(
            app.post("/api/tiles", bad, Some(&c)).await.status(),
            StatusCode::BAD_REQUEST
        );
    }

    let layout = json!({ "sections": [{ "id": s2, "tiles": [t2] }, { "id": s1, "tiles": [t1] }] });
    let d = json_body(
        app.json("PUT", &format!("/api/boards/{board}/layout"), layout, Some(&c))
            .await,
    )
    .await;
    assert_eq!(d["boards"][0]["sections"][0]["name"], "Médias");
    assert_eq!(d["boards"][0]["sections"][0]["tiles"][0]["name"], "Wiki");

    let stale = json!({ "sections": [{ "id": s1, "tiles": [t1] }] });
    let response = app
        .json("PUT", &format!("/api/boards/{board}/layout"), stale, Some(&c))
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);

    let moved = json!({ "section_id": s2, "name": "Jellyfin", "url": "http://tower:8096/", "new_tab": false });
    let d = json_body(app.json("PATCH", &format!("/api/tiles/{t1}"), moved, Some(&c)).await).await;
    let medias = &d["boards"][0]["sections"][0]["tiles"];
    assert_eq!(medias[1]["name"], "Jellyfin");
    assert_eq!(medias[1]["new_tab"], false);

    let last = app.delete(&format!("/api/boards/{board}"), &c).await;
    assert_eq!(last.status(), StatusCode::CONFLICT);
    let d = json_body(app.post("/api/boards", json!({ "name": "Admin" }), Some(&c)).await).await;
    assert_eq!(d["boards"][1]["name"], "Admin");
    let d = json_body(app.delete(&format!("/api/boards/{board}"), &c).await).await;
    assert_eq!(d["boards"].as_array().unwrap().len(), 1);
    assert_eq!(d["boards"][0]["sections"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn appearance_is_validated_and_saved() {
    let app = TestApp::new("/");
    let c = app.admin().await;
    let good = json!({ "background": "ocean", "accent": "#60a5fa", "tile_size": "large",
        "show_clock": false, "show_greeting": true });
    let d = json_body(app.json("PUT", "/api/appearance", good, Some(&c)).await).await;
    assert_eq!(d["appearance"]["background"], "ocean");
    assert_eq!(d["appearance"]["show_clock"], false);

    let bad = json!({ "background": "ocean", "accent": "red", "tile_size": "large" });
    assert_eq!(
        app.json("PUT", "/api/appearance", bad, Some(&c)).await.status(),
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn catalog_and_icons() {
    let app = TestApp::new("/");
    let c = app.admin().await;

    let catalog = json_body(app.get("/api/catalog", Some(&c)).await).await;
    let apps = catalog.as_array().unwrap();
    assert!(apps.len() >= 26);
    for entry in apps {
        let response = app
            .get(
                &format!("/api/icons/catalog/{}.svg", entry["icon"].as_str().unwrap()),
                None,
            )
            .await;
        assert_eq!(response.status(), StatusCode::OK, "{}", entry["id"]);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "image/svg+xml");
    }
    assert_eq!(
        app.get("/api/icons/catalog/..%2FLICENSE", None).await.status(),
        StatusCode::NOT_FOUND
    );

    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
    let icon = json_body(app.upload(png, "image/png", &c).await).await["icon"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(icon.starts_with("upload:"));
    let served = app.get(&format!("/api/icons/{}", &icon[7..]), Some(&c)).await;
    assert_eq!(served.status(), StatusCode::OK);
    assert_eq!(served.headers()[header::CONTENT_TYPE], "image/png");
    assert!(
        served.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("sandbox")
    );
    assert_eq!(
        app.get(&format!("/api/icons/{}", &icon[7..]), None).await.status(),
        StatusCode::UNAUTHORIZED
    );

    let html = app
        .upload(b"<html><script>alert(1)</script></html>", "image/png", &c)
        .await;
    assert_eq!(html.status(), StatusCode::BAD_REQUEST);
    let svg = app.upload(b"<svg onload=\"alert(1)\"/>", "image/svg+xml", &c).await;
    assert_eq!(svg.status(), StatusCode::BAD_REQUEST);
    let form = app.upload(png, "text/plain", &c).await;
    assert_eq!(form.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

async fn invite(app: &TestApp, admin: &str, username: &str, password: &str) -> String {
    let view = json_body(
        app.post("/api/users", json!({ "username": username }), Some(admin))
            .await,
    )
    .await;
    let token = view["link"]["token"].as_str().unwrap().to_owned();
    let accepted = app
        .post(&format!("/api/invites/{token}"), json!({ "password": password }), None)
        .await;
    assert_eq!(accepted.status(), StatusCode::OK);
    session_cookie(&accepted)
}

fn names(dashboard: &Value) -> Vec<String> {
    dashboard["boards"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|b| b["sections"].as_array().unwrap().iter())
        .flat_map(|s| s["tiles"].as_array().unwrap().iter())
        .map(|t| t["name"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn invitation_links_create_accounts() {
    let app = TestApp::new("/");
    let c = app.admin().await;
    let view = json_body(
        app.post(
            "/api/users",
            json!({ "username": "lea", "display_name": "Léa" }),
            Some(&c),
        )
        .await,
    )
    .await;
    assert_eq!(view["link"]["kind"], "invite");
    let token = view["link"]["token"].as_str().unwrap().to_owned();
    let lea = view["users"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["username"] == "lea")
        .unwrap();
    assert_eq!(lea["has_password"], false);

    let info = json_body(app.get(&format!("/api/invites/{token}"), None).await).await;
    assert_eq!(info["display_name"], "Léa");
    let accepted = app
        .post(
            &format!("/api/invites/{token}"),
            json!({ "password": "motdepasse2" }),
            None,
        )
        .await;
    assert_eq!(accepted.status(), StatusCode::OK);
    let lea_cookie = session_cookie(&accepted);
    assert_eq!(
        app.get(&format!("/api/invites/{token}"), None).await.status(),
        StatusCode::NOT_FOUND
    );

    assert_eq!(
        app.get("/api/users", Some(&lea_cookie)).await.status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        app.post("/api/boards", json!({ "name": "X" }), Some(&lea_cookie))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let login = app
        .post(
            "/api/login",
            json!({ "username": "lea", "password": "motdepasse2" }),
            None,
        )
        .await;
    assert_eq!(login.status(), StatusCode::OK);
}

#[tokio::test]
async fn visibility_by_groups_and_guests() {
    let app = TestApp::new("/");
    let c = app.admin().await;
    let users = json_body(app.post("/api/groups", json!({ "name": "Famille" }), Some(&c)).await).await;
    let famille = users["groups"][0]["id"].as_i64().unwrap();
    let lea = invite(&app, &c, "lea", "motdepasse2").await;

    let d = json_body(app.get("/api/dashboard", Some(&c)).await).await;
    let board = d["boards"][0]["id"].as_i64().unwrap();
    let d = json_body(app.post("/api/sections", json!({ "board_id": board }), Some(&c)).await).await;
    let section = d["boards"][0]["sections"][0]["id"].as_i64().unwrap();
    for (name, visibility, groups) in [
        ("Tous", "everyone", json!([])),
        ("Famille", "groups", json!([famille])),
        ("Public", "public", json!([])),
    ] {
        let tile = json!({ "section_id": section, "name": name, "url": "http://x", "visibility": visibility,
            "groups": groups });
        assert_eq!(app.post("/api/tiles", tile, Some(&c)).await.status(), StatusCode::OK);
    }

    let admin_view = json_body(app.get("/api/dashboard", Some(&c)).await).await;
    assert_eq!(names(&admin_view), ["Tous", "Famille", "Public"]);
    assert_eq!(
        admin_view["boards"][0]["sections"][0]["tiles"][1]["access"]["groups"],
        json!([famille])
    );
    assert_eq!(admin_view["groups"][0]["name"], "Famille");

    let lea_view = json_body(app.get("/api/dashboard", Some(&lea)).await).await;
    assert_eq!(names(&lea_view), ["Tous", "Public"]);
    assert!(lea_view.get("groups").is_none());
    assert!(lea_view["boards"][0].get("access").is_none());

    let lea_id = users_view_id(&app, &c, "lea").await;
    let patch = json!({ "display_name": "lea", "is_admin": false, "disabled": false, "groups": [famille] });
    app.json("PATCH", &format!("/api/users/{lea_id}"), patch, Some(&c))
        .await;
    assert_eq!(
        names(&json_body(app.get("/api/dashboard", Some(&lea)).await).await).len(),
        3
    );

    assert_eq!(app.get("/api/dashboard", None).await.status(), StatusCode::UNAUTHORIZED);
    app.json("PUT", "/api/guest-access", json!({ "enabled": true }), Some(&c))
        .await;
    assert_eq!(
        json_body(app.get("/api/session", None).await).await["guest_access"],
        true
    );
    assert_eq!(
        names(&json_body(app.get("/api/dashboard", None).await).await),
        ["Public"]
    );

    let restrict = json!({ "visibility": "groups", "groups": [famille] });
    app.json("PUT", &format!("/api/visibility/board/{board}"), restrict, Some(&c))
        .await;
    assert!(names(&json_body(app.get("/api/dashboard", None).await).await).is_empty());
    assert_eq!(
        names(&json_body(app.get("/api/dashboard", Some(&lea)).await).await).len(),
        3
    );

    let empty = json!({ "visibility": "groups", "groups": [] });
    let response = app
        .json("PUT", &format!("/api/visibility/board/{board}"), empty, Some(&c))
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

async fn users_view_id(app: &TestApp, admin: &str, username: &str) -> i64 {
    let view = json_body(app.get("/api/users", Some(admin)).await).await;
    view["users"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["username"] == username)
        .unwrap()["id"]
        .as_i64()
        .unwrap()
}

#[tokio::test]
async fn admin_guards_and_disabled_accounts() {
    let app = TestApp::new("/");
    let c = app.admin().await;
    let me = users_view_id(&app, &c, "admin").await;

    assert_eq!(
        app.delete(&format!("/api/users/{me}"), &c).await.status(),
        StatusCode::CONFLICT
    );
    let demote = json!({ "display_name": "admin", "is_admin": false, "disabled": false, "groups": [] });
    let response = app
        .json("PATCH", &format!("/api/users/{me}"), demote.clone(), Some(&c))
        .await;
    assert_eq!(json_body(response).await["error"], "last_admin");
    app.post("/api/users", json!({ "username": "bob", "is_admin": true }), Some(&c))
        .await;
    let response = app.json("PATCH", &format!("/api/users/{me}"), demote, Some(&c)).await;
    assert_eq!(
        json_body(response).await["error"],
        "last_admin",
        "un admin sans mot de passe ne compte pas"
    );

    let lea = invite(&app, &c, "lea", "motdepasse2").await;
    let lea_id = users_view_id(&app, &c, "lea").await;
    let disable = json!({ "display_name": "lea", "is_admin": false, "disabled": true, "groups": [] });
    app.json("PATCH", &format!("/api/users/{lea_id}"), disable, Some(&c))
        .await;
    assert_eq!(
        json_body(app.get("/api/session", Some(&lea)).await).await["user"],
        Value::Null
    );
    let login = app
        .post(
            "/api/login",
            json!({ "username": "lea", "password": "motdepasse2" }),
            None,
        )
        .await;
    assert_eq!(json_body(login).await["error"], "account_disabled");
}

#[tokio::test]
async fn repeated_failures_slow_down_login() {
    let app = TestApp::new("/");
    app.admin().await;
    for _ in 0..5 {
        let response = app
            .post(
                "/api/login",
                json!({ "username": "admin", "password": "mauvais!" }),
                None,
            )
            .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let blocked = app
        .post(
            "/api/login",
            json!({ "username": "Admin", "password": "motdepasse" }),
            None,
        )
        .await;
    assert_eq!(blocked.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(blocked.headers().contains_key(header::RETRY_AFTER));
}

#[tokio::test]
async fn account_settings_and_password_change() {
    let app = TestApp::new("/");
    let c = app.admin().await;
    let other = session_cookie(
        &app.post(
            "/api/login",
            json!({ "username": "admin", "password": "motdepasse" }),
            None,
        )
        .await,
    );

    let me = json!({ "display_name": "Camille", "prefs": { "theme": "dark", "language": "fr", "home_board": null } });
    let session = json_body(app.json("PATCH", "/api/me", me, Some(&c)).await).await;
    assert_eq!(session["user"]["display_name"], "Camille");
    assert_eq!(session["user"]["prefs"]["theme"], "dark");
    let bad = json!({ "display_name": "Camille", "prefs": { "theme": "rose" } });
    assert_eq!(
        app.json("PATCH", "/api/me", bad, Some(&c)).await.status(),
        StatusCode::BAD_REQUEST
    );

    let wrong = json!({ "current": "pas le bon", "new": "nouveaumotdepasse" });
    assert_eq!(
        app.post("/api/me/password", wrong, Some(&c)).await.status(),
        StatusCode::FORBIDDEN
    );
    let change = json!({ "current": "motdepasse", "new": "nouveaumotdepasse" });
    assert_eq!(
        app.post("/api/me/password", change, Some(&c)).await.status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        json_body(app.get("/api/session", Some(&c)).await).await["user"]["prefs"]["theme"],
        "dark"
    );
    assert_eq!(
        json_body(app.get("/api/session", Some(&other)).await).await["user"],
        Value::Null
    );
}
