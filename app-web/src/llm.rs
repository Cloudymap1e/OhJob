use anyhow::{anyhow, Result};
use async_trait::async_trait;
use reqwest::Client;
use serde::{Deserialize, Serialize};

#[async_trait]
pub trait LlmRefiner: Send + Sync {
    async fn refine(&self, input: &str, language: &str) -> Result<String>;

    async fn complete(&self, system: &str, input: &str) -> Result<String> {
        let prompt = format!("{system}\n\n{input}");
        self.refine(&prompt, "English").await
    }

    fn enabled(&self) -> bool;
}

pub struct NoopRefiner;

#[async_trait]
impl LlmRefiner for NoopRefiner {
    async fn refine(&self, input: &str, _language: &str) -> Result<String> {
        Ok(input.to_string())
    }

    fn enabled(&self) -> bool {
        false
    }
}

pub struct OpenAiCompatibleRefiner {
    client: Client,
    base_url: String,
    model: String,
    api_key: String,
}

impl OpenAiCompatibleRefiner {
    pub fn new(client: Client, base_url: String, model: String, api_key: String) -> Self {
        Self {
            client,
            base_url,
            model,
            api_key,
        }
    }
}

#[derive(Debug, Serialize)]
struct ChatRequest {
    model: String,
    messages: Vec<ChatMessage>,
    temperature: f32,
}

#[derive(Debug, Serialize, Deserialize)]
struct ChatMessage {
    role: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct ChatResponse {
    choices: Vec<Choice>,
}

#[derive(Debug, Deserialize)]
struct Choice {
    message: ChatMessage,
}

#[async_trait]
impl LlmRefiner for OpenAiCompatibleRefiner {
    async fn refine(&self, input: &str, language: &str) -> Result<String> {
        let prompt = format!(
            "Rewrite this resume bullet text for clarity in {language}. Keep facts unchanged:\n{input}"
        );
        let req = ChatRequest {
            model: self.model.clone(),
            messages: vec![
                ChatMessage {
                    role: "system".to_string(),
                    content:
                        "You are a concise resume editor. Preserve factual content and numbers."
                            .to_string(),
                },
                ChatMessage {
                    role: "user".to_string(),
                    content: prompt,
                },
            ],
            temperature: 0.2,
        };

        let resp = self
            .client
            .post(format!(
                "{}/chat/completions",
                self.base_url.trim_end_matches('/')
            ))
            .bearer_auth(&self.api_key)
            .json(&req)
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(anyhow!("llm request failed with status {}", resp.status()));
        }

        let parsed = resp.json::<ChatResponse>().await?;
        parsed
            .choices
            .first()
            .map(|c| c.message.content.clone())
            .ok_or_else(|| anyhow!("llm response empty"))
    }

    async fn complete(&self, system: &str, input: &str) -> Result<String> {
        let req = ChatRequest {
            model: self.model.clone(),
            messages: vec![
                ChatMessage {
                    role: "system".to_string(),
                    content: system.to_string(),
                },
                ChatMessage {
                    role: "user".to_string(),
                    content: input.to_string(),
                },
            ],
            temperature: 0.2,
        };

        let resp = self
            .client
            .post(format!(
                "{}/chat/completions",
                self.base_url.trim_end_matches('/')
            ))
            .bearer_auth(&self.api_key)
            .json(&req)
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(anyhow!("llm request failed with status {}", resp.status()));
        }

        let parsed = resp.json::<ChatResponse>().await?;
        parsed
            .choices
            .first()
            .map(|c| c.message.content.clone())
            .ok_or_else(|| anyhow!("llm response empty"))
    }

    fn enabled(&self) -> bool {
        true
    }
}
