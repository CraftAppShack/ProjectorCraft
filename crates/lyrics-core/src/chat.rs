use std::collections::{HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

pub const CHAT_MAX_MESSAGE_CHARS: usize = 300;
pub const CHAT_MAX_HISTORY: usize = 150;
pub const CHAT_DEFAULT_AUTO_HIDE_SECS: u32 = 10;
pub const CHAT_DEFAULT_RATE_LIMIT_MAX: u8 = 3;
pub const CHAT_DEFAULT_RATE_LIMIT_WINDOW_SECS: u64 = 10;

pub const REGIE_USER_ID: &str = "regie";
pub const TELEPROMPTER_USER_ID: &str = "teleprompter";
pub const DEFAULT_REGIE_DISPLAY_NAME: &str = "Regie";
pub const TELEPROMPTER_DISPLAY_NAME: &str = "Teleprompter";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    Regie,
    Musician,
    Teleprompter,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(tag = "kind", content = "user_id", rename_all = "snake_case")]
pub enum ChatRecipient {
    All,
    Regie,
    User(String),
    Teleprompter,
}

fn default_sender_role() -> ChatRole {
    ChatRole::Musician
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatMessage {
    pub id: String,
    pub sender_id: String,
    pub sender_name: String,
    #[serde(default = "default_sender_role")]
    pub sender_role: ChatRole,
    pub recipient: ChatRecipient,
    pub text: String,
    pub timestamp_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_hide_secs: Option<u32>,
}

/// Logical participant presence (collapses multiple concurrent tabs/devices with the same `user_id`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ParticipantPresence {
    pub user_id: String,
    pub display_name: String,
    pub role: ChatRole,
    pub active_sessions: usize,
    pub last_seen_ms: u64,
    pub muted: bool,
}

/// Filtered chat snapshot delivered to a specific client over WebSockets or REST.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatClientSnapshot {
    pub plugin_enabled: bool,
    pub chat_enabled: bool,
    pub regie_display_name: String,
    pub self_user_id: String,
    pub self_display_name: String,
    pub self_muted: bool,
    pub participants: Vec<ParticipantPresence>,
    pub messages: Vec<ChatMessage>,
}

#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum ChatError {
    #[error("Team chat plugin is disabled")]
    PluginDisabled,
    #[error("Chat is currently paused by Regie")]
    ChatPaused,
    #[error("Teleprompter is read-only and cannot send chat messages")]
    ReadOnlyRole,
    #[error("You have been muted by Regie")]
    SenderMuted,
    #[error("Musicians cannot send messages to the teleprompter")]
    RecipientForbidden,
    #[error("Message text cannot be empty")]
    EmptyMessage,
    #[error("Message exceeds maximum length of {max} characters")]
    MessageTooLong { max: usize },
    #[error("Too many messages — please wait {retry_after_secs}s before sending again")]
    RateLimited { retry_after_secs: u64 },
}

impl ChatError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::PluginDisabled => "chat_plugin_disabled",
            Self::ChatPaused => "chat_paused",
            Self::ReadOnlyRole => "teleprompter_read_only",
            Self::SenderMuted => "sender_muted",
            Self::RecipientForbidden => "recipient_forbidden",
            Self::EmptyMessage => "empty_message",
            Self::MessageTooLong { .. } => "message_too_long",
            Self::RateLimited { .. } => "rate_limited",
        }
    }
}

/// Central moderatable team-chat state with presence aggregation, visibility filtering,
/// per-musician muting, global pause, and sliding-window anti-spam rate limiting.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatState {
    pub plugin_enabled: bool,
    pub enabled: bool,
    pub regie_display_name: String,
    pub muted_users: HashSet<String>,
    pub participants: HashMap<String, ParticipantPresence>,
    pub messages: VecDeque<ChatMessage>,
    pub rate_limit_max_per_window: u8,
    pub rate_limit_window_secs: u64,
    #[serde(default)]
    pub teleprompter_receives_all: bool,
    /// Maps individual WebSocket `session_id` -> logical `user_id`.
    #[serde(skip)]
    sessions: HashMap<String, String>,
    /// Sliding-window message timestamps (in ms) per musician `user_id`.
    #[serde(skip)]
    rate_buckets: HashMap<String, VecDeque<u64>>,
}

impl Default for ChatState {
    fn default() -> Self {
        Self::new(false, DEFAULT_REGIE_DISPLAY_NAME)
    }
}

impl ChatState {
    pub fn new(plugin_enabled: bool, regie_display_name: impl Into<String>) -> Self {
        let name = normalize_regie_name(&regie_display_name.into());
        Self {
            plugin_enabled,
            enabled: true,
            regie_display_name: name,
            muted_users: HashSet::new(),
            participants: HashMap::new(),
            messages: VecDeque::new(),
            rate_limit_max_per_window: CHAT_DEFAULT_RATE_LIMIT_MAX,
            rate_limit_window_secs: CHAT_DEFAULT_RATE_LIMIT_WINDOW_SECS,
            teleprompter_receives_all: false,
            sessions: HashMap::new(),
            rate_buckets: HashMap::new(),
        }
    }

    pub fn set_plugin_enabled(&mut self, plugin_enabled: bool) {
        self.plugin_enabled = plugin_enabled;
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn set_regie_display_name(&mut self, name: &str) {
        self.regie_display_name = normalize_regie_name(name);
    }

    pub fn set_user_muted(&mut self, user_id: &str, muted: bool) {
        if user_id == REGIE_USER_ID || user_id == TELEPROMPTER_USER_ID {
            return;
        }
        if muted {
            self.muted_users.insert(user_id.to_owned());
        } else {
            self.muted_users.remove(user_id);
        }
        if let Some(participant) = self.participants.get_mut(user_id) {
            participant.muted = muted;
        }
    }

    pub fn is_user_muted(&self, user_id: &str) -> bool {
        self.muted_users.contains(user_id)
    }

    /// Registers a WebSocket session under its logical `user_id`.
    /// Multiple concurrent tabs/devices with the same `user_id` appear as a single participant
    /// with `active_sessions > 1`.
    pub fn register_session(
        &mut self,
        session_id: impl Into<String>,
        user_id: impl Into<String>,
        display_name: impl Into<String>,
        role: ChatRole,
        now_ms: u64,
    ) {
        let session_id = session_id.into();
        let user_id = user_id.into();
        let display_name = display_name.into();

        if let Some(previous_user) = self.sessions.insert(session_id, user_id.clone()) {
            if previous_user == user_id {
                if let Some(entry) = self.participants.get_mut(&user_id) {
                    entry.last_seen_ms = now_ms;
                    if !display_name.trim().is_empty() {
                        entry.display_name = display_name.trim().to_owned();
                    }
                }
                return;
            }
            self.decrement_participant(&previous_user);
        }

        let muted = self.muted_users.contains(&user_id);
        let cleaned_name = display_name.trim().to_owned();
        let entry = self
            .participants
            .entry(user_id.clone())
            .or_insert_with(|| ParticipantPresence {
                user_id: user_id.clone(),
                display_name: if cleaned_name.is_empty() {
                    default_display_name_for(&user_id, role)
                } else {
                    cleaned_name.clone()
                },
                role,
                active_sessions: 0,
                last_seen_ms: now_ms,
                muted,
            });
        entry.active_sessions += 1;
        entry.last_seen_ms = now_ms;
        entry.muted = muted;
        if !cleaned_name.is_empty() && role == ChatRole::Musician {
            entry.display_name = cleaned_name;
        }
    }

    /// Updates `last_seen_ms` when a WebSocket Pong or message arrives for `session_id`.
    pub fn touch_session(&mut self, session_id: &str, now_ms: u64) {
        if let Some(user_id) = self.sessions.get(session_id) {
            if let Some(participant) = self.participants.get_mut(user_id) {
                participant.last_seen_ms = now_ms;
            }
        }
    }

    /// Updates a connected musician's display name while preserving their logical `user_id`.
    pub fn update_display_name(&mut self, user_id: &str, display_name: &str) -> bool {
        let trimmed = display_name.trim();
        if trimmed.is_empty() || user_id == TELEPROMPTER_USER_ID {
            return false;
        }
        let limited: String = trimmed.chars().take(40).collect();
        if let Some(participant) = self.participants.get_mut(user_id) {
            if participant.display_name != limited {
                participant.display_name = limited;
                return true;
            }
        }
        false
    }

    /// Unregisters a disconnected WebSocket session.
    /// The logical participant is only removed once `active_sessions` reaches `0`.
    pub fn unregister_session(&mut self, session_id: &str) -> Option<String> {
        let user_id = self.sessions.remove(session_id)?;
        self.decrement_participant(&user_id);
        Some(user_id)
    }

    fn decrement_participant(&mut self, user_id: &str) {
        let remove = if let Some(entry) = self.participants.get_mut(user_id) {
            entry.active_sessions = entry.active_sessions.saturating_sub(1);
            entry.active_sessions == 0
        } else {
            false
        };
        if remove {
            self.participants.remove(user_id);
        }
    }

    /// Validates moderation, role permissions, length, and rate limits, then stores the message.
    #[allow(clippy::too_many_arguments)]
    pub fn send_message(
        &mut self,
        sender_id: &str,
        sender_name: &str,
        sender_role: ChatRole,
        recipient: ChatRecipient,
        text: &str,
        now_ms: u64,
        auto_hide_secs: Option<u32>,
    ) -> Result<ChatMessage, ChatError> {
        if !self.plugin_enabled {
            return Err(ChatError::PluginDisabled);
        }
        if !self.enabled {
            return Err(ChatError::ChatPaused);
        }
        if sender_role == ChatRole::Teleprompter {
            return Err(ChatError::ReadOnlyRole);
        }
        if sender_role == ChatRole::Musician {
            if self.muted_users.contains(sender_id) {
                return Err(ChatError::SenderMuted);
            }
            if recipient == ChatRecipient::Teleprompter {
                return Err(ChatError::RecipientForbidden);
            }
        }

        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(ChatError::EmptyMessage);
        }
        if trimmed.chars().count() > CHAT_MAX_MESSAGE_CHARS {
            return Err(ChatError::MessageTooLong {
                max: CHAT_MAX_MESSAGE_CHARS,
            });
        }

        // Regie is exempt from anti-spam rate limiting; musicians are limited per sliding window.
        if sender_role == ChatRole::Musician && self.rate_limit_max_per_window > 0 {
            let window_ms = self.rate_limit_window_secs.saturating_mul(1000);
            let bucket = self.rate_buckets.entry(sender_id.to_owned()).or_default();
            while let Some(&oldest) = bucket.front() {
                if now_ms.saturating_sub(oldest) >= window_ms {
                    bucket.pop_front();
                } else {
                    break;
                }
            }
            if bucket.len() >= usize::from(self.rate_limit_max_per_window) {
                let oldest = bucket.front().copied().unwrap_or(now_ms);
                let elapsed = now_ms.saturating_sub(oldest);
                let remaining_ms = window_ms.saturating_sub(elapsed);
                let retry_after_secs = remaining_ms.div_ceil(1000).max(1);
                return Err(ChatError::RateLimited { retry_after_secs });
            }
            bucket.push_back(now_ms);
        }

        let resolved_sender_id = if sender_role == ChatRole::Regie {
            REGIE_USER_ID.to_owned()
        } else {
            sender_id.to_owned()
        };
        let resolved_sender_name = if sender_role == ChatRole::Regie {
            if sender_name.trim().is_empty() {
                self.regie_display_name.clone()
            } else {
                sender_name.trim().to_owned()
            }
        } else if !sender_name.trim().is_empty() {
            sender_name.trim().to_owned()
        } else {
            self.participants
                .get(sender_id)
                .map(|p| p.display_name.clone())
                .unwrap_or_else(|| default_display_name_for(sender_id, sender_role))
        };

        let message = ChatMessage {
            id: Uuid::new_v4().to_string(),
            sender_id: resolved_sender_id,
            sender_name: resolved_sender_name,
            sender_role,
            recipient,
            text: trimmed.to_owned(),
            timestamp_ms: now_ms,
            auto_hide_secs: Some(auto_hide_secs.unwrap_or(CHAT_DEFAULT_AUTO_HIDE_SECS)),
        };

        self.messages.push_back(message.clone());
        while self.messages.len() > CHAT_MAX_HISTORY {
            self.messages.pop_front();
        }
        Ok(message)
    }

    /// Determines whether a given viewer is permitted to see `message`.
    pub fn can_viewer_see(
        &self,
        message: &ChatMessage,
        viewer_role: ChatRole,
        viewer_user_id: &str,
    ) -> bool {
        match viewer_role {
            ChatRole::Regie => true,
            ChatRole::Musician => {
                if message.recipient == ChatRecipient::Teleprompter {
                    return false;
                }
                match &message.recipient {
                    ChatRecipient::All => true,
                    ChatRecipient::User(target_id) => {
                        target_id == viewer_user_id || message.sender_id == viewer_user_id
                    }
                    ChatRecipient::Regie => message.sender_id == viewer_user_id,
                    ChatRecipient::Teleprompter => false,
                }
            }
            ChatRole::Teleprompter => {
                if message.sender_role != ChatRole::Regie {
                    return false;
                }
                message.recipient == ChatRecipient::Teleprompter
                    || (self.teleprompter_receives_all && message.recipient == ChatRecipient::All)
            }
        }
    }

    pub fn visible_messages_for(
        &self,
        viewer_role: ChatRole,
        viewer_user_id: &str,
    ) -> Vec<ChatMessage> {
        if !self.plugin_enabled {
            return Vec::new();
        }
        self.messages
            .iter()
            .filter(|msg| self.can_viewer_see(msg, viewer_role, viewer_user_id))
            .cloned()
            .collect()
    }

    pub fn visible_participants_for(&self, viewer_role: ChatRole) -> Vec<ParticipantPresence> {
        let mut list: Vec<ParticipantPresence> = match viewer_role {
            ChatRole::Regie => self.participants.values().cloned().collect(),
            ChatRole::Musician => self
                .participants
                .values()
                .filter(|p| p.role == ChatRole::Musician)
                .cloned()
                .collect(),
            ChatRole::Teleprompter => Vec::new(),
        };
        list.sort_by(|a, b| {
            let role_rank = |r: ChatRole| match r {
                ChatRole::Musician => 0u8,
                ChatRole::Teleprompter => 1u8,
                ChatRole::Regie => 2u8,
            };
            role_rank(a.role)
                .cmp(&role_rank(b.role))
                .then_with(|| {
                    a.display_name
                        .to_ascii_lowercase()
                        .cmp(&b.display_name.to_ascii_lowercase())
                })
                .then_with(|| a.user_id.cmp(&b.user_id))
        });
        list
    }

    pub fn snapshot_for_client(
        &self,
        viewer_role: ChatRole,
        viewer_user_id: &str,
    ) -> ChatClientSnapshot {
        let self_display_name = match viewer_role {
            ChatRole::Regie => self.regie_display_name.clone(),
            ChatRole::Teleprompter => TELEPROMPTER_DISPLAY_NAME.to_owned(),
            ChatRole::Musician => self
                .participants
                .get(viewer_user_id)
                .map(|p| p.display_name.clone())
                .unwrap_or_else(|| default_display_name_for(viewer_user_id, viewer_role)),
        };
        ChatClientSnapshot {
            plugin_enabled: self.plugin_enabled,
            chat_enabled: self.enabled,
            regie_display_name: self.regie_display_name.clone(),
            self_user_id: viewer_user_id.to_owned(),
            self_display_name,
            self_muted: self.muted_users.contains(viewer_user_id),
            participants: self.visible_participants_for(viewer_role),
            messages: self.visible_messages_for(viewer_role, viewer_user_id),
        }
    }
}

fn normalize_regie_name(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        DEFAULT_REGIE_DISPLAY_NAME.to_owned()
    } else {
        trimmed.chars().take(40).collect()
    }
}

fn default_display_name_for(user_id: &str, role: ChatRole) -> String {
    match role {
        ChatRole::Regie => DEFAULT_REGIE_DISPLAY_NAME.to_owned(),
        ChatRole::Teleprompter => TELEPROMPTER_DISPLAY_NAME.to_owned(),
        ChatRole::Musician => {
            if user_id.trim().is_empty() {
                "Musician".to_owned()
            } else {
                user_id.to_owned()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visibility_filters_isolate_direct_messages_and_teleprompter() {
        let mut chat = ChatState::new(true, "Ton-Horst");

        // Musician B sends a private message to Regie.
        let msg_b_to_regie = chat
            .send_message(
                "musician_b",
                "Anna",
                ChatRole::Musician,
                ChatRecipient::Regie,
                "Monitor lauter bitte",
                1_000,
                None,
            )
            .expect("musician B -> regie should succeed");

        // Musician B sends a DM to Musician C.
        let msg_b_to_c = chat
            .send_message(
                "musician_b",
                "Anna",
                ChatRole::Musician,
                ChatRecipient::User("musician_c".to_owned()),
                "Wir spielen Refrain 2x",
                2_000,
                None,
            )
            .expect("musician B -> C should succeed");

        // Regie sends a private message to Teleprompter.
        let msg_regie_to_prompter = chat
            .send_message(
                REGIE_USER_ID,
                "Ton-Horst",
                ChatRole::Regie,
                ChatRecipient::Teleprompter,
                "Bitte langsamer sprechen",
                3_000,
                None,
            )
            .expect("regie -> teleprompter should succeed");

        // Regie sends an All broadcast.
        let msg_all = chat
            .send_message(
                REGIE_USER_ID,
                "Ton-Horst",
                ChatRole::Regie,
                ChatRecipient::All,
                "Noch 2 Minuten",
                4_000,
                None,
            )
            .expect("regie -> all should succeed");

        // Regie sees every single message (including DMs between musicians).
        let regie_msgs = chat.visible_messages_for(ChatRole::Regie, REGIE_USER_ID);
        assert_eq!(regie_msgs.len(), 4);

        // Musician A sees ONLY the All broadcast (NOT B->Regie, NOT B->C, NOT Regie->Teleprompter).
        let a_msgs = chat.visible_messages_for(ChatRole::Musician, "musician_a");
        assert_eq!(a_msgs.len(), 1);
        assert_eq!(a_msgs[0].id, msg_all.id);

        // Musician B sees own sent messages (B->Regie, B->C) + All, NEVER Regie->Teleprompter.
        let b_msgs = chat.visible_messages_for(ChatRole::Musician, "musician_b");
        assert_eq!(b_msgs.len(), 3);
        assert!(b_msgs.iter().any(|m| m.id == msg_b_to_regie.id));
        assert!(b_msgs.iter().any(|m| m.id == msg_b_to_c.id));
        assert!(!b_msgs.iter().any(|m| m.id == msg_regie_to_prompter.id));

        // Musician C sees B->C + All, NOT B->Regie and NOT Regie->Teleprompter.
        let c_msgs = chat.visible_messages_for(ChatRole::Musician, "musician_c");
        assert_eq!(c_msgs.len(), 2);
        assert!(c_msgs.iter().any(|m| m.id == msg_b_to_c.id));
        assert!(c_msgs.iter().any(|m| m.id == msg_all.id));

        // Teleprompter sees ONLY Regie->Teleprompter (never musician chatter).
        let prompter_msgs =
            chat.visible_messages_for(ChatRole::Teleprompter, TELEPROMPTER_USER_ID);
        assert_eq!(prompter_msgs.len(), 1);
        assert_eq!(prompter_msgs[0].id, msg_regie_to_prompter.id);

        // Musicians are strictly forbidden from addressing the Teleprompter.
        let forbidden = chat.send_message(
            "musician_a",
            "Max",
            ChatRole::Musician,
            ChatRecipient::Teleprompter,
            "Hi prompter",
            5_000,
            None,
        );
        assert_eq!(forbidden, Err(ChatError::RecipientForbidden));

        // Teleprompter is strictly read-only.
        let read_only = chat.send_message(
            TELEPROMPTER_USER_ID,
            TELEPROMPTER_DISPLAY_NAME,
            ChatRole::Teleprompter,
            ChatRecipient::Regie,
            "Reply",
            6_000,
            None,
        );
        assert_eq!(read_only, Err(ChatError::ReadOnlyRole));
    }

    #[test]
    fn presence_aggregates_multiple_sessions_per_logical_user() {
        let mut chat = ChatState::new(true, "Regie");

        chat.register_session("sess-tablet", "pin_max", "Max", ChatRole::Musician, 1_000);
        chat.register_session("sess-phone", "pin_max", "Max", ChatRole::Musician, 2_000);
        chat.register_session(
            "sess-prompter",
            TELEPROMPTER_USER_ID,
            TELEPROMPTER_DISPLAY_NAME,
            ChatRole::Teleprompter,
            2_500,
        );

        // Regie sees 1 logical Max (active_sessions = 2) + 1 Teleprompter.
        let regie_list = chat.visible_participants_for(ChatRole::Regie);
        assert_eq!(regie_list.len(), 2);
        let max = regie_list
            .iter()
            .find(|p| p.user_id == "pin_max")
            .expect("Max should be present");
        assert_eq!(max.active_sessions, 2);
        assert_eq!(max.last_seen_ms, 2_000);

        // Musicians never see the Teleprompter in their participant list.
        let musician_list = chat.visible_participants_for(ChatRole::Musician);
        assert_eq!(musician_list.len(), 1);
        assert_eq!(musician_list[0].user_id, "pin_max");

        // Closing one session leaves Max online with active_sessions = 1.
        chat.unregister_session("sess-tablet");
        assert_eq!(chat.participants["pin_max"].active_sessions, 1);

        // Closing the second session takes Max offline completely.
        chat.unregister_session("sess-phone");
        assert!(!chat.participants.contains_key("pin_max"));
        assert!(chat.participants.contains_key(TELEPROMPTER_USER_ID));
    }

    #[test]
    fn rate_limit_mute_and_global_pause_are_enforced() {
        let mut chat = ChatState::new(true, "Regie");

        // Musician can send 3 messages within 10s, 4th is rate-limited.
        for i in 0..3u64 {
            assert!(
                chat.send_message(
                    "mus_1",
                    "Max",
                    ChatRole::Musician,
                    ChatRecipient::Regie,
                    &format!("Ping {i}"),
                    10_000 + i * 1_000,
                    None,
                )
                .is_ok()
            );
        }
        let limited = chat.send_message(
            "mus_1",
            "Max",
            ChatRole::Musician,
            ChatRecipient::Regie,
            "Spam 4",
            14_000,
            None,
        );
        assert!(matches!(limited, Err(ChatError::RateLimited { .. })));

        // After the 10s window elapses, musician can send again.
        assert!(
            chat.send_message(
                "mus_1",
                "Max",
                ChatRole::Musician,
                ChatRecipient::Regie,
                "After window",
                21_000,
                None,
            )
            .is_ok()
        );

        // Regie is exempt from the rate limit and can send >3 messages in a single second.
        for i in 0..6u64 {
            assert!(
                chat.send_message(
                    REGIE_USER_ID,
                    "Regie",
                    ChatRole::Regie,
                    ChatRecipient::All,
                    &format!("Cue {i}"),
                    22_000 + i * 50,
                    None,
                )
                .is_ok()
            );
        }

        // Muting a musician blocks sending while keeping read visibility intact.
        chat.set_user_muted("mus_1", true);
        assert_eq!(
            chat.send_message(
                "mus_1",
                "Max",
                ChatRole::Musician,
                ChatRecipient::Regie,
                "Muted?",
                35_000,
                None,
            ),
            Err(ChatError::SenderMuted)
        );
        assert!(!chat.visible_messages_for(ChatRole::Musician, "mus_1").is_empty());

        // Unmuting restores sending.
        chat.set_user_muted("mus_1", false);
        assert!(
            chat.send_message(
                "mus_1",
                "Max",
                ChatRole::Musician,
                ChatRecipient::Regie,
                "Back again",
                36_000,
                None,
            )
            .is_ok()
        );

        // Pausing chat globally blocks messages until re-enabled.
        chat.set_enabled(false);
        assert_eq!(
            chat.send_message(
                "mus_1",
                "Max",
                ChatRole::Musician,
                ChatRecipient::Regie,
                "While paused",
                50_000,
                None,
            ),
            Err(ChatError::ChatPaused)
        );
        chat.set_enabled(true);

        // Disabling the plugin blocks sending and hides visible history.
        chat.set_plugin_enabled(false);
        assert_eq!(
            chat.send_message(
                REGIE_USER_ID,
                "Regie",
                ChatRole::Regie,
                ChatRecipient::All,
                "Disabled",
                55_000,
                None,
            ),
            Err(ChatError::PluginDisabled)
        );
        assert!(chat.visible_messages_for(ChatRole::Regie, REGIE_USER_ID).is_empty());
    }
}
