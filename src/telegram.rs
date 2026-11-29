use anyhow::{Context, Result};
use futures::StreamExt;
use reqwest::{Client, StatusCode};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::time::Duration;

const MAX_BODY: usize = 1024 * 1024;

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

    fn sanitize(&self, text: &str) -> String {
        text.replace(&self.token, "[redacted-token]")
    }

    async fn json_with_limit<T: DeserializeOwned>(&self, response: reqwest::Response) -> Result<T> {
        if response
            .content_length()
            .is_some_and(|len| len > MAX_BODY as u64)
        {
            anyhow::bail!("Telegram response too large");
        }
        let mut bytes = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.context("read Telegram response")?;
            if bytes.len() + chunk.len() > MAX_BODY {
                anyhow::bail!("Telegram response too large");
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).context("decode Telegram response")
    }

    pub async fn get_updates(&self, offset: i64) -> Result<Vec<Update>> {
        let url = format!("https://api.telegram.org/bot{}/getUpdates", self.token);
        let response = self
            .client
            .post(url)
            .timeout(Duration::from_secs(30))
            .query(&[
                ("offset", offset.to_string()),
                ("timeout", "2".to_string()),
                ("allowed_updates", "[\"message\"]".to_string()),
            ])
            .send()
            .await
            .map_err(|error| {
                anyhow::anyhow!(
                    "Telegram getUpdates: {}",
                    self.sanitize(&error.without_url().to_string())
                )
            })?;
        let body: TelegramResponse<Vec<Update>> = self.json_with_limit(response).await?;
        if !body.ok {
            anyhow::bail!(
                "Telegram getUpdates failed: {}",
                body.description.unwrap_or_default()
            );
        }
        Ok(body.result.unwrap_or_default())
    }

    pub async fn send_message(&self, chat_id: i64, text: &str) -> Result<()> {
        let mut start = 0;
        while start < text.len() {
            let mut end = (start + 3500).min(text.len());
            while end > start && !text.is_char_boundary(end) {
                end -= 1;
            }
            let mut last_error = None;
            for attempt in 0..3 {
                match self.send_once(chat_id, &text[start..end]).await {
                    Ok(()) => {
                        last_error = None;
                        break;
                    }
                    Err(error) => {
                        last_error = Some(error);
                        if attempt < 2 {
                            tokio::time::sleep(Duration::from_secs(1 << attempt)).await;
                        }
                    }
                }
            }
            if let Some(error) = last_error {
                return Err(error);
            }
            start = end;
        }
        Ok(())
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
            .map_err(|error| {
                anyhow::anyhow!(
                    "Telegram sendMessage: {}",
                    self.sanitize(&error.without_url().to_string())
                )
            })?;
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            anyhow::bail!("Telegram rate limited");
        }
        let body: TelegramResponse<serde_json::Value> = self.json_with_limit(response).await?;
        if !body.ok {
            anyhow::bail!(
                "Telegram sendMessage failed: {}",
                body.description.unwrap_or_default()
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_redacted_from_transport_errors() {
        let client = TelegramClient::new(Client::new(), "secret-token".to_string());
        let sanitized = client.sanitize("request to botsecret-token/getUpdates failed");
        assert_eq!(
            sanitized,
            "request to bot[redacted-token]/getUpdates failed"
        );
        assert!(!sanitized.contains("secret-token"));
    }
}
