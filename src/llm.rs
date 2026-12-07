//! Provider-agnostic LLM client (OpenAI Chat Completions API).
//!
//! Works with any local server exposing an OpenAI-compatible
//! chat-completions endpoint: Ollama (`/v1`), llama.cpp (OpenAI mode),
//! LM Studio, vLLM, etc.

// Not called from the workspace tool layer yet; this is the first step of
// the LLM integration. Silence dead_code until it is wired up.
#![allow(dead_code)]

use serde::{Deserialize, Serialize};

/// Configuration for the LLM endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmConfig {
    /// Base URL of an OpenAI-compatible endpoint, e.g.
    /// "http://localhost:11434/v1" for Ollama, "http://localhost:9931/v1" for llama.cpp.
    pub base_url: String,
    /// Model name. `None` means "use the first model" (GET /models).
    pub model: Option<String>,
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            base_url: "http://localhost:11434/v1".to_string(),
            model: None,
        }
    }
}

/// One message in the chat-completions conversation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
}

/// A tool call made by the model (carried in an assistant message).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub kind: String, // "function"
    pub function: FunctionCall,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionCall {
    pub name: String,
    pub arguments: String, // JSON object as a string
}

/// A tool definition (OpenAI function schema).
#[derive(Debug, Clone, Serialize)]
pub struct ToolDefinition {
    pub kind: String, // "function"
    pub function: ToolFunction,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolFunction {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

// Streaming response types (OpenAI format), for when the UI streams deltas.

#[derive(Debug, Deserialize)]
pub struct StreamChunk {
    pub choices: Vec<StreamChoice>,
}

#[derive(Debug, Deserialize)]
pub struct StreamChoice {
    pub delta: StreamDelta,
}

#[derive(Debug, Deserialize, Default)]
pub struct StreamDelta {
    pub content: Option<String>,
    #[serde(default)]
    pub tool_calls: Option<Vec<StreamToolCall>>,
}

#[derive(Debug, Deserialize)]
pub struct StreamToolCall {
    pub index: usize,
    pub id: Option<String>,
    pub function: Option<StreamFunctionDelta>,
}

#[derive(Debug, Deserialize, Default)]
pub struct StreamFunctionDelta {
    pub name: Option<String>,
    pub arguments: Option<String>,
}

/// The full (non-streaming) response.
#[derive(Debug, Deserialize)]
pub struct ChatCompletion {
    pub choices: Vec<CompletionChoice>,
}

#[derive(Debug, Deserialize)]
pub struct CompletionChoice {
    pub message: CompletionMessage,
}

#[derive(Debug, Deserialize)]
pub struct CompletionMessage {
    pub role: String,
    pub content: Option<String>,
    #[serde(default)]
    pub tool_calls: Option<Vec<ToolCall>>,
}

/// Builds the request body for POST {base_url}/chat/completions.
pub fn build_request(
    cfg: &LlmConfig,
    messages: &[ChatMessage],
    tools: &[ToolDefinition],
    stream: bool,
) -> serde_json::Value {
    let mut body = serde_json::json!({
        "messages": messages,
        "stream": stream,
    });
    if let Some(model) = &cfg.model {
        body["model"] = serde_json::json!(model);
    }
    if !tools.is_empty() {
        body["tools"] = serde_json::json!(tools);
    }
    body
}

/// Sends a chat completion request (non-streaming) and returns the response.
pub async fn chat(
    cfg: &LlmConfig,
    messages: &[ChatMessage],
    tools: &[ToolDefinition],
) -> reqwest::Result<ChatCompletion> {
    let url = format!("{}/chat/completions", cfg.base_url.trim_end_matches('/'));
    let body = build_request(cfg, messages, tools, false);
    let client = reqwest::Client::new();
    let response = client.post(url).json(&body).send().await?;
    response.json().await
}
