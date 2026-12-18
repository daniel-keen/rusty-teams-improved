use serde_json::Value;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no browser on {endpoint}: {reason}")]
    NoBrowser { endpoint: String, reason: String },
    #[error("no open Teams or Outlook tab in the browser")]
    NoAppTab,
    #[error("Microsoft 365 login required: {0}")]
    LoginRequired(String),
    #[error("no fresh token for {scope}{detail}")]
    NoFreshToken { scope: String, detail: String },
    #[error("HTTP {status}: {message} ({url})")]
    Api {
        status: u16,
        url: String,
        message: String,
        body: Box<Value>,
    },
    #[error("browser protocol error: {0}")]
    Cdp(String),
    #[error("tab connection lost during a write ({0}); check whether it was sent before retrying")]
    WriteInterrupted(String),
}

impl Error {
    pub fn api(status: u16, url: &str, body: Value) -> Self {
        let message = extract_api_message(&body)
            .unwrap_or_else(|| body.to_string().chars().take(300).collect());
        Error::Api {
            status,
            url: url.to_owned(),
            message,
            body: Box::new(body),
        }
    }

    /// Microsoft refused the refresh token, e.g. a tenant that wants MFA: only a sign-in page can help.
    pub fn refresh_refused(&self) -> bool {
        matches!(self, Error::NoFreshToken { detail, .. } if is_refusal(detail))
    }

    /// Clean server-provided message when this is an `Error::Api` with a non-empty message.
    pub fn api_message(&self) -> Option<&str> {
        match self {
            Error::Api { message, .. } => {
                let trimmed = message.trim();
                (!trimmed.is_empty()).then_some(trimmed)
            }
            _ => None,
        }
    }

    /// AADSTS50020: the org removed this guest account. Teams may still list the org, but no
    /// sign-in can open it again.
    pub fn account_removed(&self) -> bool {
        matches!(self, Error::NoFreshToken { detail, .. } if detail.contains("AADSTS50020"))
    }

    /// Every refresh token in Teams web has expired (`fetch.js`). Unlike a refusal by Microsoft,
    /// Teams web keeps renewing in a hidden frame on its own, and that can still work: the sign-in
    /// cookie of login.microsoftonline.com outlives the refresh tokens.
    pub fn teams_session_expired(&self) -> bool {
        matches!(
            self,
            Error::NoFreshToken { detail, .. }
                if detail.contains(TEAMS_ASKS_TO_SIGN_IN)
                    || detail.contains(ALL_REFRESH_TOKENS_EXPIRED)
        )
    }

    /// Teams web itself flags that it needs a sign-in.
    pub fn teams_asks_for_sign_in(&self) -> bool {
        matches!(self, Error::NoFreshToken { detail, .. } if detail.contains(TEAMS_ASKS_TO_SIGN_IN))
    }
}

/// The reasons `fetch.js` gives when every refresh token in Teams web has expired.
const TEAMS_ASKS_TO_SIGN_IN: &str = "Teams web asks to sign in again";
const ALL_REFRESH_TOKENS_EXPIRED: &str = "all refresh tokens expired";

pub(crate) fn is_refusal(reason: &str) -> bool {
    reason.contains("invalid_grant") || reason.contains("interaction_required")
}

fn extract_api_message(body: &Value) -> Option<String> {
    let candidates = [
        "/error/innerError/policyViolation/policyTip/generalText",
        "/error/innererror/policyViolation/policyTip/generalText",
        "/error/message",
        "/message",
    ];
    for pointer in candidates {
        let Some(raw) = body.pointer(pointer).and_then(Value::as_str) else {
            continue;
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        // chatsvc often encodes a JSON object inside `message`, e.g. `{"subCode":"...","details":"..."}`.
        if trimmed.starts_with('{')
            && let Ok(inner) = serde_json::from_str::<Value>(trimmed)
        {
            for inner_pointer in [
                "/policyTip/generalText",
                "/policyViolation/policyTip/generalText",
                "/message",
                "/details",
                "/errorMessage",
                "/subCode",
            ] {
                if let Some(detail) = inner
                    .pointer(inner_pointer)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                {
                    return Some(detail.to_owned());
                }
            }
        }
        return Some(trimmed.to_owned());
    }
    None
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn api_error_uses_graph_message() {
        let error = Error::api(
            403,
            "https://graph.microsoft.com/v1.0/me",
            json!({"error": {"message": "Forbidden"}}),
        );
        assert_eq!(
            error.to_string(),
            "HTTP 403: Forbidden (https://graph.microsoft.com/v1.0/me)"
        );
        assert_eq!(error.api_message(), Some("Forbidden"));
    }

    #[test]
    fn api_error_prefers_policy_tip_and_unwraps_chatsvc_messages() {
        let policy = Error::api(
            400,
            "https://graph.microsoft.com/v1.0/chats/c/messages",
            json!({
                "error": {
                    "code": "PolicyViolation",
                    "message": "Blocked",
                    "innerError": {
                        "policyViolation": {
                            "policyTip": {
                                "generalText": "This message was blocked because it contains a file type that is not permitted."
                            }
                        }
                    }
                }
            }),
        );
        assert_eq!(
            policy.api_message(),
            Some("This message was blocked because it contains a file type that is not permitted.")
        );

        let chatsvc_plain = Error::api(
            400,
            "chatsvc",
            json!({"errorCode": 400, "message": "Message blocked: file type not permitted."}),
        );
        assert_eq!(
            chatsvc_plain.api_message(),
            Some("Message blocked: file type not permitted.")
        );

        let chatsvc_nested = Error::api(
            403,
            "chatsvc",
            json!({"errorCode": 209, "message": "{\"subCode\":\"FileTypeBlocked\",\"details\":\"File type .exe is not permitted\"}"}),
        );
        assert_eq!(
            chatsvc_nested.api_message(),
            Some("File type .exe is not permitted")
        );
    }

    #[test]
    fn a_refused_refresh_is_told_apart_from_a_missing_token() {
        let refused = |detail: &str| {
            Error::NoFreshToken {
                scope: "s".into(),
                detail: detail.into(),
            }
            .refresh_refused()
        };
        assert!(refused(
            " (token refresh failed in teams: invalid_grant: AADSTS50076: MFA)"
        ));
        assert!(refused(
            " (token refresh failed in teams: interaction_required)"
        ));
        assert!(!refused(" [teams: https://teams.cloud.microsoft/]"));
        let removed = Error::NoFreshToken {
            scope: "s".into(),
            detail: " (token refresh failed in teams: invalid_grant: AADSTS50020: User account \
                     does not exist in tenant)"
                .into(),
        };
        assert!(removed.account_removed());
        assert!(removed.refresh_refused());
        assert!(
            !Error::NoFreshToken {
                scope: "s".into(),
                detail: " (token refresh failed in teams: invalid_grant: AADSTS50076: MFA)".into(),
            }
            .account_removed()
        );
        assert!(!Error::LoginRequired("x".into()).refresh_refused());
    }

    #[test]
    fn an_expired_teams_session_is_told_apart_from_a_refusal() {
        let error = |detail: &str| Error::NoFreshToken {
            scope: "s".into(),
            detail: detail.into(),
        };
        let expired = error(
            " (token refresh failed in teams: interaction_required: Teams web asks to sign in again)",
        );
        assert!(expired.teams_session_expired());
        assert!(expired.refresh_refused());
        let expired_tokens = error(
            " (token refresh failed in teams: interaction_required: all refresh tokens expired)",
        );
        assert!(expired_tokens.teams_session_expired());
        assert!(expired_tokens.refresh_refused());
        assert!(
            !error(" (token refresh failed in teams: invalid_grant: AADSTS50076: MFA)")
                .teams_session_expired()
        );
        assert!(
            !Error::LoginRequired("Teams web asks to sign in again".into()).teams_session_expired()
        );
    }

    #[test]
    fn api_error_truncates_plain_bodies() {
        let Error::Api { message, .. } = Error::api(0, "u", json!("x".repeat(1000))) else {
            unreachable!()
        };
        assert_eq!(message.chars().count(), 300);
    }
}
