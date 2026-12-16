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
        let mut req = Request::post(uri).header(header::CONTENT_TYPE, "application/json");
        if let Some(c) = cookie {
            req = req.header(header::COOKIE, c);
        }
        self.send(req.body(Body::from(body.to_string())).unwrap()).await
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
