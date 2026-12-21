use loco_rs::prelude::{AppContext, Error, Result};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default, Debug)]
pub struct Settings {
    pub openrouter_api_key: String,
    pub text_models: Vec<String>,
    pub image_models: Vec<String>,
    #[serde(default)]
    pub evolink_api_key: String,
    #[serde(default)]
    pub evolink_image_models: Vec<String>,
    #[serde(default)]
    pub mix_text_models: Vec<String>,
    #[serde(default)]
    pub mix_image_models: Vec<String>,
    pub old_db_url: String,
    pub backoffice_password: String,
}

impl Settings {
    /// `from_json` unmarshalls our config into a type checked settings struct
    /// # Errors
    ///
    /// If there's an error unmarshalling the values, the app won't start
    /// guaranteed that no bytes were read.
    pub fn from_json(value: &serde_json::Value) -> Result<Self> {
        Ok(serde_json::from_value(value.clone())?)
    }

    /// `from_ctx` reads the `settings` section of the app configuration.
    ///
    /// # Errors
    ///
    /// If the section is missing or does not match [`Settings`].
    pub fn from_ctx(ctx: &AppContext) -> Result<Self> {
        let value = ctx
            .config
            .settings
            .as_ref()
            .ok_or_else(|| Error::Message("Missing settings in config".into()))?;
        Self::from_json(value)
    }
}
