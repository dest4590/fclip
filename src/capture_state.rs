//! Independent lifecycle states for the unified capture engine and clip request pipeline.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CaptureLifecycle {
    #[default]
    Idle,
    Starting,
    Running,
    Stopping,
    Failed,
}

impl CaptureLifecycle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Starting => "Starting",
            Self::Running => "Running",
            Self::Stopping => "Stopping",
            Self::Failed => "Failed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ReplayLifecycle {
    #[default]
    Disabled,
    WarmingUp,
    Ready,
    Failed,
}

impl ReplayLifecycle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "Disabled",
            Self::WarmingUp => "WarmingUp",
            Self::Ready => "Ready",
            Self::Failed => "Failed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SessionLifecycle {
    #[default]
    None,
    Starting,
    Recording,
    Finalizing,
    Completed,
    Failed,
}

impl SessionLifecycle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Starting => "Starting",
            Self::Recording => "Recording",
            Self::Finalizing => "Finalizing",
            Self::Completed => "Completed",
            Self::Failed => "Failed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipRequestStatus {
    Queued,
    Saving,
    Processing,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipRequest {
    pub id: u64,
    pub session_id: Option<String>,
    pub game: Option<String>,
    pub requested_duration: u32,
    pub requested_at: SystemTime,
    pub label: Option<String>,
    pub status: ClipRequestStatus,
    pub output_file: Option<PathBuf>,
    pub error: Option<String>,
}

impl ClipRequest {
    pub fn new(
        id: u64,
        session_id: Option<String>,
        game: Option<String>,
        requested_duration: u32,
        label: Option<String>,
    ) -> Self {
        Self {
            id,
            session_id,
            game,
            requested_duration,
            requested_at: SystemTime::now(),
            label,
            status: ClipRequestStatus::Queued,
            output_file: None,
            error: None,
        }
    }
}
