//! The same slide document can link its assets or carry them in one file.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use adocweave_core::resolution::{ResolvedResource, ResourceOutcome};
use adocweave_project::{BundleFile, BundleMediaType};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sha2::{Digest as _, Sha256};

use super::{
    Audience, Deck,
    bundle::{Output, content_security_policy, escape},
};
use crate::cli_error::CliError;

const LICENSE_SCRIPT: &str = r#"
document.addEventListener("click", event => {
  const link = event.target.closest("a[data-slides-license]");
  if (!link) return;
  event.preventDefault();
  const notice = document.getElementById(link.getAttribute("href").slice(1));
  notice.closest("details").open = true;
  notice.scrollIntoView();
});
"#;
const LICENSE_CSS: &str = r#"
body > .slides-licenses {
  position: fixed;
  top: 0;
  left: 0;
  z-index: 1000;
  max-width: 100%;
  max-height: 75vh;
  overflow: auto;
  background: var(--adocweave-surface);
  color: var(--adocweave-muted);
  font: 14px/1.4 var(--adocweave-font-family);
  padding: .3em .6em;
  box-sizing: border-box;
}
body > .slides-licenses summary {
  position: sticky;
  top: 0;
  z-index: 1;
  background: var(--adocweave-surface);
  cursor: pointer;
}
body > .slides-licenses pre {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  scroll-margin-top: 2em;
}
body > .slides-licenses h2 { font-size: 1em; }
@media print { body > .slides-licenses { display: none; } }
"#;

fn invalid(message: impl Into<String>) -> CliError {
    CliError::Slides(format!(
        "cannot package single-file slides: {}",
        message.into()
    ))
}

fn base64(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

fn data_url(media_type: BundleMediaType, bytes: &[u8]) -> String {
    format!(
        "data:{};base64,{}",
        media_type.content_type(),
        base64(bytes)
    )
}

fn inline_script(text: &str) -> Result<(String, String), CliError> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let lower = text.to_ascii_lowercase();
    if lower.contains("</script") || lower.contains("<!--") || lower.contains("<script") {
        return Err(invalid(
            "embedded JavaScript contains an HTML script delimiter",
        ));
    }
    let hash = base64(&Sha256::digest(text.as_bytes()));
    Ok((
        format!("<script>{text}</script>"),
        format!("'sha256-{hash}'"),
    ))
}

/// Check the contribution of every occurrence before allocating URLs or
/// rendering a region. Only one encoded copy is retained per unique image.
pub(super) fn embedded_images(
    images: &BTreeMap<String, BundleFile>,
    resources: &[ResolvedResource],
    limit: u32,
) -> Result<BTreeMap<String, String>, CliError> {
    let mut total = 0u64;
    for resource in resources {
        let ResourceOutcome::Resolved(value) = &resource.outcome else {
            return Err(invalid("missing resolved image"));
        };
        let image = &images[&value.href];
        let size = image.bytes.len() as u64;
        total = total
            .saturating_add(size.div_ceil(3) * 4)
            .saturating_add(("data:;base64,".len() + image.media_type.content_type().len()) as u64);
        if total > u64::from(limit) {
            return Err(CliError::OutputLimit {
                limit,
                actual: total,
            });
        }
    }
    Ok(images
        .iter()
        .map(|(path, image)| (path.clone(), data_url(image.media_type, &image.bytes)))
        .collect())
}

pub(super) struct Options<'a> {
    pub output: Output,
    pub language: &'a str,
    pub aspect_ratio: Option<&'a str>,
    pub attribution: Option<&'a str>,
}

pub(super) fn render(
    deck: &Deck<'_>,
    body: &str,
    options: Options<'_>,
    files: &[BundleFile],
    limit: u32,
) -> Result<String, CliError> {
    let Options {
        output,
        language,
        aspect_ratio,
        attribution,
    } = options;
    let inline = output == Output::SingleFile;
    let mut styles = String::new();
    let mut scripts = String::new();
    let mut hashes = Vec::new();
    let mut notices = String::new();
    let mut citation_link = String::from(r#"href="licenses/citations-license.txt""#);
    let mut ids = if inline {
        deck.reserved_ids()
    } else {
        Default::default()
    };
    let mut notice_number = 0;

    // The order of CSS and scripts is the same for links and embedded content.
    for file in files {
        match file.media_type {
            BundleMediaType::Css => {
                let href = if inline {
                    data_url(file.media_type, &file.bytes)
                } else {
                    escape(&file.path)
                };
                writeln!(styles, r#"<link rel="stylesheet" href="{href}">"#).unwrap();
            }
            BundleMediaType::JavaScript if inline => {
                let text = std::str::from_utf8(&file.bytes)
                    .map_err(|_| invalid("JavaScript is not UTF-8"))?;
                let (script, hash) = match (hashes.len(), file.path.as_str()) {
                    (0, "assets/reveal.js") => inline_script(text)?,
                    (1, "assets/bootstrap.js") => {
                        inline_script(&format!("{text}\n{LICENSE_SCRIPT}"))?
                    }
                    _ => return Err(invalid("unexpected presentation script")),
                };
                hashes.push(hash);
                writeln!(scripts, "{script}").unwrap();
            }
            BundleMediaType::JavaScript => {
                if file.path == "assets/preview.js" {
                    scripts.push_str(
                        "<pre class=\"slides-diagnostics\" aria-live=\"polite\" hidden></pre>\n",
                    );
                }
                writeln!(scripts, r#"<script src="{}"></script>"#, escape(&file.path)).unwrap();
            }
            BundleMediaType::Text
                if inline
                    && file.path.starts_with("licenses/")
                    && file.path != "licenses/marked.txt" =>
            {
                let text = std::str::from_utf8(&file.bytes)
                    .map_err(|_| invalid("license is not UTF-8"))?;
                notice_number += 1;
                let mut id = format!("adocweave-license-{notice_number}");
                while !ids.insert(id.clone()) {
                    id.push('_');
                }
                if file.path == "licenses/citations-license.txt" {
                    citation_link = format!("href=\"#{id}\" data-slides-license");
                }
                // HTML discards the first newline after <pre>.
                writeln!(
                    notices,
                    "<section><h2>{}</h2><pre id=\"{id}\">\n{}</pre></section>",
                    escape(&file.path),
                    escape(text).replace('\r', "&#13;").replace('\n', "&#10;")
                )
                .unwrap();
            }
            _ if inline => return Err(invalid(format!("unsupported asset: {}", file.path))),
            _ => {}
        }
    }
    let policy = if inline {
        if hashes.len() != 2 {
            return Err(invalid("required presentation scripts are missing"));
        }
        writeln!(
            styles,
            r#"<link rel="stylesheet" href="{}">"#,
            data_url(BundleMediaType::Css, LICENSE_CSS.as_bytes())
        )
        .unwrap();
        notices = format!(
            "<details class=\"slides-licenses\"><summary>Licenses and notices</summary>\n{notices}</details>\n"
        );
        format!(
            "default-src 'none'; base-uri 'none'; object-src 'none'; script-src {}; style-src data: 'unsafe-inline'; img-src data:; font-src data:; form-action 'none'",
            hashes.join(" ")
        )
    } else {
        content_security_policy(output.audience())
    };
    let language = escape(language);
    let aspect_ratio = aspect_ratio.map_or_else(String::new, |ratio| {
        format!(" data-aspect-ratio=\"{}\"", escape(ratio))
    });
    let title = deck
        .groups
        .iter()
        .flat_map(|group| &group.slides)
        .find(|slide| !slide.title.trim().is_empty())
        .map_or("Slides", |slide| slide.title.as_str());
    let audience = match output.audience() {
        Audience::Public => "public",
        Audience::Presenter => "presenter",
    };
    let preview = if matches!(output, Output::Preview(_)) {
        " data-preview=\"true\""
    } else {
        ""
    };
    let citations = if attribution.is_some() {
        " data-citations=\"true\""
    } else {
        ""
    };
    let attribution = attribution.map_or_else(String::new, |text| format!(
        "<div class=\"slides-attribution\" role=\"note\" aria-label=\"Citation processor attribution\">{} <a href=\"https://citationstyles.org/\">Citation Style Language</a> · <a {citation_link}>License</a></div>\n",
        escape(text)
    ));
    let head = format!(
        "<!doctype html>\n<html lang=\"{language}\">\n<head>\n<meta charset=\"utf-8\">\n<meta http-equiv=\"Content-Security-Policy\" content=\"{}\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n{styles}</head>\n<body data-audience=\"{audience}\"{aspect_ratio}{citations}{preview}>\n",
        escape(&policy),
        escape(title)
    );
    let parts = [
        head.as_str(),
        body,
        &attribution,
        &scripts,
        &notices,
        "</body>\n</html>\n",
    ];
    let actual = parts.iter().map(|part| part.len() as u64).sum();
    if actual > u64::from(limit) {
        return Err(CliError::OutputLimit { limit, actual });
    }
    Ok(parts.concat())
}

#[cfg(test)]
mod tests {
    use super::super::bundle::fixed_files;
    use super::*;
    use adocweave_core::text::{TextRange, TextSize};

    #[test]
    fn image_budget_counts_every_occurrence_before_encoding() {
        let path = "assets/test.png";
        let png = BundleFile {
            path: path.into(),
            media_type: BundleMediaType::Png,
            bytes: b"\x89PNG\r\n\x1a\n".to_vec(),
        };
        let url = data_url(png.media_type, &png.bytes);
        let assets = BTreeMap::from([(path.to_owned(), png)]);
        let refs = [0, 5].map(|start| {
            ResolvedResource::resolved(
                TextRange::new(
                    TextSize::new(start).unwrap(),
                    TextSize::new(start + 1).unwrap(),
                )
                .unwrap(),
                path,
                "image/png".parse().unwrap(),
                Some(8),
            )
        });
        let limit = url.len() as u32 * 2;
        assert_eq!(
            embedded_images(&assets, &refs, limit).unwrap(),
            BTreeMap::from([(path.to_owned(), url)])
        );
        assert!(
            matches!(embedded_images(&assets, &refs, limit - 1), Err(CliError::OutputLimit{actual,..}) if actual == u64::from(limit))
        );
    }

    #[test]
    fn page_keeps_author_markup_separate_from_embedded_assets_and_notices() {
        let analysis = adocweave_core::Engine::new(Default::default())
            .analyze("= Talk\n\n[#adocweave-license-1]\n== Slide\n\nText.\n")
            .unwrap();
        let deck = Deck::compile(analysis.document());
        let mut files = fixed_files(Output::SingleFile);
        files.push(BundleFile {
            path: "assets/local.css".into(),
            media_type: BundleMediaType::Css,
            bytes: b"p::after { content: '</style><script>bad()</script>'; }".to_vec(),
        });
        files.push(BundleFile {
            path: "licenses/citations-license.txt".into(),
            media_type: BundleMediaType::Text,
            bytes: b"\nLicense <script> & text\r\n".to_vec(),
        });
        let body = r#"<a href="licenses/citations-license.txt">Original reference</a>"#;
        let package = |limit| {
            render(
                &deck,
                body,
                Options {
                    output: Output::SingleFile,
                    language: "ja",
                    aspect_ratio: Some("16:9"),
                    attribution: Some("<script>Copyright & citation</script>"),
                },
                &files,
                limit,
            )
        };
        let html = package(u32::MAX).unwrap();
        assert!(html.contains(body));
        let mut ids = std::collections::BTreeSet::from(["adocweave-license-1"]);
        for notice in html.split("<pre id=\"").skip(1) {
            let (id, _) = notice.split_once('"').expect("notice ID");
            assert!(
                !id.is_empty() && ids.insert(id),
                "invalid or duplicate notice ID: {id}"
            );
        }
        assert!(html.contains("&#10;License &lt;script&gt; &amp; text&#13;&#10;"));
        let (before_link, _) = html
            .split_once("\" data-slides-license")
            .expect("citation license link");
        let (_, id) = before_link
            .rsplit_once("href=\"#")
            .expect("local license target");
        assert!(html.contains(&format!(
            "<h2>licenses/citations-license.txt</h2><pre id=\"{id}\">"
        )));
        assert!(html.contains("&lt;script&gt;Copyright &amp; citation&lt;/script&gt;"));
        assert!(!html.contains("</style><script>bad()"));
        assert!(!html.contains("src=\"assets/"));
        assert!(!html.contains("href=\"assets/"));
        assert!(html.contains("href=\"data:text/css;"));
        assert!(!html.contains("&#39;self&#39;"));
        assert!(!html.contains("unsafe-eval"));
        assert_eq!(html.matches("<script>").count(), 2);
        for script in html.split("<script>").skip(1) {
            let text = script.split_once("</script>").unwrap().0;
            assert!(!text.contains('\r'));
            assert!(html.contains(&format!(
                "sha256-{}",
                base64(&Sha256::digest(text.as_bytes()))
            )));
        }
        assert_eq!(package(html.len() as u32).unwrap(), html);
        assert!(matches!(
            package(html.len() as u32 - 1),
            Err(CliError::OutputLimit { .. })
        ));
    }

    #[test]
    fn embedded_scripts_do_not_accept_html_delimiters_or_presenter_assets() {
        for source in ["</script>", "</SCRIPT ", "<!--", "<ScRiPt>"] {
            assert!(inline_script(source).is_err(), "{source}");
        }
        let analysis = adocweave_core::Engine::new(Default::default())
            .analyze("= Talk\n\nText.\n")
            .unwrap();
        let deck = Deck::compile(analysis.document());
        for extra in ["assets/notes.js", "assets/preview.js"] {
            let mut files = fixed_files(Output::SingleFile);
            files.push(BundleFile {
                path: extra.into(),
                media_type: BundleMediaType::JavaScript,
                bytes: vec![],
            });
            assert!(
                render(
                    &deck,
                    "",
                    Options {
                        output: Output::SingleFile,
                        language: "",
                        aspect_ratio: None,
                        attribution: None
                    },
                    &files,
                    u32::MAX
                )
                .is_err()
            );
        }
    }

    #[test]
    fn linked_pages_keep_csp_and_load_scripts_for_the_requested_audience_only() {
        let analysis = adocweave_core::Engine::new(Default::default())
            .analyze("= Talk\n\nText.\n")
            .unwrap();
        let deck = Deck::compile(analysis.document());
        for output in [
            Output::Directory(Audience::Public),
            Output::Directory(Audience::Presenter),
            Output::Preview(Audience::Public),
            Output::Preview(Audience::Presenter),
        ] {
            let files = fixed_files(output);
            let html = render(
                &deck,
                "<div>Talk</div>",
                Options {
                    output,
                    language: "ja",
                    aspect_ratio: None,
                    attribution: Some("credit"),
                },
                &files,
                u32::MAX,
            )
            .unwrap();
            assert!(
                html.find("Content-Security-Policy").unwrap() < html.find("stylesheet").unwrap()
            );
            assert!(html.find("reset.css").unwrap() < html.find("reveal.css").unwrap());
            assert!(html.contains("href=\"licenses/citations-license.txt\""));
            assert!(html.contains("href=\"https://citationstyles.org/\""));
            assert!(!html.contains("<script>"));
            assert!(!html.contains("unsafe-eval"));
            assert!(!html.contains("script-src &#39;self&#39; &#39;unsafe-inline&#39;"));
            assert_eq!(
                html.contains("notes.js"),
                output.audience() == Audience::Presenter
            );
            let preview = matches!(output, Output::Preview(_));
            assert_eq!(html.contains("preview.css"), preview);
            assert_eq!(html.contains("preview.js"), preview);
            if preview {
                assert!(html.find("preview.js").unwrap() < html.find("bootstrap.js").unwrap());
            }
        }
    }
}
