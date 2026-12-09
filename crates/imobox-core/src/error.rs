use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("profile not found: {0}")]
    ProfileNotFound(Uuid),

    #[error("group not found: {0}")]
    GroupNotFound(Uuid),

    #[error("chain proxy contains a cycle involving profile {0}")]
    ChainCycleDetected(Uuid),

    #[error("chain proxy must have at least 2 hops, got {0}")]
    ChainTooShort(usize),

    #[error("chain proxy hop {0} is missing or deleted")]
    ChainHopMissing(Uuid),

    #[error("storage error: {0}")]
    Storage(String),
}
