use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use horizon_server::app::{self, AppState};
use horizon_server::config::Config;
use horizon_server::db::Db;
use horizon_server::secrets::Secrets;
use serde_json::{Value, json};

#[path = "support/softkey.rs"]
mod softkey;

struct TestApp {
    router: axum::Router,
    base: Arc<str>,
    db: Db,
}

impl TestApp {
    fn new(base_path: &str) -> Self {
        Self::with_config(Config::for_tests(base_path))
    }

    fn with_data_dir(dir: &std::path::Path) -> Self {
        let mut config = Config::for_tests("/");
        config.data_dir = dir.to_owned();
        Self::with_config(config)
    }

    fn with_config(config: Config) -> Self {
        let base: Arc<str> = Arc::from(config.base_path.as_str());
        let db = Db::open_in_memory().unwrap();
        let state = AppState::new(config, db.clone(), Secrets::generate());
        Self {
            router: app::router(state),
            base,
            db,
        }
    }

    async fn yaml(&self, uri: &str, body: &str, content_type: &str, cookie: &str) -> Response {
        let req = Request::post(uri)
            .header(header::CONTENT_TYPE, content_type)
            .header(header::COOKIE, cookie);
        self.send(req.body(Body::from(body.to_owned())).unwrap()).await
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
        self.json_from(None, method, uri, body, cookie).await
    }

    /// Requête envoyée par une page de l'origine donnée, comme le fait le navigateur.
    async fn json_from(
        &self,
        origin: Option<&str>,
        method: &str,
        uri: &str,
        body: Value,
        cookie: Option<&str>,
    ) -> Response {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(c) = cookie {
            req = req.header(header::COOKIE, c);
        }
        if let Some(o) = origin {
            req = req.header(header::ORIGIN, o);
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

    async fn admin_session(&self, password: &str) -> String {
        let login = json!({ "username": "admin", "password": password });
        session_cookie(&self.post("/api/login", login, None).await)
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
    assert_eq!(tiles[0]["width"], 1);
    assert_eq!(tiles[0]["height"], Value::Null);
    assert_eq!(tiles[0]["x"], Value::Null);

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

    let placed = |id: i64, x: Value, y: Value, width: Value, height: Value| json!({ "id": id, "x": x, "y": y, "width": width, "height": height });
    let layout = json!({ "columns": 5, "sections": [
        { "id": s2, "tiles": [placed(t2, json!(0), json!(0), json!(1), Value::Null)] },
        { "id": s1, "tiles": [placed(t1, json!(3), json!(1), json!(2), json!(3))] },
    ] });
    let d = json_body(
        app.json("PUT", &format!("/api/boards/{board}/layout"), layout, Some(&c))
            .await,
    )
    .await;
    assert_eq!(d["boards"][0]["sections"][0]["name"], "Médias");
    assert_eq!(d["boards"][0]["sections"][0]["tiles"][0]["name"], "Wiki");
    let jelly = &d["boards"][0]["sections"][1]["tiles"][0];
    assert_eq!((&jelly["x"], &jelly["y"]), (&json!(3), &json!(1)));
    assert_eq!((&jelly["width"], &jelly["height"]), (&json!(2), &json!(3)));
    assert_eq!(d["boards"][0]["columns"], 5);
    for columns in [json!(0), json!(25)] {
        let bad = json!({ "columns": columns, "sections": [
            { "id": s2, "tiles": [placed(t2, json!(0), json!(0), json!(1), Value::Null)] },
            { "id": s1, "tiles": [placed(t1, json!(3), json!(1), json!(2), json!(3))] },
        ] });
        let status = app
            .json("PUT", &format!("/api/boards/{board}/layout"), bad, Some(&c))
            .await
            .status();
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    let icon = json!({ "sections": [
        { "id": s2, "tiles": [placed(t2, json!(0), json!(0), json!(1), Value::Null)] },
        { "id": s1, "tiles": [{ "id": t1, "x": 2, "y": 0, "width": 1, "height": null, "icon_slot": 3 }] },
    ] });
    let d = json_body(
        app.json("PUT", &format!("/api/boards/{board}/layout"), icon, Some(&c))
            .await,
    )
    .await;
    assert_eq!(d["boards"][0]["sections"][1]["tiles"][0]["icon_slot"], 3);
    assert_eq!(d["boards"][0]["sections"][0]["tiles"][0]["icon_slot"], Value::Null);
    for (width, height, slot) in [(2, Value::Null, 0), (1, json!(1), 0), (1, Value::Null, 4)] {
        let bad = json!({ "sections": [
            { "id": s2, "tiles": [placed(t2, json!(0), json!(0), json!(1), Value::Null)] },
            { "id": s1, "tiles": [{ "id": t1, "x": 0, "y": 0, "width": width, "height": height, "icon_slot": slot }] },
        ] });
        let status = app
            .json("PUT", &format!("/api/boards/{board}/layout"), bad, Some(&c))
            .await
            .status();
        assert_eq!(status, StatusCode::BAD_REQUEST, "icône {width} × {height} en {slot}");
    }
    let back = json!({ "sections": [
        { "id": s2, "tiles": [placed(t2, json!(0), json!(0), json!(1), Value::Null)] },
        { "id": s1, "tiles": [placed(t1, json!(3), json!(1), json!(2), json!(3))] },
    ] });
    let d = json_body(
        app.json("PUT", &format!("/api/boards/{board}/layout"), back, Some(&c))
            .await,
    )
    .await;
    assert_eq!(d["boards"][0]["sections"][1]["tiles"][0]["icon_slot"], Value::Null);

    for (x, y, width, height) in [
        (json!(0), Value::Null, json!(1), Value::Null),
        (json!(100), json!(0), json!(1), Value::Null),
        (json!(-1), json!(0), json!(1), Value::Null),
        (json!(0), json!(0), json!(0), Value::Null),
        (json!(0), json!(0), json!(7), Value::Null),
        (json!(0), json!(0), json!(1), json!(0)),
        (json!(0), json!(0), json!(1), json!(7)),
    ] {
        let bad = json!({ "sections": [
            { "id": s2, "tiles": [placed(t2, json!(0), json!(0), json!(1), Value::Null)] },
            { "id": s1, "tiles": [placed(t1, x, y, width, height)] },
        ] });
        let status = app
            .json("PUT", &format!("/api/boards/{board}/layout"), bad, Some(&c))
            .await
            .status();
        assert!(status.is_client_error(), "{status}");
    }

    let stale =
        json!({ "sections": [{ "id": s1, "tiles": [placed(t1, Value::Null, Value::Null, json!(1), Value::Null)] }] });
    let response = app
        .json("PUT", &format!("/api/boards/{board}/layout"), stale, Some(&c))
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);

    let moved = json!({ "section_id": s2, "name": "Jellyfin", "url": "http://tower:8096/", "new_tab": false });
    let d = json_body(app.json("PATCH", &format!("/api/tiles/{t1}"), moved, Some(&c)).await).await;
    let medias = &d["boards"][0]["sections"][0]["tiles"];
    assert_eq!(medias[1]["name"], "Jellyfin");
    assert_eq!(medias[1]["new_tab"], false);
    assert_eq!(
        (medias[1]["width"].clone(), medias[1]["height"].clone()),
        (json!(2), json!(3))
    );
    assert_eq!(
        medias[1]["x"],
        Value::Null,
        "une tuile changée de section se place à la suite"
    );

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
    let apps = catalog["apps"].as_array().unwrap();
    assert!(apps.len() >= 26);
    let sites = catalog["sites"].as_array().unwrap();
    assert!(sites.len() >= 50);
    let icons = sites.iter().filter_map(|s| s["icon"].as_str());
    for name in apps.iter().map(|a| a["icon"].as_str().unwrap()).chain(icons) {
        let response = app.get(&format!("/api/icons/catalog/{name}.svg"), None).await;
        assert_eq!(response.status(), StatusCode::OK, "{name}");
        assert_eq!(response.headers()[header::CONTENT_TYPE], "image/svg+xml");
    }
    let base = app.get("/api/icons/catalog/github.svg", None).await;
    let dark = app.get("/api/icons/catalog/github.svg?theme=dark", None).await;
    let (base, dark) = (
        to_bytes(base.into_body(), 1 << 20).await.unwrap(),
        to_bytes(dark.into_body(), 1 << 20).await.unwrap(),
    );
    assert_ne!(base, dark, "variante claire en thème sombre");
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

#[tokio::test]
async fn admin_group_follows_admin_accounts() {
    let app = TestApp::new("/");
    let c = app.admin().await;
    let lea = invite(&app, &c, "lea", "motdepasse2").await;
    let lea_id = users_view_id(&app, &c, "lea").await;
    let view = json_body(app.get("/api/users", Some(&c)).await).await;
    let group = &view["groups"][0];
    assert_eq!(
        (&group["name"], &group["admins"], &group["members"]),
        (&json!("Administrateurs"), &json!(true), &json!(1))
    );
    let admins = group["id"].as_i64().unwrap();
    let in_group = |view: &Value| {
        view["users"]
            .as_array()
            .unwrap()
            .iter()
            .find(|u| u["id"] == lea_id)
            .unwrap()["groups"]
            .as_array()
            .unwrap()
            .contains(&json!(admins))
    };

    let patch =
        |is_admin: bool| json!({ "display_name": "lea", "is_admin": is_admin, "disabled": false, "groups": [admins] });
    let path = format!("/api/users/{lea_id}");
    let view = json_body(app.json("PATCH", &path, patch(false), Some(&c)).await).await;
    assert!(!in_group(&view), "cocher le groupe ne suffit pas");
    let view = json_body(app.json("PATCH", &path, patch(true), Some(&c)).await).await;
    assert!(in_group(&view));
    let view = json_body(app.json("PATCH", &path, patch(false), Some(&c)).await).await;
    assert!(!in_group(&view));

    for (method, body) in [("DELETE", Value::Null), ("PATCH", json!({ "name": "Chefs" }))] {
        let response = app.json(method, &format!("/api/groups/{admins}"), body, Some(&c)).await;
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(json_body(response).await["error"], "group_admins");
    }

    let d = json_body(app.get("/api/dashboard", Some(&c)).await).await;
    let section = first_section(&app, &c).await;
    assert_eq!(d["groups"][0]["admins"], true);
    let tile = json!({ "section_id": section, "name": "Admin", "url": "http://x", "visibility": "groups", "groups": [admins] });
    assert_eq!(app.post("/api/tiles", tile, Some(&c)).await.status(), StatusCode::OK);
    assert!(!names(&json_body(app.get("/api/dashboard", Some(&lea)).await).await).contains(&"Admin".to_owned()));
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
    let famille = users["groups"][1]["id"].as_i64().unwrap();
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
    assert_eq!(admin_view["groups"][1]["name"], "Famille");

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

#[tokio::test]
async fn users_arrange_shared_sections_and_own_their_sections() {
    let app = TestApp::new("/");
    let c = app.admin().await;
    let lea = invite(&app, &c, "lea", "motdepasse2").await;
    let bob = invite(&app, &c, "bob", "motdepasse3").await;
    let section = first_section(&app, &c).await;
    for name in ["Plex", "Sonarr"] {
        app.post(
            "/api/tiles",
            json!({ "section_id": section, "name": name, "url": "http://x" }),
            Some(&c),
        )
        .await;
    }
    let d = json_body(app.get("/api/dashboard", Some(&c)).await).await;
    let board = d["boards"][0]["id"].as_i64().unwrap();
    let shared: Vec<i64> = d["boards"][0]["sections"][0]["tiles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_i64().unwrap())
        .collect();
    let admin_layout = json!({ "columns": 4, "sections": [{ "id": section, "tiles": [
        { "id": shared[0], "x": 0, "y": 0, "width": 1, "height": null },
        { "id": shared[1], "x": 1, "y": 0, "width": 1, "height": null }] }] });
    app.json("PUT", &format!("/api/boards/{board}/layout"), admin_layout, Some(&c))
        .await;

    let view = json_body(app.get("/api/dashboard", Some(&lea)).await).await;
    assert_eq!(view["boards"][0]["sections"][0]["editable"], false);
    let refused = [
        app.delete(&format!("/api/tiles/{}", shared[0]), &lea).await,
        app.delete(&format!("/api/sections/{section}"), &lea).await,
        app.json(
            "PATCH",
            &format!("/api/sections/{section}"),
            json!({ "name": "X" }),
            Some(&lea),
        )
        .await,
        app.post(
            "/api/tiles",
            json!({ "section_id": section, "name": "X", "url": "http://x" }),
            Some(&lea),
        )
        .await,
        app.post("/api/boards", json!({ "name": "X" }), Some(&lea)).await,
    ];
    for response in refused {
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    let d = json_body(
        app.post(
            "/api/sections",
            json!({ "board_id": board, "name": "Mes liens" }),
            Some(&lea),
        )
        .await,
    )
    .await;
    let mine = &d["boards"][0]["sections"][1];
    assert_eq!(
        (mine["name"].as_str(), mine["editable"].as_bool()),
        (Some("Mes liens"), Some(true))
    );
    let own_section = mine["id"].as_i64().unwrap();
    let link = json!({ "section_id": own_section, "name": "Banque", "url": "https://banque.example/", "status": true,
        "probe_url": "http://10.0.0.1/", "app_id": "unraid", "integration": { "fields": { "api_key": "k" }, "widgets": ["containers"] } });
    let d = json_body(app.post("/api/tiles", link, Some(&lea)).await).await;
    let own_tile = &d["boards"][0]["sections"][1]["tiles"][0];
    assert_eq!(
        (own_tile["name"].as_str(), own_tile["status"].as_bool()),
        (Some("Banque"), Some(false))
    );
    let own_tile = own_tile["id"].as_i64().unwrap();
    let admin_view = json_body(app.get("/api/dashboard", Some(&c)).await).await;
    assert_eq!(
        names(&admin_view),
        ["Plex", "Sonarr"],
        "les sections d'un utilisateur restent à lui"
    );
    assert_eq!(
        names(&json_body(app.get("/api/dashboard", Some(&bob)).await).await),
        ["Plex", "Sonarr"]
    );
    let config = String::from_utf8(body_bytes(app.get("/api/config", Some(&c)).await).await).unwrap();
    assert!(!config.contains("Banque"));

    let mixed = json!({ "columns": 3, "sections": [
        { "id": own_section, "tiles": [{ "id": own_tile, "x": 2, "y": 0, "width": 1, "height": null }] },
        { "id": section, "tiles": [
            { "id": shared[1], "x": 0, "y": 0, "width": 2, "height": null },
            { "id": shared[0], "x": 2, "y": 0, "width": 1, "height": null, "icon_slot": 3 }] }] });
    let d = json_body(
        app.json("PUT", &format!("/api/boards/{board}/layout"), mixed, Some(&lea))
            .await,
    )
    .await;
    assert_eq!(d["boards"][0]["columns"], 3);
    assert_eq!(d["boards"][0]["sections"][0]["id"], own_section);
    let plex = &d["boards"][0]["sections"][1]["tiles"][0];
    assert_eq!((plex["x"].as_i64(), plex["icon_slot"].as_i64()), (Some(2), Some(3)));
    let admin_view = json_body(app.get("/api/dashboard", Some(&c)).await).await;
    assert_eq!(
        admin_view["boards"][0]["columns"], 4,
        "la disposition partagée ne bouge pas"
    );
    let tiles = &admin_view["boards"][0]["sections"][0]["tiles"];
    assert_eq!(
        (tiles[0]["x"].as_i64(), tiles[0]["icon_slot"].as_i64()),
        (Some(0), None)
    );
    let bob_view = json_body(app.get("/api/dashboard", Some(&bob)).await).await;
    assert_eq!(bob_view["boards"][0]["columns"], 4);

    let stolen = json!({ "sections": [
        { "id": own_section, "tiles": [{ "id": own_tile, "x": 0, "y": 0, "width": 1, "height": null },
            { "id": shared[0], "x": 1, "y": 0, "width": 1, "height": null }] },
        { "id": section, "tiles": [{ "id": shared[1], "x": 0, "y": 0, "width": 1, "height": null }] }] });
    let response = app
        .json("PUT", &format!("/api/boards/{board}/layout"), stolen, Some(&lea))
        .await;
    assert_eq!(json_body(response).await["error"], "shared_item");
    let back = json!({ "sections": [{ "id": section, "tiles": [
        { "id": shared[0], "x": 0, "y": 0, "width": 1, "height": null },
        { "id": shared[1], "x": 1, "y": 0, "width": 1, "height": null }] }] });
    assert_eq!(
        app.json("PUT", &format!("/api/boards/{board}/layout"), back, Some(&c))
            .await
            .status(),
        StatusCode::OK,
        "l'administrateur ne voit ni n'envoie les sections des utilisateurs"
    );

    let users = json_body(app.get("/api/users", Some(&c)).await).await;
    let group = |name: &str| {
        users["groups"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["name"] == name)
            .unwrap()
            .clone()
    };
    let lea_group = group("lea");
    let lea_id = lea_group["owner_id"].as_i64().unwrap();
    let removed = app.delete(&format!("/api/groups/{}", lea_group["id"]), &c).await;
    assert_eq!(json_body(removed).await["error"], "group_personal");
    let bob_id = group("bob")["owner_id"].as_i64().unwrap();
    let share = json!({ "display_name": "bob", "is_admin": false, "disabled": false, "groups": [lea_group["id"]] });
    app.json("PATCH", &format!("/api/users/{bob_id}"), share, Some(&c))
        .await;
    let bob_view = json_body(app.get("/api/dashboard", Some(&bob)).await).await;
    assert_eq!(names(&bob_view), ["Plex", "Sonarr", "Banque"]);
    assert_eq!(bob_view["boards"][0]["sections"][1]["editable"], false);
    let bob_groups = &json_body(app.get("/api/users", Some(&c)).await).await["users"];
    let bob_row = bob_groups
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["username"] == "bob")
        .unwrap();
    assert_eq!(
        bob_row["groups"].as_array().unwrap().len(),
        2,
        "son groupe personnel reste"
    );

    app.delete(&format!("/api/users/{lea_id}"), &c).await;
    assert_eq!(
        names(&json_body(app.get("/api/dashboard", Some(&bob)).await).await),
        ["Plex", "Sonarr"]
    );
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

/// Fausse app locale : compte les requêtes reçues pour vérifier ce qu'Horizon envoie, et quand il s'arrête.
async fn fake_app(router: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("http://{address}/")
}

async fn first_section(app: &TestApp, cookie: &str) -> i64 {
    let d = json_body(app.get("/api/dashboard", Some(cookie)).await).await;
    let board = d["boards"][0]["id"].as_i64().unwrap();
    let d = json_body(
        app.post("/api/sections", json!({ "board_id": board }), Some(cookie))
            .await,
    )
    .await;
    d["boards"][0]["sections"][0]["id"].as_i64().unwrap()
}

#[tokio::test]
async fn app_status_and_widgets_keep_keys_on_the_server() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::http::HeaderMap;
    use axum::routing::get;

    let api_calls = Arc::new(AtomicUsize::new(0));
    let calls = Arc::clone(&api_calls);
    let sonarr = axum::Router::new()
        .route("/ping", get(|| async { "OK" }))
        .route(
            "/api/v3/queue",
            get(move |headers: HeaderMap| {
                calls.fetch_add(1, Ordering::SeqCst);
                async move {
                    if headers.get("x-api-key").is_some_and(|k| k == "cle-secrete") {
                        Ok(axum::Json(json!({ "totalRecords": 3, "records": [] })))
                    } else {
                        Err(StatusCode::UNAUTHORIZED)
                    }
                }
            }),
        )
        .route(
            "/api/v3/health",
            get(|| async { axum::Json(json!([{ "type": "warning" }])) }),
        );
    let url = fake_app(sonarr).await;

    let app = TestApp::new("/");
    let c = app.admin().await;
    let section = first_section(&app, &c).await;
    let tile = |key: &str| {
        json!({ "section_id": section, "name": "Sonarr", "url": url, "app_id": "sonarr", "visibility": "public",
            "integration": { "fields": { "api_key": key }, "widgets": ["queue", "health"] } })
    };
    let response = app.post("/api/tiles", tile("cle-secrete"), Some(&c)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let raw = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    assert!(!String::from_utf8_lossy(&raw).contains("cle-secrete"));
    let d: Value = serde_json::from_slice(&raw).unwrap();
    let saved = &d["boards"][0]["sections"][0]["tiles"][0];
    let id = saved["id"].as_i64().unwrap();
    assert_eq!(saved["status"], true);
    assert_eq!(saved["integration"]["widgets"], json!(["queue", "health"]));
    assert_eq!(saved["integration"]["fields"], json!({}));

    let live = json_body(app.get("/api/live", Some(&c)).await).await;
    let tile_live = &live["tiles"][id.to_string()];
    assert_eq!(tile_live["status"]["state"], "up");
    assert_eq!(tile_live["widgets"][0]["stats"][0]["value"], 3.0);
    assert_eq!(tile_live["widgets"][1]["stats"][0]["tone"], "warn");

    app.json("PUT", "/api/guest-access", json!({ "enabled": true }), Some(&c))
        .await;
    let guest = json_body(app.get("/api/dashboard", None).await).await;
    let guest_tile = &guest["boards"][0]["sections"][0]["tiles"][0];
    assert!(guest_tile.get("integration").is_none() && guest_tile.get("probe_url").is_none());
    let guest_live = json_body(app.get("/api/live", None).await).await;
    assert_eq!(
        guest_live["tiles"][id.to_string()]["widgets"][0]["stats"][0]["value"],
        3.0
    );

    let path = format!("/api/tiles/{id}");
    assert_eq!(
        app.json("PATCH", &path, tile(""), Some(&c)).await.status(),
        StatusCode::OK
    );
    let live = json_body(app.get("/api/live", Some(&c)).await).await;
    assert_eq!(
        live["tiles"][id.to_string()]["widgets"][0]["stats"][0]["value"],
        3.0,
        "clé conservée"
    );

    app.json("PATCH", &path, tile("mauvaise"), Some(&c)).await;
    let live = json_body(app.get("/api/live", Some(&c)).await).await;
    assert_eq!(
        live["tiles"][id.to_string()]["widgets"][0]["error"]["error"],
        "auth_failed"
    );
    assert_eq!(
        live["tiles"][id.to_string()]["widgets"][1]["error"]["error"],
        "auth_failed"
    );
    let before = api_calls.load(Ordering::SeqCst);
    json_body(app.get("/api/live", Some(&c)).await).await;
    assert_eq!(api_calls.load(Ordering::SeqCst), before, "plus d'appel après un refus");

    let no_widget = json!({ "section_id": section, "name": "S", "url": url, "app_id": "sonarr",
        "integration": { "fields": { "api_key": "x" }, "widgets": [] } });
    let response = app.post("/api/tiles", no_widget, Some(&c)).await;
    assert_eq!(json_body(response).await["error"], "widgets_required");
    let custom = json!({ "section_id": section, "name": "Lien", "url": "http://x",
        "integration": { "fields": {}, "widgets": ["queue"] } });
    let response = app.post("/api/tiles", custom, Some(&c)).await;
    assert_eq!(json_body(response).await["error"], "integration_unavailable");
}

#[tokio::test]
async fn github_widgets_send_the_token_and_api_version() {
    use axum::http::HeaderMap;
    use axum::routing::get;

    let authorized = |h: &HeaderMap| {
        h.get("authorization").is_some_and(|v| v == "Bearer jeton-github")
            && h.get("x-github-api-version").is_some_and(|v| v == "2022-11-28")
    };
    let github = axum::Router::new()
        .route(
            "/notifications",
            get(move |h: HeaderMap| async move {
                if authorized(&h) {
                    Ok(axum::Json(json!([{ "id": "1" }, { "id": "2" }, { "id": "3" }])))
                } else {
                    Err(StatusCode::UNAUTHORIZED)
                }
            }),
        )
        .route(
            "/repos/octocat/hello-world/actions/runs",
            get(|| async {
                axum::Json(json!({ "workflow_runs": [
                    { "status": "completed", "conclusion": "success", "head_branch": "main" }] }))
            }),
        );
    let url = fake_app(github).await;

    let app = TestApp::new("/");
    let c = app.admin().await;
    let section = first_section(&app, &c).await;
    let tile = json!({ "section_id": section, "name": "GitHub", "url": url, "app_id": "github",
        "integration": { "fields": { "api_key": "jeton-github", "repository": "octocat/hello-world" },
            "widgets": ["notifications", "workflow"] } });
    let d = json_body(app.post("/api/tiles", tile, Some(&c)).await).await;
    let id = d["boards"][0]["sections"][0]["tiles"][0]["id"].as_i64().unwrap();
    let live = json_body(app.get("/api/live", Some(&c)).await).await;
    let widgets = &live["tiles"][id.to_string()]["widgets"];
    assert_eq!(widgets[0]["stats"][0]["value"], 3.0);
    assert_eq!(widgets[1]["stats"][0]["value"]["fr"], "réussie");
    assert_eq!(widgets[1]["stats"][0]["tone"], "good");
}

#[tokio::test]
async fn session_apps_log_in_once_and_status_reports_failures() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::http::HeaderMap;
    use axum::routing::{get, post};

    let logins = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&logins);
    let authorized = |headers: &HeaderMap| headers.get("x-ftl-sid").is_some_and(|s| s == "sid-1");
    let pihole = axum::Router::new()
        .route(
            "/api/auth",
            post(move |axum::Json(body): axum::Json<Value>| {
                counter.fetch_add(1, Ordering::SeqCst);
                async move {
                    if body["password"] == "mot\"de{passe}" {
                        Ok(axum::Json(json!({ "session": { "valid": true, "sid": "sid-1" } })))
                    } else {
                        Err(StatusCode::UNAUTHORIZED)
                    }
                }
            }),
        )
        .route(
            "/api/stats/summary",
            get(move |h: HeaderMap| async move {
                if !authorized(&h) {
                    return Err(StatusCode::UNAUTHORIZED);
                }
                Ok(axum::Json(
                    json!({ "queries": { "total": 10, "blocked": 2, "percent_blocked": 20.0 } }),
                ))
            }),
        )
        .route(
            "/api/dns/blocking",
            get(move |h: HeaderMap| async move {
                if !authorized(&h) {
                    return Err(StatusCode::UNAUTHORIZED);
                }
                Ok(axum::Json(json!({ "blocking": "enabled" })))
            }),
        )
        .route(
            "/api/stats/top_domains",
            get(|| async { axum::Json(json!({ "domains": [{ "domain": "ads.example", "count": 4 }] })) }),
        );
    let url = fake_app(pihole).await;

    let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let closed_url = format!("http://{}/", closed.local_addr().unwrap());
    drop(closed);

    let app = TestApp::new("/");
    let c = app.admin().await;
    let section = first_section(&app, &c).await;
    let pihole_tile = json!({ "section_id": section, "name": "Pi-hole", "url": format!("{url}admin/"),
        "app_id": "pihole", "integration": { "fields": { "app_password": "mot\"de{passe}" },
        "widgets": ["summary", "top_blocked"] } });
    assert_eq!(
        app.post("/api/tiles", pihole_tile, Some(&c)).await.status(),
        StatusCode::OK
    );
    let down = json!({ "section_id": section, "name": "Éteint", "url": closed_url, "status": true });
    let d = json_body(app.post("/api/tiles", down, Some(&c)).await).await;
    let tiles = &d["boards"][0]["sections"][0]["tiles"];
    let (pihole_id, down_id) = (tiles[0]["id"].as_i64().unwrap(), tiles[1]["id"].as_i64().unwrap());

    let live = json_body(app.get("/api/live", Some(&c)).await).await;
    let widgets = &live["tiles"][pihole_id.to_string()]["widgets"];
    assert_eq!(widgets[0]["stats"][1]["value"], 20.0);
    assert_eq!(widgets[1]["stats"][0]["value"], "ads.example");
    assert_eq!(live["tiles"][pihole_id.to_string()]["status"]["state"], "up");
    assert_eq!(logins.load(Ordering::SeqCst), 1);
    assert_eq!(live["tiles"][down_id.to_string()]["status"]["state"], "down");
    assert_eq!(live["tiles"][down_id.to_string()]["status"]["error"], "unreachable");
}

#[tokio::test]
async fn rpc_download_clients_handshake_and_cookie_session() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::http::HeaderMap;
    use axum::response::IntoResponse;
    use axum::routing::{get, post};

    let transmission = axum::Router::new().route(
        "/transmission/rpc",
        post(|headers: HeaderMap, axum::Json(body): axum::Json<Value>| async move {
            // « admin:secret » en Basic.
            if headers
                .get(header::AUTHORIZATION)
                .is_none_or(|a| a != "Basic YWRtaW46c2VjcmV0")
            {
                return StatusCode::UNAUTHORIZED.into_response();
            }
            if headers.get("x-transmission-session-id").is_none_or(|id| id != "csrf-1") {
                return (StatusCode::CONFLICT, [("X-Transmission-Session-Id", "csrf-1")]).into_response();
            }
            assert_eq!(body, json!({ "method": "session-stats" }));
            axum::Json(
                json!({ "result": "success", "arguments": { "downloadSpeed": 100, "uploadSpeed": 50,
                "activeTorrentCount": 2, "pausedTorrentCount": 0, "torrentCount": 5 } }),
            )
            .into_response()
        }),
    );
    let logins = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&logins);
    let deluge = axum::Router::new().route("/", get(|| async { "Deluge" })).route(
        "/json",
        post(move |headers: HeaderMap, axum::Json(body): axum::Json<Value>| {
            let counter = Arc::clone(&counter);
            async move {
                if body["method"] == "auth.login" {
                    counter.fetch_add(1, Ordering::SeqCst);
                    let ok = json!({ "result": body["params"][0] == "mot\"passe", "error": null, "id": 1 });
                    if ok["result"] == true {
                        return ([(header::SET_COOKIE, "_session_id=s1234; Path=/")], axum::Json(ok)).into_response();
                    }
                    return axum::Json(ok).into_response();
                }
                if headers.get(header::COOKIE).is_none_or(|c| c != "_session_id=s1234") {
                    let denied =
                        json!({ "result": null, "error": { "message": "Not authenticated", "code": 1 }, "id": 1 });
                    return axum::Json(denied).into_response();
                }
                axum::Json(json!({ "id": 1, "error": null, "result": { "connected": true,
                    "stats": { "download_rate": 10, "upload_rate": 20 },
                    "filters": { "state": [["All", 3], ["Downloading", 1], ["Seeding", 2]] } } }))
                .into_response()
            }
        }),
    );
    let (transmission_url, deluge_url) = (fake_app(transmission).await, fake_app(deluge).await);

    let app = TestApp::new("/");
    let c = app.admin().await;
    let section = first_section(&app, &c).await;
    let tiles = [
        json!({ "section_id": section, "name": "Transmission", "url": format!("{transmission_url}transmission/web/"),
            "app_id": "transmission", "integration": { "fields": { "username": "admin", "password": "secret" },
            "widgets": ["transfer", "torrents"] } }),
        json!({ "section_id": section, "name": "Deluge", "url": deluge_url, "app_id": "deluge",
            "integration": { "fields": { "password": "mot\"passe" }, "widgets": ["transfer", "torrents"] } }),
        json!({ "section_id": section, "name": "Deluge refusé", "url": deluge_url, "app_id": "deluge",
            "integration": { "fields": { "password": "faux" }, "widgets": ["transfer"] } }),
    ];
    for tile in tiles {
        assert_eq!(app.post("/api/tiles", tile, Some(&c)).await.status(), StatusCode::OK);
    }
    let d = json_body(app.get("/api/dashboard", Some(&c)).await).await;
    let ids: Vec<String> = d["boards"][0]["sections"][0]["tiles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].to_string())
        .collect();

    let live = json_body(app.get("/api/live", Some(&c)).await).await;
    let widgets = |i: usize| live["tiles"][&ids[i]]["widgets"].clone();
    assert_eq!(widgets(0)[0]["stats"][0]["value"], 100.0);
    assert_eq!(widgets(0)[1]["stats"][2]["value"], 5.0);
    assert_eq!(widgets(1)[0]["stats"][1]["value"], 20.0);
    assert_eq!(widgets(1)[1]["stats"][1]["value"], 2.0);
    assert_eq!(widgets(2)[0]["error"]["error"], "auth_failed");
    assert_eq!(logins.load(Ordering::SeqCst), 2);
    assert_eq!(live["next_ms"], 10_000, "débits affichés : la page revient vite");
}

#[tokio::test]
async fn truenas_reads_over_one_websocket_session() {
    use std::sync::Mutex;

    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::handshake::server::{Request as WsRequest, Response as WsResponse};

    let rcgen::CertifiedKey { cert, signing_key } =
        rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_owned()]).unwrap();
    let key = rustls::pki_types::PrivateKeyDer::Pkcs8(signing_key.serialize_der().into());
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let tls = rustls::ServerConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.der().clone()], key)
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(tls));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let paths = Arc::new(Mutex::new(Vec::<String>::new()));
    let calls = Arc::new(Mutex::new(Vec::<String>::new()));
    let writes = Arc::new(Mutex::new(Vec::<(String, String, Value)>::new()));
    let plex_running = Arc::new(Mutex::new(true));
    let (seen_paths, seen_calls, seen_writes, plex) = (
        Arc::clone(&paths),
        Arc::clone(&calls),
        Arc::clone(&writes),
        Arc::clone(&plex_running),
    );
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let (acceptor, paths, calls, writes, plex) = (
                acceptor.clone(),
                Arc::clone(&seen_paths),
                Arc::clone(&seen_calls),
                Arc::clone(&seen_writes),
                Arc::clone(&plex),
            );
            tokio::spawn(async move {
                let Ok(tls) = acceptor.accept(tcp).await else { return };
                let record = |request: &WsRequest, response: WsResponse| {
                    paths.lock().unwrap().push(request.uri().path().to_owned());
                    Ok(response)
                };
                let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(tls, record).await else {
                    return;
                };
                let mut user: Option<String> = None;
                let denied = json!({ "code": -32001, "message": "Method call error",
                    "data": { "errname": "EACCES", "reason": "Not authorized" } });
                while let Some(Ok(Message::Text(text))) = ws.next().await {
                    let call: Value = serde_json::from_str(&text).unwrap();
                    let method = call["method"].as_str().unwrap().to_owned();
                    calls.lock().unwrap().push(method.clone());
                    let outcome = match method.as_str() {
                        "auth.login_ex" => {
                            let p = &call["params"][0];
                            let known = [("horizon", "1-clé"), ("horizon-actions", "2-actions")];
                            user = known
                                .iter()
                                .find(|(u, k)| {
                                    p["mechanism"] == "API_KEY_PLAIN" && p["username"] == *u && p["api_key"] == *k
                                })
                                .map(|(u, _)| (*u).to_owned());
                            Ok(json!({ "response_type": if user.is_some() { "SUCCESS" } else { "AUTH_ERR" } }))
                        }
                        _ if user.is_none() => Err(denied.clone()),
                        "pool.query" => {
                            Ok(json!([{ "name": "tank", "healthy": true, "size": 1000, "allocated": 250 }]))
                        }
                        "alert.list" => Ok(json!([{ "level": "WARNING", "dismissed": false }])),
                        "app.query" => {
                            let state = if *plex.lock().unwrap() { "RUNNING" } else { "STOPPED" };
                            Ok(json!([{ "name": "plex", "state": state, "upgrade_available": false }]))
                        }
                        "app.stop" => {
                            let who = user.clone().unwrap();
                            writes
                                .lock()
                                .unwrap()
                                .push((who.clone(), method.clone(), call["params"].clone()));
                            if who == "horizon-actions" {
                                *plex.lock().unwrap() = false;
                                Ok(json!(42))
                            } else {
                                Err(denied.clone())
                            }
                        }
                        _ => Err(json!({ "code": -32601, "message": "Method not found" })),
                    };
                    let notification = json!({ "jsonrpc": "2.0", "method": "collection_update", "params": {} });
                    ws.send(Message::text(notification.to_string())).await.unwrap();
                    let reply = match outcome {
                        Ok(result) => json!({ "jsonrpc": "2.0", "id": call["id"], "result": result }),
                        Err(error) => json!({ "jsonrpc": "2.0", "id": call["id"], "error": error }),
                    };
                    ws.send(Message::text(reply.to_string())).await.unwrap();
                }
            });
        }
    });

    let app = TestApp::new("/");
    let c = app.admin().await;
    let section = first_section(&app, &c).await;
    let tile = |name: &str, scheme: &str, key: &str| {
        json!({ "section_id": section, "name": name, "url": format!("{scheme}://127.0.0.1:{port}/"), "app_id": "truenas",
            "integration": { "fields": { "username": "horizon", "api_key": key }, "self_signed": true,
            "widgets": ["pools", "alerts", "apps"] } })
    };
    for t in [
        tile("A", "https", "1-clé"),
        tile("B", "https", "faux"),
        tile("C", "http", "1-clé"),
    ] {
        assert_eq!(app.post("/api/tiles", t, Some(&c)).await.status(), StatusCode::OK);
    }
    let d = json_body(app.get("/api/dashboard", Some(&c)).await).await;
    let ids: Vec<String> = d["boards"][0]["sections"][0]["tiles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].to_string())
        .collect();

    let live = json_body(app.get("/api/live", Some(&c)).await).await;
    let widgets = |i: usize| live["tiles"][&ids[i]]["widgets"].clone();
    assert_eq!(widgets(0)[0]["stats"][2]["value"], 25.0);
    assert_eq!(widgets(0)[1]["stats"][0]["value"], 1.0);
    assert_eq!(widgets(0)[2]["stats"][0]["value"], 1.0);
    assert_eq!(live["next_ms"], 30_000, "aucun widget rapide");
    assert_eq!(widgets(1)[0]["error"]["error"], "auth_failed");
    assert_eq!(widgets(2)[0]["error"]["error"], "https_required");
    assert_eq!(
        *paths.lock().unwrap(),
        ["/api/current", "/api/current"],
        "une connexion par tuile en https, aucune en http"
    );
    let mut seen = calls.lock().unwrap().clone();
    seen.sort();
    assert_eq!(
        seen,
        [
            "alert.list",
            "app.query",
            "auth.login_ex",
            "auth.login_ex",
            "pool.query"
        ]
    );

    let with_actions = |name: &str, action_key: &str| {
        json!({ "section_id": section, "name": name, "url": format!("https://127.0.0.1:{port}/"), "app_id": "truenas",
            "integration": { "fields": { "username": "horizon", "api_key": "1-clé",
            "action_username": "horizon-actions", "action_api_key": action_key }, "self_signed": true,
            "widgets": ["apps"], "actions": ["app_power"] } })
    };
    let mut ids = Vec::new();
    for t in [with_actions("D", ""), with_actions("E", "2-actions")] {
        let d = json_body(app.post("/api/tiles", t, Some(&c)).await).await;
        let tiles = d["boards"][0]["sections"][0]["tiles"].as_array().unwrap().clone();
        ids.push(tiles.last().unwrap()["id"].as_i64().unwrap());
    }
    let list = json_body(app.get(&format!("/api/tiles/{}/lists/apps", ids[1]), Some(&c)).await).await;
    assert_eq!(list["items"][0]["ops"][0]["op"], "stop");
    let stop = json!({ "op": "stop", "target": "plex" });
    let refused = app
        .post(
            &format!("/api/tiles/{}/actions/app_power", ids[0]),
            stop.clone(),
            Some(&c),
        )
        .await;
    assert_eq!(
        json_body(refused).await["error"],
        "auth_failed",
        "la clé de lecture ne peut pas agir"
    );
    let stopped = json_body(
        app.post(&format!("/api/tiles/{}/actions/app_power", ids[1]), stop, Some(&c))
            .await,
    )
    .await;
    assert_eq!(stopped["list"]["items"][0]["state"], "stopped");
    assert_eq!(
        *writes.lock().unwrap(),
        [
            ("horizon".to_owned(), "app.stop".to_owned(), json!(["plex"])),
            ("horizon-actions".to_owned(), "app.stop".to_owned(), json!(["plex"])),
        ]
    );
}

#[tokio::test]
async fn commands_and_simple_toggles_run_from_the_tile() {
    use std::sync::Mutex;

    use axum::routing::{get, post};

    let calls = Arc::new(Mutex::new(Vec::<Value>::new()));
    let paused = Arc::new(Mutex::new(false));
    let (record, state, read) = (Arc::clone(&calls), Arc::clone(&paused), Arc::clone(&paused));
    let slow = Arc::new(Mutex::new(Vec::<String>::new()));
    let (set_slow, read_slow) = (Arc::clone(&slow), Arc::clone(&slow));
    let fake = axum::Router::new()
        .route(
            "/api/v1/command",
            post(move |axum::Json(body): axum::Json<Value>| async move {
                record.lock().unwrap().push(body);
                (
                    StatusCode::CREATED,
                    axum::Json(json!({ "id": 7, "name": "MissingAlbumSearch" })),
                )
            }),
        )
        .route(
            "/jsonrpc/status",
            get(move || async move {
                let paused = *read.lock().unwrap();
                axum::Json(json!({ "version": "1.1", "result": { "DownloadPaused": paused } }))
            }),
        )
        .route(
            "/jsonrpc",
            post(move |axum::Json(body): axum::Json<Value>| async move {
                *state.lock().unwrap() = body["method"] == "pausedownload";
                axum::Json(json!({ "version": "1.1", "result": true }))
            }),
        )
        .route(
            "/api/v2/transfer/info",
            get(|| async { axum::Json(json!({ "dl_info_speed": 0, "up_info_speed": 0 })) }),
        )
        .route(
            "/api/v2/transfer/speedLimitsMode",
            get(move || async move { if read_slow.lock().unwrap().is_empty() { "0" } else { "1" } }),
        )
        .route(
            "/api/v2/transfer/setSpeedLimitsMode",
            post(move |headers: axum::http::HeaderMap, body: String| async move {
                let kind = headers
                    .get("content-type")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default();
                let auth = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default();
                set_slow.lock().unwrap().push(format!("{kind} {auth} {body}"));
            }),
        );
    let url = fake_app(fake).await;

    let app = TestApp::new("/");
    let c = app.admin().await;
    let section = first_section(&app, &c).await;
    let tiles = [
        json!({ "section_id": section, "name": "Lidarr", "url": url, "app_id": "lidarr",
            "integration": { "fields": { "api_key": "k" }, "widgets": ["health"], "actions": ["search_missing"] } }),
        json!({ "section_id": section, "name": "NZBGet", "url": url, "app_id": "nzbget",
            "integration": { "fields": { "username": "u", "password": "p" }, "widgets": ["queue"], "actions": ["pause_resume"] } }),
        json!({ "section_id": section, "name": "qBittorrent", "url": url, "app_id": "qbittorrent",
            "integration": { "fields": { "api_key": "k" }, "widgets": ["transfer"], "actions": ["alt_speed"] } }),
    ];
    for tile in tiles {
        assert_eq!(app.post("/api/tiles", tile, Some(&c)).await.status(), StatusCode::OK);
    }
    let d = json_body(app.get("/api/dashboard", Some(&c)).await).await;
    let ids: Vec<i64> = d["boards"][0]["sections"][0]["tiles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_i64().unwrap())
        .collect();
    let (lidarr, nzbget, qbittorrent) = (ids[0], ids[1], ids[2]);

    let search = format!("/api/tiles/{lidarr}/actions/search_missing");
    assert_eq!(app.post(&search, json!({}), Some(&c)).await.status(), StatusCode::OK);
    let again = app.post(&search, json!({}), Some(&c)).await;
    assert_eq!(again.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(json_body(again).await["error"], "command_recent");
    assert_eq!(*calls.lock().unwrap(), [json!({ "name": "MissingAlbumSearch" })]);

    let live = json_body(app.get("/api/live", Some(&c)).await).await;
    let toggle = &live["tiles"][nzbget.to_string()]["toggles"][0];
    assert_eq!((&toggle["on"], toggle.get("timed")), (&json!(true), None));
    let pause = format!("/api/tiles/{nzbget}/actions/pause_resume");
    let paused_now = json_body(
        app.post(&pause, json!({ "on": false, "duration_s": 1800 }), Some(&c))
            .await,
    )
    .await;
    assert_eq!(paused_now["toggle"]["on"], false);
    assert!(*paused.lock().unwrap());

    let turtle = format!("/api/tiles/{qbittorrent}/actions/alt_speed");
    let turtle_on = json_body(app.post(&turtle, json!({ "on": false }), Some(&c)).await).await;
    assert_eq!(turtle_on["toggle"]["on"], false);
    assert_eq!(
        *slow.lock().unwrap(),
        ["application/x-www-form-urlencoded Bearer k mode=1"],
        "qBittorrent refuse un corps JSON"
    );

    let log = json_body(app.get(&format!("/api/tiles/{lidarr}/actions"), Some(&c)).await).await;
    let ops: Vec<(&str, &Value)> = log
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (e["op"].as_str().unwrap(), &e["error"]))
        .collect();
    assert_eq!(
        ops,
        [
            ("search_missing", &json!("command_recent")),
            ("search_missing", &Value::Null)
        ]
    );
    let log = json_body(app.get(&format!("/api/tiles/{nzbget}/actions"), Some(&c)).await).await;
    assert_eq!(log[0]["op"], "pause", "pas de durée pour un simple interrupteur");
}

#[tokio::test]
async fn weather_place_belongs_to_each_account() {
    let app = TestApp::new("/");
    let c = app.admin().await;
    let mut appearance = json_body(app.get("/api/dashboard", Some(&c)).await).await["appearance"].clone();
    appearance["show_resources"] = json!(true);
    let d = json_body(app.json("PUT", "/api/appearance", appearance, Some(&c)).await).await;
    assert_eq!(d["appearance"]["show_resources"], true);
    assert!(d["appearance"].get("weather").is_none());

    let lea = invite(&app, &c, "lea", "motdepasse2").await;
    let mut me = json!({ "display_name": "lea", "prefs": { "theme": "auto", "language": "auto" } });
    me["prefs"]["weather"] = json!({ "name": " Rennes ", "latitude": 48.11, "longitude": -1.68 });
    let session = json_body(app.json("PATCH", "/api/me", me.clone(), Some(&lea)).await).await;
    assert_eq!(session["user"]["prefs"]["weather"]["name"], "Rennes");
    let admin = json_body(app.get("/api/session", Some(&c)).await).await;
    assert!(
        admin["user"]["prefs"]["weather"].is_null(),
        "le lieu de lea ne change pas celui des autres"
    );

    me["prefs"]["weather"]["latitude"] = json!(120);
    let response = app.json("PATCH", "/api/me", me, Some(&lea)).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn pihole_blocking_can_be_paused_from_the_tile() {
    use std::sync::Mutex;

    use axum::routing::{get, post};

    let posted: Arc<Mutex<Vec<Value>>> = Arc::default();
    let record = Arc::clone(&posted);
    let blocking = Arc::new(Mutex::new(json!({ "blocking": "enabled", "timer": null })));
    let (read_state, write_state) = (Arc::clone(&blocking), Arc::clone(&blocking));
    let pihole = axum::Router::new()
        .route(
            "/api/auth",
            post(|| async { axum::Json(json!({ "session": { "sid": "s" } })) }),
        )
        .route(
            "/api/dns/blocking",
            get(move || {
                let state = read_state.lock().unwrap().clone();
                async move { axum::Json(state) }
            })
            .post(move |axum::Json(body): axum::Json<Value>| {
                record.lock().unwrap().push(body.clone());
                let enabled = body["blocking"] == true;
                *write_state.lock().unwrap() =
                    json!({ "blocking": if enabled { "enabled" } else { "disabled" }, "timer": body["timer"] });
                async { axum::Json(json!({ "ok": true })) }
            }),
        )
        .route(
            "/api/stats/summary",
            get(|| async { axum::Json(json!({ "queries": { "total": 1, "percent_blocked": 0.0 } })) }),
        );
    let url = fake_app(pihole).await;

    let app = TestApp::new("/");
    let c = app.admin().await;
    let section = first_section(&app, &c).await;
    let tile = json!({ "section_id": section, "name": "Pi-hole", "url": format!("{url}admin/"), "app_id": "pihole",
        "visibility": "public", "integration": { "fields": { "app_password": "x" }, "widgets": ["summary"],
        "actions": ["pause_blocking"] } });
    let d = json_body(app.post("/api/tiles", tile, Some(&c)).await).await;
    let id = d["boards"][0]["sections"][0]["tiles"][0]["id"].as_i64().unwrap();
    assert_eq!(
        d["boards"][0]["sections"][0]["tiles"][0]["integration"]["actions"],
        json!(["pause_blocking"])
    );

    let live = json_body(app.get("/api/live", Some(&c)).await).await;
    assert_eq!(live["tiles"][id.to_string()]["toggles"][0]["on"], true);
    app.json("PUT", "/api/guest-access", json!({ "enabled": true }), Some(&c))
        .await;
    let guest = json_body(app.get("/api/live", None).await).await;
    assert!(guest["tiles"][id.to_string()].get("toggles").is_none());
    let path = format!("/api/tiles/{id}/actions/pause_blocking");
    assert_eq!(
        app.post(&path, json!({ "on": false }), None).await.status(),
        StatusCode::UNAUTHORIZED
    );

    let bad = app
        .post(&path, json!({ "on": false, "duration_s": 999 }), Some(&c))
        .await;
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    let paused = json_body(
        app.post(&path, json!({ "on": false, "duration_s": 1800 }), Some(&c))
            .await,
    )
    .await;
    assert_eq!(paused["toggle"]["on"], false);
    assert!(paused["toggle"]["until_ms"].as_i64().unwrap() > 0);
    assert_eq!(
        *posted.lock().unwrap(),
        [json!({ "blocking": false, "timer": 1800 })],
        "999 s refusé avant Pi-hole"
    );
    let live = json_body(app.get("/api/live", Some(&c)).await).await;
    assert_eq!(
        live["tiles"][id.to_string()]["toggles"][0]["on"],
        false,
        "cache oublié après l'action"
    );

    let resumed = json_body(app.post(&path, json!({ "on": true }), Some(&c)).await).await;
    assert_eq!(resumed["toggle"]["on"], true);
    let other = app
        .post(&format!("/api/tiles/{id}/actions/container_power"), json!({}), Some(&c))
        .await;
    assert_eq!(json_body(other).await["error"], "action_disabled");

    let log = json_body(app.get(&format!("/api/tiles/{id}/actions"), Some(&c)).await).await;
    let ops: Vec<&str> = log
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["op"].as_str().unwrap())
        .collect();
    assert_eq!(ops, ["resume", "pause:1800", "pause:999"]);
    assert_eq!(log[0]["user"], "admin");
    assert_eq!(
        (&log[1]["error"], &log[2]["error"]),
        (&Value::Null, &json!("action_invalid"))
    );
}

#[tokio::test]
async fn unraid_containers_use_the_action_key_and_server_side_checks() {
    use std::sync::Mutex;

    use axum::http::HeaderMap;
    use axum::routing::post;

    #[derive(Default)]
    struct Fake {
        plex_running: bool,
        mutations: Vec<(String, String)>,
    }
    let fake = Arc::new(Mutex::new(Fake {
        plex_running: true,
        ..Fake::default()
    }));
    let shared = Arc::clone(&fake);
    let unraid = axum::Router::new().route(
        "/graphql",
        post(move |headers: HeaderMap, axum::Json(body): axum::Json<Value>| {
            let key = headers["x-api-key"].to_str().unwrap().to_owned();
            let query = body["query"].as_str().unwrap_or_default().to_owned();
            let mut fake = shared.lock().unwrap();
            let response = if query.starts_with("mutation") {
                fake.mutations
                    .push((key, body["variables"]["id"].as_str().unwrap().to_owned()));
                fake.plex_running = !query.contains("stop(");
                json!({ "data": { "docker": { "stop": { "id": "c:1" } } } })
            } else {
                let state = if fake.plex_running { "RUNNING" } else { "EXITED" };
                json!({ "data": { "docker": { "containers": [
                    { "id": "c:1", "names": ["/plex"], "state": state, "status": "Up 3 days" },
                    { "id": "c:2", "names": ["/sonarr"], "state": "EXITED", "status": "Exited" },
                ] } } })
            };
            async move { axum::Json(response) }
        }),
    );
    let url = fake_app(unraid).await;

    let app = TestApp::new("/");
    let c = app.admin().await;
    let section = first_section(&app, &c).await;
    let tile = json!({ "section_id": section, "name": "Unraid", "url": url, "app_id": "unraid",
        "integration": { "fields": { "api_key": "lecture", "action_key": "ecriture" }, "widgets": ["containers"],
        "actions": ["container_power"] } });
    let d = json_body(app.post("/api/tiles", tile, Some(&c)).await).await;
    let id = d["boards"][0]["sections"][0]["tiles"][0]["id"].as_i64().unwrap();

    let list = json_body(app.get(&format!("/api/tiles/{id}/lists/containers"), Some(&c)).await).await;
    assert_eq!(list["items"][0]["name"], "plex");
    assert_eq!(list["items"][0]["ops"][1]["op"], "stop");
    assert_eq!(list["items"][0]["ops"][1]["confirm"], true);

    let path = format!("/api/tiles/{id}/actions/container_power");
    let refused = app
        .post(&path, json!({ "op": "start", "target": "c:1" }), Some(&c))
        .await;
    assert_eq!(json_body(refused).await["error"], "action_not_allowed");
    let unknown = app
        .post(&path, json!({ "op": "stop", "target": "c:9" }), Some(&c))
        .await;
    assert_eq!(json_body(unknown).await["error"], "item_missing");
    let removal = app
        .post(&path, json!({ "op": "remove", "target": "c:2" }), Some(&c))
        .await;
    assert_eq!(json_body(removal).await["error"], "action_not_allowed");
    assert!(fake.lock().unwrap().mutations.is_empty());

    let stopped = json_body(
        app.post(&path, json!({ "op": "stop", "target": "c:1" }), Some(&c))
            .await,
    )
    .await;
    assert_eq!(stopped["list"]["items"][0]["state"], "stopped");
    assert_eq!(
        fake.lock().unwrap().mutations,
        [("ecriture".to_owned(), "c:1".to_owned())]
    );

    let favorites = format!("/api/tiles/{id}/favorites");
    let bad = app
        .json("PUT", &favorites, json!({ "favorites": ["inconnue:plex"] }), Some(&c))
        .await;
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    app.json("PUT", &favorites, json!({ "favorites": ["containers:plex"] }), Some(&c))
        .await;
    let live = json_body(app.get("/api/live", Some(&c)).await).await;
    let favorite = &live["tiles"][id.to_string()]["favorites"][0];
    assert_eq!(favorite["item"]["name"], "plex");
    assert_eq!(favorite["item"]["ops"][0]["op"], "start");
    let d = json_body(app.get("/api/dashboard", Some(&c)).await).await;
    assert_eq!(
        d["boards"][0]["sections"][0]["tiles"][0]["integration"]["favorites"],
        json!(["containers:plex"])
    );
}

#[tokio::test]
async fn unraid_container_updates_fall_back_on_older_versions() {
    use std::sync::Mutex;

    use axum::http::HeaderMap;
    use axum::routing::post;

    #[derive(Default)]
    struct Fake {
        recent: bool,
        updated: Vec<(String, String)>,
    }
    let fake = Arc::new(Mutex::new(Fake::default()));
    let shared = Arc::clone(&fake);
    let unraid = axum::Router::new().route(
        "/graphql",
        post(move |headers: HeaderMap, axum::Json(body): axum::Json<Value>| {
            let key = headers["x-api-key"].to_str().unwrap().to_owned();
            let query = body["query"].as_str().unwrap_or_default().to_owned();
            let mut fake = shared.lock().unwrap();
            let response = if query.contains("isUpdateAvailable") && !fake.recent {
                json!({ "errors": [{ "message": "Cannot query field \"isUpdateAvailable\" on type \"DockerContainer\"." }] })
            } else if query.contains("updateContainer") {
                fake.updated
                    .push((key, body["variables"]["id"].as_str().unwrap().to_owned()));
                json!({ "data": { "docker": { "updateContainer": { "id": "c:1" } } } })
            } else {
                let recent = fake.recent;
                json!({ "data": { "docker": { "containers": [
                    { "id": "c:1", "names": ["/plex"], "state": "RUNNING", "status": "Up", "isUpdateAvailable": recent },
                    { "id": "c:2", "names": ["/sonarr"], "state": "EXITED", "status": "Exited", "isUpdateAvailable": false },
                ] } } })
            };
            async move { axum::Json(response) }
        }),
    );
    let url = fake_app(unraid).await;

    let app = TestApp::new("/");
    let c = app.admin().await;
    let section = first_section(&app, &c).await;
    let tile = json!({ "section_id": section, "name": "Unraid", "url": url, "app_id": "unraid",
        "integration": { "fields": { "api_key": "lecture", "action_key": "ecriture" }, "widgets": ["containers"],
        "actions": ["container_update"] } });
    let d = json_body(app.post("/api/tiles", tile, Some(&c)).await).await;
    let id = d["boards"][0]["sections"][0]["tiles"][0]["id"].as_i64().unwrap();
    let list = format!("/api/tiles/{id}/lists/containers");
    let update = format!("/api/tiles/{id}/actions/container_update");

    let live = json_body(app.get("/api/live", Some(&c)).await).await;
    assert_eq!(
        live["tiles"][id.to_string()]["widgets"][0]["stats"][0]["value"],
        1.0,
        "version ancienne : la requête sans le champ récent prend le relais"
    );
    let old = json_body(app.get(&list, Some(&c)).await).await;
    assert_eq!(old["items"][0]["name"], "plex");
    assert!(old["items"][0].get("ops").is_none());
    let refused = app
        .post(&update, json!({ "op": "update", "target": "c:1" }), Some(&c))
        .await;
    assert_eq!(json_body(refused).await["error"], "action_not_allowed");

    fake.lock().unwrap().recent = true;
    let recent = json_body(app.get(&list, Some(&c)).await).await;
    assert_eq!(recent["items"][0]["update"], true);
    assert_eq!(recent["items"][0]["ops"][0]["op"], "update");
    assert!(recent["items"][1].get("ops").is_none());
    app.post(&update, json!({ "op": "update", "target": "c:1" }), Some(&c))
        .await;
    assert_eq!(
        fake.lock().unwrap().updated,
        [("ecriture".to_owned(), "c:1".to_owned())]
    );
}

#[tokio::test]
async fn beszel_signs_in_with_a_password_and_sends_the_raw_token() {
    use std::sync::Mutex;

    use axum::http::HeaderMap;
    use axum::routing::{get, post};

    let logins = Arc::new(Mutex::new(0));
    let counted = Arc::clone(&logins);
    // PocketBase traite un jeton inconnu en visiteur : listes vides, pas de 401.
    let signed_in = |headers: &HeaderMap| headers.get("authorization").is_some_and(|v| v == "jeton-1");
    let beszel = axum::Router::new()
        .route(
            "/api/collections/users/auth-with-password",
            post(move |axum::Json(body): axum::Json<Value>| {
                *counted.lock().unwrap() += 1;
                let ok = body["identity"] == "horizon@example.com" && body["password"] == "secret";
                async move {
                    if ok {
                        (StatusCode::OK, axum::Json(json!({ "token": "jeton-1", "record": {} })))
                    } else {
                        (StatusCode::BAD_REQUEST, axum::Json(json!({ "message": "Failed to authenticate." })))
                    }
                }
            }),
        )
        .route(
            "/api/collections/systems/records",
            get(move |headers: HeaderMap| async move {
                let items = if signed_in(&headers) {
                    json!([{ "status": "up", "info": { "cpu": 7.5, "mp": 41.0, "dp": 63.0 } }, { "status": "down", "info": {} }])
                } else {
                    json!([])
                };
                axum::Json(json!({ "page": 1, "items": items }))
            }),
        )
        .route(
            "/api/collections/alerts/records",
            get(move |headers: HeaderMap| async move {
                let total = if signed_in(&headers) { 1 } else { 0 };
                axum::Json(json!({ "page": 1, "totalItems": total, "items": [] }))
            }),
        );
    let url = fake_app(beszel).await;

    let app = TestApp::new("/");
    let c = app.admin().await;
    let section = first_section(&app, &c).await;
    let tile = json!({ "section_id": section, "name": "Beszel", "url": url, "app_id": "beszel",
        "integration": { "fields": { "email": "horizon@example.com", "password": "secret" }, "widgets": ["systems", "alerts"] } });
    let d = json_body(app.post("/api/tiles", tile, Some(&c)).await).await;
    let id = d["boards"][0]["sections"][0]["tiles"][0]["id"].as_i64().unwrap();

    let live = json_body(app.get("/api/live", Some(&c)).await).await;
    let widgets = &live["tiles"][id.to_string()]["widgets"];
    assert_eq!(widgets[0]["stats"][0]["value"], "1/2");
    assert_eq!(widgets[1]["stats"][0]["value"], 1.0);
    assert_eq!(*logins.lock().unwrap(), 1, "une seule connexion pour les deux widgets");
}

fn base32_decode(text: &str) -> Vec<u8> {
    let (mut out, mut buffer, mut bits) = (Vec::new(), 0u32, 0u32);
    for c in text.bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'2'..=b'7' => c - b'2' + 26,
            _ => panic!("base32 : {c}"),
        };
        buffer = (buffer << 5) | u32::from(value);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    out
}

fn totp_code(secret: &[u8], step_offset: i64) -> String {
    use horizon_server::totp::{STEP_MS, code_at};
    let step = horizon_server::db::now_ms() / STEP_MS + step_offset;
    format!("{:06}", code_at(secret, step))
}

#[tokio::test]
async fn totp_is_asked_after_the_password_and_recovery_codes_work_once() {
    let app = TestApp::new("/");
    let c = app.admin().await;
    let security = json_body(app.get("/api/me/security", Some(&c)).await).await;
    assert_eq!(security["totp"], false);

    let wrong = app
        .post("/api/me/totp/setup", json!({ "password": "pas le bon" }), Some(&c))
        .await;
    assert_eq!(wrong.status(), StatusCode::FORBIDDEN);
    let setup = json_body(
        app.post("/api/me/totp/setup", json!({ "password": "motdepasse" }), Some(&c))
            .await,
    )
    .await;
    assert!(
        setup["uri"]
            .as_str()
            .unwrap()
            .starts_with("otpauth://totp/Horizon:admin?secret=")
    );
    assert!(setup["qr_svg"].as_str().unwrap().contains("<svg"));
    let secret = base32_decode(setup["secret"].as_str().unwrap());
    let bad = app.post("/api/me/totp", json!({ "code": "000000" }), Some(&c)).await;
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    let enabled = json_body(
        app.post("/api/me/totp", json!({ "code": totp_code(&secret, 0) }), Some(&c))
            .await,
    )
    .await;
    let codes: Vec<String> = serde_json::from_value(enabled["recovery_codes"].clone()).unwrap();
    assert_eq!(codes.len(), 10);
    assert_eq!(enabled["security"]["totp"], true);
    assert_eq!(enabled["security"]["recovery_codes"], 10);
    let again = app
        .post("/api/me/totp/setup", json!({ "password": "motdepasse" }), Some(&c))
        .await;
    assert_eq!(again.status(), StatusCode::CONFLICT);

    let login = json!({ "username": "admin", "password": "motdepasse" });
    let step = app.post("/api/login", login.clone(), None).await;
    assert_eq!(step.status(), StatusCode::OK);
    assert!(
        step.headers().get(header::SET_COOKIE).is_none(),
        "pas de session avant le code"
    );
    let token = json_body(step).await["second_factor"]["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let replay = app
        .post(
            "/api/login/code",
            json!({ "token": token, "code": totp_code(&secret, 0) }),
            None,
        )
        .await;
    assert_eq!(
        replay.status(),
        StatusCode::UNAUTHORIZED,
        "un code déjà servi est refusé"
    );
    let ok = app
        .post(
            "/api/login/code",
            json!({ "token": token, "code": totp_code(&secret, 1) }),
            None,
        )
        .await;
    assert_eq!(ok.status(), StatusCode::OK);
    let cookie = session_cookie(&ok);
    let session = json_body(app.get("/api/session", Some(&cookie)).await).await;
    assert_eq!(session["user"]["username"], "admin");
    let used = app
        .post(
            "/api/login/code",
            json!({ "token": token, "code": totp_code(&secret, 1) }),
            None,
        )
        .await;
    assert_eq!(json_body(used).await["error"], "second_factor_expired");

    let token = json_body(app.post("/api/login", login.clone(), None).await).await["second_factor"]["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let recovery = codes[0].to_uppercase().replace('-', " ");
    let ok = app
        .post("/api/login/code", json!({ "token": token, "code": recovery }), None)
        .await;
    assert_eq!(ok.status(), StatusCode::OK);
    let security = json_body(app.get("/api/me/security", Some(&c)).await).await;
    assert_eq!(security["recovery_codes"], 9);
    let token = json_body(app.post("/api/login", login.clone(), None).await).await["second_factor"]["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let reused = app
        .post("/api/login/code", json!({ "token": token, "code": codes[0] }), None)
        .await;
    assert_eq!(reused.status(), StatusCode::UNAUTHORIZED);

    // Un lien de réinitialisation ne contourne pas le second facteur.
    let users = json_body(app.post("/api/users/1/link", json!({}), Some(&c)).await).await;
    let link = users["link"]["token"].as_str().unwrap();
    let reset = app
        .post(
            &format!("/api/invites/{link}"),
            json!({ "password": "nouveaumotdepasse" }),
            None,
        )
        .await;
    assert!(reset.headers().get(header::SET_COOKIE).is_none());
    let token = json_body(reset).await["second_factor"]["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let ok = app
        .post("/api/login/code", json!({ "token": token, "code": codes[1] }), None)
        .await;
    let c = session_cookie(&ok);
    let login = json!({ "username": "admin", "password": "nouveaumotdepasse" });

    let users = json_body(app.get("/api/users", Some(&c)).await).await;
    assert_eq!(users["users"][0]["two_factor"], true);
    let renewed = json_body(
        app.post(
            "/api/me/recovery-codes",
            json!({ "password": "nouveaumotdepasse" }),
            Some(&c),
        )
        .await,
    )
    .await;
    assert_eq!(renewed["security"]["recovery_codes"], 10);

    let off = app
        .json(
            "DELETE",
            "/api/me/totp",
            json!({ "password": "nouveaumotdepasse" }),
            Some(&c),
        )
        .await;
    assert_eq!(json_body(off).await["totp"], false);
    let direct = app.post("/api/login", login.clone(), None).await;
    assert!(direct.headers().get(header::SET_COOKIE).is_some());

    // Réactivée, puis réinitialisée par un administrateur.
    let setup = json_body(
        app.post(
            "/api/me/totp/setup",
            json!({ "password": "nouveaumotdepasse" }),
            Some(&c),
        )
        .await,
    )
    .await;
    let secret = base32_decode(setup["secret"].as_str().unwrap());
    app.post("/api/me/totp", json!({ "code": totp_code(&secret, 0) }), Some(&c))
        .await;
    let users = json_body(app.delete("/api/users/1/security", &c).await).await;
    assert_eq!(users["users"][0]["two_factor"], false);
    let setup = json_body(
        app.post(
            "/api/me/totp/setup",
            json!({ "password": "nouveaumotdepasse" }),
            Some(&c),
        )
        .await,
    )
    .await;
    let secret = base32_decode(setup["secret"].as_str().unwrap());
    app.post("/api/me/totp", json!({ "code": totp_code(&secret, 0) }), Some(&c))
        .await;

    // Cinq mauvais codes : il faut retaper le mot de passe, et le compte attend.
    let token = json_body(app.post("/api/login", login.clone(), None).await).await["second_factor"]["token"]
        .as_str()
        .unwrap()
        .to_owned();
    for _ in 0..5 {
        let wrong = app
            .post("/api/login/code", json!({ "token": token, "code": "123456" }), None)
            .await;
        assert_eq!(json_body(wrong).await["error"], "invalid_code");
    }
    let gone = app
        .post(
            "/api/login/code",
            json!({ "token": token, "code": totp_code(&secret, 1) }),
            None,
        )
        .await;
    assert_eq!(json_body(gone).await["error"], "second_factor_expired");
    let blocked = app.post("/api/login", login, None).await;
    assert_eq!(blocked.status(), StatusCode::TOO_MANY_REQUESTS);
}

async fn login_challenge(app: &TestApp, origin: &str) -> String {
    let options = app
        .json_from(Some(origin), "POST", "/api/passkeys/login/options", json!({}), None)
        .await;
    json_body(options).await["challenge"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn passkeys_register_and_sign_in_on_their_domain_only() {
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
    use softkey::SoftKey;

    const ORIGIN: &str = "https://horizon.example.com";
    const RP: &str = "horizon.example.com";
    let app = TestApp::new("/");
    let c = app.admin().await;
    let password = json!({ "password": "motdepasse" });

    for origin in [
        None,
        Some("http://192.168.1.10:7480"),
        Some("http://horizon.example.com"),
    ] {
        let refused = app
            .json_from(origin, "POST", "/api/me/passkeys/options", password.clone(), Some(&c))
            .await;
        assert_eq!(json_body(refused).await["error"], "passkey_unavailable");
    }
    let options = json_body(
        app.json_from(
            Some(ORIGIN),
            "POST",
            "/api/me/passkeys/options",
            password.clone(),
            Some(&c),
        )
        .await,
    )
    .await;
    assert_eq!(options["rp"]["id"], RP);
    assert_eq!(options["authenticatorSelection"]["userVerification"], "required");
    assert_eq!(options["excludeCredentials"], json!([]));
    let handle = options["user"]["id"].as_str().unwrap().to_owned();

    let mut key = SoftKey::new(b"cle-yubikey");
    let (client, attestation) = key.register(options["challenge"].as_str().unwrap(), ORIGIN, RP);
    let registration = json!({
        "name": "YubiKey",
        "id": B64.encode(&key.id),
        "client_data": B64.encode(&client),
        "attestation": B64.encode(&attestation),
    });
    let added = json_body(
        app.json_from(Some(ORIGIN), "POST", "/api/me/passkeys", registration.clone(), Some(&c))
            .await,
    )
    .await;
    assert_eq!(added["passkeys"][0]["name"], "YubiKey");
    let passkey_id = added["passkeys"][0]["id"].as_i64().unwrap();
    let replay = app
        .json_from(Some(ORIGIN), "POST", "/api/me/passkeys", registration, Some(&c))
        .await;
    assert_eq!(json_body(replay).await["error"], "passkey_invalid");
    let options = json_body(
        app.json_from(
            Some(ORIGIN),
            "POST",
            "/api/me/passkeys/options",
            password.clone(),
            Some(&c),
        )
        .await,
    )
    .await;
    assert_eq!(options["excludeCredentials"][0]["id"], B64.encode(&key.id));
    assert_eq!(options["user"]["id"], handle, "même identifiant opaque à chaque fois");

    let sign_in = |key: &mut SoftKey, challenge: &str, flags: u8| {
        let (client, auth, sig) = key.sign(challenge, ORIGIN, RP, flags);
        json!({
            "id": B64.encode(&key.id),
            "client_data": B64.encode(&client),
            "authenticator_data": B64.encode(&auth),
            "signature": B64.encode(&sig),
            "user_handle": handle,
        })
    };

    let assertion = sign_in(&mut key, &login_challenge(&app, ORIGIN).await, 0x05);
    let ok = app
        .json_from(Some(ORIGIN), "POST", "/api/passkeys/login", assertion.clone(), None)
        .await;
    assert_eq!(ok.status(), StatusCode::OK);
    let cookie = session_cookie(&ok);
    assert_eq!(
        json_body(app.get("/api/session", Some(&cookie)).await).await["user"]["username"],
        "admin"
    );
    let replay = app
        .json_from(Some(ORIGIN), "POST", "/api/passkeys/login", assertion, None)
        .await;
    assert_eq!(replay.status(), StatusCode::UNAUTHORIZED);

    let assertion = sign_in(&mut key, &login_challenge(&app, ORIGIN).await, 0x05);
    let elsewhere = app
        .json_from(
            Some("https://autre.example.com"),
            "POST",
            "/api/passkeys/login",
            assertion,
            None,
        )
        .await;
    assert_eq!(elsewhere.status(), StatusCode::UNAUTHORIZED);
    let assertion = sign_in(&mut key, &login_challenge(&app, ORIGIN).await, 0x01);
    let unverified = app
        .json_from(Some(ORIGIN), "POST", "/api/passkeys/login", assertion, None)
        .await;
    assert_eq!(unverified.status(), StatusCode::UNAUTHORIZED);
    let mut stranger = SoftKey::new(b"inconnue");
    let assertion = sign_in(&mut stranger, &login_challenge(&app, ORIGIN).await, 0x05);
    let unknown = app
        .json_from(Some(ORIGIN), "POST", "/api/passkeys/login", assertion, None)
        .await;
    assert_eq!(unknown.status(), StatusCode::UNAUTHORIZED);

    let users = json_body(app.get("/api/users", Some(&c)).await).await;
    assert_eq!(users["users"][0]["passkeys"], 1);
    let path = format!("/api/me/passkeys/{passkey_id}");
    let wrong = app
        .json("DELETE", &path, json!({ "password": "pas le bon" }), Some(&c))
        .await;
    assert_eq!(wrong.status(), StatusCode::FORBIDDEN);
    let removed = json_body(app.json("DELETE", &path, password, Some(&c)).await).await;
    assert_eq!(removed["passkeys"], json!([]));
    let assertion = sign_in(&mut key, &login_challenge(&app, ORIGIN).await, 0x05);
    let gone = app
        .json_from(Some(ORIGIN), "POST", "/api/passkeys/login", assertion, None)
        .await;
    assert_eq!(gone.status(), StatusCode::UNAUTHORIZED);
}

async fn body_bytes(response: Response) -> Vec<u8> {
    to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec()
}

const YAML: &str = "application/yaml";

#[tokio::test]
async fn configuration_round_trips_through_yaml_without_keys() {
    let a = TestApp::new("/");
    let c = a.admin().await;
    let groups = json_body(a.post("/api/groups", json!({ "name": "Famille" }), Some(&c)).await).await;
    let famille = groups["groups"][0]["id"].as_i64().unwrap();
    let section = first_section(&a, &c).await;
    a.json(
        "PATCH",
        &format!("/api/sections/{section}"),
        json!({ "name": "Médias" }),
        Some(&c),
    )
    .await;
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
    let icon = json_body(a.upload(png, "image/png", &c).await).await["icon"]
        .as_str()
        .unwrap()
        .to_owned();
    let notes = json!({ "section_id": section, "name": "Notes : perso", "url": "https://notes.example.com/",
        "icon": icon, "description": "Carnet # 1", "new_tab": false });
    a.post("/api/tiles", notes, Some(&c)).await;
    let unraid = json!({ "section_id": section, "name": "Unraid", "url": "http://tower/", "app_id": "unraid",
        "visibility": "groups", "groups": [famille],
        "integration": { "fields": { "api_key": "cle-secrete-unraid" }, "widgets": ["containers"] } });
    let d = json_body(a.post("/api/tiles", unraid, Some(&c)).await).await;
    let board = d["boards"][0]["id"].as_i64().unwrap();
    let tiles = &d["boards"][0]["sections"][0]["tiles"];
    let (t1, t2) = (tiles[0]["id"].as_i64().unwrap(), tiles[1]["id"].as_i64().unwrap());
    a.json(
        "PUT",
        &format!("/api/tiles/{t2}/favorites"),
        json!({ "favorites": ["containers:plex"] }),
        Some(&c),
    )
    .await;
    let layout = json!({ "columns": 4, "sections": [{ "id": section, "tiles": [
        { "id": t1, "x": 0, "y": 0, "width": 2, "height": 2 },
        { "id": t2, "x": 2, "y": 0, "width": 1, "height": null, "icon_slot": 1 }] }] });
    a.json("PUT", &format!("/api/boards/{board}/layout"), layout, Some(&c))
        .await;
    let look = json!({ "background": "ocean", "accent": "#60a5fa", "tile_size": "large", "show_clock": false,
        "show_greeting": true });
    a.json("PUT", "/api/appearance", look, Some(&c)).await;
    let d = json_body(a.post("/api/boards", json!({ "name": "Public" }), Some(&c)).await).await;
    let public = d["boards"][1]["id"].as_i64().unwrap();
    a.json(
        "PUT",
        &format!("/api/visibility/board/{public}"),
        json!({ "visibility": "public" }),
        Some(&c),
    )
    .await;

    assert_eq!(a.get("/api/config", None).await.status(), StatusCode::UNAUTHORIZED);
    let exported = a.get("/api/config", Some(&c)).await;
    assert_eq!(exported.status(), StatusCode::OK);
    let disposition = exported.headers()[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(disposition.starts_with("attachment; filename=\"horizon-") && disposition.ends_with(".yaml\""));
    let yaml = String::from_utf8(body_bytes(exported).await).unwrap();
    assert!(yaml.starts_with("# Configuration Horizon"));
    assert!(yaml.contains("horizon: 1"));
    assert!(
        !yaml.contains("cle-secrete-unraid"),
        "les clés ne sortent jamais du serveur"
    );

    let b = TestApp::new("/");
    let cb = b.admin().await;
    let preview = json_body(b.yaml("/api/config?mode=replace&dry_run=true", &yaml, YAML, &cb).await).await;
    assert_eq!(
        preview["summary"],
        json!({ "boards": 2, "sections": 1, "tiles": 2, "icons": 1, "new_groups": ["Famille"], "keys_needed": 1,
            "current_boards": 1 })
    );
    assert!(preview.get("dashboard").is_none());
    let untouched = json_body(b.get("/api/dashboard", Some(&cb)).await).await;
    assert_eq!(untouched["boards"].as_array().unwrap().len(), 1);
    assert_eq!(
        untouched["groups"],
        json!([{ "id": 1, "name": "Administrateurs", "admins": true }, { "id": 2, "name": "admin", "personal": true }]),
        "l'aperçu ne crée rien"
    );

    let applied = json_body(b.yaml("/api/config?mode=replace", &yaml, YAML, &cb).await).await;
    assert_eq!(applied["summary"]["tiles"], 2);
    let d = &applied["dashboard"];
    assert_eq!(d["appearance"]["background"], "ocean");
    assert_eq!(d["boards"][0]["columns"], 4);
    let tile = &d["boards"][0]["sections"][0]["tiles"][1];
    assert_eq!(tile["integration"]["missing_secret"], true);
    assert_eq!(tile["icon_slot"], 1);
    assert_eq!(tile["integration"]["favorites"], json!(["containers:plex"]));
    assert_eq!(tile["access"]["visibility"], "groups");
    let again = String::from_utf8(body_bytes(b.get("/api/config", Some(&cb)).await).await).unwrap();
    assert_eq!(again, yaml, "un export réimporté redonne le même fichier");

    let merged = json_body(b.yaml("/api/config?mode=merge", &yaml, YAML, &cb).await).await;
    assert_eq!(merged["summary"]["new_groups"], json!([]));
    let names: Vec<&str> = merged["dashboard"]["boards"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Accueil", "Public", "Accueil", "Public"]);
}

#[tokio::test]
async fn imports_are_checked_like_the_interface_and_applied_whole() {
    let app = TestApp::new("/");
    let c = app.admin().await;
    let handwritten = "horizon: 1
boards:
  - name: Maison
    sections:
      - name: Réseau
        tiles:
          - name: Pi-hole
            url: http://pihole.local/admin/
            app: pihole
            integration:
              fields: { app_password: saisie-a-la-main }
              widgets: [summary]
";
    let ok = json_body(app.yaml("/api/config?mode=merge", handwritten, YAML, &c).await).await;
    assert_eq!(
        ok["summary"]["keys_needed"], 0,
        "une clé écrite dans le fichier est reprise"
    );
    let tile = &ok["dashboard"]["boards"][1]["sections"][0]["tiles"][0];
    assert_eq!(tile["integration"]["missing_secret"], false);
    assert_eq!(tile["status"], true, "sonde activée d'office pour une app du catalogue");
    assert_eq!(ok["dashboard"]["appearance"]["background"], "horizon");

    let wrong_type = app.yaml("/api/config?mode=merge", handwritten, "text/plain", &c).await;
    assert_eq!(wrong_type.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let cases = [
        ("horizon: 1\nboards: [\n", "yaml_invalid", None),
        ("horizon: 2\nboards: []\n", "config_version", None),
        ("horizon: 1\nboards: []\n", "config_empty", None),
        (
            "horizon: 1\nboards:\n  - name: Maison\n    sections:\n      - name: Apps\n        tiles:\n          - name: X\n            url: ftp://x\n",
            "url_invalid",
            Some("Maison › Apps › X"),
        ),
        (
            "horizon: 1\nboards:\n  - name: Privé\n    visibility: groups\n",
            "groups_required",
            Some("Privé"),
        ),
        (
            "horizon: 1\nboards:\n  - name: B\n    sections:\n      - tiles:\n          - { name: Y, url: 'https://y/', icon: 'upload:inconnue' }\n",
            "icon_invalid",
            Some("B › Y"),
        ),
        (
            "horizon: 1\nboards:\n  - name: B\n    sections:\n      - tiles:\n          - { name: Z, url: 'https://z/', width: 9 }\n",
            "layout_invalid",
            Some("B › Z"),
        ),
        (
            "horizon: 1\nicons:\n  abc: PGh0bWw+PHNjcmlwdD48L3NjcmlwdD4=\nboards:\n  - name: B\n",
            "icon_invalid",
            Some("icons › abc"),
        ),
    ];
    for (body, code, at) in cases {
        let refused = json_body(app.yaml("/api/config?mode=replace", body, YAML, &c).await).await;
        assert_eq!(refused["error"], code, "{body}");
        match at {
            Some(at) => assert_eq!(refused["at"], at, "{body}"),
            None if code == "yaml_invalid" => assert!(refused["at"].as_str().unwrap().contains(':')),
            None => {}
        }
    }
    let d = json_body(app.get("/api/dashboard", Some(&c)).await).await;
    let names: Vec<&str> = d["boards"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Accueil", "Maison"], "un import refusé ne laisse aucune trace");
}

#[tokio::test]
async fn database_copies_are_listed_and_downloadable_by_admins() {
    let dir = std::env::temp_dir().join(format!("horizon-api-backups-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("secret.key"), b"cle").unwrap();
    let app = TestApp::with_data_dir(&dir);
    let c = app.admin().await;

    assert_eq!(
        app.get("/api/backups/snapshot", None).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let listed = json_body(app.get("/api/backups", Some(&c)).await).await;
    assert_eq!(listed["backups"], json!([]));
    let snapshot = app.get("/api/backups/snapshot", Some(&c)).await;
    assert!(
        snapshot.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .ends_with(".sqlite\"")
    );
    let data = body_bytes(snapshot).await;
    assert!(data.starts_with(b"SQLite format 3\0"));
    let copies = dir.join(horizon_server::backups::DIR);
    std::fs::write(copies.join("horizon-2026-12-01.sqlite"), &data).unwrap();
    let copy = rusqlite::Connection::open(copies.join("horizon-2026-12-01.sqlite")).unwrap();
    let users: i64 = copy.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0)).unwrap();
    assert_eq!(users, 1);

    let listed = json_body(app.get("/api/backups", Some(&c)).await).await;
    assert_eq!(listed["backups"][0]["name"], "horizon-2026-12-01.sqlite");
    assert_eq!(
        listed["backups"].as_array().unwrap().len(),
        1,
        "l'instantané ne reste pas sur le disque"
    );
    let downloaded = app.get("/api/backups/horizon-2026-12-01.sqlite", Some(&c)).await;
    assert_eq!(body_bytes(downloaded).await, data);
    for name in ["secret.key", "..%2Fsecret.key", "horizon-2026-12-02.sqlite"] {
        let refused = app.get(&format!("/api/backups/{name}"), Some(&c)).await;
        assert_eq!(refused.status(), StatusCode::NOT_FOUND, "{name}");
    }
    drop(copy);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn a_locked_out_admin_gets_back_in_from_the_command_line() {
    use horizon_server::users::recover_admin;

    let app = TestApp::new("/");
    let c = app.admin().await;
    let setup = json_body(
        app.post("/api/me/totp/setup", json!({ "password": "motdepasse" }), Some(&c))
            .await,
    )
    .await;
    let secret = base32_decode(setup["secret"].as_str().unwrap());
    app.post("/api/me/totp", json!({ "code": totp_code(&secret, 0) }), Some(&c))
        .await;
    let login = json!({ "username": "admin", "password": "motdepasse" });
    assert!(json_body(app.post("/api/login", login.clone(), None).await).await["second_factor"].is_object());

    let wrong = recover_admin(&app.db, Some("inconnu".to_owned())).await.err().unwrap();
    assert!(wrong.contains("admin"), "{wrong}");
    let recovery = recover_admin(&app.db, None).await.unwrap();
    assert_eq!(recovery.username, "admin");
    let direct = app.post("/api/login", login, None).await;
    assert!(
        direct.headers().get(header::SET_COOKIE).is_some(),
        "second facteur retiré"
    );
    let reset = app
        .post(
            &format!("/api/invites/{}", recovery.token),
            json!({ "password": "nouveaumotdepasse" }),
            None,
        )
        .await;
    assert_eq!(reset.status(), StatusCode::OK);
    assert!(reset.headers().get(header::SET_COOKIE).is_some());

    let c = app.admin_session("nouveaumotdepasse").await;
    let other = json!({ "username": "second", "display_name": "Second", "is_admin": true, "groups": [] });
    app.post("/api/users", other, Some(&c)).await;
    let ambiguous = recover_admin(&app.db, None).await.err().unwrap();
    assert!(ambiguous.contains("second"), "{ambiguous}");
    assert_eq!(
        recover_admin(&app.db, Some("SECOND".to_owned()))
            .await
            .unwrap()
            .username,
        "second"
    );
}

async fn live(app: &TestApp, cookie: Option<&str>) -> Value {
    json_body(app.get("/api/live", cookie).await).await
}

/// Ajoute une tuile dans la première section et renvoie son identifiant.
async fn add_tile(app: &TestApp, cookie: &str, tile: Value) -> i64 {
    let response = app.post("/api/tiles", tile, Some(cookie)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let d = json_body(response).await;
    let tiles = d["boards"][0]["sections"][0]["tiles"].as_array().unwrap();
    tiles.last().unwrap()["id"].as_i64().unwrap()
}

#[tokio::test]
async fn rss_tiles_read_their_feeds_and_open_a_site() {
    use axum::routing::get;

    let rss = "<rss><channel><title>Journal</title><item><title>Une</title>\
               <link>https://exemple.fr/une</link></item></channel></rss>";
    let source = axum::Router::new()
        .route("/flux", get(move || async move { rss }))
        .route("/page", get(|| async { "<html><body>Bonjour</body></html>" }));
    let url = fake_app(source).await;

    let app = TestApp::new("/");
    let c = app.admin().await;
    let section = first_section(&app, &c).await;
    let tile = |address: &str, feeds: &str| {
        json!({ "section_id": section, "name": "Actualités", "url": address, "app_id": "rss", "status": false,
            "visibility": "everyone", "integration": { "fields": { "feeds": feeds }, "widgets": ["main"] } })
    };
    // Un flux en panne n'efface pas les autres.
    let news = add_tile(&app, &c, tile("", &format!("{url}flux\r\n{url}absent"))).await;
    let page = add_tile(&app, &c, tile("https://exemple.fr/blog", &format!("{url}page"))).await;
    let refused = app.post("/api/tiles", tile("", " "), Some(&c)).await;
    assert_eq!(json_body(refused).await["error"], "field_required");
    let refused = app.post("/api/tiles", tile("", "exemple.fr/flux"), Some(&c)).await;
    assert_eq!(json_body(refused).await["error"], "url_invalid");

    let d = json_body(app.get("/api/dashboard", Some(&c)).await).await;
    let tiles = &d["boards"][0]["sections"][0]["tiles"];
    assert_eq!(tiles[0]["url"], url);
    assert_eq!(tiles[1]["url"], "https://exemple.fr/blog");
    let view = live(&app, Some(&c)).await;
    let widget = |id: i64| &view["tiles"][id.to_string()]["widgets"][0];
    assert_eq!(widget(news)["rows"][0]["title"], "Une");
    assert_eq!(widget(news)["rows"][0]["url"], "https://exemple.fr/une");
    assert_eq!(widget(page)["error"]["error"], "not_a_feed");

    // Un utilisateur lit les articles sans voir les adresses des flux ; le serveur ne lit pas celles qu'il saisit.
    let lea = invite(&app, &c, "lea", "motdepasse2").await;
    let board = d["boards"][0]["id"].as_i64().unwrap();
    let own = json!({ "board_id": board, "name": "À moi" });
    let d = json_body(app.post("/api/sections", own, Some(&lea)).await).await;
    let sections = d["boards"][0]["sections"].as_array().unwrap();
    assert!(sections[0]["tiles"][0].get("integration").is_none());
    let own = sections.last().unwrap()["id"].as_i64().unwrap();
    let view = live(&app, Some(&lea)).await;
    let widget = &view["tiles"][news.to_string()]["widgets"][0];
    assert_eq!(widget["rows"][0]["title"], "Une");
    let mut mine = tile("", "http://10.0.0.1/flux");
    mine["section_id"] = json!(own);
    let d = json_body(app.post("/api/tiles", mine, Some(&lea)).await).await;
    let sections = d["boards"][0]["sections"].as_array().unwrap();
    let mine = &sections.last().unwrap()["tiles"][0];
    assert_eq!(mine["url"], "http://10.0.0.1/");
    let d = json_body(app.get("/api/dashboard", Some(&c)).await).await;
    assert!(!d.to_string().contains("http://10.0.0.1/flux"));

    // L'export garde les flux et l'import les recrée.
    let yaml = body_bytes(app.get("/api/config", Some(&c)).await).await;
    let yaml = String::from_utf8(yaml).unwrap();
    assert!(yaml.contains("/absent"));
    let response = app
        .yaml("/api/config?mode=replace", &yaml, "application/yaml", &c)
        .await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn sessions_show_posters_without_exposing_the_app() {
    use axum::http::HeaderMap;
    use axum::routing::get;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\naffiche";
    let playing = json!({ "MediaContainer": { "size": 1, "Metadata": [
        { "type": "movie", "title": "Dune", "thumb": "/library/metadata/7/thumb/1",
          "User": { "title": "Tom" }, "Player": { "state": "playing" } }
    ] } });
    // L'affiche passe par `/photo/:/transcode`, chemin qu'axum refuse comme route.
    let plex = axum::Router::new()
        .route("/status/sessions", get(move || async move { axum::Json(playing) }))
        .fallback(|uri: axum::http::Uri, headers: HeaderMap| async move {
            let known = headers.get("x-plex-token").is_some_and(|k| k == "jeton");
            if known && uri.path() == "/photo/:/transcode" {
                Ok(PNG)
            } else {
                Err(StatusCode::NOT_FOUND)
            }
        });
    let url = fake_app(plex).await;

    let app = TestApp::new("/");
    let c = app.admin().await;
    let section = first_section(&app, &c).await;
    let tile = json!({ "section_id": section, "name": "Plex", "url": format!("{url}web"), "app_id": "plex",
        "visibility": "everyone",
        "integration": { "fields": { "api_key": "jeton" }, "widgets": ["sessions"] } });
    let id = add_tile(&app, &c, tile).await;

    let view = live(&app, Some(&c)).await;
    let row = &view["tiles"][id.to_string()]["widgets"][0]["rows"][0];
    assert_eq!((&row["title"], &row["detail"]), (&json!("Dune"), &json!("Tom")));
    let poster = format!("/api/tiles/{id}/poster/{}", row["poster"].as_str().unwrap());
    let served = app.get(&poster, Some(&c)).await;
    assert_eq!(served.status(), StatusCode::OK);
    assert_eq!(served.headers()[header::CONTENT_TYPE], "image/png");
    assert_eq!(body_bytes(served).await, PNG);

    let unknown = format!("/api/tiles/{id}/poster/0123456789abcdef");
    assert_eq!(app.get(&unknown, Some(&c)).await.status(), StatusCode::NOT_FOUND);
    let stranger = app.get(&poster, None).await;
    assert_eq!(stranger.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn freshrss_signs_in_with_a_form() {
    use axum::http::HeaderMap;
    use axum::routing::{get, post};

    let authorized = |headers: &HeaderMap| {
        let sent = headers.get(header::AUTHORIZATION);
        sent.is_some_and(|v| v == "GoogleLogin auth=lea/abc")
    };
    let freshrss = axum::Router::new()
        .route(
            "/api/greader.php/accounts/ClientLogin",
            post(|body: String| async move {
                if body == "Email=lea&Passwd=p%26ss%20mot" {
                    Ok("SID=lea/abc\nLSID=null\nAuth=lea/abc\n")
                } else {
                    Err(StatusCode::UNAUTHORIZED)
                }
            }),
        )
        .route(
            "/api/greader.php/reader/api/0/unread-count",
            get(move |headers: HeaderMap| async move {
                if authorized(&headers) {
                    Ok(axum::Json(json!({ "max": 12 })))
                } else {
                    Err(StatusCode::UNAUTHORIZED)
                }
            }),
        )
        .route(
            "/api/greader.php/reader/api/0/subscription/list",
            get(|| async { axum::Json(json!({ "subscriptions": [{}] })) }),
        );
    let url = fake_app(freshrss).await;

    let app = TestApp::new("/");
    let c = app.admin().await;
    let section = first_section(&app, &c).await;
    let mut tile = json!({ "section_id": section, "name": "FreshRSS", "url": url, "app_id": "freshrss" });
    let fields = json!({ "username": "lea", "api_password": "p&ss mot" });
    tile["integration"] = json!({ "fields": fields, "widgets": ["unread"] });
    let id = add_tile(&app, &c, tile).await;
    let view = live(&app, Some(&c)).await;
    let stats = &view["tiles"][id.to_string()]["widgets"][0]["stats"];
    assert_eq!(stats[0]["value"], 12.0);
    assert_eq!(stats[1]["value"], 1.0);
}

#[tokio::test]
async fn brand_is_public_but_the_wallpaper_is_not() {
    const LOGO: &[u8] = b"\x89PNG\r\n\x1a\nlogo";
    const PHOTO: &[u8] = b"\xFF\xD8\xFFphoto";
    let app = TestApp::new("/");
    let c = app.admin().await;
    let upload = async |uri: &str, data: &[u8]| {
        let req = Request::post(uri)
            .header(header::CONTENT_TYPE, "image/png")
            .header(header::COOKIE, &c);
        let response = app.send(req.body(Body::from(data.to_vec())).unwrap()).await;
        json_body(response).await["icon"].as_str().unwrap().to_owned()
    };
    let logo = upload("/api/icons", LOGO).await;
    let photo = upload("/api/wallpapers", PHOTO).await;
    let mut look = json_body(app.get("/api/dashboard", Some(&c)).await).await["appearance"].clone();
    look["background"] = json!("image");
    let refused = app.json("PUT", "/api/appearance", look.clone(), Some(&c)).await;
    assert_eq!(json_body(refused).await["error"], "appearance_invalid");
    look["name"] = json!(" Maison <Dupont> ");
    look["logo"] = json!(logo);
    look["wallpaper"] = json!(photo);
    look["veil"] = json!(25);
    let d = json_body(app.json("PUT", "/api/appearance", look.clone(), Some(&c)).await).await;
    assert_eq!(d["appearance"]["name"], "Maison <Dupont>");

    let logo_id = logo.strip_prefix("upload:").unwrap();
    let photo_id = photo.strip_prefix("upload:").unwrap();
    let session = json_body(app.get("/api/session", None).await).await;
    assert_eq!(session["brand"], json!({ "name": "Maison <Dupont>", "logo": logo_id }));
    let served = app.get(&format!("/api/brand/{logo_id}"), None).await;
    assert_eq!(body_bytes(served).await, LOGO);
    for uri in [format!("/api/brand/{photo_id}"), format!("/api/icons/{photo_id}")] {
        assert_ne!(app.get(&uri, None).await.status(), StatusCode::OK, "{uri}");
    }
    let photo_uri = format!("/api/icons/{photo_id}");
    assert_eq!(app.get(&photo_uri, Some(&c)).await.status(), StatusCode::OK);

    // L'export emporte les deux images, et un import les remet en service.
    let yaml = body_bytes(app.get("/api/config", Some(&c)).await).await;
    let yaml = String::from_utf8(yaml).unwrap();
    look["background"] = json!("ocean");
    look["logo"] = Value::Null;
    look["wallpaper"] = Value::Null;
    app.json("PUT", "/api/appearance", look, Some(&c)).await;
    assert_eq!(app.get(&photo_uri, Some(&c)).await.status(), StatusCode::NOT_FOUND);
    let response = app.yaml("/api/config?mode=replace", &yaml, YAML, &c).await;
    let d = json_body(response).await;
    assert_eq!(d["dashboard"]["appearance"]["background"], "image");
    assert_eq!(d["dashboard"]["appearance"]["wallpaper"], photo);
    assert_eq!(app.get(&photo_uri, Some(&c)).await.status(), StatusCode::OK);
}

#[tokio::test]
async fn language_and_temperature_are_personal() {
    let app = TestApp::new("/");
    let c = app.admin().await;
    let me = json_body(app.get("/api/session", Some(&c)).await).await["user"].clone();
    assert_eq!(me["prefs"]["temperature"], "auto");
    let save = async |name: &str, value: &str| {
        let mut prefs = me["prefs"].clone();
        prefs[name] = json!(value);
        let body = json!({ "display_name": "admin", "prefs": prefs });
        app.json("PATCH", "/api/me", body, Some(&c)).await.status()
    };
    assert_eq!(save("language", "de").await, StatusCode::OK);
    assert_eq!(save("temperature", "fahrenheit").await, StatusCode::OK);
    assert_eq!(save("language", "xx").await, StatusCode::BAD_REQUEST);
    assert_eq!(save("temperature", "kelvin").await, StatusCode::BAD_REQUEST);
}

/// Fournisseur OpenID de test : il signe de vrais jetons et contrôle le secret du client et la preuve PKCE.
mod idp {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use axum::Json;
    use axum::extract::State;
    use axum::http::{HeaderMap, StatusCode};
    use axum::routing::{get, post};
    use base64::Engine;
    use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD as B64};
    use reqwest::Url;
    use ring::rand::SystemRandom;
    use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING as SIGNING, EcdsaKeyPair, KeyPair};
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};

    pub struct Idp {
        key: EcdsaKeyPair,
        pub issuer: Mutex<String>,
        /// Personne qui se connecte : `sub`, nom, groupes…
        pub person: Mutex<Value>,
        nonce: Mutex<String>,
        challenge: Mutex<String>,
    }

    impl Idp {
        pub async fn start() -> Arc<Self> {
            let rng = SystemRandom::new();
            let pkcs8 = EcdsaKeyPair::generate_pkcs8(&SIGNING, &rng).unwrap();
            let idp = Arc::new(Self {
                key: EcdsaKeyPair::from_pkcs8(&SIGNING, pkcs8.as_ref(), &rng).unwrap(),
                issuer: Mutex::default(),
                person: Mutex::default(),
                nonce: Mutex::default(),
                challenge: Mutex::default(),
            });
            let router = axum::Router::new()
                .route("/.well-known/openid-configuration", get(discovery))
                .route("/keys", get(keys))
                .route("/token", post(token))
                .route("/userinfo", get(userinfo))
                .with_state(Arc::clone(&idp));
            let url = super::fake_app(router).await;
            *idp.issuer.lock().unwrap() = url.trim_end_matches('/').to_owned();
            idp
        }

        pub fn issuer(&self) -> String {
            self.issuer.lock().unwrap().clone()
        }

        pub fn is(&self, person: Value) {
            *self.person.lock().unwrap() = person;
        }

        /// La personne accepte de se connecter : adresse de retour, comme la composerait le fournisseur.
        pub fn approve(&self, url: &str) -> String {
            let url = Url::parse(url).unwrap();
            let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
            assert_eq!(query["client_id"], "horizon");
            assert_eq!(query["scope"], "openid profile groups");
            assert_eq!(query["code_challenge_method"], "S256");
            assert_eq!(query["redirect_uri"], "https://h.example.com/api/oidc/callback");
            *self.nonce.lock().unwrap() = query["nonce"].clone();
            *self.challenge.lock().unwrap() = query["code_challenge"].clone();
            format!("/api/oidc/callback?code=abc&state={}", query["state"])
        }

        fn sign(&self, claims: &Value) -> String {
            let part = |v: &Value| B64.encode(v.to_string());
            let message = format!("{}.{}", part(&json!({ "alg": "ES256", "kid": "k1" })), part(claims));
            let sig = self.key.sign(&SystemRandom::new(), message.as_bytes()).unwrap();
            format!("{message}.{}", B64.encode(sig))
        }
    }

    type Shared = State<Arc<Idp>>;

    async fn discovery(State(idp): Shared) -> Json<Value> {
        let url = idp.issuer();
        Json(json!({
            "issuer": url, "authorization_endpoint": format!("{url}/authorize?tenant=1"),
            "token_endpoint": format!("{url}/token"), "jwks_uri": format!("{url}/keys"),
            "userinfo_endpoint": format!("{url}/userinfo"), "scopes_supported": ["openid", "profile", "groups"],
        }))
    }

    async fn keys(State(idp): Shared) -> Json<Value> {
        let point = idp.key.public_key().as_ref();
        let (x, y) = (B64.encode(&point[1..33]), B64.encode(&point[33..65]));
        Json(json!({ "keys": [{ "kty": "EC", "crv": "P-256", "kid": "k1", "use": "sig", "x": x, "y": y }] }))
    }

    async fn token(State(idp): Shared, headers: HeaderMap, body: String) -> Result<Json<Value>, StatusCode> {
        let form: HashMap<_, _> = Url::parse(&format!("http://x/?{body}"))
            .unwrap()
            .query_pairs()
            .into_owned()
            .collect();
        let basic = format!("Basic {}", STANDARD.encode("horizon:s%26cret"));
        let proof = B64.encode(Sha256::digest(form["code_verifier"].as_bytes()));
        if headers["authorization"] != basic.as_str()
            || proof != *idp.challenge.lock().unwrap()
            || form["code"] != "abc"
        {
            return Err(StatusCode::UNAUTHORIZED);
        }
        let now = horizon_server::db::now_ms() / 1000;
        let person = idp.person.lock().unwrap().clone();
        let nonce = idp.nonce.lock().unwrap().clone();
        let claims =
            json!({ "iss": idp.issuer(), "aud": "horizon", "exp": now + 60, "nonce": nonce, "sub": person["sub"] });
        Ok(Json(json!({ "access_token": "acces", "id_token": idp.sign(&claims) })))
    }

    async fn userinfo(State(idp): Shared, headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
        if headers["authorization"] != "Bearer acces" {
            return Err(StatusCode::UNAUTHORIZED);
        }
        Ok(Json(idp.person.lock().unwrap().clone()))
    }
}

const HORIZON: &str = "https://h.example.com";

fn sso_settings(issuer: &str) -> Value {
    json!({ "enabled": true, "name": "Pocket ID", "issuer": issuer, "client_id": "horizon", "client_secret": "s&cret" })
}

/// Va chez le fournisseur et en revient, dans un même navigateur : renvoie la réponse finale.
async fn sso_round_trip(app: &TestApp, idp: &idp::Idp, uri: &str, body: Value, cookie: Option<&str>) -> Response {
    let started = app.json_from(Some(HORIZON), "POST", uri, body, cookie).await;
    assert_eq!(started.status(), StatusCode::OK);
    let flow = cookie_named(&started, "horizon_sso").unwrap();
    let url = json_body(started).await["url"].as_str().unwrap().to_owned();
    let jar = [Some(flow.as_str()), cookie]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("; ");
    app.get(&idp.approve(&url), Some(&jar)).await
}

fn cookie_named(response: &Response, name: &str) -> Option<String> {
    let cookies = response.headers().get_all(header::SET_COOKIE).iter();
    let pairs = cookies.filter_map(|v| v.to_str().ok()?.split(';').next().map(str::to_owned));
    pairs
        .into_iter()
        .find(|p| p.split_once('=').is_some_and(|(n, v)| n == name && !v.is_empty()))
}

fn location(response: &Response) -> &str {
    response.headers()[header::LOCATION].to_str().unwrap()
}

#[tokio::test]
async fn an_account_is_linked_then_signs_in_with_the_provider() {
    let idp = idp::Idp::start().await;
    let app = TestApp::new("/");
    let c = app.admin().await;
    let lea = invite(&app, &c, "lea", "motdepasse2").await;

    // Réservé aux administrateurs ; un émetteur introuvable ou différent ne s'active pas.
    assert_eq!(app.get("/api/oidc", Some(&lea)).await.status(), StatusCode::FORBIDDEN);
    let save = async |body: Value| json_body(app.json("PUT", "/api/oidc", body, Some(&c)).await).await;
    let nowhere = save(sso_settings(&format!("{}/ailleurs", idp.issuer()))).await;
    assert_eq!(nowhere["error"], "sso_no_provider");
    let off = app
        .json_from(Some(HORIZON), "POST", "/api/oidc/start", json!({}), None)
        .await;
    assert_eq!(json_body(off).await["error"], "sso_off");
    let saved = save(sso_settings(&format!("{}/", idp.issuer()))).await;
    assert_eq!(saved["issuer"], idp.issuer());
    assert_eq!(saved["has_secret"], true);
    assert!(!saved.to_string().contains("s&cret"));
    assert_eq!(json_body(app.get("/api/session", None).await).await["sso"], "Pocket ID");

    idp.is(json!({ "sub": "u-lea", "preferred_username": "lea", "name": "Léa" }));
    // Le même nom ne suffit pas : l'identité n'est pas associée.
    let unknown = sso_round_trip(&app, &idp, "/api/oidc/start", json!({}), None).await;
    assert_eq!(location(&unknown), "/#sso=sso_unknown");
    assert!(cookie_named(&unknown, "horizon_session").is_none());

    let wrong = json!({ "password": "autre" });
    let refused = app
        .json_from(Some(HORIZON), "POST", "/api/me/oidc", wrong, Some(&lea))
        .await;
    assert_eq!(json_body(refused).await["error"], "wrong_password");
    let right = json!({ "password": "motdepasse2" });
    let linked = sso_round_trip(&app, &idp, "/api/me/oidc", right.clone(), Some(&lea)).await;
    assert_eq!(location(&linked), "/#sso=linked");
    let security = json_body(app.get("/api/me/security", Some(&lea)).await).await;
    assert_eq!(security["sso_linked"], true);

    let back = sso_round_trip(&app, &idp, "/api/oidc/start", json!({}), None).await;
    assert_eq!((back.status(), location(&back)), (StatusCode::SEE_OTHER, "/"));
    let session = cookie_named(&back, "horizon_session").unwrap();
    let who = json_body(app.get("/api/session", Some(&session)).await).await;
    assert_eq!(who["user"]["username"], "lea");
    assert_eq!(who["user"]["has_password"], true);

    // La même personne ne peut pas servir à un second compte.
    let other = json!({ "password": "motdepasse" });
    let taken = sso_round_trip(&app, &idp, "/api/me/oidc", other, Some(&c)).await;
    assert_eq!(location(&taken), "/#sso=sso_taken");

    // Le retour doit venir du navigateur parti, et ne sert qu'une fois.
    let started = app
        .json_from(Some(HORIZON), "POST", "/api/oidc/start", json!({}), None)
        .await;
    let flow = cookie_named(&started, "horizon_sso").unwrap();
    let url = json_body(started).await["url"].as_str().unwrap().to_owned();
    let uri = idp.approve(&url);
    assert_eq!(location(&app.get(&uri, None).await), "/#sso=sso_expired");
    assert_eq!(location(&app.get(&uri, Some(&flow)).await), "/#sso=sso_expired");

    let removed = app.json("DELETE", "/api/me/oidc", right, Some(&lea)).await;
    assert_eq!(json_body(removed).await["sso_linked"], false);
    let unknown = sso_round_trip(&app, &idp, "/api/oidc/start", json!({}), None).await;
    assert_eq!(location(&unknown), "/#sso=sso_unknown");
}

#[tokio::test]
async fn the_provider_creates_accounts_and_gives_groups() {
    let idp = idp::Idp::start().await;
    let app = TestApp::new("/");
    let c = app.admin().await;
    let group = json_body(app.post("/api/groups", json!({ "name": "Famille" }), Some(&c)).await).await;
    let family = group["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["name"] == "Famille")
        .unwrap()["id"]
        .clone();
    let mut settings = sso_settings(&idp.issuer());
    settings["create_accounts"] = json!(true);
    settings["admin_group"] = json!("Horizon-Admins");
    settings["sync_groups"] = json!(true);
    app.json("PUT", "/api/oidc", settings.clone(), Some(&c)).await;

    let sign_in = async |person: Value| {
        idp.is(person);
        sso_round_trip(&app, &idp, "/api/oidc/start", json!({}), None).await
    };
    let row = async |name: &str| {
        let view = json_body(app.get("/api/users", Some(&c)).await).await;
        let users = view["users"].as_array().unwrap();
        users
            .iter()
            .find(|u| u["username"] == name)
            .cloned()
            .unwrap_or_default()
    };
    // Un compte existant du même nom n'est pas repris.
    let taken = sign_in(json!({ "sub": "x", "preferred_username": "ADMIN" })).await;
    assert_eq!(location(&taken), "/#sso=sso_username_taken");

    let groups = json!(["famille", "horizon-admins"]);
    let tom = sign_in(json!({ "sub": "t", "preferred_username": "tom", "name": "Tom", "groups": groups })).await;
    assert!(cookie_named(&tom, "horizon_session").is_some());
    let user = row("tom").await;
    assert_eq!(
        (&user["display_name"], &user["is_admin"]),
        (&json!("Tom"), &json!(true))
    );
    assert_eq!((&user["has_password"], &user["sso"]), (&json!(false), &json!(true)));
    assert!(user["groups"].as_array().unwrap().contains(&family));

    // Un groupe retiré chez le fournisseur l'est ici à la connexion suivante, droits d'administrateur compris.
    sign_in(json!({ "sub": "t", "preferred_username": "tom" })).await;
    let user = row("tom").await;
    assert_eq!(user["is_admin"], false);
    assert!(!user["groups"].as_array().unwrap().contains(&family));

    // Un administrateur qui a un mot de passe Horizon garde ses droits, un compte désactivé n'entre plus.
    idp.is(json!({ "sub": "a" }));
    let password = json!({ "password": "motdepasse" });
    sso_round_trip(&app, &idp, "/api/me/oidc", password, Some(&c)).await;
    sign_in(json!({ "sub": "a" })).await;
    assert_eq!(row("admin").await["is_admin"], true);
    let off = json!({ "display_name": "Tom", "is_admin": false, "disabled": true, "groups": [] });
    let uri = format!("/api/users/{}", row("tom").await["id"]);
    app.json("PATCH", &uri, off, Some(&c)).await;
    let refused = sign_in(json!({ "sub": "t" })).await;
    assert_eq!(location(&refused), "/#sso=account_disabled");
}

#[tokio::test]
async fn an_invitation_can_be_accepted_with_the_provider() {
    let idp = idp::Idp::start().await;
    let app = TestApp::new("/");
    let c = app.admin().await;
    app.json("PUT", "/api/oidc", sso_settings(&idp.issuer()), Some(&c))
        .await;
    let view = json_body(app.post("/api/users", json!({ "username": "lea" }), Some(&c)).await).await;
    let token = json!({ "invite": view["link"]["token"] });
    idp.is(json!({ "sub": "u-lea", "preferred_username": "autre-nom" }));
    let first = sso_round_trip(&app, &idp, "/api/oidc/start", token.clone(), None).await;
    let session = cookie_named(&first, "horizon_session").unwrap();
    let who = json_body(app.get("/api/session", Some(&session)).await).await;
    assert_eq!(who["user"]["username"], "lea");
    assert_eq!(who["user"]["has_password"], false);
    // Le lien est à usage unique.
    let again = sso_round_trip(&app, &idp, "/api/oidc/start", token, None).await;
    assert_eq!(location(&again), "/#sso=link_invalid");
}
