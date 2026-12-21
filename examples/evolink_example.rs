use std::{env, process, time::Instant};

use base64::{Engine, engine::general_purpose};
use oxidized_canvas::services::ai::{evolink_service::EvolinkService, traits::ImageGenerator};

const EVOLINK_BASE_URL: &str = "https://api.evolink.ai";
const PLACEHOLDER_KEY: &str = "evolink_api_key_goes_here";
const MODEL: &str = "mj-v8.2";

#[tokio::main]
async fn main() {
    println!("---EvoLink / Midjourney Example---");

    let key = match env::var("EVOLINK_API_KEY") {
        Ok(k) if !k.trim().is_empty() && k.trim() != PLACEHOLDER_KEY => k,
        _ => {
            println!("EVOLINK_API_KEY is missing or still the placeholder.");
            println!(
                "Run me with a real key:  EVOLINK_API_KEY=sk-... cargo run --example evolink_example"
            );
            process::exit(1);
        }
    };

    // Stage 1: auth check. Free, costs no generation.
    // A rejected key answers 401 Unauthorized in about a second.
    println!("\n[1/2] Checking API key...");
    let probe_url = format!("{EVOLINK_BASE_URL}/v1/tasks/00000000-0000-0000-0000-000000000000");
    let started = Instant::now();
    let probe = reqwest::Client::new()
        .get(&probe_url)
        .bearer_auth(key.trim())
        .send()
        .await;

    match probe {
        Ok(resp) => {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            println!(
                "EvoLink answered {} after {:.1}s",
                status,
                started.elapsed().as_secs_f32()
            );
            let short_body: String = body.chars().take(300).collect();
            println!("Body: {short_body}");
            if status == reqwest::StatusCode::UNAUTHORIZED {
                println!(
                    "\nVERDICT: key is REJECTED. This is what breaks image-only regeneration."
                );
                process::exit(2);
            }
            if status.as_u16() == 404 {
                println!("404 = expected here: the probed task ID is fictional.");
            }
            println!("Key was ACCEPTED (anything other than 401 means auth passed).");
        }
        Err(e) => {
            println!("Could not reach EvoLink: {e}");
            println!("Continuing to the generation test anyway...");
        }
    }

    // Stage 2: full Midjourney generation through the app's own EvolinkService.
    // Pass your own prompt as the first CLI argument to bisect parameter faults:
    //   cargo run --example evolink_example -- "$(cat /tmp/openc/failing_prompt.txt)"
    let prompt: String = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "A photorealistic image of a cat programming on a laptop".to_string());
    println!("\n[2/2] Generating an image through EvolinkService ({MODEL})...");
    println!("Prompt is {} bytes.", prompt.len());
    let service = EvolinkService::new(&key, MODEL);
    println!("Using model: {}", service.model_name());

    let started = Instant::now();
    match service.generate(&prompt).await {
        Ok(base64_image) => {
            println!(
                "Generated image in {:.1}s.",
                started.elapsed().as_secs_f32()
            );
            save_image(&base64_image, "evolink_image.webp");
        }
        Err(e) => {
            println!(
                "Generation failed after {:.1}s: {e}",
                started.elapsed().as_secs_f32()
            );
            process::exit(3);
        }
    }
}

fn save_image(base64_string: &str, filename: &str) {
    match general_purpose::STANDARD.decode(base64_string) {
        Ok(image_bytes) => {
            std::fs::write(filename, image_bytes).expect("Failed to write file");
            println!("Image saved to {filename}");
        }
        Err(e) => {
            println!("Error decoding base64 string: {e}");
        }
    }
}
