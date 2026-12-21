use std::time::{Duration, Instant};

use async_trait::async_trait;
use base64::{Engine, engine::general_purpose};
use serde::{Deserialize, Serialize};

use super::{openrouter_service::to_webp, traits::ImageGenerator};
use crate::errors::Error;

const EVOLINK_BASE_URL: &str = "https://api.evolink.ai";
const POLL_INTERVAL: Duration = Duration::from_secs(5);
const MAX_WAIT: Duration = Duration::from_mins(15);
/// `EvoLink`'s Midjourney route rejects prompts longer than 1024 characters,
/// counted by character, not tokens or bytes.
const MAX_PROMPT_CHARS: usize = 1024;
const ASPECT_RATIO_FLAG: &str = " --ar 1:1";

/// `EvolinkService` generates images through `EvoLink`, the Provider that serves
/// Midjourney. `EvoLink` is asynchronous: submit a task, poll until it
/// completes, then download one of the result URLs.
pub struct EvolinkService {
    client: reqwest::Client,
    api_key: String,
    model: String,
    base_url: String,
    poll_interval: Duration,
}

#[derive(Serialize)]
struct CreateTaskRequest {
    model: String,
    prompt: String,
    quality: &'static str,
    model_params: ModelParams,
}

#[derive(Serialize)]
struct ModelParams {
    speed: &'static str,
}

#[derive(Deserialize)]
struct CreateTaskResponse {
    id: String,
}

#[derive(Deserialize)]
struct TaskResponse {
    status: String,
    results: Option<Vec<String>>,
    error: Option<TaskError>,
}

#[derive(Deserialize)]
struct TaskError {
    message: String,
}

impl EvolinkService {
    #[must_use]
    pub fn new(api_key: &str, model: &str) -> Self {
        Self::with_base_url(api_key, model, EVOLINK_BASE_URL)
    }

    fn with_base_url(api_key: &str, model: &str, base_url: &str) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .expect("reqwest client builder failed");
        Self {
            client,
            api_key: api_key.to_string(),
            model: model.to_string(),
            base_url: base_url.trim_end_matches('/').to_string(),
            poll_interval: POLL_INTERVAL,
        }
    }

    async fn submit(&self, prompt: &str) -> Result<String, Error> {
        let request = CreateTaskRequest {
            model: self.model.clone(),
            prompt: build_prompt(prompt),
            quality: "standard",
            model_params: ModelParams { speed: "fast" },
        };
        let response = self
            .client
            .post(format!("{}/v1/images/generations", self.base_url))
            .bearer_auth(&self.api_key)
            .json(&request)
            .send()
            .await?;
        let created: CreateTaskResponse = error_if_not_success(response).await?.json().await?;
        Ok(created.id)
    }

    async fn poll_until_done(&self, task_id: &str) -> Result<String, Error> {
        let started = Instant::now();
        loop {
            if started.elapsed() > MAX_WAIT {
                return Err(Error::AIError(format!(
                    "EvoLink task {task_id} did not complete in time"
                )));
            }
            let response = self
                .client
                .get(format!("{}/v1/tasks/{task_id}", self.base_url))
                .bearer_auth(&self.api_key)
                .send()
                .await?;
            let task: TaskResponse = error_if_not_success(response).await?.json().await?;
            match task.status.as_str() {
                "completed" => {
                    let urls = task.results.unwrap_or_default();
                    if urls.is_empty() {
                        return Err(Error::AIError(
                            "EvoLink task completed without images".to_string(),
                        ));
                    }
                    return Ok(urls[fastrand::usize(..urls.len())].clone());
                }
                "failed" => {
                    let message = task.error.map(|e| e.message).unwrap_or_default();
                    return Err(Error::AIError(format!("EvoLink task failed: {message}")));
                }
                _ => tokio::time::sleep(self.poll_interval).await,
            }
        }
    }

    async fn download(&self, url: &str) -> Result<Vec<u8>, Error> {
        let response = self.client.get(url).send().await?;
        Ok(error_if_not_success(response)
            .await?
            .bytes()
            .await?
            .to_vec())
    }
}

/// `build_prompt` appends the aspect-ratio flag and trims the text so the
/// whole prompt fits `EvoLink`'s 1024-character limit. Longer saved prompts
/// are cut at the last whole word instead of failing the whole generation.
/// `--` and `::` are removed, since Midjourney reads them as parameters.
fn build_prompt(prompt: &str) -> String {
    let text_budget = MAX_PROMPT_CHARS - ASPECT_RATIO_FLAG.chars().count();
    let text = prompt.replace("--", " ").replace("::", " ");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = match text.char_indices().nth(text_budget) {
        None => text.as_str(),
        Some((cut, _)) => text[..cut]
            .rsplit_once(' ')
            .map_or(&text[..cut], |(whole_words, _)| whole_words),
    };
    format!("{text}{ASPECT_RATIO_FLAG}")
}

async fn error_if_not_success(response: reqwest::Response) -> Result<reqwest::Response, Error> {
    if response.status().is_success() {
        return Ok(response);
    }
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    Err(Error::AIError(format!(
        "EvoLink API error {status}: {body}"
    )))
}

#[async_trait]
impl ImageGenerator for EvolinkService {
    async fn generate(&self, prompt: &str) -> Result<String, Error> {
        let task_id = self.submit(prompt).await?;
        let image_url = self.poll_until_done(&task_id).await?;
        let image_bytes = self.download(&image_url).await?;
        let webp_bytes = to_webp(&image_bytes)?;
        Ok(general_purpose::STANDARD.encode(&webp_bytes))
    }

    fn model_name(&self) -> String {
        format!("EvoLink: {}", self.model)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{header, method, path},
    };

    #[test]
    fn build_prompt_keeps_short_prompts_intact() {
        let built = build_prompt("a rusty canvas");
        assert_eq!(built, "a rusty canvas --ar 1:1");
    }

    #[test]
    fn build_prompt_trims_overlong_prompts_to_the_evolink_limit() {
        let long = format!(
            "'Mixed-media painting on watercolor paper. {}'",
            "joyous motion ".repeat(80)
        );
        assert!(long.chars().count() > MAX_PROMPT_CHARS);

        let built = build_prompt(&long);
        assert!(built.chars().count() <= MAX_PROMPT_CHARS);
        assert!(
            built.ends_with(&format!("motion{ASPECT_RATIO_FLAG}")),
            "{built}"
        );
    }

    #[test]
    fn build_prompt_removes_midjourney_parameter_syntax() {
        let built = build_prompt("etching of a pier --stop 50 with weights::2");
        assert_eq!(built, "etching of a pier stop 50 with weights 2 --ar 1:1");
    }

    fn service(server: &MockServer) -> EvolinkService {
        let mut svc = EvolinkService::with_base_url("sk-evo-test-key", "mj-v8.1", &server.uri());
        svc.poll_interval = Duration::from_millis(1);
        svc
    }

    fn one_pixel_png() -> Vec<u8> {
        let mut buffer = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(1, 1, image::Rgb([255, 0, 0]))
            .write_to(&mut buffer, image::ImageFormat::Png)
            .unwrap();
        buffer.into_inner()
    }

    #[tokio::test]
    async fn generate_submits_polls_and_returns_base64_webp() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/images/generations"))
            .and(header("authorization", "Bearer sk-evo-test-key"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "task-unified-1",
                "status": "pending",
                "progress": 0
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/tasks/task-unified-1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "task-unified-1",
                "status": "completed",
                "progress": 100,
                "results": [format!("{}/img/one.png", server.uri())]
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/img/one.png"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(one_pixel_png()))
            .mount(&server)
            .await;

        let result = ImageGenerator::generate(&service(&server), "a rusty canvas")
            .await
            .unwrap();

        let bytes = general_purpose::STANDARD.decode(&result).unwrap();
        assert!(bytes.starts_with(b"RIFF"), "expected WebP bytes");

        let requests = server.received_requests().await.unwrap();
        let body = String::from_utf8(requests[0].body.clone()).unwrap();
        assert!(body.contains("mj-v8.1"), "{body}");
        assert!(body.contains("a rusty canvas --ar 1:1"), "{body}");
    }

    #[tokio::test]
    async fn generate_polls_until_completed() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/images/generations"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "task-unified-2",
                "status": "pending"
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/tasks/task-unified-2"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "task-unified-2",
                "status": "processing",
                "progress": 40
            })))
            .up_to_n_times(1)
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/tasks/task-unified-2"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "task-unified-2",
                "status": "completed",
                "results": [format!("{}/img/two.png", server.uri())]
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/img/two.png"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(one_pixel_png()))
            .mount(&server)
            .await;

        let result = ImageGenerator::generate(&service(&server), "prompt").await;
        assert!(result.is_ok(), "{result:?}");
    }

    #[tokio::test]
    async fn generate_fails_when_task_fails() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/images/generations"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "task-unified-3",
                "status": "pending"
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/tasks/task-unified-3"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "task-unified-3",
                "status": "failed",
                "error": {"code": "content_policy_violation", "message": "blocked by safety filters"}
            })))
            .mount(&server)
            .await;

        let err = ImageGenerator::generate(&service(&server), "prompt")
            .await
            .err()
            .unwrap();
        assert!(
            err.to_string().contains("blocked by safety filters"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn generate_fails_when_completed_without_images() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/images/generations"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "task-unified-4",
                "status": "pending"
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/tasks/task-unified-4"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "task-unified-4",
                "status": "completed",
                "results": []
            })))
            .mount(&server)
            .await;

        let err = ImageGenerator::generate(&service(&server), "prompt")
            .await
            .err()
            .unwrap();
        assert!(err.to_string().contains("without images"), "{err}");
    }

    #[tokio::test]
    async fn generate_maps_submit_api_errors() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/images/generations"))
            .respond_with(ResponseTemplate::new(402).set_body_json(serde_json::json!({
                "error": {"code": "insufficient_quota", "message": "Insufficient quota"}
            })))
            .mount(&server)
            .await;

        let err = ImageGenerator::generate(&service(&server), "prompt")
            .await
            .err()
            .unwrap();
        assert!(err.to_string().contains("EvoLink"), "{err}");
        assert!(err.to_string().contains("402"), "{err}");
    }
}
