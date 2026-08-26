# Midjourney joins the image Model Pool via EvoLink

Midjourney has no official API and OpenRouter does not carry it. EvoLink is added as a second Provider serving the `mj-v8.1` Model only: `EvolinkService` implements `ImageGenerator` against EvoLink's async task API (submit, poll, download one of the four result images at random). `ServiceProvider::random_img_service` draws across two pools — OpenRouter `image_models` and EvoLink `evolink_image_models` — and the EvoLink pool joins the draw only when `EVOLINK_API_KEY` is configured.

## Considered Options

- **Apiframe** — runs Midjourney V8.2 (EvoLink has V8.1) and is the longer-established Midjourney relay, but costs slightly more per request (~$0.10 vs ~$0.08 standard tier) with an equivalent API shape. Chosen against on price.
- **One pool with provider prefixes** (e.g. `evolink/mj-v8.1` inside `image_models`) — a single list, but every entry would need parsing and validation against two client types. Rejected in favor of one pool per Provider.
- **Midjourney variant routes** (variation, remix, canvas edit) — exposed by EvoLink, but no flow needs them yet; only the generate route is wired.

## Consequences

- Two API keys and two billing relationships: `OPENROUTER_API_KEY` and `EVOLINK_API_KEY` (the latter required in production).
- EvoLink is asynchronous: when Midjourney is drawn, a generation takes roughly one to two minutes. The poll loop gives up after 15 minutes; EvoLink documents a ~20 minute task timeout.
- EvoLink result URLs expire after 30 days; images are downloaded and stored as WebP immediately, so expiry does not affect the Gallery.
