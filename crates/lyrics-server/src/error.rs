use thiserror::Error;

#[derive(Debug, Error)]
pub enum ServerError {
    #[error("bind host must not be empty")]
    EmptyBindHost,
    #[error("port must be between 1 and 65535")]
    InvalidPort,
    #[error("invalid host '{0}'")]
    InvalidHost(String),
    #[error("address {addr} is already in use")]
    AddressInUse { addr: String },
    #[error("permission denied when binding {addr}")]
    PermissionDenied { addr: String },
    #[error("could not resolve host '{host}': {detail}")]
    ResolveFailed { host: String, detail: String },
    #[error("could not bind {addr}: {detail}")]
    BindFailed { addr: String, detail: String },
    #[error("could not initialize server runtime: {0}")]
    RuntimeInit(String),
}
