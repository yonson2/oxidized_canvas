use super::ai::{
    evolink_service::EvolinkService,
    openrouter_service::OpenRouterService,
    traits::{ImageGenerator, TextGenerator},
};
use crate::{common::settings::Settings, errors::Error};

pub struct ServiceProvider {}

const OPENROUTER_PLACEHOLDER: &str = "openrouter_api_key_goes_here";
const EVOLINK_PLACEHOLDER: &str = "evolink_api_key_goes_here";

fn is_configured(key: &str, placeholder: &str) -> bool {
    let key = key.trim();
    !key.is_empty() && key != placeholder
}

fn draw(pool: &[String]) -> Option<&str> {
    if pool.is_empty() {
        return None;
    }
    pool.get(fastrand::usize(..pool.len())).map(String::as_str)
}

fn draw_service(pool: &[String], kind: &str, api_key: &str) -> Result<OpenRouterService, Error> {
    let model = draw(pool)
        .ok_or_else(|| Error::AIError(format!("No {kind} models configured")))?;
    if !is_configured(api_key, OPENROUTER_PLACEHOLDER) {
        return Err(Error::AIError(
            "OpenRouter API key is not configured".to_string(),
        ));
    }
    OpenRouterService::new(api_key, model)
}

impl ServiceProvider {
    /// `random_img_service` draws a Model from the image Model Pools and returns
    /// a generator bound to it. EvoLink Models join the draw only when the
    /// EvoLink key is configured.
    ///
    /// # Errors
    ///
    /// If every image Model Pool is empty, or the OpenRouter key is not configured.
    pub fn random_img_service(settings: &Settings) -> Result<Box<dyn ImageGenerator + Send>, Error> {
        let evolink_models = if is_configured(&settings.evolink_api_key, EVOLINK_PLACEHOLDER) {
            settings.evolink_image_models.as_slice()
        } else {
            &[]
        };
        let total = settings.image_models.len() + evolink_models.len();
        if total == 0 {
            return Err(Error::AIError("No image models configured".to_string()));
        }
        let pick = fastrand::usize(..total);
        if let Some(model) = settings.image_models.get(pick) {
            if !is_configured(&settings.openrouter_api_key, OPENROUTER_PLACEHOLDER) {
                return Err(Error::AIError(
                    "OpenRouter API key is not configured".to_string(),
                ));
            }
            return Ok(Box::new(OpenRouterService::new(
                &settings.openrouter_api_key,
                model,
            )?));
        }
        let model = &evolink_models[pick - settings.image_models.len()];
        Ok(Box::new(EvolinkService::new(
            &settings.evolink_api_key,
            model,
        )))
    }

    /// `random_txt_service` draws a Model from the text Model Pool and returns
    /// a generator bound to it.
    ///
    /// # Errors
    ///
    /// If the text Model Pool is empty, or the OpenRouter key is not configured.
    pub fn random_txt_service(settings: &Settings) -> Result<Box<dyn TextGenerator + Send>, Error> {
        Ok(Box::new(draw_service(
            &settings.text_models,
            "text",
            &settings.openrouter_api_key,
        )?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(text_models: Vec<String>, image_models: Vec<String>) -> Settings {
        Settings {
            openrouter_api_key: "sk-or-test-key".to_string(),
            text_models,
            image_models,
            ..Default::default()
        }
    }

    #[test]
    fn random_img_service_draws_the_only_image_model() {
        let s = settings(
            vec!["text/only-model".to_string()],
            vec!["image/only-model".to_string()],
        );
        let generator = ServiceProvider::random_img_service(&s).unwrap();
        assert_eq!(generator.model_name(), "OpenRouter: image/only-model");
    }

    #[test]
    fn random_txt_service_draws_the_only_text_model() {
        let s = settings(
            vec!["text/only-model".to_string()],
            vec!["image/only-model".to_string()],
        );
        let generator = ServiceProvider::random_txt_service(&s).unwrap();
        assert_eq!(generator.model_name(), "OpenRouter: text/only-model");
    }

    #[test]
    fn random_img_service_draws_a_pool_member() {
        let pool = vec![
            "image/a".to_string(),
            "image/b".to_string(),
            "image/c".to_string(),
        ];
        let s = settings(vec!["text/x".to_string()], pool.clone());
        let generator = ServiceProvider::random_img_service(&s).unwrap();
        let name = generator.model_name();
        assert!(
            pool.iter().any(|m| name == format!("OpenRouter: {m}")),
            "drew {name}, expected a pool member"
        );
    }

    #[test]
    fn random_img_service_fails_when_image_pool_empty() {
        let s = settings(vec!["text/x".to_string()], vec![]);
        let err = ServiceProvider::random_img_service(&s).err().unwrap();
        assert!(err.to_string().contains("image"), "{err}");
    }

    #[test]
    fn random_txt_service_fails_when_text_pool_empty() {
        let s = settings(vec![], vec!["image/x".to_string()]);
        let err = ServiceProvider::random_txt_service(&s).err().unwrap();
        assert!(err.to_string().contains("text"), "{err}");
    }

    #[test]
    fn factories_fail_when_api_key_is_a_placeholder() {
        for bad_key in ["", "openrouter_api_key_goes_here"] {
            let mut s = settings(vec!["text/x".to_string()], vec!["image/x".to_string()]);
            s.openrouter_api_key = bad_key.to_string();
            assert!(
                ServiceProvider::random_img_service(&s).is_err(),
                "img factory accepted key {bad_key:?}"
            );
            assert!(
                ServiceProvider::random_txt_service(&s).is_err(),
                "txt factory accepted key {bad_key:?}"
            );
        }
    }

    #[test]
    fn random_img_service_draws_from_evolink_pool_when_configured() {
        let mut s = settings(vec!["text/x".to_string()], vec![]);
        s.evolink_api_key = "sk-evo-test-key".to_string();
        s.evolink_image_models = vec!["mj-v8.1".to_string()];
        let generator = ServiceProvider::random_img_service(&s).unwrap();
        assert_eq!(generator.model_name(), "EvoLink: mj-v8.1");
    }

    #[test]
    fn random_img_service_skips_evolink_pool_without_key() {
        for bad_key in ["", "evolink_api_key_goes_here"] {
            let mut s = settings(vec!["text/x".to_string()], vec![]);
            s.evolink_api_key = bad_key.to_string();
            s.evolink_image_models = vec!["mj-v8.1".to_string()];
            let err = ServiceProvider::random_img_service(&s).err().unwrap();
            assert!(err.to_string().contains("image"), "{err}");
        }
    }

    #[test]
    fn random_img_service_draws_across_both_pools() {
        let mut s = settings(vec!["text/x".to_string()], vec!["image/x".to_string()]);
        s.evolink_api_key = "sk-evo-test-key".to_string();
        s.evolink_image_models = vec!["mj-v8.1".to_string()];
        let name = ServiceProvider::random_img_service(&s)
            .unwrap()
            .model_name();
        assert!(
            name == "OpenRouter: image/x" || name == "EvoLink: mj-v8.1",
            "drew {name}"
        );
    }
}
