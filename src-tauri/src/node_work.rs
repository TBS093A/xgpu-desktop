//! What this node runs now and the pending work it could take, read from the backend with the
//! node's own server token (`GET /agent/v1/work`, the agent API the managed agent also uses).

use crate::domain::AgentConfig;
use serde_json::Value;
use std::time::Duration;

pub fn node_work_url(backend_url: &str) -> String {
    format!("{}/agent/v1/work", backend_url.trim().trim_end_matches('/'))
}

pub async fn fetch_node_work(cfg: &AgentConfig) -> Result<Value, String> {
    let token = cfg.server_token.trim();
    if token.is_empty() {
        return Err("Brak tokenu serwera: uzupełnij go w zakładce Konfiguracja.".to_string());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;
    let resp = client
        .get(node_work_url(&cfg.backend_url))
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| format!("Backend nieosiągalny: {e}"))?;
    match resp.status().as_u16() {
        200 => resp
            .json::<Value>()
            .await
            .map_err(|e| format!("Nieprawidłowa odpowiedź backendu: {e}")),
        401 => Err("Backend odrzucił token serwera.".to_string()),
        404 => Err(
            "Ten backend nie udostępnia jeszcze widoku zadań węzła (zaktualizuj xgpu-backend)."
                .to_string(),
        ),
        status => Err(format!("Backend zwrócił HTTP {status}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_work_url_hangs_off_the_configured_api_base() {
        assert_eq!(
            node_work_url(" http://host:8080/api/ "),
            "http://host:8080/api/agent/v1/work"
        );
        assert_eq!(
            node_work_url("https://xgpu.example/api"),
            "https://xgpu.example/api/agent/v1/work"
        );
    }

    #[tokio::test]
    async fn without_a_server_token_nothing_is_requested() {
        let cfg = AgentConfig::default();
        let err = fetch_node_work(&cfg).await.unwrap_err();
        assert!(err.contains("tokenu"), "{err}");
    }
}
