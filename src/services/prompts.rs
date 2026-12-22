//! The meta-prompts sent to the text model, and the parsing of its replies.
//!
//! Range comes from code, not from asking the model to "be original": each
//! new piece gets a [`Brief`] drawn at random from a small taxonomy, and the
//! recent pieces are listed only as things to steer away from.

use super::ai::traits::TextGenerator;
use crate::errors::Error;

/// Hard cap on a title. The prompt asks for 27 characters; this leaves room
/// for models that miscount, and rejects replies that ignored the limit.
const MAX_TITLE_CHARS: usize = 40;
/// One retry when a reply breaks the output contract.
const MAX_ATTEMPTS: usize = 2;
/// Share of briefs that ask for a photograph.
const PHOTO_SHARE: f32 = 0.2;

const CRAFT: &str = r#"- Make it specific and material. A particular subject at a particular moment is worth a second look. A generic scene is not.
- Open with the medium and technique. Then give the subject and what it is doing, the setting, the composition in a square frame, the light (its source and direction), a palette of two to four named colours, and the surface texture. For a photograph, give the camera, lens, depth of field and film or grain.
- Describe only what can be seen. Turn a feeling into a visible cue: not "melancholy" but "slumped shoulders under a rain-dark coat".
- Commit to one clear mood. Quiet, plain, austere, funny and uneasy are as welcome as beautiful. Restraint often beats spectacle.
- Depict one world that someone could witness. Avoid stock AI-art tropes: things that melt, float or turn into other things, glowing or bioluminescent effects, cosmic swirls, ethereal dreamscapes.
- Do not name living artists. Name a movement, school, period or technique instead. Name a historical artist only when the technique matches too.
- State everything in positive terms ("an empty plaza", not "no people"). Do not add quality tags such as 8K or masterpiece. Keep any writing in the scene unreadable.
- Write one plain paragraph of 50 to 120 words and under 900 characters, because some image models cut longer text. Do not use quotation marks or model syntax such as --ar or weights."#;

const IMAGE_PROMPT: &str = "You are choosing the next artwork for Imaginary Gallery, an endless online gallery of AI-generated art. Visitors move from one piece to the next. The gallery works only when each new piece is clearly different from the ones before it and is worth stopping for on its own. Your text goes straight to a text-to-image model with no human edit, so every word must describe something the model can draw.

<recent_works>
The latest pieces in the gallery, listed so you can steer away from them. Do not reuse their subject, setting, medium, palette or named artists.
{{RECENT}}
</recent_works>

<brief>
A direction drawn at random for this piece. Follow it, and choose the exact subject, moment and details yourself.
{{BRIEF}}
</brief>

<craft>
{{CRAFT}}
</craft>

Based on the recent works and the brief above, consider three quite different ideas. Pick the one that is least like the recent works while still making a strong image, and write its full prompt.

Put the final prompt inside <prompt></prompt> tags. Anything outside the tags is discarded.";

const MIX_PROMPT: &str = "You are making a new artwork for Imaginary Gallery, an endless online gallery of AI-generated art. A visitor chose the works below and asked for one new piece that grows out of all of them. It must read as a single work made by one artist in one sitting, not as a collage of the sources. Your text goes straight to a text-to-image model with no human edit, so every word must describe something the model can draw.

<source_works>
{{SOURCES}}
</source_works>

<blend>
- Choose one medium and one lighting setup, even when the sources differ.
- Find what connects the sources: a shared motif, mood, colour or idea. Build the piece around it.
- Take the strongest motif from one source, the palette or light from another, and the mood from a third. Leave out everything that does not serve one clear image.
</blend>

<craft>
{{CRAFT}}
</craft>

Put the final prompt inside <prompt></prompt> tags. Anything outside the tags is discarded.";

const TITLE_PROMPT: &str = "You are naming a new piece in Imaginary Gallery, an online gallery of AI-generated art. The title sits on a small card under the image.

<description>
{{DESCRIPTION}}
</description>

<recent_titles>
Titles already on the walls. Do not echo their words or their structure.
{{TITLES}}
</recent_titles>

Give the title a working artist would give. Use plain, concrete words. It may name a place, a time, a person or a small fact that the image does not show, so that it adds something the image does not say outright. Keep it to 27 characters or fewer, because the card is small; two or three words is ideal. Do not name an artist or the medium. Avoid alliteration, portmanteaus and stock words such as Echoes, Whispers, Celestial, Ethereal, Symphony or Dreams.

Put the title alone inside <title></title> tags. Anything outside the tags is discarded.";

const MEDIUMS: &[&str] = &[
    "oil on linen",
    "egg tempera on panel",
    "gouache on toned paper",
    "watercolour on cold-pressed paper",
    "sumi ink on rice paper",
    "woodblock print",
    "etching",
    "lithograph poster",
    "risograph print",
    "charcoal drawing",
    "pastel on sanded paper",
    "embroidery on linen",
    "glazed ceramic tile",
    "cut-paper collage",
    "fresco",
    "linocut",
];
const TRADITIONS: &[&str] = &[
    "Song dynasty landscape painting",
    "Mughal miniature",
    "Edo-period ukiyo-e",
    "Flemish Primitive",
    "Dutch Golden Age",
    "Ethiopian illuminated manuscript",
    "Mexican muralism",
    "Russian Constructivism",
    "Bauhaus",
    "Harlem Renaissance",
    "Gutai",
    "Arte Povera",
    "Persian carpet design",
    "Nabis intimism",
    "Swiss International Style",
];
const PHOTO_PROCESSES: &[&str] = &[
    "35mm black-and-white silver gelatin print",
    "large-format colour negative",
    "instant film",
    "cyanotype",
    "medium-format colour slide",
    "digital photograph with a long exposure",
];
const PHOTO_GENRES: &[&str] = &[
    "street photography",
    "documentary photography",
    "typology",
    "environmental portrait",
    "still life",
    "New Topographics landscape",
    "aerial photography",
];
const SUBJECTS: &[&str] = &[
    "a domestic interior",
    "people at work",
    "a market",
    "an ordinary portrait",
    "an animal",
    "a food still life",
    "infrastructure",
    "a festival or ritual",
    "an empty room",
    "a botanical specimen",
    "sport or play",
    "weather",
    "a journey",
    "a shop window",
];
const MOODS: &[&str] = &[
    "tender",
    "austere",
    "deadpan",
    "comic",
    "uneasy",
    "elegiac",
    "exuberant",
    "devotional",
    "calm",
];
const COMPOSITIONS: &[&str] = &[
    "a tight crop",
    "a bird's-eye view",
    "frontal symmetry",
    "deep perspective",
    "off-centre with large empty space",
    "a low horizon",
    "a grid or series",
];
const LIGHTS: &[&str] = &[
    "flat overcast noon",
    "sodium streetlight",
    "candlelight",
    "snow glare",
    "monsoon dusk",
    "fluorescent office light",
    "low winter sun",
    "blue hour",
];

/// `Brief` is the random direction for one new artwork.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Brief {
    pub medium: String,
    pub tradition: String,
    pub subject: &'static str,
    pub mood: &'static str,
    pub composition: &'static str,
    pub light: &'static str,
}

impl Brief {
    #[must_use]
    pub fn random() -> Self {
        Self::from_rng(&mut fastrand::Rng::new())
    }

    fn from_rng(rng: &mut fastrand::Rng) -> Self {
        let photo = rng.f32() < PHOTO_SHARE;
        let mut pick = |options: &[&'static str]| options[rng.usize(..options.len())];
        let (medium, tradition) = if photo {
            (
                format!("photograph, {}", pick(PHOTO_PROCESSES)),
                pick(PHOTO_GENRES).to_string(),
            )
        } else {
            (pick(MEDIUMS).to_string(), pick(TRADITIONS).to_string())
        };
        Self {
            medium,
            tradition,
            subject: pick(SUBJECTS),
            mood: pick(MOODS),
            composition: pick(COMPOSITIONS),
            light: pick(LIGHTS),
        }
    }

    fn render(&self) -> String {
        format!(
            "Medium: {}\nTradition or genre: {}\nSubject area: {}\nMood: {}\nComposition: {}\nLight: {}",
            self.medium, self.tradition, self.subject, self.mood, self.composition, self.light
        )
    }
}

/// `image_prompt` builds the request for a new artwork's image prompt.
#[must_use]
pub fn image_prompt(recent_prompts: &[&str], brief: &Brief) -> String {
    IMAGE_PROMPT
        .replace("{{CRAFT}}", CRAFT)
        .replace("{{RECENT}}", &bullets(recent_prompts))
        .replace("{{BRIEF}}", &brief.render())
}

/// `mix_prompt` builds the request for one image prompt blended from sources.
#[must_use]
pub fn mix_prompt(source_prompts: &[&str]) -> String {
    MIX_PROMPT
        .replace("{{CRAFT}}", CRAFT)
        .replace("{{SOURCES}}", &bullets(source_prompts))
}

/// `title_prompt` builds the request for the title of a described artwork.
#[must_use]
pub fn title_prompt(description: &str, recent_titles: &[&str]) -> String {
    TITLE_PROMPT
        .replace("{{DESCRIPTION}}", &one_line(description))
        .replace("{{TITLES}}", &bullets(recent_titles))
}

/// `ask` sends `request` and parses the reply, retrying once when the reply
/// breaks the output contract.
///
/// # Errors
///
/// If the model call fails, or every reply breaks the output contract.
pub async fn ask(
    text_gen: &dyn TextGenerator,
    request: &str,
    parse: fn(&str) -> Result<String, Error>,
) -> Result<String, Error> {
    let mut last_error = None;
    for _ in 0..MAX_ATTEMPTS {
        match parse(&text_gen.generate(request).await?) {
            Ok(text) => return Ok(text),
            Err(e) => {
                tracing::warn!(model = text_gen.model_name(), error = %e, "unusable reply");
                last_error = Some(e);
            }
        }
    }
    Err(last_error.unwrap_or_else(|| Error::InvalidReply("no reply".to_string())))
}

/// `parse_prompt` takes the image prompt out of a model reply.
///
/// # Errors
///
/// If the reply holds no usable prompt.
pub fn parse_prompt(reply: &str) -> Result<String, Error> {
    let prompt = clean_prompt(&extract(reply, "prompt")?);
    if prompt.is_empty() {
        return Err(Error::InvalidReply("empty prompt".to_string()));
    }
    Ok(prompt)
}

/// `parse_title` takes the title out of a model reply.
///
/// # Errors
///
/// If the reply holds no title, or the title is too long.
pub fn parse_title(reply: &str) -> Result<String, Error> {
    let title = clean_title(&extract(reply, "title")?);
    match title.chars().count() {
        0 => Err(Error::InvalidReply("empty title".to_string())),
        n if n > MAX_TITLE_CHARS => Err(Error::InvalidReply(format!(
            "title has {n} characters: {title}"
        ))),
        _ => Ok(title),
    }
}

/// `clean_prompt` puts a prompt on one line and removes wrapping quotes,
/// Markdown and a `Prompt:` label.
#[must_use]
pub fn clean_prompt(text: &str) -> String {
    let text = one_line(text);
    strip_wrapping(strip_label(strip_wrapping(&text), "prompt:")).to_string()
}

/// `clean_title` puts a title on one line and removes wrapping quotes,
/// Markdown, a `Title:` label and a trailing period.
#[must_use]
pub fn clean_title(text: &str) -> String {
    let text = one_line(text);
    let text = strip_wrapping(strip_label(strip_wrapping(&text), "title:"));
    strip_wrapping(text.trim_end_matches('.')).to_string()
}

/// `strip_wrapping` removes quotation marks, Markdown emphasis and a Markdown
/// heading mark that wrap the whole of `text`, repeating until none is left.
///
/// Models add these, and older saved prompts and titles kept them.
#[must_use]
pub fn strip_wrapping(text: &str) -> &str {
    const PAIRS: [(&str, &str); 10] = [
        ("**", "**"),
        ("__", "__"),
        ("*", "*"),
        ("_", "_"),
        ("`", "`"),
        ("\"", "\""),
        ("'", "'"),
        ("“", "”"),
        ("‘", "’"),
        ("«", "»"),
    ];
    let mut text = text.trim();
    loop {
        let heading = text.trim_start_matches('#');
        let inner = if heading.len() < text.len() && heading.starts_with(char::is_whitespace) {
            heading
        } else {
            PAIRS
                .iter()
                .find_map(|(open, close)| text.strip_prefix(open)?.strip_suffix(close))
                .unwrap_or(text)
        }
        .trim();
        if inner == text {
            return text;
        }
        text = inner;
    }
}

/// `strip_label` removes a leading `label` such as `Title:`, in any case and
/// optionally in Markdown bold.
fn strip_label<'a>(text: &'a str, label: &str) -> &'a str {
    let rest = text.trim_start_matches(['*', '_']);
    match rest.get(..label.len()) {
        Some(head) if head.eq_ignore_ascii_case(label) => {
            rest[label.len()..].trim_start_matches(['*', '_']).trim()
        }
        _ => text,
    }
}

/// `extract` returns the text inside the last `<tag>` of `reply`. A reply
/// without tags is accepted only when it is a single paragraph.
fn extract(reply: &str, tag: &str) -> Result<String, Error> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    if let Some(start) = reply.rfind(&open).map(|i| i + open.len()) {
        return reply[start..]
            .find(&close)
            .map(|end| reply[start..start + end].to_string())
            .ok_or_else(|| Error::InvalidReply(format!("unclosed <{tag}> tag")));
    }
    let reply = reply.trim();
    if reply.contains("\n\n") || reply.contains('<') {
        return Err(Error::InvalidReply(format!("no <{tag}> tag in reply")));
    }
    Ok(reply.to_string())
}

fn bullets(items: &[&str]) -> String {
    if items.is_empty() {
        return "(none yet)".to_string();
    }
    items
        .iter()
        .map(|item| format!("- {}", one_line(strip_wrapping(item))))
        .collect::<Vec<_>>()
        .join("\n")
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_prompt_takes_the_tagged_text() {
        let reply = "Ideas: ...\n\n<prompt>\n  Gouache on toned paper, a baker at dawn.\n</prompt>";
        assert_eq!(
            parse_prompt(reply).unwrap(),
            "Gouache on toned paper, a baker at dawn."
        );
    }

    #[test]
    fn parse_prompt_uses_the_last_tag_and_strips_quotes() {
        let reply = "<prompt>draft</prompt> then <prompt>\"Etching of Monet's pond\"</prompt>";
        assert_eq!(parse_prompt(reply).unwrap(), "Etching of Monet's pond");
    }

    #[test]
    fn parse_prompt_accepts_a_bare_single_paragraph() {
        assert_eq!(
            parse_prompt("'Linocut of a ferry in fog'").unwrap(),
            "Linocut of a ferry in fog"
        );
    }

    #[test]
    fn parse_prompt_rejects_untagged_multi_paragraph_replies() {
        assert!(parse_prompt("Here is a prompt:\n\nLinocut of a ferry").is_err());
    }

    #[test]
    fn parse_prompt_rejects_empty_and_unclosed_tags() {
        assert!(parse_prompt("<prompt>  </prompt>").is_err());
        assert!(parse_prompt("<prompt>Linocut of a ferry").is_err());
        assert!(parse_prompt("").is_err());
    }

    #[test]
    fn parse_title_cleans_quotes_and_trailing_period() {
        assert_eq!(
            parse_title("<title>\"Low Tide, Tuesday.\"</title>").unwrap(),
            "Low Tide, Tuesday"
        );
        assert_eq!(parse_title("“Ferry”.").unwrap(), "Ferry");
    }

    #[test]
    fn parse_title_strips_markdown_wrappers() {
        for reply in [
            "<title>**Doppler Hush, One Ember**</title>",
            "**Doppler Hush, One Ember**",
            "*Doppler Hush, One Ember*",
            "__Doppler Hush, One Ember__",
            "`Doppler Hush, One Ember`",
            "# Doppler Hush, One Ember",
            "Title: Doppler Hush, One Ember",
            "**Title:** \"Doppler Hush, One Ember\"",
            "\"**Doppler Hush, One Ember**\".",
        ] {
            assert_eq!(
                parse_title(reply).unwrap(),
                "Doppler Hush, One Ember",
                "{reply}"
            );
        }
    }

    #[test]
    fn parse_prompt_strips_markdown_wrappers() {
        assert_eq!(
            parse_prompt("<prompt>**Linocut of a ferry in fog**</prompt>").unwrap(),
            "Linocut of a ferry in fog"
        );
    }

    #[test]
    fn strip_wrapping_keeps_inner_markdown_and_apostrophes() {
        assert_eq!(
            strip_wrapping("Monet's *quiet* pond"),
            "Monet's *quiet* pond"
        );
        assert_eq!(strip_wrapping("snake_case_name"), "snake_case_name");
    }

    #[test]
    fn parse_title_rejects_overlong_titles() {
        let reply = format!("<title>{}</title>", "word ".repeat(10));
        assert!(parse_title(&reply).is_err());
    }

    #[test]
    fn strip_wrapping_keeps_inner_apostrophes() {
        assert_eq!(
            strip_wrapping("\"Monet's 'Water Lilies'\""),
            "Monet's 'Water Lilies'"
        );
        assert_eq!(strip_wrapping("Monet's pond"), "Monet's pond");
    }

    #[test]
    fn image_prompt_lists_recent_works_and_the_brief() {
        let brief = Brief::from_rng(&mut fastrand::Rng::with_seed(7));
        let request = image_prompt(&["\"A lighthouse\"", "Etching\nof a pier"], &brief);
        assert!(
            request.contains("- A lighthouse\n- Etching of a pier"),
            "{request}"
        );
        assert!(request.contains(&format!("Medium: {}", brief.medium)));
        assert!(!request.contains("{{"), "unfilled placeholder: {request}");
    }

    #[test]
    fn prompts_mark_an_empty_gallery() {
        let request = image_prompt(&[], &Brief::random());
        assert!(request.contains("(none yet)"));
        let request = title_prompt("a ferry", &[]);
        assert!(request.contains("(none yet)") && !request.contains("{{"));
    }

    #[test]
    fn mix_prompt_lists_every_source() {
        let request = mix_prompt(&["one", "two", "three"]);
        assert!(request.contains("- one\n- two\n- three"));
        assert!(!request.contains("{{"));
    }

    #[test]
    fn briefs_include_photographs_and_other_media() {
        let mut rng = fastrand::Rng::with_seed(1);
        let briefs: Vec<Brief> = (0..200).map(|_| Brief::from_rng(&mut rng)).collect();
        let photos = briefs
            .iter()
            .filter(|b| b.medium.starts_with("photograph"))
            .count();
        assert!(
            (20..=60).contains(&photos),
            "{photos} photographs in 200 briefs"
        );
    }

    struct Scripted(std::sync::Mutex<Vec<&'static str>>);

    #[async_trait::async_trait]
    impl TextGenerator for Scripted {
        async fn generate(&self, _prompt: &str) -> Result<String, Error> {
            Ok(self.0.lock().unwrap().remove(0).to_string())
        }
        fn model_name(&self) -> String {
            "scripted".to_string()
        }
    }

    #[tokio::test]
    async fn ask_retries_once_on_a_broken_reply() {
        let model = Scripted(std::sync::Mutex::new(vec![
            "Sure!\n\nHere it is.",
            "<title>Ferry</title>",
        ]));
        assert_eq!(ask(&model, "req", parse_title).await.unwrap(), "Ferry");
    }

    #[tokio::test]
    async fn ask_gives_up_after_two_broken_replies() {
        let model = Scripted(std::sync::Mutex::new(vec!["", ""]));
        assert!(ask(&model, "req", parse_title).await.is_err());
    }
}
