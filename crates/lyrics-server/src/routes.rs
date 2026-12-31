use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use lyrics_core::chat::{
    ChatRecipient, ChatRole, TELEPROMPTER_DISPLAY_NAME, TELEPROMPTER_USER_ID,
};
use lyrics_core::live::{DisplayRole, LiveState, QueueProposal};
use lyrics_core::media::{media_dir, media_mime_type, validate_media_filename};
use lyrics_core::model::CURRENT_SCHEMA_VERSION;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::broadcast;
use tokio::time::{Instant, MissedTickBehavior, interval};
use uuid::Uuid;

use crate::auth::{
    post_login, post_logout, require_audience_page_if_enabled, require_audience_ws_if_enabled,
    require_musician_api, require_musician_page, require_projector_page_if_enabled,
    require_projector_ws_if_enabled, require_prompter_api, require_prompter_page,
    verify_session_for_display,
};
use crate::state::{
    ActiveWsSession, AuthenticatedSession, ChatBroadcastEvent, LibrarySongListItem,
    ServerSharedState, now_unix_ms,
};

const AUDIENCE_HTML: &str = include_str!("../assets/audience.html");
const PROJECTOR_HTML: &str = include_str!("../assets/projector.html");
const MUSICIAN_HTML: &str = include_str!("../assets/musician.html");
const PROMPTER_HTML: &str = include_str!("../assets/prompter.html");
const STREAM_HTML: &str = include_str!("../assets/stream.html");

const WS_PING_INTERVAL: Duration = Duration::from_secs(15);
const WS_HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(45);

#[derive(Deserialize, Default)]
struct WsQuery {
    role: Option<String>,
}

#[derive(Deserialize)]
struct QueueRequest {
    song_id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    requested_by: String,
    #[serde(default)]
    note: String,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum ClientWsAction {
    ChatSend {
        recipient: ChatRecipient,
        text: String,
    },
    ChatRename {
        display_name: String,
    },
}

struct ChatSessionContext {
    session_id: String,
    user_id: String,
    role: ChatRole,
}

pub(crate) fn build_router(state: ServerSharedState) -> Router {
    let api_router = Router::new()
        .route("/songs", get(list_songs))
        .route("/songs/{id}", get(get_song))
        .route("/queue", get(list_queue).post(create_queue_proposal))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_musician_api,
        ));

    let musician_page_router = Router::new()
        .route("/musician", get(serve_musician))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_musician_page,
        ));

    let musician_ws_router = Router::new()
        .route("/ws/musician", get(ws_musician))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_musician_api,
        ));

    let prompter_page_router = Router::new()
        .route("/prompter", get(serve_prompter))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_prompter_page,
        ));

    let prompter_ws_router = Router::new()
        .route("/ws/prompter", get(ws_prompter))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_prompter_api,
        ));

    let audience_page_router = Router::new()
        .route("/audience", get(serve_audience))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_audience_page_if_enabled,
        ));

    let audience_ws_router = Router::new()
        .route("/ws/audience", get(ws_audience))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_audience_ws_if_enabled,
        ));

    let projector_page_router = Router::new()
        .route("/projector", get(serve_projector))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_projector_page_if_enabled,
        ));

    let projector_ws_router = Router::new()
        .route("/ws/projector", get(ws_projector))
        .route("/media/{filename}", get(serve_media_file))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_projector_ws_if_enabled,
        ));

    Router::new()
        .route("/", get(|| async { Redirect::temporary("/audience") }))
        .route("/stream", get(serve_stream))
        .route("/auth/login", post(post_login))
        .route("/auth/logout", post(post_logout))
        .route("/ws", get(ws_dynamic))
        .route("/ws/stream", get(ws_stream))
        .merge(audience_page_router)
        .merge(audience_ws_router)
        .merge(projector_page_router)
        .merge(projector_ws_router)
        .merge(musician_page_router)
        .merge(musician_ws_router)
        .merge(prompter_page_router)
        .merge(prompter_ws_router)
        .nest("/api", api_router)
        .with_state(state)
}

/// Minimal passwordless router used exclusively by the loopback-only (`127.0.0.1:0`)
/// local Beamer surface on the same presentation machine.
/// Exposes ONLY `/projector`, `/ws/projector`, and `/media/{filename}` (no auth, no API, no chat).
pub(crate) fn build_local_projector_router(state: ServerSharedState) -> Router {
    Router::new()
        .route("/", get(|| async { Redirect::temporary("/projector?local=1") }))
        .route("/projector", get(serve_projector))
        .route("/ws/projector", get(ws_projector))
        .route("/media/{filename}", get(serve_media_file))
        .with_state(state)
}

async fn serve_audience() -> Response {
    let mut response = Html(AUDIENCE_HTML).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn serve_projector() -> Response {
    let mut response = Html(PROJECTOR_HTML).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn serve_musician() -> Response {
    let mut response = Html(MUSICIAN_HTML).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn serve_prompter() -> Response {
    let mut response = Html(PROMPTER_HTML).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn serve_stream() -> Response {
    let mut response = Html(STREAM_HTML).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn serve_media_file(
    State(state): State<ServerSharedState>,
    headers: HeaderMap,
    Path(filename): Path<String>,
) -> Response {
    let Some(valid_name) = validate_media_filename(&filename) else {
        return (StatusCode::BAD_REQUEST, "invalid media filename").into_response();
    };
    let Some(mime) = media_mime_type(valid_name) else {
        return (StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported media type").into_response();
    };
    let root = state
        .library_root
        .lock()
        .ok()
        .and_then(|guard| guard.clone());
    let Some(library_root) = root else {
        return (StatusCode::NOT_FOUND, "library not loaded").into_response();
    };
    let full_path = media_dir(&library_root).join(valid_name);
    let read_result = tokio::task::spawn_blocking(move || std::fs::read(&full_path)).await;
    match read_result {
        Ok(Ok(bytes)) => {
            let total = bytes.len();
            if let Some(range_header) = headers
                .get(header::RANGE)
                .and_then(|val| val.to_str().ok())
            {
                if let Some((start, end)) = parse_byte_range(range_header, total) {
                    let slice = bytes[start..=end].to_vec();
                    let mut response = (StatusCode::PARTIAL_CONTENT, slice).into_response();
                    let resp_headers = response.headers_mut();
                    resp_headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
                    resp_headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
                    if let Ok(val) = HeaderValue::from_str(&format!("bytes {start}-{end}/{total}"))
                    {
                        resp_headers.insert(header::CONTENT_RANGE, val);
                    }
                    resp_headers.insert(
                        header::CACHE_CONTROL,
                        HeaderValue::from_static("public, max-age=3600"),
                    );
                    return response;
                }
            }

            let mut response = bytes.into_response();
            let resp_headers = response.headers_mut();
            resp_headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
            resp_headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
            resp_headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=3600"),
            );
            response
        }
        _ => (StatusCode::NOT_FOUND, "media file not found").into_response(),
    }
}

fn parse_byte_range(header_val: &str, total: usize) -> Option<(usize, usize)> {
    if total == 0 {
        return None;
    }
    let spec = header_val.trim().strip_prefix("bytes=")?;
    let first = spec.split(',').next()?.trim();
    let (start_str, end_str) = first.split_once('-')?;
    if start_str.is_empty() {
        let suffix: usize = end_str.trim().parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total.saturating_sub(suffix);
        return Some((start, total - 1));
    }
    let start: usize = start_str.trim().parse().ok()?;
    if start >= total {
        return None;
    }
    let end = if end_str.trim().is_empty() {
        total - 1
    } else {
        end_str.trim().parse::<usize>().ok()?.min(total - 1)
    };
    (start <= end).then_some((start, end))
}

async fn list_songs(State(state): State<ServerSharedState>) -> Response {
    let songs = state.library_rx.borrow().clone();
    let items: Vec<LibrarySongListItem> = songs.iter().map(LibrarySongListItem::from).collect();
    Json(items).into_response()
}

async fn get_song(State(state): State<ServerSharedState>, Path(id): Path<String>) -> Response {
    let songs = state.library_rx.borrow().clone();
    if let Some(song) = songs.into_iter().find(|song| song.id == id) {
        Json(song).into_response()
    } else {
        (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "song_not_found" })),
        )
            .into_response()
    }
}

async fn list_queue(State(state): State<ServerSharedState>) -> Response {
    let proposals = state
        .queue_proposals
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default();
    Json(proposals).into_response()
}

async fn create_queue_proposal(
    State(state): State<ServerSharedState>,
    Extension(session): Extension<AuthenticatedSession>,
    Json(req): Json<QueueRequest>,
) -> Response {
    let song_id = req.song_id.trim();
    if song_id.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "song_id_required" })),
        )
            .into_response();
    }

    let resolved_title = if !req.title.trim().is_empty() {
        req.title.trim().to_owned()
    } else {
        state
            .library_rx
            .borrow()
            .iter()
            .find(|song| song.id == song_id)
            .map(|song| song.title.clone())
            .unwrap_or_else(|| song_id.to_owned())
    };

    let requested_by = if !req.requested_by.trim().is_empty() {
        req.requested_by.trim().to_owned()
    } else {
        session.display_name
    };

    let proposal = QueueProposal {
        schema_version: CURRENT_SCHEMA_VERSION,
        id: Uuid::new_v4().to_string(),
        song_id: song_id.to_owned(),
        title: resolved_title,
        requested_by,
        note: req.note.trim().to_owned(),
        created_at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    };

    if let Ok(mut queue) = state.queue_proposals.lock() {
        queue.push(proposal.clone());
    }

    (StatusCode::CREATED, Json(proposal)).into_response()
}

fn check_ws_slot_limits(
    state: &ServerSharedState,
    role: DisplayRole,
    session: Option<&AuthenticatedSession>,
) -> Result<(), Response> {
    let global_audience_max_slots = state
        .auth_policy
        .lock()
        .ok()
        .and_then(|p| p.audience_max_slots);

    if let Some(auth) = session {
        let user_sessions = state.count_sessions_for_user(&auth.user_id);
        let audience_sessions = state.count_audience_sessions();
        if let Ok(store) = state.user_store.lock() {
            if let Err(err) = store.check_slot_limit(
                &auth.user_id,
                user_sessions,
                global_audience_max_slots,
                audience_sessions,
            ) {
                return Err((
                    StatusCode::TOO_MANY_REQUESTS,
                    Json(json!({ "error": err.code(), "message": err.to_string() })),
                )
                    .into_response());
            }
        }
    } else if role == DisplayRole::Audience {
        if let Some(limit) = global_audience_max_slots.filter(|&n| n > 0) {
            if state.count_audience_sessions() >= limit {
                return Err((
                    StatusCode::TOO_MANY_REQUESTS,
                    Json(json!({ "error": "slot_limit_reached", "max_slots": limit })),
                )
                    .into_response());
            }
        }
    }
    Ok(())
}

async fn ws_dynamic(
    ws: WebSocketUpgrade,
    State(state): State<ServerSharedState>,
    headers: HeaderMap,
    Query(query): Query<WsQuery>,
) -> Response {
    let role = query
        .role
        .as_deref()
        .and_then(DisplayRole::from_query)
        .unwrap_or(DisplayRole::Audience);

    let require_auth = match role {
        DisplayRole::Musician | DisplayRole::Prompter => true,
        DisplayRole::Audience => state
            .auth_policy
            .lock()
            .is_ok_and(|policy| policy.require_audience_pin),
        DisplayRole::Projector => state
            .auth_policy
            .lock()
            .is_ok_and(|policy| policy.require_projector_pin),
        DisplayRole::Stream => false,
    };

    let session = if require_auth {
        let verified = state.user_store.lock().ok().and_then(|store| {
            verify_session_for_display(&headers, &state.signing_key, &store, role)
        });
        let Some(auth) = verified else {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "authentication_required" })),
            )
                .into_response();
        };
        Some(auth)
    } else {
        None
    };

    if let Err(resp) = check_ws_slot_limits(&state, role, session.as_ref()) {
        return resp;
    }

    ws.on_upgrade(move |socket| handle_ws_connection(socket, state, role, session))
}

async fn ws_audience(
    ws: WebSocketUpgrade,
    State(state): State<ServerSharedState>,
    session: Option<Extension<AuthenticatedSession>>,
) -> Response {
    let auth = session.map(|ext| ext.0);
    if let Err(resp) = check_ws_slot_limits(&state, DisplayRole::Audience, auth.as_ref()) {
        return resp;
    }
    ws.on_upgrade(move |socket| handle_ws_connection(socket, state, DisplayRole::Audience, auth))
}

async fn ws_projector(
    ws: WebSocketUpgrade,
    State(state): State<ServerSharedState>,
    session: Option<Extension<AuthenticatedSession>>,
) -> Response {
    let auth = session.map(|ext| ext.0);
    if let Err(resp) = check_ws_slot_limits(&state, DisplayRole::Projector, auth.as_ref()) {
        return resp;
    }
    ws.on_upgrade(move |socket| handle_ws_connection(socket, state, DisplayRole::Projector, auth))
}

async fn ws_musician(
    ws: WebSocketUpgrade,
    State(state): State<ServerSharedState>,
    Extension(session): Extension<AuthenticatedSession>,
) -> Response {
    if let Err(resp) = check_ws_slot_limits(&state, DisplayRole::Musician, Some(&session)) {
        return resp;
    }
    ws.on_upgrade(move |socket| {
        handle_ws_connection(socket, state, DisplayRole::Musician, Some(session))
    })
}

async fn ws_prompter(
    ws: WebSocketUpgrade,
    State(state): State<ServerSharedState>,
    Extension(session): Extension<AuthenticatedSession>,
) -> Response {
    if let Err(resp) = check_ws_slot_limits(&state, DisplayRole::Prompter, Some(&session)) {
        return resp;
    }
    ws.on_upgrade(move |socket| {
        handle_ws_connection(socket, state, DisplayRole::Prompter, Some(session))
    })
}

async fn ws_stream(ws: WebSocketUpgrade, State(state): State<ServerSharedState>) -> Response {
    ws.on_upgrade(move |socket| handle_ws_connection(socket, state, DisplayRole::Stream, None))
}

async fn handle_ws_connection(
    mut socket: WebSocket,
    state: ServerSharedState,
    role: DisplayRole,
    session: Option<AuthenticatedSession>,
) {
    let ws_session_id = Uuid::new_v4().to_string();
    if let Ok(mut active) = state.active_sessions.lock() {
        active.insert(
            ws_session_id.clone(),
            ActiveWsSession {
                user_id: session.as_ref().map(|s| s.user_id.clone()),
                display_role: role,
            },
        );
    }

    let mut rx = state.live_state_rx.clone();

    // Send current filtered live state immediately upon connection.
    let initial = serialize_for_role(&rx.borrow(), role);
    if let Ok(json) = initial {
        if socket.send(Message::Text(json.into())).await.is_err() {
            cleanup_ws_session(&state, &ws_session_id, None);
            return;
        }
    }

    // Register chat presence ONLY for Musician and Teleprompter clients (never Audience / Stream).
    let chat_ctx = match (role, session.as_ref()) {
        (DisplayRole::Musician, Some(auth)) => {
            if let Ok(mut chat) = state.chat_state.lock() {
                chat.register_session(
                    ws_session_id.clone(),
                    auth.user_id.clone(),
                    auth.display_name.clone(),
                    ChatRole::Musician,
                    now_unix_ms(),
                );
            }
            let _ = state.chat_events_tx.send(ChatBroadcastEvent::StateChanged);
            Some(ChatSessionContext {
                session_id: ws_session_id.clone(),
                user_id: auth.user_id.clone(),
                role: ChatRole::Musician,
            })
        }
        (DisplayRole::Prompter, _) => {
            if let Ok(mut chat) = state.chat_state.lock() {
                chat.register_session(
                    ws_session_id.clone(),
                    TELEPROMPTER_USER_ID.to_owned(),
                    TELEPROMPTER_DISPLAY_NAME.to_owned(),
                    ChatRole::Teleprompter,
                    now_unix_ms(),
                );
            }
            let _ = state.chat_events_tx.send(ChatBroadcastEvent::StateChanged);
            Some(ChatSessionContext {
                session_id: ws_session_id.clone(),
                user_id: TELEPROMPTER_USER_ID.to_owned(),
                role: ChatRole::Teleprompter,
            })
        }
        _ => None,
    };

    let mut chat_rx = chat_ctx.as_ref().map(|_| state.chat_events_tx.subscribe());
    let mut close_rx = (role == DisplayRole::Projector).then(|| state.projector_close_tx.subscribe());

    // Push initial filtered chat snapshot immediately to chat-capable clients.
    if let Some(ctx) = &chat_ctx {
        if let Some(snapshot_json) = serialize_chat_snapshot(&state, ctx.role, &ctx.user_id) {
            if socket.send(Message::Text(snapshot_json.into())).await.is_err() {
                cleanup_ws_session(&state, &ws_session_id, chat_ctx.as_ref());
                return;
            }
        }
    }

    // WebSocket keep-alive heartbeat: ping every 15s, disconnect cleanly after 45s without Pong/activity.
    let mut heartbeat = interval(WS_PING_INTERVAL);
    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    heartbeat.tick().await;
    let mut last_activity = Instant::now();

    loop {
        tokio::select! {
            _ = recv_close_signal(&mut close_rx), if close_rx.is_some() => {
                let _ = socket
                    .send(Message::Text(r#"{"event":"close_window"}"#.to_owned().into()))
                    .await;
                let _ = socket.send(Message::Close(None)).await;
                break;
            }
            changed = rx.changed() => {
                if changed.is_err() {
                    break;
                }
                let payload = serialize_for_role(&rx.borrow(), role);
                if let Ok(json) = payload {
                    if socket.send(Message::Text(json.into())).await.is_err() {
                        break;
                    }
                }
            }
            _ = heartbeat.tick() => {
                if last_activity.elapsed() >= WS_HEARTBEAT_TIMEOUT {
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                }
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
            }
            chat_event = recv_chat_event(&mut chat_rx), if chat_rx.is_some() => {
                let Some(ctx) = &chat_ctx else { continue };
                match chat_event {
                    Ok(ChatBroadcastEvent::StateChanged) | Err(broadcast::error::RecvError::Lagged(_)) => {
                        if let Some(snapshot_json) = serialize_chat_snapshot(&state, ctx.role, &ctx.user_id) {
                            if socket.send(Message::Text(snapshot_json.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                    Ok(ChatBroadcastEvent::Message(msg)) => {
                        let visible = state
                            .chat_state
                            .lock()
                            .is_ok_and(|chat| {
                                chat.plugin_enabled && chat.can_viewer_see(&msg, ctx.role, &ctx.user_id)
                            });
                        if visible {
                            if let Ok(json) = serde_json::to_string(&json!({
                                "event": "chat_message",
                                "message": msg,
                            })) {
                                if socket.send(Message::Text(json.into())).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Ping(data))) => {
                        last_activity = Instant::now();
                        if let Some(ctx) = &chat_ctx {
                            if let Ok(mut chat) = state.chat_state.lock() {
                                chat.touch_session(&ctx.session_id, now_unix_ms());
                            }
                        }
                        if socket.send(Message::Pong(data)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Pong(_))) => {
                        last_activity = Instant::now();
                        if let Some(ctx) = &chat_ctx {
                            if let Ok(mut chat) = state.chat_state.lock() {
                                chat.touch_session(&ctx.session_id, now_unix_ms());
                            }
                        }
                    }
                    Some(Ok(Message::Text(text))) => {
                        last_activity = Instant::now();
                        if let Some(ctx) = &chat_ctx {
                            if let Some(reply_json) = handle_client_chat_text(&state, ctx, text.as_str()) {
                                if socket.send(Message::Text(reply_json.into())).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {
                        last_activity = Instant::now();
                    }
                    Some(Err(_)) => break,
                }
            }
        }
    }

    cleanup_ws_session(&state, &ws_session_id, chat_ctx.as_ref());
}

async fn recv_chat_event(
    rx: &mut Option<broadcast::Receiver<ChatBroadcastEvent>>,
) -> Result<ChatBroadcastEvent, broadcast::error::RecvError> {
    match rx.as_mut() {
        Some(receiver) => receiver.recv().await,
        None => std::future::pending().await,
    }
}

async fn recv_close_signal(rx: &mut Option<broadcast::Receiver<()>>) {
    match rx.as_mut() {
        Some(receiver) => {
            let _ = receiver.recv().await;
        }
        None => std::future::pending::<()>().await,
    }
}

fn serialize_chat_snapshot(
    state: &ServerSharedState,
    role: ChatRole,
    user_id: &str,
) -> Option<String> {
    let snapshot = state
        .chat_state
        .lock()
        .ok()?
        .snapshot_for_client(role, user_id);
    serde_json::to_string(&json!({
        "event": "chat_snapshot",
        "payload": snapshot,
    }))
    .ok()
}

fn handle_client_chat_text(
    state: &ServerSharedState,
    ctx: &ChatSessionContext,
    raw_text: &str,
) -> Option<String> {
    let Ok(action) = serde_json::from_str::<ClientWsAction>(raw_text) else {
        return None;
    };

    match action {
        ClientWsAction::ChatSend { recipient, text } => {
            let result = {
                let Ok(mut chat) = state.chat_state.lock() else {
                    return None;
                };
                chat.touch_session(&ctx.session_id, now_unix_ms());
                let sender_name = chat
                    .participants
                    .get(&ctx.user_id)
                    .map(|p| p.display_name.clone())
                    .unwrap_or_else(|| ctx.user_id.clone());
                chat.send_message(
                    &ctx.user_id,
                    &sender_name,
                    ctx.role,
                    recipient,
                    &text,
                    now_unix_ms(),
                    None,
                )
            };

            match result {
                Ok(msg) => {
                    let _ = state.chat_events_tx.send(ChatBroadcastEvent::Message(msg));
                    None
                }
                Err(error) => serde_json::to_string(&json!({
                    "event": "chat_error",
                    "code": error.code(),
                    "message": error.to_string(),
                }))
                .ok(),
            }
        }
        ClientWsAction::ChatRename { display_name } => {
            if ctx.role != ChatRole::Musician {
                return None;
            }
            let updated = state.chat_state.lock().is_ok_and(|mut chat| {
                chat.touch_session(&ctx.session_id, now_unix_ms());
                chat.update_display_name(&ctx.user_id, &display_name)
            });
            if updated {
                let _ = state.chat_events_tx.send(ChatBroadcastEvent::StateChanged);
            }
            None
        }
    }
}

fn cleanup_ws_session(
    state: &ServerSharedState,
    ws_session_id: &str,
    chat_ctx: Option<&ChatSessionContext>,
) {
    if let Ok(mut active) = state.active_sessions.lock() {
        active.remove(ws_session_id);
    }
    if let Some(ctx) = chat_ctx {
        if let Ok(mut chat) = state.chat_state.lock() {
            chat.unregister_session(&ctx.session_id);
        }
        let _ = state.chat_events_tx.send(ChatBroadcastEvent::StateChanged);
    }
}

pub(crate) fn serialize_for_role(
    live_state: &LiveState,
    role: DisplayRole,
) -> Result<String, serde_json::Error> {
    match role {
        DisplayRole::Audience => serde_json::to_string(&live_state.to_audience_payload()),
        DisplayRole::Projector => serde_json::to_string(&live_state.to_beamer_payload()),
        DisplayRole::Musician => serde_json::to_string(&live_state.to_musician_payload()),
        DisplayRole::Prompter => serde_json::to_string(&live_state.to_prompter_payload()),
        DisplayRole::Stream => serde_json::to_string(&live_state.to_stream_payload()),
    }
}
