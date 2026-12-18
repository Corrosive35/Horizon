use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use reqwest::Url;
use rustls::pki_types::ServerName;
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

use crate::live::Problem;
use crate::net::{self, Trust};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);

/// JSON-RPC 2.0 sur WebSocket (TrueNAS), toujours chiffré.
pub struct Rpc {
    socket: WebSocketStream<TlsStream<TcpStream>>,
    next: u64,
}

impl Rpc {
    pub async fn connect(url: &Url, trust: Trust, max_message: usize) -> Result<Self, Problem> {
        // TrueNAS révoque une clé reçue sur une connexion non chiffrée : elle ne doit jamais partir en clair.
        if url.scheme() != "https" {
            return Err(Problem::new("https_required"));
        }
        let unreachable = || Problem::new("unreachable");
        let host = url
            .host_str()
            .map(|h| h.trim_start_matches('[').trim_end_matches(']'))
            .ok_or_else(unreachable)?;
        let port = url.port_or_known_default().unwrap_or(443);
        let name = ServerName::try_from(host.to_owned()).map_err(|_| unreachable())?;
        let tcp = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((host, port)))
            .await
            .map_err(|_| Problem::new("timeout"))?
            .map_err(|_| unreachable())?;
        let tls = net::tls(trust).map_err(|_| unreachable())?;
        let stream = TlsConnector::from(Arc::new(tls))
            .connect(name, tcp)
            .await
            .map_err(|e| {
                let rejected = e
                    .get_ref()
                    .and_then(|inner| inner.downcast_ref::<rustls::Error>())
                    .is_some_and(|inner| matches!(inner, rustls::Error::InvalidCertificate(_)));
                Problem::new(if rejected { "certificate" } else { "unreachable" })
            })?;
        let mut ws = url.clone();
        ws.set_scheme("wss").map_err(|()| unreachable())?;
        let config = WebSocketConfig::default()
            .max_message_size(Some(max_message))
            .max_frame_size(Some(max_message));
        let (socket, _) = tokio_tungstenite::client_async_with_config(ws.as_str(), stream, Some(config))
            .await
            .map_err(|e| match e {
                WsError::Http(response) if response.status() == 404 => Problem::new("not_found"),
                WsError::Http(_) => Problem::new("bad_response"),
                _ => unreachable(),
            })?;
        Ok(Self { socket, next: 0 })
    }

    pub async fn call(&mut self, method: &str, params: Value) -> Result<Value, Problem> {
        self.next += 1;
        let id = self.next;
        let request = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        self.socket
            .send(Message::text(request.to_string()))
            .await
            .map_err(|_| Problem::new("unreachable"))?;
        while let Some(message) = self.socket.next().await {
            let text = match message {
                Ok(Message::Text(text)) => text,
                Ok(Message::Close(_)) => break,
                Ok(_) => continue,
                Err(WsError::Capacity(_)) => return Err(Problem::new("too_large")),
                Err(_) => break,
            };
            let mut value: Value = serde_json::from_str(&text).map_err(|_| Problem::new("bad_response"))?;
            // Les notifications n'ont pas d'identifiant.
            if value["id"] != id {
                continue;
            }
            if let Some(error) = value.get("error").filter(|e| !e.is_null()) {
                return Err(Problem::new(error_code(error)));
            }
            return Ok(value["result"].take());
        }
        Err(Problem::new("unreachable"))
    }
}

fn error_code(error: &Value) -> &'static str {
    if error["code"] == -32601 {
        return "not_found";
    }
    let reason = format!("{} {}", error["message"], error["data"]["reason"]).to_lowercase();
    let denied = matches!(
        error["data"]["errname"].as_str(),
        Some("EACCES" | "EPERM" | "ENOTAUTHENTICATED")
    );
    if denied || reason.contains("not authorized") || reason.contains("not authenticated") {
        "auth_failed"
    } else {
        "bad_response"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_are_classified() {
        assert_eq!(
            error_code(&json!({ "code": -32601, "message": "Method not found" })),
            "not_found"
        );
        let denied = json!({ "code": -32001, "message": "Method call error",
            "data": { "error": 13, "errname": "EACCES", "reason": "Not authorized" } });
        assert_eq!(error_code(&denied), "auth_failed");
        let other = json!({ "code": -32001, "message": "Method call error", "data": { "errname": "EINVAL" } });
        assert_eq!(error_code(&other), "bad_response");
    }

    #[tokio::test]
    async fn plain_http_is_refused_before_connecting() {
        let url = Url::parse("http://127.0.0.1:9/api/current").unwrap();
        let refused = Rpc::connect(&url, Trust::Any, 1024).await.err().unwrap();
        assert_eq!(refused.error, "https_required");
    }
}
