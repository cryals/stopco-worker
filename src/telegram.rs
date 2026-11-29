use anyhow::{Context, Result};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone)]
pub struct TelegramClient {
    client: Client,
    token: String,
}

#[derive(Debug, Deserialize)]
struct TelegramResponse<T> {
    ok: bool,
    result: Option<T>,
    description: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Update {
    pub update_id: i64,
    pub message: Option<Message>,
}

#[derive(Debug, Deserialize)]
pub struct Message {
    pub chat: Chat,
    pub text: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Chat {
    pub id: i64,
}

#[derive(Debug, Serialize)]
struct SendMessage<'a> {
    chat_id: i64,
    text: &'a str,
    disable_web_page_preview: bool,
}

impl TelegramClient {
    pub fn new(client: Client, token: String) -> Self {
        Self { client, token }
    }

    pub async fn get_updates(&self, offset: i64) -> Result<Vec<Update>> {
        let url = format!("https://api.telegram.org/bot{}/getUpdates", self.token);
        let response = self
            .client
            .post(url)
            .timeout(Duration::from_secs(30))
            .query(&[
                ("offset", offset.to_string()),
                ("timeout", "20".to_string()),
                ("allowed_updates", "[\"message\"]".to_string()),
            ])
            .send()
            .await
            .context("Telegram getUpdates")?;
        let body: TelegramResponse<Vec<Update>> =
            response.json().await.context("decode getUpdates")?;
        if !body.ok {
            anyhow::bail!(
                "Telegram getUpdates failed: {}",
                body.description.unwrap_or_default()
            );
        }
        Ok(body.result.unwrap_or_default())
    }

    pub async fn send_message(&self, chat_id: i64, text: &str) -> Result<()> {
        let mut last_error = None;
        for attempt in 0..3 {
            let result = self.send_once(chat_id, text).await;
            match result {
                Ok(()) => return Ok(()),
                Err(error) => {
                    last_error = Some(error);
                    if attempt < 2 {
                        tokio::time::sleep(Duration::from_secs(1 << attempt)).await;
                    }
                }
            }
        }
        Err(last_error.unwrap_or_else(|| anyhow::anyhow!("Telegram send failed")))
    }

    async fn send_once(&self, chat_id: i64, text: &str) -> Result<()> {
        let url = format!("https://api.telegram.org/bot{}/sendMessage", self.token);
        let response = self
            .client
            .post(url)
            .json(&SendMessage {
                chat_id,
                text,
                disable_web_page_preview: true,
            })
            .timeout(Duration::from_secs(12))
            .send()
            .await
            .context("Telegram sendMessage")?;
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            anyhow::bail!("Telegram rate limited");
        }
        let body: TelegramResponse<serde_json::Value> =
            response.json().await.context("decode sendMessage")?;
        if !body.ok {
            anyhow::bail!(
                "Telegram sendMessage failed: {}",
                body.description.unwrap_or_default()
            );
        }
        Ok(())
    }
}
