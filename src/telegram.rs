use anyhow::{Context, Result};
use futures::StreamExt;
use reqwest::{Client, StatusCode};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

const MAX_BODY: usize = 1024 * 1024;
const SEND_INTERVAL: Duration = Duration::from_secs(1);
const CHAT_WINDOW: Duration = Duration::from_secs(60);
const CHAT_LIMIT: usize = 20;
const MAX_RATE_STATE_CHATS: usize = 4096;

#[derive(Clone)]
pub struct TelegramClient {
    client: Client,
    token: String,
    rate: Arc<Mutex<SendRateState>>,
}

#[derive(Debug, Deserialize)]
struct TelegramResponse<T> {
    ok: bool,
    result: Option<T>,
    description: Option<String>,
    parameters: Option<RetryParameters>,
}

#[derive(Debug, Deserialize)]
struct RetryParameters {
    retry_after: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub struct Update {
    pub update_id: i64,
    pub message: Option<Message>,
}

#[derive(Debug, Deserialize)]
pub struct Message {
    pub date: i64,
    pub chat: Chat,
    pub from: Option<TelegramUser>,
    pub text: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct TelegramUser {
    pub id: i64,
}

#[derive(Debug, Deserialize)]
pub struct Chat {
    pub id: i64,
}

#[derive(Serialize)]
struct SendMessage<'a> {
    chat_id: i64,
    text: &'a str,
    disable_web_page_preview: bool,
}

#[derive(Default)]
struct SendRateState {
    last_send: Option<Instant>,
    blocked_until: Option<Instant>,
    chats: HashMap<i64, VecDeque<Instant>>,
}

enum SendFailure {
    RateLimited(Duration),
    Other(anyhow::Error),
}

impl TelegramClient {
    pub fn new(client: Client, token: String) -> Self {
        Self {
            client,
            token,
            rate: Arc::new(Mutex::new(SendRateState::default())),
        }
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
        let status = response.status();
        let body: TelegramResponse<Vec<Update>> = self.json_with_limit(response).await?;
        if status == StatusCode::TOO_MANY_REQUESTS {
            let delay = retry_after(&body)
                .unwrap_or(Duration::from_secs(3))
                .min(Duration::from_secs(300));
            tokio::time::sleep(delay).await;
            anyhow::bail!("Telegram getUpdates rate limited for {}s", delay.as_secs());
        }
        if !body.ok {
            anyhow::bail!(
                "Telegram getUpdates failed: {}",
                self.sanitize(&body.description.unwrap_or_default())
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
            for attempt in 0..2 {
                self.wait_for_turn(chat_id).await;
                match self.send_once(chat_id, &text[start..end]).await {
                    Ok(()) => {
                        last_error = None;
                        break;
                    }
                    Err(SendFailure::RateLimited(delay)) => {
                        self.note_rate_limit(delay).await;
                        last_error = Some(anyhow::anyhow!(
                            "Telegram sendMessage rate limited for {}s",
                            delay.as_secs()
                        ));
                        if attempt == 1 {
                            break;
                        }
                    }
                    Err(SendFailure::Other(error)) => {
                        last_error = Some(error);
                        if attempt == 0 {
                            tokio::time::sleep(Duration::from_secs(1)).await;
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

    async fn wait_for_turn(&self, chat_id: i64) {
        loop {
            let wait = {
                let mut state = self.rate.lock().await;
                let now = Instant::now();
                state.chats.retain(|_, sends| {
                    sends
                        .back()
                        .is_some_and(|sent| now.duration_since(*sent) < CHAT_WINDOW)
                });
                let mut wait = state
                    .blocked_until
                    .map(|until| until.saturating_duration_since(now))
                    .unwrap_or_default();
                if let Some(last) = state.last_send {
                    wait = wait.max(
                        last.checked_add(SEND_INTERVAL)
                            .map(|next| next.saturating_duration_since(now))
                            .unwrap_or_default(),
                    );
                }
                if !state.chats.contains_key(&chat_id) && state.chats.len() >= MAX_RATE_STATE_CHATS
                {
                    let oldest = state
                        .chats
                        .iter()
                        .min_by_key(|(_, sends)| sends.back().copied().unwrap_or(now))
                        .map(|(id, _)| *id);
                    if let Some(id) = oldest {
                        state.chats.remove(&id);
                    }
                }
                {
                    let sends = state.chats.entry(chat_id).or_default();
                    while sends
                        .front()
                        .is_some_and(|sent| now.duration_since(*sent) >= CHAT_WINDOW)
                    {
                        sends.pop_front();
                    }
                    if sends.len() >= CHAT_LIMIT {
                        if let Some(oldest) = sends.front() {
                            wait = wait.max(
                                oldest
                                    .checked_add(CHAT_WINDOW)
                                    .map(|next| next.saturating_duration_since(now))
                                    .unwrap_or_default(),
                            );
                        }
                    }
                }
                let ready = wait.is_zero();
                if ready {
                    state.last_send = Some(now);
                    state.chats.entry(chat_id).or_default().push_back(now);
                    break;
                }
                wait
            };
            tokio::time::sleep(wait).await;
        }
    }

    async fn note_rate_limit(&self, delay: Duration) {
        let mut state = self.rate.lock().await;
        let delay = delay.min(Duration::from_secs(300));
        let Some(until) = Instant::now().checked_add(delay) else {
            return;
        };
        state.blocked_until = Some(
            state
                .blocked_until
                .map(|current| current.max(until))
                .unwrap_or(until),
        );
    }

    async fn send_once(&self, chat_id: i64, text: &str) -> std::result::Result<(), SendFailure> {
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
                SendFailure::Other(anyhow::anyhow!(
                    "Telegram sendMessage: {}",
                    self.sanitize(&error.without_url().to_string())
                ))
            })?;
        let status = response.status();
        let body: TelegramResponse<serde_json::Value> = self
            .json_with_limit(response)
            .await
            .map_err(SendFailure::Other)?;
        if status == StatusCode::TOO_MANY_REQUESTS {
            return Err(SendFailure::RateLimited(
                retry_after(&body).unwrap_or(Duration::from_secs(1)),
            ));
        }
        if !body.ok {
            return Err(SendFailure::Other(anyhow::anyhow!(
                "Telegram sendMessage failed: {}",
                self.sanitize(&body.description.unwrap_or_default())
            )));
        }
        Ok(())
    }
}

fn retry_after<T>(body: &TelegramResponse<T>) -> Option<Duration> {
    body.parameters
        .as_ref()
        .and_then(|parameters| parameters.retry_after)
        .map(Duration::from_secs)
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

    #[test]
    fn retry_after_is_parsed_from_telegram_429() {
        let body: TelegramResponse<serde_json::Value> = serde_json::from_str(
            r#"{"ok":false,"description":"Too Many Requests","parameters":{"retry_after":17}}"#,
        )
        .expect("Telegram 429 body");
        assert_eq!(retry_after(&body), Some(Duration::from_secs(17)));
    }
}
