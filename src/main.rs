use anyhow::{anyhow, Context, Result};
use axum::{
    extract::State,
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use base64::{engine::general_purpose, Engine as _};
use rquickjs::{Context as JsContext, Runtime};
use serde::Deserialize;
use std::{fs, path::PathBuf, sync::Arc};
use tokio::net::TcpListener;
use tracing::{error, info};

#[derive(Debug, Deserialize, Clone)]
struct Config {
    script: String,
    subscription_url: String,
    user_agent: String,
    #[serde(default = "default_port")]
    port: u16,
    #[serde(default = "default_host")]
    host: String,
}

fn default_port() -> u16 {
    7878
}

fn default_host() -> String {
    "127.0.0.1".to_string()
}

fn config_dir() -> PathBuf {
    dirs::home_dir()
        .expect("cannot find home directory")
        .join(".submerge")
}

fn expand_tilde(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(rest)
    } else {
        PathBuf::from(path)
    }
}

fn load_config() -> Result<Config> {
    let path = config_dir().join("config.yaml");
    let content = fs::read_to_string(&path)
        .with_context(|| format!("cannot read config: {}", path.display()))?;
    serde_yaml::from_str(&content).context("failed to parse config.yaml")
}

fn looks_like_yaml(content: &str) -> bool {
    let t = content.trim();
    t.starts_with("---")
        || t.starts_with("proxies:")
        || t.contains("proxy-groups:")
        || t.contains("rules:")
        || t.contains(":\n")
}

fn try_base64_decode(content: &str) -> Option<String> {
    let stripped: String = content
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();

    for result in [
        general_purpose::STANDARD.decode(&stripped),
        general_purpose::URL_SAFE.decode(&stripped),
        general_purpose::URL_SAFE_NO_PAD.decode(&stripped),
    ] {
        if let Ok(bytes) = result {
            if let Ok(s) = String::from_utf8(bytes) {
                return Some(s);
            }
        }
    }
    None
}

fn normalize_content(content: &str) -> String {
    if looks_like_yaml(content) {
        return content.to_string();
    }
    info!("content doesn't look like YAML, attempting base64 decode");
    try_base64_decode(content).unwrap_or_else(|| content.to_string())
}

// Synchronous — must be called from spawn_blocking.
// Evaluates the user's JS script by appending a call to main() and stringifying the result.
fn run_js_script(script_path: &str, config_json: &str) -> Result<String> {
    let script_code = fs::read_to_string(script_path)
        .with_context(|| format!("cannot read JS script: {script_path}"))?;

    // Serialize the JSON string as a JS string literal so it embeds safely in code
    let json_literal = serde_json::to_string(config_json)?;

    let full_code = format!(
        "{script_code}\nJSON.stringify(main(JSON.parse({json_literal})))"
    );

    let rt = Runtime::new().map_err(|e| anyhow!("JS runtime: {e:?}"))?;
    let ctx = JsContext::full(&rt).map_err(|e| anyhow!("JS context: {e:?}"))?;

    ctx.with(|ctx| -> Result<String> {
        ctx.eval::<String, _>(full_code.as_bytes())
            .map_err(|e| anyhow!("JavaScript error: {e:?}"))
    })
}

async fn fetch_subscription(url: &str, user_agent: &str) -> Result<String> {
    let client = reqwest::Client::builder().build()?;

    let resp = client
        .get(url)
        .header(reqwest::header::USER_AGENT, user_agent)
        .send()
        .await
        .with_context(|| format!("failed to fetch: {url}"))?;

    if !resp.status().is_success() {
        return Err(anyhow!("server returned HTTP {}", resp.status()));
    }

    resp.text().await.context("failed to read response body")
}

async fn process(config: Arc<Config>) -> Result<String> {
    info!("fetching subscription from {}", config.subscription_url);
    let raw = fetch_subscription(&config.subscription_url, &config.user_agent).await?;

    let yaml_text = normalize_content(&raw);

    // YAML → serde_json::Value so it can be serialized to JSON for the JS bridge
    let yaml_value: serde_json::Value =
        serde_yaml::from_str(&yaml_text).context("failed to parse subscription YAML")?;

    let config_json = serde_json::to_string(&yaml_value)?;

    let script_path = expand_tilde(&config.script)
        .to_string_lossy()
        .to_string();

    info!("running JS script: {script_path}");

    // rquickjs Runtime is not Send, so execute in a dedicated blocking thread
    let result_json =
        tokio::task::spawn_blocking(move || run_js_script(&script_path, &config_json))
            .await
            .context("JS task panicked")?
            .context("JS execution failed")?;

    let result_value: serde_json::Value =
        serde_json::from_str(&result_json).context("JS returned invalid JSON")?;

    serde_yaml::to_string(&result_value).context("failed to serialize result to YAML")
}

async fn subscription_handler(State(cfg): State<Arc<Config>>) -> Response {
    match process(cfg).await {
        Ok(yaml) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/x-yaml; charset=utf-8"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"config.yaml\"",
                ),
            ],
            yaml,
        )
            .into_response(),
        Err(e) => {
            error!("processing error: {e:#}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Error: {e:#}\n"),
            )
                .into_response()
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "submerge=info".into()),
        )
        .init();

    let cfg_dir = config_dir();
    if !cfg_dir.exists() {
        fs::create_dir_all(&cfg_dir)
            .with_context(|| format!("cannot create {}", cfg_dir.display()))?;
        info!("created config directory: {}", cfg_dir.display());
    }

    let config = load_config()?;
    let addr = format!("{}:{}", config.host, config.port);

    info!("submerge starting — subscription endpoint: http://{addr}/sub");

    let state = Arc::new(config);

    let app = Router::new()
        .route("/", get(subscription_handler))
        .route("/sub", get(subscription_handler))
        .with_state(state);

    let listener = TcpListener::bind(&addr)
        .await
        .with_context(|| format!("cannot bind to {addr}"))?;

    info!("listening on http://{addr}");
    axum::serve(listener, app).await?;

    Ok(())
}
