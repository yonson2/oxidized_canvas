use async_trait::async_trait;

use crate::errors::Error;

#[async_trait]
pub trait ImageGenerator: Send + Sync {
    /// generate takes a prompt and returns a Base64 encoding of the image in WebP format.
    async fn generate(&self, prompt: &str) -> Result<String, Error>;
    fn model_name(&self) -> String;
}

#[async_trait]
pub trait TextGenerator: Send + Sync {
    /// generate takes a prompt and returns a text response from AI.
    async fn generate(&self, prompt: &str) -> Result<String, Error>;
    fn model_name(&self) -> String;
}
