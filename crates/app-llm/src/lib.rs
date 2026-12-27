//! Hexagonal LLM port (`LlmClient`) with adapters for local Ollama (`--profile llm`),
//! OpenAI-compatible endpoints (OpenAI / OpenRouter / vLLM / llama.cpp), and Anthropic Messages.
//!
//! All outbound HTTP calls flow strictly through [`app_pools::HttpClientPool`] and are guarded
//! by [`app_resilience::RateLimiter`] and [`app_resilience::CircuitBreaker`].

use app_config::AppConfig;
use app_core::{AppError, AppResult, SecretString};
use app_pools::HttpClientPool;
use app_resilience::{CircuitBreaker, RateLimiter};
use async_trait::async_trait;
use futures::Stream;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

/// Boxed asynchronous stream of text chunks returned by [`LlmClient::chat_stream`].
pub type LlmTextStream = Pin<Box<dyn Stream<Item = AppResult<String>> + Send>>;

/// Role of a message in a chat completion request.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    /// System instruction message.
    System,
    /// User prompt message.
    User,
    /// Assistant response message.
    Assistant,
    /// Tool execution output message.
    Tool,
}

/// Declarative tool definition passed to tool-calling-capable LLM providers.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LlmToolDef {
    /// Tool function name.
    pub name: String,
    /// Human-readable description guiding model invocation.
    pub description: String,
    /// JSON Schema describing the tool's input parameters.
    pub parameters: Value,
}

/// Structured tool invocation returned by an LLM provider.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LlmToolCall {
    /// Provider call identifier (empty if omitted).
    #[serde(default)]
    pub id: String,
    /// Invoked tool function name.
    pub name: String,
    /// Raw JSON string arguments.
    #[serde(default)]
    pub arguments: String,
}

/// A single chat turn sent to an LLM provider.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatMessage {
    /// Role of the speaker.
    pub role: ChatRole,
    /// Plain-text message content.
    pub content: String,
}

impl ChatMessage {
    /// Construct a system instruction message.
    #[must_use]
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::System,
            content: content.into(),
        }
    }

    /// Construct a user message.
    #[must_use]
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::User,
            content: content.into(),
        }
    }

    /// Construct an assistant message.
    #[must_use]
    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::Assistant,
            content: content.into(),
        }
    }
}

/// Token consumption reported by an LLM provider.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TokenUsage {
    /// Tokens processed in the prompt.
    pub prompt_tokens: u32,
    /// Tokens generated in the completion.
    pub completion_tokens: u32,
    /// Total tokens billed or counted.
    pub total_tokens: u32,
}

/// Provider-agnostic LLM chat request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmRequest {
    /// Ordered conversation messages.
    pub messages: Vec<ChatMessage>,
    /// Optional model override (falls back to client default).
    pub model: Option<String>,
    /// Optional sampling temperature.
    pub temperature: Option<f32>,
    /// Optional maximum generated tokens.
    pub max_tokens: Option<u32>,
    /// Optional declarative tools for function/tool calling.
    #[serde(default)]
    pub tools: Vec<LlmToolDef>,
    /// Optional tool selection directive (e.g. `"auto"`, `"none"`).
    #[serde(default)]
    pub tool_choice: Option<String>,
    /// Optional structured-output JSON Schema `response_format` payload.
    #[serde(default)]
    pub response_format: Option<Value>,
}

impl LlmRequest {
    /// Build a single-turn user prompt request.
    #[must_use]
    pub fn prompt(content: impl Into<String>) -> Self {
        Self {
            messages: vec![ChatMessage::user(content)],
            model: None,
            temperature: None,
            max_tokens: None,
            tools: Vec::new(),
            tool_choice: None,
            response_format: None,
        }
    }

    /// Build a multi-turn chat request.
    #[must_use]
    pub fn chat(messages: Vec<ChatMessage>) -> Self {
        Self {
            messages,
            model: None,
            temperature: None,
            max_tokens: None,
            tools: Vec::new(),
            tool_choice: None,
            response_format: None,
        }
    }
}

/// Provider-agnostic LLM completion response.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LlmResponse {
    /// Generated assistant text.
    pub content: String,
    /// Model name that produced the response.
    pub model: String,
    /// Provider identifier (`ollama`, `openai_compatible`, `anthropic`, `memory`).
    pub provider: String,
    /// Reported token usage.
    pub usage: TokenUsage,
    /// Optional tool calls requested by the model.
    #[serde(default)]
    pub tool_calls: Vec<LlmToolCall>,
}

/// Hexagonal port for text and chat generation across local and cloud LLM providers.
#[async_trait]
pub trait LlmClient: Send + Sync {
    /// Stable provider identifier.
    fn provider_name(&self) -> &str;

    /// Default model name configured on this client.
    fn default_model(&self) -> &str;

    /// Execute a chat completion request.
    async fn chat(&self, req: LlmRequest) -> AppResult<LlmResponse>;

    /// Execute a single-turn text completion request.
    async fn complete(&self, prompt: &str) -> AppResult<LlmResponse> {
        self.chat(LlmRequest::prompt(prompt)).await
    }

    /// Stream text chunks for `req` (default implementation emits the full response as one chunk).
    async fn chat_stream(&self, req: LlmRequest) -> AppResult<LlmTextStream> {
        let resp = self.chat(req).await?;
        Ok(Box::pin(futures::stream::once(
            async move { Ok(resp.content) },
        )))
    }
}

fn trim_trailing_slash(url: &str) -> &str {
    url.trim_end_matches('/')
}

fn u32_field(val: &Value, key: &str) -> u32 {
    val.get(key)
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0)
}

/// Build the JSON body for Ollama's `/api/chat` endpoint.
#[must_use]
pub fn build_ollama_payload(req: &LlmRequest, default_model: &str) -> Value {
    let model = req.model.as_deref().unwrap_or(default_model);
    let mut body = json!({
        "model": model,
        "messages": req.messages,
        "stream": false,
    });
    let mut options = serde_json::Map::new();
    if let Some(temp) = req.temperature {
        options.insert("temperature".to_string(), json!(temp));
    }
    if let Some(max_tokens) = req.max_tokens {
        options.insert("num_predict".to_string(), json!(max_tokens));
    }
    if !options.is_empty() {
        body["options"] = Value::Object(options);
    }
    body
}

/// Parse an Ollama `/api/chat` JSON response into [`LlmResponse`].
pub fn parse_ollama_response(val: &Value, fallback_model: &str) -> AppResult<LlmResponse> {
    let content = val
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::Upstream("ollama response missing message.content".to_string()))?
        .to_string();
    let model = val
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or(fallback_model)
        .to_string();
    let prompt_tokens = u32_field(val, "prompt_eval_count");
    let completion_tokens = u32_field(val, "eval_count");
    Ok(LlmResponse {
        content,
        model,
        provider: "ollama".to_string(),
        usage: TokenUsage {
            prompt_tokens,
            completion_tokens,
            total_tokens: prompt_tokens.saturating_add(completion_tokens),
        },
        tool_calls: Vec::new(),
    })
}

/// Build the JSON body for an OpenAI-compatible `/v1/chat/completions` endpoint.
#[must_use]
pub fn build_openai_payload(req: &LlmRequest, default_model: &str) -> Value {
    let model = req.model.as_deref().unwrap_or(default_model);
    let mut body = json!({
        "model": model,
        "messages": req.messages,
    });
    if let Some(temp) = req.temperature {
        body["temperature"] = json!(temp);
    }
    if let Some(max_tokens) = req.max_tokens {
        body["max_tokens"] = json!(max_tokens);
    }
    if !req.tools.is_empty() {
        let tools_json: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters,
                    }
                })
            })
            .collect();
        body["tools"] = Value::Array(tools_json);
    }
    if let Some(choice) = &req.tool_choice {
        body["tool_choice"] = json!(choice);
    }
    if let Some(fmt) = &req.response_format {
        body["response_format"] = fmt.clone();
    }
    body
}

/// Parse an OpenAI-compatible `/chat/completions` JSON response into [`LlmResponse`].
pub fn parse_openai_response(val: &Value, fallback_model: &str) -> AppResult<LlmResponse> {
    let msg = val
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("message"))
        .ok_or_else(|| {
            AppError::Upstream("openai response missing choices[0].message".to_string())
        })?;
    let tool_calls: Vec<LlmToolCall> = msg
        .get("tool_calls")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|tc| {
                    let func = tc.get("function")?;
                    Some(LlmToolCall {
                        id: tc
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        name: func.get("name").and_then(Value::as_str)?.to_string(),
                        arguments: func
                            .get("arguments")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let content = msg
        .get("content")
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .or_else(|| (!tool_calls.is_empty()).then(String::new))
        .ok_or_else(|| {
            AppError::Upstream("openai response missing choices[0].message.content".to_string())
        })?;
    let model = val
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or(fallback_model)
        .to_string();
    let usage_val = val.get("usage").unwrap_or(&Value::Null);
    let prompt_tokens = u32_field(usage_val, "prompt_tokens");
    let completion_tokens = u32_field(usage_val, "completion_tokens");
    let total_tokens = usage_val
        .get("total_tokens")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or_else(|| prompt_tokens.saturating_add(completion_tokens));
    Ok(LlmResponse {
        content,
        model,
        provider: "openai_compatible".to_string(),
        usage: TokenUsage {
            prompt_tokens,
            completion_tokens,
            total_tokens,
        },
        tool_calls,
    })
}

/// Build the JSON body for Anthropic's `/v1/messages` endpoint.
#[must_use]
pub fn build_anthropic_payload(req: &LlmRequest, default_model: &str) -> Value {
    let model = req.model.as_deref().unwrap_or(default_model);
    let mut system_parts = Vec::new();
    let mut messages = Vec::new();
    for msg in &req.messages {
        if msg.role == ChatRole::System {
            system_parts.push(msg.content.as_str());
        } else {
            messages.push(msg);
        }
    }
    let mut body = json!({
        "model": model,
        "messages": messages,
        "max_tokens": req.max_tokens.unwrap_or(1024),
    });
    if !system_parts.is_empty() {
        body["system"] = json!(system_parts.join("\n\n"));
    }
    if let Some(temp) = req.temperature {
        body["temperature"] = json!(temp);
    }
    body
}

/// Parse an Anthropic `/v1/messages` JSON response into [`LlmResponse`], joining all text blocks
/// and skipping non-text blocks such as extended-thinking blocks.
pub fn parse_anthropic_response(val: &Value, fallback_model: &str) -> AppResult<LlmResponse> {
    let parts: Vec<&str> = val
        .get("content")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|c| c.get("type").and_then(Value::as_str).unwrap_or("text") == "text")
                .filter_map(|c| c.get("text").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    if parts.is_empty() {
        return Err(AppError::Upstream(
            "anthropic response missing text content block".to_string(),
        ));
    }
    let content = parts.join("\n");
    let model = val
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or(fallback_model)
        .to_string();
    let usage_val = val.get("usage").unwrap_or(&Value::Null);
    let prompt_tokens = u32_field(usage_val, "input_tokens");
    let completion_tokens = u32_field(usage_val, "output_tokens");
    Ok(LlmResponse {
        content,
        model,
        provider: "anthropic".to_string(),
        usage: TokenUsage {
            prompt_tokens,
            completion_tokens,
            total_tokens: prompt_tokens.saturating_add(completion_tokens),
        },
        tool_calls: Vec::new(),
    })
}

/// Local Ollama adapter (`--profile llm`) built strictly over [`HttpClientPool`].
#[derive(Clone)]
pub struct OllamaLlmClient {
    http: HttpClientPool,
    base_url: String,
    model: String,
    timeout_secs: u64,
}

impl OllamaLlmClient {
    /// Create a new Ollama adapter targeting `base_url` (e.g. `http://ollama:11434`).
    #[must_use]
    pub fn new(
        http: HttpClientPool,
        base_url: impl Into<String>,
        model: impl Into<String>,
    ) -> Self {
        Self {
            http,
            base_url: trim_trailing_slash(&base_url.into()).to_string(),
            model: model.into(),
            timeout_secs: 120,
        }
    }

    /// Override per-request timeout in seconds.
    #[must_use]
    pub const fn with_timeout_secs(mut self, timeout_secs: u64) -> Self {
        self.timeout_secs = timeout_secs;
        self
    }
}

#[async_trait]
impl LlmClient for OllamaLlmClient {
    fn provider_name(&self) -> &str {
        "ollama"
    }

    fn default_model(&self) -> &str {
        &self.model
    }

    async fn chat(&self, req: LlmRequest) -> AppResult<LlmResponse> {
        let fallback_model = req.model.clone().unwrap_or_else(|| self.model.clone());
        let url = format!("{}/api/chat", self.base_url);
        let body = build_ollama_payload(&req, &self.model);
        let resp = self
            .http
            .client()
            .post(&url)
            .timeout(Duration::from_secs(self.timeout_secs.max(1)))
            .json(&body)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("ollama request failed: {e}")))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let snippet = resp.text().await.unwrap_or_default();
            let brief: String = snippet.chars().take(240).collect();
            return Err(AppError::Upstream(format!(
                "ollama returned HTTP {status}: {brief}"
            )));
        }
        let val: Value = resp
            .json()
            .await
            .map_err(|e| AppError::Upstream(format!("ollama response decode failed: {e}")))?;
        parse_ollama_response(&val, &fallback_model)
    }
}

/// Adapter for OpenAI-compatible APIs (OpenAI, OpenRouter, vLLM, llama.cpp).
#[derive(Clone)]
pub struct OpenAiCompatibleLlmClient {
    http: HttpClientPool,
    base_url: String,
    model: String,
    api_key: Option<SecretString>,
    timeout_secs: u64,
}

impl OpenAiCompatibleLlmClient {
    /// Create an OpenAI-compatible adapter.
    #[must_use]
    pub fn new(
        http: HttpClientPool,
        base_url: impl Into<String>,
        model: impl Into<String>,
        api_key: Option<SecretString>,
    ) -> Self {
        Self {
            http,
            base_url: trim_trailing_slash(&base_url.into()).to_string(),
            model: model.into(),
            api_key,
            timeout_secs: 120,
        }
    }

    /// Override per-request timeout in seconds.
    #[must_use]
    pub const fn with_timeout_secs(mut self, timeout_secs: u64) -> Self {
        self.timeout_secs = timeout_secs;
        self
    }

    fn endpoint(&self) -> String {
        if self.base_url.ends_with("/v1") {
            format!("{}/chat/completions", self.base_url)
        } else {
            format!("{}/v1/chat/completions", self.base_url)
        }
    }
}

#[async_trait]
impl LlmClient for OpenAiCompatibleLlmClient {
    fn provider_name(&self) -> &str {
        "openai_compatible"
    }

    fn default_model(&self) -> &str {
        &self.model
    }

    async fn chat(&self, req: LlmRequest) -> AppResult<LlmResponse> {
        let fallback_model = req.model.clone().unwrap_or_else(|| self.model.clone());
        let body = build_openai_payload(&req, &self.model);
        let mut builder = self
            .http
            .client()
            .post(self.endpoint())
            .timeout(Duration::from_secs(self.timeout_secs.max(1)))
            .json(&body);
        if let Some(key) = &self.api_key
            && !key.expose().trim().is_empty()
        {
            builder = builder.bearer_auth(key.expose());
        }
        let resp = builder
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("openai-compatible request failed: {e}")))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let snippet = resp.text().await.unwrap_or_default();
            let brief: String = snippet.chars().take(240).collect();
            return Err(AppError::Upstream(format!(
                "openai-compatible returned HTTP {status}: {brief}"
            )));
        }
        let val: Value = resp
            .json()
            .await
            .map_err(|e| AppError::Upstream(format!("openai-compatible decode failed: {e}")))?;
        parse_openai_response(&val, &fallback_model)
    }
}

/// Adapter for Anthropic's `/v1/messages` API.
#[derive(Clone)]
pub struct AnthropicLlmClient {
    http: HttpClientPool,
    base_url: String,
    model: String,
    api_key: SecretString,
    timeout_secs: u64,
}

impl AnthropicLlmClient {
    /// Create a new Anthropic adapter.
    #[must_use]
    pub fn new(
        http: HttpClientPool,
        base_url: impl Into<String>,
        model: impl Into<String>,
        api_key: SecretString,
    ) -> Self {
        Self {
            http,
            base_url: trim_trailing_slash(&base_url.into()).to_string(),
            model: model.into(),
            api_key,
            timeout_secs: 120,
        }
    }

    /// Override per-request timeout in seconds.
    #[must_use]
    pub const fn with_timeout_secs(mut self, timeout_secs: u64) -> Self {
        self.timeout_secs = timeout_secs;
        self
    }

    fn endpoint(&self) -> String {
        if self.base_url.ends_with("/v1") {
            format!("{}/messages", self.base_url)
        } else {
            format!("{}/v1/messages", self.base_url)
        }
    }
}

#[async_trait]
impl LlmClient for AnthropicLlmClient {
    fn provider_name(&self) -> &str {
        "anthropic"
    }

    fn default_model(&self) -> &str {
        &self.model
    }

    async fn chat(&self, req: LlmRequest) -> AppResult<LlmResponse> {
        let fallback_model = req.model.clone().unwrap_or_else(|| self.model.clone());
        let body = build_anthropic_payload(&req, &self.model);
        let resp = self
            .http
            .client()
            .post(self.endpoint())
            .timeout(Duration::from_secs(self.timeout_secs.max(1)))
            .header("x-api-key", self.api_key.expose())
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("anthropic request failed: {e}")))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let snippet = resp.text().await.unwrap_or_default();
            let brief: String = snippet.chars().take(240).collect();
            return Err(AppError::Upstream(format!(
                "anthropic returned HTTP {status}: {brief}"
            )));
        }
        let val: Value = resp
            .json()
            .await
            .map_err(|e| AppError::Upstream(format!("anthropic response decode failed: {e}")))?;
        parse_anthropic_response(&val, &fallback_model)
    }
}

/// Decorator guarding any [`LlmClient`] with a [`RateLimiter`] and [`CircuitBreaker`].
#[derive(Clone)]
pub struct ResilientLlmClient {
    inner: Arc<dyn LlmClient>,
    rate_limiter: RateLimiter,
    breaker: CircuitBreaker,
}

impl ResilientLlmClient {
    /// Wrap an [`LlmClient`] with rate limiting and circuit breaking.
    #[must_use]
    pub fn new(
        inner: Arc<dyn LlmClient>,
        rate_limiter: RateLimiter,
        breaker: CircuitBreaker,
    ) -> Self {
        Self {
            inner,
            rate_limiter,
            breaker,
        }
    }
}

#[async_trait]
impl LlmClient for ResilientLlmClient {
    fn provider_name(&self) -> &str {
        self.inner.provider_name()
    }

    fn default_model(&self) -> &str {
        self.inner.default_model()
    }

    async fn chat(&self, req: LlmRequest) -> AppResult<LlmResponse> {
        let provider = self.inner.provider_name().to_string();
        // Check breaker before consuming rate-limit quota.
        self.breaker.allow().await?;
        self.rate_limiter.check(&provider).await?;
        let started = std::time::Instant::now();
        match self.inner.chat(req).await {
            Ok(resp) => {
                let elapsed = started.elapsed().as_secs_f64();
                self.breaker.record_success().await;
                metrics::counter!("llm_requests_total", "provider" => provider.clone(), "result" => "ok").increment(1);
                metrics::counter!("llm_tokens_total", "provider" => provider.clone())
                    .increment(u64::from(resp.usage.total_tokens));
                metrics::histogram!("llm_request_duration_seconds", "provider" => provider)
                    .record(elapsed);
                Ok(resp)
            }
            Err(err) => {
                let elapsed = started.elapsed().as_secs_f64();
                metrics::counter!("llm_requests_total", "provider" => provider.clone(), "result" => "error").increment(1);
                metrics::histogram!("llm_request_duration_seconds", "provider" => provider.clone())
                    .record(elapsed);
                let is_client_err = is_non_tripping_llm_error(&err);
                if !is_client_err {
                    self.breaker.record_failure().await;
                    tracing::warn!(
                        provider = %provider,
                        error = %err,
                        "llm request failed; failure recorded on circuit breaker"
                    );
                }
                Err(err)
            }
        }
    }
}

fn is_non_tripping_llm_error(err: &AppError) -> bool {
    if matches!(err, AppError::Validation(_)) {
        return true;
    }
    let msg = err.to_string();
    // 408 Request Timeout and 429 Too Many Requests MUST trip the circuit breaker.
    ["HTTP 400", "HTTP 401", "HTTP 403", "HTTP 404", "HTTP 422"]
        .iter()
        .any(|code| msg.contains(code))
}

/// Deterministic in-memory fake implementing [`LlmClient`] for offline tests and dev.
#[derive(Clone)]
pub struct InMemoryLlmClient {
    model: String,
    reply: String,
    error_message: Option<String>,
    /// Captured requests in invocation order.
    pub requests: Arc<Mutex<Vec<LlmRequest>>>,
}

impl InMemoryLlmClient {
    /// Create a fake client that always replies with `reply`.
    #[must_use]
    pub fn new(model: impl Into<String>, reply: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            reply: reply.into(),
            error_message: None,
            requests: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Create a fake client that always fails with `message`.
    #[must_use]
    pub fn failing(model: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            reply: String::new(),
            error_message: Some(message.into()),
            requests: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

#[async_trait]
impl LlmClient for InMemoryLlmClient {
    fn provider_name(&self) -> &str {
        "memory"
    }

    fn default_model(&self) -> &str {
        &self.model
    }

    async fn chat(&self, req: LlmRequest) -> AppResult<LlmResponse> {
        let model = req.model.clone().unwrap_or_else(|| self.model.clone());
        self.requests.lock().await.push(req);
        if let Some(msg) = &self.error_message {
            return Err(AppError::Upstream(msg.clone()));
        }
        Ok(LlmResponse {
            content: self.reply.clone(),
            model,
            provider: "memory".to_string(),
            usage: TokenUsage {
                prompt_tokens: 4,
                completion_tokens: 2,
                total_tokens: 6,
            },
            tool_calls: Vec::new(),
        })
    }
}

/// Construct a rate-limited, circuit-broken [`LlmClient`] from [`AppConfig`].
pub fn build_llm_client(config: &AppConfig, http: HttpClientPool) -> AppResult<Arc<dyn LlmClient>> {
    let timeout_secs = config.llm_request_timeout_secs.max(1);
    let inner: Arc<dyn LlmClient> = match config.llm_provider.trim().to_ascii_lowercase().as_str() {
        "ollama" => Arc::new(
            OllamaLlmClient::new(http, &config.llm_base_url, &config.llm_model)
                .with_timeout_secs(timeout_secs),
        ),
        "openai" | "openai_compatible" => Arc::new(
            OpenAiCompatibleLlmClient::new(
                http,
                &config.llm_base_url,
                &config.llm_model,
                config.llm_api_key.clone(),
            )
            .with_timeout_secs(timeout_secs),
        ),
        "anthropic" => {
            let api_key = config
                .llm_api_key
                .clone()
                .filter(|k| !k.expose().trim().is_empty())
                .ok_or_else(|| {
                    AppError::Config(
                        "non-empty LLM_API_KEY is required when LLM_PROVIDER=anthropic".to_string(),
                    )
                })?;
            Arc::new(
                AnthropicLlmClient::new(http, &config.llm_base_url, &config.llm_model, api_key)
                    .with_timeout_secs(timeout_secs),
            )
        }
        "memory" | "noop" => Arc::new(InMemoryLlmClient::new(
            &config.llm_model,
            "ok (in-memory llm)",
        )),
        other => {
            return Err(AppError::Config(format!(
                "unsupported LLM_PROVIDER '{other}'; expected ollama, openai, openai_compatible, anthropic, or memory"
            )));
        }
    };

    let limiter = RateLimiter::new(config.llm_rate_limit_rpm, Duration::from_secs(60));
    let breaker = CircuitBreaker::new(3, Duration::from_secs(30));
    Ok(Arc::new(ResilientLlmClient::new(inner, limiter, breaker)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn in_memory_llm_client_records_and_completes() {
        let client = InMemoryLlmClient::new("test-model", "hello world");
        let resp = client.complete("say hi").await.expect("complete ok");
        assert_eq!(resp.content, "hello world");
        assert_eq!(resp.provider, "memory");
        assert_eq!(resp.model, "test-model");
        assert_eq!(resp.usage.total_tokens, 6);
        let captured = client.requests.lock().await;
        assert_eq!(captured.len(), 1);
        assert_eq!(captured[0].messages[0].content, "say hi");
    }

    #[tokio::test]
    async fn resilient_llm_client_enforces_rate_limit_and_circuit_breaker() {
        let fake = Arc::new(InMemoryLlmClient::new("m", "ok"));
        let limited = ResilientLlmClient::new(
            fake,
            RateLimiter::new(1, Duration::from_secs(60)),
            CircuitBreaker::new(2, Duration::from_secs(30)),
        );
        assert!(limited.complete("one").await.is_ok());
        let err = limited.complete("two").await.expect_err("rate limited");
        assert!(matches!(err, AppError::RateLimited { .. }));

        let failing = Arc::new(InMemoryLlmClient::failing("m", "boom"));
        let guarded = ResilientLlmClient::new(
            failing,
            RateLimiter::new(10, Duration::from_secs(60)),
            CircuitBreaker::new(2, Duration::from_secs(30)),
        );
        assert!(matches!(
            guarded.complete("a").await,
            Err(AppError::Upstream(_))
        ));
        assert!(matches!(
            guarded.complete("b").await,
            Err(AppError::Upstream(_))
        ));
        assert!(matches!(
            guarded.complete("c").await,
            Err(AppError::Unavailable(_))
        ));
    }

    #[test]
    fn build_llm_client_routes_supported_providers_and_rejects_unknown() {
        let mut cfg = AppConfig::from_env().expect("default config");
        let http = HttpClientPool::build(&cfg).expect("http pool");

        cfg.llm_provider = "ollama".to_string();
        assert_eq!(
            build_llm_client(&cfg, http.clone())
                .expect("ollama ok")
                .provider_name(),
            "ollama"
        );

        cfg.llm_provider = "openai_compatible".to_string();
        assert_eq!(
            build_llm_client(&cfg, http.clone())
                .expect("openai ok")
                .provider_name(),
            "openai_compatible"
        );

        cfg.llm_provider = "anthropic".to_string();
        cfg.llm_api_key = None;
        assert!(build_llm_client(&cfg, http.clone()).is_err());
        cfg.llm_api_key = Some(SecretString::new("sk-ant-test"));
        assert_eq!(
            build_llm_client(&cfg, http.clone())
                .expect("anthropic ok")
                .provider_name(),
            "anthropic"
        );

        cfg.llm_provider = "memory".to_string();
        assert_eq!(
            build_llm_client(&cfg, http.clone())
                .expect("memory ok")
                .provider_name(),
            "memory"
        );

        cfg.llm_provider = "unknown-vendor".to_string();
        assert!(build_llm_client(&cfg, http).is_err());
    }

    #[test]
    fn parse_helpers_handle_ollama_openai_and_anthropic_payloads() {
        let req = LlmRequest {
            messages: vec![ChatMessage::system("be terse"), ChatMessage::user("hi")],
            model: None,
            temperature: Some(0.2),
            max_tokens: Some(64),
            tools: vec![LlmToolDef {
                name: "lookup".to_string(),
                description: "lookup item".to_string(),
                parameters: json!({ "type": "object" }),
            }],
            tool_choice: Some("auto".to_string()),
            response_format: Some(json!({ "type": "json_object" })),
        };
        let ollama_body = build_ollama_payload(&req, "qwen3:30b-a3b");
        assert_eq!(ollama_body["stream"], json!(false));
        assert_eq!(ollama_body["options"]["num_predict"], json!(64));
        let ollama_resp = parse_ollama_response(
            &json!({
                "model": "qwen3:30b-a3b",
                "message": { "content": "yo" },
                "prompt_eval_count": 10,
                "eval_count": 3
            }),
            "fallback",
        )
        .expect("ollama parse");
        assert_eq!(ollama_resp.content, "yo");
        assert_eq!(ollama_resp.usage.total_tokens, 13);

        let openai_body = build_openai_payload(&req, "gpt-4o-mini");
        assert_eq!(openai_body["max_tokens"], json!(64));
        let openai_resp = parse_openai_response(
            &json!({
                "model": "gpt-4o-mini",
                "choices": [{ "message": { "content": "hello" } }],
                "usage": { "prompt_tokens": 5, "completion_tokens": 2, "total_tokens": 7 }
            }),
            "fallback",
        )
        .expect("openai parse");
        assert_eq!(openai_resp.content, "hello");
        assert_eq!(openai_resp.usage.total_tokens, 7);

        let anthropic_body = build_anthropic_payload(&req, "claude-haiku-4-5");
        assert_eq!(anthropic_body["system"], json!("be terse"));
        assert_eq!(anthropic_body["messages"].as_array().map(Vec::len), Some(1));
        let anthropic_resp = parse_anthropic_response(
            &json!({
                "model": "claude-haiku-4-5",
                "content": [{ "text": "greetings" }],
                "usage": { "input_tokens": 8, "output_tokens": 4 }
            }),
            "fallback",
        )
        .expect("anthropic parse");
        assert_eq!(anthropic_resp.content, "greetings");
        assert_eq!(anthropic_resp.usage.total_tokens, 12);

        let multi_block = parse_anthropic_response(
            &json!({
                "model": "claude-haiku-4-5",
                "content": [
                    { "type": "thinking", "thinking": "hmm" },
                    { "type": "text", "text": "part one" },
                    { "type": "text", "text": "part two" }
                ],
                "usage": { "input_tokens": 1, "output_tokens": 2 }
            }),
            "fallback",
        )
        .expect("multi-block parse");
        assert_eq!(multi_block.content, "part one\npart two");
        assert_eq!(openai_body["tool_choice"], json!("auto"));
        assert_eq!(openai_body["response_format"]["type"], json!("json_object"));
        assert_eq!(openai_body["tools"][0]["function"]["name"], json!("lookup"));
        assert!(!is_non_tripping_llm_error(&AppError::Upstream(
            "returned HTTP 429 Too Many Requests".to_string()
        )));
        assert!(!is_non_tripping_llm_error(&AppError::Upstream(
            "returned HTTP 408 Request Timeout".to_string()
        )));
        assert!(is_non_tripping_llm_error(&AppError::Upstream(
            "returned HTTP 400 Bad Request".to_string()
        )));
    }

    #[tokio::test]
    async fn chat_stream_default_yields_full_content() {
        use futures::StreamExt;
        let client = InMemoryLlmClient::new("m", "streamed-reply");
        let mut stream = client
            .chat_stream(LlmRequest::prompt("go"))
            .await
            .expect("stream ok");
        let mut chunks = Vec::new();
        while let Some(item) = stream.next().await {
            chunks.push(item.expect("chunk ok"));
        }
        assert_eq!(chunks, vec!["streamed-reply".to_string()]);
    }
}
