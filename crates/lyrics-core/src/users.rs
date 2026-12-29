use std::fs;
use std::io;
use std::path::Path;

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use hmac::{Hmac, Mac};
use rand::RngCore;
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use thiserror::Error;
use uuid::Uuid;

use crate::chat::ChatRole;
use crate::live::DisplayRole;
use crate::model::CURRENT_SCHEMA_VERSION;

pub const MIN_PIN_LENGTH: usize = 4;
const KEYRING_SERVICE: &str = "ProjectorCraft";
const KEYRING_SIGNING_KEY_ENTRY: &str = "session-signing-key";

type HmacSha256 = Hmac<Sha256>;

fn default_users_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

fn default_users_data_type() -> String {
    "users".to_owned()
}

fn default_enabled() -> bool {
    true
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum UserRole {
    Regie,
    Projector,
    Musician,
    Teleprompter,
    Audience,
}

impl UserRole {
    pub const ALL: [Self; 5] = [
        Self::Regie,
        Self::Projector,
        Self::Musician,
        Self::Teleprompter,
        Self::Audience,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Regie => "regie",
            Self::Projector => "projector",
            Self::Musician => "musician",
            Self::Teleprompter => "teleprompter",
            Self::Audience => "audience",
        }
    }

    pub fn from_str_code(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "regie" => Some(Self::Regie),
            "projector" | "beamer" => Some(Self::Projector),
            "musician" => Some(Self::Musician),
            "teleprompter" => Some(Self::Teleprompter),
            "audience" => Some(Self::Audience),
            _ => None,
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Regie => "settings-users-role-regie",
            Self::Projector => "settings-users-role-projector",
            Self::Musician => "settings-users-role-musician",
            Self::Teleprompter => "settings-users-role-teleprompter",
            Self::Audience => "settings-users-role-audience",
        }
    }

    /// Checks whether this role is authorized to access the given browser display surface.
    pub fn can_access_display(self, display: DisplayRole) -> bool {
        match display {
            DisplayRole::Projector => matches!(self, Self::Projector | Self::Regie),
            DisplayRole::Musician => matches!(self, Self::Musician | Self::Regie),
            DisplayRole::Prompter => matches!(self, Self::Teleprompter | Self::Regie),
            DisplayRole::Audience => matches!(self, Self::Audience | Self::Regie),
            DisplayRole::Stream => matches!(self, Self::Regie),
        }
    }

    /// Maps an authenticated user role to its Team-Chat role (`Audience` and `Projector` never join Team-Chat).
    pub fn to_chat_role(self) -> Option<ChatRole> {
        match self {
            Self::Regie => Some(ChatRole::Regie),
            Self::Projector => None,
            Self::Musician => Some(ChatRole::Musician),
            Self::Teleprompter => Some(ChatRole::Teleprompter),
            Self::Audience => None,
        }
    }
}

/// Persisted user account containing ONLY an Argon2id PIN hash — never a plaintext PIN.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserAccount {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub role: UserRole,
    pub pin_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_slots: Option<usize>,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum UserError {
    #[error("Username must not be empty")]
    EmptyUsername,
    #[error("Username '{0}' already exists")]
    DuplicateUsername(String),
    #[error("PIN must be at least {min} characters long")]
    PinTooShort { min: usize },
    #[error("Failed to hash PIN: {0}")]
    HashingFailed(String),
    #[error("User not found")]
    NotFound,
}

#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum AuthError {
    #[error("Invalid username or PIN")]
    InvalidCredentials,
    #[error("This account is currently disabled")]
    AccountDisabled,
    #[error("Your role does not allow access to this display")]
    InsufficientRole,
    #[error("Maximum active session limit ({max_slots}) reached")]
    SlotLimitReached { max_slots: usize },
}

impl AuthError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidCredentials => "invalid_credentials",
            Self::AccountDisabled => "account_disabled",
            Self::InsufficientRole => "insufficient_role",
            Self::SlotLimitReached { .. } => "slot_limit_reached",
        }
    }
}

/// Hashes a PIN using Argon2id with a cryptographically random 128-bit salt.
pub fn hash_pin(pin: &str) -> Result<String, UserError> {
    let trimmed = pin.trim();
    if trimmed.chars().count() < MIN_PIN_LENGTH {
        return Err(UserError::PinTooShort {
            min: MIN_PIN_LENGTH,
        });
    }

    let mut salt_bytes = [0u8; 16];
    OsRng.fill_bytes(&mut salt_bytes);
    let salt = SaltString::encode_b64(&salt_bytes)
        .map_err(|error| UserError::HashingFailed(error.to_string()))?;

    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::default());
    let hash = argon2
        .hash_password(trimmed.as_bytes(), &salt)
        .map_err(|error| UserError::HashingFailed(error.to_string()))?;
    Ok(hash.to_string())
}

/// Verifies a plaintext PIN against an Argon2id PHC hash string.
pub fn verify_pin(pin: &str, pin_hash: &str) -> bool {
    let trimmed = pin.trim();
    if trimmed.is_empty() || pin_hash.trim().is_empty() {
        return false;
    }
    let Ok(parsed) = PasswordHash::new(pin_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(trimmed.as_bytes(), &parsed)
        .is_ok()
}

/// Local user account store saved to `users.json` (only Argon2id hashes, zero plaintext PINs).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct UserStore {
    #[serde(default = "default_users_schema_version")]
    pub schema_version: u32,
    #[serde(default = "default_users_data_type")]
    pub data_type: String,
    pub accounts: Vec<UserAccount>,
}

impl Default for UserStore {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            data_type: default_users_data_type(),
            accounts: Vec::new(),
        }
    }
}

impl UserStore {
    pub fn load_from_file(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|json| serde_json::from_str::<Self>(&json).ok())
            .filter(|store| {
                store.schema_version == CURRENT_SCHEMA_VERSION && store.data_type == "users"
            })
            .unwrap_or_default()
    }

    pub fn save_to_file(&self, path: &Path) -> Result<(), io::Error> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|error| io::Error::other(error.to_string()))?;
        fs::write(path, json)
    }

    pub fn add_user(
        &mut self,
        username: &str,
        display_name: &str,
        pin: &str,
        role: UserRole,
        max_slots: Option<usize>,
    ) -> Result<&UserAccount, UserError> {
        let clean_username = username.trim();
        if clean_username.is_empty() {
            return Err(UserError::EmptyUsername);
        }
        if self
            .accounts
            .iter()
            .any(|account| account.username.eq_ignore_ascii_case(clean_username))
        {
            return Err(UserError::DuplicateUsername(clean_username.to_owned()));
        }

        let pin_hash = hash_pin(pin)?;
        let clean_display = display_name.trim();
        let resolved_display = if clean_display.is_empty() {
            clean_username.to_owned()
        } else {
            clean_display.to_owned()
        };

        let account = UserAccount {
            id: Uuid::new_v4().to_string(),
            username: clean_username.to_owned(),
            display_name: resolved_display,
            role,
            pin_hash,
            max_slots: max_slots.filter(|&slots| slots > 0),
            enabled: true,
        };
        self.accounts.push(account);
        Ok(self
            .accounts
            .last()
            .expect("account was just pushed to Vec"))
    }

    pub fn update_pin(&mut self, user_id: &str, new_pin: &str) -> Result<(), UserError> {
        let new_hash = hash_pin(new_pin)?;
        let Some(account) = self.accounts.iter_mut().find(|acc| acc.id == user_id) else {
            return Err(UserError::NotFound);
        };
        account.pin_hash = new_hash;
        Ok(())
    }

    pub fn set_enabled(&mut self, user_id: &str, enabled: bool) -> bool {
        let Some(account) = self.accounts.iter_mut().find(|acc| acc.id == user_id) else {
            return false;
        };
        account.enabled = enabled;
        true
    }

    pub fn set_role(&mut self, user_id: &str, role: UserRole) -> bool {
        let Some(account) = self.accounts.iter_mut().find(|acc| acc.id == user_id) else {
            return false;
        };
        account.role = role;
        true
    }

    pub fn set_max_slots(&mut self, user_id: &str, max_slots: Option<usize>) -> bool {
        let Some(account) = self.accounts.iter_mut().find(|acc| acc.id == user_id) else {
            return false;
        };
        account.max_slots = max_slots.filter(|&slots| slots > 0);
        true
    }

    pub fn remove_user(&mut self, user_id: &str) -> bool {
        let before = self.accounts.len();
        self.accounts.retain(|acc| acc.id != user_id);
        self.accounts.len() != before
    }

    pub fn find_by_id(&self, user_id: &str) -> Option<&UserAccount> {
        self.accounts.iter().find(|acc| acc.id == user_id)
    }

    pub fn find_by_username(&self, username: &str) -> Option<&UserAccount> {
        let trimmed = username.trim();
        self.accounts
            .iter()
            .find(|acc| acc.username.eq_ignore_ascii_case(trimmed))
    }

    /// Authenticates `username` + `pin` and verifies that the account is enabled and
    /// permitted to access `required_display`.
    pub fn authenticate(
        &self,
        username: &str,
        pin: &str,
        required_display: DisplayRole,
    ) -> Result<&UserAccount, AuthError> {
        let Some(account) = self.find_by_username(username) else {
            return Err(AuthError::InvalidCredentials);
        };
        if !verify_pin(pin, &account.pin_hash) {
            return Err(AuthError::InvalidCredentials);
        }
        if !account.enabled {
            return Err(AuthError::AccountDisabled);
        }
        if !account.role.can_access_display(required_display) {
            return Err(AuthError::InsufficientRole);
        }
        Ok(account)
    }

    /// Enforces per-account `max_slots` as well as optional global `audience_max_slots`.
    pub fn check_slot_limit(
        &self,
        user_id: &str,
        account_active_sessions: usize,
        global_audience_max_slots: Option<usize>,
        total_audience_sessions: usize,
    ) -> Result<(), AuthError> {
        if let Some(account) = self.find_by_id(user_id) {
            if let Some(limit) = account.max_slots.filter(|&n| n > 0) {
                if account_active_sessions >= limit {
                    return Err(AuthError::SlotLimitReached { max_slots: limit });
                }
            }
            if account.role == UserRole::Audience {
                if let Some(limit) = global_audience_max_slots.filter(|&n| n > 0) {
                    if total_audience_sessions >= limit {
                        return Err(AuthError::SlotLimitReached { max_slots: limit });
                    }
                }
            }
        }
        Ok(())
    }
}

/// Reports whether the OS Keyring (Windows Credential Manager, macOS Keychain,
/// Linux Secret Service) is active or whether the app cleanly fell back to an in-memory key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyringStatus {
    Available,
    FallbackInMemory(String),
}

/// HMAC-SHA256 signing key for technical session cookies, backed by the OS keyring when available.
#[derive(Clone, Debug)]
pub struct MasterSigningKey {
    bytes: [u8; 32],
    status: KeyringStatus,
}

impl MasterSigningKey {
    /// Loads the persisted signing key from the OS keyring or creates & stores a new one.
    /// Never panics or crashes if no keyring daemon is available (e.g., headless Linux).
    pub fn load_or_create() -> Self {
        match load_or_create_keyring_bytes() {
            Ok(bytes) => Self {
                bytes,
                status: KeyringStatus::Available,
            },
            Err(reason) => Self {
                bytes: random_key_bytes(),
                status: KeyringStatus::FallbackInMemory(reason),
            },
        }
    }

    /// Creates an ephemeral in-memory signing key (useful for unit tests).
    pub fn ephemeral() -> Self {
        Self {
            bytes: random_key_bytes(),
            status: KeyringStatus::FallbackInMemory("ephemeral test key".to_owned()),
        }
    }

    pub fn status(&self) -> &KeyringStatus {
        &self.status
    }

    /// Produces a signed opaque session cookie token: `<session_id>.<user_id>.<role>.<hmac_hex>`.
    pub fn sign_session_token(&self, session_id: &str, user_id: &str, role: UserRole) -> String {
        let payload = format!("{session_id}.{user_id}.{}", role.as_str());
        let tag = self.compute_mac(payload.as_bytes());
        format!("{payload}.{}", encode_hex(&tag))
    }

    /// Verifies a signed session cookie token and extracts `(session_id, user_id, role)`.
    pub fn verify_session_token(&self, token: &str) -> Option<(String, String, UserRole)> {
        let (payload, sig_hex) = token.trim().rsplit_once('.')?;
        let sig_bytes = decode_hex(sig_hex)?;
        let mut mac = HmacSha256::new_from_slice(&self.bytes).ok()?;
        mac.update(payload.as_bytes());
        mac.verify_slice(&sig_bytes).ok()?;

        let mut parts = payload.split('.');
        let session_id = parts.next()?.trim();
        let user_id = parts.next()?.trim();
        let role_str = parts.next()?.trim();
        if parts.next().is_some() || session_id.is_empty() || user_id.is_empty() {
            return None;
        }
        let role = UserRole::from_str_code(role_str)?;
        Some((session_id.to_owned(), user_id.to_owned(), role))
    }

    fn compute_mac(&self, data: &[u8]) -> [u8; 32] {
        let mut mac =
            HmacSha256::new_from_slice(&self.bytes).expect("HMAC-SHA256 accepts 32-byte key");
        mac.update(data);
        let result = mac.finalize().into_bytes();
        let mut out = [0u8; 32];
        out.copy_from_slice(&result);
        out
    }
}

fn load_or_create_keyring_bytes() -> Result<[u8; 32], String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_SIGNING_KEY_ENTRY)
        .map_err(|error| error.to_string())?;

    match entry.get_password() {
        Ok(hex) => {
            if let Some(bytes) = decode_hex_32(&hex) {
                return Ok(bytes);
            }
            // Corrupt/unexpected entry — rotate cleanly.
            let fresh = random_key_bytes();
            entry
                .set_password(&encode_hex(&fresh))
                .map_err(|error| error.to_string())?;
            Ok(fresh)
        }
        Err(keyring::Error::NoEntry) => {
            let fresh = random_key_bytes();
            entry
                .set_password(&encode_hex(&fresh))
                .map_err(|error| error.to_string())?;
            Ok(fresh)
        }
        Err(error) => Err(error.to_string()),
    }
}

fn random_key_bytes() -> [u8; 32] {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    bytes
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn decode_hex(input: &str) -> Option<Vec<u8>> {
    let bytes = input.as_bytes();
    if bytes.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

fn decode_hex_32(input: &str) -> Option<[u8; 32]> {
    let vec = decode_hex(input.trim())?;
    vec.try_into().ok()
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argon2id_pin_hashing_verifies_and_never_serializes_plaintext() {
        let mut store = UserStore::default();
        let secret_pin = "849201";
        let account = store
            .add_user("max", "Max Gitarre", secret_pin, UserRole::Musician, None)
            .expect("adding valid user should succeed")
            .clone();

        assert!(account.pin_hash.starts_with("$argon2id$"));
        assert!(verify_pin(secret_pin, &account.pin_hash));
        assert!(!verify_pin("000000", &account.pin_hash));

        // Serialized JSON must never contain the plaintext PIN.
        let json = serde_json::to_string_pretty(&store).expect("user store should serialize");
        assert!(!json.contains(secret_pin));
        assert!(json.contains("$argon2id$"));

        let decoded: UserStore = serde_json::from_str(&json).expect("user store should deserialize");
        assert_eq!(decoded.accounts.len(), 1);
        assert!(verify_pin(secret_pin, &decoded.accounts[0].pin_hash));

        // Short PINs and duplicate usernames (case-insensitive) are rejected.
        assert_eq!(
            store.add_user("MAX", "Duplicate", "1234", UserRole::Musician, None),
            Err(UserError::DuplicateUsername("MAX".to_owned()))
        );
        assert_eq!(
            store.add_user("anna", "Anna", "12", UserRole::Musician, None),
            Err(UserError::PinTooShort {
                min: MIN_PIN_LENGTH
            })
        );
    }

    #[test]
    fn role_permissions_enforce_display_access() {
        let mut store = UserStore::default();
        store
            .add_user("regie", "Regie", "9999", UserRole::Regie, None)
            .unwrap();
        store
            .add_user("max", "Max", "1234", UserRole::Musician, None)
            .unwrap();
        store
            .add_user("prompter", "Stage Prompter", "2345", UserRole::Teleprompter, None)
            .unwrap();
        store
            .add_user("guest", "Audience Guest", "3456", UserRole::Audience, Some(50))
            .unwrap();

        // Musician can access /musician, NOT /prompter or /audience.
        assert!(store.authenticate("max", "1234", DisplayRole::Musician).is_ok());
        assert_eq!(
            store.authenticate("max", "1234", DisplayRole::Prompter),
            Err(AuthError::InsufficientRole)
        );
        assert_eq!(
            store.authenticate("max", "1234", DisplayRole::Audience),
            Err(AuthError::InsufficientRole)
        );

        // Audience can access /audience, NOT /musician or /prompter.
        assert!(store.authenticate("guest", "3456", DisplayRole::Audience).is_ok());
        assert_eq!(
            store.authenticate("guest", "3456", DisplayRole::Musician),
            Err(AuthError::InsufficientRole)
        );
        assert_eq!(
            store.authenticate("guest", "3456", DisplayRole::Prompter),
            Err(AuthError::InsufficientRole)
        );

        // Teleprompter can access /prompter, NOT /musician.
        assert!(store.authenticate("prompter", "2345", DisplayRole::Prompter).is_ok());
        assert_eq!(
            store.authenticate("prompter", "2345", DisplayRole::Musician),
            Err(AuthError::InsufficientRole)
        );

        // Regie can access all protected displays.
        assert!(store.authenticate("regie", "9999", DisplayRole::Musician).is_ok());
        assert!(store.authenticate("regie", "9999", DisplayRole::Prompter).is_ok());
        assert!(store.authenticate("regie", "9999", DisplayRole::Audience).is_ok());

        // Disabled account is rejected even with valid PIN.
        let max_id = store.find_by_username("max").unwrap().id.clone();
        assert!(store.set_enabled(&max_id, false));
        assert_eq!(
            store.authenticate("max", "1234", DisplayRole::Musician),
            Err(AuthError::AccountDisabled)
        );
    }

    #[test]
    fn max_slots_enforces_account_and_global_audience_limits() {
        let mut store = UserStore::default();
        let guest_id = store
            .add_user("guest", "Guest", "4321", UserRole::Audience, Some(2))
            .unwrap()
            .id
            .clone();
        let max_id = store
            .add_user("max", "Max", "1234", UserRole::Musician, Some(3))
            .unwrap()
            .id
            .clone();

        // Account limit = 2: sessions 0 and 1 allowed, 2nd rejected.
        assert!(store.check_slot_limit(&guest_id, 0, None, 0).is_ok());
        assert!(store.check_slot_limit(&guest_id, 1, None, 1).is_ok());
        assert_eq!(
            store.check_slot_limit(&guest_id, 2, None, 2),
            Err(AuthError::SlotLimitReached { max_slots: 2 })
        );

        // Global audience limit = 5 blocks additional audience sessions even if account slots remain.
        let unlimited_guest_id = store
            .add_user("guest2", "Guest 2", "5678", UserRole::Audience, None)
            .unwrap()
            .id
            .clone();
        assert_eq!(
            store.check_slot_limit(&unlimited_guest_id, 0, Some(5), 5),
            Err(AuthError::SlotLimitReached { max_slots: 5 })
        );

        // Global audience limit does NOT restrict musicians.
        assert!(store.check_slot_limit(&max_id, 2, Some(5), 10).is_ok());
        assert_eq!(
            store.check_slot_limit(&max_id, 3, Some(5), 10),
            Err(AuthError::SlotLimitReached { max_slots: 3 })
        );
    }

    #[test]
    fn signed_session_token_roundtrips_and_rejects_tampering() {
        let key = MasterSigningKey::ephemeral();
        let token = key.sign_session_token("sess-1", "user-42", UserRole::Musician);
        assert_eq!(
            key.verify_session_token(&token),
            Some((
                "sess-1".to_owned(),
                "user-42".to_owned(),
                UserRole::Musician
            ))
        );

        // Tampered role or signature must be rejected.
        let tampered = token.replace("musician", "regie");
        assert!(key.verify_session_token(&tampered).is_none());
        assert!(key.verify_session_token("invalid.token").is_none());
    }

    #[test]
    fn projector_role_is_isolated_to_projector_display() {
        assert!(UserRole::Projector.can_access_display(DisplayRole::Projector));
        assert!(UserRole::Regie.can_access_display(DisplayRole::Projector));
        assert!(!UserRole::Musician.can_access_display(DisplayRole::Projector));
        assert!(!UserRole::Teleprompter.can_access_display(DisplayRole::Projector));
        assert!(!UserRole::Audience.can_access_display(DisplayRole::Projector));

        assert!(!UserRole::Projector.can_access_display(DisplayRole::Musician));
        assert!(!UserRole::Projector.can_access_display(DisplayRole::Prompter));
        assert!(!UserRole::Projector.can_access_display(DisplayRole::Audience));
        assert_eq!(UserRole::Projector.to_chat_role(), None);
        assert_eq!(UserRole::from_str_code("projector"), Some(UserRole::Projector));
        assert_eq!(UserRole::from_str_code("beamer"), Some(UserRole::Projector));
    }
}
