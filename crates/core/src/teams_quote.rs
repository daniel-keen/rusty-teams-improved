use std::collections::HashSet;

use graph::{KeptAttachment, MentionTarget, MessageExtras, OutgoingMention};
use scraper::{ElementRef, Html};
use serde_json::{Value, json};
use store::MessageRecord;

use crate::markdown::escape_html;
use crate::preview::quote_preview;
use crate::stored::attachments;

const REPLY_ITEMTYPE: &str = "http://schema.skype.com/Reply";
const REPLY_ITEMTYPE_SUFFIX: &str = "schema.skype.com/Reply";
const MENTION_ITEMTYPE: &str = "http://schema.skype.com/Mention";
const MESSAGE_REFERENCE_CONTENT_TYPE: &str = "messageReference";
const ORGID_PREFIX: &str = "8:orgid:";
const LIVE_PREFIX: &str = "8:live:";
const BOT_PREFIX: &str = "28:";
const FORMAT_VARIANT: &str = "TEAMS";

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TeamsQuote {
    pub html: String,
    pub quoted_message: Value,
}

/// Teams' `createBlockquoteTag`: no quote of a deleted message or without sender or name; the preview may be empty.
pub(crate) fn teams_quote(record: &MessageRecord) -> Option<TeamsQuote> {
    if record.deleted {
        return None;
    }
    let sender_mri = sender_mri(record)?;
    let sender_name = record
        .sender_name
        .as_deref()
        .filter(|name| !name.is_empty())?;
    let preview = quote_preview(&record.body_html, &attachments(record));
    let time = record.created_at.timestamp_millis();
    let html = format!(
        "<blockquote itemscope=\"\" itemtype=\"{REPLY_ITEMTYPE}\" itemid=\"{}\"><strong itemprop=\"mri\" itemid=\"{}\">{}</strong><span itemprop=\"time\" itemid=\"{time}\"></span><p itemprop=\"preview\">{}</p></blockquote>",
        escape_html(&record.message_id),
        escape_html(&sender_mri),
        escape_html(sender_name),
        escape_html(&preview),
    );
    let quoted_message = json!({
        "messageId": record.message_id,
        "sender": sender_mri,
        "time": time,
    });
    Some(TeamsQuote {
        html,
        quoted_message,
    })
}

/// The `properties` Teams' `sendMessageInConv` writes; `None` when a mention has no chatsvc shape here.
pub(crate) fn message_properties(
    quote: Option<&TeamsQuote>,
    mentions: &[OutgoingMention],
    importance: Option<&str>,
    files: &Value,
) -> Option<Value> {
    let mention_entries = mention_entries(mentions)?;
    let quoted: Vec<Value> = quote
        .map(|quote| quote.quoted_message.clone())
        .into_iter()
        .collect();
    Some(json!({
        "importance": importance.unwrap_or_default(),
        "links": "[]",
        "mentions": Value::Array(mention_entries).to_string(),
        "onbehalfof": null,
        "files": files.to_string(),
        "qtdMsgs": Value::Array(quoted).to_string(),
        "formatVariant": FORMAT_VARIANT,
    }))
}

/// The chatsvc `mentions` entries; `None` for a team or tag mention (their chatsvc ids are not at hand).
pub(crate) fn mention_entries(mentions: &[OutgoingMention]) -> Option<Vec<Value>> {
    mentions.iter().map(mention_entry).collect()
}

fn mention_entry(mention: &OutgoingMention) -> Option<Value> {
    let (mri, mention_type) = match &mention.target {
        MentionTarget::User { user_id } => (user_mri(user_id), "person"),
        MentionTarget::Everyone { chat_id } => (chat_id.clone(), "everyone"),
        MentionTarget::Channel { channel_id } => (channel_id.clone(), "channel"),
        MentionTarget::Team { .. } | MentionTarget::Tag { .. } => return None,
    };
    Some(json!({
        "@type": MENTION_ITEMTYPE,
        "itemid": mention.id.to_string(),
        "mri": mri,
        "mentionType": mention_type,
        "displayName": mention.text,
    }))
}

pub(crate) fn chatsvc_mention_html(html: &str, mentions: &[OutgoingMention]) -> String {
    let mut converted = html.to_owned();
    for mention in mentions {
        converted = converted.replace(
            &format!("<at id=\"{}\">", mention.id),
            &format!(
                "<span itemscope=\"\" itemtype=\"{MENTION_ITEMTYPE}\" itemid=\"{}\">",
                mention.id
            ),
        );
    }
    converted.replace("</at>", "</span>")
}

fn sender_mri(record: &MessageRecord) -> Option<String> {
    match (&record.sender_id, &record.sender_application_id) {
        (Some(user_id), _) => Some(user_mri(user_id)),
        (None, Some(application_id)) if application_id.contains(':') => {
            Some(application_id.clone())
        }
        (None, Some(application_id)) => Some(format!("{BOT_PREFIX}{application_id}")),
        (None, None) => None,
    }
}

fn user_mri(user_id: &str) -> String {
    user_mri_with_prefix(user_id, ORGID_PREFIX)
}

fn user_mri_with_prefix(user_id: &str, prefix: &str) -> String {
    if user_id.contains(':') {
        user_id.to_owned()
    } else {
        format!("{prefix}{user_id}")
    }
}

fn bot_mri(application_id: &str) -> String {
    if application_id.contains(':') {
        application_id.to_owned()
    } else {
        format!("{BOT_PREFIX}{application_id}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChatsvcEditPayload {
    pub html: String,
    pub qtd_msgs: Option<String>,
    pub files: Option<String>,
}

/// Converts a Graph-shaped `messageReference` attachment back into a Teams chatsvc reply
/// `<blockquote>` and `qtdMsgs` entry so editing via chatsvc PUT preserves the quote.
pub(crate) fn kept_attachment_quote(
    kept: &KeptAttachment,
    user_prefix: &str,
) -> Option<TeamsQuote> {
    if kept.content_type.as_deref() != Some(MESSAGE_REFERENCE_CONTENT_TYPE) {
        return None;
    }
    let raw = kept.content.as_deref()?;
    let value: Value = serde_json::from_str(raw).ok()?;
    let message_id = value
        .get("messageId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .unwrap_or(&kept.id);
    if message_id.is_empty() {
        return None;
    }
    let preview = value
        .get("messagePreview")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let sender_mri = value
        .pointer("/messageSender/user/id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(|id| user_mri_with_prefix(id, user_prefix))
        .or_else(|| {
            value
                .pointer("/messageSender/application/id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .map(bot_mri)
        });
    let sender_name = value
        .pointer("/messageSender/user/displayName")
        .and_then(Value::as_str)
        .or_else(|| {
            value
                .pointer("/messageSender/application/displayName")
                .and_then(Value::as_str)
        })
        .filter(|name| !name.is_empty());
    let time = message_id.parse::<i64>().ok();
    let sender_tag = match (sender_mri.as_deref(), sender_name) {
        (Some(mri), Some(name)) => format!(
            "<strong itemprop=\"mri\" itemid=\"{}\">{}</strong>",
            escape_html(mri),
            escape_html(name),
        ),
        (None, Some(name)) => format!("<strong itemprop=\"mri\">{}</strong>", escape_html(name)),
        (Some(mri), None) => format!(
            "<strong itemprop=\"mri\" itemid=\"{}\"></strong>",
            escape_html(mri)
        ),
        (None, None) => String::new(),
    };
    let time_tag = time
        .map(|millis| format!("<span itemprop=\"time\" itemid=\"{millis}\"></span>"))
        .unwrap_or_default();
    let html = format!(
        "<blockquote itemscope=\"\" itemtype=\"{REPLY_ITEMTYPE}\" itemid=\"{}\">{sender_tag}{time_tag}<p itemprop=\"preview\">{}</p></blockquote>",
        escape_html(message_id),
        escape_html(preview),
    );
    let mut quoted = serde_json::Map::new();
    quoted.insert("messageId".to_owned(), json!(message_id));
    if let Some(mri) = sender_mri {
        quoted.insert("sender".to_owned(), json!(mri));
    }
    if let Some(millis) = time {
        quoted.insert("time".to_owned(), json!(millis));
    }
    Some(TeamsQuote {
        html,
        quoted_message: Value::Object(quoted),
    })
}

/// Extracts `qtdMsgs` entries from inline `<blockquote itemtype="...schema.skype.com/Reply">` tags.
pub(crate) fn inline_quoted_messages(html: &str) -> Vec<Value> {
    let fragment = Html::parse_fragment(html);
    let mut quoted = Vec::new();
    for element in fragment
        .root_element()
        .descendants()
        .filter_map(ElementRef::wrap)
    {
        if element.value().name() != "blockquote"
            || !element
                .value()
                .attr("itemtype")
                .is_some_and(|itemtype| itemtype.contains(REPLY_ITEMTYPE_SUFFIX))
            || element
                .ancestors()
                .filter_map(ElementRef::wrap)
                .any(|ancestor| ancestor.value().name() == "blockquote")
        {
            continue;
        }
        let Some(message_id) = element.value().attr("itemid").filter(|id| !id.is_empty()) else {
            continue;
        };
        let sender = element
            .descendants()
            .filter_map(ElementRef::wrap)
            .find(|child| child.value().attr("itemprop") == Some("mri"))
            .and_then(|child| child.value().attr("itemid"))
            .filter(|mri| !mri.is_empty());
        let time = element
            .descendants()
            .filter_map(ElementRef::wrap)
            .find(|child| child.value().attr("itemprop") == Some("time"))
            .and_then(|child| child.value().attr("itemid"))
            .and_then(|millis| millis.parse::<i64>().ok())
            .or_else(|| message_id.parse::<i64>().ok());
        let mut entry = serde_json::Map::new();
        entry.insert("messageId".to_owned(), json!(message_id));
        if let Some(mri) = sender {
            entry.insert("sender".to_owned(), json!(mri));
        }
        if let Some(millis) = time {
            entry.insert("time".to_owned(), json!(millis));
        }
        quoted.push(Value::Object(entry));
    }
    quoted
}

/// Builds the chatsvc PUT `content` HTML, `properties.qtdMsgs`, and `properties.files` for a work
/// message edit.
pub(crate) fn chatsvc_edit_payload(
    html: &str,
    mentions: &[OutgoingMention],
    extras: &MessageExtras,
) -> ChatsvcEditPayload {
    chatsvc_edit_payload_with_prefix(html, mentions, extras, ORGID_PREFIX)
}

fn chatsvc_edit_payload_with_prefix(
    html: &str,
    mentions: &[OutgoingMention],
    extras: &MessageExtras,
    user_prefix: &str,
) -> ChatsvcEditPayload {
    let mut prefix = String::new();
    let mut quoted_messages = inline_quoted_messages(html);
    let mut seen_quote_ids: HashSet<String> = quoted_messages
        .iter()
        .filter_map(|entry| {
            entry
                .get("messageId")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .collect();
    for kept in &extras.kept {
        if let Some(quote) = kept_attachment_quote(kept, user_prefix) {
            let id = quote
                .quoted_message
                .get("messageId")
                .and_then(Value::as_str)
                .unwrap_or(&kept.id)
                .to_owned();
            if seen_quote_ids.insert(id) {
                prefix.push_str(&quote.html);
                quoted_messages.push(quote.quoted_message);
            }
        } else {
            prefix.push_str(&format!("<attachment id=\"{}\"></attachment>", kept.id));
        }
    }
    let body = if mentions.is_empty() {
        html.to_owned()
    } else {
        chatsvc_mention_html(html, mentions)
    };
    let files = (!extras.files.is_empty())
        .then(|| crate::chat_send::files_property(&extras.files).to_string());
    let qtd_msgs =
        (!quoted_messages.is_empty()).then(|| Value::Array(quoted_messages).to_string());
    ChatsvcEditPayload {
        html: format!("{prefix}{body}"),
        qtd_msgs,
        files,
    }
}

/// Builds the personal Teams Free chatsvc edit HTML and `properties.qtdMsgs` while keeping the
/// original message's reply quote and inline images intact.
pub fn personal_edit_payload(
    original: Option<&MessageRecord>,
    html: &str,
) -> (String, Option<String>) {
    let Some(record) = original else {
        return (html.to_owned(), None);
    };
    let preserved = crate::stored::edit_preserved(record);
    let body = format!(
        "{}{html}{}",
        preserved.reply_quotes_html, preserved.images_html
    );
    let extras = MessageExtras {
        kept: preserved.kept,
        files: preserved.files,
        ..MessageExtras::default()
    };
    let payload = chatsvc_edit_payload_with_prefix(&body, &[], &extras, LIVE_PREFIX);
    (payload.html, payload.qtd_msgs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mention(id: u32, target: MentionTarget) -> OutgoingMention {
        OutgoingMention {
            id,
            text: "Ada".into(),
            target,
        }
    }

    fn quote() -> TeamsQuote {
        TeamsQuote {
            html: String::new(),
            quoted_message: json!({"messageId": "1"}),
        }
    }

    #[test]
    fn a_quote_reply_gets_the_teams_property_set() {
        let properties = message_properties(Some(&quote()), &[], None, &json!([])).unwrap();
        assert_eq!(
            properties,
            json!({
                "importance": "",
                "links": "[]",
                "mentions": "[]",
                "onbehalfof": null,
                "files": "[]",
                "qtdMsgs": "[{\"messageId\":\"1\"}]",
                "formatVariant": "TEAMS",
            })
        );
    }

    #[test]
    fn person_mentions_become_teams_spans_and_a_mentions_property() {
        let mentions = [mention(
            0,
            MentionTarget::User {
                user_id: "user-ada".into(),
            },
        )];
        let html = chatsvc_mention_html("hi <at id=\"0\">Ada</at>", &mentions);
        assert_eq!(
            html,
            "hi <span itemscope=\"\" itemtype=\"http://schema.skype.com/Mention\" itemid=\"0\">Ada</span>"
        );
        let properties =
            message_properties(Some(&quote()), &mentions, Some("high"), &json!([])).unwrap();
        assert_eq!(properties["importance"], "high");
        assert_eq!(properties["qtdMsgs"], "[{\"messageId\":\"1\"}]");
        let entries: Value =
            serde_json::from_str(properties["mentions"].as_str().unwrap()).unwrap();
        assert_eq!(
            entries,
            json!([{
                "@type": "http://schema.skype.com/Mention",
                "itemid": "0",
                "mri": "8:orgid:user-ada",
                "mentionType": "person",
                "displayName": "Ada",
            }])
        );
    }

    #[test]
    fn an_everyone_mention_names_the_chat_itself() {
        let everyone = mention(
            0,
            MentionTarget::Everyone {
                chat_id: "19:g@thread.v2".into(),
            },
        );
        let entries = mention_entries(&[everyone]).unwrap();
        assert_eq!(entries[0]["mri"], "19:g@thread.v2");
        assert_eq!(entries[0]["mentionType"], "everyone");
    }

    #[test]
    fn a_channel_mention_names_the_channel_thread() {
        let channel = mention(
            1,
            MentionTarget::Channel {
                channel_id: "19:c@thread.tacv2".into(),
            },
        );
        let entries = mention_entries(&[channel]).unwrap();
        assert_eq!(entries[0]["mri"], "19:c@thread.tacv2");
        assert_eq!(entries[0]["mentionType"], "channel");
        assert_eq!(entries[0]["itemid"], "1");
    }

    #[test]
    fn team_and_tag_mentions_have_no_chatsvc_shape() {
        for target in [
            MentionTarget::Team {
                team_id: "team-1".into(),
            },
            MentionTarget::Tag {
                tag_id: "tag-1".into(),
            },
        ] {
            let mentions = [mention(0, target)];
            assert!(message_properties(Some(&quote()), &mentions, None, &json!([])).is_none());
        }
    }

    #[test]
    fn a_bot_sender_is_quoted_with_its_28_mri() {
        let record = MessageRecord {
            message_id: "5".into(),
            sender_name: Some("Echo".into()),
            sender_application_id: Some("app-1".into()),
            body_html: "<p>pong</p>".into(),
            ..MessageRecord::default()
        };
        let quote = teams_quote(&record).unwrap();
        assert_eq!(quote.quoted_message["sender"], "28:app-1");
        assert!(quote.html.contains("itemid=\"28:app-1\">Echo</strong>"));
    }

    #[test]
    fn an_image_only_message_is_quoted_with_a_camera() {
        let record = MessageRecord {
            message_id: "7".into(),
            sender_id: Some("user-ada".into()),
            sender_name: Some("Ada".into()),
            body_html:
                r#"<p><img src="https://graph.microsoft.com/v1.0/x/$value" alt="image"></p>"#.into(),
            ..MessageRecord::default()
        };
        let quote = teams_quote(&record).unwrap();
        assert!(quote.html.contains("<p itemprop=\"preview\">\u{1F4F7}</p>"));
    }

    #[test]
    fn a_forward_without_text_is_still_quoted_with_an_empty_preview() {
        let record = MessageRecord {
            message_id: "8".into(),
            sender_id: Some("user-ada".into()),
            sender_name: Some("Ada".into()),
            body_html: r#"<attachment id="1792149081221"></attachment>"#.into(),
            attachments_json: r#"[{"content_type":"forwardedMessageReference","name":null,"url":null,"text":null,"size":null,"quote":null,"id":"1792149081221","content":null}]"#.into(),
            ..MessageRecord::default()
        };
        let quote = teams_quote(&record).unwrap();
        assert!(quote.html.contains("<p itemprop=\"preview\"></p>"));
        let deleted = MessageRecord {
            deleted: true,
            ..record
        };
        assert!(teams_quote(&deleted).is_none());
    }

    #[test]
    fn chatsvc_edit_converts_message_reference_to_reply_blockquote_and_qtd_msgs() {
        let extras = MessageExtras {
            kept: vec![KeptAttachment {
                id: "1751975663649".into(),
                content_type: Some("messageReference".into()),
                content: Some(
                    json!({
                        "messageId": "1751975663649",
                        "messagePreview": "old & true",
                        "messageSender": {"user": {"id": "ann", "displayName": "Ann"}}
                    })
                    .to_string(),
                ),
                content_url: None,
                name: None,
                teams_app_id: None,
            }],
            ..MessageExtras::default()
        };
        let code_html = r#"<p>see:</p><p itemtype="http://schema.skype.com/CodeBlockEditor" id="codeBlockEditor-1">&nbsp;</p><pre itemid="codeBlockEditor-1" class="language-rs"><code>let x = 1;</code></pre>"#;
        let payload = chatsvc_edit_payload(code_html, &[], &extras);
        assert_eq!(
            payload.html,
            format!(
                r#"<blockquote itemscope="" itemtype="http://schema.skype.com/Reply" itemid="1751975663649"><strong itemprop="mri" itemid="8:orgid:ann">Ann</strong><span itemprop="time" itemid="1751975663649"></span><p itemprop="preview">old &amp; true</p></blockquote>{code_html}"#
            )
        );
        assert!(!payload.html.contains("<attachment "));
        let qtd: Value = serde_json::from_str(payload.qtd_msgs.as_deref().unwrap()).unwrap();
        assert_eq!(
            qtd,
            json!([{"messageId": "1751975663649", "sender": "8:orgid:ann", "time": 1751975663649i64}])
        );
    }

    #[test]
    fn chatsvc_edit_extracts_qtd_msgs_from_inline_reply_blockquote() {
        let quote = r#"<blockquote itemscope="" itemtype="http://schema.skype.com/Reply" itemid="1751975663649"><strong itemprop="mri" itemid="8:orgid:ann">Ann</strong><span itemprop="time" itemid="1751975663649"></span><p itemprop="preview">hello</p></blockquote>"#;
        let html = format!("{quote}<p>edited</p>");
        let payload = chatsvc_edit_payload(&html, &[], &MessageExtras::default());
        assert_eq!(payload.html, html);
        let qtd: Value = serde_json::from_str(payload.qtd_msgs.as_deref().unwrap()).unwrap();
        assert_eq!(
            qtd,
            json!([{"messageId": "1751975663649", "sender": "8:orgid:ann", "time": 1751975663649i64}])
        );
    }

    #[test]
    fn edited_reply_with_code_block_round_trips_through_native_sync() {
        let incoming = json!({
            "id": "1794474789021",
            "messagetype": "RichText/Html",
            "content": r#"<blockquote itemscope="" itemtype="http://schema.skype.com/Reply" itemid="1751975663649"><strong itemprop="mri" itemid="8:orgid:ann">Ann</strong><span itemprop="time" itemid="1751975663649"></span><p itemprop="preview">original question</p></blockquote><p>first reply</p>"#,
            "from": "https://teams.cloud.microsoft/api/chatsvc/emea/v1/users/ME/contacts/8:orgid:me",
            "imdisplayname": "Me",
            "originalarrivaltime": "2026-11-12T09:13:09.0210000Z",
            "composetime": "2026-11-12T09:13:09.0210000Z",
            "version": "1794474789021",
            "properties": {},
        });
        let graph = crate::native::graph_message("19:chat@thread.v2", &incoming).unwrap();
        let stored = crate::mapping::message_record("19:chat@thread.v2", &graph).unwrap();

        let edited_body = r#"<p>updated</p><p itemtype="http://schema.skype.com/CodeBlockEditor" id="codeBlockEditor-1">&nbsp;</p><pre itemid="codeBlockEditor-1" class="language-rust"><code>println!("hi");</code></pre>"#;
        let preserved = crate::stored::edit_preserved(&stored);
        let mut optimistic = stored.clone();
        optimistic.body_html = preserved.apply_to_html(edited_body);

        let remote_preserved = crate::stored::edit_preserved(&optimistic);
        let extras = MessageExtras {
            kept: remote_preserved.kept,
            files: remote_preserved.files,
            ..MessageExtras::default()
        };
        let payload = chatsvc_edit_payload(
            &format!("{}{edited_body}{}", remote_preserved.reply_quotes_html, remote_preserved.images_html),
            &[],
            &extras,
        );

        let mut after_edit = incoming.clone();
        after_edit["content"] = json!(payload.html);
        after_edit["properties"]["qtdMsgs"] = json!(payload.qtd_msgs.unwrap());
        let refreshed = crate::native::graph_message("19:chat@thread.v2", &after_edit).unwrap();
        let refreshed_record = crate::mapping::message_record("19:chat@thread.v2", &refreshed).unwrap();
        let quote = crate::stored::message_quote(&refreshed_record).unwrap();
        assert_eq!(quote.message_id, "1751975663649");
        assert_eq!(quote.sender_name.as_deref(), Some("Ann"));
        assert_eq!(quote.preview, "original question");
        assert!(refreshed_record.body_html.contains("println!(\"hi\");"));
    }

    #[test]
    fn personal_edit_payload_preserves_quote_with_live_mri() {
        let record = MessageRecord {
            body_html: "<attachment id=\"1751975663649\"></attachment><p>before</p>".into(),
            attachments_json: r#"[{"content_type":"messageReference","name":null,"url":null,"text":null,"id":"1751975663649","content":"{\"messageId\":\"1751975663649\",\"messagePreview\":\"hi\",\"messageSender\":{\"user\":{\"id\":\"liveuser\",\"displayName\":\"Ada\"}}}","quote":{"message_id":"1751975663649","preview":"hi","sender_name":"Ada"}}]"#.into(),
            ..MessageRecord::default()
        };
        let (html, qtd_msgs) = personal_edit_payload(Some(&record), "<p>after</p>");
        assert!(html.starts_with(r#"<blockquote itemscope="" itemtype="http://schema.skype.com/Reply" itemid="1751975663649">"#));
        assert!(html.contains(r#"itemid="8:live:liveuser">Ada</strong>"#));
        assert!(html.ends_with("<p>after</p>"));
        let qtd: Value = serde_json::from_str(qtd_msgs.as_deref().unwrap()).unwrap();
        assert_eq!(
            qtd,
            json!([{"messageId": "1751975663649", "sender": "8:live:liveuser", "time": 1751975663649i64}])
        );
    }
}
