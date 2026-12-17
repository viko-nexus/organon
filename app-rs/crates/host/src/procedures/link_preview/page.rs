//! What a page's head says about it (link-preview/html-metadata.ts), read with the original's
//! patterns rather than a parser.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

use super::super::mcp_servers::regex;
use crate::js;

const MAX_TITLE: usize = 240;
const MAX_DESCRIPTION: usize = 300;

struct Patterns {
    meta: Regex,
    link: Regex,
    attribute: Regex,
    title: Regex,
    markup: Regex,
    spaces: Regex,
    svg: Regex,
}

static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    let tag = |name: &str| {
        regex(&format!(
            r#"<(?i-u:{name}\b)((?:"[^"]*"|'[^']*'|[^'">])*)>"#
        ))
    };
    Some(Patterns {
        meta: tag("meta")?,
        link: tag("link")?,
        attribute: regex(r#"([^\s"'<>/=]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+)))?"#)?,
        title: regex(r"(?s)<(?i-u:title\b)[^>]*>(.*?)</(?i-u:title)>")?,
        markup: regex(r"<[^>]*>")?,
        spaces: regex(r"\s+")?,
        svg: regex(r"\.(?i-u:svg)(?:[?#]|$)")?,
    })
});

/// Markup out, entities decoded, spaces collapsed and the text cut; `None` when nothing is left.
fn clean(re: &Patterns, value: &str, limit: usize) -> Option<String> {
    let text = re.markup.replace_all(value, "");
    let text = htmlize::unescape(text.as_ref());
    let text = re.spaces.replace_all(&text, " ");
    let text: String = js::trim(&text).chars().take(limit).collect();
    (!text.is_empty()).then_some(text)
}

fn address(value: &str) -> Option<String> {
    let value = htmlize::unescape_attribute(value);
    let value = js::trim(&value);
    (!value.is_empty()).then(|| value.to_owned())
}

/// The attributes of every such tag, in order; the first of a repeated name wins.
fn tags<'a>(re: &Patterns, tag: &Regex, html: &'a str) -> Vec<HashMap<String, &'a str>> {
    tag.captures_iter(html)
        .map(|found| {
            let mut attributes = HashMap::new();
            let inside = found.get(1).map_or("", |inside| inside.as_str());
            for pair in re.attribute.captures_iter(inside) {
                let value = (2..=4).find_map(|group| pair.get(group));
                attributes
                    .entry(pair[1].to_lowercase())
                    .or_insert(value.map_or("", |value| value.as_str()));
            }
            attributes
        })
        .collect()
}

/// The first of `keys` a meta tag answers with something.
fn meta(
    re: &Patterns,
    html: &str,
    keys: &[&str],
    read: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    let metas = tags(re, &re.meta, html);
    keys.iter().find_map(|key| {
        metas.iter().find_map(|meta| {
            let marker = meta.get("property").or_else(|| meta.get("name"))?;
            let content = meta.get("content").copied().unwrap_or_default();
            (marker.to_lowercase() == *key)
                .then(|| read(content))
                .flatten()
        })
    })
}

pub(super) fn title(html: &str) -> Option<String> {
    let re = PATTERNS.as_ref()?;
    let read = |value: &str| clean(re, value, MAX_TITLE);
    meta(re, html, &["og:title", "twitter:title"], read)
        .or_else(|| read(re.title.captures(html)?.get(1)?.as_str()))
}

pub(super) fn description(html: &str) -> Option<String> {
    let re = PATTERNS.as_ref()?;
    let keys = ["og:description", "twitter:description", "description"];
    meta(re, html, &keys, |value| clean(re, value, MAX_DESCRIPTION))
}

pub(super) fn image_href(html: &str) -> Option<String> {
    let keys = [
        "og:image:secure_url",
        "og:image",
        "og:image:url",
        "twitter:image",
        "twitter:image:src",
    ];
    meta(PATTERNS.as_ref()?, html, &keys, address)
}

pub(super) fn icon_hrefs(html: &str) -> Vec<String> {
    let Some(re) = PATTERNS.as_ref() else {
        return Vec::new();
    };
    tags(re, &re.link, html)
        .into_iter()
        .filter_map(|link| {
            let rel = link.get("rel")?.to_lowercase();
            let href = address(link.get("href")?)?;
            let is_svg = link
                .get("type")
                .is_some_and(|t| t.eq_ignore_ascii_case("image/svg+xml"))
                || re.svg.is_match(&href);
            (re.spaces.split(&rel).any(|word| word == "icon") && !is_svg).then_some(href)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_read_as_document_title_reads_them() {
        let plain = "<title>Plain title</title>";
        let twitter = r#"<meta name="twitter:title" content="Twitter title">"#;
        let og = r#"<meta content="Social &quot;title&quot;" property="og:title">"#;
        let read = |html: &str| title(html);
        assert_eq!(
            read(&format!("{plain}{twitter}{og}")).as_deref(),
            Some("Social \"title\"")
        );
        assert_eq!(
            read(&format!("{plain}{twitter}")).as_deref(),
            Some("Twitter title")
        );
        assert_eq!(
            read("<TITLE lang=en>\n  Example <b>docs</b> &amp;&nbsp;API &#8212; v&#x32;\n</TITLE>")
                .as_deref(),
            Some("Example docs & API — v2")
        );
        assert_eq!(
            read("<title>Docs &mdash; &copy; &hellip; &CounterClockwiseContourIntegral;</title>")
                .as_deref(),
            Some("Docs — © … ∳")
        );
        // Old names need no semicolon, and numbers of the Windows code page are its characters.
        assert_eq!(
            read("<title>A&ampB &copy2 &#150; &nope; &#0;</title>").as_deref(),
            Some("A&B ©2 – &nope; \u{fffd}")
        );
        let long = "x".repeat(500);
        assert_eq!(
            read(&format!(
                r#"<meta property="og:title" content=" "><title>{long}</title>"#
            )),
            Some("x".repeat(240))
        );
        assert_eq!(read("<title>  </title>"), None);
        assert_eq!(read("<p>hello</p>"), None);
    }

    #[test]
    fn descriptions_and_images_are_picked_in_order() {
        let html = r#"<meta name="description" content="Plain"><meta name='og:description' content='Social &amp; more'>"#;
        assert_eq!(description(html).as_deref(), Some("Social & more"));
        let html = r#"<meta name="twitter:image" content="/t.png"><meta property="og:image:secure_url" content="https://cdn.example.com/a.png?w=1&amp;h=2&copy=3">"#;
        assert_eq!(
            image_href(html).as_deref(),
            Some("https://cdn.example.com/a.png?w=1&h=2&copy=3")
        );
        assert_eq!(image_href("<title>x</title>"), None);
    }

    #[test]
    fn icons_leave_out_svg_and_other_rels() {
        let html = r#"
            <link rel="stylesheet" href="/app.css">
            <link rel="icon" type="image/svg+xml" href="/favicon.svg">
            <link rel="mask-icon" href="/mask.svg">
            <link href="/icon-32.png?v=2&amp;s=1" sizes="32x32" rel="shortcut icon">
            <link rel=icon href=/vector.svg?v=1>
            <link rel="ICON" href='/favicon.ico'>
            <link rel="icon" href="">"#;
        assert_eq!(icon_hrefs(html), ["/icon-32.png?v=2&s=1", "/favicon.ico"]);
    }
}
