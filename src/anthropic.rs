use base64::{engine::general_purpose::STANDARD, Engine as _};
use reqwest::Client;
use serde::{Deserialize, Serialize};

const ANTHROPIC_API_URL: &str = "https://api.anthropic.com/v1/messages";
const ANTHROPIC_VERSION: &str = "2023-06-01";

#[derive(Clone)]
pub struct AnthropicClient {
    http: Client,
    api_key: String,
    model: String,
    base_url: String,
}

#[derive(Serialize)]
struct MessagesRequest<'a> {
    model: &'a str,
    max_tokens: u32,
    output_config: OutputConfig<'a>,
    messages: Vec<Message<'a>>,
}

#[derive(Serialize)]
struct OutputConfig<'a> {
    effort: &'a str,
}

#[derive(Serialize)]
struct Message<'a> {
    role: &'a str,
    content: Vec<ContentBlock<'a>>,
}

#[derive(Serialize)]
#[serde(tag = "type")]
enum ContentBlock<'a> {
    #[serde(rename = "image")]
    Image { source: ImageSource<'a> },
    #[serde(rename = "text")]
    Text { text: &'a str },
}

#[derive(Serialize)]
struct ImageSource<'a> {
    #[serde(rename = "type")]
    source_type: &'a str,
    media_type: &'a str,
    data: String,
}

#[derive(Deserialize)]
struct MessagesResponse {
    content: Vec<ResponseContentBlock>,
}

#[derive(Deserialize)]
struct ResponseContentBlock {
    #[serde(rename = "type")]
    block_type: String,
    text: Option<String>,
}

#[derive(Deserialize)]
struct AnthropicErrorEnvelope {
    error: Option<AnthropicErrorDetail>,
}

#[derive(Deserialize)]
struct AnthropicErrorDetail {
    message: Option<String>,
}

impl AnthropicClient {
    pub fn new(api_key: String, model: String) -> Self {
        Self {
            http: Client::new(),
            api_key,
            model,
            base_url: ANTHROPIC_API_URL.to_string(),
        }
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    /// Kirim gambar + prompt ke Anthropic Messages API dan kembalikan teks jawabannya.
    pub async fn read_text_from_image(
        &self,
        prompt: &str,
        media_type: &str,
        image_bytes: &[u8],
    ) -> Result<String, String> {
        if self.api_key.is_empty() {
            return Err("ANTHROPIC_API_KEY is not set in environment variables".to_string());
        }

        let base64_image = STANDARD.encode(image_bytes);

        let payload = MessagesRequest {
            model: &self.model,
            max_tokens: 256,
            output_config: OutputConfig { effort: "low" },
            messages: vec![Message {
                role: "user",
                content: vec![
                    ContentBlock::Image {
                        source: ImageSource {
                            source_type: "base64",
                            media_type,
                            data: base64_image,
                        },
                    },
                    ContentBlock::Text { text: prompt },
                ],
            }],
        };

        let response = self
            .http
            .post(&self.base_url)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("Failed to reach Anthropic API: {e}"))?;

        let status = response.status();
        if !status.is_success() {
            let body_text = response.text().await.unwrap_or_default();
            let detail = serde_json::from_str::<AnthropicErrorEnvelope>(&body_text)
                .ok()
                .and_then(|env| env.error)
                .and_then(|err| err.message)
                .unwrap_or_else(|| {
                    if body_text.is_empty() {
                        status.to_string()
                    } else {
                        body_text
                    }
                });
            return Err(format!("Anthropic API error ({status}): {detail}"));
        }

        let parsed: MessagesResponse = response
            .json()
            .await
            .map_err(|e| format!("Failed to parse Anthropic API response: {e}"))?;

        Ok(extract_text_blocks(&parsed))
    }
}

fn extract_text_blocks(response: &MessagesResponse) -> String {
    response
        .content
        .iter()
        .filter(|block| block.block_type == "text")
        .filter_map(|block| block.text.as_deref())
        .collect::<Vec<_>>()
        .join("")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_and_trims_only_text_blocks() {
        let resp = MessagesResponse {
            content: vec![
                ResponseContentBlock {
                    block_type: "thinking".to_string(),
                    text: Some("ignored".to_string()),
                },
                ResponseContentBlock {
                    block_type: "text".to_string(),
                    text: Some("  SN1234567890 \n".to_string()),
                },
            ],
        };

        assert_eq!(extract_text_blocks(&resp), "SN1234567890");
    }
}
