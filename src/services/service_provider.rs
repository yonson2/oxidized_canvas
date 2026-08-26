use super::ai::{
    evolink_service::EvolinkService,
    openrouter_service::OpenRouterService,
    traits::{ImageGenerator, TextGenerator},
};
use crate::{common::settings::Settings, errors::Error};

/// The optional explicit model choices for a generation flow. `None` means
/// draw at random from the relevant Model Pool.
#[derive(Debug, Default, Clone)]
pub struct ModelChoice {
    pub text_model: Option<String>,
    pub image_model: Option<String>,
}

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

fn txt_service(
    pool: &[String],
    kind: &str,
    api_key: &str,
    model: Option<&str>,
) -> Result<OpenRouterService, Error> {
    let model = match model {
        Some(requested) => {
            let requested = requested.trim();
            if !pool.iter().any(|m| m == requested) {
                return Err(Error::AIError(format!(
                    "'{requested}' is not in the configured {kind} model pool"
                )));
            }
            requested.to_string()
        }
        None => draw(pool)
            .ok_or_else(|| Error::AIError(format!("No {kind} models configured")))?
            .to_string(),
    };
    if !is_configured(api_key, OPENROUTER_PLACEHOLDER) {
        return Err(Error::AIError(
            "OpenRouter API key is not configured".to_string(),
        ));
    }
    OpenRouterService::new(api_key, &model)
}

fn img_service(
    settings: &Settings,
    openrouter_pool: &[String],
    evolink_pool: &[String],
    model: Option<&str>,
) -> Result<Box<dyn ImageGenerator + Send>, Error> {
    if let Some(requested) = model {
        let requested = requested.trim();
        if openrouter_pool.iter().any(|m| m == requested) {
            if !is_configured(&settings.openrouter_api_key, OPENROUTER_PLACEHOLDER) {
                return Err(Error::AIError(
                    "OpenRouter API key is not configured".to_string(),
                ));
            }
            return Ok(Box::new(OpenRouterService::new(
                &settings.openrouter_api_key,
                requested,
            )?));
        }
        if evolink_pool.iter().any(|m| m == requested) {
            return Ok(Box::new(EvolinkService::new(
                &settings.evolink_api_key,
                requested,
            )));
        }
        return Err(Error::AIError(format!(
            "'{requested}' is not in the configured image model pool"
        )));
    }

    let total = openrouter_pool.len() + evolink_pool.len();
    if total == 0 {
        return Err(Error::AIError("No image models configured".to_string()));
    }
    let pick = fastrand::usize(..total);
    if let Some(model) = openrouter_pool.get(pick) {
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
    let model = &evolink_pool[pick - openrouter_pool.len()];
    Ok(Box::new(EvolinkService::new(
        &settings.evolink_api_key,
        model,
    )))
}

impl ServiceProvider {
    /// `random_img_service` draws a Model from the image Model Pools and returns
    /// a generator bound to it. `EvoLink` Models join the draw only when the
    /// `EvoLink` key is configured.
    ///
    /// # Errors
    ///
    /// If every image Model Pool is empty, or the `OpenRouter` key is not configured.
    pub fn random_img_service(
        settings: &Settings,
    ) -> Result<Box<dyn ImageGenerator + Send>, Error> {
        Self::img_service_for(settings, None)
    }

    /// `random_txt_service` draws a Model from the text Model Pool and returns
    /// a generator bound to it.
    ///
    /// # Errors
    ///
    /// If the text Model Pool is empty, or the `OpenRouter` key is not configured.
    pub fn random_txt_service(settings: &Settings) -> Result<Box<dyn TextGenerator + Send>, Error> {
        Self::txt_service_for(settings, None)
    }

    /// `img_service_for` returns a generator bound to `model` when given; it
    /// must be a member of the art image Model Pool (`EvoLink` Models included
    /// only when keyed). Without a model it draws at random from that pool.
    ///
    /// # Errors
    ///
    /// If the model is not in the pool, the effective pools are empty, or the
    /// matching API key is not configured.
    pub fn img_service_for(
        settings: &Settings,
        model: Option<&str>,
    ) -> Result<Box<dyn ImageGenerator + Send>, Error> {
        let evolink_pool = Self::evolink_pool(settings);
        img_service(settings, &settings.image_models, evolink_pool, model)
    }

    /// `txt_service_for` returns a text generator bound to `model` when given;
    /// it must be a member of the art text Model Pool. Without a model it
    /// draws at random from that pool.
    ///
    /// # Errors
    ///
    /// If the model is not in the pool, the pool is empty, or the `OpenRouter`
    /// key is not configured.
    pub fn txt_service_for(
        settings: &Settings,
        model: Option<&str>,
    ) -> Result<Box<dyn TextGenerator + Send>, Error> {
        Ok(Box::new(txt_service(
            &settings.text_models,
            "text",
            &settings.openrouter_api_key,
            model,
        )?))
    }

    /// `mix_img_service_for` behaves like `img_service_for` but validates
    /// against and draws from the effective Mix image Model Pool (the mix
    /// pool when one is configured, otherwise the default image pools).
    ///
    /// # Errors
    ///
    /// If the model is not in the pool, the effective pools are empty, or the
    /// `OpenRouter` key is not configured.
    pub fn mix_img_service_for(
        settings: &Settings,
        model: Option<&str>,
    ) -> Result<Box<dyn ImageGenerator + Send>, Error> {
        if settings.mix_image_models.is_empty() {
            return Self::img_service_for(settings, model);
        }
        img_service(settings, &settings.mix_image_models, &[], model)
    }

    /// `mix_txt_service_for` behaves like `txt_service_for` but validates
    /// against and draws from the effective Mix text Model Pool (the mix pool
    /// when one is configured, otherwise the default text pool).
    ///
    /// # Errors
    ///
    /// If the model is not in the pool, the effective pool is empty, or the
    /// `OpenRouter` key is not configured.
    pub fn mix_txt_service_for(
        settings: &Settings,
        model: Option<&str>,
    ) -> Result<Box<dyn TextGenerator + Send>, Error> {
        Ok(Box::new(txt_service(
            Self::txt_pool(settings),
            "text",
            &settings.openrouter_api_key,
            model,
        )?))
    }

    /// `mix_img_service` draws a Model at random for the Mix flow: from the mix
    /// image Model Pool when one is configured, otherwise from the default
    /// image Model Pools (`EvoLink` Models included only when keyed).
    ///
    /// # Errors
    ///
    /// If the effective image Model Pools are empty, or the `OpenRouter` key is not configured.
    pub fn mix_img_service(settings: &Settings) -> Result<Box<dyn ImageGenerator + Send>, Error> {
        Self::mix_img_service_for(settings, None)
    }

    /// `mix_txt_service` draws a Model at random for the Mix flow: from the mix
    /// text Model Pool when one is configured, otherwise from the default text
    /// Model Pool.
    ///
    /// # Errors
    ///
    /// If the effective text Model Pool is empty, or the `OpenRouter` key is not configured.
    pub fn mix_txt_service(settings: &Settings) -> Result<Box<dyn TextGenerator + Send>, Error> {
        Self::mix_txt_service_for(settings, None)
    }

    /// `image_pool` lists every image Model eligible for art regeneration:
    /// the `OpenRouter` pool plus the `EvoLink` pool when keyed.
    #[must_use]
    pub fn image_pool(settings: &Settings) -> Vec<String> {
        let mut pool = settings.image_models.clone();
        pool.extend_from_slice(Self::evolink_pool(settings));
        pool
    }

    /// `mix_image_pool` lists every image Model eligible for mix regeneration:
    /// the mix pool when one is configured, otherwise `image_pool`.
    #[must_use]
    pub fn mix_image_pool(settings: &Settings) -> Vec<String> {
        if settings.mix_image_models.is_empty() {
            Self::image_pool(settings)
        } else {
            settings.mix_image_models.clone()
        }
    }

    /// `text_pool` lists every text Model eligible for art regeneration.
    #[must_use]
    pub fn text_pool(settings: &Settings) -> Vec<String> {
        settings.text_models.clone()
    }

    /// `mix_text_pool` lists every text Model eligible for mix regeneration:
    /// the mix pool when one is configured, otherwise the default text pool.
    #[must_use]
    pub fn mix_text_pool(settings: &Settings) -> Vec<String> {
        Self::txt_pool(settings).to_vec()
    }

    fn evolink_pool(settings: &Settings) -> &[String] {
        if is_configured(&settings.evolink_api_key, EVOLINK_PLACEHOLDER) {
            settings.evolink_image_models.as_slice()
        } else {
            &[]
        }
    }

    const fn txt_pool(settings: &Settings) -> &[String] {
        if settings.mix_text_models.is_empty() {
            settings.text_models.as_slice()
        } else {
            settings.mix_text_models.as_slice()
        }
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

    #[test]
    fn txt_service_for_returns_the_chosen_model() {
        let s = settings(
            vec!["text/a".to_string(), "text/b".to_string()],
            vec!["image/x".to_string()],
        );
        let generator = ServiceProvider::txt_service_for(&s, Some("text/b")).unwrap();
        assert_eq!(generator.model_name(), "OpenRouter: text/b");
    }

    #[test]
    fn txt_service_for_rejects_a_non_member() {
        let s = settings(vec!["text/a".to_string()], vec!["image/x".to_string()]);
        let err = ServiceProvider::txt_service_for(&s, Some("text/rogue"))
            .err()
            .unwrap();
        assert!(err.to_string().contains("text/rogue"), "{err}");
    }

    #[test]
    fn img_service_for_returns_the_chosen_openrouter_model() {
        let s = settings(
            vec!["text/x".to_string()],
            vec!["image/a".to_string(), "image/b".to_string()],
        );
        let generator = ServiceProvider::img_service_for(&s, Some("image/b")).unwrap();
        assert_eq!(generator.model_name(), "OpenRouter: image/b");
    }

    #[test]
    fn img_service_for_returns_the_chosen_evolink_model() {
        let mut s = settings(vec!["text/x".to_string()], vec!["image/a".to_string()]);
        s.evolink_api_key = "sk-evo-test-key".to_string();
        s.evolink_image_models = vec!["mj-v8.1".to_string()];
        let generator = ServiceProvider::img_service_for(&s, Some("mj-v8.1")).unwrap();
        assert_eq!(generator.model_name(), "EvoLink: mj-v8.1");
    }

    #[test]
    fn img_service_for_rejects_an_evolink_model_without_key() {
        let s = settings(vec!["text/x".to_string()], vec!["image/a".to_string()]);
        let err = ServiceProvider::img_service_for(&s, Some("mj-v8.1"))
            .err()
            .unwrap();
        assert!(err.to_string().contains("mj-v8.1"), "{err}");
    }

    #[test]
    fn img_service_for_rejects_a_non_member() {
        let s = settings(vec!["text/x".to_string()], vec!["image/a".to_string()]);
        let err = ServiceProvider::img_service_for(&s, Some("image/rogue"))
            .err()
            .unwrap();
        assert!(err.to_string().contains("image/rogue"), "{err}");
    }

    #[test]
    fn mix_service_for_validates_against_mix_pools_when_set() {
        let s = Settings {
            openrouter_api_key: "sk-or-test-key".to_string(),
            text_models: vec!["text/default".to_string()],
            image_models: vec!["image/default".to_string()],
            mix_text_models: vec!["text/mix-only".to_string()],
            ..Default::default()
        };
        assert_eq!(
            ServiceProvider::mix_txt_service_for(&s, Some("text/mix-only"))
                .unwrap()
                .model_name(),
            "OpenRouter: text/mix-only"
        );
        let err = ServiceProvider::mix_txt_service_for(&s, Some("text/default"))
            .err()
            .unwrap();
        assert!(err.to_string().contains("text/default"), "{err}");
    }

    #[test]
    fn mix_txt_service_for_falls_back_to_default_pool() {
        let s = settings(
            vec!["text/fallback".to_string()],
            vec!["image/x".to_string()],
        );
        assert_eq!(
            ServiceProvider::mix_txt_service_for(&s, Some("text/fallback"))
                .unwrap()
                .model_name(),
            "OpenRouter: text/fallback"
        );
    }

    #[test]
    fn pools_list_eligible_models_for_dropdowns() {
        let mut s = settings(
            vec!["text/a".to_string(), "text/b".to_string()],
            vec!["image/a".to_string()],
        );
        s.evolink_api_key = "sk-evo-test-key".to_string();
        s.evolink_image_models = vec!["mj-v8.1".to_string()];
        s.mix_text_models = vec!["text/mix".to_string()];

        assert_eq!(ServiceProvider::text_pool(&s), vec!["text/a", "text/b"]);
        assert_eq!(ServiceProvider::image_pool(&s), vec!["image/a", "mj-v8.1"]);
        assert_eq!(ServiceProvider::mix_text_pool(&s), vec!["text/mix"]);
        assert_eq!(
            ServiceProvider::mix_image_pool(&s),
            vec!["image/a", "mj-v8.1"]
        );

        s.mix_image_models = vec!["image/mix".to_string()];
        assert_eq!(ServiceProvider::mix_image_pool(&s), vec!["image/mix"]);
    }
}
