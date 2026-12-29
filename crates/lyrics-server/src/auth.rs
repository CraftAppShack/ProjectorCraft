use axum::Json;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Redirect, Response};
use lyrics_core::live::DisplayRole;
use lyrics_core::users::{AuthError, MasterSigningKey, UserStore};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::state::{AuthenticatedSession, ServerSharedState};

pub(crate) const SESSION_COOKIE_NAME: &str = "pc_session";

const LOGIN_HTML: &str = include_str!("../assets/login.html");

const DEFAULT_COOKIE_NOTICE_TEXT: &str = "Hinweis: Für die Anmeldung wird ausschließlich ein technisch notwendiges Session-Cookie (HttpOnly, SameSite=Lax) gesetzt. Es erfolgt kein Tracking und keine Weitergabe an Dritte.";

#[derive(Deserialize)]
pub(crate) struct LoginForm {
    username: String,
    pin: String,
    #[serde(default)]
    next: String,
}

pub(crate) fn extract_cookie(headers: &HeaderMap, target_name: &str) -> Option<String> {
    let cookies = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in cookies.split(';') {
        if let Some((name, val)) = part.trim().split_once('=') {
            if name.trim() == target_name {
                let decoded = percent_decode(val.trim());
                if !decoded.trim().is_empty() {
                    return Some(decoded.trim().to_owned());
                }
            }
        }
    }
    None
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut idx = 0;
    while idx < bytes.len() {
        if bytes[idx] == b'+' {
            out.push(b' ');
            idx += 1;
        } else if bytes[idx] == b'%' && idx + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[idx + 1]), hex_val(bytes[idx + 2])) {
                out.push((hi << 4) | lo);
                idx += 3;
                continue;
            }
            out.push(bytes[idx]);
            idx += 1;
        } else {
            out.push(bytes[idx]);
            idx += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Validates the signed technical session cookie against the live `UserStore` and `required_display`.
pub(crate) fn verify_session_for_display(
    headers: &HeaderMap,
    signing_key: &MasterSigningKey,
    user_store: &UserStore,
    required_display: DisplayRole,
) -> Option<AuthenticatedSession> {
    let token = extract_cookie(headers, SESSION_COOKIE_NAME)?;
    let (session_id, user_id, _cookie_role) = signing_key.verify_session_token(&token)?;
    let account = user_store.find_by_id(&user_id)?;
    if !account.enabled || !account.role.can_access_display(required_display) {
        return None;
    }
    Some(AuthenticatedSession {
        session_id,
        user_id: account.id.clone(),
        username: account.username.clone(),
        display_name: account.display_name.clone(),
        role: account.role,
    })
}

pub(crate) fn render_login_page(
    display: DisplayRole,
    next_path: &str,
    error_message: Option<&str>,
    show_cookie_notice: bool,
    custom_cookie_notice: Option<&str>,
) -> Html<String> {
    let (title, subtitle) = match display {
        DisplayRole::Projector => (
            "Projector Access",
            "Sign in with a Projector or Regie account to open the full-screen projection display.",
        ),
        DisplayRole::Musician => (
            "Musician Access",
            "Sign in with your username and PIN to access chord sheets, library, and stage chat.",
        ),
        DisplayRole::Prompter => (
            "Teleprompter Access",
            "Sign in with a Teleprompter or Regie account to view the stage teleprompter.",
        ),
        DisplayRole::Audience => (
            "Audience Access",
            "Sign in with your guest username and PIN to view live lyrics.",
        ),
        DisplayRole::Stream => ("Stream Access", "Sign in with a Regie account."),
    };
    let safe_next = sanitize_next_path(next_path, display);
    let error_html = match error_message {
        Some(msg) if !msg.is_empty() => format!("<p class=\"error\">{}</p>", escape_html(msg)),
        _ => String::new(),
    };
    let cookie_html = if show_cookie_notice {
        let notice_body = custom_cookie_notice
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_COOKIE_NOTICE_TEXT);
        let escaped = escape_html(notice_body).replace('\n', "<br>");
        format!("<div class=\"cookie-notice\">{escaped}</div>")
    } else {
        String::new()
    };

    let html = LOGIN_HTML
        .replace("<!--TITLE-->", title)
        .replace("<!--SUBTITLE-->", subtitle)
        .replace("<!--NEXT-->", safe_next)
        .replace("<!--ERROR-->", &error_html)
        .replace("<!--COOKIE_NOTICE-->", &cookie_html);
    Html(html)
}

fn sanitize_next_path(raw: &str, fallback: DisplayRole) -> &'static str {
    match raw.trim() {
        "/projector" => "/projector",
        "/musician" => "/musician",
        "/prompter" => "/prompter",
        "/audience" => "/audience",
        _ => match fallback {
            DisplayRole::Projector => "/projector",
            DisplayRole::Musician => "/musician",
            DisplayRole::Prompter => "/prompter",
            DisplayRole::Audience => "/audience",
            DisplayRole::Stream => "/stream",
        },
    }
}

fn display_for_next_path(next_path: &str) -> DisplayRole {
    match next_path.trim() {
        "/projector" => DisplayRole::Projector,
        "/prompter" => DisplayRole::Prompter,
        "/audience" => DisplayRole::Audience,
        _ => DisplayRole::Musician,
    }
}

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

async fn require_display_page(
    state: ServerSharedState,
    mut request: Request,
    next: Next,
    display: DisplayRole,
    next_path: &'static str,
) -> Response {
    let session = state.user_store.lock().ok().and_then(|store| {
        verify_session_for_display(request.headers(), &state.signing_key, &store, display)
    });

    if let Some(session) = session {
        request.extensions_mut().insert(session);
        return next.run(request).await;
    }

    let (show_cookie_notice, custom_cookie_notice) = state
        .auth_policy
        .lock()
        .map(|policy| (policy.show_cookie_notice, policy.cookie_notice_text.clone()))
        .unwrap_or((false, None));
    (
        StatusCode::UNAUTHORIZED,
        render_login_page(
            display,
            next_path,
            None,
            show_cookie_notice,
            custom_cookie_notice.as_deref(),
        ),
    )
        .into_response()
}

async fn require_display_api(
    state: ServerSharedState,
    mut request: Request,
    next: Next,
    display: DisplayRole,
) -> Response {
    let session = state.user_store.lock().ok().and_then(|store| {
        verify_session_for_display(request.headers(), &state.signing_key, &store, display)
    });

    if let Some(session) = session {
        request.extensions_mut().insert(session);
        return next.run(request).await;
    }

    (
        StatusCode::UNAUTHORIZED,
        Json(json!({ "error": "authentication_required" })),
    )
        .into_response()
}

pub(crate) async fn require_musician_page(
    State(state): State<ServerSharedState>,
    request: Request,
    next: Next,
) -> Response {
    require_display_page(state, request, next, DisplayRole::Musician, "/musician").await
}

pub(crate) async fn require_musician_api(
    State(state): State<ServerSharedState>,
    request: Request,
    next: Next,
) -> Response {
    require_display_api(state, request, next, DisplayRole::Musician).await
}

pub(crate) async fn require_prompter_page(
    State(state): State<ServerSharedState>,
    request: Request,
    next: Next,
) -> Response {
    require_display_page(state, request, next, DisplayRole::Prompter, "/prompter").await
}

pub(crate) async fn require_prompter_api(
    State(state): State<ServerSharedState>,
    request: Request,
    next: Next,
) -> Response {
    require_display_api(state, request, next, DisplayRole::Prompter).await
}

pub(crate) async fn require_audience_page_if_enabled(
    State(state): State<ServerSharedState>,
    request: Request,
    next: Next,
) -> Response {
    let require_pin = state
        .auth_policy
        .lock()
        .is_ok_and(|policy| policy.require_audience_pin);
    if !require_pin {
        return next.run(request).await;
    }
    require_display_page(state, request, next, DisplayRole::Audience, "/audience").await
}

pub(crate) async fn require_audience_ws_if_enabled(
    State(state): State<ServerSharedState>,
    request: Request,
    next: Next,
) -> Response {
    let require_pin = state
        .auth_policy
        .lock()
        .is_ok_and(|policy| policy.require_audience_pin);
    if !require_pin {
        return next.run(request).await;
    }
    require_display_api(state, request, next, DisplayRole::Audience).await
}

pub(crate) async fn require_projector_page_if_enabled(
    State(state): State<ServerSharedState>,
    request: Request,
    next: Next,
) -> Response {
    let require_pin = state
        .auth_policy
        .lock()
        .is_ok_and(|policy| policy.require_projector_pin);
    if !require_pin {
        return next.run(request).await;
    }
    require_display_page(state, request, next, DisplayRole::Projector, "/projector").await
}

pub(crate) async fn require_projector_ws_if_enabled(
    State(state): State<ServerSharedState>,
    request: Request,
    next: Next,
) -> Response {
    let require_pin = state
        .auth_policy
        .lock()
        .is_ok_and(|policy| policy.require_projector_pin);
    if !require_pin {
        return next.run(request).await;
    }
    require_display_api(state, request, next, DisplayRole::Projector).await
}

pub(crate) async fn post_login(
    State(state): State<ServerSharedState>,
    axum::Form(form): axum::Form<LoginForm>,
) -> Response {
    let display = display_for_next_path(&form.next);
    let next_path = sanitize_next_path(&form.next, display);
    let (show_cookie_notice, custom_cookie_notice, global_audience_max_slots) = state
        .auth_policy
        .lock()
        .map(|p| {
            (
                p.show_cookie_notice,
                p.cookie_notice_text.clone(),
                p.audience_max_slots,
            )
        })
        .unwrap_or((false, None, None));

    let auth_result = {
        let Ok(store) = state.user_store.lock() else {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                render_login_page(
                    display,
                    next_path,
                    Some("Internal authentication error."),
                    show_cookie_notice,
                    custom_cookie_notice.as_deref(),
                ),
            )
                .into_response();
        };
        match store.authenticate(&form.username, &form.pin, display) {
            Ok(account) => {
                let user_sessions = state.count_sessions_for_user(&account.id);
                let audience_sessions = state.count_audience_sessions();
                match store.check_slot_limit(
                    &account.id,
                    user_sessions,
                    global_audience_max_slots,
                    audience_sessions,
                ) {
                    Ok(()) => Ok((account.id.clone(), account.role)),
                    Err(err) => Err(err),
                }
            }
            Err(err) => Err(err),
        }
    };

    match auth_result {
        Ok((user_id, role)) => {
            let session_id = Uuid::new_v4().to_string();
            let token = state
                .signing_key
                .sign_session_token(&session_id, &user_id, role);
            let mut response = Redirect::to(next_path).into_response();
            if let Ok(cookie_value) = HeaderValue::from_str(&format!(
                "{SESSION_COOKIE_NAME}={token}; Path=/; HttpOnly; SameSite=Lax"
            )) {
                response
                    .headers_mut()
                    .insert(header::SET_COOKIE, cookie_value);
            }
            response
        }
        Err(err) => {
            let status = match err {
                AuthError::InvalidCredentials => StatusCode::UNAUTHORIZED,
                AuthError::AccountDisabled | AuthError::InsufficientRole => StatusCode::FORBIDDEN,
                AuthError::SlotLimitReached { .. } => StatusCode::TOO_MANY_REQUESTS,
            };
            let msg = err.to_string();
            (
                status,
                render_login_page(
                    display,
                    next_path,
                    Some(&msg),
                    show_cookie_notice,
                    custom_cookie_notice.as_deref(),
                ),
            )
                .into_response()
        }
    }
}

pub(crate) async fn post_logout() -> Response {
    let mut response = Redirect::to("/").into_response();
    if let Ok(cookie_value) = HeaderValue::from_str(&format!(
        "{SESSION_COOKIE_NAME}=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax"
    )) {
        response
            .headers_mut()
            .insert(header::SET_COOKIE, cookie_value);
    }
    response
}
