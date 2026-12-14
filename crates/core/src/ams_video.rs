//! Teams video clips: AMS `<video>` and `<URIObject type="Video...">` messages, shown through the object's thumbnail view.

use scraper::ElementRef;

const OBJECTS_PREFIX: &str = "/v1/objects/";
const VIDEO_VIEW: &str = "/views/video";
const THUMBNAIL_VIEW: &str = "/views/thumbnail";
const VIDEO_VIEWS: [&str; 4] = [
    "/views/video",
    "/views/video_mp4",
    "/views/original",
    "/views/thumbnail",
];

fn clean_ams_url(src: &str) -> Option<String> {
    if src.trim() != src {
        return None;
    }
    let decoded = chatsvc::hosted_content_image_url(src);
    let url = decoded.as_deref().unwrap_or(src);
    if url.contains(['?', '#']) || !chatsvc::is_ams_object_url(url) {
        return None;
    }
    Some(url.trim_end_matches('/').to_owned())
}

/// The thumbnail view of the AMS video clip at `src` (plain AMS URL on `asm.skype.com` or `asyncgw`,
/// bare `/v1/objects/{id}` URI, or Graph `hostedContents` wrapper).
pub fn video_thumbnail_url(src: &str) -> Option<String> {
    let clean = clean_ams_url(src)?;
    let parsed = url::Url::parse(&clean).ok()?;
    let after_objects = parsed.path().strip_prefix(OBJECTS_PREFIX)?;
    for view in VIDEO_VIEWS {
        if let Some(id) = after_objects.strip_suffix(view) {
            let object = parsed.as_str().strip_suffix(view)?;
            return (!id.is_empty() && !id.contains('/')).then(|| format!("{object}{THUMBNAIL_VIEW}"));
        }
    }
    // A bare AMS object URI like `https://.../v1/objects/0-eus-d1-abc` (from `<URIObject uri="...">`).
    (!after_objects.is_empty() && !after_objects.contains('/'))
        .then(|| format!("{clean}{THUMBNAIL_VIEW}"))
}

/// The clip behind a thumbnail from [`video_thumbnail_url`].
pub fn thumbnail_video_url(url: &str) -> Option<String> {
    let clean = clean_ams_url(url)?;
    let parsed = url::Url::parse(&clean).ok()?;
    let id = parsed
        .path()
        .strip_prefix(OBJECTS_PREFIX)?
        .strip_suffix(THUMBNAIL_VIEW)?;
    let object = parsed.as_str().strip_suffix(THUMBNAIL_VIEW)?;
    (!id.is_empty() && !id.contains('/')).then(|| format!("{object}{VIDEO_VIEW}"))
}

fn non_empty_attr<'a>(element: ElementRef<'a>, name: &str) -> Option<&'a str> {
    element
        .value()
        .attr(name)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn video_source_urls(element: ElementRef<'_>) -> Vec<&str> {
    let mut urls = Vec::new();
    if let Some(src) = non_empty_attr(element, "src") {
        urls.push(src);
    }
    for child in element.descendants().filter_map(ElementRef::wrap) {
        if child.value().name().eq_ignore_ascii_case("source")
            && let Some(src) = non_empty_attr(child, "src")
        {
            urls.push(src);
        }
    }
    urls
}

/// The AMS thumbnail URL for a `<video>` element (checking `src`, `<source src>`, and `poster`).
pub fn video_element_thumbnail_url(element: ElementRef<'_>) -> Option<String> {
    video_source_urls(element)
        .into_iter()
        .chain(non_empty_attr(element, "poster"))
        .find_map(video_thumbnail_url)
}

/// A non-AMS HTTPS video URL on a `<video>` element so it can still render as a video card.
pub fn video_element_external_url(element: ElementRef<'_>) -> Option<String> {
    if video_element_thumbnail_url(element).is_some() {
        return None;
    }
    video_source_urls(element)
        .into_iter()
        .find(|url| url.starts_with("https://"))
        .map(str::to_owned)
}

/// Whether `element` is a Teams/Skype `<URIObject type="Video...">` video message (not a call recording).
pub fn is_video_uri_object(element: ElementRef<'_>) -> bool {
    if !element.value().name().eq_ignore_ascii_case("uriobject") {
        return false;
    }
    let Some(kind) = non_empty_attr(element, "type") else {
        return false;
    };
    let lower = kind.to_ascii_lowercase();
    (lower == "video" || lower.starts_with("video.")) && !lower.contains("callrecording")
}

/// The AMS thumbnail URL for a `<URIObject type="Video...">` element.
pub fn uri_object_thumbnail_url(element: ElementRef<'_>) -> Option<String> {
    if !is_video_uri_object(element) {
        return None;
    }
    non_empty_attr(element, "url_thumbnail")
        .and_then(video_thumbnail_url)
        .or_else(|| non_empty_attr(element, "uri").and_then(video_thumbnail_url))
}

/// A non-AMS HTTPS video URL and optional display name on a `<URIObject type="Video...">` element.
pub fn uri_object_external_video(element: ElementRef<'_>) -> Option<(String, Option<String>)> {
    if !is_video_uri_object(element) || uri_object_thumbnail_url(element).is_some() {
        return None;
    }
    let url = non_empty_attr(element, "uri")
        .filter(|url| url.starts_with("https://"))
        .or_else(|| {
            element
                .descendants()
                .filter_map(ElementRef::wrap)
                .filter(|child| child.value().name().eq_ignore_ascii_case("a"))
                .find_map(|link| {
                    non_empty_attr(link, "href").filter(|href| href.starts_with("https://"))
                })
        })?;
    let name = element
        .descendants()
        .filter_map(ElementRef::wrap)
        .find_map(|child| match child.value().name().to_ascii_lowercase().as_str() {
            "originalname" => non_empty_attr(child, "v").map(str::to_owned),
            "title" => {
                let text = child.text().collect::<String>();
                let trimmed = text.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_owned())
            }
            _ => None,
        })
        .or_else(|| non_empty_attr(element, "title").map(str::to_owned));
    Some((url.to_owned(), name))
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use scraper::Html;

    use super::*;

    const SKYPE_CLIP: &str = "https://eu-api.asm.skype.com/v1/objects/0-weu-d19-abc/views/video";
    const ASYNCGW_CLIP: &str =
        "https://us-prod.asyncgw.teams.microsoft.com/v1/objects/0-eus-d4-xyz/views/video";
    const CLOUD_CLIP: &str =
        "https://us-prod.asyncgw.teams.cloud.microsoft/v1/objects/0-eus-d4-xyz/views/video";

    #[test]
    fn an_ams_clip_is_shown_by_its_thumbnail_and_played_from_it() {
        let thumbnail = video_thumbnail_url(SKYPE_CLIP).unwrap();
        assert_eq!(
            thumbnail,
            "https://eu-api.asm.skype.com/v1/objects/0-weu-d19-abc/views/thumbnail"
        );
        assert_eq!(thumbnail_video_url(&thumbnail).as_deref(), Some(SKYPE_CLIP));
        assert_eq!(
            video_thumbnail_url("https://x.example/v1/objects/a/views/video"),
            None
        );
        assert_eq!(
            thumbnail_video_url("https://eu-api.asm.skype.com/v1/objects/a/views/imgo"),
            None
        );
        assert_eq!(
            video_thumbnail_url("https://eu-api.asm.skype.com/v1/objects/a/views/imgo"),
            None
        );
    }

    #[test]
    fn asyncgw_and_cloud_ams_clips_resolve_thumbnails_and_videos() {
        for clip in [ASYNCGW_CLIP, CLOUD_CLIP] {
            let expected_thumb = clip.replace("/views/video", "/views/thumbnail");
            assert_eq!(video_thumbnail_url(clip).as_deref(), Some(expected_thumb.as_str()));
            assert_eq!(thumbnail_video_url(&expected_thumb).as_deref(), Some(clip));
        }
        assert_eq!(
            video_thumbnail_url(
                "https://us-prod.asyncgw.teams.microsoft.com/v1/objects/0-eus-d4-xyz/views/video_mp4"
            )
            .as_deref(),
            Some("https://us-prod.asyncgw.teams.microsoft.com/v1/objects/0-eus-d4-xyz/views/thumbnail")
        );
    }

    #[test]
    fn graph_hosted_content_video_clips_unwrap_to_their_thumbnail() {
        let id = STANDARD.encode(format!("id=x_0-eus-d4-xyz,type=1,url={ASYNCGW_CLIP}"));
        let graph_url = format!(
            "https://graph.microsoft.com/v1.0/teams/t/channels/c/messages/1/hostedContents/{id}/$value"
        );
        let thumb = video_thumbnail_url(&graph_url).unwrap();
        assert_eq!(
            thumb,
            "https://us-prod.asyncgw.teams.microsoft.com/v1/objects/0-eus-d4-xyz/views/thumbnail"
        );
        assert_eq!(thumbnail_video_url(&thumb).as_deref(), Some(ASYNCGW_CLIP));
    }

    #[test]
    fn video_source_child_and_uri_object_clips_resolve_thumbnails() {
        let html = Html::parse_fragment(&format!(
            r#"<video width="720" height="1280"><source src="{ASYNCGW_CLIP}" type="video/mp4"></video>"#
        ));
        let video = html
            .root_element()
            .descendants()
            .filter_map(ElementRef::wrap)
            .find(|el| el.value().name() == "video")
            .unwrap();
        assert_eq!(
            video_element_thumbnail_url(video).as_deref(),
            Some("https://us-prod.asyncgw.teams.microsoft.com/v1/objects/0-eus-d4-xyz/views/thumbnail")
        );

        let uri_html = Html::parse_fragment(
            r#"<URIObject type="Video.1/Message.1" uri="https://us-prod.asyncgw.teams.microsoft.com/v1/objects/0-eus-d4-xyz" url_thumbnail="https://us-prod.asyncgw.teams.microsoft.com/v1/objects/0-eus-d4-xyz/views/thumbnail"><OriginalName v="clip.mp4"/></URIObject>"#,
        );
        let uri_obj = uri_html
            .root_element()
            .descendants()
            .filter_map(ElementRef::wrap)
            .find(|el| el.value().name() == "uriobject")
            .unwrap();
        assert_eq!(
            uri_object_thumbnail_url(uri_obj).as_deref(),
            Some("https://us-prod.asyncgw.teams.microsoft.com/v1/objects/0-eus-d4-xyz/views/thumbnail")
        );

        let recording_html = Html::parse_fragment(
            r#"<URIObject type="Video.2/CallRecording.1" uri="https://us-prod.asyncgw.teams.microsoft.com/v1/objects/0-eus-d4-xyz"></URIObject>"#,
        );
        let recording = recording_html
            .root_element()
            .descendants()
            .filter_map(ElementRef::wrap)
            .find(|el| el.value().name() == "uriobject")
            .unwrap();
        assert!(!is_video_uri_object(recording));
    }

    const GATEWAY_CLIP: &str =
        "https://eu-prod.asyncgw.teams.microsoft.com/v1/objects/0-weu-d1-clip/views/video";
    const GATEWAY_THUMBNAIL: &str =
        "https://eu-prod.asyncgw.teams.microsoft.com/v1/objects/0-weu-d1-clip/views/thumbnail";

    #[test]
    fn a_teams_gateway_clip_is_shown_by_its_thumbnail_and_played_from_it() {
        assert_eq!(
            video_thumbnail_url(GATEWAY_CLIP).as_deref(),
            Some(GATEWAY_THUMBNAIL)
        );
        assert_eq!(
            thumbnail_video_url(GATEWAY_THUMBNAIL).as_deref(),
            Some(GATEWAY_CLIP)
        );
    }

    #[test]
    fn a_view_name_in_a_query_or_fragment_is_not_a_clip() {
        for src in [
            "https://eu-prod.asyncgw.teams.microsoft.com/v1/objects/a?x=/views/video",
            "https://eu-api.asm.skype.com/v1/objects/a?x=/views/video",
            "https://eu-api.asm.skype.com/v1/objects/a#/views/video",
        ] {
            assert_eq!(video_thumbnail_url(src), None, "{src}");
        }
        for url in [
            "https://eu-prod.asyncgw.teams.microsoft.com/v1/objects/a#/views/thumbnail",
            "https://eu-api.asm.skype.com/v1/objects/a?x=/views/thumbnail",
            "https://eu-api.asm.skype.com/v1/objects/a#/views/thumbnail",
        ] {
            assert_eq!(thumbnail_video_url(url), None, "{url}");
        }
    }

    #[test]
    fn malformed_object_paths_and_padded_urls_are_rejected() {
        for src in [
            "https://eu-prod.asyncgw.teams.microsoft.com/v1/objects/views/video",
            "https://eu-prod.asyncgw.teams.microsoft.com/v1/objects//views/video",
            "https://eu-prod.asyncgw.teams.microsoft.com/v1/objects/a/b/views/video",
            " https://eu-prod.asyncgw.teams.microsoft.com/v1/objects/a/views/video",
        ] {
            assert_eq!(video_thumbnail_url(src), None, "{src}");
        }
        for url in [
            "https://eu-prod.asyncgw.teams.microsoft.com/v1/objects/views/thumbnail",
            "https://eu-prod.asyncgw.teams.microsoft.com/v1/objects//views/thumbnail",
            "https://eu-prod.asyncgw.teams.microsoft.com/v1/objects/a/b/views/thumbnail",
            " https://eu-prod.asyncgw.teams.microsoft.com/v1/objects/a/views/thumbnail",
        ] {
            assert_eq!(thumbnail_video_url(url), None, "{url}");
        }
    }
}
