//! AI assistant (AI rounds 1–3): OpenAI-compatible chat client, typed
//! command schema and atomic application to the editable model.
//!
//! Round 2 adds: analysis-configuration commands (`set_analysis`,
//! load-combination CRUD, `run_analysis` kinds), a structured result
//! digest for interpretation (`query_results` kind `digest`, NG list
//! with locations), multi-step plans (the model proposes steps, the
//! user approves the plan, then each step is preview-confirmed /
//! auto-run exactly like a round-1 batch), and SSE streaming output
//! with a non-streaming fallback.  Round 3 adds: a multi-step
//! feedback loop (after each plan step the step result digest goes
//! back to the model, which may revise the remaining steps; a
//! revision is re-validated strictly and re-approved by the user
//! before anything continues), construction-stage / group creation,
//! mesh configuration + generation, design-check configuration /
//! run / query, viewport-screenshot input for multimodal models
//! (PNG `image_url`, previewed before sending, size-capped), and a
//! parametric template library (frame / continuous-beam bridge /
//! truss / bent) exposed as AI commands and a GUI picker.
//! Round-1 safety rules are unchanged: key local-only,
//! preview-confirm model changes, queries auto-run, context (and
//! screenshot) previewable before sending, data only to the
//! user-configured endpoint.
//!
//! Design decisions (yan-approved plan, 2026-12-18):
//!
//! * **OpenAI-compatible API only** — `POST {base_url}/chat/completions`
//!   with presets for OpenAI / DeepSeek / 通义千问 (DashScope compatible
//!   mode) / Kimi (Moonshot) / Ollama; every field stays editable, so any
//!   other compatible endpoint works too.
//! * **Preview-confirm before model changes, queries auto-run.**  A batch
//!   containing a mutating command is dry-run on a clone and shown as
//!   human-readable lines; nothing touches the real model until the user
//!   confirms, and then the whole batch applies atomically as **one**
//!   undo step.  A batch with only queries / `run_analysis` runs at once.
//! * **Model summary context is sent by default**, is viewable verbatim
//!   before sending, and can be switched off.  Data goes only to the
//!   user-configured endpoint; there is no other network traffic.
//! * **The API key lives only in the local app settings**
//!   ([`AiPrefs::api_key`], an additive `AppSettings` field).  It is never
//!   written into a project file, a log, a report or a prompt, and the UI
//!   masks it.  Limitation, stated in the UI and the manual: the settings
//!   file stores it as **plaintext** on this machine (no OS keychain in
//!   round 1).
//!
//! Units at the AI boundary: coordinates / thickness in **metres**,
//! forces in **kN**, moments in **kN·m**, distributed loads in **kN/m**,
//! Z up.  The model itself stores SI base units (m, N, Pa — see
//! `structural_model::units`), so loads are scaled by 1000 on the way in
//! and results are scaled back on the way out.
//!
//! Honest partials (round 3): streaming and tool-calling stay
//! best-effort (SSE / `tool_calls` when the provider honours them,
//! otherwise the whole reply / JSON-block format); the feedback loop
//! re-asks the model after each step, but the step digest is taken
//! when the step finishes — an analysis job the step started may
//! still be running, so its results can be absent from that digest
//! (partial); screenshot input needs a multimodal model (a text-only
//! model rejects the image and the panel says so; the screenshot is
//! the whole composited window, panels included, not a cropped
//! viewport render — partial); mesh configuration (`set_mesh`) is
//! stored with the project views like the GUI dialog does, so it is
//! preview-confirmed but not part of the undo stack (partial);
//! template generation reuses the wizard generators (frame / truss)
//! and bounded in-module generators (continuous-beam bridge / bent)
//! with default sections/materials unless ids are given; cancelling
//! a non-streaming request stops the UI from waiting but cannot
//! abort it at the provider (a streaming request is aborted by
//! dropping the response body; the configured timeout bounds both).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use structural_analysis::FrameAnalysisResult3D;
use structural_model::dynamics::{BucklingControl, BucklingTerm};
use structural_model::edit_model::{
    ComboTerm, CopyOptions, EditModel, EditSelection, LoadCaseId, MemberId, MemberPointLoad3D,
    MemberUniformLoad3D, NodalLoadSpec, NodeId, SupportSpec, TransformMode, TransformSpec,
};
use structural_model::properties::{MaterialId, SectionId};

use crate::i18n::tr;
use crate::trf;

/// Maximum commands accepted in one batch.
pub const MAX_COMMANDS: usize = 200;
/// Hard cap on multi-step plan length (the GUI-editable
/// [`AiPrefs::max_plan_steps`] can only lower it).
pub const MAX_PLAN_STEPS: usize = 20;
/// Maximum ids accepted in one id list.
pub const MAX_IDS: usize = 500;
/// Coordinate bound (m) — generous, only catches nonsense / unit slips.
const MAX_COORD: f64 = 1.0e6;
/// Load bound at the AI boundary (kN, kN·m or kN/m).
const MAX_LOAD: f64 = 1.0e7;

// ── Settings ───────────────────────────────────────────────────────────

/// One provider preset: fills `base_url` / `model` (both stay editable).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AiPreset {
    pub id: &'static str,
    /// Display name (proper noun; shown as-is in both languages).
    pub name: &'static str,
    pub base_url: &'static str,
    pub model: &'static str,
    /// Whether this preset normally needs an API key (Ollama does not).
    pub needs_key: bool,
}

/// Built-in presets.  Base URLs are the providers' documented
/// OpenAI-compatible endpoints; model names are editable defaults (the
/// user picks whatever their account / local install actually serves).
pub const AI_PRESETS: &[AiPreset] = &[
    AiPreset {
        id: "openai",
        name: "OpenAI",
        base_url: "https://api.openai.com/v1",
        model: "gpt-4o-mini",
        needs_key: true,
    },
    AiPreset {
        id: "deepseek",
        name: "DeepSeek",
        base_url: "https://api.deepseek.com/v1",
        model: "deepseek-chat",
        needs_key: true,
    },
    AiPreset {
        id: "qwen",
        name: "通义千问 (DashScope)",
        base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1",
        model: "qwen-plus",
        needs_key: true,
    },
    AiPreset {
        id: "kimi",
        name: "Kimi (Moonshot)",
        base_url: "https://api.moonshot.cn/v1",
        model: "moonshot-v1-8k",
        needs_key: true,
    },
    AiPreset {
        id: "ollama",
        name: "Ollama (local)",
        base_url: "http://localhost:11434/v1",
        model: "llama3.1",
        needs_key: false,
    },
    AiPreset {
        id: "custom",
        name: "Custom",
        base_url: "",
        model: "",
        needs_key: true,
    },
];

pub fn preset_by_id(id: &str) -> Option<&'static AiPreset> {
    AI_PRESETS.iter().find(|p| p.id == id)
}

/// Persisted AI preferences (additive `AppSettings` field; absent in
/// older settings files → defaults; written only when non-default).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct AiPrefs {
    /// Preset id (`openai` / `deepseek` / `qwen` / `kimi` / `ollama` /
    /// `custom`); informational once the fields below are edited.
    #[serde(default = "default_preset")]
    pub preset: String,
    /// OpenAI-compatible base URL, e.g. `https://api.openai.com/v1`.
    #[serde(default = "default_base_url")]
    pub base_url: String,
    /// API key.  Local settings file only — never in a project, log,
    /// report or prompt.  Plaintext at rest (round-1 limitation).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub api_key: String,
    /// Model name as the provider knows it.
    #[serde(default = "default_model")]
    pub model: String,
    /// Sampling temperature (0–2; low = steadier command JSON).
    #[serde(default = "default_temperature")]
    pub temperature: f64,
    /// Whole-request timeout in seconds (5–600).
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
    /// Stream the reply token-by-token (SSE) when the provider
    /// supports it; falls back to a whole-reply request (round 2).
    #[serde(default = "default_streaming")]
    pub streaming: bool,
    /// Maximum multi-step plan length the user will be asked to
    /// approve (1–20; round 2).  Longer plans are rejected whole.
    #[serde(default = "default_max_plan_steps")]
    pub max_plan_steps: u32,
    /// Maximum plan-feedback rounds (round 3): after each plan step
    /// the step digest is sent back to the model, which may revise
    /// the remaining steps.  0 disables the feedback loop (round-2
    /// behaviour); 1–10 caps how many revisions may be requested.
    #[serde(default = "default_max_feedback_rounds")]
    pub max_feedback_rounds: u32,
    /// Screenshot attachment size cap in KiB (round 3; the PNG is
    /// downscaled until it fits or the minimum size is reached).
    #[serde(default = "default_screenshot_max_kb")]
    pub screenshot_max_kb: u32,
    /// Screenshot attachment longest-side cap in pixels (round 3).
    #[serde(default = "default_screenshot_max_dim")]
    pub screenshot_max_dim: u32,
    /// Parametric-template picker parameters (round 3; GUI-editable
    /// with reset, persisted here, validated like the AI command).
    #[serde(default)]
    pub templates: TemplatePrefs,
}

/// Template-picker parameters (round 3).  Lengths in metres; the
/// same ranges as the `create_template` AI command apply and are
/// checked before preview, so a bad value never reaches the model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TemplatePrefs {
    pub frame_x_bays_m: Vec<f64>,
    pub frame_storeys_m: Vec<f64>,
    pub frame_y_bays_m: Vec<f64>,
    pub bridge_spans_m: Vec<f64>,
    pub bridge_pier_height_m: f64,
    pub bridge_divisions: u32,
    pub truss_span_m: f64,
    pub truss_height_m: f64,
    pub truss_panels: u32,
    pub truss_kind: String,
    pub bent_span_m: f64,
    pub bent_height_m: f64,
    pub bent_spacing_m: f64,
    pub bent_frames: u32,
}

impl Default for TemplatePrefs {
    fn default() -> Self {
        Self {
            frame_x_bays_m: vec![6.0, 6.0, 6.0],
            frame_storeys_m: vec![4.5, 3.6, 3.6],
            frame_y_bays_m: Vec::new(),
            bridge_spans_m: vec![30.0, 45.0, 30.0],
            bridge_pier_height_m: 8.0,
            bridge_divisions: 10,
            truss_span_m: 24.0,
            truss_height_m: 3.0,
            truss_panels: 8,
            truss_kind: "pratt".into(),
            bent_span_m: 18.0,
            bent_height_m: 9.0,
            bent_spacing_m: 6.0,
            bent_frames: 5,
        }
    }
}

impl TemplatePrefs {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    /// Clamp nonsense from a hand-edited settings file.
    pub fn sanitized(mut self) -> Self {
        let d = Self::default();
        let clean = |v: &mut Vec<f64>, fallback: &[f64], allow_empty: bool| {
            v.retain(|x| x.is_finite() && *x > 0.0 && *x <= 1000.0);
            v.truncate(50);
            if v.is_empty() && !allow_empty {
                *v = fallback.to_vec();
            }
        };
        clean(&mut self.frame_x_bays_m, &d.frame_x_bays_m, false);
        clean(&mut self.frame_storeys_m, &d.frame_storeys_m, false);
        clean(&mut self.frame_y_bays_m, &[], true);
        clean(&mut self.bridge_spans_m, &d.bridge_spans_m, false);
        if !(self.bridge_pier_height_m.is_finite()
            && (0.0..=500.0).contains(&self.bridge_pier_height_m))
        {
            self.bridge_pier_height_m = d.bridge_pier_height_m;
        }
        self.bridge_divisions = self.bridge_divisions.clamp(1, 100);
        for (v, dv) in [
            (&mut self.truss_span_m, d.truss_span_m),
            (&mut self.truss_height_m, d.truss_height_m),
            (&mut self.bent_span_m, d.bent_span_m),
            (&mut self.bent_height_m, d.bent_height_m),
            (&mut self.bent_spacing_m, d.bent_spacing_m),
        ] {
            if !(v.is_finite() && *v > 0.0 && *v <= 1000.0) {
                *v = dv;
            }
        }
        self.truss_panels = self.truss_panels.clamp(2, 200);
        if !matches!(self.truss_kind.as_str(), "pratt" | "howe" | "warren" | "k") {
            self.truss_kind = d.truss_kind;
        }
        self.bent_frames = self.bent_frames.clamp(1, 100);
        self
    }
}

fn default_preset() -> String {
    "openai".into()
}
fn default_base_url() -> String {
    "https://api.openai.com/v1".into()
}
fn default_model() -> String {
    "gpt-4o-mini".into()
}
fn default_temperature() -> f64 {
    0.2
}
fn default_timeout_secs() -> u64 {
    120
}
fn default_streaming() -> bool {
    true
}
fn default_max_plan_steps() -> u32 {
    8
}
fn default_max_feedback_rounds() -> u32 {
    3
}
fn default_screenshot_max_kb() -> u32 {
    1024
}
fn default_screenshot_max_dim() -> u32 {
    1600
}

/// Manual `Debug`: the key must never reach a log line.
impl std::fmt::Debug for AiPrefs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AiPrefs")
            .field("preset", &self.preset)
            .field("base_url", &self.base_url)
            .field(
                "api_key",
                &if self.api_key.is_empty() {
                    "<empty>"
                } else {
                    "<set, hidden>"
                },
            )
            .field("model", &self.model)
            .field("temperature", &self.temperature)
            .field("timeout_secs", &self.timeout_secs)
            .field("streaming", &self.streaming)
            .field("max_plan_steps", &self.max_plan_steps)
            .field("max_feedback_rounds", &self.max_feedback_rounds)
            .field("screenshot_max_kb", &self.screenshot_max_kb)
            .field("screenshot_max_dim", &self.screenshot_max_dim)
            .field("templates", &self.templates)
            .finish()
    }
}

impl Default for AiPrefs {
    fn default() -> Self {
        Self {
            preset: default_preset(),
            base_url: default_base_url(),
            api_key: String::new(),
            model: default_model(),
            temperature: default_temperature(),
            timeout_secs: default_timeout_secs(),
            streaming: default_streaming(),
            max_plan_steps: default_max_plan_steps(),
            max_feedback_rounds: default_max_feedback_rounds(),
            screenshot_max_kb: default_screenshot_max_kb(),
            screenshot_max_dim: default_screenshot_max_dim(),
            templates: TemplatePrefs::default(),
        }
    }
}

impl AiPrefs {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Clamp out-of-range values from a hand-edited settings file.
    pub fn sanitized(mut self) -> Self {
        if !self.temperature.is_finite() {
            self.temperature = default_temperature();
        }
        self.temperature = self.temperature.clamp(0.0, 2.0);
        self.timeout_secs = self.timeout_secs.clamp(5, 600);
        self.max_plan_steps = self.max_plan_steps.clamp(1, MAX_PLAN_STEPS as u32);
        self.max_feedback_rounds = self.max_feedback_rounds.min(10);
        self.screenshot_max_kb = self.screenshot_max_kb.clamp(64, 8192);
        self.screenshot_max_dim = self.screenshot_max_dim.clamp(320, 4096);
        self.templates = self.templates.sanitized();
        self.base_url = self.base_url.trim().to_string();
        self.model = self.model.trim().to_string();
        self
    }

    /// Apply a preset's endpoint + model (the key is left alone).
    pub fn apply_preset(&mut self, preset: &AiPreset) {
        self.preset = preset.id.to_string();
        if preset.id != "custom" {
            self.base_url = preset.base_url.to_string();
            self.model = preset.model.to_string();
        }
    }

    /// Base URL without trailing slashes (`{base}/chat/completions`).
    pub fn normalized_base(&self) -> &str {
        self.base_url.trim().trim_end_matches('/')
    }

    /// Whether a key is expected: the Ollama preset and any localhost
    /// endpoint work without one.
    pub fn needs_key(&self) -> bool {
        if self.preset == "ollama" {
            return false;
        }
        let base = self.normalized_base();
        !(base.contains("://localhost") || base.contains("://127.0.0.1"))
    }

    /// Validate before any network traffic.  The error text is
    /// user-facing (current UI language) and never contains the key.
    pub fn validate(&self) -> Result<(), AiError> {
        let base = self.normalized_base();
        if !(base.starts_with("https://") || base.starts_with("http://")) || base.len() < 10 {
            return Err(AiError::InvalidConfig(
                tr("Base URL must start with https:// (or http:// for a local endpoint).")
                    .to_string(),
            ));
        }
        if self.model.trim().is_empty() {
            return Err(AiError::InvalidConfig(
                tr("Model name is empty.").to_string(),
            ));
        }
        if self.needs_key() && self.api_key.trim().is_empty() {
            return Err(AiError::InvalidConfig(
                tr("API key is empty. Enter a key, or pick the Ollama (local) preset.").to_string(),
            ));
        }
        Ok(())
    }
}

// ── Errors ─────────────────────────────────────────────────────────────

/// Everything that can go wrong talking to the provider, mapped to a
/// user-facing message in the current UI language.
#[derive(Debug, Clone, PartialEq)]
pub enum AiError {
    /// Bad local configuration (no request was sent).
    InvalidConfig(String),
    /// HTTP 401 — key missing / wrong.
    Unauthorized,
    /// HTTP 403 — key valid but not allowed (model / quota / region).
    Forbidden,
    /// HTTP 429 — rate limited.
    RateLimited,
    /// HTTP 5xx — provider-side failure.
    Server(u16),
    /// Any other HTTP status, with a short provider message if given.
    Http(u16, String),
    /// The configured timeout elapsed.
    Timeout,
    /// DNS / TCP / TLS / protocol failure.
    Network(String),
    /// The reply was not the expected JSON shape.
    Parse(String),
    /// The user cancelled (the request itself may still complete).
    Cancelled,
    /// The provider rejected the attached image (round 3): the model
    /// is probably text-only.  Carries the provider detail.
    ImageRejected(String),
}

impl AiError {
    pub fn message(&self) -> String {
        match self {
            AiError::InvalidConfig(s) => s.clone(),
            AiError::Unauthorized => {
                tr("Authentication failed (HTTP 401): check the API key.").to_string()
            }
            AiError::Forbidden => tr(
                "Access forbidden (HTTP 403): the key may not use this model, or the account has no quota.",
            )
            .to_string(),
            AiError::RateLimited => {
                tr("Rate limited (HTTP 429): wait a moment and try again.").to_string()
            }
            AiError::Server(code) => trf!(
                "Provider server error (HTTP {code}). Try again later.",
                "服务商服务器错误（HTTP {code}），请稍后重试。"
            ),
            AiError::Http(code, detail) => {
                if detail.is_empty() {
                    trf!("Request failed (HTTP {code}).", "请求失败（HTTP {code}）。")
                } else {
                    trf!(
                        "Request failed (HTTP {code}): {detail}",
                        "请求失败（HTTP {code}）：{detail}"
                    )
                }
            }
            AiError::Timeout => tr(
                "Request timed out. Increase the timeout in AI settings, or check the network.",
            )
            .to_string(),
            AiError::Network(detail) => trf!(
                "Network error: {detail}",
                "网络错误：{detail}"
            ),
            AiError::Parse(detail) => trf!(
                "Could not parse the provider reply: {detail}",
                "无法解析服务商回复：{detail}"
            ),
            AiError::Cancelled => tr("Cancelled.").to_string(),
            AiError::ImageRejected(detail) => trf!(
                "The provider rejected the attached screenshot — this model may not accept images (multimodal input). Remove the screenshot or pick a vision model. Provider said: {detail}",
                "服务商拒绝了所附截图——该模型可能不支持图片（多模态）输入。请移除截图或改用支持视觉的模型。服务商回复：{detail}"
            ),
        }
    }
}

impl std::fmt::Display for AiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

/// Map an HTTP status (+ body) to an [`AiError`].  The provider's own
/// `error.message` is surfaced (truncated) for statuses without a
/// dedicated message; it cannot contain our key (we never send it in
/// the body).
pub fn map_http_status(status: u16, body: &str) -> AiError {
    match status {
        401 => AiError::Unauthorized,
        403 => AiError::Forbidden,
        429 => AiError::RateLimited,
        500..=599 => AiError::Server(status),
        _ => {
            let detail = serde_json::from_str::<serde_json::Value>(body)
                .ok()
                .and_then(|v| {
                    v.pointer("/error/message")
                        .and_then(|m| m.as_str())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| {
                    body.chars()
                        .take(200)
                        .collect::<String>()
                        .trim()
                        .to_string()
                });
            AiError::Http(status, detail)
        }
    }
}

/// [`map_http_status`] for a request that carried an image: a 400
/// whose body mentions images / vision is mapped to the dedicated
/// graceful message instead of a raw HTTP error (round 3).
pub fn map_http_status_image(status: u16, body: &str, had_image: bool) -> AiError {
    if had_image && status == 400 {
        let lower = body.to_ascii_lowercase();
        if ["image", "vision", "multimodal", "image_url", "media"]
            .iter()
            .any(|k| lower.contains(k))
        {
            let detail = serde_json::from_str::<serde_json::Value>(body)
                .ok()
                .and_then(|v| {
                    v.pointer("/error/message")
                        .and_then(|m| m.as_str())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| {
                    body.chars()
                        .take(200)
                        .collect::<String>()
                        .trim()
                        .to_string()
                });
            return AiError::ImageRejected(detail);
        }
    }
    map_http_status(status, body)
}

fn map_ureq_error(e: ureq::Error) -> AiError {
    match e {
        ureq::Error::StatusCode(code) => map_http_status(code, ""),
        ureq::Error::Timeout(_) => AiError::Timeout,
        ureq::Error::HostNotFound => AiError::Network(tr("host not found (DNS)").to_string()),
        other => AiError::Network(other.to_string()),
    }
}

// ── Chat client ────────────────────────────────────────────────────────

/// One attached image (round 3): PNG bytes as base64, sent as an
/// OpenAI-style `image_url` data URL.  Never persisted; the panel
/// previews the thumbnail and discloses that the image leaves this
/// machine to the configured endpoint before sending.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatImage {
    /// e.g. `image/png`.
    pub media_type: String,
    pub base64: String,
    pub width: u32,
    pub height: u32,
    /// Encoded byte size (before base64).
    pub bytes: usize,
}

impl ChatImage {
    pub fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.media_type, self.base64)
    }
}

/// One chat message (`system` / `user` / `assistant`), optionally
/// with attached images (round 3, user messages only in practice).
/// Serialises as plain `content` text when no image is attached
/// (byte-identical to rounds 1–2), else as the OpenAI content-part
/// array `[{type:text}, {type:image_url}]`.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
    pub images: Vec<ChatImage>,
}

impl Serialize for ChatMessage {
    fn serialize<S: serde::Serializer>(&self, ser: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = ser.serialize_map(Some(2))?;
        map.serialize_entry("role", &self.role)?;
        if self.images.is_empty() {
            map.serialize_entry("content", &self.content)?;
        } else {
            let mut parts = vec![serde_json::json!({
                "type": "text",
                "text": self.content,
            })];
            for img in &self.images {
                parts.push(serde_json::json!({
                    "type": "image_url",
                    "image_url": { "url": img.data_url() },
                }));
            }
            map.serialize_entry("content", &parts)?;
        }
        map.end()
    }
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".into(),
            content: content.into(),
            images: Vec::new(),
        }
    }
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".into(),
            content: content.into(),
            images: Vec::new(),
        }
    }
    pub fn user_with_image(content: impl Into<String>, image: ChatImage) -> Self {
        Self {
            role: "user".into(),
            content: content.into(),
            images: vec![image],
        }
    }
    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: "assistant".into(),
            content: content.into(),
            images: Vec::new(),
        }
    }
    pub fn has_image(&self) -> bool {
        !self.images.is_empty()
    }
}

/// A parsed provider reply: free text plus, when the model proposed
/// commands (JSON block or `tool_calls`), the validated batch.
#[derive(Debug, Clone, PartialEq)]
pub struct AiReply {
    /// Human-readable reply text (the batch's `reply`, else the raw
    /// message text with any JSON block removed).
    pub text: String,
    pub batch: Option<AiBatch>,
}

fn agent(prefs: &AiPrefs) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(prefs.timeout_secs.clamp(5, 600))))
        // Status codes are mapped by hand so the provider's error body
        // can be read.
        .http_status_as_error(false)
        .build()
        .into()
}

fn auth_header(prefs: &AiPrefs) -> Option<String> {
    let key = prefs.api_key.trim();
    (!key.is_empty()).then(|| format!("Bearer {key}"))
}

/// The `tools` definition sent with each request (best-effort: providers
/// that reject it get one retry without tools; see [`chat`]).
fn tools_definition() -> serde_json::Value {
    serde_json::json!([{
        "type": "function",
        "function": {
            "name": "apply_commands",
            "description": "Propose structural-model commands for the user to preview and confirm. Units: m, kN, kN·m, kN/m, Z up.",
            "parameters": {
                "type": "object",
                "properties": {
                    "commands": { "type": "array", "items": { "type": "object" } },
                    "plan": { "type": "object" },
                    "reply": { "type": "string" }
                }
            }
        }
    }])
}

/// Build the request body (split out for tests; never contains the key).
pub fn chat_request_body(
    prefs: &AiPrefs,
    messages: &[ChatMessage],
    with_tools: bool,
    stream: bool,
) -> serde_json::Value {
    let mut body = serde_json::json!({
        "model": prefs.model.trim(),
        "messages": messages,
        "temperature": prefs.temperature.clamp(0.0, 2.0),
        "stream": stream,
    });
    if with_tools {
        body["tools"] = tools_definition();
        body["tool_choice"] = serde_json::json!("auto");
    }
    body
}

/// Send one chat request (blocking — call on a background thread).
///
/// `cancel` is checked before sending and after the reply arrives; a
/// request already in flight cannot be aborted (round-1 partial), so a
/// cancelled call may still complete at the provider, but its result is
/// discarded here.
pub fn chat(
    prefs: &AiPrefs,
    messages: &[ChatMessage],
    cancel: &Arc<AtomicBool>,
) -> Result<AiReply, AiError> {
    prefs.validate()?;
    if cancel.load(Ordering::Relaxed) {
        return Err(AiError::Cancelled);
    }
    // First try with tools; some compatible endpoints reject the
    // `tools` field outright (HTTP 400) — retry once without it, the
    // documented JSON-block format still works.
    match chat_once(prefs, messages, true) {
        // An image rejection must not be retried as a tools problem.
        Err(AiError::Http(400, _)) => chat_once(prefs, messages, false),
        other => other,
    }
    .and_then(|reply| {
        if cancel.load(Ordering::Relaxed) {
            Err(AiError::Cancelled)
        } else {
            Ok(reply)
        }
    })
}

fn chat_once(
    prefs: &AiPrefs,
    messages: &[ChatMessage],
    with_tools: bool,
) -> Result<AiReply, AiError> {
    let url = format!("{}/chat/completions", prefs.normalized_base());
    let body = chat_request_body(prefs, messages, with_tools, false).to_string();
    let mut req = agent(prefs)
        .post(&url)
        .header("Content-Type", "application/json")
        .header(
            "User-Agent",
            &format!("Apus/{} (AI assistant)", env!("CARGO_PKG_VERSION")),
        );
    if let Some(auth) = auth_header(prefs) {
        req = req.header("Authorization", &auth);
    }
    let mut response = req.send(body.as_str()).map_err(map_ureq_error)?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(map_ureq_error)?;
    if !(200..300).contains(&status) {
        let had_image = messages.iter().any(|m| m.has_image());
        return Err(map_http_status_image(status, &text, had_image));
    }
    parse_chat_response(&text)
}

/// Accumulates an OpenAI-style SSE stream (`data: {…}` lines, ended by
/// `data: [DONE]`): content deltas are returned for live display,
/// `tool_calls` argument fragments are stitched together.  Pure and
/// unit-tested with fixture lines; malformed lines are ignored (some
/// providers interleave keep-alive comments).
#[derive(Debug, Default)]
pub struct SseAccumulator {
    content: String,
    tool_args: String,
    saw_tool_call: bool,
    pub done: bool,
}

impl SseAccumulator {
    /// Feed one line; returns the new content delta, if any.
    pub fn feed_line(&mut self, line: &str) -> Option<String> {
        let line = line.trim();
        let data = line.strip_prefix("data:")?.trim();
        if data == "[DONE]" {
            self.done = true;
            return None;
        }
        let value: serde_json::Value = serde_json::from_str(data).ok()?;
        let delta = value.pointer("/choices/0/delta")?;
        if let Some(calls) = delta.get("tool_calls").and_then(|c| c.as_array()) {
            for call in calls {
                if let Some(args) = call.pointer("/function/arguments").and_then(|a| a.as_str()) {
                    self.saw_tool_call = true;
                    self.tool_args.push_str(args);
                }
            }
        }
        let text = delta.get("content").and_then(|c| c.as_str())?;
        if text.is_empty() {
            return None;
        }
        self.content.push_str(text);
        Some(text.to_string())
    }

    /// The finished reply, through the same strict batch validation
    /// as a non-streaming response.
    pub fn finish(self) -> Result<AiReply, AiError> {
        if self.saw_tool_call && !self.tool_args.trim().is_empty() {
            let batch_value: serde_json::Value =
                serde_json::from_str(&self.tool_args).map_err(|e| {
                    AiError::Parse(trf!(
                        "tool_calls arguments are not valid JSON: {e}",
                        "tool_calls 参数不是有效 JSON：{e}"
                    ))
                })?;
            let batch = parse_batch_value(&batch_value).map_err(AiError::Parse)?;
            let text = if !batch.reply.trim().is_empty() {
                batch.reply.clone()
            } else {
                self.content.trim().to_string()
            };
            return Ok(AiReply {
                text,
                batch: Some(batch),
            });
        }
        // Reuse the non-streaming content path (JSON block extraction).
        let body = serde_json::json!({
            "choices": [{"message": {"content": self.content}}]
        })
        .to_string();
        parse_chat_response(&body)
    }
}

/// Streaming chat (round 2): `stream: true`, SSE deltas passed to
/// `on_delta` as they arrive.  Falls back to the whole-reply path when
/// the provider answers with plain JSON instead of an event stream.
/// Cancelling drops the response body, which aborts the transfer.
pub fn chat_streaming(
    prefs: &AiPrefs,
    messages: &[ChatMessage],
    cancel: &Arc<AtomicBool>,
    on_delta: &mut dyn FnMut(&str),
) -> Result<AiReply, AiError> {
    prefs.validate()?;
    if cancel.load(Ordering::Relaxed) {
        return Err(AiError::Cancelled);
    }
    match chat_stream_once(prefs, messages, cancel, true, on_delta) {
        Err(AiError::Http(400, _)) => chat_stream_once(prefs, messages, cancel, false, on_delta),
        other => other,
    }
}

fn chat_stream_once(
    prefs: &AiPrefs,
    messages: &[ChatMessage],
    cancel: &Arc<AtomicBool>,
    with_tools: bool,
    on_delta: &mut dyn FnMut(&str),
) -> Result<AiReply, AiError> {
    use std::io::BufRead;
    let url = format!("{}/chat/completions", prefs.normalized_base());
    let body = chat_request_body(prefs, messages, with_tools, true).to_string();
    let mut req = agent(prefs)
        .post(&url)
        .header("Content-Type", "application/json")
        .header("Accept", "text/event-stream")
        .header(
            "User-Agent",
            &format!("Apus/{} (AI assistant)", env!("CARGO_PKG_VERSION")),
        );
    if let Some(auth) = auth_header(prefs) {
        req = req.header("Authorization", &auth);
    }
    let mut response = req.send(body.as_str()).map_err(map_ureq_error)?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(map_ureq_error)?;
        let had_image = messages.iter().any(|m| m.has_image());
        return Err(map_http_status_image(status, &text, had_image));
    }
    let is_sse = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.contains("text/event-stream"));
    if !is_sse {
        // Provider ignored stream:true — whole-reply fallback.
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(map_ureq_error)?;
        if cancel.load(Ordering::Relaxed) {
            return Err(AiError::Cancelled);
        }
        return parse_chat_response(&text);
    }
    let mut acc = SseAccumulator::default();
    let reader = std::io::BufReader::new(response.body_mut().as_reader());
    for line in reader.lines() {
        if cancel.load(Ordering::Relaxed) {
            return Err(AiError::Cancelled);
        }
        let line = line.map_err(|e| AiError::Network(e.to_string()))?;
        if let Some(delta) = acc.feed_line(&line) {
            on_delta(&delta);
        }
        if acc.done {
            break;
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(AiError::Cancelled);
    }
    acc.finish()
}

/// Test the connection: `GET {base}/models` (works for Ollama without a
/// key too).  On 404/405 (endpoint without a models route) falls back
/// to a minimal chat ping.  Returns a user-facing success line.
pub fn test_connection(prefs: &AiPrefs, cancel: &Arc<AtomicBool>) -> Result<String, AiError> {
    prefs.validate()?;
    if cancel.load(Ordering::Relaxed) {
        return Err(AiError::Cancelled);
    }
    let url = format!("{}/models", prefs.normalized_base());
    let mut req = agent(prefs).get(&url).header(
        "User-Agent",
        &format!("Apus/{} (AI assistant)", env!("CARGO_PKG_VERSION")),
    );
    if let Some(auth) = auth_header(prefs) {
        req = req.header("Authorization", &auth);
    }
    let mut response = req.call().map_err(map_ureq_error)?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(map_ureq_error)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(AiError::Cancelled);
    }
    if status == 404 || status == 405 {
        // No /models route: a one-word chat ping proves key + model.
        let ping = [ChatMessage::user("ping")];
        chat_once(prefs, &ping, false)?;
        return Ok(trf!(
            "Connected. Model {} answered a test message.",
            "连接成功，模型 {} 已回复测试消息。",
            prefs.model.trim()
        ));
    }
    if !(200..300).contains(&status) {
        return Err(map_http_status(status, &text));
    }
    let ids = parse_model_ids(&text)?;
    if ids.iter().any(|id| id == prefs.model.trim()) {
        Ok(trf!(
            "Connected. Model {} is available ({} models listed).",
            "连接成功，模型 {} 可用（共列出 {} 个模型）。",
            prefs.model.trim(),
            ids.len()
        ))
    } else if ids.is_empty() {
        Ok(tr(
            "Connected, but the provider listed no models. Check the model name before sending.",
        )
        .to_string())
    } else {
        Ok(trf!(
            "Connected ({} models listed), but {} is not among them — check the model name.",
            "连接成功（共列出 {} 个模型），但其中没有 {}——请核对模型名。",
            ids.len(),
            prefs.model.trim()
        ))
    }
}

/// Model ids from a `GET /models` payload (`{"data":[{"id":…}]}`).
pub fn parse_model_ids(body: &str) -> Result<Vec<String>, AiError> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|e| AiError::Parse(e.to_string()))?;
    let data = value
        .get("data")
        .and_then(|d| d.as_array())
        .ok_or_else(|| AiError::Parse(tr("no data array in /models reply").to_string()))?;
    Ok(data
        .iter()
        .filter_map(|m| m.get("id").and_then(|id| id.as_str()).map(str::to_string))
        .collect())
}

/// Parse a chat-completions payload: `choices[0].message.content` and
/// `tool_calls` (best-effort) into text + an optional command batch.
/// A batch that fails strict validation is a parse error naming the
/// problem — it is never partially applied.
pub fn parse_chat_response(body: &str) -> Result<AiReply, AiError> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|e| AiError::Parse(e.to_string()))?;
    if let Some(err) = value.pointer("/error/message").and_then(|m| m.as_str()) {
        return Err(AiError::Parse(err.to_string()));
    }
    let message = value
        .pointer("/choices/0/message")
        .ok_or_else(|| AiError::Parse(tr("no choices[0].message in reply").to_string()))?;
    // Content is normally a string; some providers return part arrays.
    let content = match message.get("content") {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Array(parts)) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    };
    // tool_calls: arguments is a JSON string (or, rarely, an object).
    if let Some(calls) = message.get("tool_calls").and_then(|c| c.as_array())
        && let Some(first) = calls.first()
    {
        let args = first
            .pointer("/function/arguments")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let batch_value = match &args {
            serde_json::Value::String(s) => {
                serde_json::from_str::<serde_json::Value>(s).map_err(|e| {
                    AiError::Parse(trf!(
                        "tool_calls arguments are not valid JSON: {e}",
                        "tool_calls 参数不是有效 JSON：{e}"
                    ))
                })?
            }
            other => other.clone(),
        };
        let batch = parse_batch_value(&batch_value).map_err(AiError::Parse)?;
        let text = if !batch.reply.trim().is_empty() {
            batch.reply.clone()
        } else {
            content.trim().to_string()
        };
        return Ok(AiReply {
            text,
            batch: Some(batch),
        });
    }
    // Plain content: a ```json block or a bare JSON object carries the
    // batch; anything else is a plain-text answer.
    match extract_batch_json(&content) {
        Some(json_text) => {
            let batch_value: serde_json::Value = serde_json::from_str(&json_text).map_err(|e| {
                AiError::Parse(trf!("command JSON is invalid: {e}", "命令 JSON 无效：{e}"))
            })?;
            let batch = parse_batch_value(&batch_value).map_err(AiError::Parse)?;
            let text = if !batch.reply.trim().is_empty() {
                batch.reply.clone()
            } else {
                strip_json_block(&content)
            };
            Ok(AiReply {
                text,
                batch: Some(batch),
            })
        }
        None => Ok(AiReply {
            text: content.trim().to_string(),
            batch: None,
        }),
    }
}

/// Find the batch JSON inside message text: a fenced ```json block
/// first, else the outermost `{…}` span when it mentions `"commands"`.
fn extract_batch_json(content: &str) -> Option<String> {
    if let Some(start) = content.find("```json") {
        let rest = &content[start + 7..];
        if let Some(end) = rest.find("```") {
            return Some(rest[..end].trim().to_string());
        }
    }
    if let Some(start) = content.find("```") {
        let rest = &content[start + 3..];
        if let Some(end) = rest.find("```") {
            let inner = rest[..end].trim();
            if inner.starts_with('{') {
                return Some(inner.to_string());
            }
        }
    }
    let start = content.find('{')?;
    let end = content.rfind('}')?;
    if end > start
        && (content[start..=end].contains("\"commands\"")
            || content[start..=end].contains("\"plan\""))
    {
        Some(content[start..=end].to_string())
    } else {
        None
    }
}

fn strip_json_block(content: &str) -> String {
    if let Some(start) = content.find("```") {
        let rest = &content[start + 3..];
        if let Some(end) = rest.find("```") {
            let mut out = content[..start].trim().to_string();
            let tail = rest[end + 3..].trim();
            if !tail.is_empty() {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(tail);
            }
            return out;
        }
    }
    content.trim().to_string()
}

// ── Screenshot input (round 3) ─────────────────────────────────────────
//
// No image crate is in the tree, so the PNG encoder is in-module:
// RGB rows with per-row None/Sub/Up filter choice, zlib stream with
// a fixed-Huffman DEFLATE compressor (greedy LZ77, 32 KiB window)
// and a stored-block fallback when compression does not pay.  The
// output is a standard PNG any multimodal endpoint accepts.

/// Base64 (standard alphabet, padded) — in-module, no dependency.
pub fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0] as u32,
            *chunk.get(1).unwrap_or(&0) as u32,
            *chunk.get(2).unwrap_or(&0) as u32,
        ];
        let n = (b[0] << 16) | (b[1] << 8) | b[2];
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &byte in chunk {
            a += byte as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

/// LSB-first bit writer for DEFLATE.
struct BitWriter {
    out: Vec<u8>,
    acc: u32,
    nbits: u32,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            out: Vec::new(),
            acc: 0,
            nbits: 0,
        }
    }
    fn bits(&mut self, value: u32, count: u32) {
        self.acc |= value << self.nbits;
        self.nbits += count;
        while self.nbits >= 8 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.nbits -= 8;
        }
    }
    /// Huffman codes are written most-significant bit first.
    fn code(&mut self, code: u32, count: u32) {
        let reversed = code.reverse_bits() >> (32 - count);
        self.bits(reversed, count);
    }
    fn finish(mut self) -> Vec<u8> {
        if self.nbits > 0 {
            self.out.push(self.acc as u8);
        }
        self.out
    }
}

/// Canonical Huffman codes for the given code lengths.
fn canonical_codes(lengths: &[u32]) -> Vec<u32> {
    let max = *lengths.iter().max().unwrap_or(&0);
    let mut bl_count = vec![0u32; (max + 1) as usize];
    for &l in lengths {
        if l > 0 {
            bl_count[l as usize] += 1;
        }
    }
    let mut next = vec![0u32; (max + 1) as usize];
    let mut code = 0u32;
    for bits in 1..=max {
        code = (code + bl_count[(bits - 1) as usize]) << 1;
        next[bits as usize] = code;
    }
    lengths
        .iter()
        .map(|&l| {
            if l == 0 {
                0
            } else {
                let c = next[l as usize];
                next[l as usize] += 1;
                c
            }
        })
        .collect()
}

const LENGTH_BASE: [usize; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [u32; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [usize; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u32; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

/// Fixed-Huffman DEFLATE stream (one block) for `data`.
fn deflate_fixed(data: &[u8]) -> Vec<u8> {
    let mut lit_lengths = [0u32; 288];
    for (i, l) in lit_lengths.iter_mut().enumerate() {
        *l = match i {
            0..=143 => 8,
            144..=255 => 9,
            256..=279 => 7,
            _ => 8,
        };
    }
    let lit_codes = canonical_codes(&lit_lengths);
    let dist_lengths = [5u32; 30];
    let dist_codes = canonical_codes(&dist_lengths);
    let mut w = BitWriter::new();
    w.bits(1, 1); // BFINAL
    w.bits(0b01, 2); // BTYPE = fixed Huffman
    // Greedy LZ77 with hash chains over 3-byte sequences.
    const HASH_BITS: u32 = 15;
    let hash = |d: &[u8], i: usize| -> usize {
        let v = (d[i] as u32) << 16 | (d[i + 1] as u32) << 8 | d[i + 2] as u32;
        ((v.wrapping_mul(0x9E37_79B1)) >> (32 - HASH_BITS)) as usize
    };
    let mut head = vec![usize::MAX; 1 << HASH_BITS];
    let mut prev = vec![usize::MAX; data.len()];
    let mut i = 0usize;
    while i < data.len() {
        let (mut best_len, mut best_dist) = (0usize, 0usize);
        if i + 3 <= data.len() {
            let h = hash(data, i);
            let mut cand = head[h];
            let mut chain = 0;
            while cand != usize::MAX && i - cand <= 32768 && chain < 64 {
                let max_len = (data.len() - i).min(258);
                let mut len = 0;
                while len < max_len && data[cand + len] == data[i + len] {
                    len += 1;
                }
                if len >= 3 && len > best_len {
                    best_len = len;
                    best_dist = i - cand;
                    if len >= 258 {
                        break;
                    }
                }
                cand = prev[cand];
                chain += 1;
            }
            prev[i] = head[h];
            head[h] = i;
        }
        if best_len >= 3 {
            let sym = LENGTH_BASE
                .iter()
                .rposition(|&b| b <= best_len)
                .unwrap_or(0);
            let code = 257 + sym;
            w.code(lit_codes[code], lit_lengths[code]);
            if LENGTH_EXTRA[sym] > 0 {
                w.bits((best_len - LENGTH_BASE[sym]) as u32, LENGTH_EXTRA[sym]);
            }
            let dsym = DIST_BASE.iter().rposition(|&b| b <= best_dist).unwrap_or(0);
            w.code(dist_codes[dsym], dist_lengths[dsym]);
            if DIST_EXTRA[dsym] > 0 {
                w.bits((best_dist - DIST_BASE[dsym]) as u32, DIST_EXTRA[dsym]);
            }
            // Index the covered positions too (bounded work).
            let end = (i + best_len).min(data.len().saturating_sub(2));
            let mut j = i + 1;
            while j < end {
                let h = hash(data, j);
                prev[j] = head[h];
                head[h] = j;
                j += 1;
            }
            i += best_len;
        } else {
            let b = data[i] as usize;
            w.code(lit_codes[b], lit_lengths[b]);
            i += 1;
        }
    }
    w.code(lit_codes[256], lit_lengths[256]); // end of block
    w.finish()
}

/// Stored (uncompressed) DEFLATE blocks — the fallback.
fn deflate_stored(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + data.len() / 65535 * 5 + 5);
    let mut chunks = data.chunks(65535).peekable();
    if data.is_empty() {
        out.extend_from_slice(&[1, 0, 0, 0xFF, 0xFF]);
        return out;
    }
    while let Some(chunk) = chunks.next() {
        out.push(if chunks.peek().is_none() { 1 } else { 0 });
        let len = chunk.len() as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(chunk);
    }
    out
}

/// zlib stream (header + DEFLATE + Adler-32) for PNG IDAT.
fn zlib_compress(data: &[u8]) -> Vec<u8> {
    let compressed = deflate_fixed(data);
    let stored_len = data.len() + data.len() / 65535 * 5 + 5;
    let body = if compressed.len() < stored_len {
        compressed
    } else {
        deflate_stored(data)
    };
    let mut out = Vec::with_capacity(body.len() + 6);
    out.extend_from_slice(&[0x78, 0x9C]);
    out.extend_from_slice(&body);
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

/// Encode RGBA pixels (`width*height*4`, top row first, alpha
/// dropped — the captured window is opaque) as a PNG.
pub fn encode_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    // Filtered scanlines: per row pick None/Sub/Up by the sum of
    // absolute signed filtered bytes (a cheap, effective heuristic
    // for UI screenshots).
    let mut raw = Vec::with_capacity(h * (1 + w * 3));
    let mut prev_row = vec![0u8; w * 3];
    for y in 0..h {
        let mut row = vec![0u8; w * 3];
        for x in 0..w {
            let src = (y * w + x) * 4;
            if src + 2 < rgba.len() {
                row[x * 3] = rgba[src];
                row[x * 3 + 1] = rgba[src + 1];
                row[x * 3 + 2] = rgba[src + 2];
            }
        }
        let score =
            |bytes: &[u8]| -> u64 { bytes.iter().map(|&b| (b as i8).unsigned_abs() as u64).sum() };
        let sub: Vec<u8> = row
            .iter()
            .enumerate()
            .map(|(i, &b)| b.wrapping_sub(if i >= 3 { row[i - 3] } else { 0 }))
            .collect();
        let up: Vec<u8> = row
            .iter()
            .zip(&prev_row)
            .map(|(&b, &p)| b.wrapping_sub(p))
            .collect();
        let (filter, bytes) = [(0u8, &row), (1, &sub), (2, &up)]
            .into_iter()
            .min_by_key(|(_, b)| score(b))
            .unwrap();
        raw.push(filter);
        raw.extend_from_slice(bytes);
        prev_row = row;
    }
    let mut png = Vec::new();
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let chunk = |png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]| {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        png.extend_from_slice(kind);
        png.extend_from_slice(data);
        let mut crc_data = Vec::with_capacity(4 + data.len());
        crc_data.extend_from_slice(kind);
        crc_data.extend_from_slice(data);
        png.extend_from_slice(&crc32(&crc_data).to_be_bytes());
    };
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8-bit RGB
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &zlib_compress(&raw));
    chunk(&mut png, b"IEND", &[]);
    png
}

/// Box-average downscale of RGBA pixels to at most `max_dim` on the
/// longest side (no-op when already small enough).  Returns
/// `(width, height, pixels)`.
pub fn downscale_rgba(width: u32, height: u32, rgba: &[u8], max_dim: u32) -> (u32, u32, Vec<u8>) {
    let longest = width.max(height);
    if longest <= max_dim || longest == 0 {
        return (width, height, rgba.to_vec());
    }
    let scale = max_dim as f64 / longest as f64;
    let nw = ((width as f64 * scale).round() as u32).max(1);
    let nh = ((height as f64 * scale).round() as u32).max(1);
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        let y0 = (y as f64 / scale) as u32;
        let y1 = (((y + 1) as f64 / scale).ceil() as u32)
            .min(height)
            .max(y0 + 1);
        for x in 0..nw {
            let x0 = (x as f64 / scale) as u32;
            let x1 = (((x + 1) as f64 / scale).ceil() as u32)
                .min(width)
                .max(x0 + 1);
            let mut sum = [0u64; 4];
            let mut count = 0u64;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let src = ((sy * width + sx) * 4) as usize;
                    if src + 3 < rgba.len() {
                        for c in 0..4 {
                            sum[c] += rgba[src + c] as u64;
                        }
                        count += 1;
                    }
                }
            }
            let dst = ((y * nw + x) * 4) as usize;
            if count > 0 {
                for c in 0..4 {
                    out[dst + c] = (sum[c] / count) as u8;
                }
            }
        }
    }
    (nw, nh, out)
}

/// A screenshot prepared for attachment: PNG within the size cap,
/// plus the downscaled RGBA for the panel thumbnail.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedScreenshot {
    pub image: ChatImage,
    pub thumb_width: u32,
    pub thumb_height: u32,
    pub thumb_rgba: Vec<u8>,
}

/// Downscale + PNG-encode a captured window so it fits
/// `max_dim` / `max_kb` (both GUI-editable, round 3).  Shrinks by
/// 25% steps until the cap fits; errors (naming both sizes) when
/// even the minimum legible size exceeds the cap.
pub fn prepare_screenshot(
    width: u32,
    height: u32,
    rgba: &[u8],
    max_dim: u32,
    max_kb: u32,
) -> Result<PreparedScreenshot, String> {
    if width == 0 || height == 0 || rgba.len() < (width * height * 4) as usize {
        return Err(tr("screenshot capture was empty").to_string());
    }
    let cap = (max_kb as usize).saturating_mul(1024);
    let mut dim = max_dim.clamp(160, 8192);
    loop {
        let (w, h, px) = downscale_rgba(width, height, rgba, dim);
        let png = encode_png_rgba(w, h, &px);
        if png.len() <= cap {
            return Ok(PreparedScreenshot {
                image: ChatImage {
                    media_type: "image/png".into(),
                    base64: base64_encode(&png),
                    width: w,
                    height: h,
                    bytes: png.len(),
                },
                thumb_width: w,
                thumb_height: h,
                thumb_rgba: px,
            });
        }
        if dim <= 160 {
            return Err(trf!(
                "screenshot at {} px is still {} KiB, over your {} KiB cap — raise the cap in AI settings",
                "截图即使缩到 {} px 仍有 {} KiB，超过您设置的 {} KiB 上限——请在 AI 设置中调高上限",
                dim,
                png.len().div_ceil(1024),
                max_kb
            ));
        }
        dim = (dim * 3 / 4).max(160);
    }
}

// ── Command schema v1 ──────────────────────────────────────────────────

/// A node reference: an existing node id, or a `ref` name given to a
/// `create_node` earlier in the same batch.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum NodeRef {
    Id(u32),
    Ref(String),
}

/// An element (beam) reference: existing id or a batch `ref`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum ElemRef {
    Id(u32),
    Ref(String),
}

fn default_zero() -> f64 {
    0.0
}

/// One `(load case, factor)` term at the AI boundary (combinations,
/// buckling / P-Δ reference loads).  `constant` is buckling-only
/// (Civil NX load type: constant terms are not scaled by λ).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComboTermIn {
    pub case_id: u32,
    pub factor: f64,
    #[serde(default)]
    pub constant: bool,
}

/// NL: one named inelastic-hinge property at the AI boundary
/// (`set_analysis` kind nonlinear; omitted fields take the
/// generic partial defaults).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HingePropertyIn {
    pub name: String,
    #[serde(default)]
    pub my_knm: Option<f64>,
    #[serde(default)]
    pub mu_knm: Option<f64>,
    #[serde(default)]
    pub theta_y: Option<f64>,
    #[serde(default)]
    pub theta_u: Option<f64>,
    #[serde(default)]
    pub residual_ratio: Option<f64>,
}

/// NL: one hinge assignment at the AI boundary (`property`
/// names a hinge property; empty/absent = global backbone,
/// `my_knm` override wins over the property).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HingeAssignmentIn {
    pub member: u32,
    #[serde(default)]
    pub end: Option<u8>,
    #[serde(default)]
    pub axis: Option<u8>,
    #[serde(default)]
    pub my_knm: Option<f64>,
    #[serde(default)]
    pub property: Option<String>,
}

/// NL: one named inelastic-material set at the AI boundary
/// (concrete+steel fibre parameters; omitted = partial defaults).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InelasticMaterialIn {
    pub name: String,
    #[serde(default)]
    pub fck_mpa: Option<f64>,
    #[serde(default)]
    pub ec_gpa: Option<f64>,
    #[serde(default)]
    pub eps_c0: Option<f64>,
    #[serde(default)]
    pub eps_cu: Option<f64>,
    #[serde(default)]
    pub ft_mpa: Option<f64>,
    #[serde(default)]
    pub confinement: Option<f64>,
    #[serde(default)]
    pub concrete_residual: Option<f64>,
    #[serde(default)]
    pub tension_factor: Option<f64>,
    #[serde(default)]
    pub fy_mpa: Option<f64>,
    #[serde(default)]
    pub es_gpa: Option<f64>,
    #[serde(default)]
    pub hardening_ratio: Option<f64>,
    #[serde(default)]
    pub steel_model: Option<u8>,
    #[serde(default)]
    pub mp_r0: Option<f64>,
    #[serde(default)]
    pub mp_a1: Option<f64>,
    /// 0.20b bilinear steel unloading degradation exponent [0, 2].
    #[serde(default)]
    pub steel_unload_alpha: Option<f64>,
}

/// NL: one named plastic material at the AI boundary
/// (bilinear axial; `member_ids` are model member ids).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlasticMaterialIn {
    pub name: String,
    #[serde(default)]
    pub fy_mpa: Option<f64>,
    #[serde(default)]
    pub hardening_ratio: Option<f64>,
    /// 0.20b unloading degradation exponent [0, 2].
    #[serde(default)]
    pub unload_alpha: Option<f64>,
    #[serde(default)]
    pub member_ids: Option<Vec<u32>>,
}

/// One term of an AI `linear_constraint` (B3b):
/// `coeff · u[node, dof]`, dof `dx|dy|dz|rx|ry|rz` in the node's
/// own frame (node local axes when set, else global).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinearConstraintTermIn {
    pub node: NodeRef,
    pub dof: String,
    pub coeff: f64,
}

/// One element-group activation at the AI boundary (round 3):
/// structure-group name plus concrete age in days (default 7).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageActivationIn {
    pub group: String,
    #[serde(default)]
    pub age_days: Option<f64>,
}

/// Design-check kinds the AI may configure / run / query (round 3).
pub const DESIGN_KINDS: [&str; 10] = [
    "steel",
    "concrete",
    "steel_intl",
    "timber",
    "seismic",
    "composite",
    "building",
    "bridge",
    "connections",
    "psc",
];

/// Template kinds (round 3).
pub const TEMPLATE_KINDS: [&str; 4] = ["frame", "continuous_bridge", "truss", "bent"];

/// GD one group-damping entry in `set_group_damping`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AiGroupDampingEntry {
    pub group: String,
    #[serde(default)]
    pub alpha: Option<f64>,
    #[serde(default)]
    pub beta: Option<f64>,
    #[serde(default)]
    pub zeta: Option<f64>,
}

/// IFa one geometric initial-force entry in `set_initial_forces`
/// (`n_kn` tension +; converted to N internally).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AiInitialForceEntry {
    pub member: u32,
    pub n_kn: f64,
}

/// IFb one element initial-force entry in `set_initial_forces`:
/// either the full local `f_kn` 12-vector (kN / kN*m) or the
/// constant-fill `n_kn` / `my_knm` / `mz_knm`; `stage` names the
/// construction stage (absent = global baseline).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AiElementInitialForceEntry {
    pub member: u32,
    #[serde(default)]
    pub f_kn: Option<[f64; 12]>,
    #[serde(default)]
    pub n_kn: Option<f64>,
    #[serde(default)]
    pub my_knm: Option<f64>,
    #[serde(default)]
    pub mz_knm: Option<f64>,
    #[serde(default)]
    pub stage: Option<String>,
}

/// IFb one load-contribution entry in `set_initial_forces`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AiLoadContributionEntry {
    pub case: u32,
    pub factor: f64,
}

/// CSa one composite-section definition in `set_cs_ps`
/// (applied in construction-stage analysis from the effective stage; static/PostCS exclude composite action, partial).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AiCompositeEntry {
    pub name: String,
    pub member: u32,
    #[serde(default)]
    pub part1_material: Option<u32>,
    #[serde(default)]
    pub part1_section: Option<u32>,
    #[serde(default)]
    pub part2_material: Option<u32>,
    #[serde(default)]
    pub part2_section: Option<u32>,
    /// Effective construction stage name (absent = unassigned).
    #[serde(default)]
    pub effective_stage: Option<String>,
    /// `steel_part` (default) / `composite_section`.
    #[serde(default)]
    pub wet_concrete_bearer: Option<String>,
    #[serde(default)]
    pub wet_concrete_factor: Option<f64>,
}

/// CSa one time-load age-offset entry in `set_cs_ps`
/// (solver-interface shape: named structure group activated
/// by a named stage after the members' activation stage).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AiTimeLoadEntry {
    pub name: String,
    pub group: String,
    pub stage: String,
    pub age_offset_days: f64,
}

/// CSa one boundary-change set in `set_cs_ps` (`types` are
/// boundary-type codes, e.g. `support`, `elastic_link`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AiBoundaryChangeEntry {
    pub name: String,
    pub boundary_groups: Vec<String>,
    #[serde(default)]
    pub types: Vec<String>,
    #[serde(default)]
    pub stiffness_reduction_factor: Option<f64>,
}

/// CSa one boundary-change assignment in `set_cs_ps`
/// (exactly one of `case` / `analysis`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AiBoundaryAssignmentEntry {
    pub set: String,
    #[serde(default)]
    pub case: Option<u32>,
    #[serde(default)]
    pub analysis: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
}

/// CSa one external-type pretension marker in `set_cs_ps`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AiExternalCaseEntry {
    pub case: u32,
    #[serde(default)]
    pub external_pretension: Option<bool>,
}

/// CSb one prestress beam load in `set_cs_ps`: simplified
/// parabolic tendon, `force_kn` in kN, eccentricities in m
/// positive downward (−local z); `e_end_j` absent = symmetric
/// ends.  Applied as equivalent loads in `case`; an element a
/// tendon profile already covers is rejected (double counting).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AiPrestressBeamEntry {
    pub name: String,
    pub case: u32,
    pub member: u32,
    pub force_kn: f64,
    #[serde(default)]
    pub e_end: f64,
    #[serde(default)]
    pub e_mid: f64,
    #[serde(default)]
    pub e_end_j: Option<f64>,
}

/// CSb one tendon-location entry in `set_cs_ps` (`location`:
/// `part1` / `part2` / `composite`; recorded caliber, equivalent
/// loads are not recomputed — relay that).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AiTendonLocationEntry {
    pub tendon: String,
    pub member: u32,
    pub location: String,
}

/// CSb one pre-composite section definition in `set_cs_ps`
/// (composite from the member's activation stage; conflicts
/// with a composite definition on the same element).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AiPreCompositeEntry {
    pub name: String,
    pub member: u32,
    #[serde(default)]
    pub part1_material: Option<u32>,
    #[serde(default)]
    pub part1_section: Option<u32>,
    #[serde(default)]
    pub part2_material: Option<u32>,
    #[serde(default)]
    pub part2_section: Option<u32>,
}

/// MVa one selected channel in `surface_channels`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AiSurfaceChannel {
    /// `displacement` / `reaction` / `member_force` / `plate_centroid`.
    pub kind: String,
    pub id: u32,
    pub component: u8,
}

/// MVb one vehicle-class entry in `vehicle_class`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AiVehicleClassEntry {
    /// Vehicle name (as in the model summary).
    pub vehicle: String,
    #[serde(default)]
    pub factor: Option<f64>,
}

/// One typed AI command (schema v1, extended in rounds 2–3).
/// Unknown fields are rejected by
/// [`parse_batch_value`] before deserialisation, so a hallucinated
/// field can never be silently ignored.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum AiCommand {
    CreateNode {
        x: f64,
        y: f64,
        z: f64,
        #[serde(default)]
        r#ref: Option<String>,
    },
    CreateBeam {
        node_i: NodeRef,
        node_j: NodeRef,
        #[serde(default)]
        r#ref: Option<String>,
        #[serde(default)]
        section_id: Option<u32>,
        #[serde(default)]
        material_id: Option<u32>,
    },
    CreatePlate {
        nodes: Vec<NodeRef>,
        #[serde(default)]
        thickness_m: Option<f64>,
        #[serde(default)]
        material_id: Option<u32>,
        #[serde(default)]
        r#ref: Option<String>,
    },
    AssignSection {
        elements: Vec<ElemRef>,
        section_id: u32,
    },
    AssignMaterial {
        elements: Vec<ElemRef>,
        material_id: u32,
    },
    ModifyElements {
        elements: Vec<ElemRef>,
        #[serde(default)]
        section_id: Option<u32>,
        #[serde(default)]
        material_id: Option<u32>,
    },
    SetBoundary {
        node: NodeRef,
        /// `fixed` / `pinned` / `free` / `custom`.
        kind: String,
        /// For `custom`: constrained flags `[ux, uy, uz, rx, ry, rz]`.
        #[serde(default)]
        dofs: Option<[bool; 6]>,
    },
    /// B1a surface (face) spring on plates: one definition for the
    /// listed plates.  `ks_kn_m3` is the subgrade modulus in
    /// kN/m³ (AI force unit); direction `global_z` (default, soil
    /// below) or `plate_normal` (local +z from the winding);
    /// kind `compression_only` (default, iterated per load case),
    /// `linear` or `tension_only`.  A plate already in a
    /// definition is rejected (delete first).  `delete: true`
    /// removes the plates from their definitions.
    SurfaceSpring {
        plates: Vec<u32>,
        #[serde(default)]
        ks_kn_m3: Option<f64>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        direction: Option<String>,
        #[serde(default)]
        flip: Option<bool>,
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        delete: Option<bool>,
    },
    /// B1b soil spring (m-method) on pile elements: one definition
    /// for the listed elements (several pile chains allowed).
    /// `m_kn_m4` is the m coefficient in kN/m⁴ (AI force unit),
    /// kh = m*z below `ground_z_m` (default: chain top);
    /// `b0_x_m` / `b0_y_m` calculated widths (default 1 m),
    /// `b0_factor` width conversion (default 1); kind `linear`
    /// (default, bidirectional), `compression_only` or
    /// `tension_only` (one-sided iterated per component since B2a).
    /// An element
    /// already in a definition is rejected (delete first).
    /// `delete: true` removes the elements from their definitions.
    SoilSpring {
        elements: Vec<u32>,
        #[serde(default)]
        m_kn_m4: Option<f64>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        b0_x_m: Option<f64>,
        #[serde(default)]
        b0_y_m: Option<f64>,
        #[serde(default)]
        b0_factor: Option<f64>,
        #[serde(default)]
        ground_z_m: Option<f64>,
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        delete: Option<bool>,
    },
    /// B2a manual point spring at a node (Civil NX *Point Spring
    /// Supports*): six diagonal stiffnesses in kN/m (translations)
    /// and kN·m/rad (rotations), node local axes when set, else
    /// global.  kind `linear` (default), `compression_only` or
    /// `tension_only` — one-sided kinds are iterated per component
    /// in the linear static cases (q > 0 = separation; ground on the
    /// negative side for compression-only).  Replaces the point
    /// springs at the node; `delete: true` removes them.
    SetSpring {
        node: NodeRef,
        #[serde(default)]
        sdx: Option<f64>,
        #[serde(default)]
        sdy: Option<f64>,
        #[serde(default)]
        sdz: Option<f64>,
        #[serde(default)]
        srx: Option<f64>,
        #[serde(default)]
        sry: Option<f64>,
        #[serde(default)]
        srz: Option<f64>,
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        delete: Option<bool>,
    },
    /// B2a elastic link between two nodes (Civil NX *Elastic
    /// Link*): six springs in the link local axes (x from i to j,
    /// acting at mid-length), kN/m and kN·m/rad; `ref_vec` is the
    /// reference for local z.  kind as in `set_spring` (q = δ, δx > 0
    /// = elongation).  Appends one link; `delete: true` removes the
    /// links between the two nodes.
    ElasticLink {
        node_i: NodeRef,
        node_j: NodeRef,
        #[serde(default)]
        sdx: Option<f64>,
        #[serde(default)]
        sdy: Option<f64>,
        #[serde(default)]
        sdz: Option<f64>,
        #[serde(default)]
        srx: Option<f64>,
        #[serde(default)]
        sry: Option<f64>,
        #[serde(default)]
        srz: Option<f64>,
        #[serde(default)]
        ref_vec: Option<[f64; 3]>,
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        delete: Option<bool>,
    },
    /// B2b general link (Civil NX *General Link*, named property
    /// layer): define or reuse the property `name` and optionally
    /// assign it between `node_i` / `node_j`.  kind `general`
    /// (default), `rigid` (exact master–slave, `dofs` mask),
    /// `compression_only` or `tension_only` (iterated per component
    /// on δ, δx > 0 = elongation); Hook / Cable are not offered.
    /// Provided stiffness fields (kN/m, kN·m/rad) update the
    /// property — every assigned link follows.  `delete: true`
    /// with a node pair removes that pair's assignments of the
    /// property; without a pair it deletes the property (rejected
    /// while links still use it).
    GeneralLink {
        name: String,
        #[serde(default)]
        node_i: Option<NodeRef>,
        #[serde(default)]
        node_j: Option<NodeRef>,
        #[serde(default)]
        sdx: Option<f64>,
        #[serde(default)]
        sdy: Option<f64>,
        #[serde(default)]
        sdz: Option<f64>,
        #[serde(default)]
        srx: Option<f64>,
        #[serde(default)]
        sry: Option<f64>,
        #[serde(default)]
        srz: Option<f64>,
        #[serde(default)]
        dofs: Option<[bool; 6]>,
        #[serde(default)]
        ref_vec: Option<[f64; 3]>,
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        delete: Option<bool>,
    },
    /// B3a beam end release / semi-rigid fixity: per rotational DOF
    /// `[rx_i, ry_i, rz_i, rx_j, ry_j, rz_j]` set `"rigid"` /
    /// `"pin"` / `"spring"` (null = keep); spring stiffness in
    /// `stiffness_kn_m_rad` at the same index (kN·m/rad, required
    /// for `"spring"`).  Translational/warping releases unsupported.
    SetEndRelease {
        elements: Vec<ElemRef>,
        #[serde(default)]
        fixity: Option<[Option<String>; 6]>,
        #[serde(default)]
        stiffness_kn_m_rad: Option<[Option<f64>; 6]>,
    },
    /// B3b linear constraint: `u[slave_node, slave_dof] =
    /// Σ coeff·u[term]` (no constant term; DOFs `dx|dy|dz|rx|ry|rz`
    /// in node frames).  Without `id` creates a new constraint
    /// (rejected when the slave DOF is already constrained); with
    /// `id` replaces that constraint.  `delete: true` removes the
    /// constraint with `id`, or the one on the slave DOF.
    /// B3c plate end (edge) release: hinge selected edges of the
    /// given plates about their tangents.  `edges` is
    /// `[edge1, edge2, edge3, edge4]` (edge i: node i → node i+1 in
    /// element node order; triangles have edges 1–3), `true` =
    /// released, `false` = rigid, null = keep.  Weak-form corner
    /// hinge (partial): mid-edge normal moment need not vanish on
    /// coarse meshes; no edge springs.
    SetPlateRelease {
        plates: Vec<u32>,
        #[serde(default)]
        edges: Option<[Option<bool>; 4]>,
    },
    /// PZ panel-zone effects (partial): assign to elements.
    /// mode shear_spring (default, softening) | rigid_offset
    /// (stiffening) | combined (warning); end start|end|both;
    /// axis ry|rz; geom_mm [dc,tw,tcf,td,db,tfb]; g_mpa/fy_mpa;
    /// coefficients [ca,cr,cy,alpha] partial. delete clears.
    SetPanelZone {
        elements: Vec<u32>,
        #[serde(default)]
        mode: Option<String>,
        #[serde(default)]
        end: Option<String>,
        #[serde(default)]
        axis: Option<String>,
        #[serde(default)]
        geom_mm: Option<[f64; 6]>,
        #[serde(default)]
        g_mpa: Option<f64>,
        #[serde(default)]
        fy_mpa: Option<f64>,
        #[serde(default)]
        coefficients: Option<[f64; 4]>,
        #[serde(default)]
        delete: Option<bool>,
    },
    /// 0.18a R.C. slab bridge wizard (partial): generate or
    /// regenerate the ownership-marked slab into the model.
    /// Omitted fields keep the persisted wizard input (or wizard
    /// defaults).  Regeneration replaces only owned objects;
    /// manual edits to them refuse unless
    /// `confirm_discard_edits: true`.
    GenerateRcSlab {
        #[serde(default)]
        spans: Option<Vec<f64>>,
        #[serde(default)]
        width: Option<f64>,
        #[serde(default)]
        thickness: Option<f64>,
        #[serde(default)]
        pier_thickness: Option<f64>,
        #[serde(default)]
        sidl_kpa: Option<f64>,
        #[serde(default)]
        lane_count: Option<u32>,
        #[serde(default)]
        lane_width: Option<f64>,
        #[serde(default)]
        confirm_discard_edits: Option<bool>,
    },
    /// 0.18b R.C. frame/box wizard + deck overhang loads
    /// (partial): generate or regenerate the ownership-marked
    /// frame.  Overhang counts formwork + construction live +
    /// eccentric torsion only (wet deck in DL/SIDL); independent
    /// case excluded from combinations unless
    /// `include_overhang_in_combos: true`.
    GenerateRcFrameBox {
        #[serde(default)]
        spans: Option<Vec<f64>>,
        #[serde(default)]
        width: Option<f64>,
        #[serde(default)]
        beam_depth: Option<f64>,
        #[serde(default)]
        pier_height: Option<f64>,
        #[serde(default)]
        pier_thickness: Option<f64>,
        #[serde(default)]
        rigid_joint: Option<bool>,
        #[serde(default)]
        soil_spring_kn_m: Option<f64>,
        #[serde(default)]
        sidl_kn_m: Option<f64>,
        #[serde(default)]
        lane_count: Option<u32>,
        #[serde(default)]
        formwork_kn_m: Option<f64>,
        #[serde(default)]
        construction_live_kn_m: Option<f64>,
        #[serde(default)]
        overhang_eccentricity: Option<f64>,
        #[serde(default)]
        include_overhang_in_combos: Option<bool>,
        #[serde(default)]
        confirm_discard_edits: Option<bool>,
    },
    /// 0.19a prestressed composite bridge wizard (partial):
    /// precast prestressed T/I girders + cast-in-place deck,
    /// staged erection -> deck casting (wet deck counted once,
    /// bearer switch) -> composite effective -> SIDL.  Omitted
    /// fields keep the persisted wizard input (or defaults).
    GeneratePrestressedComposite {
        #[serde(default)]
        spans: Option<Vec<f64>>,
        #[serde(default)]
        girder_count: Option<u32>,
        #[serde(default)]
        girder_spacing: Option<f64>,
        #[serde(default)]
        girder_kind: Option<String>,
        #[serde(default)]
        girder_depth: Option<f64>,
        #[serde(default)]
        deck_thickness: Option<f64>,
        #[serde(default)]
        prestress_force_kn: Option<f64>,
        #[serde(default)]
        tendon_e_end: Option<f64>,
        #[serde(default)]
        tendon_e_mid: Option<f64>,
        #[serde(default)]
        wet_on_composite: Option<bool>,
        #[serde(default)]
        sidl_kn_m: Option<f64>,
        #[serde(default)]
        lane_count: Option<u32>,
        #[serde(default)]
        confirm_discard_edits: Option<bool>,
    },
    LinearConstraint {
        #[serde(default)]
        id: Option<u32>,
        #[serde(default)]
        slave_node: Option<NodeRef>,
        #[serde(default)]
        slave_dof: Option<String>,
        #[serde(default)]
        terms: Option<Vec<LinearConstraintTermIn>>,
        #[serde(default)]
        delete: Option<bool>,
    },
    /// Nodal load in the active load case (kN, kN·m, global axes).
    /// All-zero clears the load.
    NodalLoad {
        node: NodeRef,
        #[serde(default = "default_zero")]
        fx: f64,
        #[serde(default = "default_zero")]
        fy: f64,
        #[serde(default = "default_zero")]
        fz: f64,
        #[serde(default = "default_zero")]
        mx: f64,
        #[serde(default = "default_zero")]
        my: f64,
        #[serde(default = "default_zero")]
        mz: f64,
    },
    /// Uniform distributed load on a beam (kN/m, element local axes).
    /// All-zero clears the load.
    ElementLoad {
        element: ElemRef,
        #[serde(default = "default_zero")]
        qx: f64,
        #[serde(default = "default_zero")]
        qy: f64,
        #[serde(default = "default_zero")]
        qz: f64,
    },
    DeleteElements {
        #[serde(default)]
        elements: Vec<ElemRef>,
        /// Plate ids to delete as well.
        #[serde(default)]
        plates: Vec<u32>,
    },
    /// Scale every load of a case (default: the active case).
    ScaleLoads {
        factor: f64,
        #[serde(default)]
        case_id: Option<u32>,
    },
    /// L1 line beam load on many elements at once (kN/m): uniform
    /// (`q2` omitted = `q1`, full span when xi omitted) or
    /// trapezoidal; `dir` is `local_x|local_y|local_z|global_x|
    /// global_y|global_z` (default global_z); `projected` (Global
    /// subset) makes q per projected length.  Active case unless
    /// `case_id` given.
    LineLoad {
        elements: Vec<ElemRef>,
        #[serde(default)]
        dir: Option<String>,
        #[serde(default)]
        xi1: Option<f64>,
        #[serde(default)]
        xi2: Option<f64>,
        q1: f64,
        #[serde(default)]
        q2: Option<f64>,
        #[serde(default)]
        projected: Option<bool>,
        #[serde(default)]
        case_id: Option<u32>,
    },
    /// L1 self-weight switch + factor + direction of a load case
    /// (default: active case; defaults factor 1.0, direction -Z).
    SetSelfWeight {
        #[serde(default)]
        case_id: Option<u32>,
        #[serde(default)]
        enabled: Option<bool>,
        #[serde(default)]
        factor: Option<f64>,
        #[serde(default)]
        direction: Option<[f64; 3]>,
    },
    /// L2 solidify an Add combination into a new load case
    /// (combination by id or name; new case name defaults to
    /// "<combo>-case").  Envelope / ABS / SRSS and RS / moving /
    /// stage terms are rejected with an explanation.
    ComboToCase {
        #[serde(default)]
        combination_id: Option<u32>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        new_name: Option<String>,
    },
    /// L2 nodal temperature ΔT (K) on nodes (active case unless
    /// `case_id`); `delete` removes the records.  Partial
    /// averaging: member average of end values (undefined = 0),
    /// plate average of corner values (undefined = 0, membrane).
    NodalTemperature {
        nodes: Vec<u32>,
        #[serde(default)]
        dt: Option<f64>,
        #[serde(default)]
        case_id: Option<u32>,
        #[serde(default)]
        delete: Option<bool>,
    },
    /// Configure one analysis type (round 2).  `kind`: `linear` /
    /// `p_delta` / `buckling` / `modal` / `nonlinear` /
    /// `construction_stages`.  Only the fields relevant to the kind
    /// are applied; irrelevant fields are rejected, never ignored.
    /// Enabling modal/buckling/P-Δ writes the corresponding
    /// `AnalysisControl` entry (the main analysis run then includes
    /// it); disabling clears it.  Nonlinear fields edit
    /// `NonlinearSettings`; construction-stage fields edit the
    /// `CsControl` switches (stages themselves are defined in the GUI
    /// — partial).
    SetAnalysis {
        kind: String,
        #[serde(default)]
        enabled: Option<bool>,
        #[serde(default)]
        n_modes: Option<u32>,
        #[serde(default)]
        max_iterations: Option<u32>,
        #[serde(default)]
        tolerance: Option<f64>,
        /// Reference-load terms (buckling / P-Δ).
        #[serde(default)]
        terms: Option<Vec<ComboTermIn>>,
        /// Nonlinear control: `load` / `displacement` / `arc_length`.
        #[serde(default)]
        control: Option<String>,
        #[serde(default)]
        steps: Option<u32>,
        #[serde(default)]
        target_lambda: Option<f64>,
        #[serde(default)]
        target_disp_m: Option<f64>,
        #[serde(default)]
        pattern_case_id: Option<u32>,
        #[serde(default)]
        gravity_case_id: Option<u32>,
        #[serde(default)]
        control_node: Option<u32>,
        /// Nonlinear control direction: `x` / `y` / `z`.
        #[serde(default)]
        control_dir: Option<String>,
        /// Nonlinear stage carry-over mode.
        #[serde(default)]
        stage_mode: Option<bool>,
        /// NL named libraries (nonlinear only; each replaces the
        /// whole table when present).
        #[serde(default)]
        hinge_properties: Option<Vec<HingePropertyIn>>,
        #[serde(default)]
        hinge_assignments: Option<Vec<HingeAssignmentIn>>,
        #[serde(default)]
        inelastic_materials: Option<Vec<InelasticMaterialIn>>,
        /// Named set for the fibre section ("" = embedded).
        #[serde(default)]
        fibre_material_set: Option<String>,
        #[serde(default)]
        plastic_materials: Option<Vec<PlasticMaterialIn>>,
        /// 0.20b nonlinear history hardening (nonlinear only):
        /// `pm_mode`: `coupled` / `check` / `off`; reference fy
        /// (MPa), warn utilization, min capacity factor, energy
        /// residual warn ratio, bilinear hinge / fibre steel
        /// unloading degradation exponents [0, 2].
        #[serde(default)]
        pm_mode: Option<String>,
        #[serde(default)]
        pm_reference_fy_mpa: Option<f64>,
        #[serde(default)]
        pm_warn_ratio: Option<f64>,
        #[serde(default)]
        pm_min_factor: Option<f64>,
        #[serde(default)]
        energy_residual_threshold: Option<f64>,
        #[serde(default)]
        hysteresis_unload_alpha: Option<f64>,
        #[serde(default)]
        fibre_steel_unload_alpha: Option<f64>,
        /// Construction-stage time effects.
        #[serde(default)]
        creep: Option<bool>,
        #[serde(default)]
        shrinkage: Option<bool>,
        #[serde(default)]
        auto_steps: Option<u32>,
    },
    /// Create a load combination (round 2).
    CreateCombination {
        name: String,
        terms: Vec<ComboTermIn>,
        #[serde(default)]
        r#ref: Option<String>,
    },
    /// Rename and/or replace the terms of a combination, addressed by
    /// `combination_id` or exact `name` (round 2).
    ModifyCombination {
        #[serde(default)]
        combination_id: Option<u32>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        new_name: Option<String>,
        #[serde(default)]
        terms: Option<Vec<ComboTermIn>>,
    },
    /// Delete a combination by id or exact name (round 2).
    DeleteCombination {
        #[serde(default)]
        combination_id: Option<u32>,
        #[serde(default)]
        name: Option<String>,
    },
    /// Linear array of elements / plates / nodes (MODELING M2):
    /// `count` copies at k·(dx, dy, dz) metres.
    LinearArray {
        #[serde(default)]
        elements: Vec<ElemRef>,
        #[serde(default)]
        plates: Vec<u32>,
        #[serde(default)]
        nodes: Vec<NodeRef>,
        dx: f64,
        dy: f64,
        dz: f64,
        count: u32,
        #[serde(default)]
        copy_boundary: Option<bool>,
        #[serde(default)]
        copy_loads: Option<bool>,
    },
    /// Polar array about an axis (MODELING M2): `count` copies at
    /// k·`angle_deg` (step angle).
    PolarArray {
        #[serde(default)]
        elements: Vec<ElemRef>,
        #[serde(default)]
        plates: Vec<u32>,
        #[serde(default)]
        nodes: Vec<NodeRef>,
        /// Axis point [x, y, z] m (default origin).
        #[serde(default)]
        center: Option<[f64; 3]>,
        /// Axis direction [x, y, z] (default +Z).
        #[serde(default)]
        axis: Option<[f64; 3]>,
        angle_deg: f64,
        count: u32,
        #[serde(default)]
        copy_boundary: Option<bool>,
        #[serde(default)]
        copy_loads: Option<bool>,
    },
    /// Mirror elements / plates / nodes in an XY / XZ / YZ plane at
    /// `offset` m along its normal (MODELING M2).  `keep_original`
    /// defaults to true (copy); false moves.
    MirrorSelection {
        #[serde(default)]
        elements: Vec<ElemRef>,
        #[serde(default)]
        plates: Vec<u32>,
        #[serde(default)]
        nodes: Vec<NodeRef>,
        plane: String,
        #[serde(default)]
        offset: Option<f64>,
        #[serde(default)]
        keep_original: Option<bool>,
        #[serde(default)]
        copy_boundary: Option<bool>,
        #[serde(default)]
        copy_loads: Option<bool>,
    },
    /// Move a grid line (MODELING M3 parametric drive): nodes within
    /// `tolerance_m` (default 0.001) of the old position translate by
    /// the same Δ unless `move_nodes` is false.  Addressed by
    /// `grid_id` or exact `label`.  Radial grids are not driven.
    MoveGrid {
        #[serde(default)]
        grid_id: Option<u32>,
        #[serde(default)]
        label: Option<String>,
        position_m: f64,
        #[serde(default)]
        move_nodes: Option<bool>,
        #[serde(default)]
        tolerance_m: Option<f64>,
    },
    /// Set a storey height (MODELING M3): `mode` is `this_and_above`
    /// (default; floor + everything above translates) or `floor_only`.
    /// Addressed by `storey_id` or exact `name`.
    SetStoreyHeight {
        #[serde(default)]
        storey_id: Option<u32>,
        #[serde(default)]
        name: Option<String>,
        height_m: f64,
        #[serde(default)]
        mode: Option<String>,
    },
    /// Batch-copy a storey upward (MODELING M3): one new storey per
    /// entry of `heights_m`, chained.  Addressed by `storey_id` or
    /// exact `name`.
    CopyStoreys {
        #[serde(default)]
        storey_id: Option<u32>,
        #[serde(default)]
        name: Option<String>,
        heights_m: Vec<f64>,
    },
    /// Batch-import a nodes/elements table (MODELING M4b item ⑥):
    /// CSV/TSV text through the same validation as the table-import
    /// dialog.  DXF/IFC file import is deliberately NOT exposed to
    /// the AI (paths and units need a human confirmation).
    ImportTable {
        /// `nodes` or `elements`.
        template: String,
        /// CSV/TSV text (header row optional, delimiter auto).
        text: String,
        /// Length-unit scale to metres (default 1; 0.001 = mm).
        #[serde(default)]
        unit_scale: Option<f64>,
        /// `abort` (default: any error row rejects the batch) or
        /// `skip` (import valid rows, report the rest).
        #[serde(default)]
        on_error: Option<String>,
    },
    /// Import MGT/MCT text (X1b): whole-model text through the same
    /// importer as the GUI (incl. `*APUS-*` boundary extension
    /// sections and FRAME-RLS spring values, partial).  Text only —
    /// no file path is ever accepted.  `mode` defaults to `merge`
    /// (renumbered append, boundary data merges for real);
    /// `replace` must be explicit and discards the current model.
    /// Preview-confirm + one undo, like every mutation.
    ImportMgt {
        /// MGT/MCT text.
        text: String,
        /// `merge` (default) or `replace`.
        #[serde(default)]
        mode: Option<String>,
    },
    /// Export summary query (X1b, auto-run): section/record counts,
    /// byte size and the per-class not-carried warnings of an MGT
    /// export.  Summary only — never the file text, never a file
    /// write (saving stays a GUI action).
    ExportMgt {},
    /// MIDAS JSON (DBG) export summary query (EXT2, auto-run):
    /// key/record counts, byte size and the per-class not-carried
    /// warnings of a MIDAS JSON export.  Summary only — never the
    /// file text, never a file write; partial (Civil NX opening
    /// unverified) is relayed in the answer.
    ExportMidasJson {},
    /// Save current results to the same-stem `.aps` beside the
    /// model file (EXT1, preview-confirm; no path is accepted —
    /// the file is always the model's own result file, stale
    /// results are refused by the GUI handler).
    SaveResults {},
    /// Load results from the same-stem `.aps` (EXT1,
    /// preview-confirm; the model-fingerprint check refuses a
    /// file that does not belong to the current model).
    LoadResults {},
    /// Create a structure group (round 3; construction stages
    /// activate groups by name).  Elements by id or batch `ref`.
    CreateStructureGroup {
        name: String,
        elements: Vec<ElemRef>,
    },
    /// Create a boundary group (round 3): nodes by id or `ref`.
    CreateBoundaryGroup {
        name: String,
        nodes: Vec<NodeRef>,
    },
    /// Create a load group (round 3) from load-case ids.
    CreateLoadGroup {
        name: String,
        case_ids: Vec<u32>,
    },
    /// V1a Change Boundary / Load Group: batch-reassign nodes
    /// (`kind: "boundary"`, `nodes`) or load cases
    /// (`kind: "load"`, `case_ids`) into the existing target
    /// group.  Default exclusive move (removed from every other
    /// same-kind group first); `add_only: true` keeps other
    /// memberships.  The preview lists construction stages
    /// referencing affected groups and post-move group counts;
    /// preview-confirm + one undo like every mutation.  Shrink /
    /// Transparency / Select Volume are view/selection operations
    /// and deliberately have no AI command.
    ChangeGroup {
        kind: String,
        target: String,
        #[serde(default)]
        nodes: Vec<NodeRef>,
        #[serde(default)]
        case_ids: Vec<u32>,
        #[serde(default)]
        add_only: Option<bool>,
    },
    /// Create a construction stage (round 3; previously GUI-only).
    /// Groups are referenced by name and must already exist (create
    /// them earlier in the batch); the whole construction data is
    /// validated before anything applies.
    CreateStage {
        name: String,
        duration_days: f64,
        #[serde(default)]
        elements_on: Vec<StageActivationIn>,
        #[serde(default)]
        elements_off: Vec<String>,
        #[serde(default)]
        boundaries_on: Vec<String>,
        #[serde(default)]
        boundaries_off: Vec<String>,
        #[serde(default)]
        loads_on: Vec<String>,
        #[serde(default)]
        loads_off: Vec<String>,
        #[serde(default)]
        extra_steps_days: Vec<f64>,
    },
    /// Delete a construction stage by exact name (round 3).
    DeleteStage {
        name: String,
    },
    /// Configure free-mesh / adaptive settings (round 3).  Stored
    /// with the project views exactly like the Auto-Mesh dialog
    /// (preview-confirmed; not in the undo stack — partial).
    /// Omitted fields keep the current values; the batch preview
    /// shows the resulting settings.  `reset` restores defaults
    /// first.
    SetMesh {
        #[serde(default)]
        target_size_m: Option<f64>,
        #[serde(default)]
        min_angle_deg: Option<f64>,
        #[serde(default)]
        max_nodes: Option<u32>,
        #[serde(default)]
        smooth_iterations: Option<u32>,
        #[serde(default)]
        adaptive_fraction: Option<f64>,
        #[serde(default)]
        reset: Option<bool>,
    },
    /// Generate a mesh (round 3): `area` = structured quad/triangle
    /// mesh between 4 corner nodes; `free` = free triangular mesh
    /// of a planar polygon (working plane `xy`/`xz`/`yz` at
    /// `offset_m`); `box` = structured hex mesh of a box volume.
    /// Fields irrelevant to the kind are rejected.  Generation runs
    /// on the batch clone, so the preview counts are the real
    /// outcome and the whole batch stays atomic / one undo step.
    GenerateMesh {
        kind: String,
        #[serde(default)]
        corners: Option<Vec<NodeRef>>,
        #[serde(default)]
        nx: Option<u32>,
        #[serde(default)]
        ny: Option<u32>,
        #[serde(default)]
        polygon: Option<Vec<[f64; 2]>>,
        #[serde(default)]
        holes: Option<Vec<Vec<[f64; 2]>>>,
        #[serde(default)]
        plane: Option<String>,
        #[serde(default)]
        offset_m: Option<f64>,
        #[serde(default)]
        target_size_m: Option<f64>,
        #[serde(default)]
        min_angle_deg: Option<f64>,
        #[serde(default)]
        max_nodes: Option<u32>,
        #[serde(default)]
        origin: Option<[f64; 3]>,
        #[serde(default)]
        size_m: Option<[f64; 3]>,
        #[serde(default)]
        divisions: Option<[u32; 3]>,
        #[serde(default)]
        thickness_m: Option<f64>,
        #[serde(default)]
        triangles: Option<bool>,
        #[serde(default)]
        material_id: Option<u32>,
    },
    /// Configure a design check (round 3): combination selection
    /// per role and coefficient overrides by key (the same keys as
    /// the GUI coefficient grid; unknown keys are rejected, never
    /// ignored).  `reset_coefficients` restores code defaults
    /// first.  The design data is validated before applying.
    SetDesign {
        kind: String,
        #[serde(default)]
        combos_uls: Option<Vec<u32>>,
        #[serde(default)]
        combos_sls: Option<Vec<u32>>,
        #[serde(default)]
        combos_quasi: Option<Vec<u32>>,
        #[serde(default)]
        coefficients: Option<std::collections::BTreeMap<String, f64>>,
        #[serde(default)]
        reset_coefficients: Option<bool>,
    },
    /// Run a design check (round 3, auto-run like `run_analysis`):
    /// starts the same background job as the design dialog.
    RunDesign {
        kind: String,
    },
    /// Query design results (round 3, auto-run): ratios for one
    /// check kind (or all), highest first, NG marked.
    QueryDesign {
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        ids: Option<Vec<u32>>,
        #[serde(default)]
        top_n: Option<usize>,
    },
    /// Instantiate a parametric template (round 3): `frame`
    /// （框架）, `continuous_bridge` （连续梁桥）, `truss` （桁架） or
    /// `bent` （排架）.  Fields irrelevant to the template are
    /// rejected; parameters are range-validated; preview-confirm,
    /// one undo step.  `replace` clears existing geometry first
    /// (the preview says so in plain words).
    CreateTemplate {
        template: String,
        #[serde(default)]
        origin: Option<[f64; 3]>,
        #[serde(default)]
        replace: Option<bool>,
        #[serde(default)]
        section_id: Option<u32>,
        #[serde(default)]
        material_id: Option<u32>,
        #[serde(default)]
        x_bays_m: Option<Vec<f64>>,
        #[serde(default)]
        storeys_m: Option<Vec<f64>>,
        #[serde(default)]
        y_bays_m: Option<Vec<f64>>,
        #[serde(default)]
        spans_m: Option<Vec<f64>>,
        #[serde(default)]
        pier_height_m: Option<f64>,
        #[serde(default)]
        divisions_per_span: Option<u32>,
        #[serde(default)]
        span_m: Option<f64>,
        #[serde(default)]
        height_m: Option<f64>,
        #[serde(default)]
        panels: Option<u32>,
        #[serde(default)]
        truss_kind: Option<String>,
        #[serde(default)]
        spacing_m: Option<f64>,
        #[serde(default)]
        frames: Option<u32>,
        #[serde(default)]
        base: Option<String>,
    },
    RunAnalysis {
        /// `static` (default, full main analysis) / `nonlinear`
        /// (material/contact nonlinear job) / `pushover` /
        /// `time_history` (TH1a: saved time-history settings,
        /// ground + dynamic nodal loads).  Construction stages run
        /// inside the main analysis when stages are defined.
        #[serde(default)]
        kind: Option<String>,
    },
    QueryResults {
        /// `displacements` / `reactions` / `forces` / `design_ratios`.
        kind: String,
        #[serde(default)]
        ids: Option<Vec<u32>>,
        #[serde(default)]
        top_n: Option<usize>,
    },
    ModelSummary {},
    /// Create a section definition (T1): hand shape in mm, or a
    /// library designation (`family` + `designation`).  The new id
    /// is reported in the preview line / model summary.
    CreateSection {
        name: String,
        /// `i` / `box` / `channel` / `angle` / `tee` / `pipe` /
        /// `rect` / `circle` / `db`.
        shape: String,
        #[serde(default)]
        h_mm: Option<f64>,
        #[serde(default)]
        b_mm: Option<f64>,
        #[serde(default)]
        tw_mm: Option<f64>,
        #[serde(default)]
        tf_mm: Option<f64>,
        #[serde(default)]
        d_mm: Option<f64>,
        #[serde(default)]
        t_mm: Option<f64>,
        /// Library family label key: `gb_h` / `gb_i` / `gb_channel` /
        /// `gb_angle` / `en_i` / `uk_i` / `en_channel` / `angle`.
        #[serde(default)]
        family: Option<String>,
        #[serde(default)]
        designation: Option<String>,
    },
    /// Create a material definition (T1): from the material database
    /// (`standard` + `grade`) or user values (`e_gpa` …).
    CreateMaterial {
        name: String,
        #[serde(default)]
        standard: Option<String>,
        #[serde(default)]
        grade: Option<String>,
        #[serde(default)]
        e_gpa: Option<f64>,
        #[serde(default)]
        nu: Option<f64>,
        #[serde(default)]
        density_kg_m3: Option<f64>,
        #[serde(default)]
        alpha_per_k: Option<f64>,
        #[serde(default)]
        strength_mpa: Option<f64>,
    },
    /// Structural toolbox check (T1/T2, auto-run query): standalone
    /// steel GB 50017 / RC GB 50010 section check in mm / kN / kN·m,
    /// independent of the model.  Omitted fields take the toolbox
    /// dialog defaults; the answer is the clause-referenced report.
    ToolboxCheck {
        /// `steel` or `rc`.
        system: String,
        #[serde(default)]
        shape: Option<String>,
        #[serde(default)]
        h_mm: Option<f64>,
        #[serde(default)]
        b_mm: Option<f64>,
        #[serde(default)]
        tw_mm: Option<f64>,
        #[serde(default)]
        tf_mm: Option<f64>,
        #[serde(default)]
        bf_top_mm: Option<f64>,
        #[serde(default)]
        hf_top_mm: Option<f64>,
        #[serde(default)]
        bf_bot_mm: Option<f64>,
        #[serde(default)]
        hf_bot_mm: Option<f64>,
        #[serde(default)]
        a_mm2: Option<f64>,
        #[serde(default)]
        ix_mm4: Option<f64>,
        #[serde(default)]
        iy_mm4: Option<f64>,
        #[serde(default)]
        wx_mm3: Option<f64>,
        #[serde(default)]
        wy_mm3: Option<f64>,
        #[serde(default)]
        grade: Option<String>,
        #[serde(default)]
        concrete: Option<String>,
        #[serde(default)]
        rebar: Option<String>,
        #[serde(default)]
        as_bot_mm2: Option<f64>,
        #[serde(default)]
        as_top_mm2: Option<f64>,
        #[serde(default)]
        av_s: Option<f64>,
        #[serde(default)]
        cover_mm: Option<f64>,
        #[serde(default)]
        bar_dia_mm: Option<f64>,
        #[serde(default)]
        l0x_mm: Option<f64>,
        #[serde(default)]
        l0y_mm: Option<f64>,
        #[serde(default)]
        l1_mm: Option<f64>,
        #[serde(default)]
        length_mm: Option<f64>,
        #[serde(default)]
        n_kn: Option<f64>,
        #[serde(default)]
        mx_knm: Option<f64>,
        #[serde(default)]
        my_knm: Option<f64>,
        #[serde(default)]
        m_knm: Option<f64>,
        #[serde(default)]
        v_kn: Option<f64>,
        #[serde(default)]
        nq_kn: Option<f64>,
        #[serde(default)]
        mq_knm: Option<f64>,
        #[serde(default)]
        mk_knm: Option<f64>,
        #[serde(default)]
        defl_den: Option<f64>,
        #[serde(default)]
        t_knm: Option<f64>,
        #[serde(default)]
        j_mm4: Option<f64>,
        #[serde(default)]
        steel_local_f_kn: Option<f64>,
        #[serde(default)]
        steel_local_a_mm: Option<f64>,
        #[serde(default)]
        steel_local_hy_mm: Option<f64>,
        #[serde(default)]
        steel_local_hr_mm: Option<f64>,
        #[serde(default)]
        astl_mm2: Option<f64>,
        #[serde(default)]
        ast1_s: Option<f64>,
        #[serde(default)]
        punch_fl_kn: Option<f64>,
        #[serde(default)]
        punch_cx_mm: Option<f64>,
        #[serde(default)]
        punch_cy_mm: Option<f64>,
        #[serde(default)]
        punch_h_mm: Option<f64>,
        #[serde(default)]
        punch_h0_mm: Option<f64>,
        #[serde(default)]
        punch_asv_mm2: Option<f64>,
        #[serde(default)]
        punch_m_knm: Option<f64>,
        #[serde(default)]
        local_fl_kn: Option<f64>,
        #[serde(default)]
        local_al_mm2: Option<f64>,
        #[serde(default)]
        local_aln_mm2: Option<f64>,
        #[serde(default)]
        local_ab_mm2: Option<f64>,
        #[serde(default)]
        local_acor_mm2: Option<f64>,
        #[serde(default)]
        local_rho_v: Option<f64>,
        #[serde(default)]
        local_fy_mpa: Option<f64>,
        /// Punching column position: interior/edge/corner.
        #[serde(default)]
        punch_pos: Option<String>,
    },
    /// TH1a time function: define or update by name (preview-
    /// confirm).  `unit`: `dimensionless` (default, load scale) /
    /// `g` / `mps2` (ground acceleration); `outside`: `zero`
    /// (default) / `hold`; `points`: `[[t, value], ...]` strictly
    /// increasing t.  `delete: true` removes it — rejected while a
    /// dynamic load or the ground selection references it.
    TimeFunction {
        name: String,
        #[serde(default)]
        unit: Option<String>,
        #[serde(default)]
        outside: Option<String>,
        #[serde(default)]
        points: Option<Vec<[f64; 2]>>,
        #[serde(default)]
        delete: Option<bool>,
    },
    /// TH1a dynamic nodal load (preview-confirm): amplitude
    /// components in kN / kN·m (global axes) × `factor` × the named
    /// dimensionless time function.  Without `id` a new load is
    /// created; with `id` the existing load is updated;
    /// `delete: true` with `id` removes it.
    DynamicNodalLoad {
        #[serde(default)]
        id: Option<u32>,
        #[serde(default)]
        node: Option<NodeRef>,
        #[serde(default)]
        function: Option<String>,
        #[serde(default)]
        factor: Option<f64>,
        #[serde(default)]
        fx: Option<f64>,
        #[serde(default)]
        fy: Option<f64>,
        #[serde(default)]
        fz: Option<f64>,
        #[serde(default)]
        mx: Option<f64>,
        #[serde(default)]
        my: Option<f64>,
        #[serde(default)]
        mz: Option<f64>,
        #[serde(default)]
        enabled: Option<bool>,
        /// TH2b arrival time (s, ≥ 0): exactly zero before it.
        #[serde(default)]
        arrival: Option<f64>,
        /// TH2b harmonic phase (degrees, ground reference 0).
        #[serde(default)]
        phase_deg: Option<f64>,
        #[serde(default)]
        delete: Option<bool>,
    },
    /// TH1b time varying static load (preview-confirm): a whole
    /// static load case (by `case_id` or `case` name) × `factor`
    /// × the named dimensionless time function; the function is
    /// the total load history from the zero initial state.
    /// Without `id` a new load is created; with `id` updated;
    /// `delete: true` with `id` removes it.
    TimeVaryingStaticLoad {
        #[serde(default)]
        id: Option<u32>,
        #[serde(default)]
        case_id: Option<u32>,
        #[serde(default)]
        case: Option<String>,
        #[serde(default)]
        function: Option<String>,
        #[serde(default)]
        factor: Option<f64>,
        #[serde(default)]
        enabled: Option<bool>,
        /// TH2b arrival time (s, ≥ 0): exactly zero before it.
        #[serde(default)]
        arrival: Option<f64>,
        #[serde(default)]
        delete: Option<bool>,
    },
    /// TH1b/TH2a result function (preview-confirm): named channel
    /// of the last time-history run.  `channel`:
    /// disp|vel|accel_rel|accel_abs|base_shear|member_force|
    /// reaction|general_link_force (force channels are recorded
    /// at run time for channels defined before the run);
    /// `dir`: dx|dy|dz|rx|ry|rz, or n|vy|vz|t|my|mz for
    /// member_force, fx|fy|fz|mx|my|mz for reaction/link;
    /// `member`: element id (member_force) or general-link id;
    /// `end`: i|j.  Define/update by name; delete rejected while
    /// a concurrent group references it.
    ResultFunction {
        name: String,
        #[serde(default)]
        channel: Option<String>,
        #[serde(default)]
        node: Option<NodeRef>,
        #[serde(default)]
        dir: Option<String>,
        #[serde(default)]
        member: Option<u32>,
        #[serde(default)]
        end: Option<String>,
        #[serde(default)]
        delete: Option<bool>,
    },
    /// TH1b concurrent result group (preview-confirm): governing
    /// result function (by name) + member result functions (by
    /// name); concurrent values are read at the governing peak
    /// instant.  Define/update by name.
    ConcurrentResultGroup {
        name: String,
        #[serde(default)]
        governing: Option<String>,
        #[serde(default)]
        members: Option<Vec<String>>,
        #[serde(default)]
        delete: Option<bool>,
    },
    /// W1 V2 surface: per-structure-group member alpha
    /// (preview-confirm; view state, not in the undo stack).
    /// `alpha` 0.1–1.0; `clear: true` removes the group entry
    /// (back to the global member alpha).  Members only (partial).
    SetGroupAlpha {
        group: String,
        #[serde(default)]
        alpha: Option<f64>,
        #[serde(default)]
        clear: Option<bool>,
    },
    /// W1 V2 surface: solid isosurface display (preview-confirm;
    /// project-view state).  `level` in the contour quantity's SI
    /// units; omit for the legend midpoint; `clear_level: true`
    /// returns to the midpoint.  `alpha` 0.1–1.0.
    SetIsosurface {
        #[serde(default)]
        enabled: Option<bool>,
        #[serde(default)]
        level: Option<f64>,
        #[serde(default)]
        clear_level: Option<bool>,
        #[serde(default)]
        alpha: Option<f64>,
    },
    /// W1 V2 surface: named plane (preview-confirm; project-view
    /// state).  Define/update by name with `origin` + `x_axis` +
    /// `y_axis` (m, global); `delete: true` removes it.  Drawing
    /// on arbitrary planes is partial (axis-aligned only).
    NamedPlane {
        name: String,
        #[serde(default)]
        origin: Option<[f64; 3]>,
        #[serde(default)]
        x_axis: Option<[f64; 3]>,
        #[serde(default)]
        y_axis: Option<[f64; 3]>,
        #[serde(default)]
        delete: Option<bool>,
    },
    /// GD group damping (preview-confirm): enable/disable, kind
    /// ("strain_energy" | "mass_stiffness"), per-group entries
    /// (replace the whole entry list when given), base values, or
    /// `clear: true` resets to disabled defaults.  When enabled it
    /// replaces uniform ζ / Rayleigh (mutual exclusion).
    SetGroupDamping {
        #[serde(default)]
        enabled: Option<bool>,
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        entries: Option<Vec<AiGroupDampingEntry>>,
        #[serde(default)]
        base_zeta: Option<f64>,
        #[serde(default)]
        base_alpha: Option<f64>,
        #[serde(default)]
        base_beta: Option<f64>,
        #[serde(default)]
        clear: Option<bool>,
    },
    /// MVa surface lane definition (preview-confirm).
    SurfaceLane {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        plates: Option<Vec<u32>>,
        #[serde(default)]
        heading_deg: Option<f64>,
        #[serde(default)]
        offset: Option<f64>,
        #[serde(default)]
        width: Option<f64>,
        /// `forward` / `backward` / `both`.
        #[serde(default)]
        direction: Option<String>,
        #[serde(default)]
        distribution_width: Option<f64>,
        #[serde(default)]
        delete: Option<bool>,
    },
    /// MVa selected influence-surface channels, replaces the list
    /// (preview-confirm).  `clear: true` empties it.
    SurfaceChannels {
        #[serde(default)]
        channels: Option<Vec<AiSurfaceChannel>>,
        #[serde(default)]
        clear: Option<bool>,
    },
    /// MVa user surface load vehicle (preview-confirm).
    UserSurfaceLoad {
        #[serde(default)]
        name: Option<String>,
        q_kn_m2: f64,
        p_kn: f64,
        #[serde(default)]
        wheel_track: Option<f64>,
    },
    /// MVb vehicle class definition (preview-confirm, partial).
    VehicleClass {
        #[serde(default)]
        name: Option<String>,
        /// `envelope` (default) / `weighted_sum`.
        #[serde(default)]
        mode: Option<String>,
        #[serde(default)]
        entries: Option<Vec<AiVehicleClassEntry>>,
        #[serde(default)]
        delete: Option<bool>,
    },
    /// MVb lane support definition (preview-confirm, partial
    /// coefficients GUI-editable).
    LaneSupport {
        #[serde(default)]
        name: Option<String>,
        /// Traffic line lane name.
        #[serde(default)]
        lane: Option<String>,
        #[serde(default)]
        node: Option<u32>,
        /// `negative_moment` (default) / `all_forces` / `reaction`.
        #[serde(default)]
        scope: Option<String>,
        #[serde(default)]
        width: Option<f64>,
        #[serde(default)]
        span_ref: Option<f64>,
        #[serde(default)]
        coefficient: Option<f64>,
        #[serde(default)]
        min_factor: Option<f64>,
        #[serde(default)]
        apply: Option<bool>,
        #[serde(default)]
        delete: Option<bool>,
    },
    /// MVb reaction-by-position definition (preview-confirm).
    ReactionPosition {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        lane: Option<String>,
        #[serde(default)]
        node: Option<u32>,
        #[serde(default)]
        angle_deg: Option<f64>,
        #[serde(default)]
        use_lane_heading: Option<bool>,
        #[serde(default)]
        delete: Option<bool>,
    },
    /// MVb entry-level moving-load optimization scan (auto-run,
    /// read-only, partial): critical value per loaded-lane count.
    QueryMovingOptimization {
        /// Moving load case name.
        case: String,
        #[serde(default)]
        maximize: Option<bool>,
        /// Line cases: `reaction` / `displacement` / `member_force`.
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        id: Option<u32>,
        #[serde(default)]
        component: Option<u8>,
        /// Surface cases: selected channel index.
        #[serde(default)]
        channel: Option<usize>,
    },
    /// IFa geometric initial forces (preview-confirm): per-member
    /// axial N0 (tension +, kN) entering geometric stiffness only,
    /// mode + control factors/selectors, or `clear: true` resets.
    /// `geometric` replaces the whole geometric table when given.
    /// Equilibrium (eigenstress) semantics are IFb — setting that
    /// mode freezes the geometric table, it does not activate it.
    SetInitialForces {
        #[serde(default)]
        mode: Option<String>,
        #[serde(default)]
        geometric: Option<Vec<AiInitialForceEntry>>,
        #[serde(default)]
        global_factor: Option<f64>,
        #[serde(default)]
        p_delta_coupling: Option<String>,
        #[serde(default)]
        p_delta_factor: Option<f64>,
        #[serde(default)]
        buckling: Option<String>,
        #[serde(default)]
        buckling_factor: Option<f64>,
        #[serde(default)]
        modal_stress_stiffening: Option<bool>,
        #[serde(default)]
        modal_factor: Option<f64>,
        #[serde(default)]
        element: Option<Vec<AiElementInitialForceEntry>>,
        #[serde(default)]
        balance_force_tol: Option<f64>,
        #[serde(default)]
        balance_moment_tol: Option<f64>,
        #[serde(default)]
        equilibrium_modal_stiffening: Option<bool>,
        #[serde(default)]
        load_contribution: Option<Vec<AiLoadContributionEntry>>,
        #[serde(default)]
        clear: Option<bool>,
    },
    /// IFa initial-force state query (auto-run, read-only):
    /// coverage, effective paths and warnings.
    QueryInitialForces {},
    /// CSa CS/PS data (preview-confirm): composite-section
    /// definitions (recorded only, CSb solver), time-load age
    /// offsets, boundary-change sets/assignments and
    /// external-type pretension markers.  Each given table
    /// replaces that class whole; `clear: true` resets first.
    SetCsPs {
        #[serde(default)]
        composite_sections: Option<Vec<AiCompositeEntry>>,
        #[serde(default)]
        time_loads: Option<Vec<AiTimeLoadEntry>>,
        #[serde(default)]
        boundary_changes: Option<Vec<AiBoundaryChangeEntry>>,
        #[serde(default)]
        boundary_assignments: Option<Vec<AiBoundaryAssignmentEntry>>,
        #[serde(default)]
        external_cases: Option<Vec<AiExternalCaseEntry>>,
        #[serde(default)]
        prestress_beam_loads: Option<Vec<AiPrestressBeamEntry>>,
        #[serde(default)]
        tendon_locations: Option<Vec<AiTendonLocationEntry>>,
        #[serde(default)]
        pre_composite_sections: Option<Vec<AiPreCompositeEntry>>,
        #[serde(default)]
        clear: Option<bool>,
    },
    /// CSa CS/PS state query (auto-run, read-only).
    QueryCsPs {},
    /// 0.18c suggestion-level optimal design report (auto-run,
    /// read-only, NO write-back).  Optional setting overrides are
    /// used for this report only and never saved to the model.
    QueryOptimalDesign {
        #[serde(default)]
        target_ratio: Option<f64>,
        #[serde(default)]
        sensitivity_delta: Option<f64>,
        #[serde(default)]
        exponent: Option<f64>,
    },
    /// Result sanity summary (PP4b, auto-run, read-only): equilibrium
    /// balance + magnitude outliers + adjacency jumps of the current
    /// result.  No paths / external data are accepted.
    QuerySanity {
        #[serde(default)]
        top_n: Option<usize>,
    },
}

impl AiCommand {
    /// Whether the command changes the model (needs preview-confirm).
    pub fn is_mutating(&self) -> bool {
        !matches!(
            self,
            AiCommand::RunAnalysis { .. }
                | AiCommand::QueryResults { .. }
                | AiCommand::ModelSummary {}
                | AiCommand::RunDesign { .. }
                | AiCommand::QueryDesign { .. }
                | AiCommand::QuerySanity { .. }
                | AiCommand::QueryMovingOptimization { .. }
                | AiCommand::QueryInitialForces {}
                | AiCommand::QueryCsPs {}
                | AiCommand::QueryOptimalDesign { .. }
                | AiCommand::ToolboxCheck { .. }
                | AiCommand::ExportMgt {}
                | AiCommand::ExportMidasJson {}
        )
    }
    pub fn op_name(&self) -> &'static str {
        match self {
            AiCommand::CreateNode { .. } => "create_node",
            AiCommand::CreateBeam { .. } => "create_beam",
            AiCommand::CreatePlate { .. } => "create_plate",
            AiCommand::AssignSection { .. } => "assign_section",
            AiCommand::AssignMaterial { .. } => "assign_material",
            AiCommand::ModifyElements { .. } => "modify_elements",
            AiCommand::SetBoundary { .. } => "set_boundary",
            AiCommand::SurfaceSpring { .. } => "surface_spring",
            AiCommand::SoilSpring { .. } => "soil_spring",
            AiCommand::SetSpring { .. } => "set_spring",
            AiCommand::ElasticLink { .. } => "elastic_link",
            AiCommand::GeneralLink { .. } => "general_link",
            AiCommand::SetEndRelease { .. } => "set_end_release",
            AiCommand::LinearConstraint { .. } => "linear_constraint",
            AiCommand::SetPlateRelease { .. } => "set_plate_release",
            AiCommand::SetPanelZone { .. } => "set_panel_zone",
            AiCommand::GenerateRcSlab { .. } => "generate_rc_slab",
            AiCommand::GenerateRcFrameBox { .. } => "generate_rc_frame_box",
            AiCommand::GeneratePrestressedComposite { .. } => "generate_prestressed_composite",
            AiCommand::NodalLoad { .. } => "nodal_load",
            AiCommand::ElementLoad { .. } => "element_load",
            AiCommand::DeleteElements { .. } => "delete_elements",
            AiCommand::ScaleLoads { .. } => "scale_loads",
            AiCommand::LineLoad { .. } => "line_load",
            AiCommand::SetSelfWeight { .. } => "set_self_weight",
            AiCommand::ComboToCase { .. } => "combo_to_case",
            AiCommand::NodalTemperature { .. } => "nodal_temperature",
            AiCommand::SetAnalysis { .. } => "set_analysis",
            AiCommand::CreateCombination { .. } => "create_combination",
            AiCommand::ModifyCombination { .. } => "modify_combination",
            AiCommand::DeleteCombination { .. } => "delete_combination",
            AiCommand::LinearArray { .. } => "linear_array",
            AiCommand::PolarArray { .. } => "polar_array",
            AiCommand::MirrorSelection { .. } => "mirror_selection",
            AiCommand::MoveGrid { .. } => "move_grid",
            AiCommand::SetStoreyHeight { .. } => "set_storey_height",
            AiCommand::CopyStoreys { .. } => "copy_storeys",
            AiCommand::ImportTable { .. } => "import_table",
            AiCommand::ImportMgt { .. } => "import_mgt",
            AiCommand::ExportMgt {} => "export_mgt",
            AiCommand::ExportMidasJson {} => "export_midas_json",
            AiCommand::SaveResults {} => "save_results",
            AiCommand::LoadResults {} => "load_results",
            AiCommand::CreateStructureGroup { .. } => "create_structure_group",
            AiCommand::CreateBoundaryGroup { .. } => "create_boundary_group",
            AiCommand::CreateLoadGroup { .. } => "create_load_group",
            AiCommand::ChangeGroup { .. } => "change_group",
            AiCommand::CreateStage { .. } => "create_stage",
            AiCommand::DeleteStage { .. } => "delete_stage",
            AiCommand::SetMesh { .. } => "set_mesh",
            AiCommand::GenerateMesh { .. } => "generate_mesh",
            AiCommand::SetDesign { .. } => "set_design",
            AiCommand::RunDesign { .. } => "run_design",
            AiCommand::QueryDesign { .. } => "query_design",
            AiCommand::CreateTemplate { .. } => "create_template",
            AiCommand::RunAnalysis { .. } => "run_analysis",
            AiCommand::QueryResults { .. } => "query_results",
            AiCommand::ModelSummary {} => "model_summary",
            AiCommand::QuerySanity { .. } => "query_sanity",
            AiCommand::CreateSection { .. } => "create_section",
            AiCommand::CreateMaterial { .. } => "create_material",
            AiCommand::ToolboxCheck { .. } => "toolbox_check",
            AiCommand::TimeFunction { .. } => "time_function",
            AiCommand::DynamicNodalLoad { .. } => "dynamic_nodal_load",
            AiCommand::TimeVaryingStaticLoad { .. } => "time_varying_static_load",
            AiCommand::ResultFunction { .. } => "result_function",
            AiCommand::ConcurrentResultGroup { .. } => "concurrent_result_group",
            AiCommand::SetGroupAlpha { .. } => "set_group_alpha",
            AiCommand::SetIsosurface { .. } => "set_isosurface",
            AiCommand::NamedPlane { .. } => "named_plane",
            AiCommand::SetGroupDamping { .. } => "set_group_damping",
            AiCommand::SurfaceLane { .. } => "surface_lane",
            AiCommand::SurfaceChannels { .. } => "surface_channels",
            AiCommand::UserSurfaceLoad { .. } => "user_surface_load",
            AiCommand::VehicleClass { .. } => "vehicle_class",
            AiCommand::LaneSupport { .. } => "lane_support",
            AiCommand::ReactionPosition { .. } => "reaction_position",
            AiCommand::QueryMovingOptimization { .. } => "query_moving_optimization",
            AiCommand::SetInitialForces { .. } => "set_initial_forces",
            AiCommand::QueryInitialForces {} => "query_initial_forces",
            AiCommand::SetCsPs { .. } => "set_cs_ps",
            AiCommand::QueryCsPs {} => "query_cs_ps",
            AiCommand::QueryOptimalDesign { .. } => "query_optimal_design",
        }
    }
}

/// One step of a multi-step plan (round 2): a titled command batch.
#[derive(Debug, Clone, PartialEq)]
pub struct AiPlanStep {
    pub title: String,
    pub commands: Vec<AiCommand>,
}

impl AiPlanStep {
    pub fn has_mutations(&self) -> bool {
        self.commands.iter().any(|c| c.is_mutating())
    }
}

/// A multi-step plan proposed in one reply (round 2; feedback loop
/// round 3).  The user approves the plan first; each step then goes
/// through the same preview-confirm / auto-query path as a round-1
/// batch, and after each step the model may revise the remaining
/// steps (re-validated + re-approved; see [`FeedbackState`]).
#[derive(Debug, Clone, PartialEq)]
pub struct AiPlan {
    pub title: String,
    pub steps: Vec<AiPlanStep>,
}

/// One validated batch: commands plus the model's reply text.
/// Exactly one of `commands` / `plan` carries the proposal.
#[derive(Debug, Clone, PartialEq)]
pub struct AiBatch {
    pub commands: Vec<AiCommand>,
    pub reply: String,
    pub plan: Option<AiPlan>,
}

impl AiBatch {
    pub fn has_mutations(&self) -> bool {
        self.commands.iter().any(|c| c.is_mutating())
    }
}

/// Allowed fields per op (strict validation; `op` itself included).
fn allowed_fields(op: &str) -> Option<&'static [&'static str]> {
    Some(match op {
        "create_node" => &["op", "x", "y", "z", "ref"],
        "create_beam" => &["op", "node_i", "node_j", "ref", "section_id", "material_id"],
        "create_plate" => &["op", "nodes", "thickness_m", "material_id", "ref"],
        "assign_section" => &["op", "elements", "section_id"],
        "assign_material" => &["op", "elements", "material_id"],
        "modify_elements" => &["op", "elements", "section_id", "material_id"],
        "set_boundary" => &["op", "node", "kind", "dofs"],
        "surface_spring" => &[
            "op",
            "plates",
            "ks_kn_m3",
            "name",
            "direction",
            "flip",
            "kind",
            "delete",
        ],
        "soil_spring" => &[
            "op",
            "elements",
            "m_kn_m4",
            "name",
            "b0_x_m",
            "b0_y_m",
            "b0_factor",
            "ground_z_m",
            "kind",
            "delete",
        ],
        "set_spring" => &[
            "op", "node", "sdx", "sdy", "sdz", "srx", "sry", "srz", "kind", "delete",
        ],
        "elastic_link" => &[
            "op", "node_i", "node_j", "sdx", "sdy", "sdz", "srx", "sry", "srz", "ref_vec", "kind",
            "delete",
        ],
        "general_link" => &[
            "op", "name", "node_i", "node_j", "sdx", "sdy", "sdz", "srx", "sry", "srz", "dofs",
            "ref_vec", "kind", "delete",
        ],
        "set_end_release" => &["op", "elements", "fixity", "stiffness_kn_m_rad"],
        "linear_constraint" => &["op", "id", "slave_node", "slave_dof", "terms", "delete"],
        "set_plate_release" => &["op", "plates", "edges"],
        "set_panel_zone" => &[
            "op",
            "elements",
            "mode",
            "end",
            "axis",
            "geom_mm",
            "g_mpa",
            "fy_mpa",
            "coefficients",
            "delete",
        ],
        "generate_rc_slab" => &[
            "op",
            "spans",
            "width",
            "thickness",
            "pier_thickness",
            "sidl_kpa",
            "lane_count",
            "lane_width",
            "confirm_discard_edits",
        ],
        "generate_rc_frame_box" => &[
            "op",
            "spans",
            "width",
            "beam_depth",
            "pier_height",
            "pier_thickness",
            "rigid_joint",
            "soil_spring_kn_m",
            "sidl_kn_m",
            "lane_count",
            "formwork_kn_m",
            "construction_live_kn_m",
            "overhang_eccentricity",
            "include_overhang_in_combos",
            "confirm_discard_edits",
        ],
        "generate_prestressed_composite" => &[
            "op",
            "spans",
            "girder_count",
            "girder_spacing",
            "girder_kind",
            "girder_depth",
            "deck_thickness",
            "prestress_force_kn",
            "tendon_e_end",
            "tendon_e_mid",
            "wet_on_composite",
            "sidl_kn_m",
            "lane_count",
            "confirm_discard_edits",
        ],
        "nodal_load" => &["op", "node", "fx", "fy", "fz", "mx", "my", "mz"],
        "element_load" => &["op", "element", "qx", "qy", "qz"],
        "delete_elements" => &["op", "elements", "plates"],
        "scale_loads" => &["op", "factor", "case_id"],
        "line_load" => &[
            "op",
            "elements",
            "dir",
            "xi1",
            "xi2",
            "q1",
            "q2",
            "projected",
            "case_id",
        ],
        "set_self_weight" => &["op", "case_id", "enabled", "factor", "direction"],
        "combo_to_case" => &["op", "combination_id", "name", "new_name"],
        "nodal_temperature" => &["op", "nodes", "dt", "case_id", "delete"],
        "set_analysis" => &[
            "op",
            "kind",
            "enabled",
            "n_modes",
            "max_iterations",
            "tolerance",
            "terms",
            "control",
            "steps",
            "target_lambda",
            "target_disp_m",
            "pattern_case_id",
            "gravity_case_id",
            "control_node",
            "control_dir",
            "stage_mode",
            "hinge_properties",
            "hinge_assignments",
            "inelastic_materials",
            "fibre_material_set",
            "plastic_materials",
            "pm_mode",
            "pm_reference_fy_mpa",
            "pm_warn_ratio",
            "pm_min_factor",
            "energy_residual_threshold",
            "hysteresis_unload_alpha",
            "fibre_steel_unload_alpha",
            "creep",
            "shrinkage",
            "auto_steps",
        ],
        "create_combination" => &["op", "name", "terms", "ref"],
        "modify_combination" => &["op", "combination_id", "name", "new_name", "terms"],
        "delete_combination" => &["op", "combination_id", "name"],
        "linear_array" => &[
            "op",
            "elements",
            "plates",
            "nodes",
            "dx",
            "dy",
            "dz",
            "count",
            "copy_boundary",
            "copy_loads",
        ],
        "polar_array" => &[
            "op",
            "elements",
            "plates",
            "nodes",
            "center",
            "axis",
            "angle_deg",
            "count",
            "copy_boundary",
            "copy_loads",
        ],
        "mirror_selection" => &[
            "op",
            "elements",
            "plates",
            "nodes",
            "plane",
            "offset",
            "keep_original",
            "copy_boundary",
            "copy_loads",
        ],
        "move_grid" => &[
            "op",
            "grid_id",
            "label",
            "position_m",
            "move_nodes",
            "tolerance_m",
        ],
        "set_storey_height" => &["op", "storey_id", "name", "height_m", "mode"],
        "copy_storeys" => &["op", "storey_id", "name", "heights_m"],
        "import_table" => &["op", "template", "text", "unit_scale", "on_error"],
        "import_mgt" => &["op", "text", "mode"],
        "export_mgt" => &["op"],
        "export_midas_json" => &["op"],
        "save_results" => &["op"],
        "load_results" => &["op"],
        "create_structure_group" => &["op", "name", "elements"],
        "create_boundary_group" => &["op", "name", "nodes"],
        "create_load_group" => &["op", "name", "case_ids"],
        "change_group" => &["op", "kind", "target", "nodes", "case_ids", "add_only"],
        "create_stage" => &[
            "op",
            "name",
            "duration_days",
            "elements_on",
            "elements_off",
            "boundaries_on",
            "boundaries_off",
            "loads_on",
            "loads_off",
            "extra_steps_days",
        ],
        "delete_stage" => &["op", "name"],
        "set_mesh" => &[
            "op",
            "target_size_m",
            "min_angle_deg",
            "max_nodes",
            "smooth_iterations",
            "adaptive_fraction",
            "reset",
        ],
        "generate_mesh" => &[
            "op",
            "kind",
            "corners",
            "nx",
            "ny",
            "polygon",
            "holes",
            "plane",
            "offset_m",
            "target_size_m",
            "min_angle_deg",
            "max_nodes",
            "origin",
            "size_m",
            "divisions",
            "thickness_m",
            "triangles",
            "material_id",
        ],
        "set_design" => &[
            "op",
            "kind",
            "combos_uls",
            "combos_sls",
            "combos_quasi",
            "coefficients",
            "reset_coefficients",
        ],
        "run_design" => &["op", "kind"],
        "query_design" => &["op", "kind", "ids", "top_n"],
        "create_template" => &[
            "op",
            "template",
            "origin",
            "replace",
            "section_id",
            "material_id",
            "x_bays_m",
            "storeys_m",
            "y_bays_m",
            "spans_m",
            "pier_height_m",
            "divisions_per_span",
            "span_m",
            "height_m",
            "panels",
            "truss_kind",
            "spacing_m",
            "frames",
            "base",
        ],
        "run_analysis" => &["op", "kind"],
        "query_results" => &["op", "kind", "ids", "top_n"],
        "set_group_alpha" => &["op", "group", "alpha", "clear"],
        "set_isosurface" => &["op", "enabled", "level", "clear_level", "alpha"],
        "named_plane" => &["op", "name", "origin", "x_axis", "y_axis", "delete"],
        "set_group_damping" => &[
            "op",
            "enabled",
            "kind",
            "entries",
            "base_zeta",
            "base_alpha",
            "base_beta",
            "clear",
        ],
        "surface_lane" => &[
            "op",
            "name",
            "plates",
            "heading_deg",
            "offset",
            "width",
            "direction",
            "distribution_width",
            "delete",
        ],
        "surface_channels" => &["op", "channels", "clear"],
        "user_surface_load" => &["op", "name", "q_kn_m2", "p_kn", "wheel_track"],
        "vehicle_class" => &["op", "name", "mode", "entries", "delete"],
        "lane_support" => &[
            "op",
            "name",
            "lane",
            "node",
            "scope",
            "width",
            "span_ref",
            "coefficient",
            "min_factor",
            "apply",
            "delete",
        ],
        "reaction_position" => &[
            "op",
            "name",
            "lane",
            "node",
            "angle_deg",
            "use_lane_heading",
            "delete",
        ],
        "query_moving_optimization" => &[
            "op",
            "case",
            "maximize",
            "kind",
            "id",
            "component",
            "channel",
        ],
        "set_initial_forces" => &[
            "op",
            "mode",
            "geometric",
            "global_factor",
            "p_delta_coupling",
            "p_delta_factor",
            "buckling",
            "buckling_factor",
            "modal_stress_stiffening",
            "modal_factor",
            "element",
            "balance_force_tol",
            "balance_moment_tol",
            "equilibrium_modal_stiffening",
            "load_contribution",
            "clear",
        ],
        "query_initial_forces" => &["op"],
        "set_cs_ps" => &[
            "op",
            "composite_sections",
            "time_loads",
            "boundary_changes",
            "boundary_assignments",
            "external_cases",
            "prestress_beam_loads",
            "tendon_locations",
            "pre_composite_sections",
            "clear",
        ],
        "query_cs_ps" => &["op"],
        "query_optimal_design" => &["op", "target_ratio", "sensitivity_delta", "exponent"],
        "model_summary" => &["op"],
        "query_sanity" => &["op", "top_n"],
        "create_section" => &[
            "op",
            "name",
            "shape",
            "h_mm",
            "b_mm",
            "tw_mm",
            "tf_mm",
            "d_mm",
            "t_mm",
            "family",
            "designation",
        ],
        "create_material" => &[
            "op",
            "name",
            "standard",
            "grade",
            "e_gpa",
            "nu",
            "density_kg_m3",
            "alpha_per_k",
            "strength_mpa",
        ],
        "toolbox_check" => &[
            "op",
            "system",
            "shape",
            "h_mm",
            "b_mm",
            "tw_mm",
            "tf_mm",
            "bf_top_mm",
            "hf_top_mm",
            "bf_bot_mm",
            "hf_bot_mm",
            "a_mm2",
            "ix_mm4",
            "iy_mm4",
            "wx_mm3",
            "wy_mm3",
            "grade",
            "concrete",
            "rebar",
            "as_bot_mm2",
            "as_top_mm2",
            "av_s",
            "cover_mm",
            "bar_dia_mm",
            "l0x_mm",
            "l0y_mm",
            "l1_mm",
            "length_mm",
            "n_kn",
            "mx_knm",
            "my_knm",
            "m_knm",
            "v_kn",
            "nq_kn",
            "mq_knm",
            "mk_knm",
            "defl_den",
            "t_knm",
            "j_mm4",
            "steel_local_f_kn",
            "steel_local_a_mm",
            "steel_local_hy_mm",
            "steel_local_hr_mm",
            "astl_mm2",
            "ast1_s",
            "punch_fl_kn",
            "punch_cx_mm",
            "punch_cy_mm",
            "punch_h_mm",
            "punch_h0_mm",
            "punch_asv_mm2",
            "punch_m_knm",
            "local_fl_kn",
            "local_al_mm2",
            "local_aln_mm2",
            "local_ab_mm2",
            "local_acor_mm2",
            "local_rho_v",
            "local_fy_mpa",
            "punch_pos",
        ],
        "time_function" => &["op", "name", "unit", "outside", "points", "delete"],
        "dynamic_nodal_load" => &[
            "op",
            "id",
            "node",
            "function",
            "factor",
            "fx",
            "fy",
            "fz",
            "mx",
            "my",
            "mz",
            "enabled",
            "arrival",
            "phase_deg",
            "delete",
        ],
        "time_varying_static_load" => &[
            "op", "id", "case_id", "case", "function", "factor", "enabled", "arrival", "delete",
        ],
        "result_function" => &[
            "op", "name", "channel", "node", "dir", "member", "end", "delete",
        ],
        "concurrent_result_group" => &["op", "name", "governing", "members", "delete"],
        _ => return None,
    })
}

/// Strictly validate + parse a batch JSON value
/// (`{"commands":[…],"reply":"…"}`; a bare command array is also
/// accepted, as some tool-calling providers emit only that).
/// Errors are user-facing and name the offending command index.
pub fn parse_batch_value(value: &serde_json::Value) -> Result<AiBatch, String> {
    match value {
        serde_json::Value::Array(_) => Ok(AiBatch {
            commands: parse_commands(value)?,
            reply: String::new(),
            plan: None,
        }),
        serde_json::Value::Object(map) => {
            for key in map.keys() {
                if key != "commands" && key != "reply" && key != "plan" {
                    return Err(trf!(
                        "unknown field \"{key}\" in command batch",
                        "命令批次中有未知字段“{key}”"
                    ));
                }
            }
            let reply = match map.get("reply") {
                None => String::new(),
                Some(serde_json::Value::String(s)) => s.clone(),
                Some(_) => {
                    return Err(tr("\"reply\" must be a string").to_string());
                }
            };
            match (map.get("commands"), map.get("plan")) {
                (Some(_), Some(_)) => {
                    Err(tr("a reply carries either \"commands\" or \"plan\", not both").to_string())
                }
                (Some(commands), None) => Ok(AiBatch {
                    commands: parse_commands(commands)?,
                    reply,
                    plan: None,
                }),
                (None, Some(plan)) => Ok(AiBatch {
                    commands: Vec::new(),
                    reply,
                    plan: Some(parse_plan(plan)?),
                }),
                (None, None) => {
                    Err(tr("command batch has no \"commands\" array or \"plan\"").to_string())
                }
            }
        }
        _ => Err(tr("command batch must be a JSON object").to_string()),
    }
}

/// Strictly validate + parse one command array (shared by batches and
/// plan steps).
fn parse_commands(commands_value: &serde_json::Value) -> Result<Vec<AiCommand>, String> {
    let items = commands_value
        .as_array()
        .ok_or_else(|| tr("\"commands\" must be an array").to_string())?;
    if items.len() > MAX_COMMANDS {
        return Err(trf!(
            "too many commands ({}, max {})",
            "命令过多（{} 条，上限 {} 条）",
            items.len(),
            MAX_COMMANDS
        ));
    }
    let mut commands = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let obj = item.as_object().ok_or_else(|| {
            trf!(
                "command {} is not a JSON object",
                "第 {} 条命令不是 JSON 对象",
                i + 1
            )
        })?;
        let op = obj.get("op").and_then(|v| v.as_str()).ok_or_else(|| {
            trf!(
                "command {} has no \"op\" string",
                "第 {} 条命令缺少 \"op\" 字符串",
                i + 1
            )
        })?;
        let allowed = allowed_fields(op).ok_or_else(|| {
            trf!(
                "command {}: unknown op \"{op}\"",
                "第 {} 条命令：未知 op“{op}”",
                i + 1
            )
        })?;
        for key in obj.keys() {
            if !allowed.contains(&key.as_str()) {
                return Err(trf!(
                    "command {} ({op}): unknown field \"{key}\"",
                    "第 {} 条命令（{op}）：未知字段“{key}”",
                    i + 1
                ));
            }
        }
        let cmd: AiCommand = serde_json::from_value(item.clone()).map_err(|e| {
            trf!(
                "command {} ({op}) is invalid: {e}",
                "第 {} 条命令（{op}）无效：{e}",
                i + 1
            )
        })?;
        validate_command_shape(&cmd)
            .map_err(|e| trf!("command {} ({op}): {e}", "第 {} 条命令（{op}）：{e}", i + 1))?;
        commands.push(cmd);
    }
    Ok(commands)
}

/// Strictly validate + parse a multi-step plan
/// (`{"title": "…", "steps": [{"title": "…", "commands": […]}, …]}`).
fn parse_plan(value: &serde_json::Value) -> Result<AiPlan, String> {
    let map = value
        .as_object()
        .ok_or_else(|| tr("\"plan\" must be a JSON object").to_string())?;
    for key in map.keys() {
        if key != "title" && key != "steps" {
            return Err(trf!(
                "unknown field \"{key}\" in plan",
                "计划中有未知字段“{key}”"
            ));
        }
    }
    let title = match map.get("title") {
        None => String::new(),
        Some(serde_json::Value::String(s)) if s.chars().count() <= 200 => s.clone(),
        Some(_) => {
            return Err(tr("plan title must be a string of at most 200 characters").to_string());
        }
    };
    let steps_value = map
        .get("steps")
        .ok_or_else(|| tr("plan has no \"steps\" array").to_string())?;
    let items = steps_value
        .as_array()
        .ok_or_else(|| tr("\"steps\" must be an array").to_string())?;
    if items.is_empty() {
        return Err(tr("plan has no steps").to_string());
    }
    if items.len() > MAX_PLAN_STEPS {
        return Err(trf!(
            "plan has too many steps ({}, max {})",
            "计划步数过多（{} 步，上限 {} 步）",
            items.len(),
            MAX_PLAN_STEPS
        ));
    }
    let mut steps = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let step_map = item.as_object().ok_or_else(|| {
            trf!(
                "plan step {} is not a JSON object",
                "计划第 {} 步不是 JSON 对象",
                i + 1
            )
        })?;
        for key in step_map.keys() {
            if key != "title" && key != "commands" {
                return Err(trf!(
                    "plan step {}: unknown field \"{key}\"",
                    "计划第 {} 步：未知字段“{key}”",
                    i + 1
                ));
            }
        }
        let step_title = match step_map.get("title") {
            None => String::new(),
            Some(serde_json::Value::String(s)) if s.chars().count() <= 200 => s.clone(),
            Some(_) => {
                return Err(trf!(
                    "plan step {}: title must be a string of at most 200 characters",
                    "计划第 {} 步：标题须为不超过 200 字的字符串",
                    i + 1
                ));
            }
        };
        let commands_value = step_map.get("commands").ok_or_else(|| {
            trf!(
                "plan step {} has no \"commands\" array",
                "计划第 {} 步缺少 \"commands\" 数组",
                i + 1
            )
        })?;
        let commands = parse_commands(commands_value)
            .map_err(|e| trf!("plan step {}: {e}", "计划第 {} 步：{e}", i + 1))?;
        if commands.is_empty() {
            return Err(trf!(
                "plan step {} has no commands",
                "计划第 {} 步没有命令",
                i + 1
            ));
        }
        steps.push(AiPlanStep {
            title: step_title,
            commands,
        });
    }
    Ok(AiPlan { title, steps })
}

/// Parse a batch from raw JSON text (tests / demo).
pub fn parse_batch_json(text: &str) -> Result<AiBatch, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| trf!("invalid JSON: {e}", "JSON 无效：{e}"))?;
    parse_batch_value(&value)
}

fn finite(v: f64, what: &str, bound: f64) -> Result<(), String> {
    if !v.is_finite() || v.abs() > bound {
        return Err(trf!(
            "{what} must be a finite number within ±{bound}",
            "{what} 必须是 ±{bound} 内的有限数"
        ));
    }
    Ok(())
}

fn check_ref_name(name: &Option<String>) -> Result<(), String> {
    if let Some(n) = name
        && (n.is_empty() || n.len() > 64)
    {
        return Err(tr("ref name must be 1–64 characters").to_string());
    }
    Ok(())
}

/// Range / shape checks that do not need the model.
fn validate_command_shape(cmd: &AiCommand) -> Result<(), String> {
    match cmd {
        AiCommand::CreateNode { x, y, z, r#ref } => {
            finite(*x, "x", MAX_COORD)?;
            finite(*y, "y", MAX_COORD)?;
            finite(*z, "z", MAX_COORD)?;
            check_ref_name(r#ref)
        }
        AiCommand::CreateBeam { r#ref, .. } => check_ref_name(r#ref),
        AiCommand::CreatePlate {
            nodes,
            thickness_m,
            r#ref,
            ..
        } => {
            if !(3..=4).contains(&nodes.len()) {
                return Err(tr("a plate needs 3 or 4 nodes").to_string());
            }
            if let Some(t) = thickness_m
                && (!t.is_finite() || *t <= 0.0 || *t > 10.0)
            {
                return Err(tr("thickness_m must be within (0, 10]").to_string());
            }
            check_ref_name(r#ref)
        }
        AiCommand::AssignSection { elements, .. } | AiCommand::AssignMaterial { elements, .. } => {
            check_id_list(elements.len())
        }
        AiCommand::ModifyElements {
            elements,
            section_id,
            material_id,
        } => {
            check_id_list(elements.len())?;
            if section_id.is_none() && material_id.is_none() {
                return Err(tr("modify_elements needs section_id and/or material_id").to_string());
            }
            Ok(())
        }
        AiCommand::SetBoundary { kind, dofs, .. } => match kind.as_str() {
            "fixed" | "pinned" | "free" => Ok(()),
            "custom" => {
                if dofs.is_none() {
                    Err(tr("custom boundary needs dofs [ux,uy,uz,rx,ry,rz]").to_string())
                } else {
                    Ok(())
                }
            }
            other => Err(trf!(
                "unknown boundary kind \"{other}\" (fixed/pinned/free/custom)",
                "未知边界类型“{other}”（fixed/pinned/free/custom）"
            )),
        },
        AiCommand::SurfaceSpring {
            plates,
            ks_kn_m3,
            direction,
            kind,
            delete,
            ..
        } => {
            check_id_list(plates.len())?;
            if delete != &Some(true) {
                match ks_kn_m3 {
                    Some(ks) if ks.is_finite() && *ks > 0.0 => {}
                    _ => {
                        return Err(tr("surface_spring needs ks_kn_m3 > 0 (kN/m³)").to_string());
                    }
                }
            }
            if let Some(d) = direction
                && !matches!(d.as_str(), "global_z" | "plate_normal")
            {
                return Err(trf!(
                    "unknown surface_spring direction \"{d}\" (global_z/plate_normal)",
                    "未知 surface_spring direction“{d}”（global_z/plate_normal）"
                ));
            }
            if let Some(k) = kind
                && !matches!(k.as_str(), "compression_only" | "linear" | "tension_only")
            {
                return Err(trf!(
                    "unknown surface_spring kind \"{k}\" (compression_only/linear/tension_only)",
                    "未知 surface_spring kind“{k}”（compression_only/linear/tension_only）"
                ));
            }
            Ok(())
        }
        AiCommand::SoilSpring {
            elements,
            m_kn_m4,
            b0_x_m,
            b0_y_m,
            b0_factor,
            ground_z_m,
            kind,
            delete,
            ..
        } => {
            check_id_list(elements.len())?;
            if delete != &Some(true) {
                match m_kn_m4 {
                    Some(v) if v.is_finite() && *v > 0.0 => {}
                    _ => {
                        return Err(tr("soil_spring needs m_kn_m4 > 0 (kN/m⁴)").to_string());
                    }
                }
                for (v, n) in [
                    (b0_x_m, "b0_x_m"),
                    (b0_y_m, "b0_y_m"),
                    (b0_factor, "b0_factor"),
                ] {
                    if let Some(v) = v
                        && !(v.is_finite() && *v > 0.0)
                    {
                        return Err(trf!(
                            "soil_spring {n} must be > 0",
                            "soil_spring {n} 必须 > 0"
                        ));
                    }
                }
                if let Some(z) = ground_z_m
                    && !z.is_finite()
                {
                    return Err(tr("soil_spring ground_z_m must be finite").to_string());
                }
            }
            if let Some(k) = kind
                && !matches!(k.as_str(), "linear" | "compression_only" | "tension_only")
            {
                return Err(trf!(
                    "unknown soil_spring kind \"{k}\" (linear/compression_only/tension_only)",
                    "未知 soil_spring kind“{k}”（linear/compression_only/tension_only）"
                ));
            }
            Ok(())
        }
        AiCommand::SetSpring {
            sdx,
            sdy,
            sdz,
            srx,
            sry,
            srz,
            kind,
            delete,
            ..
        }
        | AiCommand::ElasticLink {
            sdx,
            sdy,
            sdz,
            srx,
            sry,
            srz,
            kind,
            delete,
            ..
        } => {
            let op = cmd.op_name();
            let ks = [sdx, sdy, sdz, srx, sry, srz];
            for (v, n) in ks
                .into_iter()
                .zip(["sdx", "sdy", "sdz", "srx", "sry", "srz"])
            {
                if let Some(v) = v
                    && !(v.is_finite() && *v >= 0.0 && *v <= MAX_LOAD)
                {
                    return Err(trf!(
                        "{op} {n} must be within [0, {MAX_LOAD}] (kN/m or kN·m/rad)",
                        "{op} {n} 必须在 [0, {MAX_LOAD}] 内（kN/m 或 kN·m/rad）"
                    ));
                }
            }
            if delete != &Some(true) && ks.iter().all(|v| v.is_none_or(|x| x == 0.0)) {
                return Err(trf!(
                    "{op} needs at least one stiffness > 0 (kN/m, kN·m/rad)",
                    "{op} 至少需要一个 > 0 的刚度（kN/m、kN·m/rad）"
                ));
            }
            if let Some(k) = kind
                && !matches!(k.as_str(), "linear" | "compression_only" | "tension_only")
            {
                return Err(trf!(
                    "unknown {op} kind \"{k}\" (linear/compression_only/tension_only)",
                    "未知 {op} kind“{k}”（linear/compression_only/tension_only）"
                ));
            }
            Ok(())
        }
        AiCommand::GeneralLink {
            name,
            node_i,
            node_j,
            sdx,
            sdy,
            sdz,
            srx,
            sry,
            srz,
            dofs,
            ref_vec,
            kind,
            delete,
        } => {
            if name.trim().is_empty() {
                return Err(tr("general_link needs a property name").to_string());
            }
            if node_i.is_some() != node_j.is_some() {
                return Err(tr("general_link needs both node_i and node_j, or neither").to_string());
            }
            for (v, n) in [sdx, sdy, sdz, srx, sry, srz]
                .into_iter()
                .zip(["sdx", "sdy", "sdz", "srx", "sry", "srz"])
            {
                if let Some(v) = v
                    && !(v.is_finite() && *v >= 0.0 && *v <= MAX_LOAD)
                {
                    return Err(trf!(
                        "general_link {n} must be within [0, {MAX_LOAD}] (kN/m or kN·m/rad)",
                        "general_link {n} 必须在 [0, {MAX_LOAD}] 内（kN/m 或 kN·m/rad）"
                    ));
                }
            }
            if let Some(k) = kind
                && !matches!(
                    k.as_str(),
                    "general" | "rigid" | "compression_only" | "tension_only"
                )
            {
                return Err(trf!(
                    "unknown general_link kind \"{k}\" (general/rigid/compression_only/tension_only; Hook/Cable not offered)",
                    "未知 general_link kind“{k}”（general/rigid/compression_only/tension_only；不提供 Hook/Cable）"
                ));
            }
            if kind.as_deref() == Some("rigid") && dofs.is_some_and(|d| !d.iter().any(|x| *x)) {
                return Err(tr("general_link rigid type couples no DOF").to_string());
            }
            if let Some(r) = ref_vec
                && (r.iter().any(|v| !v.is_finite()) || r.iter().all(|v| *v == 0.0))
            {
                return Err(tr("general_link ref_vec must be finite and non-zero").to_string());
            }
            let _ = delete;
            Ok(())
        }
        AiCommand::SetEndRelease {
            elements,
            fixity,
            stiffness_kn_m_rad,
        } => {
            if elements.is_empty() {
                return Err(tr("set_end_release needs at least one element").to_string());
            }
            let Some(fixity) = fixity else {
                return Err(
                    tr("set_end_release needs fixity [rx_i,ry_i,rz_i,rx_j,ry_j,rz_j]").to_string(),
                );
            };
            if fixity.iter().all(|f| f.is_none()) {
                return Err(tr("set_end_release fixity is all null (nothing to set)").to_string());
            }
            for (a, f) in fixity.iter().enumerate() {
                match f.as_deref() {
                    None | Some("rigid") | Some("pin") => {}
                    Some("spring") => {
                        let k = stiffness_kn_m_rad
                            .as_ref()
                            .and_then(|s| s[a])
                            .ok_or_else(|| {
                                trf!(
                                    "set_end_release spring at index {a} needs stiffness_kn_m_rad[{a}] (kN·m/rad)",
                                    "set_end_release 第 {a} 个弹簧需要 stiffness_kn_m_rad[{a}]（kN·m/rad）"
                                )
                            })?;
                        if !(k.is_finite() && k > 0.0 && k <= MAX_LOAD) {
                            return Err(trf!(
                                "set_end_release stiffness_kn_m_rad[{a}] must be within (0, {MAX_LOAD}] kN·m/rad",
                                "set_end_release stiffness_kn_m_rad[{a}] 必须在 (0, {MAX_LOAD}] kN·m/rad 内"
                            ));
                        }
                    }
                    Some(other) => {
                        return Err(trf!(
                            "unknown set_end_release fixity \"{other}\" (rigid/pin/spring)",
                            "未知 set_end_release fixity“{other}”（rigid/pin/spring）"
                        ));
                    }
                }
            }
            Ok(())
        }
        AiCommand::SetPlateRelease { plates, edges } => {
            if plates.is_empty() {
                return Err(tr("set_plate_release needs at least one plate").to_string());
            }
            check_id_list(plates.len())?;
            let Some(edges) = edges else {
                return Err(
                    tr("set_plate_release needs edges [edge1,edge2,edge3,edge4]").to_string(),
                );
            };
            if edges.iter().all(|e| e.is_none()) {
                return Err(tr("set_plate_release edges are all null (nothing to set)").to_string());
            }
            Ok(())
        }
        AiCommand::SetPanelZone {
            elements,
            mode,
            end,
            axis,
            geom_mm,
            g_mpa,
            fy_mpa,
            coefficients,
            delete,
        } => {
            if elements.is_empty() {
                return Err(tr("set_panel_zone needs at least one element").to_string());
            }
            check_id_list(elements.len())?;
            if let Some(m) = mode {
                if !matches!(m.as_str(), "shear_spring" | "rigid_offset" | "combined") {
                    return Err(trf!(
                        "unknown set_panel_zone mode \"{m}\"",
                        "未知 set_panel_zone mode“{m}”"
                    ));
                }
            }
            if let Some(e) = end {
                if !matches!(e.as_str(), "start" | "end" | "both") {
                    return Err(trf!(
                        "unknown set_panel_zone end \"{e}\"",
                        "未知 set_panel_zone end“{e}”"
                    ));
                }
            }
            if let Some(a) = axis {
                if !matches!(a.as_str(), "ry" | "rz") {
                    return Err(trf!(
                        "unknown set_panel_zone axis \"{a}\"",
                        "未知 set_panel_zone axis“{a}”"
                    ));
                }
            }
            let _ = (geom_mm, g_mpa, fy_mpa, coefficients, delete);
            Ok(())
        }
        AiCommand::GenerateRcSlab {
            spans,
            width,
            thickness,
            pier_thickness,
            sidl_kpa,
            lane_width,
            ..
        } => {
            if let Some(spans) = spans {
                if spans.is_empty() || spans.len() > 12 {
                    return Err(tr("generate_rc_slab spans must have 1-12 entries").to_string());
                }
                for s in spans {
                    finite(*s, "span", 300.0)?;
                }
            }
            for (v, n) in [
                (width, "width"),
                (thickness, "thickness"),
                (pier_thickness, "pier_thickness"),
                (sidl_kpa, "sidl_kpa"),
                (lane_width, "lane_width"),
            ] {
                if let Some(v) = v {
                    finite(*v, n, MAX_LOAD)?;
                }
            }
            Ok(())
        }
        AiCommand::GenerateRcFrameBox {
            spans,
            width,
            beam_depth,
            pier_height,
            pier_thickness,
            soil_spring_kn_m,
            sidl_kn_m,
            formwork_kn_m,
            construction_live_kn_m,
            overhang_eccentricity,
            ..
        } => {
            if let Some(spans) = spans {
                if spans.is_empty() || spans.len() > 12 {
                    return Err(
                        tr("generate_rc_frame_box spans must have 1-12 entries").to_string()
                    );
                }
                for s in spans {
                    finite(*s, "span", 300.0)?;
                }
            }
            for (v, n) in [
                (width, "width"),
                (beam_depth, "beam_depth"),
                (pier_height, "pier_height"),
                (pier_thickness, "pier_thickness"),
                (soil_spring_kn_m, "soil_spring_kn_m"),
                (sidl_kn_m, "sidl_kn_m"),
                (formwork_kn_m, "formwork_kn_m"),
                (construction_live_kn_m, "construction_live_kn_m"),
                (overhang_eccentricity, "overhang_eccentricity"),
            ] {
                if let Some(v) = v {
                    finite(*v, n, MAX_LOAD)?;
                }
            }
            Ok(())
        }
        AiCommand::GeneratePrestressedComposite {
            spans,
            girder_spacing,
            girder_kind,
            girder_depth,
            deck_thickness,
            prestress_force_kn,
            tendon_e_end,
            tendon_e_mid,
            sidl_kn_m,
            ..
        } => {
            if let Some(spans) = spans {
                if spans.is_empty() || spans.len() > 12 {
                    return Err(
                        tr("generate_prestressed_composite spans must have 1-12 entries")
                            .to_string(),
                    );
                }
                for s in spans {
                    finite(*s, "span", 300.0)?;
                }
            }
            if let Some(k) = girder_kind
                && !matches!(k.as_str(), "T" | "I" | "t" | "i")
            {
                return Err(trf!(
                    "unknown generate_prestressed_composite girder_kind \"{k}\" (T or I)",
                    "未知 generate_prestressed_composite girder_kind“{k}”（T 或 I）"
                ));
            }
            for (v, n) in [
                (girder_spacing, "girder_spacing"),
                (girder_depth, "girder_depth"),
                (deck_thickness, "deck_thickness"),
                (prestress_force_kn, "prestress_force_kn"),
                (tendon_e_end, "tendon_e_end"),
                (tendon_e_mid, "tendon_e_mid"),
                (sidl_kn_m, "sidl_kn_m"),
            ] {
                if let Some(v) = v {
                    finite(*v, n, MAX_LOAD)?;
                }
            }
            Ok(())
        }
        AiCommand::LinearConstraint {
            id,
            slave_node,
            slave_dof,
            terms,
            delete,
        } => {
            let dof_ok = |d: &str| matches!(d, "dx" | "dy" | "dz" | "rx" | "ry" | "rz");
            if *delete == Some(true) {
                if id.is_none() && (slave_node.is_none() || slave_dof.is_none()) {
                    return Err(
                        tr("linear_constraint delete needs id, or slave_node + slave_dof")
                            .to_string(),
                    );
                }
            } else {
                if slave_node.is_none() || slave_dof.is_none() {
                    return Err(tr("linear_constraint needs slave_node and slave_dof").to_string());
                }
                let Some(terms) = terms else {
                    return Err(tr("linear_constraint needs terms").to_string());
                };
                if terms.is_empty() {
                    return Err(tr("linear_constraint needs at least one term").to_string());
                }
                check_id_list(terms.len())?;
                for t in terms {
                    if !dof_ok(&t.dof) {
                        return Err(trf!(
                            "unknown linear_constraint dof \"{}\" (dx/dy/dz/rx/ry/rz)",
                            "未知 linear_constraint dof“{}”（dx/dy/dz/rx/ry/rz）",
                            t.dof
                        ));
                    }
                    if !t.coeff.is_finite() || t.coeff == 0.0 || t.coeff.abs() > MAX_LOAD {
                        return Err(trf!(
                            "linear_constraint coeff must be finite, non-zero and within ±{MAX_LOAD}",
                            "linear_constraint coeff 必须为有限非零值且在 ±{MAX_LOAD} 内"
                        ));
                    }
                }
            }
            if let Some(d) = slave_dof
                && !dof_ok(d)
            {
                return Err(trf!(
                    "unknown linear_constraint slave_dof \"{d}\" (dx/dy/dz/rx/ry/rz)",
                    "未知 linear_constraint slave_dof“{d}”（dx/dy/dz/rx/ry/rz）"
                ));
            }
            Ok(())
        }
        AiCommand::NodalLoad {
            fx,
            fy,
            fz,
            mx,
            my,
            mz,
            ..
        } => {
            for (v, n) in [
                (fx, "fx"),
                (fy, "fy"),
                (fz, "fz"),
                (mx, "mx"),
                (my, "my"),
                (mz, "mz"),
            ] {
                finite(*v, n, MAX_LOAD)?;
            }
            Ok(())
        }
        AiCommand::ElementLoad { qx, qy, qz, .. } => {
            for (v, n) in [(qx, "qx"), (qy, "qy"), (qz, "qz")] {
                finite(*v, n, MAX_LOAD)?;
            }
            Ok(())
        }
        AiCommand::DeleteElements { elements, plates } => {
            if elements.is_empty() && plates.is_empty() {
                return Err(tr("delete_elements needs elements and/or plates").to_string());
            }
            check_id_list(elements.len() + plates.len())
        }
        AiCommand::ScaleLoads { factor, .. } => {
            if !factor.is_finite() || factor.abs() > 100.0 {
                return Err(tr("factor must be finite within ±100").to_string());
            }
            Ok(())
        }
        AiCommand::LineLoad {
            elements,
            dir,
            xi1,
            xi2,
            q1,
            q2,
            ..
        } => {
            check_id_list(elements.len())?;
            if let Some(d) = dir
                && !matches!(
                    d.as_str(),
                    "local_x" | "local_y" | "local_z" | "global_x" | "global_y" | "global_z"
                )
            {
                return Err(trf!(
                    "unknown line_load dir \"{d}\" (local_x/local_y/local_z/global_x/global_y/global_z)",
                    "未知 line_load 方向“{d}”（local_x/local_y/local_z/global_x/global_y/global_z）"
                ));
            }
            let (x1, x2) = (xi1.unwrap_or(0.0), xi2.unwrap_or(1.0));
            if !(0.0..=1.0).contains(&x1) || !(0.0..=1.0).contains(&x2) || x2 <= x1 {
                return Err(tr("line_load needs 0 ≤ xi1 < xi2 ≤ 1").to_string());
            }
            finite(*q1, "q1", MAX_LOAD)?;
            if let Some(q) = q2 {
                finite(*q, "q2", MAX_LOAD)?;
            }
            Ok(())
        }
        AiCommand::SetSelfWeight {
            enabled,
            factor,
            direction,
            ..
        } => {
            if enabled.is_none() && factor.is_none() && direction.is_none() {
                return Err(
                    tr("set_self_weight needs enabled, factor and/or direction").to_string()
                );
            }
            if let Some(f) = factor
                && (!f.is_finite() || f.abs() > 100.0)
            {
                return Err(tr("factor must be finite within ±100").to_string());
            }
            if let Some(d) = direction {
                if d.iter().any(|v| !v.is_finite()) || d.iter().all(|v| *v == 0.0) {
                    return Err(tr("direction must be finite and non-zero").to_string());
                }
            }
            Ok(())
        }
        AiCommand::ComboToCase {
            combination_id,
            name,
            new_name,
        } => {
            if combination_id.is_none() && name.as_deref().is_none_or(|n| n.trim().is_empty()) {
                return Err(tr("combo_to_case needs combination_id or name").to_string());
            }
            if let Some(n) = new_name {
                check_combo_name(n)?;
            }
            Ok(())
        }
        AiCommand::NodalTemperature {
            nodes, dt, delete, ..
        } => {
            if nodes.is_empty() {
                return Err(tr("nodal_temperature needs at least one node").to_string());
            }
            check_id_list(nodes.len())?;
            if !delete.unwrap_or(false) {
                let Some(dt) = dt else {
                    return Err(tr("nodal_temperature needs dt (or delete: true)").to_string());
                };
                if !dt.is_finite() || dt.abs() > 1000.0 {
                    return Err(tr("dt must be finite within ±1000 K").to_string());
                }
            }
            Ok(())
        }
        AiCommand::QueryResults { kind, ids, top_n } => {
            match kind.as_str() {
                "displacements" | "reactions" | "forces" | "design_ratios" | "digest"
                | "spring_forces" | "link_forces" | "rigid_forces" | "influence_surface" => {}
                other => {
                    return Err(trf!(
                        "unknown query kind \"{other}\"",
                        "未知查询类型“{other}”"
                    ));
                }
            }
            if let Some(ids) = ids {
                check_id_list(ids.len())?;
            }
            if let Some(n) = top_n
                && (*n == 0 || *n > 200)
            {
                return Err(tr("top_n must be within 1–200").to_string());
            }
            Ok(())
        }
        AiCommand::SetGroupAlpha {
            group,
            alpha,
            clear,
        } => {
            if group.trim().is_empty() || group.len() > 128 {
                return Err(tr("set_group_alpha needs a group name").to_string());
            }
            if clear != &Some(true) {
                let Some(a) = alpha else {
                    return Err(tr("set_group_alpha needs alpha (or clear: true)").to_string());
                };
                if !a.is_finite() || !(0.1..=1.0).contains(a) {
                    return Err(tr("alpha must be within 0.1–1.0").to_string());
                }
            }
            Ok(())
        }
        AiCommand::SetIsosurface {
            enabled,
            level,
            clear_level,
            alpha,
        } => {
            if enabled.is_none() && level.is_none() && clear_level != &Some(true) && alpha.is_none()
            {
                return Err(
                    tr("set_isosurface needs enabled, level, clear_level or alpha").to_string(),
                );
            }
            if let Some(l) = level
                && !l.is_finite()
            {
                return Err(tr("level must be finite").to_string());
            }
            if let Some(a) = alpha
                && (!a.is_finite() || !(0.1..=1.0).contains(a))
            {
                return Err(tr("alpha must be within 0.1–1.0").to_string());
            }
            Ok(())
        }
        AiCommand::NamedPlane {
            name,
            origin,
            x_axis,
            y_axis,
            delete,
        } => {
            if name.trim().is_empty() || name.len() > 128 {
                return Err(tr("named_plane needs a name").to_string());
            }
            if delete != &Some(true) {
                let (Some(o), Some(x), Some(y)) = (origin, x_axis, y_axis) else {
                    return Err(tr(
                        "named_plane needs origin, x_axis and y_axis (or delete: true)",
                    )
                    .to_string());
                };
                for v in [o, x, y] {
                    if v.iter().any(|c| !c.is_finite()) {
                        return Err(tr("named_plane vectors must be finite").to_string());
                    }
                }
                let norm = |v: &[f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                if norm(x) < 1e-9 || norm(y) < 1e-9 {
                    return Err(tr("named_plane axes must be non-zero").to_string());
                }
                let cross = [
                    x[1] * y[2] - x[2] * y[1],
                    x[2] * y[0] - x[0] * y[2],
                    x[0] * y[1] - x[1] * y[0],
                ];
                if norm(&cross) < 1e-9 * norm(x) * norm(y) {
                    return Err(tr("named_plane axes must not be parallel").to_string());
                }
            }
            Ok(())
        }
        AiCommand::SetGroupDamping {
            enabled,
            kind,
            entries,
            base_zeta,
            base_alpha,
            base_beta,
            clear,
        } => {
            if *clear != Some(true)
                && enabled.is_none()
                && kind.is_none()
                && entries.is_none()
                && base_zeta.is_none()
                && base_alpha.is_none()
                && base_beta.is_none()
            {
                return Err(tr("set_group_damping needs a field to set").to_string());
            }
            if let Some(k) = kind
                && k != "strain_energy"
                && k != "mass_stiffness"
            {
                return Err(
                    tr("group damping kind must be strain_energy or mass_stiffness").to_string(),
                );
            }
            let zeta_ok = |z: f64| z.is_finite() && (0.0..1.0).contains(&z);
            let coeff_ok = |v: f64| v.is_finite() && v >= 0.0;
            if base_zeta.is_some_and(|z| !zeta_ok(z))
                || base_alpha.is_some_and(|v| !coeff_ok(v))
                || base_beta.is_some_and(|v| !coeff_ok(v))
            {
                return Err(tr("group damping base values out of range").to_string());
            }
            if let Some(entries) = entries {
                if entries.len() > 200 {
                    return Err(tr("too many group damping entries").to_string());
                }
                for e in entries {
                    if e.group.trim().is_empty() || e.group.len() > 128 {
                        return Err(tr("group damping entry needs a group name").to_string());
                    }
                    if e.zeta.is_some_and(|z| !zeta_ok(z))
                        || e.alpha.is_some_and(|v| !coeff_ok(v))
                        || e.beta.is_some_and(|v| !coeff_ok(v))
                    {
                        return Err(tr("group damping entry values out of range").to_string());
                    }
                }
            }
            Ok(())
        }
        AiCommand::SetInitialForces {
            mode,
            geometric,
            global_factor,
            p_delta_coupling,
            p_delta_factor,
            buckling,
            buckling_factor,
            modal_stress_stiffening,
            modal_factor,
            element,
            balance_force_tol,
            balance_moment_tol,
            equilibrium_modal_stiffening,
            load_contribution,
            clear,
        } => {
            if *clear != Some(true)
                && mode.is_none()
                && geometric.is_none()
                && global_factor.is_none()
                && p_delta_coupling.is_none()
                && p_delta_factor.is_none()
                && buckling.is_none()
                && buckling_factor.is_none()
                && modal_stress_stiffening.is_none()
                && modal_factor.is_none()
                && element.is_none()
                && balance_force_tol.is_none()
                && balance_moment_tol.is_none()
                && equilibrium_modal_stiffening.is_none()
                && load_contribution.is_none()
            {
                return Err(tr("set_initial_forces needs a field to set").to_string());
            }
            if let Some(m) = mode
                && m != "geometric_only"
                && m != "equilibrium"
            {
                return Err(
                    tr("initial-force mode must be geometric_only or equilibrium").to_string(),
                );
            }
            if let Some(c) = p_delta_coupling
                && !matches!(c.as_str(), "add" | "fixed" | "ignore")
            {
                return Err(
                    tr("initial-force p_delta_coupling must be add, fixed or ignore").to_string(),
                );
            }
            if let Some(b) = buckling
                && !matches!(b.as_str(), "constant" | "variable" | "ignore")
            {
                return Err(
                    tr("initial-force buckling must be constant, variable or ignore").to_string(),
                );
            }
            let fin = |v: &Option<f64>| v.is_none_or(|x| x.is_finite());
            if !fin(global_factor)
                || !fin(p_delta_factor)
                || !fin(buckling_factor)
                || !fin(modal_factor)
                || !fin(balance_force_tol)
                || !fin(balance_moment_tol)
                || balance_force_tol.is_some_and(|v| v < 0.0)
                || balance_moment_tol.is_some_and(|v| v < 0.0)
            {
                return Err(tr("initial-force factors must be finite").to_string());
            }
            if let Some(entries) = geometric {
                if entries.len() > 100000 {
                    return Err(tr("too many initial-force entries").to_string());
                }
                let mut seen = std::collections::HashSet::new();
                for e in entries {
                    if !e.n_kn.is_finite() {
                        return Err(tr("initial-force n_kn must be finite").to_string());
                    }
                    if !seen.insert(e.member) {
                        return Err(trf!(
                            "duplicate initial-force entry for element {}",
                            "单元 {} 的初始力条目重复",
                            e.member
                        ));
                    }
                }
            }
            if let Some(entries) = element {
                if entries.len() > 100000 {
                    return Err(tr("too many initial-force entries").to_string());
                }
                let mut seen = std::collections::HashSet::new();
                for e in entries {
                    let vals_ok = e.f_kn.is_none_or(|f| f.iter().all(|v| v.is_finite()))
                        && e.n_kn.is_none_or(|v| v.is_finite())
                        && e.my_knm.is_none_or(|v| v.is_finite())
                        && e.mz_knm.is_none_or(|v| v.is_finite());
                    if !vals_ok {
                        return Err(tr("initial-force element values must be finite").to_string());
                    }
                    if e.f_kn.is_none()
                        && e.n_kn.is_none()
                        && e.my_knm.is_none()
                        && e.mz_knm.is_none()
                    {
                        return Err(tr(
                            "initial-force element entry needs f_kn or n_kn/my_knm/mz_knm",
                        )
                        .to_string());
                    }
                    if !seen.insert(e.member) {
                        return Err(trf!(
                            "duplicate initial-force entry for element {}",
                            "单元 {} 的初始力条目重复",
                            e.member
                        ));
                    }
                }
            }
            if let Some(entries) = load_contribution {
                let mut seen = std::collections::HashSet::new();
                for e in entries {
                    if !e.factor.is_finite() || !seen.insert(e.case) {
                        return Err(tr(
                            "load-contribution entries need finite factors, one per case",
                        )
                        .to_string());
                    }
                }
            }
            Ok(())
        }
        AiCommand::QueryInitialForces {} => Ok(()),
        AiCommand::SetCsPs {
            composite_sections,
            time_loads,
            boundary_changes,
            boundary_assignments,
            external_cases,
            prestress_beam_loads,
            tendon_locations,
            pre_composite_sections,
            clear,
        } => {
            if *clear != Some(true)
                && composite_sections.is_none()
                && time_loads.is_none()
                && boundary_changes.is_none()
                && boundary_assignments.is_none()
                && external_cases.is_none()
                && prestress_beam_loads.is_none()
                && tendon_locations.is_none()
                && pre_composite_sections.is_none()
            {
                return Err(tr("set_cs_ps needs a field to set").to_string());
            }
            let name_ok = |n: &str| !n.trim().is_empty() && n.len() <= 128;
            if let Some(entries) = composite_sections {
                if entries.len() > 100000 {
                    return Err(tr("too many composite-section entries").to_string());
                }
                let mut seen = std::collections::HashSet::new();
                for e in entries {
                    if !name_ok(&e.name) || !seen.insert(e.member) {
                        return Err(tr("composite-section entries need a name, one per element")
                            .to_string());
                    }
                    if let Some(b) = &e.wet_concrete_bearer
                        && structural_model::cs_ps::WetConcreteBearer::from_code(b).is_none()
                    {
                        return Err(tr(
                            "wet_concrete_bearer must be steel_part or composite_section",
                        )
                        .to_string());
                    }
                    if e.wet_concrete_factor
                        .is_some_and(|v| !v.is_finite() || v < 0.0)
                    {
                        return Err(tr("wet_concrete_factor must be finite and >= 0").to_string());
                    }
                }
            }
            if let Some(entries) = time_loads {
                if entries.len() > 100000 {
                    return Err(tr("too many time-load entries").to_string());
                }
                let mut seen = std::collections::HashSet::new();
                for e in entries {
                    if !name_ok(&e.name)
                        || !seen.insert(e.name.as_str())
                        || !name_ok(&e.group)
                        || !name_ok(&e.stage)
                        || !e.age_offset_days.is_finite()
                        || !(0.0..=36500.0).contains(&e.age_offset_days)
                    {
                        return Err(tr(
                            "time-load entries need a unique name, a structure group, an activating stage and age_offset_days in [0, 36500]",
                        )
                        .to_string());
                    }
                }
            }
            if let Some(entries) = boundary_changes {
                if entries.len() > 10000 {
                    return Err(tr("too many boundary-change sets").to_string());
                }
                let mut seen = std::collections::HashSet::new();
                for e in entries {
                    if !name_ok(&e.name) || !seen.insert(e.name.as_str()) {
                        return Err(tr("boundary-change sets need unique names").to_string());
                    }
                    for t in &e.types {
                        if structural_model::cs_ps::BoundaryChangeType::from_code(t).is_none() {
                            return Err(trf!(
                                "unknown boundary-change type '{t}'",
                                "未知边界变更类型 '{t}'"
                            ));
                        }
                    }
                    if e.stiffness_reduction_factor
                        .is_some_and(|v| !v.is_finite() || v <= 0.0 || v > 1.0)
                    {
                        return Err(tr("stiffness_reduction_factor must be in (0, 1]").to_string());
                    }
                }
            }
            if let Some(entries) = boundary_assignments {
                if entries.len() > 100000 {
                    return Err(tr("too many boundary-change assignments").to_string());
                }
                for e in entries {
                    if !name_ok(&e.set) || e.case.is_some() == e.analysis.is_some() {
                        return Err(tr(
                            "boundary-change assignments need a set and exactly one of case/analysis",
                        )
                        .to_string());
                    }
                    if let Some(k) = &e.analysis
                        && structural_model::cs_ps::analysis_kind_label(k).is_none()
                    {
                        return Err(trf!("unknown analysis kind '{k}'", "未知分析类型 '{k}'"));
                    }
                }
            }
            if let Some(entries) = external_cases {
                let mut seen = std::collections::HashSet::new();
                for e in entries {
                    if !seen.insert(e.case) {
                        return Err(tr("external-type markers: one per load case").to_string());
                    }
                }
            }
            if let Some(entries) = prestress_beam_loads {
                if entries.len() > 100000 {
                    return Err(trf!(
                        "too many prestress beam load entries",
                        "预应力梁单元荷载条目过多"
                    ));
                }
                let mut seen = std::collections::HashSet::new();
                for e in entries {
                    if !name_ok(&e.name)
                        || !seen.insert(e.name.as_str())
                        || !e.force_kn.is_finite()
                        || e.force_kn <= 0.0
                        || !e.e_end.is_finite()
                        || !e.e_mid.is_finite()
                        || e.e_end_j.is_some_and(|v| !v.is_finite())
                    {
                        return Err(trf!(
                            "prestress beam load entries need a unique name, force_kn > 0 and finite eccentricities (m, positive downward)",
                            "预应力梁单元荷载条目需要唯一名称、force_kn > 0 与有限偏心（m，向下为正）"
                        ));
                    }
                }
            }
            if let Some(entries) = tendon_locations {
                if entries.len() > 100000 {
                    return Err(trf!(
                        "too many tendon location entries",
                        "组合截面钢束位置条目过多"
                    ));
                }
                let mut seen = std::collections::HashSet::new();
                for e in entries {
                    if !name_ok(&e.tendon) || !seen.insert((e.tendon.as_str(), e.member)) {
                        return Err(trf!(
                            "tendon location entries need a tendon name, one per tendon and element",
                            "组合截面钢束位置条目需要钢束名，每钢束每单元一条"
                        ));
                    }
                    if structural_model::cs_ps::TendonCompositeLocation::from_code(&e.location)
                        .is_none()
                    {
                        return Err(trf!(
                            "unknown tendon location '{}' (expected part1, part2 or composite)",
                            "未知钢束位置 '{}'（应为 part1、part2 或 composite）",
                            e.location
                        ));
                    }
                }
            }
            if let Some(entries) = pre_composite_sections {
                if entries.len() > 100000 {
                    return Err(trf!(
                        "too many pre-composite section entries",
                        "预组合截面条目过多"
                    ));
                }
                let mut seen = std::collections::HashSet::new();
                for e in entries {
                    if !name_ok(&e.name) || !seen.insert(e.member) {
                        return Err(trf!(
                            "pre-composite section entries need a name, one per element",
                            "预组合截面条目需要名称，每单元一条"
                        ));
                    }
                }
            }
            Ok(())
        }
        AiCommand::QueryCsPs {} => Ok(()),
        AiCommand::QueryOptimalDesign {
            target_ratio,
            sensitivity_delta,
            exponent,
        } => {
            let mut s = structural_model::section_optimize::OptimizeSettings::default();
            if let Some(v) = target_ratio {
                s.target_ratio = *v;
            }
            if let Some(v) = sensitivity_delta {
                s.sensitivity_delta = *v;
            }
            if let Some(v) = exponent {
                s.exponent = *v;
            }
            structural_model::optimal_design::validate_settings(&s)
        }
        AiCommand::SurfaceLane {
            name,
            plates,
            heading_deg,
            offset,
            width,
            direction,
            distribution_width,
            delete,
        } => {
            if name
                .as_ref()
                .is_some_and(|n| n.trim().is_empty() || n.len() > 128)
            {
                return Err(tr("surface_lane name must be 1-128 chars").to_string());
            }
            if *delete == Some(true) && name.is_none() {
                return Err(tr("surface_lane delete needs a name").to_string());
            }
            if *delete != Some(true)
                && plates
                    .as_ref()
                    .is_none_or(|v| v.is_empty() || v.len() > 100000)
            {
                return Err(tr("surface_lane needs a non-empty plates list").to_string());
            }
            let fin = |v: &Option<f64>| v.is_none_or(|x| x.is_finite());
            if !fin(heading_deg) || !fin(offset) || !fin(width) || !fin(distribution_width) {
                return Err(tr("surface_lane values must be finite").to_string());
            }
            if width.is_some_and(|w| w <= 0.0 || w > 30.0)
                || distribution_width.is_some_and(|w| !(0.0..=5.0).contains(&w))
            {
                return Err(tr("surface_lane width / distribution_width out of range").to_string());
            }
            if let Some(d) = direction
                && !matches!(d.as_str(), "forward" | "backward" | "both")
            {
                return Err(
                    tr("surface_lane direction must be forward, backward or both").to_string(),
                );
            }
            Ok(())
        }
        AiCommand::SurfaceChannels { channels, clear } => {
            if *clear != Some(true) && channels.is_none() {
                return Err(tr("surface_channels needs channels (or clear: true)").to_string());
            }
            if let Some(channels) = channels {
                if channels.len() > 10000 {
                    return Err(tr("too many surface channels").to_string());
                }
                for c in channels {
                    let max = match c.kind.as_str() {
                        "displacement" | "reaction" => 6,
                        "member_force" => 12,
                        "plate_centroid" => 8,
                        _ => {
                            return Err(tr(
                                "channel kind must be displacement, reaction, member_force or plate_centroid",
                            )
                            .to_string());
                        }
                    };
                    if c.component >= max {
                        return Err(tr("channel component out of range for its kind").to_string());
                    }
                }
            }
            Ok(())
        }
        AiCommand::UserSurfaceLoad {
            name,
            q_kn_m2,
            p_kn,
            wheel_track,
        } => {
            if name
                .as_ref()
                .is_some_and(|n| n.trim().is_empty() || n.len() > 128)
            {
                return Err(tr("user_surface_load name must be 1-128 chars").to_string());
            }
            if !q_kn_m2.is_finite() || *q_kn_m2 < 0.0 || !p_kn.is_finite() || *p_kn < 0.0 {
                return Err(
                    tr("user_surface_load q_kn_m2 / p_kn must be finite and >= 0").to_string(),
                );
            }
            if wheel_track.is_some_and(|w| !w.is_finite() || w <= 0.0 || w > 5.0) {
                return Err(tr("wheel_track must be within (0, 5] m").to_string());
            }
            Ok(())
        }
        AiCommand::SetAnalysis { .. } => validate_set_analysis(cmd),
        AiCommand::CreateCombination { name, terms, r#ref } => {
            check_combo_name(name)?;
            check_terms(terms)?;
            check_ref_name(r#ref)
        }
        AiCommand::ModifyCombination {
            combination_id,
            name,
            new_name,
            terms,
        } => {
            if combination_id.is_none() && name.is_none() {
                return Err(tr("modify_combination needs combination_id or name").to_string());
            }
            if new_name.is_none() && terms.is_none() {
                return Err(tr("modify_combination needs new_name and/or terms").to_string());
            }
            if let Some(n) = new_name {
                check_combo_name(n)?;
            }
            if let Some(t) = terms {
                check_terms(t)?;
            }
            Ok(())
        }
        AiCommand::DeleteCombination {
            combination_id,
            name,
        } => {
            if combination_id.is_none() && name.is_none() {
                return Err(tr("delete_combination needs combination_id or name").to_string());
            }
            Ok(())
        }
        AiCommand::LinearArray {
            elements,
            plates,
            nodes,
            dx,
            dy,
            dz,
            count,
            ..
        } => {
            check_array_selection(elements.len(), plates.len(), nodes.len())?;
            for (v, n) in [(dx, "dx"), (dy, "dy"), (dz, "dz")] {
                finite(*v, n, MAX_COORD)?;
            }
            if *dx == 0.0 && *dy == 0.0 && *dz == 0.0 {
                return Err(tr("linear_array spacing must be non-zero").to_string());
            }
            check_array_count(*count)
        }
        AiCommand::PolarArray {
            elements,
            plates,
            nodes,
            center,
            axis,
            angle_deg,
            count,
            ..
        } => {
            check_array_selection(elements.len(), plates.len(), nodes.len())?;
            if !angle_deg.is_finite() || *angle_deg == 0.0 || angle_deg.abs() > 3600.0 {
                return Err(tr("angle_deg must be non-zero within ±3600").to_string());
            }
            for v in center.iter().flatten().chain(axis.iter().flatten()) {
                finite(*v, "center/axis", MAX_COORD)?;
            }
            if let Some(a) = axis
                && a.iter().all(|c| *c == 0.0)
            {
                return Err(tr("axis must be non-zero").to_string());
            }
            check_array_count(*count)
        }
        AiCommand::MirrorSelection {
            elements,
            plates,
            nodes,
            plane,
            offset,
            ..
        } => {
            check_array_selection(elements.len(), plates.len(), nodes.len())?;
            match plane.as_str() {
                "xy" | "xz" | "yz" => {}
                other => {
                    return Err(trf!(
                        "unknown mirror plane \"{other}\" (xy/xz/yz)",
                        "未知镜像平面“{other}”（xy/xz/yz）"
                    ));
                }
            }
            if let Some(o) = offset {
                finite(*o, "offset", MAX_COORD)?;
            }
            Ok(())
        }
        AiCommand::MoveGrid {
            grid_id,
            label,
            position_m,
            tolerance_m,
            ..
        } => {
            if grid_id.is_none() && label.is_none() {
                return Err(tr("move_grid needs grid_id or label").to_string());
            }
            finite(*position_m, "position_m", MAX_COORD)?;
            if let Some(t) = tolerance_m
                && !(t.is_finite() && (0.0..=1.0).contains(t))
            {
                return Err(tr("tolerance_m must be within 0–1 m").to_string());
            }
            Ok(())
        }
        AiCommand::SetStoreyHeight {
            storey_id,
            name,
            height_m,
            mode,
        } => {
            if storey_id.is_none() && name.is_none() {
                return Err(tr("set_storey_height needs storey_id or name").to_string());
            }
            if !(height_m.is_finite() && *height_m > 0.0 && *height_m <= 1000.0) {
                return Err(tr("height_m must be within (0, 1000]").to_string());
            }
            match mode.as_deref() {
                None | Some("this_and_above") | Some("floor_only") => Ok(()),
                Some(other) => Err(trf!(
                    "unknown set_storey_height mode \"{other}\" (this_and_above/floor_only)",
                    "未知 set_storey_height 模式“{other}”（this_and_above/floor_only）"
                )),
            }
        }
        AiCommand::CopyStoreys {
            storey_id,
            name,
            heights_m,
        } => {
            if storey_id.is_none() && name.is_none() {
                return Err(tr("copy_storeys needs storey_id or name").to_string());
            }
            if heights_m.is_empty() || heights_m.len() > 200 {
                return Err(tr("heights_m must list 1–200 storey heights").to_string());
            }
            if heights_m
                .iter()
                .any(|h| !(h.is_finite() && *h > 0.0 && *h <= 1000.0))
            {
                return Err(tr("every heights_m entry must be within (0, 1000]").to_string());
            }
            Ok(())
        }
        AiCommand::ImportTable {
            template,
            text,
            unit_scale,
            on_error,
        } => {
            match template.as_str() {
                "nodes" | "elements" => {}
                other => {
                    return Err(trf!(
                        "unknown import_table template \"{other}\" (nodes/elements; sections/materials/loads tables and DXF/IFC files are GUI-only)",
                        "未知 import_table 模板“{other}”（nodes/elements；截面/材料/荷载表与 DXF/IFC 文件仅 GUI 可导入）"
                    ));
                }
            }
            if text.trim().is_empty() || text.len() > 200_000 {
                return Err(tr("import_table text must be 1–200000 characters").to_string());
            }
            if let Some(u) = unit_scale
                && !(u.is_finite() && *u > 0.0 && *u <= 1.0e6)
            {
                return Err(tr("unit_scale must be within (0, 1e6]").to_string());
            }
            match on_error.as_deref() {
                None | Some("abort") | Some("skip") => Ok(()),
                Some(other) => Err(trf!(
                    "unknown import_table on_error \"{other}\" (abort/skip)",
                    "未知 import_table on_error“{other}”（abort/skip）"
                )),
            }
        }
        AiCommand::ImportMgt { text, mode } => {
            if text.trim().is_empty() || text.len() > 2_000_000 {
                return Err(tr("import_mgt text must be 1–2000000 characters").to_string());
            }
            match mode.as_deref() {
                None | Some("merge") | Some("replace") => Ok(()),
                Some(other) => Err(trf!(
                    "unknown import_mgt mode \"{other}\" (merge/replace)",
                    "未知 import_mgt mode“{other}”（merge/replace）"
                )),
            }
        }
        AiCommand::ExportMgt {}
        | AiCommand::ExportMidasJson {}
        | AiCommand::SaveResults {}
        | AiCommand::LoadResults {} => Ok(()),
        AiCommand::CreateStructureGroup { name, elements } => {
            check_group_name(name)?;
            check_id_list(elements.len())
        }
        AiCommand::CreateBoundaryGroup { name, nodes } => {
            check_group_name(name)?;
            check_id_list(nodes.len())
        }
        AiCommand::CreateLoadGroup { name, case_ids } => {
            check_group_name(name)?;
            check_id_list(case_ids.len())
        }
        AiCommand::ChangeGroup {
            kind,
            target,
            nodes,
            case_ids,
            ..
        } => {
            check_group_name(target)?;
            match kind.as_str() {
                "boundary" => {
                    if !case_ids.is_empty() {
                        return Err(trf!(
                            "change_group boundary takes nodes, not case_ids",
                            "change_group boundary 应传 nodes，不要传 case_ids"
                        ));
                    }
                    check_id_list(nodes.len())
                }
                "load" => {
                    if !nodes.is_empty() {
                        return Err(trf!(
                            "change_group load takes case_ids, not nodes",
                            "change_group load 应传 case_ids，不要传 nodes"
                        ));
                    }
                    check_id_list(case_ids.len())
                }
                other => Err(trf!(
                    "unknown change_group kind \"{other}\" (boundary/load)",
                    "未知 change_group kind“{other}”（boundary/load）"
                )),
            }
        }
        AiCommand::CreateStage {
            name,
            duration_days,
            elements_on,
            elements_off,
            boundaries_on,
            boundaries_off,
            loads_on,
            loads_off,
            extra_steps_days,
        } => {
            check_group_name(name)?;
            if !(duration_days.is_finite() && (0.0..=36500.0).contains(duration_days)) {
                return Err(tr("duration_days must be within 0–36500").to_string());
            }
            for a in elements_on {
                check_group_name(&a.group)?;
                if let Some(age) = a.age_days
                    && !(age.is_finite() && age > 0.0 && age <= 36500.0)
                {
                    return Err(tr("age_days must be within (0, 36500]").to_string());
                }
            }
            for list in [
                elements_off,
                boundaries_on,
                boundaries_off,
                loads_on,
                loads_off,
            ] {
                if list.len() > 200 {
                    return Err(tr("stage group lists are capped at 200 entries").to_string());
                }
                for n in list {
                    check_group_name(n)?;
                }
            }
            if extra_steps_days.len() > 200
                || extra_steps_days
                    .iter()
                    .any(|t| !(t.is_finite() && *t > 0.0 && *t <= *duration_days))
            {
                return Err(tr("extra_steps_days must lie within (0, duration_days]").to_string());
            }
            Ok(())
        }
        AiCommand::DeleteStage { name } => check_group_name(name),
        AiCommand::SetMesh { .. } => validate_set_mesh(cmd),
        AiCommand::GenerateMesh { .. } => validate_generate_mesh(cmd),
        AiCommand::SetDesign { .. } => validate_set_design(cmd),
        AiCommand::RunDesign { kind } => check_design_kind(kind),
        AiCommand::QueryDesign { kind, ids, top_n } => {
            if let Some(k) = kind {
                check_design_kind(k)?;
            }
            if let Some(ids) = ids {
                check_id_list(ids.len())?;
            }
            if let Some(n) = top_n
                && (*n == 0 || *n > 200)
            {
                return Err(tr("top_n must be within 1–200").to_string());
            }
            Ok(())
        }
        AiCommand::TimeFunction {
            name,
            unit,
            outside,
            points,
            delete,
        } => {
            check_group_name(name)?;
            if let Some(u) = unit
                && !matches!(u.as_str(), "dimensionless" | "g" | "mps2")
            {
                return Err(trf!(
                    "unknown time_function unit \"{u}\" (dimensionless/g/mps2)",
                    "未知 time_function unit“{u}”（dimensionless/g/mps2）"
                ));
            }
            if let Some(o) = outside
                && !matches!(o.as_str(), "zero" | "hold")
            {
                return Err(trf!(
                    "unknown time_function outside \"{o}\" (zero/hold)",
                    "未知 time_function outside“{o}”（zero/hold）"
                ));
            }
            if delete != &Some(true) {
                match points {
                    Some(pts) if !pts.is_empty() && pts.len() <= 200_000 => {
                        // Ordering / finiteness: reuse the model
                        // validation so AI and GUI agree exactly.
                        let f = crate::dynamic_loads::TimeFunction {
                            id: 0,
                            name: name.clone(),
                            unit: Default::default(),
                            outside: Default::default(),
                            points: pts.clone(),
                            source: String::new(),
                        };
                        f.validate()?;
                    }
                    _ => {
                        return Err(tr(
                            "time_function needs points [[t, value], ...] (1..=200000)",
                        )
                        .to_string());
                    }
                }
            }
            Ok(())
        }
        AiCommand::DynamicNodalLoad {
            id,
            node,
            function,
            factor,
            fx,
            fy,
            fz,
            mx,
            my,
            mz,
            delete,
            ..
        } => {
            if delete == &Some(true) {
                if id.is_none() {
                    return Err(tr("dynamic_nodal_load delete needs id").to_string());
                }
                return Ok(());
            }
            if id.is_none() && (node.is_none() || function.is_none()) {
                return Err(
                    tr("dynamic_nodal_load needs node and function (or id to update)").to_string(),
                );
            }
            if let Some(f) = factor
                && !(f.is_finite() && f.abs() <= MAX_LOAD)
            {
                return Err(trf!(
                    "dynamic_nodal_load factor must be finite within ±{MAX_LOAD}",
                    "dynamic_nodal_load factor 必须为有限值且在 ±{MAX_LOAD} 内"
                ));
            }
            for (v, n) in [
                (fx, "fx"),
                (fy, "fy"),
                (fz, "fz"),
                (mx, "mx"),
                (my, "my"),
                (mz, "mz"),
            ] {
                if let Some(v) = v {
                    finite(*v, n, MAX_LOAD)?;
                }
            }
            Ok(())
        }
        AiCommand::TimeVaryingStaticLoad {
            id,
            case_id,
            case,
            function,
            factor,
            delete,
            ..
        } => {
            if delete == &Some(true) {
                if id.is_none() {
                    return Err(tr("time_varying_static_load delete needs id").to_string());
                }
                return Ok(());
            }
            if id.is_none() && ((case_id.is_none() && case.is_none()) || function.is_none()) {
                return Err(tr(
                    "time_varying_static_load needs case_id or case, and function (or id to update)",
                )
                .to_string());
            }
            if let Some(f) = factor
                && !(f.is_finite() && f.abs() <= MAX_LOAD)
            {
                return Err(trf!(
                    "time_varying_static_load factor must be finite within ±{MAX_LOAD}",
                    "time_varying_static_load factor 必须为有限值且在 ±{MAX_LOAD} 内"
                ));
            }
            Ok(())
        }
        AiCommand::ResultFunction {
            name,
            channel,
            node,
            dir,
            member,
            end,
            delete,
        } => {
            check_group_name(name)?;
            if let Some(c) = channel
                && !matches!(
                    c.as_str(),
                    "disp"
                        | "vel"
                        | "accel_rel"
                        | "accel_abs"
                        | "base_shear"
                        | "member_force"
                        | "reaction"
                        | "general_link_force"
                )
            {
                return Err(trf!(
                    "unknown result_function channel \"{c}\" (disp/vel/accel_rel/accel_abs/base_shear/member_force/reaction/general_link_force)",
                    "未知 result_function channel“{c}”（disp/vel/accel_rel/accel_abs/base_shear/member_force/reaction/general_link_force）"
                ));
            }
            if let Some(d) = dir
                && !matches!(
                    d.as_str(),
                    "dx" | "dy"
                        | "dz"
                        | "rx"
                        | "ry"
                        | "rz"
                        | "n"
                        | "vy"
                        | "vz"
                        | "t"
                        | "my"
                        | "mz"
                        | "fx"
                        | "fy"
                        | "fz"
                        | "mx"
                )
            {
                return Err(trf!(
                    "unknown result_function dir \"{d}\" (dx/dy/dz/rx/ry/rz or n/vy/vz/t/my/mz or fx/fy/fz/mx/my/mz)",
                    "未知 result_function dir“{d}”（dx/dy/dz/rx/ry/rz 或 n/vy/vz/t/my/mz 或 fx/fy/fz/mx/my/mz）"
                ));
            }
            if let Some(e) = end
                && !matches!(e.as_str(), "i" | "j")
            {
                return Err(trf!(
                    "unknown result_function end \"{e}\" (i/j)",
                    "未知 result_function end“{e}”（i/j）"
                ));
            }
            let _ = (node, member, delete);
            Ok(())
        }
        AiCommand::ConcurrentResultGroup {
            name,
            governing,
            members,
            delete,
        } => {
            check_group_name(name)?;
            if delete != &Some(true) {
                match members {
                    Some(ms) if !ms.is_empty() && ms.len() <= 200 => {
                        for m in ms {
                            check_group_name(m)?;
                        }
                    }
                    _ => {
                        return Err(tr(
                            "concurrent_result_group needs members [result-function names] (1..=200)",
                        )
                        .to_string());
                    }
                }
                if governing.is_none() {
                    return Err(tr(
                        "concurrent_result_group needs governing (result-function name)",
                    )
                    .to_string());
                }
            }
            Ok(())
        }
        AiCommand::VehicleClass {
            name,
            mode,
            entries,
            delete,
        } => {
            if name
                .as_ref()
                .is_some_and(|n| n.trim().is_empty() || n.len() > 128)
            {
                return Err(tr("vehicle_class name must be 1-128 chars").to_string());
            }
            if mode
                .as_deref()
                .is_some_and(|m| !matches!(m, "envelope" | "weighted_sum"))
            {
                return Err(tr("vehicle_class mode must be envelope or weighted_sum").to_string());
            }
            if *delete != Some(true)
                && entries
                    .as_ref()
                    .is_none_or(|v| v.is_empty() || v.len() > 100)
            {
                return Err(tr("vehicle_class needs a non-empty entries list").to_string());
            }
            if let Some(entries) = entries {
                for e in entries {
                    if e.vehicle.trim().is_empty()
                        || e.factor.is_some_and(|f| !f.is_finite() || f < 0.0)
                    {
                        return Err(tr(
                            "vehicle_class entries need a vehicle name and factor >= 0",
                        )
                        .to_string());
                    }
                }
            }
            Ok(())
        }
        AiCommand::LaneSupport {
            name,
            lane,
            node,
            scope,
            width,
            span_ref,
            coefficient,
            min_factor,
            delete,
            ..
        } => {
            if name
                .as_ref()
                .is_some_and(|n| n.trim().is_empty() || n.len() > 128)
            {
                return Err(tr("lane_support name must be 1-128 chars").to_string());
            }
            if scope
                .as_deref()
                .is_some_and(|sc| !matches!(sc, "negative_moment" | "all_forces" | "reaction"))
            {
                return Err(tr(
                    "lane_support scope must be negative_moment, all_forces or reaction",
                )
                .to_string());
            }
            if *delete != Some(true) && (lane.is_none() || node.is_none()) {
                return Err(tr("lane_support needs lane (name) and node").to_string());
            }
            let fin = |v: &Option<f64>| v.is_none_or(|x| x.is_finite());
            if !fin(width)
                || !fin(span_ref)
                || !fin(coefficient)
                || !fin(min_factor)
                || width.is_some_and(|w| w < 0.0)
                || span_ref.is_some_and(|w| w < 0.0)
                || min_factor.is_some_and(|f| !(0.0..=1.0).contains(&f))
            {
                return Err(tr("lane_support coefficients out of range (partial)").to_string());
            }
            Ok(())
        }
        AiCommand::ReactionPosition {
            name,
            lane,
            node,
            angle_deg,
            delete,
            ..
        } => {
            if name
                .as_ref()
                .is_some_and(|n| n.trim().is_empty() || n.len() > 128)
            {
                return Err(tr("reaction_position name must be 1-128 chars").to_string());
            }
            if *delete != Some(true) && (lane.is_none() || node.is_none()) {
                return Err(tr("reaction_position needs lane (name) and node").to_string());
            }
            if angle_deg.is_some_and(|a| !a.is_finite()) {
                return Err(tr("reaction_position angle_deg must be finite").to_string());
            }
            Ok(())
        }
        AiCommand::QueryMovingOptimization {
            case,
            kind,
            component,
            ..
        } => {
            if case.trim().is_empty() {
                return Err(tr("query_moving_optimization needs a case name").to_string());
            }
            if kind
                .as_deref()
                .is_some_and(|k| !matches!(k, "reaction" | "displacement" | "member_force"))
            {
                return Err(tr(
                    "query_moving_optimization kind must be reaction, displacement or member_force",
                )
                .to_string());
            }
            if component.is_some_and(|c| c >= 12) {
                return Err(tr("query_moving_optimization component out of range").to_string());
            }
            Ok(())
        }
        AiCommand::QuerySanity { top_n } => {
            if let Some(n) = top_n
                && (*n == 0 || *n > 200)
            {
                return Err(tr("top_n must be within 1–200").to_string());
            }
            Ok(())
        }
        AiCommand::CreateTemplate { .. } => validate_create_template(cmd),
        AiCommand::RunAnalysis { kind } => match kind.as_deref() {
            None | Some("static") | Some("nonlinear") | Some("pushover") | Some("time_history") => {
                Ok(())
            }
            Some(other) => Err(trf!(
                "unknown run_analysis kind \"{other}\" (static/nonlinear/pushover/time_history)",
                "未知 run_analysis 类型“{other}”（static/nonlinear/pushover/time_history）"
            )),
        },
        AiCommand::CreateSection { name, shape, .. } => {
            check_group_name(name)?;
            match shape.as_str() {
                "i" | "box" | "channel" | "angle" | "tee" | "pipe" | "rect" | "circle" | "db" => {
                    Ok(())
                }
                other => Err(trf!(
                    "unknown create_section shape \"{other}\" (i/box/channel/angle/tee/pipe/rect/circle/db)",
                    "未知 create_section shape“{other}”（i/box/channel/angle/tee/pipe/rect/circle/db）"
                )),
            }
        }
        AiCommand::CreateMaterial { name, .. } => check_group_name(name),
        AiCommand::ToolboxCheck { system, shape, .. } => {
            match system.as_str() {
                "steel" | "rc" => {}
                other => {
                    return Err(trf!(
                        "unknown toolbox_check system \"{other}\" (steel/rc)",
                        "未知 toolbox_check system“{other}”（steel/rc）"
                    ));
                }
            }
            if let Some(sh) = shape {
                let ok = match system.as_str() {
                    "steel" => matches!(
                        sh.as_str(),
                        "i" | "box"
                            | "channel"
                            | "angle"
                            | "tee"
                            | "pipe"
                            | "rect"
                            | "circle"
                            | "other"
                    ),
                    _ => matches!(sh.as_str(), "rect" | "tee" | "i" | "circular"),
                };
                if !ok {
                    return Err(trf!(
                        "unknown toolbox_check shape \"{sh}\" for system {system}",
                        "toolbox_check shape“{sh}”不适用于 system {system}"
                    ));
                }
            }
            Ok(())
        }
        AiCommand::ModelSummary {} => Ok(()),
    }
}

fn check_group_name(name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(tr("group / stage name must be 1–100 characters").to_string());
    }
    Ok(())
}

fn check_design_kind(kind: &str) -> Result<(), String> {
    if DESIGN_KINDS.contains(&kind) {
        Ok(())
    } else {
        Err(trf!(
            "unknown design kind \"{kind}\" (steel/concrete/steel_intl/timber/seismic/composite/building/bridge/connections/psc)",
            "未知设计类型“{kind}”（steel/concrete/steel_intl/timber/seismic/composite/building/bridge/connections/psc）"
        ))
    }
}

fn check_mesh_values(
    target_size_m: Option<f64>,
    min_angle_deg: Option<f64>,
    max_nodes: Option<u32>,
) -> Result<(), String> {
    if let Some(v) = target_size_m
        && !(v.is_finite() && v > 0.0 && v <= 1000.0)
    {
        return Err(tr("target_size_m must be within (0, 1000]").to_string());
    }
    if let Some(v) = min_angle_deg
        && !(v.is_finite() && (0.0..=35.0).contains(&v))
    {
        return Err(tr("min_angle_deg must be within 0–35").to_string());
    }
    if let Some(n) = max_nodes
        && !(10..=500_000).contains(&n)
    {
        return Err(tr("max_nodes must be within 10–500000").to_string());
    }
    Ok(())
}

fn validate_set_mesh(cmd: &AiCommand) -> Result<(), String> {
    let AiCommand::SetMesh {
        target_size_m,
        min_angle_deg,
        max_nodes,
        smooth_iterations,
        adaptive_fraction,
        reset,
    } = cmd
    else {
        unreachable!()
    };
    if target_size_m.is_none()
        && min_angle_deg.is_none()
        && max_nodes.is_none()
        && smooth_iterations.is_none()
        && adaptive_fraction.is_none()
        && *reset != Some(true)
    {
        return Err(tr("set_mesh needs at least one setting (or reset)").to_string());
    }
    check_mesh_values(*target_size_m, *min_angle_deg, *max_nodes)?;
    if let Some(n) = smooth_iterations
        && *n > 200
    {
        return Err(tr("smooth_iterations must be within 0–200").to_string());
    }
    if let Some(v) = adaptive_fraction
        && !(v.is_finite() && (0.0..=1.0).contains(v))
    {
        return Err(tr("adaptive_fraction must be within 0–1").to_string());
    }
    Ok(())
}

fn validate_generate_mesh(cmd: &AiCommand) -> Result<(), String> {
    let AiCommand::GenerateMesh {
        kind,
        corners,
        nx,
        ny,
        polygon,
        holes,
        plane,
        offset_m,
        target_size_m,
        min_angle_deg,
        max_nodes,
        origin,
        size_m,
        divisions,
        thickness_m,
        triangles,
        material_id: _,
    } = cmd
    else {
        unreachable!()
    };
    let relevant: &[&str] = match kind.as_str() {
        "area" => &["corners", "nx", "ny", "thickness_m", "triangles"],
        "free" => &[
            "polygon",
            "holes",
            "plane",
            "offset_m",
            "target_size_m",
            "min_angle_deg",
            "max_nodes",
            "thickness_m",
        ],
        "box" => &["origin", "size_m", "divisions"],
        other => {
            return Err(trf!(
                "unknown generate_mesh kind \"{other}\" (area/free/box)",
                "未知 generate_mesh 类型“{other}”（area/free/box）"
            ));
        }
    };
    let present: [(&str, bool); 15] = [
        ("corners", corners.is_some()),
        ("nx", nx.is_some()),
        ("ny", ny.is_some()),
        ("polygon", polygon.is_some()),
        ("holes", holes.is_some()),
        ("plane", plane.is_some()),
        ("offset_m", offset_m.is_some()),
        ("target_size_m", target_size_m.is_some()),
        ("min_angle_deg", min_angle_deg.is_some()),
        ("max_nodes", max_nodes.is_some()),
        ("origin", origin.is_some()),
        ("size_m", size_m.is_some()),
        ("divisions", divisions.is_some()),
        ("thickness_m", thickness_m.is_some()),
        ("triangles", triangles.is_some()),
    ];
    for (field, is_present) in present {
        if is_present && !relevant.contains(&field) {
            return Err(trf!(
                "field \"{field}\" does not apply to generate_mesh kind \"{kind}\"",
                "字段“{field}”不适用于 generate_mesh 类型“{kind}”"
            ));
        }
    }
    if let Some(t) = thickness_m
        && !(t.is_finite() && *t > 0.0 && *t <= 10.0)
    {
        return Err(tr("thickness_m must be within (0, 10]").to_string());
    }
    match kind.as_str() {
        "area" => {
            let corners = corners.as_ref().ok_or_else(|| {
                tr("generate_mesh area needs corners [4 node ids/refs]").to_string()
            })?;
            if corners.len() != 4 {
                return Err(tr("generate_mesh area needs exactly 4 corners").to_string());
            }
            for (v, n) in [(nx, "nx"), (ny, "ny")] {
                if let Some(v) = v
                    && !(1..=500).contains(v)
                {
                    return Err(trf!("{n} must be within 1–500", "{n} 必须在 1–500 内"));
                }
            }
            let cells = nx.unwrap_or(4) as u64 * ny.unwrap_or(4) as u64;
            if cells > 100_000 {
                return Err(tr("generate_mesh area is capped at 100000 cells").to_string());
            }
        }
        "free" => {
            let polygon = polygon
                .as_ref()
                .ok_or_else(|| tr("generate_mesh free needs polygon [[x,y],…]").to_string())?;
            let check_ring = |ring: &[[f64; 2]]| -> Result<(), String> {
                if !(3..=1000).contains(&ring.len()) {
                    return Err(tr("mesh polygon rings need 3–1000 points").to_string());
                }
                for pt in ring {
                    finite(pt[0], "polygon x", MAX_COORD)?;
                    finite(pt[1], "polygon y", MAX_COORD)?;
                }
                Ok(())
            };
            check_ring(polygon)?;
            if let Some(holes) = holes {
                if holes.len() > 50 {
                    return Err(tr("generate_mesh free is capped at 50 holes").to_string());
                }
                for hole in holes {
                    check_ring(hole)?;
                }
            }
            match plane.as_deref() {
                None | Some("xy") | Some("xz") | Some("yz") => {}
                Some(other) => {
                    return Err(trf!(
                        "unknown mesh plane \"{other}\" (xy/xz/yz)",
                        "未知网格平面“{other}”（xy/xz/yz）"
                    ));
                }
            }
            if let Some(o) = offset_m {
                finite(*o, "offset_m", MAX_COORD)?;
            }
            check_mesh_values(*target_size_m, *min_angle_deg, *max_nodes)?;
        }
        _ => {
            // box
            let size = size_m
                .ok_or_else(|| tr("generate_mesh box needs size_m [dx,dy,dz]").to_string())?;
            if size
                .iter()
                .any(|v| !(v.is_finite() && *v > 0.0 && *v <= 1000.0))
            {
                return Err(tr("size_m entries must be within (0, 1000]").to_string());
            }
            if let Some(o) = origin {
                for v in o {
                    finite(*v, "origin", MAX_COORD)?;
                }
            }
            let div = divisions.unwrap_or([2, 2, 2]);
            if div.iter().any(|d| !(1..=200).contains(d)) {
                return Err(tr("divisions entries must be within 1–200").to_string());
            }
            if div.iter().map(|d| *d as u64).product::<u64>() > 100_000 {
                return Err(tr("generate_mesh box is capped at 100000 solids").to_string());
            }
        }
    }
    Ok(())
}

fn validate_set_design(cmd: &AiCommand) -> Result<(), String> {
    let AiCommand::SetDesign {
        kind,
        combos_uls,
        combos_sls,
        combos_quasi,
        coefficients,
        reset_coefficients,
    } = cmd
    else {
        unreachable!()
    };
    check_design_kind(kind)?;
    // Combination roles per kind (mirrors the design dialogs).
    let sls_ok = matches!(kind.as_str(), "steel" | "steel_intl" | "timber");
    let quasi_ok = matches!(kind.as_str(), "concrete" | "building");
    if combos_sls.is_some() && !sls_ok {
        return Err(trf!(
            "combos_sls does not apply to design kind \"{kind}\"",
            "combos_sls 不适用于设计类型“{kind}”"
        ));
    }
    if combos_quasi.is_some() && !quasi_ok {
        return Err(trf!(
            "combos_quasi does not apply to design kind \"{kind}\"",
            "combos_quasi 不适用于设计类型“{kind}”"
        ));
    }
    for list in [combos_uls, combos_sls, combos_quasi].into_iter().flatten() {
        if list.len() > MAX_IDS {
            return Err(tr("combination id list too long").to_string());
        }
    }
    if let Some(coeffs) = coefficients {
        if coeffs.is_empty() || coeffs.len() > 100 {
            return Err(tr("coefficients must list 1–100 entries").to_string());
        }
        for (k, v) in coeffs {
            if k.is_empty() || k.len() > 64 || !v.is_finite() || v.abs() > 1.0e6 {
                return Err(trf!(
                    "coefficient \"{k}\" must be a finite number within ±1e6",
                    "系数“{k}”必须是 ±1e6 内的有限数"
                ));
            }
        }
    }
    if combos_uls.is_none()
        && combos_sls.is_none()
        && combos_quasi.is_none()
        && coefficients.is_none()
        && *reset_coefficients != Some(true)
    {
        return Err(
            tr("set_design needs combos, coefficients and/or reset_coefficients").to_string(),
        );
    }
    Ok(())
}

fn check_lengths_m(list: &[f64], what: &str) -> Result<(), String> {
    if list.is_empty() || list.len() > 50 {
        return Err(trf!(
            "{what} must list 1–50 lengths",
            "{what} 必须列出 1–50 个长度"
        ));
    }
    if list
        .iter()
        .any(|v| !(v.is_finite() && *v > 0.0 && *v <= 1000.0))
    {
        return Err(trf!(
            "every {what} entry must be within (0, 1000] m",
            "{what} 的每一项必须在 (0, 1000] m 内"
        ));
    }
    Ok(())
}

fn validate_create_template(cmd: &AiCommand) -> Result<(), String> {
    let AiCommand::CreateTemplate {
        template,
        origin,
        x_bays_m,
        storeys_m,
        y_bays_m,
        spans_m,
        pier_height_m,
        divisions_per_span,
        span_m,
        height_m,
        panels,
        truss_kind,
        spacing_m,
        frames,
        base,
        ..
    } = cmd
    else {
        unreachable!()
    };
    let relevant: &[&str] = match template.as_str() {
        "frame" => &["x_bays_m", "storeys_m", "y_bays_m", "base"],
        "continuous_bridge" => &["spans_m", "pier_height_m", "divisions_per_span", "base"],
        "truss" => &["span_m", "height_m", "panels", "truss_kind"],
        "bent" => &["span_m", "height_m", "spacing_m", "frames", "base"],
        other => {
            return Err(trf!(
                "unknown template \"{other}\" (frame/continuous_bridge/truss/bent)",
                "未知模板“{other}”（frame/continuous_bridge/truss/bent）"
            ));
        }
    };
    let present: [(&str, bool); 13] = [
        ("x_bays_m", x_bays_m.is_some()),
        ("storeys_m", storeys_m.is_some()),
        ("y_bays_m", y_bays_m.is_some()),
        ("spans_m", spans_m.is_some()),
        ("pier_height_m", pier_height_m.is_some()),
        ("divisions_per_span", divisions_per_span.is_some()),
        ("span_m", span_m.is_some()),
        ("height_m", height_m.is_some()),
        ("panels", panels.is_some()),
        ("truss_kind", truss_kind.is_some()),
        ("spacing_m", spacing_m.is_some()),
        ("frames", frames.is_some()),
        ("base", base.is_some()),
    ];
    for (field, is_present) in present {
        if is_present && !relevant.contains(&field) {
            return Err(trf!(
                "field \"{field}\" does not apply to template \"{template}\"",
                "字段“{field}”不适用于模板“{template}”"
            ));
        }
    }
    if let Some(o) = origin {
        for v in o {
            finite(*v, "origin", MAX_COORD)?;
        }
    }
    match base.as_deref() {
        None | Some("fixed") | Some("pinned") | Some("free") => {}
        Some(other) => {
            return Err(trf!(
                "unknown base \"{other}\" (fixed/pinned/free)",
                "未知 base“{other}”（fixed/pinned/free）"
            ));
        }
    }
    match template.as_str() {
        "frame" => {
            check_lengths_m(x_bays_m.as_deref().unwrap_or(&[6.0, 6.0, 6.0]), "x_bays_m")?;
            check_lengths_m(
                storeys_m.as_deref().unwrap_or(&[4.5, 3.6, 3.6]),
                "storeys_m",
            )?;
            if let Some(y) = y_bays_m
                && !y.is_empty()
            {
                check_lengths_m(y, "y_bays_m")?;
            }
        }
        "continuous_bridge" => {
            check_lengths_m(spans_m.as_deref().unwrap_or(&[30.0, 45.0, 30.0]), "spans_m")?;
            if let Some(h) = pier_height_m
                && !(h.is_finite() && (0.0..=500.0).contains(h))
            {
                return Err(tr("pier_height_m must be within 0–500").to_string());
            }
            if let Some(d) = divisions_per_span
                && !(1..=100).contains(d)
            {
                return Err(tr("divisions_per_span must be within 1–100").to_string());
            }
        }
        "truss" => {
            for (v, n, dv) in [(span_m, "span_m", 24.0), (height_m, "height_m", 3.0)] {
                let v = v.unwrap_or(dv);
                if !(v.is_finite() && v > 0.0 && v <= 1000.0) {
                    return Err(trf!(
                        "{n} must be within (0, 1000]",
                        "{n} 必须在 (0, 1000] 内"
                    ));
                }
            }
            let panels = panels.unwrap_or(8);
            if !(2..=200).contains(&panels) {
                return Err(tr("panels must be within 2–200").to_string());
            }
            match truss_kind.as_deref() {
                None | Some("pratt") | Some("howe") | Some("warren") | Some("k") => {}
                Some(other) => {
                    return Err(trf!(
                        "unknown truss_kind \"{other}\" (pratt/howe/warren/k)",
                        "未知 truss_kind“{other}”（pratt/howe/warren/k）"
                    ));
                }
            }
            if matches!(
                truss_kind.as_deref(),
                None | Some("pratt") | Some("howe") | Some("k")
            ) && !panels.is_multiple_of(2)
            {
                return Err(tr("pratt/howe/k truss panels must be even").to_string());
            }
        }
        _ => {
            // bent
            for (v, n, dv) in [
                (span_m, "span_m", 18.0),
                (height_m, "height_m", 9.0),
                (spacing_m, "spacing_m", 6.0),
            ] {
                let v = v.unwrap_or(dv);
                if !(v.is_finite() && v > 0.0 && v <= 1000.0) {
                    return Err(trf!(
                        "{n} must be within (0, 1000]",
                        "{n} 必须在 (0, 1000] 内"
                    ));
                }
            }
            if let Some(f) = frames
                && !(1..=100).contains(f)
            {
                return Err(tr("frames must be within 1–100").to_string());
            }
        }
    }
    Ok(())
}

fn check_array_selection(elements: usize, plates: usize, nodes: usize) -> Result<(), String> {
    if elements + plates + nodes == 0 {
        return Err(tr("array / mirror needs elements, plates and/or nodes").to_string());
    }
    check_id_list(elements + plates + nodes)
}

fn check_array_count(count: u32) -> Result<(), String> {
    if count == 0 || count > 100 {
        return Err(tr("count must be within 1–100").to_string());
    }
    Ok(())
}

fn check_combo_name(name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(tr("combination name must be 1–100 characters").to_string());
    }
    Ok(())
}

fn check_terms(terms: &[ComboTermIn]) -> Result<(), String> {
    if terms.is_empty() {
        return Err(tr("terms must not be empty").to_string());
    }
    if terms.len() > 50 {
        return Err(tr("too many terms (max 50)").to_string());
    }
    for t in terms {
        if !t.factor.is_finite() || t.factor.abs() > 100.0 {
            return Err(tr("term factor must be finite within ±100").to_string());
        }
    }
    Ok(())
}

/// `set_analysis` shape: kind known, numeric ranges sane, and fields
/// irrelevant to the kind rejected (a hallucinated field must never
/// be silently ignored).
fn validate_set_analysis(cmd: &AiCommand) -> Result<(), String> {
    let AiCommand::SetAnalysis {
        kind,
        enabled,
        n_modes,
        max_iterations,
        tolerance,
        terms,
        control,
        steps,
        target_lambda,
        target_disp_m,
        pattern_case_id,
        gravity_case_id,
        control_node,
        control_dir,
        stage_mode,
        hinge_properties,
        hinge_assignments,
        inelastic_materials,
        fibre_material_set,
        plastic_materials,
        pm_mode,
        pm_reference_fy_mpa,
        pm_warn_ratio,
        pm_min_factor,
        energy_residual_threshold,
        hysteresis_unload_alpha,
        fibre_steel_unload_alpha,
        creep,
        shrinkage,
        auto_steps,
    } = cmd
    else {
        unreachable!()
    };
    let relevant: &[&str] = match kind.as_str() {
        "linear" => &["enabled"],
        "modal" => &["enabled", "n_modes", "max_iterations", "tolerance"],
        "buckling" => &["enabled", "n_modes", "terms"],
        "p_delta" => &["enabled", "max_iterations", "tolerance", "terms"],
        "nonlinear" => &[
            "control",
            "steps",
            "max_iterations",
            "tolerance",
            "target_lambda",
            "target_disp_m",
            "pattern_case_id",
            "gravity_case_id",
            "control_node",
            "control_dir",
            "stage_mode",
            "hinge_properties",
            "hinge_assignments",
            "inelastic_materials",
            "fibre_material_set",
            "plastic_materials",
            "pm_mode",
            "pm_reference_fy_mpa",
            "pm_warn_ratio",
            "pm_min_factor",
            "energy_residual_threshold",
            "hysteresis_unload_alpha",
            "fibre_steel_unload_alpha",
        ],
        "construction_stages" => &["enabled", "creep", "shrinkage", "auto_steps"],
        other => {
            return Err(trf!(
                "unknown analysis kind \"{other}\" (linear/p_delta/buckling/modal/nonlinear/construction_stages)",
                "未知分析类型“{other}”（linear/p_delta/buckling/modal/nonlinear/construction_stages）"
            ));
        }
    };
    let present: [(&str, bool); 29] = [
        ("enabled", enabled.is_some()),
        ("n_modes", n_modes.is_some()),
        ("max_iterations", max_iterations.is_some()),
        ("tolerance", tolerance.is_some()),
        ("terms", terms.is_some()),
        ("control", control.is_some()),
        ("steps", steps.is_some()),
        ("target_lambda", target_lambda.is_some()),
        ("target_disp_m", target_disp_m.is_some()),
        ("pattern_case_id", pattern_case_id.is_some()),
        ("gravity_case_id", gravity_case_id.is_some()),
        ("control_node", control_node.is_some()),
        ("control_dir", control_dir.is_some()),
        ("stage_mode", stage_mode.is_some()),
        ("hinge_properties", hinge_properties.is_some()),
        ("hinge_assignments", hinge_assignments.is_some()),
        ("inelastic_materials", inelastic_materials.is_some()),
        ("fibre_material_set", fibre_material_set.is_some()),
        ("plastic_materials", plastic_materials.is_some()),
        ("pm_mode", pm_mode.is_some()),
        ("pm_reference_fy_mpa", pm_reference_fy_mpa.is_some()),
        ("pm_warn_ratio", pm_warn_ratio.is_some()),
        ("pm_min_factor", pm_min_factor.is_some()),
        (
            "energy_residual_threshold",
            energy_residual_threshold.is_some(),
        ),
        ("hysteresis_unload_alpha", hysteresis_unload_alpha.is_some()),
        (
            "fibre_steel_unload_alpha",
            fibre_steel_unload_alpha.is_some(),
        ),
        ("creep", creep.is_some()),
        ("shrinkage", shrinkage.is_some()),
        ("auto_steps", auto_steps.is_some()),
    ];
    for (field, is_present) in present {
        if is_present && !relevant.contains(&field) {
            return Err(trf!(
                "field \"{field}\" does not apply to analysis kind \"{kind}\"",
                "字段“{field}”不适用于分析类型“{kind}”"
            ));
        }
    }
    if kind == "linear" && *enabled == Some(false) {
        return Err(
            tr("linear static analysis is the baseline and cannot be disabled").to_string(),
        );
    }
    if let Some(n) = n_modes
        && (*n == 0 || *n > 500)
    {
        return Err(tr("n_modes must be within 1–500").to_string());
    }
    if let Some(n) = max_iterations
        && (*n == 0 || *n > 100_000)
    {
        return Err(tr("max_iterations must be within 1–100000").to_string());
    }
    if let Some(t) = tolerance
        && (!t.is_finite() || *t <= 0.0 || *t >= 1.0)
    {
        return Err(tr("tolerance must be within (0, 1)").to_string());
    }
    if let Some(m) = pm_mode
        && !matches!(m.as_str(), "coupled" | "check" | "off")
    {
        return Err(trf!(
            "pm_mode must be coupled/check/off, got \"{m}\"",
            "pm_mode 须为 coupled/check/off，当前“{m}”"
        ));
    }
    if let Some(t) = terms {
        check_terms(t)?;
    }
    if let Some(c) = control
        && !matches!(c.as_str(), "load" | "displacement" | "arc_length")
    {
        return Err(trf!(
            "unknown nonlinear control \"{c}\" (load/displacement/arc_length)",
            "未知非线性控制“{c}”（load/displacement/arc_length）"
        ));
    }
    if let Some(n) = steps
        && (*n == 0 || *n > 10_000)
    {
        return Err(tr("steps must be within 1–10000").to_string());
    }
    if let Some(v) = target_lambda {
        finite(*v, "target_lambda", 1.0e4)?;
    }
    if let Some(v) = target_disp_m {
        finite(*v, "target_disp_m", 1.0e4)?;
    }
    if let Some(d) = control_dir
        && !matches!(d.as_str(), "x" | "y" | "z")
    {
        return Err(tr("control_dir must be x, y or z").to_string());
    }
    if let Some(n) = auto_steps
        && (*n == 0 || *n > 1000)
    {
        return Err(tr("auto_steps must be within 1–1000").to_string());
    }
    Ok(())
}

fn check_id_list(len: usize) -> Result<(), String> {
    if len == 0 {
        return Err(tr("id list is empty").to_string());
    }
    if len > MAX_IDS {
        return Err(trf!(
            "id list too long ({}, max {})",
            "编号列表过长（{}，上限 {}）",
            len,
            MAX_IDS
        ));
    }
    Ok(())
}

// ── Atomic application ─────────────────────────────────────────────────

/// W1 view-state effect of a batch (V2 surfaces): applied by the
/// UI on confirm, like `mesh_settings` (project views / display
/// state, not in the undo stack — partial, labelled in the line).
#[derive(Debug, Clone, PartialEq)]
pub enum ViewEffect {
    /// Per-structure-group member alpha (`None` = clear entry).
    GroupAlpha { group: String, alpha: Option<f64> },
    /// Solid isosurface display settings.
    Isosurface {
        enabled: Option<bool>,
        /// Outer `Some` = set; inner `None` = legend midpoint.
        level: Option<Option<f64>>,
        alpha: Option<f64>,
    },
    /// Named plane define/update (`ucs: None` = delete).
    NamedPlane {
        name: String,
        ucs: Option<structural_model::ucs::Ucs>,
    },
}

/// EXT1 `.aps` result-file operation requested by a batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultFileOp {
    Save,
    Load,
}

/// Outcome of applying a batch to a (cloned) model.
#[derive(Debug, Clone, PartialEq)]
pub struct ApplyOutcome {
    /// One human-readable line per command (preview / execution log).
    pub lines: Vec<String>,
    /// The batch asked to run an analysis: `static` / `nonlinear`.
    pub run_analysis: Option<String>,
    /// The batch asked to run a design check (round 3): design kind.
    pub run_design: Option<String>,
    /// New free-mesh settings from `set_mesh` (round 3), to store
    /// with the project views on confirm (not in the undo stack).
    pub mesh_settings: Option<structural_model::free_mesh::FreeMeshSettings>,
    /// W1 view-state effects (group alpha / isosurface / named
    /// plane), applied by the UI on confirm.
    pub view_effects: Vec<ViewEffect>,
    /// Query commands to execute after application (auto-run path).
    pub queries: Vec<AiCommand>,
    /// EXT1 result-file operation to execute on confirm (the GUI
    /// owns the project path and the live results; the dry-run
    /// only records the request and its preview line).
    pub result_file: Option<ResultFileOp>,
    /// EXT1 audit #10: the result-file operation appears after
    /// `run_analysis` in the batch, so it must run after the
    /// (background) analysis finishes, not before it starts.
    pub result_file_after_analysis: bool,
    /// Whether the model actually changed.
    pub changed: bool,
}

/// Validate + apply `batch` on a clone of `model`.  Atomic: on any
/// error the clone is dropped and the caller keeps the original —
/// an invalid batch changes nothing, and the error names the command.
///
/// The same function produces the preview (dry-run on a clone, lines
/// shown to the user) and the confirmed application, so the preview
/// can never promise something the apply would not do.
pub fn apply_batch(
    model: &EditModel,
    batch: &AiBatch,
) -> Result<(EditModel, ApplyOutcome), String> {
    apply_batch_with_mesh(
        model,
        batch,
        structural_model::free_mesh::FreeMeshSettings::default(),
    )
}

/// [`apply_batch`] with the project's current free-mesh settings, so
/// a `set_mesh` preview merges over the real values (round 3).
pub fn apply_batch_with_mesh(
    model: &EditModel,
    batch: &AiBatch,
    current_mesh: structural_model::free_mesh::FreeMeshSettings,
) -> Result<(EditModel, ApplyOutcome), String> {
    let mut m = model.clone();
    let before = m.fingerprint();
    let mut node_refs: HashMap<String, NodeId> = HashMap::new();
    let mut elem_refs: HashMap<String, MemberId> = HashMap::new();
    let mut plate_refs: HashMap<String, u32> = HashMap::new();
    let mut combo_refs: HashMap<String, LoadCaseId> = HashMap::new();
    let mut lines = Vec::new();
    let mut run_analysis: Option<String> = None;
    let mut run_design: Option<String> = None;
    let mut mesh_settings: Option<structural_model::free_mesh::FreeMeshSettings> = None;
    let mut view_effects: Vec<ViewEffect> = Vec::new();
    let mut result_file: Option<ResultFileOp> = None;
    let mut result_file_index: Option<usize> = None;
    let mut run_analysis_index: Option<usize> = None;
    let mut queries = Vec::new();

    let resolve_node =
        |m: &EditModel, refs: &HashMap<String, NodeId>, r: &NodeRef| -> Result<NodeId, String> {
            match r {
                NodeRef::Id(id) => {
                    if m.node(NodeId(*id)).is_some() {
                        Ok(NodeId(*id))
                    } else {
                        Err(trf!("node {} does not exist", "节点 {} 不存在", id))
                    }
                }
                NodeRef::Ref(name) => refs.get(name).copied().ok_or_else(|| {
                    trf!(
                        "unknown node ref \"{name}\" (define it with create_node ref first)",
                        "未知节点引用“{name}”（请先用 create_node 的 ref 定义）"
                    )
                }),
            }
        };
    let resolve_elem = |m: &EditModel,
                        refs: &HashMap<String, MemberId>,
                        r: &ElemRef|
     -> Result<MemberId, String> {
        match r {
            ElemRef::Id(id) => {
                if m.member(MemberId(*id)).is_some() {
                    Ok(MemberId(*id))
                } else {
                    Err(trf!("element {} does not exist", "单元 {} 不存在", id))
                }
            }
            ElemRef::Ref(name) => refs.get(name).copied().ok_or_else(|| {
                trf!(
                    "unknown element ref \"{name}\" (define it with create_beam ref first)",
                    "未知单元引用“{name}”（请先用 create_beam 的 ref 定义）"
                )
            }),
        }
    };

    for (i, cmd) in batch.commands.iter().enumerate() {
        let step = |e: String| {
            trf!(
                "command {} ({}): {e}",
                "第 {} 条命令（{}）：{e}",
                i + 1,
                cmd.op_name()
            )
        };
        match cmd {
            AiCommand::CreateNode { x, y, z, r#ref } => {
                if let Some(name) = r#ref
                    && node_refs.contains_key(name)
                {
                    return Err(step(trf!(
                        "duplicate node ref \"{name}\"",
                        "节点引用“{name}”重复"
                    )));
                }
                let id = m.add_node(*x, *y, *z).map_err(|e| step(e.message()))?;
                if let Some(name) = r#ref {
                    node_refs.insert(name.clone(), id);
                }
                lines.push(trf!(
                    "Create node {} at ({x:.3}, {y:.3}, {z:.3}) m",
                    "创建节点 {}，坐标 ({x:.3}, {y:.3}, {z:.3}) m",
                    id.0
                ));
            }
            AiCommand::CreateBeam {
                node_i,
                node_j,
                r#ref,
                section_id,
                material_id,
            } => {
                let ni = resolve_node(&m, &node_refs, node_i).map_err(step)?;
                let nj = resolve_node(&m, &node_refs, node_j).map_err(step)?;
                if let Some(name) = r#ref
                    && elem_refs.contains_key(name)
                {
                    return Err(step(trf!(
                        "duplicate element ref \"{name}\"",
                        "单元引用“{name}”重复"
                    )));
                }
                let id = m.add_member(ni, nj).map_err(|e| step(e.message()))?;
                if section_id.is_some() || material_id.is_some() {
                    m.assign_properties(
                        &[id],
                        material_id.map(MaterialId),
                        section_id.map(SectionId),
                    )
                    .map_err(|e| step(e.message()))?;
                }
                if let Some(name) = r#ref {
                    elem_refs.insert(name.clone(), id);
                }
                lines.push(trf!(
                    "Create beam element {} (node {} → {})",
                    "创建梁单元 {}（节点 {} → {}）",
                    id.0,
                    ni.0,
                    nj.0
                ));
            }
            AiCommand::CreatePlate {
                nodes,
                thickness_m,
                material_id,
                r#ref,
            } => {
                let mut ids = Vec::with_capacity(nodes.len());
                for n in nodes {
                    ids.push(resolve_node(&m, &node_refs, n).map_err(step)?);
                }
                if let Some(mid) = material_id
                    && m.material(MaterialId(*mid)).is_none()
                {
                    return Err(step(trf!(
                        "material {mid} does not exist",
                        "材料 {mid} 不存在"
                    )));
                }
                let plate_id = m.add_plate(&ids).map_err(|e| step(e.message()))?;
                if thickness_m.is_some() || material_id.is_some() {
                    let t = *thickness_m;
                    let mat = *material_id;
                    m.edit_plates(|d| {
                        if let Some(p) = d.plates.iter_mut().find(|p| p.id == plate_id) {
                            if let Some(t) = t {
                                p.thickness = t;
                            }
                            if mat.is_some() {
                                p.material = mat;
                            }
                        }
                    })
                    .map_err(|e| step(e.message()))?;
                }
                if let Some(name) = r#ref {
                    plate_refs.insert(name.clone(), plate_id);
                }
                let node_list = ids
                    .iter()
                    .map(|n| n.0.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                lines.push(trf!(
                    "Create plate element {} (nodes {})",
                    "创建板单元 {}（节点 {}）",
                    plate_id,
                    node_list
                ));
            }
            AiCommand::AssignSection {
                elements,
                section_id,
            } => {
                let ids = resolve_elems(&m, &elem_refs, elements, &resolve_elem).map_err(step)?;
                m.assign_properties(&ids, None, Some(SectionId(*section_id)))
                    .map_err(|e| step(e.message()))?;
                lines.push(trf!(
                    "Assign section {} to {} element(s)",
                    "将截面 {} 赋给 {} 个单元",
                    section_id,
                    ids.len()
                ));
            }
            AiCommand::AssignMaterial {
                elements,
                material_id,
            } => {
                let ids = resolve_elems(&m, &elem_refs, elements, &resolve_elem).map_err(step)?;
                m.assign_properties(&ids, Some(MaterialId(*material_id)), None)
                    .map_err(|e| step(e.message()))?;
                lines.push(trf!(
                    "Assign material {} to {} element(s)",
                    "将材料 {} 赋给 {} 个单元",
                    material_id,
                    ids.len()
                ));
            }
            AiCommand::ModifyElements {
                elements,
                section_id,
                material_id,
            } => {
                let ids = resolve_elems(&m, &elem_refs, elements, &resolve_elem).map_err(step)?;
                m.assign_properties(&ids, material_id.map(MaterialId), section_id.map(SectionId))
                    .map_err(|e| step(e.message()))?;
                lines.push(trf!(
                    "Modify {} element(s) (section {}, material {})",
                    "修改 {} 个单元（截面 {}，材料 {}）",
                    ids.len(),
                    section_id.map_or_else(|| "—".to_string(), |v| v.to_string()),
                    material_id.map_or_else(|| "—".to_string(), |v| v.to_string())
                ));
            }
            AiCommand::SetBoundary { node, kind, dofs } => {
                let id = resolve_node(&m, &node_refs, node).map_err(step)?;
                let spec = match kind.as_str() {
                    "fixed" => SupportSpec::fixed(),
                    "pinned" => SupportSpec::pinned(),
                    "free" => SupportSpec::free(),
                    _ => {
                        let flags = dofs.unwrap_or([false; 6]);
                        SupportSpec::custom(flags.map(|c| c.then_some(0.0)))
                    }
                };
                if spec.is_free() {
                    m.clear_support(id).map_err(|e| step(e.message()))?;
                } else {
                    m.set_support(id, spec).map_err(|e| step(e.message()))?;
                }
                lines.push(trf!(
                    "Set boundary of node {} to {}",
                    "将节点 {} 的边界设为 {}",
                    id.0,
                    tr(match kind.as_str() {
                        "fixed" => "fixed",
                        "pinned" => "pinned",
                        "free" => "free (no support)",
                        _ => "custom",
                    })
                ));
            }
            AiCommand::SurfaceSpring {
                plates,
                ks_kn_m3,
                name,
                direction,
                flip,
                kind,
                delete,
            } => {
                use crate::boundary::{SpringKind, SurfaceSpringDef, SurfaceSpringDirection};
                if *delete == Some(true) {
                    m.edit_boundary(|b| b.remove_plates(plates))
                        .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Remove surface spring from {} plate(s)",
                        "移除 {} 个板单元的面弹簧",
                        plates.len()
                    ));
                } else {
                    // Overlap is rejected, not silently reassigned:
                    // the preview must show the conflict.
                    if let Some(def) = m
                        .surface_springs()
                        .iter()
                        .find(|d| d.plates.iter().any(|p| plates.contains(p)))
                    {
                        return Err(step(trf!(
                            "plate already carries surface spring definition {} ({}) — delete it first (one definition per plate)",
                            "板单元已属于面弹簧定义 {}（{}）——请先删除（一块板一个定义）",
                            def.id,
                            def.name
                        )));
                    }
                    let ks = ks_kn_m3.unwrap_or(0.0) * 1000.0;
                    let dir = match direction.as_deref() {
                        Some("plate_normal") => SurfaceSpringDirection::PlateNormal,
                        _ => SurfaceSpringDirection::GlobalZ,
                    };
                    let kind = match kind.as_deref() {
                        Some("linear") => SpringKind::Linear,
                        Some("tension_only") => SpringKind::TensionOnly,
                        _ => SpringKind::CompressionOnly,
                    };
                    let mut new_id = 0;
                    m.edit_boundary(|b| {
                        new_id = b.alloc_surface_spring_id();
                        b.surface_springs.push(SurfaceSpringDef {
                            id: new_id,
                            name: name
                                .as_deref()
                                .map(str::trim)
                                .filter(|n| !n.is_empty())
                                .map(str::to_string)
                                .unwrap_or_else(|| format!("Surface spring {new_id}")),
                            plates: plates.clone(),
                            ks,
                            direction: dir,
                            flip: flip.unwrap_or(false),
                            kind,
                        });
                    })
                    .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Surface spring {} on {} plate(s): ks={} kN/m³, {}, {} (compression-only iterates per load case; soil pressure in the results)",
                        "面弹簧 {} 赋给 {} 个板单元：ks={} kN/m³，{}，{}（仅受压逐工况迭代；土压力见结果）",
                        new_id,
                        plates.len(),
                        ks_kn_m3.unwrap_or(0.0),
                        tr(dir.label()),
                        tr(kind.label())
                    ));
                }
            }
            AiCommand::SoilSpring {
                elements,
                m_kn_m4,
                name,
                b0_x_m,
                b0_y_m,
                b0_factor,
                ground_z_m,
                kind,
                delete,
            } => {
                use crate::boundary::{SoilSpringDef, SpringKind};
                if *delete == Some(true) {
                    m.edit_boundary(|b| b.remove_soil_members(elements))
                        .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Remove soil spring from {} element(s)",
                        "移除 {} 个单元的土弹簧",
                        elements.len()
                    ));
                } else {
                    if let Some(def) = m
                        .soil_springs()
                        .iter()
                        .find(|d| d.members.iter().any(|x| elements.contains(x)))
                    {
                        return Err(step(trf!(
                            "element already carries soil spring definition {} ({}) — delete it first (one definition per element)",
                            "单元已属于土弹簧定义 {}（{}）——请先删除（一个单元一个定义）",
                            def.id,
                            def.name
                        )));
                    }
                    let kind = match kind.as_deref() {
                        Some("compression_only") => SpringKind::CompressionOnly,
                        Some("tension_only") => SpringKind::TensionOnly,
                        _ => SpringKind::Linear,
                    };
                    let ground_z = ground_z_m
                        .or_else(|| m.soil_ground_default(elements))
                        .unwrap_or(0.0);
                    // Preview first: branching / closed chains and
                    // missing elements reject the whole batch.
                    let probe = SoilSpringDef {
                        id: 0,
                        name: String::new(),
                        members: elements.clone(),
                        m: m_kn_m4.unwrap_or(0.0) * 1000.0,
                        b0_x: b0_x_m.unwrap_or(1.0),
                        b0_y: b0_y_m.unwrap_or(1.0),
                        b0_factor: b0_factor.unwrap_or(1.0),
                        ground_z,
                        kind,
                    };
                    let generated = m
                        .soil_spring_preview(&probe)
                        .map_err(|e| step(e.message()))?
                        .len();
                    let mut new_id = 0;
                    m.edit_boundary(|b| {
                        new_id = b.alloc_soil_spring_id();
                        b.soil_springs.push(SoilSpringDef {
                            id: new_id,
                            name: name
                                .as_deref()
                                .map(str::trim)
                                .filter(|n| !n.is_empty())
                                .map(str::to_string)
                                .unwrap_or_else(|| format!("Soil spring {new_id}")),
                            ..probe.clone()
                        });
                    })
                    .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Soil spring {} on {} element(s): m={} kN/m⁴, b0={}/{} m, ground z={} m, {} — {} spring(s) generated (kh = m·z, bidirectional global X/Y)",
                        "土弹簧 {} 赋给 {} 个单元：m={} kN/m⁴，b0={}/{} m，地面 z={} m，{}——生成 {} 个弹簧（kh = m·z，全局 X/Y 双向）",
                        new_id,
                        elements.len(),
                        m_kn_m4.unwrap_or(0.0),
                        probe.b0_x,
                        probe.b0_y,
                        ground_z,
                        tr(kind.label()),
                        generated
                    ));
                }
            }
            AiCommand::SetSpring {
                node,
                sdx,
                sdy,
                sdz,
                srx,
                sry,
                srz,
                kind,
                delete,
            } => {
                use crate::boundary::{PointSpring, SpringKind};
                let id = resolve_node(&m, &node_refs, node).map_err(step)?;
                if *delete == Some(true) {
                    m.edit_boundary(|b| b.point_springs.retain(|s| s.node != id.0))
                        .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Remove point spring at node {}",
                        "移除节点 {} 的点弹簧",
                        id.0
                    ));
                } else {
                    let kind = match kind.as_deref() {
                        Some("compression_only") => SpringKind::CompressionOnly,
                        Some("tension_only") => SpringKind::TensionOnly,
                        _ => SpringKind::Linear,
                    };
                    let k = [sdx, sdy, sdz, srx, sry, srz].map(|v| v.unwrap_or(0.0) * 1000.0);
                    m.edit_boundary(|b| {
                        b.point_springs.retain(|s| s.node != id.0);
                        b.point_springs.push(PointSpring {
                            node: id.0,
                            k,
                            kind,
                        });
                    })
                    .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Point spring at node {}: SDx={} SDy={} SDz={} kN/m, SRx={} SRy={} SRz={} kN·m/rad, {} (one-sided iterated per component, q > 0 = separation)",
                        "节点 {} 点弹簧：SDx={} SDy={} SDz={} kN/m，SRx={} SRy={} SRz={} kN·m/rad，{}（单向逐分量迭代，q > 0 = 脱开）",
                        id.0,
                        sdx.unwrap_or(0.0),
                        sdy.unwrap_or(0.0),
                        sdz.unwrap_or(0.0),
                        srx.unwrap_or(0.0),
                        sry.unwrap_or(0.0),
                        srz.unwrap_or(0.0),
                        tr(kind.label())
                    ));
                }
            }
            AiCommand::ElasticLink {
                node_i,
                node_j,
                sdx,
                sdy,
                sdz,
                srx,
                sry,
                srz,
                ref_vec,
                kind,
                delete,
            } => {
                use crate::boundary::{ElasticLink, SpringKind};
                let i = resolve_node(&m, &node_refs, node_i).map_err(step)?;
                let j = resolve_node(&m, &node_refs, node_j).map_err(step)?;
                if i == j {
                    return Err(step(
                        tr("elastic_link needs two different nodes").to_string(),
                    ));
                }
                if *delete == Some(true) {
                    m.edit_boundary(|b| {
                        b.elastic_links.retain(|l| {
                            !((l.node_i == i.0 && l.node_j == j.0)
                                || (l.node_i == j.0 && l.node_j == i.0))
                        })
                    })
                    .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Remove elastic link(s) between nodes {} and {}",
                        "移除节点 {} 与 {} 之间的弹性连接",
                        i.0,
                        j.0
                    ));
                } else {
                    let kind = match kind.as_deref() {
                        Some("compression_only") => SpringKind::CompressionOnly,
                        Some("tension_only") => SpringKind::TensionOnly,
                        _ => SpringKind::Linear,
                    };
                    let k = [sdx, sdy, sdz, srx, sry, srz].map(|v| v.unwrap_or(0.0) * 1000.0);
                    let mut new_id = 0;
                    m.edit_boundary(|b| {
                        new_id = b.next_link_id();
                        b.elastic_links.push(ElasticLink {
                            id: new_id,
                            node_i: i.0,
                            node_j: j.0,
                            k,
                            ref_vec: ref_vec.unwrap_or([0.0, 0.0, 1.0]),
                            kind,
                        });
                    })
                    .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Elastic link {} between nodes {} and {}: SDx={} SDy={} SDz={} kN/m, SRx={} SRy={} SRz={} kN·m/rad, {} (link axes, x i→j; one-sided iterated per component, δx > 0 = elongation)",
                        "弹性连接 {}（节点 {}–{}）：SDx={} SDy={} SDz={} kN/m，SRx={} SRy={} SRz={} kN·m/rad，{}（连接轴系，x 由 i 到 j；单向逐分量迭代，δx > 0 = 伸长）",
                        new_id,
                        i.0,
                        j.0,
                        sdx.unwrap_or(0.0),
                        sdy.unwrap_or(0.0),
                        sdz.unwrap_or(0.0),
                        srx.unwrap_or(0.0),
                        sry.unwrap_or(0.0),
                        srz.unwrap_or(0.0),
                        tr(kind.label())
                    ));
                }
            }
            AiCommand::GeneralLink {
                name,
                node_i,
                node_j,
                sdx,
                sdy,
                sdz,
                srx,
                sry,
                srz,
                dofs,
                ref_vec,
                kind,
                delete,
            } => {
                use crate::boundary::{GeneralLink, GeneralLinkKind, GeneralLinkProperty};
                let pair = match (node_i, node_j) {
                    (Some(i), Some(j)) => Some((
                        resolve_node(&m, &node_refs, i).map_err(step)?,
                        resolve_node(&m, &node_refs, j).map_err(step)?,
                    )),
                    _ => None,
                };
                if let Some((i, j)) = pair
                    && i == j
                {
                    return Err(step(
                        tr("general_link needs two different nodes").to_string(),
                    ));
                }
                let name = name.trim().to_string();
                if *delete == Some(true) {
                    match pair {
                        Some((i, j)) => {
                            m.edit_boundary(|b| {
                                let pid = b.general_link_property_named(&name).map(|p| p.id);
                                b.general_links.retain(|l| {
                                    !(Some(l.property_id) == pid
                                        && ((l.node_i == i.0 && l.node_j == j.0)
                                            || (l.node_i == j.0 && l.node_j == i.0)))
                                });
                            })
                            .map_err(|e| step(e.message()))?;
                            lines.push(trf!(
                                "Remove general link '{}' between nodes {} and {}",
                                "移除节点 {} 与 {} 之间的一般连接“{}”",
                                name,
                                i.0,
                                j.0
                            ));
                        }
                        None => {
                            let mut b = m.boundary().clone();
                            let pid = b
                                .general_link_property_named(&name)
                                .map(|p| p.id)
                                .ok_or_else(|| {
                                    step(trf!(
                                        "general link property '{}' does not exist",
                                        "一般连接属性“{}”不存在",
                                        name
                                    ))
                                })?;
                            b.remove_general_link_property(pid).map_err(step)?;
                            m.set_boundary(b).map_err(|e| step(e.message()))?;
                            lines.push(trf!(
                                "Delete general link property '{}'",
                                "删除一般连接属性“{}”",
                                name
                            ));
                        }
                    }
                } else {
                    let kind = match kind.as_deref() {
                        Some("rigid") => Some(GeneralLinkKind::Rigid),
                        Some("compression_only") => Some(GeneralLinkKind::CompressionOnly),
                        Some("tension_only") => Some(GeneralLinkKind::TensionOnly),
                        Some(_) => Some(GeneralLinkKind::General),
                        None => None,
                    };
                    let ks = [sdx, sdy, sdz, srx, sry, srz];
                    let mut pid = 0;
                    let mut created = false;
                    let mut link_id = 0;
                    m.edit_boundary(|b| {
                        match b
                            .general_link_properties
                            .iter_mut()
                            .find(|p| p.name.trim() == name)
                        {
                            Some(p) => {
                                pid = p.id;
                                if let Some(k) = kind {
                                    p.kind = k;
                                }
                                for (a, v) in ks.iter().enumerate() {
                                    if let Some(v) = v {
                                        p.k[a] = v * 1000.0;
                                    }
                                }
                                if let Some(d) = dofs {
                                    p.dofs = *d;
                                }
                            }
                            None => {
                                created = true;
                                pid = b.alloc_general_link_property_id();
                                let mut p = GeneralLinkProperty {
                                    id: pid,
                                    name: name.clone(),
                                    ..Default::default()
                                };
                                if let Some(k) = kind {
                                    p.kind = k;
                                }
                                for (a, v) in ks.iter().enumerate() {
                                    if let Some(v) = v {
                                        p.k[a] = v * 1000.0;
                                    }
                                }
                                if let Some(d) = dofs {
                                    p.dofs = *d;
                                }
                                b.general_link_properties.push(p);
                            }
                        }
                        if let Some((i, j)) = pair {
                            b.general_links
                                .retain(|l| !(l.node_i == i.0 && l.node_j == j.0));
                            link_id = b.alloc_general_link_id();
                            b.general_links.push(GeneralLink {
                                id: link_id,
                                node_i: i.0,
                                node_j: j.0,
                                property_id: pid,
                                ref_vec: ref_vec.unwrap_or([0.0, 0.0, 1.0]),
                            });
                        }
                    })
                    .map_err(|e| step(e.message()))?;
                    let prop = m
                        .boundary()
                        .general_link_property(pid)
                        .expect("just written");
                    lines.push(trf!(
                        "General link property {} '{}' ({}, SDx={:.0} SDy={:.0} SDz={:.0} kN/m, SRx={:.0} SRy={:.0} SRz={:.0} kN·m/rad){}{}",
                        "一般连接属性 {}“{}”({}，SDx={:.0} SDy={:.0} SDz={:.0} kN/m，SRx={:.0} SRy={:.0} SRz={:.0} kN·m/rad){}{}",
                        pid,
                        name,
                        tr(prop.kind.label()),
                        prop.k[0] / 1000.0,
                        prop.k[1] / 1000.0,
                        prop.k[2] / 1000.0,
                        prop.k[3] / 1000.0,
                        prop.k[4] / 1000.0,
                        prop.k[5] / 1000.0,
                        if created {
                            trf!(" — created", "——新建")
                        } else {
                            trf!(" — updated (every assigned link follows)", "——已更新（所有赋予的连接同步）")
                        },
                        match pair {
                            Some((i, j)) => trf!(
                                "; link {} assigned between nodes {} and {}",
                                "；连接 {} 已赋给节点 {}–{}",
                                link_id,
                                i.0,
                                j.0
                            ),
                            None => String::new(),
                        }
                    ));
                }
            }
            AiCommand::SetEndRelease {
                elements,
                fixity,
                stiffness_kn_m_rad,
            } => {
                use crate::edit_model::EndFixity;
                let ids = resolve_elems(&m, &elem_refs, elements, &resolve_elem).map_err(step)?;
                let fixity = fixity.as_ref().expect("validated");
                for id in &ids {
                    let mut cur = m.member_releases(*id).expect("resolved");
                    for a in 0..6 {
                        match fixity[a].as_deref() {
                            None => {}
                            Some("rigid") => cur[a] = EndFixity::Rigid,
                            Some("pin") => cur[a] = EndFixity::Pin,
                            Some("spring") => {
                                let k = stiffness_kn_m_rad
                                    .as_ref()
                                    .and_then(|s| s[a])
                                    .expect("validated");
                                cur[a] = EndFixity::Spring(k * 1000.0);
                            }
                            Some(_) => unreachable!("validated"),
                        }
                    }
                    m.set_member_releases(*id, cur)
                        .map_err(|e| step(e.message()))?;
                }
                let desc: Vec<String> = (0..6)
                    .filter_map(|a| {
                        fixity[a].as_ref().map(|f| {
                            if f == "spring" {
                                format!(
                                    "{}=spring({} kN·m/rad)",
                                    ["rx_i", "ry_i", "rz_i", "rx_j", "ry_j", "rz_j"][a],
                                    stiffness_kn_m_rad
                                        .as_ref()
                                        .and_then(|s| s[a])
                                        .unwrap_or(0.0)
                                )
                            } else {
                                format!(
                                    "{}={f}",
                                    ["rx_i", "ry_i", "rz_i", "rx_j", "ry_j", "rz_j"][a]
                                )
                            }
                        })
                    })
                    .collect();
                lines.push(trf!(
                    "End release on {} element(s): {}",
                    "{} 个单元的杆端释放：{}",
                    ids.len(),
                    desc.join(", ")
                ));
            }
            AiCommand::SetPlateRelease { plates, edges } => {
                let edges = edges.as_ref().expect("validated");
                for pid in plates {
                    let mut cur = m.plate_edge_releases(*pid).ok_or_else(|| {
                        step(trf!(
                            "set_plate_release: plate {pid} does not exist",
                            "set_plate_release：板单元 {pid} 不存在"
                        ))
                    })?;
                    for e in 0..4 {
                        if let Some(on) = edges[e] {
                            cur[e] = on;
                        }
                    }
                    m.set_plate_edge_releases(*pid, cur)
                        .map_err(|e| step(e.message()))?;
                }
                let desc: Vec<String> = (0..4)
                    .filter_map(|e| {
                        edges[e]
                            .map(|on| format!("edge{}={}", e + 1, if on { "pin" } else { "rigid" }))
                    })
                    .collect();
                lines.push(trf!(
                    "Plate end release on {} plate(s): {}",
                    "{} 个板单元的板端释放：{}",
                    plates.len(),
                    desc.join(", ")
                ));
            }
            AiCommand::SetPanelZone {
                elements,
                mode,
                end,
                axis,
                geom_mm,
                g_mpa,
                fy_mpa,
                coefficients,
                delete,
            } => {
                use structural_model::panel_zone::*;
                for id in elements {
                    if m.member(crate::edit_model::MemberId(*id)).is_none() {
                        return Err(step(trf!(
                            "set_panel_zone: element {id} does not exist",
                            "set_panel_zone：单元 {id} 不存在"
                        )));
                    }
                }
                let (mode, end, axis, geom_mm, g_mpa, fy_mpa, coefficients, delete) = (
                    mode.clone(),
                    end.clone(),
                    axis.clone(),
                    *geom_mm,
                    *g_mpa,
                    *fy_mpa,
                    *coefficients,
                    *delete,
                );
                let els = elements.clone();
                m.edit_boundary(|b| {
                    if let Some(md) = &mode {
                        b.panel_zone.mode = match md.as_str() {
                            "rigid_offset" => PanelZoneModeData::RigidOffset,
                            "combined" => PanelZoneModeData::Combined,
                            _ => PanelZoneModeData::ShearSpring,
                        };
                    }
                    if let Some(c) = coefficients {
                        b.panel_zone.coefficients = PanelZoneCoefficientsData {
                            shear_area_factor: c[0],
                            rotation_factor: c[1],
                            shear_yield_factor: c[2],
                            post_yield_ratio: c[3],
                        };
                    }
                    b.panel_zone
                        .assignments
                        .retain(|a| !els.contains(&a.member));
                    if delete != Some(true) {
                        let g = geom_mm.unwrap_or([400.0, 12.0, 20.0, 0.0, 500.0, 16.0]);
                        for id in &els {
                            b.panel_zone.assignments.push(PanelZoneAssignment {
                                member: *id,
                                end: match end.as_deref() {
                                    Some("start") => PanelZoneEnd::Start,
                                    Some("end") => PanelZoneEnd::End,
                                    _ => PanelZoneEnd::Both,
                                },
                                axis: if axis.as_deref() == Some("rz") {
                                    PanelZoneAxis::Rz
                                } else {
                                    PanelZoneAxis::Ry
                                },
                                column_depth: g[0] / 1000.0,
                                column_web_thickness: g[1] / 1000.0,
                                column_flange_thickness: g[2] / 1000.0,
                                doubler_thickness: g[3] / 1000.0,
                                beam_depth: g[4] / 1000.0,
                                beam_flange_thickness: g[5] / 1000.0,
                                shear_modulus: g_mpa.unwrap_or(206000.0 / 2.6) * 1.0e6,
                                yield_strength: fy_mpa.unwrap_or(355.0) * 1.0e6,
                            });
                        }
                    }
                })
                .map_err(|e| step(e.message()))?;
                lines.push(trf!(
                    "Panel zone on {} element(s) (partial)",
                    "{} 个单元的节点域（partial）",
                    elements.len()
                ));
            }
            AiCommand::GenerateRcSlab {
                spans,
                width,
                thickness,
                pier_thickness,
                sidl_kpa,
                lane_count,
                lane_width,
                confirm_discard_edits,
            } => {
                let mut input = m.loads().bridge.rc_slab.clone();
                if let Some(v) = spans {
                    input.spans = v.clone();
                }
                if let Some(v) = width {
                    input.width = *v;
                }
                if let Some(v) = thickness {
                    input.thickness = *v;
                }
                if let Some(v) = pier_thickness {
                    input.pier_thickness = *v;
                }
                if let Some(v) = sidl_kpa {
                    input.sidl_kpa = *v;
                }
                if let Some(v) = lane_count {
                    input.lane_count = *v;
                }
                if let Some(v) = lane_width {
                    input.lane_width = *v;
                }
                let built = structural_model::bridge_wizards::rc_slab_wizard(
                    &m,
                    &input,
                    *confirm_discard_edits == Some(true),
                )
                .map_err(step)?;
                let s = &built.summary;
                let plates = built
                    .model
                    .loads()
                    .bridge
                    .ownership
                    .iter()
                    .find(|o| o.kind == "rc_slab")
                    .map(|o| o.report.plates)
                    .unwrap_or(0);
                lines.push(trf!(
                    "R.C. slab wizard: {} nodes, {} plates, {} supports, {} lanes (partial)",
                    "钢筋混凝土板桥向导：{} 个节点，{} 个板单元，{} 个支座，{} 条车道（partial）",
                    s.nodes,
                    plates,
                    s.supports,
                    s.lanes
                ));
                m = built.model;
            }
            AiCommand::GenerateRcFrameBox {
                spans,
                width,
                beam_depth,
                pier_height,
                pier_thickness,
                rigid_joint,
                soil_spring_kn_m,
                sidl_kn_m,
                lane_count,
                formwork_kn_m,
                construction_live_kn_m,
                overhang_eccentricity,
                include_overhang_in_combos,
                confirm_discard_edits,
            } => {
                let mut input = m.loads().bridge.rc_frame_box.clone();
                if let Some(v) = spans {
                    input.spans = v.clone();
                }
                if let Some(v) = width {
                    input.width = *v;
                }
                if let Some(v) = beam_depth {
                    input.beam_depth = *v;
                }
                if let Some(v) = pier_height {
                    input.pier_height = *v;
                }
                if let Some(v) = pier_thickness {
                    input.pier_thickness = *v;
                }
                if let Some(v) = rigid_joint {
                    input.rigid_joint = *v;
                }
                if let Some(v) = soil_spring_kn_m {
                    input.soil_spring_kn_m = *v;
                }
                if let Some(v) = sidl_kn_m {
                    input.sidl_kn_m = *v;
                }
                if let Some(v) = lane_count {
                    input.lane_count = *v;
                }
                if let Some(v) = formwork_kn_m {
                    input.formwork_kn_m = *v;
                }
                if let Some(v) = construction_live_kn_m {
                    input.construction_live_kn_m = *v;
                }
                if let Some(v) = overhang_eccentricity {
                    input.overhang_eccentricity = *v;
                }
                if let Some(v) = include_overhang_in_combos {
                    input.include_overhang_in_combos = *v;
                }
                let built = structural_model::bridge_wizards::rc_frame_box_wizard(
                    &m,
                    &input,
                    *confirm_discard_edits == Some(true),
                )
                .map_err(step)?;
                let s = &built.summary;
                lines.push(trf!(
                    "R.C. frame/box wizard: {} nodes, {} members, {} supports, {} lanes; deck overhang case excluded from combinations unless switched in (partial)",
                    "钢筋混凝土框架/箱涵向导：{} 个节点，{} 个单元，{} 个支座，{} 条车道；悬臂工况默认不进组合（partial）",
                    s.nodes,
                    s.members,
                    s.supports,
                    s.lanes
                ));
                m = built.model;
            }
            AiCommand::GeneratePrestressedComposite {
                spans,
                girder_count,
                girder_spacing,
                girder_kind,
                girder_depth,
                deck_thickness,
                prestress_force_kn,
                tendon_e_end,
                tendon_e_mid,
                wet_on_composite,
                sidl_kn_m,
                lane_count,
                confirm_discard_edits,
            } => {
                let mut input = m.loads().bridge.prestressed_composite.clone();
                if let Some(v) = spans {
                    input.spans = v.clone();
                }
                if let Some(v) = girder_count {
                    input.girder_count = *v;
                }
                if let Some(v) = girder_spacing {
                    input.girder_spacing = *v;
                }
                if let Some(k) = girder_kind {
                    input.girder_kind = if k.eq_ignore_ascii_case("i") {
                        structural_model::bridge_wizards::PrecastGirderKind::I
                    } else {
                        structural_model::bridge_wizards::PrecastGirderKind::T
                    };
                }
                if let Some(v) = girder_depth {
                    input.girder_depth = *v;
                }
                if let Some(v) = deck_thickness {
                    input.deck_thickness = *v;
                }
                if let Some(v) = prestress_force_kn {
                    input.prestress_force_kn = *v;
                }
                if let Some(v) = tendon_e_end {
                    input.tendon_e_end = *v;
                }
                if let Some(v) = tendon_e_mid {
                    input.tendon_e_mid = *v;
                }
                if let Some(v) = wet_on_composite {
                    input.wet_on_composite = *v;
                }
                if let Some(v) = sidl_kn_m {
                    input.sidl_kn_m = *v;
                }
                if let Some(v) = lane_count {
                    input.lane_count = *v;
                }
                let built = structural_model::bridge_wizards::prestressed_composite_wizard(
                    &m,
                    &input,
                    *confirm_discard_edits == Some(true),
                )
                .map_err(step)?;
                let s = &built.summary;
                lines.push(trf!(
                    "Prestressed composite wizard: {} nodes, {} members, {} girders, {} stages, {} lanes; wet deck counted once ({} bearer), constant prestress, no losses (partial)",
                    "预应力组合梁桥向导：{} 个节点、{} 个单元、{} 片主梁、{} 个施工阶段、{} 条车道；桥面板湿重只计一次（{}承担），恒定预应力、无损失（partial）",
                    s.nodes,
                    s.members,
                    s.tendons,
                    s.stages,
                    s.lanes,
                    if input.wet_on_composite {
                        "composite-section"
                    } else {
                        "girder-only"
                    }
                ));
                m = built.model;
            }
            AiCommand::LinearConstraint {
                id,
                slave_node,
                slave_dof,
                terms,
                delete,
            } => {
                use crate::boundary::{LinearConstraint, LinearConstraintTerm};
                let dof_idx = |d: &str| match d {
                    "dx" => 0,
                    "dy" => 1,
                    "dz" => 2,
                    "rx" => 3,
                    "ry" => 4,
                    _ => 5,
                };
                if *delete == Some(true) {
                    let target = match id {
                        Some(cid) => Some(*cid),
                        None => {
                            let sn = resolve_node(
                                &m,
                                &node_refs,
                                slave_node.as_ref().expect("validated"),
                            )
                            .map_err(step)?;
                            let sd = dof_idx(slave_dof.as_deref().expect("validated"));
                            m.boundary()
                                .linear_constraints
                                .iter()
                                .find(|c| c.slave_node == sn.0 && c.slave_dof == sd)
                                .map(|c| c.id)
                        }
                    };
                    let Some(cid) = target else {
                        return Err(step(tr("no such linear constraint").to_string()));
                    };
                    if !m.boundary().linear_constraints.iter().any(|c| c.id == cid) {
                        return Err(step(trf!(
                            "linear constraint {cid} does not exist",
                            "线性约束 {cid} 不存在"
                        )));
                    }
                    m.edit_boundary(|b| b.linear_constraints.retain(|c| c.id != cid))
                        .map_err(|e| step(e.message()))?;
                    lines.push(trf!("Delete linear constraint {cid}", "删除线性约束 {cid}"));
                } else {
                    let sn = resolve_node(&m, &node_refs, slave_node.as_ref().expect("validated"))
                        .map_err(step)?;
                    let sd = dof_idx(slave_dof.as_deref().expect("validated"));
                    let mut resolved_terms = Vec::new();
                    for t in terms.as_ref().expect("validated") {
                        let tn = resolve_node(&m, &node_refs, &t.node).map_err(step)?;
                        resolved_terms.push(LinearConstraintTerm {
                            node: tn.0,
                            dof: dof_idx(&t.dof),
                            coeff: t.coeff,
                        });
                    }
                    if let Some(cid) = id
                        && !m.boundary().linear_constraints.iter().any(|c| c.id == *cid)
                    {
                        return Err(step(trf!(
                            "linear constraint {cid} does not exist",
                            "线性约束 {cid} 不存在"
                        )));
                    }
                    let mut written_id = 0u32;
                    m.edit_boundary(|b| {
                        match id
                            .and_then(|cid| b.linear_constraints.iter_mut().find(|c| c.id == cid))
                        {
                            Some(c) => {
                                c.slave_node = sn.0;
                                c.slave_dof = sd;
                                c.terms = resolved_terms.clone();
                                written_id = c.id;
                            }
                            None => {
                                let cid = b.alloc_linear_constraint_id();
                                b.linear_constraints.push(LinearConstraint {
                                    id: cid,
                                    slave_node: sn.0,
                                    slave_dof: sd,
                                    terms: resolved_terms.clone(),
                                    ..Default::default()
                                });
                                written_id = cid;
                            }
                        }
                    })
                    .map_err(|e| step(e.message()))?;
                    let eq = m
                        .boundary()
                        .linear_constraints
                        .iter()
                        .find(|c| c.id == written_id)
                        .map(|c| c.equation())
                        .unwrap_or_default();
                    lines.push(trf!(
                        "Linear constraint {written_id}: {eq} (node frames, no constant term)",
                        "线性约束 {written_id}：{eq}（节点坐标系，无常数项）"
                    ));
                }
            }
            AiCommand::NodalLoad {
                node,
                fx,
                fy,
                fz,
                mx,
                my,
                mz,
            } => {
                let id = resolve_node(&m, &node_refs, node).map_err(step)?;
                let spec = NodalLoadSpec::new(
                    fx * 1000.0,
                    fy * 1000.0,
                    fz * 1000.0,
                    mx * 1000.0,
                    my * 1000.0,
                    mz * 1000.0,
                );
                if spec.is_zero() {
                    m.clear_nodal_load(id).map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Clear nodal load at node {}",
                        "清除节点 {} 的节点荷载",
                        id.0
                    ));
                } else {
                    m.set_nodal_load(id, spec).map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Nodal load at node {}: Fx={fx} Fy={fy} Fz={fz} kN, Mx={mx} My={my} Mz={mz} kN·m",
                        "节点 {} 荷载：Fx={fx} Fy={fy} Fz={fz} kN，Mx={mx} My={my} Mz={mz} kN·m",
                        id.0
                    ));
                }
            }
            AiCommand::ElementLoad {
                element,
                qx,
                qy,
                qz,
            } => {
                let id = resolve_elem(&m, &elem_refs, element).map_err(step)?;
                let load = MemberUniformLoad3D::new(qx * 1000.0, qy * 1000.0, qz * 1000.0);
                if load.is_zero() {
                    m.clear_member_uniform_load(id)
                        .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Clear distributed load on element {}",
                        "清除单元 {} 的均布荷载",
                        id.0
                    ));
                } else {
                    m.set_member_uniform_load(id, load)
                        .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Distributed load on element {}: qx={qx} qy={qy} qz={qz} kN/m (local)",
                        "单元 {} 均布荷载：qx={qx} qy={qy} qz={qz} kN/m（局部坐标）",
                        id.0
                    ));
                }
            }
            AiCommand::DeleteElements { elements, plates } => {
                let ids = if elements.is_empty() {
                    Vec::new()
                } else {
                    resolve_elems(&m, &elem_refs, elements, &resolve_elem).map_err(step)?
                };
                for p in plates {
                    if m.plates().plate(*p).is_none() {
                        return Err(step(trf!("plate {p} does not exist", "板单元 {p} 不存在")));
                    }
                }
                for id in &ids {
                    m.delete_member(*id).map_err(|e| step(e.message()))?;
                }
                if !plates.is_empty() {
                    let gone = plates.clone();
                    m.edit_plates(|d| d.remove_plates(&gone))
                        .map_err(|e| step(e.message()))?;
                }
                lines.push(trf!(
                    "Delete {} beam element(s) and {} plate(s)",
                    "删除 {} 个梁单元和 {} 个板单元",
                    ids.len(),
                    plates.len()
                ));
            }
            AiCommand::ScaleLoads { factor, case_id } => {
                let case = case_id.map(LoadCaseId).unwrap_or_else(|| m.active_case());
                if m.load_case(case).is_none() {
                    return Err(step(trf!(
                        "load case {} does not exist",
                        "荷载工况 {} 不存在",
                        case.0
                    )));
                }
                let n = scale_case_loads(&mut m, case, *factor).map_err(step)?;
                lines.push(trf!(
                    "Scale {} load(s) in case {} by {factor}",
                    "将 {} 条荷载（工况 {}）乘以 {factor}",
                    n,
                    case.0
                ));
            }
            AiCommand::LineLoad {
                elements,
                dir,
                xi1,
                xi2,
                q1,
                q2,
                projected,
                case_id,
            } => {
                let ids = resolve_elems(&m, &elem_refs, elements, &resolve_elem).map_err(step)?;
                let case = case_id.map(LoadCaseId).unwrap_or_else(|| m.active_case());
                let load_dir = match dir.as_deref().unwrap_or("global_z") {
                    "local_x" => structural_model::loads::LoadDir::LocalX,
                    "local_y" => structural_model::loads::LoadDir::LocalY,
                    "local_z" => structural_model::loads::LoadDir::LocalZ,
                    "global_x" => structural_model::loads::LoadDir::GlobalX,
                    "global_y" => structural_model::loads::LoadDir::GlobalY,
                    _ => structural_model::loads::LoadDir::GlobalZ,
                };
                let n = m
                    .apply_line_load(
                        &ids,
                        case,
                        load_dir,
                        xi1.unwrap_or(0.0),
                        xi2.unwrap_or(1.0),
                        q1 * 1000.0,
                        q2.unwrap_or(*q1) * 1000.0,
                        projected.unwrap_or(false),
                    )
                    .map_err(|e| step(e.message()))?;
                lines.push(trf!(
                    "Line load on {} element(s): {} q1={q1} q2={} kN/m{} (case {})",
                    "线荷载施加于 {} 个单元：{} q1={q1} q2={} kN/m{}（工况 {}）",
                    n,
                    load_dir.label(),
                    q2.unwrap_or(*q1),
                    if projected.unwrap_or(false) {
                        tr(" projected")
                    } else {
                        ""
                    },
                    case.0
                ));
            }
            AiCommand::SetSelfWeight {
                case_id,
                enabled,
                factor,
                direction,
            } => {
                let case = case_id.map(LoadCaseId).unwrap_or_else(|| m.active_case());
                let cur = m.load_case(case).cloned().ok_or_else(|| {
                    step(trf!(
                        "load case {} does not exist",
                        "荷载工况 {} 不存在",
                        case.0
                    ))
                })?;
                if let Some(on) = enabled {
                    m.set_case_self_weight(case, *on)
                        .map_err(|e| step(e.message()))?;
                }
                let f = factor.unwrap_or(cur.self_weight_factor);
                let d = direction.unwrap_or(cur.self_weight_dir);
                m.set_case_self_weight_params(case, f, d)
                    .map_err(|e| step(e.message()))?;
                let after = m.load_case(case).unwrap();
                lines.push(trf!(
                    "Self weight of case {}: {} factor {} direction [{}, {}, {}]",
                    "工况 {} 自重：{} 系数 {} 方向 [{}, {}, {}]",
                    case.0,
                    if after.self_weight {
                        tr("on")
                    } else {
                        tr("off")
                    },
                    after.self_weight_factor,
                    after.self_weight_dir[0],
                    after.self_weight_dir[1],
                    after.self_weight_dir[2]
                ));
            }
            AiCommand::ComboToCase {
                combination_id,
                name,
                new_name,
            } => {
                let combo = match (combination_id, name) {
                    (Some(id), _) => m.combination(LoadCaseId(*id)).cloned().ok_or_else(|| {
                        step(trf!("combination {} does not exist", "组合 {} 不存在", id))
                    })?,
                    (None, Some(n)) => m
                        .combinations()
                        .iter()
                        .find(|c| c.name == n.trim())
                        .cloned()
                        .ok_or_else(|| {
                            step(trf!(
                                "combination \"{}\" does not exist",
                                "组合“{}”不存在",
                                n.trim()
                            ))
                        })?,
                    (None, None) => unreachable!("validated"),
                };
                let case_name = new_name
                    .clone()
                    .unwrap_or_else(|| format!("{}-case", combo.name));
                let id = m
                    .solidify_combination(combo.id, &case_name)
                    .map_err(|e| step(e.message()))?;
                lines.push(trf!(
                    "Load case {1} \"{2}\" created from combination \"{0}\" (Add terms copied + scaled; now active)",
                    "已由组合“{}”生成荷载工况 {}“{}”（Add 项复制并缩放；已设为当前工况）",
                    combo.name,
                    id.0,
                    case_name
                ));
            }
            AiCommand::NodalTemperature {
                nodes,
                dt,
                case_id,
                delete,
            } => {
                let case = case_id.map(LoadCaseId).unwrap_or_else(|| m.active_case());
                if m.load_case(case).is_none() {
                    return Err(step(trf!(
                        "load case {} does not exist",
                        "荷载工况 {} 不存在",
                        case.0
                    )));
                }
                for n in nodes {
                    if m.node(NodeId(*n)).is_none() {
                        return Err(step(trf!("node {} does not exist", "节点 {} 不存在", n)));
                    }
                }
                let del = delete.unwrap_or(false);
                m.edit_loads(|l| {
                    l.nodal_temps
                        .retain(|t| !(t.case == case.0 && nodes.contains(&t.node)));
                    if !del {
                        l.nodal_temps.extend(nodes.iter().map(|&n| {
                            structural_model::loads::NodalTemperature {
                                case: case.0,
                                node: n,
                                dt: dt.unwrap_or(0.0),
                            }
                        }));
                    }
                })
                .map_err(|e| step(e.message()))?;
                lines.push(if del {
                    trf!(
                        "Nodal temperatures deleted on {} node(s) (case {})",
                        "已删除 {} 个节点的节点温度（工况 {}）",
                        nodes.len(),
                        case.0
                    )
                } else {
                    trf!(
                        "Nodal temperature {} K on {} node(s) (case {}; member = average of end values (undefined = 0), plate = average of corner values (undefined = 0))",
                        "节点温度 {} K 施加于 {} 个节点（工况 {}；杆件取两端平均（未定义按 0），板取角点平均（未定义按 0））",
                        dt.unwrap_or(0.0),
                        nodes.len(),
                        case.0
                    )
                });
            }
            AiCommand::SetAnalysis { .. } => {
                let line = apply_set_analysis(&mut m, cmd).map_err(step)?;
                lines.push(line);
            }
            AiCommand::CreateCombination { name, terms, r#ref } => {
                if let Some(n) = r#ref
                    && combo_refs.contains_key(n)
                {
                    return Err(step(trf!(
                        "duplicate combination ref \"{n}\"",
                        "组合引用“{n}”重复"
                    )));
                }
                if m.combinations().iter().any(|c| c.name == name.trim()) {
                    return Err(step(trf!(
                        "a combination named \"{}\" already exists",
                        "已存在名为“{}”的组合",
                        name.trim()
                    )));
                }
                let combo_terms = resolve_terms(&m, terms).map_err(step)?;
                let id = m
                    .add_load_combination(name)
                    .map_err(|e| step(e.message()))?;
                m.set_combination_terms(id, combo_terms)
                    .map_err(|e| step(e.message()))?;
                if let Some(n) = r#ref {
                    combo_refs.insert(n.clone(), id);
                }
                lines.push(trf!(
                    "Create load combination {} \"{}\" ({})",
                    "创建荷载组合 {}“{}”({})",
                    id.0,
                    name.trim(),
                    terms_label(terms)
                ));
            }
            AiCommand::ModifyCombination {
                combination_id,
                name,
                new_name,
                terms,
            } => {
                let id = resolve_combination(&m, *combination_id, name.as_deref()).map_err(step)?;
                if let Some(t) = terms {
                    let combo_terms = resolve_terms(&m, t).map_err(step)?;
                    m.set_combination_terms(id, combo_terms)
                        .map_err(|e| step(e.message()))?;
                }
                if let Some(n) = new_name {
                    m.rename_load_combination(id, n)
                        .map_err(|e| step(e.message()))?;
                }
                let label = m
                    .combination(id)
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                lines.push(trf!(
                    "Modify load combination {} \"{}\"",
                    "修改荷载组合 {}“{}”",
                    id.0,
                    label
                ));
            }
            AiCommand::DeleteCombination {
                combination_id,
                name,
            } => {
                let id = resolve_combination(&m, *combination_id, name.as_deref()).map_err(step)?;
                let label = m
                    .combination(id)
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                m.delete_load_combination(id)
                    .map_err(|e| step(e.message()))?;
                lines.push(trf!(
                    "Delete load combination {} \"{}\"",
                    "删除荷载组合 {}“{}”",
                    id.0,
                    label
                ));
            }
            AiCommand::LinearArray {
                elements,
                plates,
                nodes,
                dx,
                dy,
                dz,
                count,
                copy_boundary,
                copy_loads,
            } => {
                let sel =
                    resolve_array_selection(&m, &elem_refs, &node_refs, elements, plates, nodes)
                        .map_err(step)?;
                let out = m
                    .transform_selection(
                        &sel,
                        &TransformSpec::Translate {
                            delta: [*dx, *dy, *dz],
                        },
                        TransformMode::Copy { times: *count },
                        array_copy_options(*copy_boundary, *copy_loads),
                    )
                    .map_err(|e| step(e.message()))?;
                lines.push(array_line("Linear array", "线性阵列", &out));
                lines.extend(out.warnings.iter().map(|w| format!("  {w}")));
            }
            AiCommand::PolarArray {
                elements,
                plates,
                nodes,
                center,
                axis,
                angle_deg,
                count,
                copy_boundary,
                copy_loads,
            } => {
                let sel =
                    resolve_array_selection(&m, &elem_refs, &node_refs, elements, plates, nodes)
                        .map_err(step)?;
                let out = m
                    .transform_selection(
                        &sel,
                        &TransformSpec::Rotate {
                            center: center.unwrap_or([0.0; 3]),
                            axis: axis.unwrap_or([0.0, 0.0, 1.0]),
                            angle_deg: *angle_deg,
                        },
                        TransformMode::Copy { times: *count },
                        array_copy_options(*copy_boundary, *copy_loads),
                    )
                    .map_err(|e| step(e.message()))?;
                lines.push(array_line("Polar array", "极坐标阵列", &out));
                lines.extend(out.warnings.iter().map(|w| format!("  {w}")));
            }
            AiCommand::MirrorSelection {
                elements,
                plates,
                nodes,
                plane,
                offset,
                keep_original,
                copy_boundary,
                copy_loads,
            } => {
                let sel =
                    resolve_array_selection(&m, &elem_refs, &node_refs, elements, plates, nodes)
                        .map_err(step)?;
                let o = offset.unwrap_or(0.0);
                let (point, normal) = match plane.as_str() {
                    "xz" => ([0.0, o, 0.0], [0.0, 1.0, 0.0]),
                    "yz" => ([o, 0.0, 0.0], [1.0, 0.0, 0.0]),
                    _ => ([0.0, 0.0, o], [0.0, 0.0, 1.0]),
                };
                let keep = keep_original.unwrap_or(true);
                let out = m
                    .transform_selection(
                        &sel,
                        &TransformSpec::Mirror { point, normal },
                        if keep {
                            TransformMode::Copy { times: 1 }
                        } else {
                            TransformMode::Move
                        },
                        array_copy_options(*copy_boundary, *copy_loads),
                    )
                    .map_err(|e| step(e.message()))?;
                lines.extend(out.warnings.iter().map(|w| format!("  {w}")));
                lines.push(if keep {
                    array_line("Mirror selection", "镜像选择集", &out)
                } else {
                    trf!(
                        "Mirror selection (original moved): {} entit(ies)",
                        "镜像选择集（原实体已移动）：{} 个实体",
                        sel.total()
                    )
                });
            }
            AiCommand::MoveGrid {
                grid_id,
                label,
                position_m,
                move_nodes,
                tolerance_m,
            } => {
                let gid = resolve_grid(&m, *grid_id, label.as_deref()).map_err(step)?;
                let tol = tolerance_m.unwrap_or(crate::storey::DEFAULT_DRIVE_TOL);
                let drive = move_nodes.unwrap_or(true);
                let p = crate::storey::apply_grid_move(&mut m, gid, *position_m, tol, drive)
                    .map_err(step)?;
                lines.push(if p.kind == crate::storey::GridKind::Radial {
                    trf!(
                        "Move radial grid {} to {} degrees (nodes do not move, partial)",
                        "移动放射轴线 {} 至 {}°（节点不移动，partial）",
                        p.label,
                        p.new_position
                    )
                } else if drive {
                    trf!(
                        "Move grid {} from {} to {} m: {} node(s) within {} m translate",
                        "移动轴线 {}：{} → {} m，容差 {} m 内 {} 个节点平移",
                        p.label,
                        p.old_position,
                        p.new_position,
                        p.nodes.len(),
                        tol
                    )
                } else {
                    trf!(
                        "Move grid {} from {} to {} m (axis only, nodes stay)",
                        "移动轴线 {}：{} → {} m（仅轴线，节点不动）",
                        p.label,
                        p.old_position,
                        p.new_position
                    )
                });
            }
            AiCommand::SetStoreyHeight {
                storey_id,
                name,
                height_m,
                mode,
            } => {
                let sid = resolve_storey(&m, *storey_id, name.as_deref()).map_err(step)?;
                let mode = mode
                    .as_deref()
                    .and_then(crate::storey::StoreyDriveMode::parse)
                    .unwrap_or_default();
                let p = crate::storey::apply_storey_height(
                    &mut m,
                    sid,
                    *height_m,
                    mode,
                    crate::storey::DEFAULT_DRIVE_TOL,
                )
                .map_err(step)?;
                lines.push(trf!(
                    "Set storey {} height to {} m ({}): {} node(s) move, {} storey definition(s) shift",
                    "设置楼层 {} 层高为 {} m（{}）：{} 个节点移动，{} 个楼层定义调整",
                    p.name,
                    height_m,
                    crate::i18n::trs(mode.label()),
                    p.nodes.len(),
                    p.shifted_storeys.len()
                ));
            }
            AiCommand::CopyStoreys {
                storey_id,
                name,
                heights_m,
            } => {
                let sid = resolve_storey(&m, *storey_id, name.as_deref()).map_err(step)?;
                let rep = crate::storey::copy_storeys(&mut m, sid, heights_m).map_err(step)?;
                lines.push(trf!(
                    "Copy storeys: {} new storey(s) ({}), {} nodes, {} elements",
                    "复制楼层：新建 {} 层（{}），{} 个节点，{} 个单元",
                    rep.storeys.len(),
                    rep.storeys
                        .iter()
                        .map(|c| format!("{} {} m", c.name, c.height))
                        .collect::<Vec<_>>()
                        .join(", "),
                    rep.total_nodes,
                    rep.total_members
                ));
            }
            AiCommand::ImportTable {
                template,
                text,
                unit_scale,
                on_error,
            } => {
                // Same validation/preview path as the table-import
                // dialog (M4b): apply on the batch clone, so the
                // preview lines are the real outcome and a rejected
                // batch changes nothing.
                let tpl = crate::table_import::TableTemplate::from_key(template)
                    .ok_or_else(|| step(tr("unknown import_table template").to_string()))?;
                let options = crate::table_import::TableImportOptions {
                    unit_scale: unit_scale.unwrap_or(1.0),
                    on_error: match on_error.as_deref() {
                        Some("skip") => crate::table_import::OnError::Skip,
                        _ => crate::table_import::OnError::Abort,
                    },
                    ..Default::default()
                };
                let report = crate::table_import::apply_table_import(&mut m, tpl, text, &options);
                if !report.applied {
                    let first: Vec<String> = report
                        .errors
                        .iter()
                        .take(5)
                        .map(|e| format!("line {}: {}", e.line, e.reason))
                        .collect();
                    return Err(step(trf!(
                        "import_table rejected ({} error row(s), nothing applied): {}",
                        "import_table 被拒绝（{} 行错误，未应用任何更改）：{}",
                        report.errors.len(),
                        first.join("; ")
                    )));
                }
                lines.push(trf!(
                    "Import {} table: {}",
                    "导入{}表：{}",
                    tr(tpl.label()),
                    report.summary()
                ));
                for e in report.errors.iter().take(10) {
                    lines.push(trf!(
                        "  skipped line {}: {}",
                        "  跳过第 {} 行：{}",
                        e.line,
                        e.reason
                    ));
                }
                if report.errors.len() > 10 {
                    lines.push(trf!(
                        "  … and {} more skipped row(s)",
                        "  ……另有 {} 行被跳过",
                        report.errors.len() - 10
                    ));
                }
            }
            AiCommand::ImportMgt { text, mode } => {
                // X1b: same importer as the GUI, on the batch clone;
                // preview lines carry counts + coverage/warnings so
                // the user confirms with the losses visible.
                let (imported, report) = structural_model::mgt::import_mgt(text).map_err(step)?;
                let replace = mode.as_deref() == Some("replace");
                let mut warnings = report.warnings.clone();
                if replace {
                    m = imported;
                } else {
                    let merge_report = structural_model::mgt::merge_models(&mut m, &imported);
                    warnings.extend(merge_report.warnings);
                }
                lines.push(trf!(
                    "Import MGT ({}): {}",
                    "导入 MGT（{}）：{}",
                    if replace {
                        tr("replace current model")
                    } else {
                        tr("merge into current model")
                    },
                    report.summary()
                ));
                for c in report
                    .coverage
                    .iter()
                    .filter(|c| c.status != structural_model::mgt::CoverageStatus::Imported)
                    .take(10)
                {
                    lines.push(format!(
                        "  {}: {} record(s), {}{}",
                        c.section,
                        c.records,
                        c.status.label(),
                        if c.note.is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", c.note)
                        }
                    ));
                }
                for w in warnings.iter().take(10) {
                    lines.push(format!("  {w}"));
                }
                if warnings.len() > 10 {
                    lines.push(trf!(
                        "  … and {} more warning(s)",
                        "  ……另有 {} 条警告",
                        warnings.len() - 10
                    ));
                }
            }
            AiCommand::ExportMgt {} => {
                queries.push(cmd.clone());
                lines.push(tr("Query: MGT export summary").to_string());
            }
            AiCommand::ExportMidasJson {} => {
                queries.push(cmd.clone());
                lines.push(tr("Query: MIDAS JSON export summary").to_string());
            }
            AiCommand::SaveResults {} | AiCommand::LoadResults {} => {
                if result_file.is_some() {
                    return Err(step(tr(
                        "only one result-file operation (save_results / load_results) per batch",
                    )
                    .to_string()));
                }
                let save = matches!(cmd, AiCommand::SaveResults {});
                result_file_index = Some(i);
                result_file = Some(if save {
                    ResultFileOp::Save
                } else {
                    ResultFileOp::Load
                });
                lines.push(if save {
                    tr("Save current results to the same-stem .aps result file beside the model file (stale results are refused; the model fingerprint is recorded).").to_string()
                } else {
                    tr("Load results from the same-stem .aps result file beside the model file (refused unless its model fingerprint matches the current model).").to_string()
                });
            }
            AiCommand::CreateStructureGroup { name, elements } => {
                let ids: Vec<u32> = elements
                    .iter()
                    .map(|e| resolve_elem(&m, &elem_refs, e).map(|id| id.0))
                    .collect::<Result<_, _>>()
                    .map_err(step)?;
                let line = apply_group(&mut m, "structure", name, ids, &[]).map_err(step)?;
                lines.push(line);
            }
            AiCommand::CreateBoundaryGroup { name, nodes } => {
                let ids: Vec<u32> = nodes
                    .iter()
                    .map(|n| resolve_node(&m, &node_refs, n).map(|id| id.0))
                    .collect::<Result<_, _>>()
                    .map_err(step)?;
                let line = apply_group(&mut m, "boundary", name, ids, &[]).map_err(step)?;
                lines.push(line);
            }
            AiCommand::CreateLoadGroup { name, case_ids } => {
                for id in case_ids {
                    if m.load_case(LoadCaseId(*id)).is_none() {
                        return Err(step(trf!(
                            "load case {} does not exist",
                            "荷载工况 {} 不存在",
                            id
                        )));
                    }
                }
                let line = apply_group(&mut m, "load", name, Vec::new(), case_ids).map_err(step)?;
                lines.push(line);
            }
            AiCommand::ChangeGroup {
                kind,
                target,
                nodes,
                case_ids,
                add_only,
            } => {
                use structural_model::stage::{ChangeGroupKind, ChangeGroupMode};
                let (gkind, ids): (ChangeGroupKind, Vec<u32>) = match kind.as_str() {
                    "boundary" => (
                        ChangeGroupKind::Boundary,
                        nodes
                            .iter()
                            .map(|n| resolve_node(&m, &node_refs, n).map(|id| id.0))
                            .collect::<Result<_, _>>()
                            .map_err(step)?,
                    ),
                    _ => {
                        for id in case_ids {
                            if m.load_case(LoadCaseId(*id)).is_none() {
                                return Err(step(trf!(
                                    "load case {} does not exist",
                                    "荷载工况 {} 不存在",
                                    id
                                )));
                            }
                        }
                        (ChangeGroupKind::Load, case_ids.clone())
                    }
                };
                let mode = if *add_only == Some(true) {
                    ChangeGroupMode::AddOnly
                } else {
                    ChangeGroupMode::Exclusive
                };
                let mut data = m.construction().clone();
                let pv = data
                    .apply_change_group(gkind, &ids, target, mode)
                    .map_err(step)?;
                data.validate(&m).map_err(step)?;
                m.edit_loads(|l| l.stage = data)
                    .map_err(|e| step(e.message()))?;
                lines.push(trf!(
                    "Change {} group: move {} id(s) into \"{}\" ({})",
                    "修改{}组：将 {} 个对象移入“{}” （{}）",
                    if crate::i18n::is_zh() {
                        if kind == "boundary" {
                            "边界"
                        } else {
                            "荷载"
                        }
                    } else {
                        kind.as_str()
                    },
                    pv.ids.len(),
                    pv.target,
                    if mode == ChangeGroupMode::Exclusive {
                        trf!("exclusive move", "独占移动")
                    } else {
                        trf!("add only", "仅添加")
                    }
                ));
                if pv.stage_refs.is_empty() {
                    lines.push(trf!(
                        "  no construction stage references the affected groups",
                        "  没有施工阶段引用受影响的组"
                    ));
                } else {
                    for (stage, group) in &pv.stage_refs {
                        lines.push(trf!(
                            "  stage \"{stage}\" references group \"{group}\"",
                            "  施工阶段“{stage}”引用组“{group}”"
                        ));
                    }
                }
                let counts: Vec<String> = pv
                    .counts
                    .iter()
                    .map(|(n, before, after)| format!("{n}: {before} \u{2192} {after}"))
                    .collect();
                lines.push(trf!(
                    "  group counts after move: {}",
                    "  移动后各组计数：{}",
                    counts.join(", ")
                ));
            }
            AiCommand::CreateStage { .. } => {
                let line = apply_create_stage(&mut m, cmd).map_err(step)?;
                lines.push(line);
            }
            AiCommand::DeleteStage { name } => {
                let mut data = m.construction().clone();
                let before_len = data.stages.len();
                data.stages.retain(|st| st.name != name.trim());
                if data.stages.len() == before_len {
                    return Err(step(trf!(
                        "construction stage \"{}\" does not exist",
                        "施工阶段“{}”不存在",
                        name.trim()
                    )));
                }
                data.validate(&m).map_err(step)?;
                m.edit_loads(|l| l.stage = data)
                    .map_err(|e| step(e.message()))?;
                lines.push(trf!(
                    "Delete construction stage \"{}\"",
                    "删除施工阶段“{}”",
                    name.trim()
                ));
            }
            AiCommand::SetMesh {
                target_size_m,
                min_angle_deg,
                max_nodes,
                smooth_iterations,
                adaptive_fraction,
                reset,
            } => {
                let mut settings = if *reset == Some(true) {
                    structural_model::free_mesh::FreeMeshSettings::default()
                } else {
                    mesh_settings.unwrap_or(current_mesh)
                };
                if let Some(v) = target_size_m {
                    settings.target_size = *v;
                }
                if let Some(v) = min_angle_deg {
                    settings.min_angle_deg = *v;
                }
                if let Some(v) = max_nodes {
                    settings.max_nodes = *v as usize;
                }
                if let Some(v) = smooth_iterations {
                    settings.smooth_iterations = *v as usize;
                }
                if let Some(v) = adaptive_fraction {
                    settings.adaptive_fraction = *v;
                }
                settings = settings.sanitized();
                lines.push(trf!(
                    "Set mesh settings: target size {} m, min angle {}°, max nodes {}, smoothing {} pass(es), adaptive fraction {} (stored with project views, not in undo stack)",
                    "设置网格参数：目标尺寸 {} m、最小角 {}°、最大节点 {}、平滑 {} 轮、自适应比例 {}（存项目视图设置，不进撤销栈）",
                    settings.target_size,
                    settings.min_angle_deg,
                    settings.max_nodes,
                    settings.smooth_iterations,
                    settings.adaptive_fraction
                ));
                mesh_settings = Some(settings);
            }
            AiCommand::GenerateMesh { .. } => {
                let line = apply_generate_mesh(
                    &mut m,
                    cmd,
                    &node_refs,
                    mesh_settings.unwrap_or(current_mesh),
                )
                .map_err(step)?;
                lines.push(line);
            }
            AiCommand::SetDesign { .. } => {
                let line = apply_set_design(&mut m, cmd).map_err(step)?;
                lines.push(line);
            }
            AiCommand::RunDesign { kind } => {
                run_design = Some(kind.clone());
                lines.push(trf!(
                    "Run design check: {}",
                    "运行设计验算：{}",
                    tr(design_kind_label(kind))
                ));
            }
            AiCommand::QueryDesign { kind, .. } => {
                queries.push(cmd.clone());
                lines.push(match kind {
                    Some(k) => trf!(
                        "Query design results: {}",
                        "查询设计结果：{}",
                        tr(design_kind_label(k))
                    ),
                    None => tr("Query design results: all checks").to_string(),
                });
            }
            AiCommand::CreateTemplate { .. } => {
                let line = apply_create_template(&mut m, cmd).map_err(step)?;
                lines.push(line);
            }
            AiCommand::RunAnalysis { kind } => {
                let kind = kind.as_deref().unwrap_or("static");
                run_analysis_index = Some(i);
                run_analysis = Some(kind.to_string());
                lines.push(if kind == "time_history" {
                    trf!(
                        "Run time-history analysis (saved Time History settings; ground + dynamic nodal + time-varying static loads)",
                        "运行时程分析（使用已保存的时程设置；地面+动力节点+时变静力荷载）"
                    )
                } else if kind == "nonlinear" {
                    tr("Run nonlinear analysis").to_string()
                } else if kind == "pushover" {
                    trf!(
                        "Run pushover analysis (saved Pushover settings, uniform steps)",
                        "运行推覆分析（使用已保存的推覆设置，均匀步）"
                    )
                } else {
                    tr("Run analysis").to_string()
                });
            }
            AiCommand::CreateSection { .. } => {
                let line = apply_create_section(&mut m, cmd).map_err(step)?;
                lines.push(line);
            }
            AiCommand::CreateMaterial { .. } => {
                let line = apply_create_material(&mut m, cmd).map_err(step)?;
                lines.push(line);
            }
            AiCommand::ToolboxCheck { .. } => {
                // Validate now so a bad check rejects the batch at
                // preview time instead of failing as a query.
                toolbox_report(cmd).map_err(step)?;
                queries.push(cmd.clone());
                lines.push(tr("Query: structural toolbox check").to_string());
            }
            AiCommand::TimeFunction {
                name,
                unit,
                outside,
                points,
                delete,
            } => {
                use crate::dynamic_loads::{OutsideInterval, TimeFunction, TimeFunctionUnit};
                let name = name.trim().to_string();
                if *delete == Some(true) {
                    let fid = m
                        .loads()
                        .dynamic
                        .function_by_name(&name)
                        .map(|f| f.id)
                        .ok_or_else(|| {
                            step(trf!(
                                "time function '{}' does not exist",
                                "时间函数“{}”不存在",
                                name
                            ))
                        })?;
                    let refs = m.loads().dynamic.function_refs(fid)
                        + usize::from(m.loads().analysis_round.th.ground_function == fid);
                    if refs > 0 {
                        return Err(step(trf!(
                            "time function '{}' is referenced by {} dynamic/time-varying load(s) / the ground selection — remove those first",
                            "时间函数“{}”被 {} 个动力/时变荷载/地面选择引用——请先移除引用",
                            name,
                            refs
                        )));
                    }
                    m.edit_loads(|l| l.dynamic.functions.retain(|f| f.id != fid))
                        .map_err(|e| step(e.message()))?;
                    lines.push(trf!("Delete time function '{}'", "删除时间函数“{}”", name));
                } else {
                    let unit = unit.as_deref().map(|u| match u {
                        "g" => TimeFunctionUnit::G,
                        "mps2" => TimeFunctionUnit::Mps2,
                        _ => TimeFunctionUnit::Dimensionless,
                    });
                    let outside = outside.as_deref().map(|o| {
                        if o == "hold" {
                            OutsideInterval::Hold
                        } else {
                            OutsideInterval::Zero
                        }
                    });
                    let points = points.clone().unwrap_or_default();
                    let mut fid = 0;
                    let mut created = false;
                    m.edit_loads(|l| {
                        match l.dynamic.functions.iter_mut().find(|f| f.name == name) {
                            Some(f) => {
                                fid = f.id;
                                if let Some(u) = unit {
                                    f.unit = u;
                                }
                                if let Some(o) = outside {
                                    f.outside = o;
                                }
                                f.points = points.clone();
                            }
                            None => {
                                created = true;
                                fid = l.dynamic.alloc_function_id();
                                l.dynamic.functions.push(TimeFunction {
                                    id: fid,
                                    name: name.clone(),
                                    unit: unit.unwrap_or_default(),
                                    outside: outside.unwrap_or_default(),
                                    points: points.clone(),
                                    source: String::new(),
                                });
                            }
                        }
                    })
                    .map_err(|e| step(e.message()))?;
                    let f = m.loads().dynamic.function(fid).expect("just written");
                    lines.push(trf!(
                        "Time function {} '{}' ({}, {}, {} point(s), peak {:.4}){}",
                        "时间函数 {}“{}”({}，{}，{} 个点，峰值 {:.4}）{}",
                        fid,
                        name,
                        f.unit.token(),
                        f.outside.token(),
                        f.points.len(),
                        f.peak().0,
                        if created {
                            trf!(" — created", "——新建")
                        } else {
                            trf!(" — updated", "——已更新")
                        }
                    ));
                }
            }
            AiCommand::DynamicNodalLoad {
                id,
                node,
                function,
                factor,
                fx,
                fy,
                fz,
                mx,
                my,
                mz,
                enabled,
                arrival,
                phase_deg,
                delete,
            } => {
                use crate::dynamic_loads::DynamicNodalLoad;
                if *delete == Some(true) {
                    let lid = id.unwrap_or(0);
                    if m.loads().dynamic.load(lid).is_none() {
                        return Err(step(trf!(
                            "dynamic nodal load #{} does not exist",
                            "动力节点荷载 #{} 不存在",
                            lid
                        )));
                    }
                    m.edit_loads(|l| l.dynamic.loads.retain(|x| x.id != lid))
                        .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Delete dynamic nodal load #{}",
                        "删除动力节点荷载 #{}",
                        lid
                    ));
                } else {
                    let node_id = match node {
                        Some(n) => Some(resolve_node(&m, &node_refs, n).map_err(step)?.0),
                        None => None,
                    };
                    let function_id = match function {
                        Some(name) => Some(
                            m.loads()
                                .dynamic
                                .function_by_name(name.trim())
                                .map(|f| f.id)
                                .ok_or_else(|| {
                                    step(trf!(
                                        "time function '{}' does not exist — define it first (time_function)",
                                        "时间函数“{}”不存在——请先用 time_function 定义",
                                        name
                                    ))
                                })?,
                        ),
                        None => None,
                    };
                    let comps = [fx, fy, fz, mx, my, mz];
                    let mut lid = id.unwrap_or(0);
                    let mut created = false;
                    m.edit_loads(|l| {
                        match id.and_then(|want| l.dynamic.loads.iter_mut().find(|x| x.id == want))
                        {
                            Some(load) => {
                                if let Some(n) = node_id {
                                    load.node = n;
                                }
                                if let Some(f) = function_id {
                                    load.function = f;
                                }
                                if let Some(v) = factor {
                                    load.factor = *v;
                                }
                                for (a, v) in comps.iter().enumerate() {
                                    if let Some(v) = v {
                                        load.components[a] = v * 1000.0;
                                    }
                                }
                                if let Some(e) = enabled {
                                    load.enabled = *e;
                                }
                                if let Some(v) = arrival {
                                    load.arrival = *v;
                                }
                                if let Some(v) = phase_deg {
                                    load.phase_deg = *v;
                                }
                            }
                            None => {
                                if id.is_some() {
                                    // Unknown id: leave unchanged;
                                    // reported below via lookup.
                                    return;
                                }
                                created = true;
                                lid = l.dynamic.alloc_load_id();
                                let mut load = DynamicNodalLoad {
                                    id: lid,
                                    node: node_id.unwrap_or(0),
                                    function: function_id.unwrap_or(0),
                                    factor: factor.unwrap_or(1.0),
                                    components: [0.0; 6],
                                    enabled: enabled.unwrap_or(true),
                                    arrival: arrival.unwrap_or(0.0),
                                    phase_deg: phase_deg.unwrap_or(0.0),
                                };
                                for (a, v) in comps.iter().enumerate() {
                                    if let Some(v) = v {
                                        load.components[a] = v * 1000.0;
                                    }
                                }
                                l.dynamic.loads.push(load);
                            }
                        }
                    })
                    .map_err(|e| step(e.message()))?;
                    let load = m.loads().dynamic.load(lid).ok_or_else(|| {
                        step(trf!(
                            "dynamic nodal load #{} does not exist",
                            "动力节点荷载 #{} 不存在",
                            lid
                        ))
                    })?;
                    let fname = m
                        .loads()
                        .dynamic
                        .function(load.function)
                        .map(|f| f.name.clone())
                        .unwrap_or_default();
                    lines.push(trf!(
                        "Dynamic nodal load {} on node {} × function '{}' (factor {:.3}, Fx={:.1} Fy={:.1} Fz={:.1} kN, Mx={:.1} My={:.1} Mz={:.1} kN·m, arrival {:.3} s, phase {:.1}°, {}){}",
                        "动力节点荷载 {} 于节点 {} × 函数“{}” (系数 {:.3}，Fx={:.1} Fy={:.1} Fz={:.1} kN，Mx={:.1} My={:.1} Mz={:.1} kN·m，到达 {:.3} s，相位 {:.1}°，{}){}",
                        lid,
                        load.node,
                        fname,
                        load.factor,
                        load.components[0] / 1000.0,
                        load.components[1] / 1000.0,
                        load.components[2] / 1000.0,
                        load.components[3] / 1000.0,
                        load.components[4] / 1000.0,
                        load.components[5] / 1000.0,
                        load.arrival,
                        load.phase_deg,
                        if load.enabled {
                            trf!("enabled", "启用")
                        } else {
                            trf!("disabled", "禁用")
                        },
                        if created {
                            trf!(" — created", "——新建")
                        } else {
                            trf!(" — updated", "——已更新")
                        }
                    ));
                }
            }
            AiCommand::TimeVaryingStaticLoad {
                id,
                case_id,
                case,
                function,
                factor,
                enabled,
                arrival,
                delete,
            } => {
                use crate::dynamic_loads::TimeVaryingStaticLoad;
                if *delete == Some(true) {
                    let lid = id.unwrap_or(0);
                    if m.loads().dynamic.time_varying_load(lid).is_none() {
                        return Err(step(trf!(
                            "time varying static load #{} does not exist",
                            "时变静力荷载 #{} 不存在",
                            lid
                        )));
                    }
                    m.edit_loads(|l| l.dynamic.time_varying.retain(|x| x.id != lid))
                        .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Delete time varying static load #{}",
                        "删除时变静力荷载 #{}",
                        lid
                    ));
                } else {
                    let case_ref = match (case_id, case) {
                        (Some(cid), _) => Some(
                            m.load_cases()
                                .iter()
                                .find(|c| c.id.0 == *cid)
                                .map(|c| c.id.0)
                                .ok_or_else(|| {
                                    step(trf!(
                                        "load case #{} does not exist",
                                        "荷载工况 #{} 不存在",
                                        cid
                                    ))
                                })?,
                        ),
                        (None, Some(name)) => Some(
                            m.load_cases()
                                .iter()
                                .find(|c| c.name == name.trim())
                                .map(|c| c.id.0)
                                .ok_or_else(|| {
                                    step(trf!(
                                        "load case '{}' does not exist",
                                        "荷载工况“{}”不存在",
                                        name
                                    ))
                                })?,
                        ),
                        (None, None) => None,
                    };
                    let function_id = match function {
                        Some(name) => Some(
                            m.loads()
                                .dynamic
                                .function_by_name(name.trim())
                                .map(|f| f.id)
                                .ok_or_else(|| {
                                    step(trf!(
                                        "time function '{}' does not exist — define it first (time_function)",
                                        "时间函数“{}”不存在——请先用 time_function 定义",
                                        name
                                    ))
                                })?,
                        ),
                        None => None,
                    };
                    let mut lid = id.unwrap_or(0);
                    let mut created = false;
                    m.edit_loads(|l| {
                        match id.and_then(|want| {
                            l.dynamic.time_varying.iter_mut().find(|x| x.id == want)
                        }) {
                            Some(load) => {
                                if let Some(c) = case_ref {
                                    load.case = c;
                                }
                                if let Some(f) = function_id {
                                    load.function = f;
                                }
                                if let Some(v) = factor {
                                    load.factor = *v;
                                }
                                if let Some(e) = enabled {
                                    load.enabled = *e;
                                }
                                if let Some(v) = arrival {
                                    load.arrival = *v;
                                }
                            }
                            None => {
                                if id.is_some() {
                                    return;
                                }
                                created = true;
                                lid = l.dynamic.alloc_time_varying_id();
                                l.dynamic.time_varying.push(TimeVaryingStaticLoad {
                                    id: lid,
                                    case: case_ref.unwrap_or(0),
                                    function: function_id.unwrap_or(0),
                                    factor: factor.unwrap_or(1.0),
                                    enabled: enabled.unwrap_or(true),
                                    arrival: arrival.unwrap_or(0.0),
                                });
                            }
                        }
                    })
                    .map_err(|e| step(e.message()))?;
                    let load = m.loads().dynamic.time_varying_load(lid).ok_or_else(|| {
                        step(trf!(
                            "time varying static load #{} does not exist",
                            "时变静力荷载 #{} 不存在",
                            lid
                        ))
                    })?;
                    let case_name = m
                        .load_cases()
                        .iter()
                        .find(|c| c.id.0 == load.case)
                        .map(|c| c.name.clone())
                        .unwrap_or_default();
                    let fname = m
                        .loads()
                        .dynamic
                        .function(load.function)
                        .map(|f| f.name.clone())
                        .unwrap_or_default();
                    lines.push(trf!(
                        "Time varying static load {}: case '{}' × factor {:.3} × function '{}' (arrival {:.3} s, {}; function = total history, zero initial state){}",
                        "时变静力荷载 {}：工况“{}”× 系数 {:.3} × 函数“{}” (到达 {:.3} s，{}；函数为总历程，零初值）{}",
                        lid,
                        case_name,
                        load.factor,
                        fname,
                        load.arrival,
                        if load.enabled {
                            trf!("enabled", "启用")
                        } else {
                            trf!("disabled", "禁用")
                        },
                        if created {
                            trf!(" — created", "——新建")
                        } else {
                            trf!(" — updated", "——已更新")
                        }
                    ));
                }
            }
            AiCommand::ResultFunction {
                name,
                channel,
                node,
                dir,
                member,
                end,
                delete,
            } => {
                use crate::dynamic_loads::{ResultChannel, ResultFunction};
                let name = name.trim().to_string();
                if *delete == Some(true) {
                    let fid = m
                        .loads()
                        .dynamic
                        .result_function_by_name(&name)
                        .map(|f| f.id)
                        .ok_or_else(|| {
                            step(trf!(
                                "result function '{}' does not exist",
                                "结果函数“{}”不存在",
                                name
                            ))
                        })?;
                    let refs = m.loads().dynamic.result_function_refs(fid);
                    if refs > 0 {
                        return Err(step(trf!(
                            "result function '{}' is referenced by {} concurrent result group(s) — remove those first",
                            "结果函数“{}”被 {} 个并发结果组引用——请先移除引用",
                            name,
                            refs
                        )));
                    }
                    m.edit_loads(|l| l.dynamic.result_functions.retain(|f| f.id != fid))
                        .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Delete result function '{}'",
                        "删除结果函数“{}”",
                        name
                    ));
                } else {
                    let channel_v = channel.as_deref().map(|c| match c {
                        "vel" => ResultChannel::Vel,
                        "accel_rel" => ResultChannel::AccelRel,
                        "accel_abs" => ResultChannel::AccelAbs,
                        "base_shear" => ResultChannel::BaseShear,
                        "member_force" => ResultChannel::MemberForce,
                        "reaction" => ResultChannel::Reaction,
                        "general_link_force" => ResultChannel::GeneralLinkForce,
                        _ => ResultChannel::Disp,
                    });
                    let dir_v = dir.as_deref().map(|d| match d {
                        "dy" | "vy" | "fy" => 1,
                        "dz" | "vz" | "fz" => 2,
                        "rx" | "t" | "mx" => 3,
                        "ry" | "my" => 4,
                        "rz" | "mz" => 5,
                        _ => 0,
                    });
                    let end_v = end.as_deref().map(|e| if e == "j" { 1u8 } else { 0u8 });
                    let node_id = match node {
                        Some(n) => Some(resolve_node(&m, &node_refs, n).map_err(step)?.0),
                        None => None,
                    };
                    let existing = m.loads().dynamic.result_function_by_name(&name).cloned();
                    if existing.is_none() {
                        match channel_v {
                            Some(ResultChannel::MemberForce)
                            | Some(ResultChannel::GeneralLinkForce) => {
                                if member.is_none() {
                                    return Err(step(tr(
                                        "result_function member_force/general_link_force needs member (element / general-link id)",
                                    )
                                    .to_string()));
                                }
                            }
                            Some(ResultChannel::BaseShear) => {}
                            _ => {
                                if node_id.is_none() {
                                    return Err(step(tr(
                                        "result_function needs node (except base_shear/member_force/general_link_force)",
                                    )
                                    .to_string()));
                                }
                            }
                        }
                    }
                    let mut created = false;
                    m.edit_loads(|l| {
                        match l
                            .dynamic
                            .result_functions
                            .iter_mut()
                            .find(|f| f.name == name)
                        {
                            Some(f) => {
                                if let Some(c) = channel_v {
                                    f.channel = c;
                                    if matches!(
                                        c,
                                        ResultChannel::BaseShear
                                            | ResultChannel::MemberForce
                                            | ResultChannel::GeneralLinkForce
                                    ) {
                                        f.node = 0;
                                    }
                                }
                                if let Some(n) = node_id
                                    && !matches!(
                                        f.channel,
                                        ResultChannel::BaseShear
                                            | ResultChannel::MemberForce
                                            | ResultChannel::GeneralLinkForce
                                    )
                                {
                                    f.node = n;
                                }
                                if let Some(d) = dir_v {
                                    f.dir = d;
                                }
                                if let Some(mb) = member {
                                    f.member = *mb;
                                }
                                if let Some(e) = end_v {
                                    f.end = e;
                                }
                            }
                            None => {
                                created = true;
                                let id = l.dynamic.alloc_result_function_id();
                                let ch = channel_v.unwrap_or_default();
                                l.dynamic.result_functions.push(ResultFunction {
                                    id,
                                    name: name.clone(),
                                    channel: ch,
                                    node: if matches!(
                                        ch,
                                        ResultChannel::BaseShear
                                            | ResultChannel::MemberForce
                                            | ResultChannel::GeneralLinkForce
                                    ) {
                                        0
                                    } else {
                                        node_id.unwrap_or(0)
                                    },
                                    dir: dir_v.unwrap_or(0),
                                    member: member.unwrap_or(0),
                                    end: end_v.unwrap_or(0),
                                });
                            }
                        }
                    })
                    .map_err(|e| step(e.message()))?;
                    let f = m
                        .loads()
                        .dynamic
                        .result_function_by_name(&name)
                        .expect("just written");
                    lines.push(trf!(
                        "Result function {} '{}': {} node {} member/link {} end {} {} ({}){}",
                        "结果函数 {}“{}”：{} 节点 {} 单元/连接 {} 端 {} {}（{}）{}",
                        f.id,
                        name,
                        f.channel.token(),
                        f.node,
                        f.member,
                        f.end,
                        f.channel.comp_label(f.dir),
                        f.channel.unit_for_dir(f.dir),
                        if created {
                            trf!(" — created", "——新建")
                        } else {
                            trf!(" — updated", "——已更新")
                        }
                    ));
                }
            }
            AiCommand::ConcurrentResultGroup {
                name,
                governing,
                members,
                delete,
            } => {
                use crate::dynamic_loads::ConcurrentResultGroup;
                let name = name.trim().to_string();
                if *delete == Some(true) {
                    if !m
                        .loads()
                        .dynamic
                        .concurrent_groups
                        .iter()
                        .any(|g| g.name == name)
                    {
                        return Err(step(trf!(
                            "concurrent result group '{}' does not exist",
                            "并发结果组“{}”不存在",
                            name
                        )));
                    }
                    m.edit_loads(|l| l.dynamic.concurrent_groups.retain(|g| g.name != name))
                        .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Delete concurrent result group '{}'",
                        "删除并发结果组“{}”",
                        name
                    ));
                } else {
                    let resolve = |n: &str| {
                        m.loads()
                            .dynamic
                            .result_function_by_name(n.trim())
                            .map(|f| f.id)
                            .ok_or_else(|| {
                                step(trf!(
                                    "result function '{}' does not exist — define it first (result_function)",
                                    "结果函数“{}”不存在——请先用 result_function 定义",
                                    n
                                ))
                            })
                    };
                    let governing_id = resolve(governing.as_deref().unwrap_or(""))?;
                    let mut member_ids = Vec::new();
                    for n in members.as_deref().unwrap_or(&[]) {
                        member_ids.push(resolve(n)?);
                    }
                    if !member_ids.contains(&governing_id) {
                        return Err(step(
                            tr("concurrent_result_group governing must be one of members")
                                .to_string(),
                        ));
                    }
                    let mut created = false;
                    m.edit_loads(|l| {
                        match l
                            .dynamic
                            .concurrent_groups
                            .iter_mut()
                            .find(|g| g.name == name)
                        {
                            Some(g) => {
                                g.governing = governing_id;
                                g.members = member_ids.clone();
                            }
                            None => {
                                created = true;
                                let id = l.dynamic.alloc_concurrent_group_id();
                                l.dynamic.concurrent_groups.push(ConcurrentResultGroup {
                                    id,
                                    name: name.clone(),
                                    governing: governing_id,
                                    members: member_ids.clone(),
                                });
                            }
                        }
                    })
                    .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Concurrent result group '{}': governing '{}', {} member(s) read at the governing peak instant{}",
                        "并发结果组“{}”：主控“{}”，{} 个成员在主控峰值时刻取值{}",
                        name,
                        governing.as_deref().unwrap_or(""),
                        member_ids.len(),
                        if created {
                            trf!(" — created", "——新建")
                        } else {
                            trf!(" — updated", "——已更新")
                        }
                    ));
                }
            }
            AiCommand::SetGroupDamping {
                enabled,
                kind,
                entries,
                base_zeta,
                base_alpha,
                base_beta,
                clear,
            } => {
                use structural_model::dynamics::{
                    GroupDampingData, GroupDampingEntry, GroupDampingKind,
                };
                let mut gd = if *clear == Some(true) {
                    GroupDampingData::default()
                } else {
                    m.analysis_control().group_damping.clone()
                };
                if let Some(v) = enabled {
                    gd.enabled = *v;
                }
                if let Some(k) = kind {
                    gd.kind = if k == "mass_stiffness" {
                        GroupDampingKind::MassStiffness
                    } else {
                        GroupDampingKind::StrainEnergy
                    };
                }
                if let Some(v) = base_zeta {
                    gd.base_zeta = *v;
                }
                if let Some(v) = base_alpha {
                    gd.base_alpha = *v;
                }
                if let Some(v) = base_beta {
                    gd.base_beta = *v;
                }
                if let Some(entries) = entries {
                    let mut resolved = Vec::new();
                    for e in entries {
                        let name = e.group.trim();
                        if !m
                            .loads()
                            .stage
                            .structure_groups
                            .iter()
                            .any(|g| g.name == name)
                        {
                            return Err(step(trf!(
                                "structure group \"{name}\" does not exist",
                                "结构组“{name}”不存在"
                            )));
                        }
                        resolved.push(GroupDampingEntry {
                            group: name.to_string(),
                            alpha: e.alpha.unwrap_or(0.0),
                            beta: e.beta.unwrap_or(0.0),
                            zeta: e.zeta.unwrap_or(0.05),
                        });
                    }
                    gd.entries = resolved;
                }
                gd.validate().map_err(step)?;
                let desc = structural_model::group_damping::damping_source_note(&gd);
                m.edit_loads(|l| l.analysis.group_damping = gd.clone())
                    .map_err(|e| step(e.message()))?;
                lines.push(match desc {
                    Some(d) => trf!(
                        "Set group damping: {} ({} entr(ies); partial approximations — relay them)",
                        "设置组阻尼：{}（{} 条目；partial 近似——请转述）",
                        d,
                        gd.entries.len()
                    ),
                    None => trf!(
                        "Group damping disabled (uniform ζ / Rayleigh settings apply again)",
                        "组阻尼已禁用（恢复统一 ζ / Rayleigh 设置）"
                    ),
                });
            }
            AiCommand::SetInitialForces {
                mode,
                geometric,
                global_factor,
                p_delta_coupling,
                p_delta_factor,
                buckling,
                buckling_factor,
                modal_stress_stiffening,
                modal_factor,
                element,
                balance_force_tol,
                balance_moment_tol,
                equilibrium_modal_stiffening,
                load_contribution,
                clear,
            } => {
                use structural_model::initial_forces::{
                    BucklingParticipation, ElementInitialForce, GeometricInitialForce,
                    InitialForceData, InitialForceMode, LoadContributionEntry, PDeltaCoupling,
                    constant_fill,
                };
                let mut ifd = if *clear == Some(true) {
                    InitialForceData::default()
                } else {
                    m.loads().initial_forces.clone()
                };
                if let Some(v) = mode {
                    ifd.mode = if v == "equilibrium" {
                        InitialForceMode::Equilibrium
                    } else {
                        InitialForceMode::GeometricOnly
                    };
                }
                if let Some(entries) = geometric {
                    ifd.geometric = entries
                        .iter()
                        .map(|e| GeometricInitialForce {
                            member: e.member,
                            n: e.n_kn * 1000.0,
                        })
                        .collect();
                }
                if let Some(v) = global_factor {
                    ifd.global_factor = *v;
                }
                if let Some(v) = p_delta_coupling {
                    ifd.p_delta_coupling = match v.as_str() {
                        "fixed" => PDeltaCoupling::Fixed,
                        "ignore" => PDeltaCoupling::Ignore,
                        _ => PDeltaCoupling::Add,
                    };
                }
                if let Some(v) = p_delta_factor {
                    ifd.p_delta_factor = *v;
                }
                if let Some(v) = buckling {
                    ifd.buckling = match v.as_str() {
                        "variable" => BucklingParticipation::Variable,
                        "ignore" => BucklingParticipation::Ignore,
                        _ => BucklingParticipation::Constant,
                    };
                }
                if let Some(v) = buckling_factor {
                    ifd.buckling_factor = *v;
                }
                if let Some(v) = modal_stress_stiffening {
                    ifd.modal_stress_stiffening = *v;
                }
                if let Some(v) = modal_factor {
                    ifd.modal_factor = *v;
                }
                if let Some(entries) = element {
                    ifd.element = entries
                        .iter()
                        .map(|e| ElementInitialForce {
                            member: e.member,
                            f: match e.f_kn {
                                Some(f) => f.map(|v| v * 1000.0),
                                None => constant_fill(
                                    e.n_kn.unwrap_or(0.0) * 1000.0,
                                    e.my_knm.unwrap_or(0.0) * 1000.0,
                                    e.mz_knm.unwrap_or(0.0) * 1000.0,
                                ),
                            },
                            stage: e.stage.clone().filter(|t| !t.trim().is_empty()),
                        })
                        .collect();
                }
                if let Some(v) = balance_force_tol {
                    ifd.balance_force_tol = *v;
                }
                if let Some(v) = balance_moment_tol {
                    ifd.balance_moment_tol = *v;
                }
                if let Some(v) = equilibrium_modal_stiffening {
                    ifd.equilibrium_modal_stiffening = *v;
                }
                let member_ids: Vec<u32> = m.members().iter().map(|x| x.id.0).collect();
                // Full validation on a candidate (balance /
                // released ends / stage names / cable rule).
                let mut candidate = m.clone();
                candidate
                    .edit_loads(|l| {
                        l.initial_forces = ifd.clone();
                        if let Some(entries) = load_contribution {
                            l.load_contribution.entries = entries
                                .iter()
                                .map(|e| LoadContributionEntry {
                                    case: e.case,
                                    factor: e.factor,
                                })
                                .collect();
                        }
                    })
                    .map_err(|e| step(e.message()))?;
                let warnings = candidate.validate_initial_forces(false).map_err(step)?;
                candidate
                    .loads()
                    .load_contribution
                    .validate()
                    .map_err(step)?;
                for e in &candidate.loads().load_contribution.entries {
                    if !candidate.load_cases().iter().any(|c| c.id.0 == e.case) {
                        return Err(step(trf!(
                            "load-contribution case {} does not exist",
                            "荷载贡献工况 {} 不存在",
                            e.case
                        )));
                    }
                }
                let ctl = m.analysis_control();
                let paths = ifd.effective_paths(
                    ctl.p_delta.is_some(),
                    ctl.buckling.is_some(),
                    ctl.eigen.is_some() || !ctl.rs_cases.is_empty(),
                );
                let cov = ifd.coverage(member_ids.len());
                m = candidate;
                lines.push(trf!(
                    "Set initial forces: mode {}, {} geometric / {} element entr(ies) covering {}/{} members, global factor {}; effective in: {}; geometric N0 enters geometric stiffness only and is NOT included in design forces, equilibrium baseline IS included in design forces exactly once (partial — relay that)",
                    "设置初始力：模式 {}，{} 条几何 / {} 条单元条目覆盖 {}/{} 个构件，全局系数 {}；生效于：{}；几何 N0 仅进入几何刚度、未计入设计内力，平衡基准已计入设计内力且只计一次（partial——请转述）",
                    ifd.mode.label(),
                    ifd.geometric.len(),
                    ifd.element.len(),
                    cov.listed,
                    cov.total_members,
                    ifd.global_factor,
                    if paths.is_empty() {
                        trf!("nothing (no effective path — results will not include them)", "无（无生效路径——结果不含初始力）")
                    } else {
                        paths.join(", ")
                    }
                ));
                for w in warnings {
                    lines.push(w);
                }
            }
            AiCommand::QueryInitialForces {} => {
                queries.push(cmd.clone());
                lines.push(tr("Query: initial forces").to_string());
            }
            AiCommand::SetCsPs {
                composite_sections,
                time_loads,
                boundary_changes,
                boundary_assignments,
                external_cases,
                prestress_beam_loads,
                tendon_locations,
                pre_composite_sections,
                clear,
            } => {
                use structural_model::cs_ps::{
                    BoundaryChangeAssignment, BoundaryChangeSet, BoundaryChangeTarget,
                    BoundaryChangeType, CompositeSectionDef, CsPsData, ExternalPretensionCase,
                    PreCompositeSectionDef, PrestressBeamLoad, TendonCompositeLocation,
                    TendonLocationEntry, TimeLoadEntry, WetConcreteBearer,
                };
                let mut data = if *clear == Some(true) {
                    CsPsData::default()
                } else {
                    m.loads().cs_ps.clone()
                };
                if let Some(entries) = composite_sections {
                    data.composite_sections = entries
                        .iter()
                        .map(|e| CompositeSectionDef {
                            name: e.name.clone(),
                            member: e.member,
                            part1_material: e.part1_material,
                            part1_section: e.part1_section,
                            part2_material: e.part2_material,
                            part2_section: e.part2_section,
                            effective_stage: e.effective_stage.clone().unwrap_or_default(),
                            wet_concrete_bearer: e
                                .wet_concrete_bearer
                                .as_deref()
                                .and_then(WetConcreteBearer::from_code)
                                .unwrap_or_default(),
                            wet_concrete_factor: e.wet_concrete_factor.unwrap_or(1.0),
                        })
                        .collect();
                }
                if let Some(entries) = time_loads {
                    data.time_loads = entries
                        .iter()
                        .map(|e| TimeLoadEntry {
                            name: e.name.clone(),
                            group: e.group.clone(),
                            stage: e.stage.clone(),
                            age_offset_days: e.age_offset_days,
                        })
                        .collect();
                }
                if let Some(entries) = boundary_changes {
                    data.boundary_changes = entries
                        .iter()
                        .map(|e| BoundaryChangeSet {
                            name: e.name.clone(),
                            boundary_groups: e.boundary_groups.clone(),
                            types: e
                                .types
                                .iter()
                                .filter_map(|t| BoundaryChangeType::from_code(t))
                                .collect(),
                            stiffness_reduction_factor: e.stiffness_reduction_factor.unwrap_or(1.0),
                        })
                        .collect();
                }
                if let Some(entries) = boundary_assignments {
                    data.boundary_assignments = entries
                        .iter()
                        .map(|e| BoundaryChangeAssignment {
                            set: e.set.clone(),
                            target: match (e.case, &e.analysis) {
                                (Some(case), _) => BoundaryChangeTarget::LoadCase(case),
                                (_, Some(kind)) => BoundaryChangeTarget::Analysis(kind.clone()),
                                _ => BoundaryChangeTarget::LoadCase(0),
                            },
                            enabled: e.enabled.unwrap_or(true),
                        })
                        .collect();
                }
                if let Some(entries) = external_cases {
                    data.external_cases = entries
                        .iter()
                        .map(|e| ExternalPretensionCase {
                            case: e.case,
                            external_pretension: e.external_pretension.unwrap_or(true),
                        })
                        .collect();
                }
                if let Some(entries) = prestress_beam_loads {
                    data.prestress_beam_loads = entries
                        .iter()
                        .map(|e| PrestressBeamLoad {
                            name: e.name.clone(),
                            case: e.case,
                            member: e.member,
                            force: e.force_kn * 1000.0,
                            e_end: e.e_end,
                            e_mid: e.e_mid,
                            e_end_j: e.e_end_j,
                        })
                        .collect();
                }
                if let Some(entries) = tendon_locations {
                    data.tendon_locations = entries
                        .iter()
                        .map(|e| TendonLocationEntry {
                            tendon: e.tendon.clone(),
                            member: e.member,
                            location: TendonCompositeLocation::from_code(&e.location)
                                .unwrap_or_default(),
                        })
                        .collect();
                }
                if let Some(entries) = pre_composite_sections {
                    data.pre_composite_sections = entries
                        .iter()
                        .map(|e| PreCompositeSectionDef {
                            name: e.name.clone(),
                            member: e.member,
                            part1_material: e.part1_material,
                            part1_section: e.part1_section,
                            part2_material: e.part2_material,
                            part2_section: e.part2_section,
                        })
                        .collect();
                }
                // Full validation on a candidate: dangling stage /
                // group / case references refused by name, whole
                // batch rejected (clone dry-run).
                let mut candidate = m.clone();
                candidate
                    .edit_loads(|l| l.cs_ps = data.clone())
                    .map_err(|e| step(e.message()))?;
                let warnings = candidate.validate_cs_ps(candidate.loads()).map_err(step)?;
                m = candidate;
                lines.push(trf!(
                    "Set CS/PS data: {} composite-section definition(s) (recorded only — NOT applied by the solver yet, CSb; relay that), {} time-load age offset(s), {} boundary-change set(s) / {} assignment(s), {} external-type case marker(s), {} prestress beam load(s) (equivalent loads in the named case; element covered by a tendon profile rejected — double counting), {} tendon-location entr(ies) (recorded caliber; equivalent loads NOT recomputed — relay that), {} pre-composite definition(s) (composite from activation stage; static results exclude composite action) (partial)",
                    "设置施工阶段/预应力数据：组合截面定义 {} 条（施工阶段分析自生效阶段应用；静力/PostCS 不含组合作用——请转述），时间荷载龄期偏置 {} 条，边界变更集 {} 个 / 指派 {} 条，体外型工况标记 {} 条，预应力梁单元荷载 {} 条（等效荷载施加于指定工况；已被钢束线形覆盖的单元拒绝——防双计），组合截面钢束位置 {} 条（仅记录口径；等效荷载不重算——请转述），预组合截面定义 {} 条（自激活阶段组合；静力结果不含组合作用）（partial）",
                    data.composite_sections.len(),
                    data.time_loads.len(),
                    data.boundary_changes.len(),
                    data.boundary_assignments.len(),
                    data.external_cases.len(),
                    data.prestress_beam_loads.len(),
                    data.tendon_locations.len(),
                    data.pre_composite_sections.len()
                ));
                for w in warnings {
                    lines.push(w);
                }
            }
            AiCommand::QueryCsPs {} => {
                queries.push(cmd.clone());
                lines.push(tr("Query: CS/PS data").to_string());
            }
            AiCommand::QueryOptimalDesign { .. } => {
                queries.push(cmd.clone());
                lines.push(
                    tr("Query: Steel/SRC optimal design report (suggestion only, no write-back)")
                        .to_string(),
                );
            }
            AiCommand::SurfaceLane {
                name,
                plates,
                heading_deg,
                offset,
                width,
                direction,
                distribution_width,
                delete,
            } => {
                use structural_model::moving::{LaneDirection, MovingLoadData, SurfaceLane};
                let lane_name = name.clone().unwrap_or_else(|| {
                    format!(
                        "Surface lane {}",
                        MovingLoadData::next_id(m.moving().surface_lanes.iter().map(|l| l.id))
                    )
                });
                if *delete == Some(true) {
                    let Some(pos) = m
                        .moving()
                        .surface_lanes
                        .iter()
                        .position(|l| l.name == lane_name)
                    else {
                        return Err(step(trf!(
                            "surface lane \"{lane_name}\" does not exist",
                            "面车道“{lane_name}”不存在"
                        )));
                    };
                    let id = m.moving().surface_lanes[pos].id;
                    m.edit_loads(|l| {
                        l.moving.surface_lanes.remove(pos);
                        for c in &mut l.moving.cases {
                            c.surface_lanes.retain(|x| *x != id);
                        }
                    })
                    .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Delete surface lane \"{}\" (removed from moving cases)",
                        "删除面车道“{}” （已从移动工况移除）",
                        lane_name
                    ));
                } else {
                    let plates = plates.clone().unwrap_or_default();
                    for pid in &plates {
                        if !m.plates().plates.iter().any(|x| x.id == *pid) {
                            return Err(step(trf!(
                                "plate {pid} does not exist",
                                "板单元 {pid} 不存在"
                            )));
                        }
                    }
                    let dir = match direction.as_deref() {
                        Some("forward") => LaneDirection::Forward,
                        Some("backward") => LaneDirection::Backward,
                        _ => LaneDirection::Both,
                    };
                    let existing = m
                        .moving()
                        .surface_lanes
                        .iter()
                        .find(|l| l.name == lane_name)
                        .map(|l| l.id);
                    let id = existing.unwrap_or_else(|| {
                        MovingLoadData::next_id(m.moving().surface_lanes.iter().map(|l| l.id))
                    });
                    let lane = SurfaceLane {
                        id,
                        name: lane_name.clone(),
                        plates,
                        heading_deg: heading_deg.unwrap_or(0.0),
                        offset: offset.unwrap_or(0.0),
                        width: width.unwrap_or(3.5),
                        direction: dir,
                        distribution_width: distribution_width.unwrap_or(0.0),
                    };
                    let n_plates = lane.plates.len();
                    m.edit_loads(|l| {
                        if let Some(pos) = l.moving.surface_lanes.iter().position(|x| x.id == id) {
                            l.moving.surface_lanes[pos] = lane;
                        } else {
                            l.moving.surface_lanes.push(lane);
                        }
                    })
                    .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "{} surface lane \"{}\" ({} plates; influence surfaces are partial: selected channels only, mesh-dependent peaks)",
                        "{}面车道“{}” （{} 块板；影响面为 partial：仅选定通道，峰值与网格相关）",
                        if existing.is_some() {
                            tr("Update")
                        } else {
                            tr("Create")
                        },
                        lane_name,
                        n_plates
                    ));
                }
            }
            AiCommand::SurfaceChannels { channels, clear } => {
                use structural_model::moving::{ChannelKind, SurfaceChannel};
                let resolved: Vec<SurfaceChannel> = if *clear == Some(true) {
                    Vec::new()
                } else {
                    channels
                        .clone()
                        .unwrap_or_default()
                        .iter()
                        .map(|c| SurfaceChannel {
                            kind: match c.kind.as_str() {
                                "displacement" => ChannelKind::Displacement,
                                "reaction" => ChannelKind::Reaction,
                                "member_force" => ChannelKind::MemberForce,
                                _ => ChannelKind::PlateCentroid,
                            },
                            id: c.id,
                            component: c.component,
                        })
                        .collect()
                };
                let n = resolved.len();
                let cap = m.moving().control.max_channels;
                m.edit_loads(|l| l.moving.surface_channels = resolved)
                    .map_err(|e| step(e.message()))?;
                lines.push(trf!(
                    "Set {} selected influence-surface channel(s) (cap {}; unselected components are unavailable, never zero)",
                    "设置 {} 个已选影响面通道（上限 {}；未选分量不可用，绝非零）",
                    n,
                    cap
                ));
            }
            AiCommand::UserSurfaceLoad {
                name,
                q_kn_m2,
                p_kn,
                wheel_track,
            } => {
                use structural_model::moving::{MovingLoadData, Vehicle, VehicleKind};
                let vname = name
                    .clone()
                    .unwrap_or_else(|| "User surface load".to_string());
                let existing = m
                    .moving()
                    .vehicles
                    .iter()
                    .find(|v| v.name == vname)
                    .map(|v| v.id);
                let id = existing.unwrap_or_else(|| {
                    MovingLoadData::next_id(m.moving().vehicles.iter().map(|v| v.id))
                });
                let vehicle = Vehicle {
                    id,
                    name: vname.clone(),
                    kind: VehicleKind::UserSurface {
                        q: q_kn_m2 * 1e3,
                        p: p_kn * 1e3,
                    },
                    wheel_track: wheel_track.unwrap_or(1.8),
                };
                m.edit_loads(|l| {
                    if let Some(pos) = l.moving.vehicles.iter().position(|x| x.id == id) {
                        l.moving.vehicles[pos] = vehicle;
                    } else {
                        l.moving.vehicles.push(vehicle);
                    }
                })
                .map_err(|e| step(e.message()))?;
                lines.push(trf!(
                    "{} user surface load \"{}\" q = {} kN/m², P = {} kN (surface lanes only; not a JTG lane-load width conversion, partial)",
                    "{}用户面荷载“{}” q = {} kN/m²，P = {} kN（仅面车道；不是 JTG 车道荷载宽度换算，partial）",
                    if existing.is_some() {
                        tr("Update")
                    } else {
                        tr("Create")
                    },
                    vname,
                    q_kn_m2,
                    p_kn
                ));
            }
            AiCommand::SetGroupAlpha {
                group,
                alpha,
                clear,
            } => {
                let name = group.trim();
                if !m
                    .loads()
                    .stage
                    .structure_groups
                    .iter()
                    .any(|g| g.name == name)
                {
                    return Err(step(trf!(
                        "structure group \"{name}\" does not exist",
                        "结构组“{name}”不存在"
                    )));
                }
                if *clear == Some(true) {
                    view_effects.push(ViewEffect::GroupAlpha {
                        group: name.to_string(),
                        alpha: None,
                    });
                    lines.push(trf!(
                        "Clear per-group alpha of structure group \"{}\" (members back to the global alpha; view state, not in undo stack)",
                        "清除结构组“{}”的逐组透明度（单元回到全局透明度；视图状态，不进撤销栈）",
                        name
                    ));
                } else {
                    let a = alpha.unwrap_or(1.0);
                    view_effects.push(ViewEffect::GroupAlpha {
                        group: name.to_string(),
                        alpha: Some(a),
                    });
                    lines.push(trf!(
                        "Set member alpha of structure group \"{}\" to {:.2} (members only, plates/solids keep the global alpha — partial; view state, not in undo stack)",
                        "将结构组“{}”的单元透明度设为 {:.2}（仅单元，板/实体保持全局透明度——partial；视图状态，不进撤销栈）",
                        name,
                        a
                    ));
                }
            }
            AiCommand::SetIsosurface {
                enabled,
                level,
                clear_level,
                alpha,
            } => {
                let level = if *clear_level == Some(true) {
                    Some(None)
                } else {
                    level.map(Some)
                };
                view_effects.push(ViewEffect::Isosurface {
                    enabled: *enabled,
                    level,
                    alpha: *alpha,
                });
                lines.push(trf!(
                    "Set solid isosurface display (enabled: {}, level: {}, alpha: {}; project-view state, not in undo stack; nodal-averaged field — partial)",
                    "设置实体等值面显示（启用：{}，等值：{}，透明度：{}；项目视图状态，不进撤销栈；节点平均场——partial）",
                    enabled.map_or("—".to_string(), |v| v.to_string()),
                    match level {
                        Some(Some(v)) => format!("{v:.4e}"),
                        Some(None) => trf!("legend midpoint", "图例中点"),
                        None => "—".to_string(),
                    },
                    alpha.map_or("—".to_string(), |v| format!("{v:.2}"))
                ));
            }
            AiCommand::NamedPlane {
                name,
                origin,
                x_axis,
                y_axis,
                delete,
            } => {
                let name = name.trim();
                if *delete == Some(true) {
                    view_effects.push(ViewEffect::NamedPlane {
                        name: name.to_string(),
                        ucs: None,
                    });
                    lines.push(trf!(
                        "Delete named plane \"{}\" (project-view state, not in undo stack)",
                        "删除命名平面“{}” （项目视图状态，不进撤销栈）",
                        name
                    ));
                } else {
                    let o = origin.unwrap_or([0.0; 3]);
                    let x = x_axis.unwrap_or([1.0, 0.0, 0.0]);
                    let y = y_axis.unwrap_or([0.0, 1.0, 0.0]);
                    let ucs = structural_model::ucs::Ucs::from_three_points(
                        o,
                        [o[0] + x[0], o[1] + x[1], o[2] + x[2]],
                        [o[0] + y[0], o[1] + y[1], o[2] + y[2]],
                    )
                    .map_err(|_| {
                        step(trf!(
                            "named plane \"{name}\" axes are degenerate",
                            "命名平面“{name}”的轴退化"
                        ))
                    })?;
                    view_effects.push(ViewEffect::NamedPlane {
                        name: name.to_string(),
                        ucs: Some(ucs),
                    });
                    lines.push(trf!(
                        "Save named plane \"{}\" (project-view state, not in undo stack; drawing on arbitrary planes is partial)",
                        "保存命名平面“{}” （项目视图状态，不进撤销栈；在任意平面上绘图为 partial）",
                        name
                    ));
                }
            }
            AiCommand::VehicleClass {
                name,
                mode,
                entries,
                delete,
            } => {
                use structural_model::moving::{
                    MovingLoadData, VehicleClass, VehicleClassEntry, VehicleClassMode,
                };
                let cname = name.clone().unwrap_or_else(|| "Vehicle class".to_string());
                if *delete == Some(true) {
                    let Some(pos) = m
                        .moving()
                        .vehicle_classes
                        .iter()
                        .position(|c| c.name == cname)
                    else {
                        return Err(step(trf!(
                            "vehicle class \"{cname}\" does not exist",
                            "车辆类“{cname}”不存在"
                        )));
                    };
                    let id = m.moving().vehicle_classes[pos].id;
                    m.edit_loads(|l| {
                        l.moving.vehicle_classes.remove(pos);
                        for c in &mut l.moving.cases {
                            if c.vehicle_class == Some(id) {
                                c.vehicle_class = None;
                            }
                        }
                    })
                    .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Delete vehicle class \"{}\" (unassigned from moving cases)",
                        "删除车辆类“{}” （已从移动工况取消指派）",
                        cname
                    ));
                } else {
                    let mut resolved = Vec::new();
                    for e in entries.clone().unwrap_or_default() {
                        let Some(v) = m.moving().vehicles.iter().find(|v| v.name == e.vehicle)
                        else {
                            return Err(step(trf!(
                                "vehicle \"{}\" does not exist",
                                "车辆“{}”不存在",
                                e.vehicle
                            )));
                        };
                        resolved.push(VehicleClassEntry {
                            vehicle: v.id,
                            factor: e.factor.unwrap_or(1.0),
                        });
                    }
                    let existing = m
                        .moving()
                        .vehicle_classes
                        .iter()
                        .find(|c| c.name == cname)
                        .map(|c| c.id);
                    let id = existing.unwrap_or_else(|| {
                        MovingLoadData::next_id(m.moving().vehicle_classes.iter().map(|c| c.id))
                    });
                    let class = VehicleClass {
                        id,
                        name: cname.clone(),
                        mode: if mode.as_deref() == Some("weighted_sum") {
                            VehicleClassMode::WeightedSum
                        } else {
                            VehicleClassMode::Envelope
                        },
                        entries: resolved,
                    };
                    let n = class.entries.len();
                    m.edit_loads(|l| {
                        if let Some(pos) = l.moving.vehicle_classes.iter().position(|x| x.id == id)
                        {
                            l.moving.vehicle_classes[pos] = class;
                        } else {
                            l.moving.vehicle_classes.push(class);
                        }
                    })
                    .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "{} vehicle class \"{}\" ({} vehicles, {}; assign it in Moving Load Cases; partial: Civil native semantics unverified)",
                        "{}车辆类“{}” （{} 辆车，{}；在移动荷载工况中指派；partial：Civil 原生语义未核实）",
                        if existing.is_some() {
                            tr("Update")
                        } else {
                            tr("Create")
                        },
                        cname,
                        n,
                        tr(mode.as_deref().unwrap_or("envelope"))
                    ));
                }
            }
            AiCommand::LaneSupport {
                name,
                lane,
                node,
                scope,
                width,
                span_ref,
                coefficient,
                min_factor,
                apply,
                delete,
            } => {
                use structural_model::moving::{LaneSupport, LaneSupportScope, MovingLoadData};
                let sname = name.clone().unwrap_or_else(|| "Lane support".to_string());
                if *delete == Some(true) {
                    let Some(pos) = m
                        .moving()
                        .lane_supports
                        .iter()
                        .position(|x| x.name == sname)
                    else {
                        return Err(step(trf!(
                            "lane support \"{sname}\" does not exist",
                            "车道支承“{sname}”不存在"
                        )));
                    };
                    m.edit_loads(|l| {
                        l.moving.lane_supports.remove(pos);
                    })
                    .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Delete lane support \"{}\"",
                        "删除车道支承“{}”",
                        sname
                    ));
                } else {
                    let lane_name = lane.clone().unwrap_or_default();
                    let Some(lane_id) = m
                        .moving()
                        .lanes
                        .iter()
                        .find(|l| l.name == lane_name)
                        .map(|l| l.id)
                    else {
                        return Err(step(trf!(
                            "traffic lane \"{lane_name}\" does not exist",
                            "车道“{lane_name}”不存在"
                        )));
                    };
                    let node_id = node.unwrap_or(0);
                    if !m.nodes().iter().any(|n| n.id.0 == node_id) {
                        return Err(step(trf!(
                            "node {node_id} does not exist",
                            "节点 {node_id} 不存在"
                        )));
                    }
                    let existing = m
                        .moving()
                        .lane_supports
                        .iter()
                        .find(|x| x.name == sname)
                        .map(|x| x.id);
                    let id = existing.unwrap_or_else(|| {
                        MovingLoadData::next_id(m.moving().lane_supports.iter().map(|x| x.id))
                    });
                    let support = LaneSupport {
                        id,
                        name: sname.clone(),
                        lane: lane_id,
                        node: node_id,
                        scope: match scope.as_deref() {
                            Some("all_forces") => LaneSupportScope::AllForces,
                            Some("reaction") => LaneSupportScope::Reaction,
                            _ => LaneSupportScope::NegativeMoment,
                        },
                        width: width.unwrap_or(1.0),
                        span_ref: span_ref.unwrap_or(0.0),
                        coefficient: coefficient.unwrap_or(0.5),
                        min_factor: min_factor.unwrap_or(0.75),
                        apply: apply.unwrap_or(true),
                    };
                    m.edit_loads(|l| {
                        if let Some(pos) = l.moving.lane_supports.iter().position(|x| x.id == id) {
                            l.moving.lane_supports[pos] = support;
                        } else {
                            l.moving.lane_supports.push(support);
                        }
                    })
                    .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "{} lane support \"{}\" on lane \"{}\" node {} (partial coefficients, GUI-editable; unselected surface components skipped and counted)",
                        "{}车道支承“{}” （车道“{}”，节点 {}；系数 partial、GUI 可编辑；未选面分量跳过并计数）",
                        if existing.is_some() {
                            tr("Update")
                        } else {
                            tr("Create")
                        },
                        sname,
                        lane_name,
                        node_id
                    ));
                }
            }
            AiCommand::ReactionPosition {
                name,
                lane,
                node,
                angle_deg,
                use_lane_heading,
                delete,
            } => {
                use structural_model::moving::{MovingLoadData, ReactionPosition};
                let rname = name
                    .clone()
                    .unwrap_or_else(|| "Reaction position".to_string());
                if *delete == Some(true) {
                    let Some(pos) = m
                        .moving()
                        .reaction_positions
                        .iter()
                        .position(|x| x.name == rname)
                    else {
                        return Err(step(trf!(
                            "reaction position \"{rname}\" does not exist",
                            "按位置反力“{rname}”不存在"
                        )));
                    };
                    m.edit_loads(|l| {
                        l.moving.reaction_positions.remove(pos);
                    })
                    .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "Delete reaction position \"{}\"",
                        "删除按位置反力“{}”",
                        rname
                    ));
                } else {
                    let lane_name = lane.clone().unwrap_or_default();
                    let Some(lane_id) = m
                        .moving()
                        .lanes
                        .iter()
                        .find(|l| l.name == lane_name)
                        .map(|l| l.id)
                    else {
                        return Err(step(trf!(
                            "traffic lane \"{lane_name}\" does not exist",
                            "车道“{lane_name}”不存在"
                        )));
                    };
                    let node_id = node.unwrap_or(0);
                    if !m.nodes().iter().any(|n| n.id.0 == node_id) {
                        return Err(step(trf!(
                            "node {node_id} does not exist",
                            "节点 {node_id} 不存在"
                        )));
                    }
                    let existing = m
                        .moving()
                        .reaction_positions
                        .iter()
                        .find(|x| x.name == rname)
                        .map(|x| x.id);
                    let id = existing.unwrap_or_else(|| {
                        MovingLoadData::next_id(m.moving().reaction_positions.iter().map(|x| x.id))
                    });
                    let def = ReactionPosition {
                        id,
                        name: rname.clone(),
                        lane: lane_id,
                        node: node_id,
                        angle_deg: angle_deg.unwrap_or(0.0),
                        use_lane_heading: use_lane_heading.unwrap_or(true),
                    };
                    m.edit_loads(|l| {
                        if let Some(pos) =
                            l.moving.reaction_positions.iter().position(|x| x.id == id)
                        {
                            l.moving.reaction_positions[pos] = def;
                        } else {
                            l.moving.reaction_positions.push(def);
                        }
                    })
                    .map_err(|e| step(e.message()))?;
                    lines.push(trf!(
                        "{} reaction-by-position \"{}\" (lane \"{}\", node {}; local/global station tables after analysis, partial)",
                        "{}按位置反力“{}” （车道“{}”，节点 {}；分析后局部/全局计算点表，partial）",
                        if existing.is_some() {
                            tr("Update")
                        } else {
                            tr("Create")
                        },
                        rname,
                        lane_name,
                        node_id
                    ));
                }
            }
            AiCommand::QueryMovingOptimization { .. } => {
                queries.push(cmd.clone());
                lines.push(
                    tr("Query: moving load optimization scan (entry-level, partial)").to_string(),
                );
            }
            AiCommand::QuerySanity { .. } => {
                queries.push(cmd.clone());
                lines.push(tr("Query: result sanity checks").to_string());
            }
            AiCommand::QueryResults { .. } | AiCommand::ModelSummary {} => {
                validate_query_ids(&m, cmd).map_err(step)?;
                queries.push(cmd.clone());
                lines.push(match cmd {
                    AiCommand::ModelSummary {} => tr("Query: model summary").to_string(),
                    AiCommand::QueryResults { kind, .. } => trf!(
                        "Query results: {}",
                        "查询结果：{}",
                        tr(match kind.as_str() {
                            "displacements" => "displacements",
                            "reactions" => "reactions",
                            "forces" => "element forces",
                            "digest" => "result digest",
                            "spring_forces" => "spring forces",
                            "link_forces" => "link forces",
                            "rigid_forces" => "rigid constraint forces",
                            "influence_surface" => "influence surface",
                            _ => "design ratios",
                        })
                    ),
                    _ => unreachable!(),
                });
            }
        }
    }
    let _ = plate_refs; // plate refs are recorded for symmetry; v1 has no plate-ref consumer
    let changed = m.fingerprint() != before;
    Ok((
        m,
        ApplyOutcome {
            lines,
            run_analysis,
            run_design,
            mesh_settings,
            view_effects,
            queries,
            result_file,
            result_file_after_analysis: matches!(
                (result_file_index, run_analysis_index),
                (Some(rf), Some(ra)) if rf > ra
            ),
            changed,
        },
    ))
}

/// English label of a design kind (translated at display time).
pub fn design_kind_label(kind: &str) -> &'static str {
    match kind {
        "steel" => "Steel design",
        "concrete" => "Concrete design",
        "steel_intl" => "Steel design (AISC/EC3)",
        "timber" => "Timber design",
        "seismic" => "Seismic design",
        "composite" => "Composite design",
        "building" => "Building design",
        "bridge" => "Bridge design",
        "connections" => "Connection design",
        "psc" => "PSC design",
        _ => "Design",
    }
}

/// Create a structure / boundary / load group (round 3), validated
/// against the whole construction data before applying.
fn apply_group(
    m: &mut EditModel,
    kind: &str,
    name: &str,
    ids: Vec<u32>,
    case_ids: &[u32],
) -> Result<String, String> {
    use structural_model::stage::{LoadGroup, NamedGroup};
    let name = name.trim().to_string();
    let mut data = m.construction().clone();
    let exists = match kind {
        "structure" => data.structure_groups.iter().any(|g| g.name == name),
        "boundary" => data.boundary_groups.iter().any(|g| g.name == name),
        _ => data.load_groups.iter().any(|g| g.name == name),
    };
    if exists {
        return Err(trf!(
            "a {kind} group named \"{name}\" already exists",
            "已存在名为“{name}”的{kind}组"
        ));
    }
    let count = if kind == "load" {
        case_ids.len()
    } else {
        ids.len()
    };
    match kind {
        "structure" => data.structure_groups.push(NamedGroup {
            name: name.clone(),
            ids,
        }),
        "boundary" => data.boundary_groups.push(NamedGroup {
            name: name.clone(),
            ids,
        }),
        _ => data.load_groups.push(LoadGroup {
            name: name.clone(),
            cases: case_ids.to_vec(),
        }),
    }
    data.validate(m)?;
    m.edit_loads(|l| l.stage = data).map_err(|e| e.message())?;
    Ok(match kind {
        "structure" => trf!(
            "Create structure group \"{name}\" ({count} element(s))",
            "创建结构组“{name}”（{count} 个单元）"
        ),
        "boundary" => trf!(
            "Create boundary group \"{name}\" ({count} node(s))",
            "创建边界组“{name}”（{count} 个节点）"
        ),
        _ => trf!(
            "Create load group \"{name}\" ({count} load case(s))",
            "创建荷载组“{name}”（{count} 个工况）"
        ),
    })
}

/// Create a construction stage (round 3).
fn apply_create_stage(m: &mut EditModel, cmd: &AiCommand) -> Result<String, String> {
    use structural_model::stage::{GroupActivation, StageDef};
    let AiCommand::CreateStage {
        name,
        duration_days,
        elements_on,
        elements_off,
        boundaries_on,
        boundaries_off,
        loads_on,
        loads_off,
        extra_steps_days,
    } = cmd
    else {
        unreachable!()
    };
    let name = name.trim().to_string();
    let mut data = m.construction().clone();
    if data.stages.iter().any(|st| st.name == name) {
        return Err(trf!(
            "a construction stage named \"{name}\" already exists",
            "已存在名为“{name}”的施工阶段"
        ));
    }
    let stage = StageDef {
        name: name.clone(),
        duration: *duration_days,
        elements_on: elements_on
            .iter()
            .map(|a| GroupActivation {
                group: a.group.trim().to_string(),
                age: a.age_days.unwrap_or(7.0),
            })
            .collect(),
        elements_off: elements_off.iter().map(|n| n.trim().to_string()).collect(),
        boundaries_on: boundaries_on.iter().map(|n| n.trim().to_string()).collect(),
        boundaries_off: boundaries_off
            .iter()
            .map(|n| n.trim().to_string())
            .collect(),
        loads_on: loads_on.iter().map(|n| n.trim().to_string()).collect(),
        loads_off: loads_off.iter().map(|n| n.trim().to_string()).collect(),
        tendons_on: Vec::new(),
        extra_steps: extra_steps_days.clone(),
    };
    let on = stage.elements_on.len();
    data.stages.push(stage);
    // Strict: unknown groups / bad ages reject the whole batch.
    data.validate(m)?;
    m.edit_loads(|l| l.stage = data).map_err(|e| e.message())?;
    Ok(trf!(
        "Create construction stage \"{name}\" (duration {duration_days} d, activates {on} structure group(s); stage {}/{})",
        "创建施工阶段“{name}”（持续 {duration_days} 天，激活 {on} 个结构组；第 {}/{} 阶段）",
        m.construction().stages.len(),
        m.construction().stages.len()
    ))
}

/// Generate a mesh on the batch clone (round 3).
fn apply_generate_mesh(
    m: &mut EditModel,
    cmd: &AiCommand,
    node_refs: &HashMap<String, NodeId>,
    current_mesh: structural_model::free_mesh::FreeMeshSettings,
) -> Result<String, String> {
    use structural_model::free_mesh::{FreeMeshInput, FreeMeshSettings};
    use structural_model::plate::PlateKind;
    let AiCommand::GenerateMesh {
        kind,
        corners,
        nx,
        ny,
        polygon,
        holes,
        plane,
        offset_m,
        target_size_m,
        min_angle_deg,
        max_nodes,
        origin,
        size_m,
        divisions,
        thickness_m,
        triangles,
        material_id,
    } = cmd
    else {
        unreachable!()
    };
    if let Some(mid) = material_id
        && m.material(MaterialId(*mid)).is_none()
    {
        return Err(trf!("material {} does not exist", "材料 {} 不存在", mid));
    }
    let thickness = thickness_m.unwrap_or(0.2);
    match kind.as_str() {
        "area" => {
            let corners = corners.as_ref().unwrap();
            let mut ids = [NodeId(0); 4];
            for (slot, r) in ids.iter_mut().zip(corners) {
                *slot = match r {
                    NodeRef::Id(id) if m.node(NodeId(*id)).is_some() => NodeId(*id),
                    NodeRef::Id(id) => {
                        return Err(trf!("node {} does not exist", "节点 {} 不存在", id));
                    }
                    NodeRef::Ref(name) => *node_refs.get(name).ok_or_else(|| {
                        trf!(
                            "unknown node ref \"{name}\" (define it with create_node ref first)",
                            "未知节点引用“{name}”（请先用 create_node 的 ref 定义）"
                        )
                    })?,
                };
            }
            let (nx, ny) = (nx.unwrap_or(4) as usize, ny.unwrap_or(4) as usize);
            let (nodes, plates) = m
                .generate_area_mesh(
                    ids,
                    nx,
                    ny,
                    1.0,
                    1.0,
                    thickness,
                    PlateKind::Thin,
                    *material_id,
                    triangles.unwrap_or(false),
                )
                .map_err(|e| e.message())?;
            Ok(trf!(
                "Generate area mesh {nx}×{ny}: {} new node(s), {} plate(s), thickness {thickness} m",
                "生成面网格 {nx}×{ny}：新建 {} 个节点、{} 个板单元，厚 {thickness} m",
                nodes.len(),
                plates.len()
            ))
        }
        "free" => {
            let settings = FreeMeshSettings {
                target_size: target_size_m.unwrap_or(current_mesh.target_size),
                min_angle_deg: min_angle_deg.unwrap_or(current_mesh.min_angle_deg),
                max_nodes: max_nodes.map_or(current_mesh.max_nodes, |n| n as usize),
                ..current_mesh
            }
            .sanitized();
            let input = FreeMeshInput {
                outer: polygon.clone().unwrap(),
                holes: holes.clone().unwrap_or_default(),
                refinement_points: Vec::new(),
                refinement_lines: Vec::new(),
            };
            let offset = offset_m.unwrap_or(0.0);
            let (origin3, u, v) = match plane.as_deref() {
                Some("xz") => ([0.0, offset, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
                Some("yz") => ([offset, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
                _ => ([0.0, 0.0, offset], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            };
            let (nodes, plates, mesh) = m
                .generate_free_mesh_plates(
                    origin3,
                    u,
                    v,
                    &input,
                    &settings,
                    thickness,
                    PlateKind::Thin,
                    *material_id,
                )
                .map_err(|e| e.message())?;
            Ok(trf!(
                "Generate free mesh (target {} m, min angle {}°): {} new node(s), {} triangle plate(s), {} mesh node(s) total, thickness {thickness} m",
                "生成自由网格（目标 {} m、最小角 {}°）：新建 {} 个节点、{} 个三角形板单元，网格共 {} 个节点，厚 {thickness} m",
                settings.target_size,
                settings.min_angle_deg,
                nodes.len(),
                plates.len(),
                mesh.points.len()
            ))
        }
        _ => {
            // box
            let origin = origin.unwrap_or([0.0; 3]);
            let size = size_m.unwrap();
            let div = divisions.unwrap_or([2, 2, 2]);
            let axes = [
                [size[0], 0.0, 0.0],
                [0.0, size[1], 0.0],
                [0.0, 0.0, size[2]],
            ];
            let (nodes, solids) = m
                .generate_box_mesh(
                    origin,
                    axes,
                    [div[0] as usize, div[1] as usize, div[2] as usize],
                    [1.0, 1.0, 1.0],
                    *material_id,
                    structural_model::solid::SolidIntegration::Full,
                )
                .map_err(|e| e.message())?;
            Ok(trf!(
                "Generate box mesh {}×{}×{}: {} new node(s), {} solid(s)",
                "生成六面体网格 {}×{}×{}：新建 {} 个节点、{} 个实体单元",
                div[0],
                div[1],
                div[2],
                nodes.len(),
                solids.len()
            ))
        }
    }
}

/// Apply coefficient overrides by key; unknown keys are an error
/// naming the key (never silently ignored).
fn apply_coefficients(
    fields: Vec<(&'static str, &mut f64)>,
    coefficients: &std::collections::BTreeMap<String, f64>,
    kind: &str,
) -> Result<Vec<String>, String> {
    let mut fields = fields;
    let mut applied = Vec::new();
    for (key, value) in coefficients {
        match fields.iter_mut().find(|(k, _)| *k == key.as_str()) {
            Some((_, slot)) => {
                **slot = *value;
                applied.push(format!("{key}={value}"));
            }
            None => {
                return Err(trf!(
                    "unknown coefficient \"{key}\" for design kind \"{kind}\" (keys match the GUI coefficient grid)",
                    "设计类型“{kind}”没有系数“{key}”（键名与 GUI 系数表一致）"
                ));
            }
        }
    }
    Ok(applied)
}

/// Configure a design check on the batch clone (round 3).
fn apply_set_design(m: &mut EditModel, cmd: &AiCommand) -> Result<String, String> {
    let AiCommand::SetDesign {
        kind,
        combos_uls,
        combos_sls,
        combos_quasi,
        coefficients,
        reset_coefficients,
    } = cmd
    else {
        unreachable!()
    };
    for list in [combos_uls, combos_sls, combos_quasi].into_iter().flatten() {
        for id in list {
            if !m.combinations().iter().any(|c| c.id.0 == *id) {
                return Err(trf!(
                    "load combination {} does not exist",
                    "荷载组合 {} 不存在",
                    id
                ));
            }
        }
    }
    let reset = *reset_coefficients == Some(true);
    let coeffs = coefficients.clone().unwrap_or_default();
    let mut applied: Vec<String> = Vec::new();
    let mut loads = m.loads().clone();
    macro_rules! design_body {
        ($field:ident, $uls:ident, $($sls:ident)?, $($quasi:ident)?, $($mirror:ident),+) => {{
            if reset {
                $(loads.$field.$mirror = Default::default();)+
            }
            if !coeffs.is_empty() {
                let mut fields: Vec<(&'static str, &mut f64)> = Vec::new();
                $(fields.extend(loads.$field.$mirror.fields_mut());)+
                applied = apply_coefficients(fields, &coeffs, kind)?;
            }
            if let Some(list) = combos_uls {
                loads.$field.$uls = list.clone();
            }
            if let Some(list) = combos_sls {
                let _ = list;
                $(loads.$field.$sls = list.clone();)?
            }
            if let Some(list) = combos_quasi {
                let _ = list;
                $(loads.$field.$quasi = list.clone();)?
            }
            loads.$field.validate()?;
        }};
    }
    macro_rules! design {
        ($field:ident, $uls:ident, sls $sls:ident, mirrors $($mirror:ident),+) => {
            design_body!($field, $uls, $sls, , $($mirror),+)
        };
        ($field:ident, $uls:ident, quasi $quasi:ident, mirrors $($mirror:ident),+) => {
            design_body!($field, $uls, , $quasi, $($mirror),+)
        };
        ($field:ident, $uls:ident, mirrors $($mirror:ident),+) => {
            design_body!($field, $uls, , , $($mirror),+)
        };
    }
    match kind.as_str() {
        "steel" => design!(steel, combos_uls, sls combos_sls, mirrors coeff),
        "concrete" => design!(concrete, combos_uls, quasi combos_quasi, mirrors coeff),
        "steel_intl" => {
            design!(steel_intl, combos_uls, sls combos_sls, mirrors aisc_coeff, ec3_coeff)
        }
        "timber" => design!(timber, combos_uls, sls combos_sls, mirrors gb_coeff, ec5_coeff),
        "seismic" => design!(seismic, combos, mirrors coeff),
        "composite" => design!(composite, combos_uls, mirrors coeff),
        "building" => {
            design!(building, combos_uls, quasi combos_quasi, mirrors coeff_src, coeff_plate, coeff_frame)
        }
        "bridge" => design!(bridge_design, combos_uls, mirrors coeff),
        "connections" => design!(connections, combos_uls, mirrors gb_coeff, aisc_coeff),
        "psc" => design!(psc, uls, mirrors coeffs),
        _ => unreachable!("kind validated"),
    }
    m.set_loads(loads).map_err(|e| e.message())?;
    let mut parts: Vec<String> = Vec::new();
    if reset {
        parts.push(tr("coefficients reset to code defaults").to_string());
    }
    if !applied.is_empty() {
        parts.push(trf!("coefficients {}", "系数 {}", applied.join(", ")));
    }
    for (list, en, zh) in [
        (combos_uls, "ULS combinations", "ULS 组合"),
        (combos_sls, "SLS combinations", "SLS 组合"),
        (combos_quasi, "quasi-permanent combinations", "准永久组合"),
    ] {
        if let Some(list) = list {
            parts.push(format!(
                "{} [{}]",
                if crate::i18n::is_zh() { zh } else { en },
                list.iter()
                    .map(|i| i.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    Ok(trf!(
        "Configure {}: {}",
        "配置{}：{}",
        tr(design_kind_label(kind)),
        parts.join("; ")
    ))
}

// ── Template library (round 3) ─────────────────────────────────────────

/// Build the `create_template` command for the GUI picker from the
/// persisted picker parameters (same validation / preview path as
/// an AI-proposed template).
pub fn template_command_from_prefs(
    template: &str,
    prefs: &TemplatePrefs,
    replace: bool,
) -> AiCommand {
    let base = AiCommand::CreateTemplate {
        template: template.to_string(),
        origin: None,
        replace: Some(replace),
        section_id: None,
        material_id: None,
        x_bays_m: None,
        storeys_m: None,
        y_bays_m: None,
        spans_m: None,
        pier_height_m: None,
        divisions_per_span: None,
        span_m: None,
        height_m: None,
        panels: None,
        truss_kind: None,
        spacing_m: None,
        frames: None,
        base: None,
    };
    let AiCommand::CreateTemplate {
        template,
        origin,
        replace,
        section_id,
        material_id,
        mut x_bays_m,
        mut storeys_m,
        mut y_bays_m,
        mut spans_m,
        mut pier_height_m,
        mut divisions_per_span,
        mut span_m,
        mut height_m,
        mut panels,
        mut truss_kind,
        mut spacing_m,
        mut frames,
        base: base_kind,
    } = base
    else {
        unreachable!()
    };
    match template.as_str() {
        "frame" => {
            x_bays_m = Some(prefs.frame_x_bays_m.clone());
            storeys_m = Some(prefs.frame_storeys_m.clone());
            y_bays_m = (!prefs.frame_y_bays_m.is_empty()).then(|| prefs.frame_y_bays_m.clone());
        }
        "continuous_bridge" => {
            spans_m = Some(prefs.bridge_spans_m.clone());
            pier_height_m = Some(prefs.bridge_pier_height_m);
            divisions_per_span = Some(prefs.bridge_divisions);
        }
        "truss" => {
            span_m = Some(prefs.truss_span_m);
            height_m = Some(prefs.truss_height_m);
            panels = Some(prefs.truss_panels);
            truss_kind = Some(prefs.truss_kind.clone());
        }
        _ => {
            span_m = Some(prefs.bent_span_m);
            height_m = Some(prefs.bent_height_m);
            spacing_m = Some(prefs.bent_spacing_m);
            frames = Some(prefs.bent_frames);
        }
    }
    AiCommand::CreateTemplate {
        template,
        origin,
        replace,
        section_id,
        material_id,
        x_bays_m,
        storeys_m,
        y_bays_m,
        spans_m,
        pier_height_m,
        divisions_per_span,
        span_m,
        height_m,
        panels,
        truss_kind,
        spacing_m,
        frames,
        base: base_kind,
    }
}

fn support_kind(
    name: Option<&str>,
    default: structural_model::wizards::SupportKind,
) -> structural_model::wizards::SupportKind {
    use structural_model::wizards::SupportKind;
    match name {
        Some("fixed") => SupportKind::Fixed,
        Some("pinned") => SupportKind::Pinned,
        Some("free") => SupportKind::Free,
        _ => default,
    }
}

/// Generate the template geometry (wizard generators for frame /
/// truss; bounded in-module generators for continuous-beam bridge
/// and bent).  Returns the geometry plus a human summary.
fn template_generated(
    cmd: &AiCommand,
) -> Result<(structural_model::wizards::Generated, String), String> {
    use structural_model::wizards::{
        FrameInput, GenMember, Generated, SupportKind, TrussInput, TrussKind,
    };
    let AiCommand::CreateTemplate {
        template,
        x_bays_m,
        storeys_m,
        y_bays_m,
        spans_m,
        pier_height_m,
        divisions_per_span,
        span_m,
        height_m,
        panels,
        truss_kind,
        spacing_m,
        frames,
        base,
        ..
    } = cmd
    else {
        unreachable!()
    };
    match template.as_str() {
        "frame" => {
            let input = FrameInput {
                x_bays: x_bays_m.clone().unwrap_or_else(|| vec![6.0, 6.0, 6.0]),
                stories: storeys_m.clone().unwrap_or_else(|| vec![4.5, 3.6, 3.6]),
                z_bays: y_bays_m.clone().unwrap_or_default(),
                div_beam: 1,
                div_column: 1,
                base: support_kind(base.as_deref(), SupportKind::Fixed),
            };
            let summary = trf!(
                "frame {} bay(s) × {} storey(s){}",
                "框架 {} 跨 × {} 层{}",
                input.x_bays.len(),
                input.stories.len(),
                if input.z_bays.is_empty() {
                    String::new()
                } else {
                    trf!(" × {} Y bay(s)", " × {} 纵向跨", input.z_bays.len())
                }
            );
            let g = structural_model::wizards::frame(&input).map_err(|e| e.message())?;
            Ok((g, summary))
        }
        "truss" => {
            let kind = match truss_kind.as_deref() {
                Some("howe") => TrussKind::Howe,
                Some("warren") => TrussKind::Warren,
                Some("k") => TrussKind::K,
                _ => TrussKind::Pratt,
            };
            let input = TrussInput {
                kind,
                span: span_m.unwrap_or(24.0),
                height: height_m.unwrap_or(3.0),
                panels: panels.unwrap_or(8),
                ..TrussInput::default()
            };
            let summary = trf!(
                "{} truss, span {} m, height {} m, {} panels",
                "{} 桁架，跨度 {} m、高度 {} m、{} 节间",
                kind.label(),
                input.span,
                input.height,
                input.panels
            );
            let g = structural_model::wizards::truss(&input).map_err(|e| e.message())?;
            Ok((g, summary))
        }
        "continuous_bridge" => {
            let spans = spans_m.clone().unwrap_or_else(|| vec![30.0, 45.0, 30.0]);
            let pier_h = pier_height_m.unwrap_or(8.0);
            let div = divisions_per_span.unwrap_or(10).max(1);
            let base_kind = support_kind(base.as_deref(), SupportKind::Fixed);
            let mut g = Generated {
                groups: vec!["Girder", "Pier"],
                ..Default::default()
            };
            // Deck nodes span by span (shared support nodes), piers
            // below interior supports (and abutment columns when a
            // pier height is given).
            let mut x = 0.0;
            let mut deck: Vec<usize> = Vec::new();
            let mut supports_x: Vec<(usize, f64)> = Vec::new();
            for (si, span) in spans.iter().enumerate() {
                for k in 0..=div {
                    if si > 0 && k == 0 {
                        continue; // shared with previous span end
                    }
                    let node = g.nodes.len();
                    let nx = x + span * k as f64 / div as f64;
                    g.nodes.push([nx, 0.0, pier_h]);
                    deck.push(node);
                    if k == div || (si == 0 && k == 0) {
                        // Span ends (shared with the next span) and
                        // the first abutment carry piers/supports.
                        supports_x.push((node, nx));
                    }
                }
                x += span;
            }
            for w in deck.windows(2) {
                g.members.push(GenMember {
                    i: w[0],
                    j: w[1],
                    group: 0,
                    pin_i: false,
                    pin_j: false,
                });
            }
            for (deck_node, sx) in supports_x {
                if pier_h > 0.0 {
                    let foot = g.nodes.len();
                    g.nodes.push([sx, 0.0, 0.0]);
                    g.members.push(GenMember {
                        i: foot,
                        j: deck_node,
                        group: 1,
                        pin_i: false,
                        pin_j: false,
                    });
                    if base_kind != SupportKind::Free {
                        g.supports.push((foot, base_kind));
                    }
                } else if base_kind != SupportKind::Free {
                    g.supports.push((deck_node, SupportKind::Pinned));
                }
            }
            let summary = trf!(
                "continuous-beam bridge {} span(s) [{}] m, pier height {} m, {} divisions/span (single girder line, partial)",
                "连续梁桥 {} 跨 [{}] m、墩高 {} m、每跨 {} 划分（单梁线，partial）",
                spans.len(),
                spans
                    .iter()
                    .map(|v| format!("{v}"))
                    .collect::<Vec<_>>()
                    .join("+"),
                pier_h,
                div
            );
            Ok((g, summary))
        }
        _ => {
            // bent （排架）: repeated transverse bents — fixed-base
            // columns, hinged roof beam, longitudinal eave beams.
            let span = span_m.unwrap_or(18.0);
            let height = height_m.unwrap_or(9.0);
            let spacing = spacing_m.unwrap_or(6.0);
            let frames = frames.unwrap_or(5).max(1);
            let base_kind = support_kind(base.as_deref(), SupportKind::Fixed);
            let mut g = Generated {
                groups: vec!["Column", "Roof beam", "Longitudinal beam"],
                ..Default::default()
            };
            let mut tops: Vec<(usize, usize)> = Vec::new();
            for f in 0..frames {
                let y = f as f64 * spacing;
                let bl = g.nodes.len();
                g.nodes.push([0.0, y, 0.0]);
                let tl = g.nodes.len();
                g.nodes.push([0.0, y, height]);
                let br = g.nodes.len();
                g.nodes.push([span, y, 0.0]);
                let trn = g.nodes.len();
                g.nodes.push([span, y, height]);
                for (i, j, group, pin) in [
                    (bl, tl, 0, false),
                    (br, trn, 0, false),
                    (tl, trn, 1, true), // hinged roof beam (bent frame)
                ] {
                    g.members.push(GenMember {
                        i,
                        j,
                        group,
                        pin_i: pin,
                        pin_j: pin,
                    });
                }
                if base_kind != SupportKind::Free {
                    g.supports.push((bl, base_kind));
                    g.supports.push((br, base_kind));
                }
                tops.push((tl, trn));
            }
            for w in tops.windows(2) {
                for (i, j) in [(w[0].0, w[1].0), (w[0].1, w[1].1)] {
                    g.members.push(GenMember {
                        i,
                        j,
                        group: 2,
                        pin_i: false,
                        pin_j: false,
                    });
                }
            }
            let summary = trf!(
                "bent frame: span {} m, height {} m, {} frame(s) at {} m spacing, hinged roof beam (partial)",
                "排架：跨度 {} m、高度 {} m、{} 榀、柱距 {} m，屋面梁铰接（partial）",
                span,
                height,
                frames,
                spacing
            );
            Ok((g, summary))
        }
    }
}

/// Instantiate a template on the batch clone (round 3).
fn apply_create_template(m: &mut EditModel, cmd: &AiCommand) -> Result<String, String> {
    use structural_model::wizards::PlaceOptions;
    let AiCommand::CreateTemplate {
        template,
        origin,
        replace,
        section_id,
        material_id,
        ..
    } = cmd
    else {
        unreachable!()
    };
    if let Some(sid) = section_id
        && m.section_prop(SectionId(*sid)).is_none()
    {
        return Err(trf!("section {} does not exist", "截面 {} 不存在", sid));
    }
    if let Some(mid) = material_id
        && m.material(MaterialId(*mid)).is_none()
    {
        return Err(trf!("material {} does not exist", "材料 {} 不存在", mid));
    }
    let (generated, summary) = template_generated(cmd)?;
    let groups = generated.groups.len();
    let opts = PlaceOptions {
        origin: origin.unwrap_or([0.0; 3]),
        use_ucs: false,
        replace: replace.unwrap_or(false),
        merge: true,
        merge_tol: 1e-3,
        material: vec![material_id.map(MaterialId); groups],
        section: vec![section_id.map(SectionId); groups],
    };
    let (placed, report) = structural_model::wizards::place(
        m,
        &generated,
        &opts,
        structural_model::ucs::Ucs::default(),
    )
    .map_err(|e| e.message())?;
    *m = placed;
    let label = match template.as_str() {
        "frame" => tr("Frame template"),
        "continuous_bridge" => tr("Continuous-beam bridge template"),
        "truss" => tr("Truss template"),
        _ => tr("Bent template"),
    };
    Ok(if opts.replace {
        trf!(
            "Create {} ({}): REPLACES existing geometry; {} node(s), {} element(s)",
            "创建{}（{}）：替换现有几何；{} 个节点、{} 个单元",
            label,
            summary,
            report.nodes.len(),
            report.members.len()
        )
    } else {
        trf!(
            "Create {} ({}): {} node(s), {} element(s)",
            "创建{}（{}）：{} 个节点、{} 个单元",
            label,
            summary,
            report.nodes.len(),
            report.members.len()
        )
    })
}

fn array_copy_options(boundary: Option<bool>, loads: Option<bool>) -> CopyOptions {
    CopyOptions {
        boundary: boundary.unwrap_or(true),
        loads: loads.unwrap_or(true),
        ..Default::default()
    }
}

fn array_line(en: &str, zh: &str, out: &structural_model::edit_model::TransformOutcome) -> String {
    let label = if crate::i18n::is_zh() { zh } else { en };
    trf!(
        "{label}: created {a} node(s), {b} element(s), {c} plate(s); {d} duplicate(s) skipped",
        "{label}：新建 {a} 个节点、{b} 个单元、{c} 个板；跳过 {d} 个重复",
        label = label,
        a = out.nodes.len(),
        b = out.members.len(),
        c = out.plates.len(),
        d = out.skipped_duplicates
    )
}

#[allow(clippy::too_many_arguments)]
fn resolve_array_selection(
    m: &EditModel,
    elem_refs: &HashMap<String, MemberId>,
    node_refs: &HashMap<String, NodeId>,
    elements: &[ElemRef],
    plates: &[u32],
    nodes: &[NodeRef],
) -> Result<EditSelection, String> {
    let mut sel = EditSelection::default();
    for e in elements {
        sel.members.push(match e {
            ElemRef::Id(id) => {
                if m.member(MemberId(*id)).is_some() {
                    MemberId(*id)
                } else {
                    return Err(trf!("element {} does not exist", "单元 {} 不存在", id));
                }
            }
            ElemRef::Ref(name) => elem_refs.get(name).copied().ok_or_else(|| {
                trf!(
                    "unknown element ref \"{name}\" (define it with create_beam ref first)",
                    "未知单元引用“{name}”（请先用 create_beam 的 ref 定义）"
                )
            })?,
        });
    }
    for &id in plates {
        if m.plates().plate(id).is_none() {
            return Err(trf!("plate {} does not exist", "板单元 {} 不存在", id));
        }
        sel.plates.push(id);
    }
    for n in nodes {
        sel.nodes.push(match n {
            NodeRef::Id(id) => {
                if m.node(NodeId(*id)).is_some() {
                    NodeId(*id)
                } else {
                    return Err(trf!("node {} does not exist", "节点 {} 不存在", id));
                }
            }
            NodeRef::Ref(name) => node_refs.get(name).copied().ok_or_else(|| {
                trf!(
                    "unknown node ref \"{name}\" (define it with create_node ref first)",
                    "未知节点引用“{name}”（请先用 create_node 的 ref 定义）"
                )
            })?,
        });
    }
    Ok(sel)
}

fn resolve_terms(m: &EditModel, terms: &[ComboTermIn]) -> Result<Vec<ComboTerm>, String> {
    let mut out = Vec::with_capacity(terms.len());
    for t in terms {
        if m.load_case(LoadCaseId(t.case_id)).is_none() {
            return Err(trf!(
                "load case {} does not exist",
                "荷载工况 {} 不存在",
                t.case_id
            ));
        }
        out.push(ComboTerm {
            case: LoadCaseId(t.case_id),
            factor: t.factor,
        });
    }
    Ok(out)
}

fn terms_label(terms: &[ComboTermIn]) -> String {
    terms
        .iter()
        .map(|t| format!("{}×case{}", t.factor, t.case_id))
        .collect::<Vec<_>>()
        .join(" + ")
}

fn resolve_combination(
    m: &EditModel,
    id: Option<u32>,
    name: Option<&str>,
) -> Result<LoadCaseId, String> {
    if let Some(id) = id {
        return if m.combination(LoadCaseId(id)).is_some() {
            Ok(LoadCaseId(id))
        } else {
            Err(trf!(
                "load combination {id} does not exist",
                "荷载组合 {id} 不存在"
            ))
        };
    }
    let name = name.unwrap_or_default().trim();
    m.combinations()
        .iter()
        .find(|c| c.name == name)
        .map(|c| c.id)
        .ok_or_else(|| {
            trf!(
                "no load combination named \"{name}\"",
                "没有名为“{name}”的荷载组合"
            )
        })
}

/// Resolve a grid line by id or exact label (MODELING M3).
fn resolve_grid(m: &EditModel, id: Option<u32>, label: Option<&str>) -> Result<u32, String> {
    let grids = &m.loads().storey.grids;
    if let Some(id) = id {
        return if grids.iter().any(|g| g.id == id) {
            Ok(id)
        } else {
            Err(trf!("grid line {id} does not exist", "轴线 {id} 不存在"))
        };
    }
    let label = label.unwrap_or_default().trim();
    let hits: Vec<u32> = grids
        .iter()
        .filter(|g| g.label == label)
        .map(|g| g.id)
        .collect();
    match hits.as_slice() {
        [one] => Ok(*one),
        [] => Err(trf!(
            "no grid line labelled \"{label}\"",
            "没有名为“{label}”的轴线"
        )),
        _ => Err(trf!(
            "grid label \"{label}\" is ambiguous ({} lines); use grid_id",
            "轴线名“{label}”不唯一（{} 条），请用 grid_id",
            hits.len()
        )),
    }
}

/// Resolve a storey by id or exact name (MODELING M3).
fn resolve_storey(m: &EditModel, id: Option<u32>, name: Option<&str>) -> Result<u32, String> {
    let storeys = &m.loads().storey.storeys;
    if let Some(id) = id {
        return if storeys.iter().any(|s| s.id == id) {
            Ok(id)
        } else {
            Err(trf!("storey {id} does not exist", "楼层 {id} 不存在"))
        };
    }
    let name = name.unwrap_or_default().trim();
    let hits: Vec<u32> = storeys
        .iter()
        .filter(|s| s.name == name)
        .map(|s| s.id)
        .collect();
    match hits.as_slice() {
        [one] => Ok(*one),
        [] => Err(trf!("no storey named \"{name}\"", "没有名为“{name}”的楼层")),
        _ => Err(trf!(
            "storey name \"{name}\" is ambiguous ({} storeys); use storey_id",
            "楼层名“{name}”不唯一（{} 个），请用 storey_id",
            hits.len()
        )),
    }
}

/// Apply one `set_analysis` command; returns the preview line.
/// All writes go through `edit_loads` (validated, rolled back on
/// error), so an invalid configuration changes nothing.
fn apply_set_analysis(m: &mut EditModel, cmd: &AiCommand) -> Result<String, String> {
    let AiCommand::SetAnalysis {
        kind,
        enabled,
        n_modes,
        max_iterations,
        tolerance,
        terms,
        control,
        steps,
        target_lambda,
        target_disp_m,
        pattern_case_id,
        gravity_case_id,
        control_node,
        control_dir,
        stage_mode,
        hinge_properties,
        hinge_assignments,
        inelastic_materials,
        fibre_material_set,
        plastic_materials,
        pm_mode,
        pm_reference_fy_mpa,
        pm_warn_ratio,
        pm_min_factor,
        energy_residual_threshold,
        hysteresis_unload_alpha,
        fibre_steel_unload_alpha,
        creep,
        shrinkage,
        auto_steps,
    } = cmd
    else {
        unreachable!()
    };
    // Reference-load cases must exist before touching anything.
    if let Some(t) = terms {
        resolve_terms(m, t)?;
    }
    for case in [pattern_case_id, gravity_case_id].into_iter().flatten() {
        if m.load_case(LoadCaseId(*case)).is_none() {
            return Err(trf!(
                "load case {case} does not exist",
                "荷载工况 {case} 不存在"
            ));
        }
    }
    if let Some(node) = control_node
        && *node != 0
        && m.node(NodeId(*node)).is_none()
    {
        return Err(trf!("node {node} does not exist", "节点 {node} 不存在"));
    }
    let on = enabled.unwrap_or(true);
    let line = match kind.as_str() {
        "linear" => {
            // Baseline: enabling linear clears the P-Δ modifier.
            let had = m.loads().analysis.p_delta.is_some();
            m.edit_loads(|d| d.analysis.p_delta = None)
                .map_err(|e| e.message())?;
            if had {
                tr("Linear static analysis (P-Delta cleared)").to_string()
            } else {
                tr("Linear static analysis (baseline, unchanged)").to_string()
            }
        }
        "modal" => {
            if on {
                let mut eigen = m.loads().analysis.eigen.unwrap_or_default();
                if let Some(n) = n_modes {
                    eigen.n_modes = *n;
                }
                if let Some(n) = max_iterations {
                    eigen.max_iterations = *n;
                }
                if let Some(t) = tolerance {
                    eigen.tolerance = *t;
                }
                let n = eigen.n_modes;
                m.edit_loads(|d| d.analysis.eigen = Some(eigen))
                    .map_err(|e| e.message())?;
                trf!(
                    "Modal (eigenvalue) analysis on: {n} modes",
                    "启用模态（特征值）分析：{n} 阶"
                )
            } else {
                m.edit_loads(|d| d.analysis.eigen = None)
                    .map_err(|e| e.message())?;
                tr("Modal (eigenvalue) analysis off").to_string()
            }
        }
        "buckling" => {
            if on {
                let mut control = m
                    .loads()
                    .analysis
                    .buckling
                    .clone()
                    .unwrap_or(BucklingControl {
                        n_modes: 5,
                        positive_only: true,
                        terms: Vec::new(),
                    });
                if let Some(n) = n_modes {
                    control.n_modes = *n;
                }
                if let Some(t) = terms {
                    control.terms = t
                        .iter()
                        .map(|t| BucklingTerm {
                            case: t.case_id,
                            factor: t.factor,
                            constant: t.constant,
                        })
                        .collect();
                }
                if control.terms.is_empty() {
                    return Err(
                        tr("buckling analysis needs reference-load terms (terms)").to_string()
                    );
                }
                let n = control.n_modes;
                m.edit_loads(|d| d.analysis.buckling = Some(control))
                    .map_err(|e| e.message())?;
                trf!("Buckling analysis on: {n} modes", "启用屈曲分析：{n} 阶")
            } else {
                m.edit_loads(|d| d.analysis.buckling = None)
                    .map_err(|e| e.message())?;
                tr("Buckling analysis off").to_string()
            }
        }
        "p_delta" => {
            if on {
                let mut control = m.loads().analysis.p_delta.clone().unwrap_or_default();
                if control.terms.is_empty() {
                    control.terms = vec![(m.active_case().0, 1.0)];
                }
                if let Some(n) = max_iterations {
                    control.max_iterations = *n;
                }
                if let Some(t) = tolerance {
                    control.tolerance = *t;
                }
                if let Some(t) = terms {
                    control.terms = t.iter().map(|t| (t.case_id, t.factor)).collect();
                }
                let (iters, tol) = (control.max_iterations, control.tolerance);
                m.edit_loads(|d| d.analysis.p_delta = Some(control))
                    .map_err(|e| e.message())?;
                trf!(
                    "P-Delta analysis on: max {iters} iterations, tolerance {tol}",
                    "启用 P-Δ 分析：最多 {iters} 次迭代，容差 {tol}"
                )
            } else {
                m.edit_loads(|d| d.analysis.p_delta = None)
                    .map_err(|e| e.message())?;
                tr("P-Delta analysis off").to_string()
            }
        }
        "nonlinear" => {
            let mut nl = m.loads().nonlinear.clone();
            if let Some(c) = control {
                nl.control = match c.as_str() {
                    "load" => 0,
                    "arc_length" => 2,
                    _ => 1,
                };
            }
            if let Some(n) = steps {
                nl.steps = *n;
            }
            if let Some(n) = max_iterations {
                nl.max_iterations = *n;
            }
            if let Some(t) = tolerance {
                nl.tolerance = *t;
            }
            if let Some(v) = target_lambda {
                nl.target_lambda = *v;
            }
            if let Some(v) = target_disp_m {
                nl.target_disp = *v;
            }
            if let Some(c) = pattern_case_id {
                nl.pattern_case = *c;
            }
            if let Some(c) = gravity_case_id {
                nl.gravity_case = *c;
            }
            if let Some(n) = control_node {
                nl.control_node = *n;
            }
            if let Some(d) = control_dir {
                nl.control_dir = match d.as_str() {
                    "x" => 0,
                    "y" => 1,
                    _ => 2,
                };
            }
            if let Some(b) = stage_mode {
                nl.stage_mode = *b;
            }
            if let Some(m) = pm_mode {
                nl.pm_mode = match m.as_str() {
                    "check" => 0,
                    "off" => 2,
                    _ => 1,
                };
            }
            if let Some(v) = pm_reference_fy_mpa {
                nl.pm_reference_fy_mpa = *v;
            }
            if let Some(v) = pm_warn_ratio {
                nl.pm_warn_ratio = *v;
            }
            if let Some(v) = pm_min_factor {
                nl.pm_min_factor = *v;
            }
            if let Some(v) = energy_residual_threshold {
                nl.energy_residual_threshold = *v;
            }
            if let Some(v) = hysteresis_unload_alpha {
                nl.hysteresis.unload_alpha = *v;
            }
            if let Some(v) = fibre_steel_unload_alpha {
                nl.fibre.steel_unload_alpha = *v;
            }
            // NL named libraries: each present field replaces
            // its whole table (preview line below names the
            // counts; validation refuses dangling/duplicate/
            // illegal entries by name before anything is saved).
            if let Some(list) = hinge_properties {
                nl.hinge_properties = list
                    .iter()
                    .map(|h| {
                        let d = structural_model::nonlinear::HingePropertyDef::default();
                        structural_model::nonlinear::HingePropertyDef {
                            name: h.name.clone(),
                            my_knm: h.my_knm.unwrap_or(d.my_knm),
                            mu_knm: h.mu_knm.unwrap_or(d.mu_knm),
                            theta_y: h.theta_y.unwrap_or(d.theta_y),
                            theta_u: h.theta_u.unwrap_or(d.theta_u),
                            residual_ratio: h.residual_ratio.unwrap_or(d.residual_ratio),
                        }
                    })
                    .collect();
            }
            if let Some(list) = hinge_assignments {
                nl.assignments = list
                    .iter()
                    .map(|a| structural_model::nonlinear::HingeAssignDef {
                        member_id: a.member,
                        end: a.end.unwrap_or(0),
                        axis: a.axis.unwrap_or(2),
                        my_knm: a.my_knm.unwrap_or(0.0),
                        property: a.property.clone().unwrap_or_default(),
                    })
                    .collect();
                if !nl.assignments.is_empty() {
                    nl.hinge_mode = 1;
                }
            }
            if let Some(list) = inelastic_materials {
                nl.inelastic_materials = list
                    .iter()
                    .map(|m| {
                        let d = structural_model::nonlinear::InelasticMaterialDef::default();
                        structural_model::nonlinear::InelasticMaterialDef {
                            name: m.name.clone(),
                            fck_mpa: m.fck_mpa.unwrap_or(d.fck_mpa),
                            ec_gpa: m.ec_gpa.unwrap_or(d.ec_gpa),
                            eps_c0: m.eps_c0.unwrap_or(d.eps_c0),
                            eps_cu: m.eps_cu.unwrap_or(d.eps_cu),
                            ft_mpa: m.ft_mpa.unwrap_or(d.ft_mpa),
                            confinement: m.confinement.unwrap_or(d.confinement),
                            concrete_residual: m.concrete_residual.unwrap_or(d.concrete_residual),
                            tension_factor: m.tension_factor.unwrap_or(d.tension_factor),
                            fy_mpa: m.fy_mpa.unwrap_or(d.fy_mpa),
                            es_gpa: m.es_gpa.unwrap_or(d.es_gpa),
                            hardening_ratio: m.hardening_ratio.unwrap_or(d.hardening_ratio),
                            steel_model: m.steel_model.unwrap_or(d.steel_model),
                            mp_r0: m.mp_r0.unwrap_or(d.mp_r0),
                            mp_a1: m.mp_a1.unwrap_or(d.mp_a1),
                            steel_unload_alpha: m
                                .steel_unload_alpha
                                .unwrap_or(d.steel_unload_alpha),
                        }
                    })
                    .collect();
            }
            if let Some(name) = fibre_material_set {
                nl.fibre.material_set = name.clone();
            }
            if let Some(list) = plastic_materials {
                nl.plastic_materials = list
                    .iter()
                    .map(|m| {
                        let d = structural_model::nonlinear::PlasticMaterialDef::default();
                        structural_model::nonlinear::PlasticMaterialDef {
                            name: m.name.clone(),
                            fy_mpa: m.fy_mpa.unwrap_or(d.fy_mpa),
                            hardening_ratio: m.hardening_ratio.unwrap_or(d.hardening_ratio),
                            model: 0,
                            unload_alpha: m.unload_alpha.unwrap_or(d.unload_alpha),
                            member_ids: m.member_ids.clone().unwrap_or_default(),
                        }
                    })
                    .collect();
            }
            nl.validate_libraries()?;
            for a in &nl.assignments {
                if m.member(structural_model::edit_model::MemberId(a.member_id))
                    .is_none()
                {
                    return Err(trf!(
                        "hinge assignment: member {} not found",
                        "铰指定：未找到单元 {}",
                        a.member_id
                    ));
                }
            }
            for def in &nl.plastic_materials {
                for id in &def.member_ids {
                    if m.member(structural_model::edit_model::MemberId(*id))
                        .is_none()
                    {
                        return Err(trf!(
                            "plastic material '{}': member {} not found",
                            "塑性材料“{}”：未找到单元 {}",
                            def.name,
                            id
                        ));
                    }
                }
            }
            let (ctrl, steps_n) = (nl.control, nl.steps);
            let (n_hp, n_im, n_pm) = (
                nl.hinge_properties.len(),
                nl.inelastic_materials.len(),
                nl.plastic_materials.len(),
            );
            m.edit_loads(|d| d.nonlinear = nl)
                .map_err(|e| e.message())?;
            trf!(
                "Nonlinear analysis configured: control {}, {steps_n} steps, libraries: {n_hp} hinge propert(ies), {n_im} inelastic material set(s), {n_pm} plastic material(s) (partial; run with run_analysis kind nonlinear)",
                "非线性分析已配置：控制方式 {}，{steps_n} 步，命名库：{n_hp} 个铰特性、{n_im} 个非弹性材料集、{n_pm} 个塑性材料（partial；用 run_analysis kind nonlinear 运行）",
                tr(match ctrl {
                    0 => "load",
                    2 => "arc-length",
                    _ => "displacement",
                })
            )
        }
        "construction_stages" => {
            if on && m.loads().stage.stages.is_empty() {
                return Err(tr(
                    "no construction stages are defined yet — create groups and stages first (create_structure_group / create_stage) or define them in the GUI",
                )
                .to_string());
            }
            let n_stages = m.loads().stage.stages.len();
            let (creep_v, shrink_v, auto_v) = (*creep, *shrinkage, *auto_steps);
            m.edit_loads(|d| {
                if !on {
                    d.stage.control.creep = false;
                    d.stage.control.shrinkage = false;
                }
                if let Some(b) = creep_v {
                    d.stage.control.creep = b;
                }
                if let Some(b) = shrink_v {
                    d.stage.control.shrinkage = b;
                }
                if let Some(n) = auto_v {
                    d.stage.control.auto_steps = n as usize;
                }
            })
            .map_err(|e| e.message())?;
            if on {
                trf!(
                    "Construction-stage analysis on: {n_stages} stages (runs inside the main analysis)",
                    "启用施工阶段分析：{n_stages} 个阶段（随主分析运行）"
                )
            } else {
                tr("Construction-stage time effects off (creep/shrinkage)").to_string()
            }
        }
        _ => unreachable!("kind validated in validate_set_analysis"),
    };
    Ok(line)
}

type ElemResolver<'a> =
    &'a dyn Fn(&EditModel, &HashMap<String, MemberId>, &ElemRef) -> Result<MemberId, String>;

fn resolve_elems(
    m: &EditModel,
    refs: &HashMap<String, MemberId>,
    elements: &[ElemRef],
    resolve: ElemResolver<'_>,
) -> Result<Vec<MemberId>, String> {
    let mut ids = Vec::with_capacity(elements.len());
    for e in elements {
        let id = resolve(m, refs, e)?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// Scale every load record of `case` (nodal / uniform / point).
/// The active case is restored afterwards.
fn scale_case_loads(m: &mut EditModel, case: LoadCaseId, factor: f64) -> Result<usize, String> {
    let active = m.active_case();
    m.set_active_case(case).map_err(|e| e.message())?;
    let nodal = m.nodal_loads_in(case);
    let uniform = m.member_uniform_loads_in(case);
    let point = m.member_point_loads_in(case);
    let n = nodal.len() + uniform.len() + point.len();
    let mut result = Ok(());
    for (id, spec) in nodal {
        let scaled = NodalLoadSpec::new(
            spec.fx * factor,
            spec.fy * factor,
            spec.fz * factor,
            spec.mx * factor,
            spec.my * factor,
            spec.mz * factor,
        );
        result = if scaled.is_zero() {
            m.clear_nodal_load(id)
        } else {
            m.set_nodal_load(id, scaled)
        }
        .map_err(|e| e.message());
        if result.is_err() {
            break;
        }
    }
    if result.is_ok() {
        for (id, load) in uniform {
            let scaled =
                MemberUniformLoad3D::new(load.qx * factor, load.qy * factor, load.qz * factor);
            result = if scaled.is_zero() {
                m.clear_member_uniform_load(id)
            } else {
                m.set_member_uniform_load(id, scaled)
            }
            .map_err(|e| e.message());
            if result.is_err() {
                break;
            }
        }
    }
    if result.is_ok() && !point.is_empty() {
        // Point loads have no in-place update by identity; rewrite the
        // case's records member by member.
        let mut by_member: HashMap<MemberId, Vec<MemberPointLoad3D>> = HashMap::new();
        for (id, load) in point {
            by_member
                .entry(id)
                .or_default()
                .push(MemberPointLoad3D::new(
                    load.xi,
                    load.fx * factor,
                    load.fy * factor,
                    load.fz * factor,
                ));
        }
        for (id, loads) in by_member {
            result = m.clear_member_point_loads(id).map_err(|e| e.message());
            if result.is_err() {
                break;
            }
            for load in loads {
                if load.is_zero() {
                    continue;
                }
                result = m.add_member_point_load(id, load).map_err(|e| e.message());
                if result.is_err() {
                    break;
                }
            }
            if result.is_err() {
                break;
            }
        }
    }
    // L2: also scale the remaining case-tagged loads (trapezoids,
    // temperatures, settlements, moment / body-force loads,
    // pretensions, plane / group loads, plate / solid pressures).
    // Floor loads are not scaled: their type is shared between the
    // dead and live cases (partial, stated in the schema text).
    let mut extra = 0usize;
    if result.is_ok() {
        let c = case.0;
        result = m
            .edit_loads(|l| {
                for t in l.trapezoids.iter_mut().filter(|t| t.case == c) {
                    t.q1 *= factor;
                    t.q2 *= factor;
                    extra += 1;
                }
                for t in l.system_temps.iter_mut().filter(|t| t.case == c) {
                    t.final_t = t.initial + (t.final_t - t.initial) * factor;
                    extra += 1;
                }
                for t in l.element_temps.iter_mut().filter(|t| t.case == c) {
                    t.dt *= factor;
                    extra += 1;
                }
                for t in l.gradients.iter_mut().filter(|t| t.case == c) {
                    t.dt_y *= factor;
                    t.dt_z *= factor;
                    extra += 1;
                }
                for t in l.section_temps.iter_mut().filter(|t| t.case == c) {
                    t.t_top *= factor;
                    t.t_bottom *= factor;
                    extra += 1;
                }
                for t in l.plate_temps.iter_mut().filter(|t| t.case == c) {
                    t.t_top *= factor;
                    t.t_bottom *= factor;
                    extra += 1;
                }
                for t in l.nodal_temps.iter_mut().filter(|t| t.case == c) {
                    t.dt *= factor;
                    extra += 1;
                }
                for t in l.body_forces.iter_mut().filter(|t| t.case == c) {
                    t.accel = t.accel.map(|a| a * factor);
                    extra += 1;
                }
                for t in l.moment_loads.iter_mut().filter(|t| t.case == c) {
                    t.kind = match t.kind {
                        structural_model::loads::BeamMomentKind::Point { xi, m } => {
                            structural_model::loads::BeamMomentKind::Point { xi, m: m * factor }
                        }
                        structural_model::loads::BeamMomentKind::Distributed {
                            xi1,
                            xi2,
                            m1,
                            m2,
                        } => structural_model::loads::BeamMomentKind::Distributed {
                            xi1,
                            xi2,
                            m1: m1 * factor,
                            m2: m2 * factor,
                        },
                    };
                    extra += 1;
                }
                for t in l.settlements.iter_mut().filter(|t| t.case == c) {
                    t.disp = t.disp.map(|d| d.map(|v| v * factor));
                    extra += 1;
                }
                for t in l.cable.pretensions.iter_mut().filter(|t| t.case == c) {
                    t.force *= factor;
                    extra += 1;
                }
                for t in l.storey.plane_loads.iter_mut().filter(|t| t.case == c) {
                    match t.kind {
                        structural_model::storey::PlaneKind::Uniform
                        | structural_model::storey::PlaneKind::Trapezoidal => {
                            t.p0 *= factor;
                            t.p1 *= factor;
                        }
                        structural_model::storey::PlaneKind::Hydrostatic => t.rho *= factor,
                        structural_model::storey::PlaneKind::Earth => t.ka *= factor,
                    }
                    extra += 1;
                }
                for t in l.storey.temp_groups.iter_mut().filter(|t| t.case == c) {
                    t.dt *= factor;
                    t.dt_grad *= factor;
                    extra += 1;
                }
                for t in l
                    .storey
                    .settlement_groups
                    .iter_mut()
                    .filter(|t| t.case == c)
                {
                    t.disp = t.disp.map(|d| d.map(|v| v * factor));
                    extra += 1;
                }
            })
            .map_err(|e| e.message());
    }
    if result.is_ok() {
        let c = case.0;
        result = m
            .edit_plates(|pd| {
                for t in pd.pressures.iter_mut().filter(|t| t.case == c) {
                    t.p *= factor;
                    extra += 1;
                }
            })
            .map_err(|e| e.message());
    }
    if result.is_ok() {
        let c = case.0;
        result = m
            .edit_solids(|sd| {
                for t in sd.pressures.iter_mut().filter(|t| t.case == c) {
                    t.p *= factor;
                    extra += 1;
                }
            })
            .map_err(|e| e.message());
    }
    let _ = m.set_active_case(active);
    result.map(|()| n + extra)
}

fn validate_query_ids(m: &EditModel, cmd: &AiCommand) -> Result<(), String> {
    if let AiCommand::QueryResults { kind, ids, .. } = cmd
        && let Some(ids) = ids
    {
        for id in ids {
            let exists = match kind.as_str() {
                "displacements" | "reactions" => m.node(NodeId(*id)).is_some(),
                // W1 force-table row ids are boundary-object numbers,
                // not member ids — no existence check here; an
                // unmatched id simply returns no rows.
                "spring_forces" | "link_forces" | "rigid_forces" | "influence_surface" => true,
                _ => m.member(MemberId(*id)).is_some(),
            };
            if !exists {
                return Err(trf!("query id {id} does not exist", "查询编号 {id} 不存在"));
            }
        }
    }
    Ok(())
}

// ── Model summary (context) ────────────────────────────────────────────

/// The exact model-summary text sent as context (when enabled) and
/// returned by `model_summary`.  Plain text, language-neutral labels
/// with units, capped: full node/member lists only for small models.
pub fn model_summary(model: &EditModel) -> String {
    let mut out = String::new();
    let nodes = model.nodes();
    let members = model.members();
    out.push_str(&format!(
        "Model summary (Z up; coordinates m; loads kN / kN·m / kN/m):\n\
         nodes: {}, beam elements: {}, plate elements: {}, supports: {}\n",
        nodes.len(),
        members.len(),
        model.plates().plates.len(),
        model.supports().len()
    ));
    if !nodes.is_empty() {
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for n in nodes {
            for (i, v) in [n.x, n.y, n.z].into_iter().enumerate() {
                lo[i] = lo[i].min(v);
                hi[i] = hi[i].max(v);
            }
        }
        out.push_str(&format!(
            "bounding box: x [{:.3}, {:.3}], y [{:.3}, {:.3}], z [{:.3}, {:.3}] m\n",
            lo[0], hi[0], lo[1], hi[1], lo[2], hi[2]
        ));
        out.push_str(&format!(
            "node ids: {}..{} (next {}), element ids: {}..{} (next {})\n",
            nodes.iter().map(|n| n.id.0).min().unwrap_or(0),
            nodes.iter().map(|n| n.id.0).max().unwrap_or(0),
            model.next_node_id(),
            members.iter().map(|m| m.id.0).min().unwrap_or(0),
            members.iter().map(|m| m.id.0).max().unwrap_or(0),
            model.next_member_id()
        ));
    }
    if model.materials().is_empty() {
        out.push_str("materials: none defined\n");
    } else {
        out.push_str("materials (id: name):\n");
        for m in model.materials().iter().take(50) {
            out.push_str(&format!("  {}: {}\n", m.id.0, m.name));
        }
    }
    if model.sections().is_empty() {
        out.push_str("sections: none defined\n");
    } else {
        out.push_str("sections (id: name):\n");
        for s in model.sections().iter().take(50) {
            out.push_str(&format!("  {}: {}\n", s.id.0, s.name));
        }
    }
    out.push_str("load cases (id: name, * = active):\n");
    for c in model.load_cases() {
        out.push_str(&format!(
            "  {}: {}{}\n",
            c.id.0,
            c.name,
            if c.id == model.active_case() {
                " *"
            } else {
                ""
            }
        ));
    }
    if model.combinations().is_empty() {
        out.push_str("load combinations: none defined\n");
    } else {
        out.push_str("load combinations (id: name = terms):\n");
        for c in model.combinations().iter().take(50) {
            let terms = c
                .terms
                .iter()
                .map(|t| format!("{}×case{}", t.factor, t.case.0))
                .collect::<Vec<_>>()
                .join(" + ");
            out.push_str(&format!("  {}: {} = {}\n", c.id.0, c.name, terms));
        }
    }
    {
        // L2 load counts (plate / nodal temperatures, body forces,
        // beam moment loads).
        let l = model.loads();
        out.push_str(&format!(
            "temperature / moment / body-force loads: plate temps {}, nodal temps {}, body forces {}, beam moment loads {}\n",
            l.plate_temps.len(),
            l.nodal_temps.len(),
            l.body_forces.len(),
            l.moment_loads.len()
        ));
        for b in l.body_forces.iter().take(20) {
            out.push_str(&format!(
                "  body force case {}: accel [{}, {}, {}] m/s² nodes {}\n",
                b.case,
                b.accel[0],
                b.accel[1],
                b.accel[2],
                if b.nodes.is_empty() {
                    "all with mass".to_string()
                } else {
                    format!("{:?}", b.nodes)
                }
            ));
        }
    }
    {
        let mv = model.moving();
        if !mv.surface_lanes.is_empty() || !mv.surface_channels.is_empty() {
            out.push_str(&format!(
                "surface lanes (MVa partial, selected channels only): {} lane(s), {} selected channel(s) (cap {}), {} moving case(s); unselected components are unavailable, never zero\n",
                mv.surface_lanes.len(),
                mv.surface_channels.len(),
                mv.control.max_channels,
                mv.cases.len()
            ));
            for l in mv.surface_lanes.iter().take(20) {
                out.push_str(&format!(
                    "  surface lane {}: {} plates={} heading={} offset={} width={} distribution_width={}\n",
                    l.id, l.name, l.plates.len(), l.heading_deg, l.offset, l.width,
                    l.distribution_width
                ));
            }
            for c in mv.surface_channels.iter().take(50) {
                out.push_str(&format!("  channel: {}\n", c.label()));
            }
        }
        if !mv.vehicle_classes.is_empty()
            || !mv.lane_supports.is_empty()
            || !mv.reaction_positions.is_empty()
        {
            out.push_str(&format!(
                "vehicle classes / lane supports / reaction positions (MVb partial): {} class(es), {} lane support(s), {} reaction position(s); lane-support coefficients are GUI-editable partial values, not verified code values\n",
                mv.vehicle_classes.len(),
                mv.lane_supports.len(),
                mv.reaction_positions.len()
            ));
            for c in mv.vehicle_classes.iter().take(20) {
                out.push_str(&format!(
                    "  vehicle class {}: {} mode={} entries={}\n",
                    c.id,
                    c.name,
                    c.mode.label(),
                    c.entries
                        .iter()
                        .map(|e| format!(
                            "{}x{}",
                            mv.vehicle(e.vehicle)
                                .map(|v| v.name.clone())
                                .unwrap_or_else(|| format!("#{}", e.vehicle)),
                            e.factor
                        ))
                        .collect::<Vec<_>>()
                        .join(",")
                ));
            }
            for x in mv.lane_supports.iter().take(20) {
                out.push_str(&format!(
                    "  lane support {}: {} lane={} node={} scope={} width={} span_ref={} coefficient={} min_factor={} apply={}\n",
                    x.id, x.name, x.lane, x.node, x.scope.label(), x.width, x.span_ref,
                    x.coefficient, x.min_factor, x.apply
                ));
            }
            for x in mv.reaction_positions.iter().take(20) {
                out.push_str(&format!(
                    "  reaction position {}: {} lane={} node={} angle_deg={} use_lane_heading={}\n",
                    x.id, x.name, x.lane, x.node, x.angle_deg, x.use_lane_heading
                ));
            }
        }
    }
    if model.surface_springs().is_empty() {
        out.push_str("surface springs: none defined\n");
    } else {
        let ctl = model.boundary().one_way_control;
        out.push_str(&format!(
            "surface springs (one-way iteration {}):\n",
            if ctl.enabled { "on" } else { "OFF" }
        ));
        for d in model.surface_springs().iter().take(50) {
            out.push_str(&format!(
                "  {}: {} plates={} ks={:.0} kN/m³ direction={:?} flip={} kind={:?}\n",
                d.id,
                d.name,
                d.plates.len(),
                d.ks / 1000.0,
                d.direction,
                d.flip,
                d.kind
            ));
        }
    }
    if model.soil_springs().is_empty() {
        out.push_str("soil springs: none defined\n");
    } else {
        out.push_str("soil springs (m-method, kh = m*z):\n");
        for d in model.soil_springs().iter().take(50) {
            out.push_str(&format!(
                "  {}: {} elements={} m={:.0} kN/m⁴ b0={:.3}/{:.3} m factor={:.3} ground_z={:.3} kind={:?}\n",
                d.id,
                d.name,
                d.members.len(),
                d.m / 1000.0,
                d.b0_x,
                d.b0_y,
                d.b0_factor,
                d.ground_z,
                d.kind
            ));
        }
    }
    {
        let b = model.boundary();
        let ctl = b.one_way_control;
        if b.point_springs.is_empty() && b.general_springs.is_empty() && b.elastic_links.is_empty()
        {
            out.push_str("point/general springs and elastic links: none defined\n");
        } else {
            out.push_str(&format!(
                "point/general springs and elastic links (one-way iteration {}):\n",
                if ctl.enabled { "on" } else { "OFF" }
            ));
            for s in b.point_springs.iter().take(50) {
                out.push_str(&format!(
                    "  point spring node {}: SD=[{:.0}, {:.0}, {:.0}] kN/m SR=[{:.0}, {:.0}, {:.0}] kN·m/rad kind={:?}\n",
                    s.node,
                    s.k[0] / 1000.0,
                    s.k[1] / 1000.0,
                    s.k[2] / 1000.0,
                    s.k[3] / 1000.0,
                    s.k[4] / 1000.0,
                    s.k[5] / 1000.0,
                    s.kind
                ));
            }
            for s in b.general_springs.iter().take(50) {
                out.push_str(&format!(
                    "  general spring node {}: diag=[{:.0}, {:.0}, {:.0}, {:.0}, {:.0}, {:.0}] kind={:?}\n",
                    s.node,
                    s.k[0][0] / 1000.0,
                    s.k[1][1] / 1000.0,
                    s.k[2][2] / 1000.0,
                    s.k[3][3] / 1000.0,
                    s.k[4][4] / 1000.0,
                    s.k[5][5] / 1000.0,
                    s.kind
                ));
            }
            for l in b.elastic_links.iter().take(50) {
                out.push_str(&format!(
                    "  elastic link {}: nodes {}-{} SD=[{:.0}, {:.0}, {:.0}] kN/m SR=[{:.0}, {:.0}, {:.0}] kN·m/rad kind={:?}\n",
                    l.id,
                    l.node_i,
                    l.node_j,
                    l.k[0] / 1000.0,
                    l.k[1] / 1000.0,
                    l.k[2] / 1000.0,
                    l.k[3] / 1000.0,
                    l.k[4] / 1000.0,
                    l.k[5] / 1000.0,
                    l.kind
                ));
            }
        }
        if b.general_link_properties.is_empty() {
            out.push_str("general links: none defined\n");
        } else {
            out.push_str("general link properties / assignments:\n");
            for p in b.general_link_properties.iter().take(50) {
                out.push_str(&format!(
                    "  property {} '{}': kind={:?} SD=[{:.0}, {:.0}, {:.0}] kN/m SR=[{:.0}, {:.0}, {:.0}] kN·m/rad dofs={:?} links={}\n",
                    p.id,
                    p.name,
                    p.kind,
                    p.k[0] / 1000.0,
                    p.k[1] / 1000.0,
                    p.k[2] / 1000.0,
                    p.k[3] / 1000.0,
                    p.k[4] / 1000.0,
                    p.k[5] / 1000.0,
                    p.dofs,
                    b.general_link_refs(p.id)
                ));
            }
            for l in b.general_links.iter().take(50) {
                out.push_str(&format!(
                    "  general link {}: nodes {}-{} property {}\n",
                    l.id, l.node_i, l.node_j, l.property_id
                ));
            }
        }
    }
    {
        // TH1a/TH1b time functions + dynamic / time varying
        // loads + result functions / concurrent groups.
        let dyn_data = &model.loads().dynamic;
        if dyn_data.functions.is_empty()
            && dyn_data.loads.is_empty()
            && dyn_data.time_varying.is_empty()
            && dyn_data.result_functions.is_empty()
            && dyn_data.concurrent_groups.is_empty()
        {
            out.push_str("time functions / dynamic loads / result functions: none defined\n");
        } else {
            out.push_str("time functions (id: name, unit, outside, points, peak):\n");
            for f in dyn_data.functions.iter().take(50) {
                out.push_str(&format!(
                    "  {}: '{}', {}, {}, {} point(s), peak {:.4} at t={:.3} s, refs={}\n",
                    f.id,
                    f.name,
                    f.unit.token(),
                    f.outside.token(),
                    f.points.len(),
                    f.peak().0,
                    f.peak().1,
                    dyn_data.function_refs(f.id)
                ));
            }
            out.push_str(
                "dynamic nodal loads (id: node, function, factor, Fx..Mz kN/kN·m, enabled):\n",
            );
            for l in dyn_data.loads.iter().take(50) {
                out.push_str(&format!(
                    "  {}: node {}, '{}', factor {:.3}, [{:.1}, {:.1}, {:.1}, {:.1}, {:.1}, {:.1}], {}\n",
                    l.id,
                    l.node,
                    dyn_data
                        .function(l.function)
                        .map(|f| f.name.as_str())
                        .unwrap_or("?"),
                    l.factor,
                    l.components[0] / 1000.0,
                    l.components[1] / 1000.0,
                    l.components[2] / 1000.0,
                    l.components[3] / 1000.0,
                    l.components[4] / 1000.0,
                    l.components[5] / 1000.0,
                    if l.enabled { "enabled" } else { "disabled" }
                ));
            }
            out.push_str("time varying static loads (id: case, function, factor, enabled):\n");
            for l in dyn_data.time_varying.iter().take(50) {
                out.push_str(&format!(
                    "  {}: case '{}', '{}', factor {:.3}, {}\n",
                    l.id,
                    model
                        .load_cases()
                        .iter()
                        .find(|c| c.id.0 == l.case)
                        .map(|c| c.name.as_str())
                        .unwrap_or("?"),
                    dyn_data
                        .function(l.function)
                        .map(|f| f.name.as_str())
                        .unwrap_or("?"),
                    l.factor,
                    if l.enabled { "enabled" } else { "disabled" }
                ));
            }
            out.push_str("result functions (id: name, channel, node, dir):\n");
            for f in dyn_data.result_functions.iter().take(50) {
                out.push_str(&format!(
                    "  {}: '{}', {}, node {}, {}\n",
                    f.id,
                    f.name,
                    f.channel.token(),
                    f.node,
                    crate::dynamic_loads::dir_label(f.dir)
                ));
            }
            out.push_str("concurrent result groups (id: name, governing, members):\n");
            for g in dyn_data.concurrent_groups.iter().take(50) {
                out.push_str(&format!(
                    "  {}: '{}', governing {}, members {:?}\n",
                    g.id, g.name, g.governing, g.members
                ));
            }
            let th = &model.loads().analysis_round.th;
            out.push_str(&format!(
                "time-history settings: method {}, ground {} (source {:?}, function {}), dynamic loads {}, time varying static {}, dt {} s, duration {} s, zeta {}\n",
                th.method,
                if th.ground_enabled { "on" } else { "off" },
                th.source,
                th.ground_function,
                if th.dynamic_enabled { "on" } else { "off" },
                if th.time_varying_enabled { "on" } else { "off" },
                th.dt,
                th.duration,
                th.zeta
            ));
        }
        // GD group damping state (mutual exclusion with zeta).
        let gd = &model.analysis_control().group_damping;
        if gd.enabled {
            out.push_str(&format!(
                "group damping: ENABLED ({:?}, {} entr(ies), base zeta {}, base alpha {}, base beta {}) — replaces uniform zeta/Rayleigh in RS/time-history/harmonic (partial)\n",
                gd.kind,
                gd.entries.len(),
                gd.base_zeta,
                gd.base_alpha,
                gd.base_beta
            ));
            for e in gd.entries.iter().take(50) {
                out.push_str(&format!(
                    "  group '{}': alpha {}, beta {}, zeta {}\n",
                    e.group, e.alpha, e.beta, e.zeta
                ));
            }
        } else {
            out.push_str("group damping: disabled\n");
        }
        // IFa initial-force state.
        let ifd = &model.loads().initial_forces;
        if ifd.is_default() {
            out.push_str("initial forces: none\n");
        } else {
            let ctl = model.analysis_control();
            let paths = ifd.effective_paths(
                ctl.p_delta.is_some(),
                ctl.buckling.is_some(),
                ctl.eigen.is_some() || !ctl.rs_cases.is_empty(),
            );
            out.push_str(&format!(
                "initial forces: mode {}, {} geometric / {} element entr(ies) ({} baseline / {} CS), global factor {}, P-Delta {:?} x{}, buckling {:?} x{}, modal stress stiffening {} x{}, equilibrium modal stiffening {}, balance tolerances {}/{}; effective in: {}; geometric N0 NOT in design forces, equilibrium baseline included exactly once (partial); load contribution {} entr(ies) recorded not applied (partial)\n",
                ifd.mode.label(),
                ifd.geometric.len(),
                ifd.element.len(),
                ifd.baseline_entries().len(),
                ifd.stage_entries().len(),
                ifd.global_factor,
                ifd.p_delta_coupling,
                ifd.p_delta_factor,
                ifd.buckling,
                ifd.buckling_factor,
                if ifd.modal_stress_stiffening { "on" } else { "off" },
                ifd.modal_factor,
                if ifd.equilibrium_modal_stiffening {
                    "on"
                } else {
                    "off"
                },
                ifd.balance_force_tol,
                ifd.balance_moment_tol,
                if paths.is_empty() {
                    "nothing (no effective path)".to_string()
                } else {
                    paths.join(", ")
                },
                model.loads().load_contribution.entries.len()
            ));
        }
    }
    {
        // CSa CS/PS state.
        let d = &model.loads().cs_ps;
        if d.is_empty() {
            out.push_str("cs/ps data: none\n");
        } else {
            out.push_str(&format!(
                "cs/ps data: {} composite-section definition(s) (recorded only, NOT applied by solver yet — CSb), {} time-load age offset(s), {} boundary-change set(s) / {} assignment(s), {} external-type case marker(s), {} prestress beam load(s), {} tendon-location entr(ies) (recorded caliber, not recomputed), {} pre-composite definition(s) (partial)\n",
                d.composite_sections.len(),
                d.time_loads.len(),
                d.boundary_changes.len(),
                d.boundary_assignments.len(),
                d.external_cases.len(),
                d.prestress_beam_loads.len(),
                d.tendon_locations.len(),
                d.pre_composite_sections.len()
            ));
            for c in d.composite_sections.iter().take(50) {
                out.push_str(&format!(
                    "  composite '{}' element {} effective stage '{}' wet-concrete bearer {} x{}\n",
                    c.name,
                    c.member,
                    c.effective_stage,
                    c.wet_concrete_bearer.code(),
                    c.wet_concrete_factor
                ));
            }
            for set in d.boundary_changes.iter().take(50) {
                let non_core: Vec<&str> = set.non_core_types().iter().map(|t| t.code()).collect();
                out.push_str(&format!(
                    "  boundary change '{}' groups {:?} types {:?}{}\n",
                    set.name,
                    set.boundary_groups,
                    set.types.iter().map(|t| t.code()).collect::<Vec<_>>(),
                    if non_core.is_empty() {
                        String::new()
                    } else {
                        format!(" (non-core, do not switch in CSa: {non_core:?})")
                    }
                ));
            }
        }
    }
    {
        // B3a end fixity counts + semi-rigid detail (capped).
        let mut pin_dofs = 0usize;
        let mut spring_dofs = 0usize;
        let mut detail = String::new();
        for m in model.members() {
            for (a, f) in m.releases.iter().enumerate() {
                match f {
                    crate::edit_model::EndFixity::Pin => pin_dofs += 1,
                    crate::edit_model::EndFixity::Spring(k) => {
                        spring_dofs += 1;
                        if spring_dofs <= 50 {
                            detail.push_str(&format!(
                                "  element {} {} spring {:.0} kN·m/rad\n",
                                m.id.0,
                                ["rx_i", "ry_i", "rz_i", "rx_j", "ry_j", "rz_j"][a],
                                k / 1000.0
                            ));
                        }
                    }
                    crate::edit_model::EndFixity::Rigid => {}
                }
            }
        }
        out.push_str(&format!(
            "end releases: {pin_dofs} pin DOF(s), {spring_dofs} semi-rigid spring DOF(s)\n"
        ));
        out.push_str(&detail);
    }
    {
        // B3b linear constraints (capped detail).
        let lcs = &model.boundary().linear_constraints;
        if lcs.is_empty() {
            out.push_str("linear constraints: none defined\n");
        } else {
            out.push_str(&format!(
                "linear constraints ({}; node frames, no constant term):\n",
                lcs.len()
            ));
            for c in lcs.iter().take(50) {
                out.push_str(&format!("  {}: {}\n", c.id, c.equation()));
            }
        }
    }
    {
        // B3c plate edge releases (capped detail).
        let released: Vec<_> = model
            .plates()
            .plates
            .iter()
            .filter(|p| p.has_edge_releases())
            .collect();
        if released.is_empty() {
            out.push_str("plate edge releases: none\n");
        } else {
            out.push_str(&format!(
                "plate edge releases ({} plate(s), weak-form corner hinge, partial):\n",
                released.len()
            ));
            for p in released.iter().take(50) {
                out.push_str(&format!(
                    "  plate {} nodes {:?} released edges {}\n",
                    p.id,
                    p.nodes,
                    p.edge_release_label()
                ));
            }
        }
    }
    {
        let a = &model.loads().analysis;
        let nl = &model.loads().nonlinear;
        out.push_str(&format!(
            "analysis config: modal {}, buckling {}, p_delta {}, nonlinear control {} steps {}, construction stages {}\n",
            a.eigen
                .map_or_else(|| "off".to_string(), |e| format!("on ({} modes)", e.n_modes)),
            a.buckling
                .as_ref()
                .map_or_else(|| "off".to_string(), |b| format!("on ({} modes)", b.n_modes)),
            if a.p_delta.is_some() { "on" } else { "off" },
            match nl.control {
                0 => "load",
                2 => "arc_length",
                _ => "displacement",
            },
            nl.steps,
            model.loads().stage.stages.len()
        ));
    }
    {
        let c = model.construction();
        if c.stages.is_empty() && c.structure_groups.is_empty() {
            out.push_str("construction stages: none defined\n");
        } else {
            out.push_str(&format!(
                "structure groups: [{}]; boundary groups: [{}]; load groups: [{}]\n",
                c.structure_groups
                    .iter()
                    .map(|g| format!("{}({} elements)", g.name, g.ids.len()))
                    .collect::<Vec<_>>()
                    .join(", "),
                c.boundary_groups
                    .iter()
                    .map(|g| format!("{}({} nodes)", g.name, g.ids.len()))
                    .collect::<Vec<_>>()
                    .join(", "),
                c.load_groups
                    .iter()
                    .map(|g| format!("{}(cases {:?})", g.name, g.cases))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            out.push_str("construction stages (name, duration d, activates):\n");
            for st in c.stages.iter().take(50) {
                out.push_str(&format!(
                    "  {}, {} d, [{}]\n",
                    st.name,
                    st.duration,
                    st.elements_on
                        .iter()
                        .map(|a| a.group.clone())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        }
        let l = model.loads();
        out.push_str(&format!(
            "design combination selection (empty = all): steel uls {:?} sls {:?}; concrete uls {:?}; seismic {:?}; psc uls {:?}\n",
            l.steel.combos_uls, l.steel.combos_sls, l.concrete.combos_uls, l.seismic.combos,
            l.psc.uls
        ));
    }
    {
        let d = &model.loads().storey;
        if d.grids.is_empty() {
            out.push_str("grid lines: none defined\n");
        } else {
            out.push_str("grid lines (id: label kind position):\n");
            for g in d.grids.iter().take(100) {
                out.push_str(&format!(
                    "  {}: {} {:?} {:.3}\n",
                    g.id, g.label, g.kind, g.position
                ));
            }
        }
        if d.storeys.is_empty() {
            out.push_str("storeys: none defined\n");
        } else {
            out.push_str("storeys (id: name, base elevation m, height m):\n");
            for st in d.sorted_storeys().into_iter().take(100) {
                out.push_str(&format!(
                    "  {}: {}, {:.3}, {:.3}\n",
                    st.id, st.name, st.elevation, st.height
                ));
            }
        }
    }
    out.push_str(&format!(
        "loads in active case: {} nodal, {} distributed, {} point\n",
        model.n_nodal_loads(),
        model.n_member_uniform_loads(),
        model.member_point_loads().len()
    ));
    if !model.supports().is_empty() {
        let list: Vec<String> = model
            .supports()
            .iter()
            .take(50)
            .map(|(id, spec)| format!("{}:{}", id.0, spec.label()))
            .collect();
        out.push_str(&format!("supports (node:kind): {}\n", list.join(", ")));
    }
    if nodes.len() <= 60 {
        out.push_str("nodes (id: x, y, z):\n");
        for n in nodes {
            out.push_str(&format!(
                "  {}: {:.3}, {:.3}, {:.3}\n",
                n.id.0, n.x, n.y, n.z
            ));
        }
    } else {
        out.push_str("node list omitted (large model); ask the user for specific ids.\n");
    }
    if members.len() <= 80 {
        out.push_str("beam elements (id: node_i -> node_j, section, material):\n");
        for m in members {
            out.push_str(&format!(
                "  {}: {} -> {}, section {}, material {}\n",
                m.id.0,
                m.node_i.0,
                m.node_j.0,
                m.section_id.map_or_else(|| "-".into(), |s| s.0.to_string()),
                m.material.map_or_else(|| "-".into(), |s| s.0.to_string())
            ));
        }
    } else {
        out.push_str("element list omitted (large model); ask the user for specific ids.\n");
    }
    out
}

// ── Result queries ─────────────────────────────────────────────────────

/// One design-ratio row collected by the UI from whichever design
/// checks have current results:
/// `(design kind key, check label, element id, ratio)` (round 3
/// added the kind key so `query_design` can filter by check).
pub type DesignRatioRow = (String, String, u32, f64);

/// `create_section` (T1): hand shape (mm → m) or library designation.
/// Duplicate names are rejected so later references stay unambiguous.
fn apply_create_section(m: &mut EditModel, cmd: &AiCommand) -> Result<String, String> {
    use structural_model::properties::{DbFamily, SectionShape, UserShape};
    let AiCommand::CreateSection {
        name,
        shape,
        h_mm,
        b_mm,
        tw_mm,
        tf_mm,
        d_mm,
        t_mm,
        family,
        designation,
    } = cmd
    else {
        return Err(tr("not a create_section command").to_string());
    };
    if m.sections().iter().any(|s| &s.name == name) {
        return Err(trf!(
            "section name \"{name}\" already exists",
            "截面名“{name}”已存在"
        ));
    }
    let req = |v: &Option<f64>, field: &str| -> Result<f64, String> {
        match v {
            Some(x) if x.is_finite() && *x > 0.0 && *x <= 1.0e5 => Ok(*x / 1e3),
            _ => Err(trf!(
                "create_section {field} must be within (0, 100000] mm",
                "create_section {field} 必须在 (0, 100000] mm 内"
            )),
        }
    };
    let sec_shape = match shape.as_str() {
        "i" => SectionShape::User(UserShape::I {
            h: req(h_mm, "h_mm")?,
            b: req(b_mm, "b_mm")?,
            tw: req(tw_mm, "tw_mm")?,
            tf: req(tf_mm, "tf_mm")?,
        }),
        "box" => SectionShape::User(UserShape::Box {
            b: req(b_mm, "b_mm")?,
            h: req(h_mm, "h_mm")?,
            tw: req(tw_mm, "tw_mm")?,
            tf: req(tf_mm, "tf_mm")?,
        }),
        "channel" => SectionShape::User(UserShape::Channel {
            h: req(h_mm, "h_mm")?,
            b: req(b_mm, "b_mm")?,
            tw: req(tw_mm, "tw_mm")?,
            tf: req(tf_mm, "tf_mm")?,
        }),
        "tee" => SectionShape::User(UserShape::Tee {
            h: req(h_mm, "h_mm")?,
            b: req(b_mm, "b_mm")?,
            tw: req(tw_mm, "tw_mm")?,
            tf: req(tf_mm, "tf_mm")?,
        }),
        "angle" => SectionShape::User(UserShape::Angle {
            h: req(h_mm, "h_mm")?,
            b: req(b_mm, "b_mm")?,
            t: req(t_mm, "t_mm")?,
        }),
        "pipe" => SectionShape::User(UserShape::Pipe {
            d: req(d_mm, "d_mm")?,
            t: req(t_mm, "t_mm")?,
        }),
        "rect" => SectionShape::User(UserShape::SolidRect {
            b: req(b_mm, "b_mm")?,
            h: req(h_mm, "h_mm")?,
        }),
        "circle" => SectionShape::User(UserShape::SolidCircle {
            d: req(d_mm, "d_mm")?,
        }),
        "db" => {
            let fam = match family.as_deref() {
                Some("gb_h") => DbFamily::GbH,
                Some("gb_i") => DbFamily::GbI,
                Some("gb_channel") => DbFamily::GbChannel,
                Some("gb_angle") => DbFamily::GbAngle,
                Some("en_i") => DbFamily::EnI,
                Some("uk_i") => DbFamily::UkI,
                Some("en_channel") => DbFamily::EnChannel,
                Some("angle") => DbFamily::Angle,
                _ => {
                    return Err(tr(
                        "create_section db needs family gb_h/gb_i/gb_channel/gb_angle/en_i/uk_i/en_channel/angle",
                    )
                    .to_string());
                }
            };
            let des = designation
                .clone()
                .filter(|d| !d.trim().is_empty())
                .ok_or_else(|| tr("create_section db needs a designation").to_string())?;
            SectionShape::Db {
                family: fam,
                designation: des,
            }
        }
        _ => return Err(tr("unknown create_section shape").to_string()),
    };
    let id = m
        .add_section(name, sec_shape)
        .map_err(|e| e.message().to_string())?;
    Ok(trf!(
        "Create section {} \"{name}\" ({shape})",
        "创建截面 {}“{name}”（{shape}）",
        id.0
    ))
}

/// `create_material` (T1): database row (`standard` + `grade`) or
/// user elastic values.  Duplicate names are rejected.
fn apply_create_material(m: &mut EditModel, cmd: &AiCommand) -> Result<String, String> {
    use structural_model::properties::{MaterialId, MaterialProp, material_db_lookup};
    let AiCommand::CreateMaterial {
        name,
        standard,
        grade,
        e_gpa,
        nu,
        density_kg_m3,
        alpha_per_k,
        strength_mpa,
    } = cmd
    else {
        return Err(tr("not a create_material command").to_string());
    };
    if m.materials().iter().any(|x| &x.name == name) {
        return Err(trf!(
            "material name \"{name}\" already exists",
            "材料名“{name}”已存在"
        ));
    }
    let mut mat = if let Some(e) = e_gpa {
        if !(e.is_finite() && *e > 0.0 && *e <= 1.0e4) {
            return Err(tr("create_material e_gpa must be within (0, 10000]").to_string());
        }
        let nu_v = nu.unwrap_or(0.3);
        let density = density_kg_m3.unwrap_or(7850.0);
        if !(density.is_finite() && density > 0.0) {
            return Err(tr("create_material density_kg_m3 must be > 0").to_string());
        }
        MaterialProp::user(MaterialId(0), name, e * 1e9, nu_v, density)
    } else {
        let (Some(std_name), Some(gr)) = (standard, grade) else {
            return Err(tr(
                "create_material needs standard+grade (database) or e_gpa (user material)",
            )
            .to_string());
        };
        let row = material_db_lookup(std_name, gr).ok_or_else(|| {
            trf!(
                "material database has no \"{gr}\" in \"{std_name}\"",
                "材料库中无“{std_name}”的“{gr}”"
            )
        })?;
        let mut mat = MaterialProp::from_db(MaterialId(0), row);
        mat.name = name.clone();
        mat
    };
    if let Some(a) = alpha_per_k {
        if !a.is_finite() {
            return Err(tr("create_material alpha_per_k must be finite").to_string());
        }
        mat.alpha = *a;
    }
    if let Some(f) = strength_mpa {
        if !(f.is_finite() && *f >= 0.0) {
            return Err(tr("create_material strength_mpa must be >= 0").to_string());
        }
        mat.strength = f * 1e6;
    }
    let id = m.add_material(mat).map_err(|e| e.message().to_string())?;
    Ok(trf!(
        "Create material {} \"{name}\"",
        "创建材料 {}“{name}”",
        id.0
    ))
}

/// `toolbox_check` (T1/T2): assemble the toolbox input (dialog defaults
/// for omitted fields) and return the Markdown report.
fn toolbox_report(cmd: &AiCommand) -> Result<String, String> {
    use design_codes::toolbox::{RcInput, SteelInput, check_rc, check_steel};
    let AiCommand::ToolboxCheck {
        system,
        shape,
        h_mm,
        b_mm,
        tw_mm,
        tf_mm,
        bf_top_mm,
        hf_top_mm,
        bf_bot_mm,
        hf_bot_mm,
        a_mm2,
        ix_mm4,
        iy_mm4,
        wx_mm3,
        wy_mm3,
        grade,
        concrete,
        rebar,
        as_bot_mm2,
        as_top_mm2,
        av_s,
        cover_mm,
        bar_dia_mm,
        l0x_mm,
        l0y_mm,
        l1_mm,
        length_mm,
        n_kn,
        mx_knm,
        my_knm,
        m_knm,
        v_kn,
        nq_kn,
        mq_knm,
        mk_knm,
        defl_den,
        t_knm,
        j_mm4,
        steel_local_f_kn,
        steel_local_a_mm,
        steel_local_hy_mm,
        steel_local_hr_mm,
        astl_mm2,
        ast1_s,
        punch_fl_kn,
        punch_cx_mm,
        punch_cy_mm,
        punch_h_mm,
        punch_h0_mm,
        punch_asv_mm2,
        punch_m_knm,
        local_fl_kn,
        local_al_mm2,
        local_aln_mm2,
        local_ab_mm2,
        local_acor_mm2,
        local_rho_v,
        local_fy_mpa,
        punch_pos,
    } = cmd
    else {
        return Err(tr("not a toolbox_check command").to_string());
    };
    let set = |dst: &mut f64, v: &Option<f64>| {
        if let Some(x) = v {
            *dst = *x;
        }
    };
    let result = if system == "steel" {
        use design_codes::gb50017::ShapeKind as K;
        let mut inp = SteelInput::default();
        if let Some(sh) = shape {
            inp.kind = match sh.as_str() {
                "i" => K::I,
                "box" => K::Box,
                "channel" => K::Channel,
                "angle" => K::Angle,
                "tee" => K::Tee,
                "pipe" => K::Pipe,
                "rect" => K::SolidRect,
                "circle" => K::SolidCircle,
                _ => K::Other,
            };
            if matches!(inp.kind, K::Pipe | K::SolidCircle) {
                if let Some(d) = h_mm.or(*b_mm) {
                    inp.dims.h = d;
                    inp.dims.b = d;
                }
            }
        }
        set(&mut inp.dims.h, h_mm);
        set(&mut inp.dims.b, b_mm);
        set(&mut inp.dims.tw, tw_mm);
        set(&mut inp.dims.tf, tf_mm);
        set(&mut inp.a, a_mm2);
        set(&mut inp.ix, ix_mm4);
        set(&mut inp.iy, iy_mm4);
        set(&mut inp.wx, wx_mm3);
        set(&mut inp.wy, wy_mm3);
        if let Some(g) = grade {
            inp.grade = g.clone();
        }
        set(&mut inp.l0x, l0x_mm);
        set(&mut inp.l0y, l0y_mm);
        set(&mut inp.l1, l1_mm);
        set(&mut inp.n_kn, n_kn);
        set(&mut inp.mx_knm, mx_knm);
        set(&mut inp.my_knm, my_knm);
        set(&mut inp.v_kn, v_kn);
        set(&mut inp.defl_den, defl_den);
        set(&mut inp.t_knm, t_knm);
        set(&mut inp.j_mm4, j_mm4);
        set(&mut inp.local_f_kn, steel_local_f_kn);
        set(&mut inp.local_a_mm, steel_local_a_mm);
        set(&mut inp.local_hy_mm, steel_local_hy_mm);
        set(&mut inp.local_hr_mm, steel_local_hr_mm);
        check_steel(&inp)?
    } else {
        use design_codes::gb50010::ShapeKind as K;
        let mut inp = RcInput::default();
        if let Some(sh) = shape {
            inp.kind = match sh.as_str() {
                "tee" => K::Tee,
                "i" => K::I,
                "circular" => K::Circular,
                _ => K::Rect,
            };
        }
        set(&mut inp.h, h_mm);
        set(&mut inp.b, b_mm);
        set(&mut inp.bf_top, bf_top_mm);
        set(&mut inp.hf_top, hf_top_mm);
        set(&mut inp.bf_bot, bf_bot_mm);
        set(&mut inp.hf_bot, hf_bot_mm);
        if let Some(g) = concrete {
            inp.concrete = g.clone();
        }
        if let Some(g) = rebar {
            inp.rebar = g.clone();
        }
        set(&mut inp.as_bot, as_bot_mm2);
        set(&mut inp.as_top, as_top_mm2);
        set(&mut inp.av_s, av_s);
        set(&mut inp.cover, cover_mm);
        set(&mut inp.bar_dia, bar_dia_mm);
        set(&mut inp.l0x, l0x_mm);
        set(&mut inp.l0y, l0y_mm);
        set(&mut inp.length, length_mm);
        set(&mut inp.n_kn, n_kn);
        set(&mut inp.m_knm, m_knm);
        set(&mut inp.v_kn, v_kn);
        set(&mut inp.nq_kn, nq_kn);
        set(&mut inp.mq_knm, mq_knm);
        set(&mut inp.mk_knm, mk_knm);
        set(&mut inp.defl_den, defl_den);
        set(&mut inp.t_knm, t_knm);
        set(&mut inp.astl, astl_mm2);
        set(&mut inp.ast1_s, ast1_s);
        set(&mut inp.punch_fl_kn, punch_fl_kn);
        set(&mut inp.punch_cx, punch_cx_mm);
        set(&mut inp.punch_cy, punch_cy_mm);
        set(&mut inp.punch_h, punch_h_mm);
        set(&mut inp.punch_h0, punch_h0_mm);
        set(&mut inp.punch_asv, punch_asv_mm2);
        set(&mut inp.punch_m_knm, punch_m_knm);
        if let Some(pos) = punch_pos {
            inp.punch_pos = match pos.as_str() {
                "interior" => 0,
                "edge" => 1,
                "corner" => 2,
                other => {
                    return Err(trf!(
                        "unknown punch_pos \"{other}\" (interior/edge/corner)",
                        "未知 punch_pos“{other}”（interior/edge/corner）"
                    ));
                }
            };
        }
        set(&mut inp.local_fl_kn, local_fl_kn);
        set(&mut inp.local_al, local_al_mm2);
        set(&mut inp.local_aln, local_aln_mm2);
        set(&mut inp.local_ab, local_ab_mm2);
        set(&mut inp.local_acor, local_acor_mm2);
        set(&mut inp.local_rho_v, local_rho_v);
        set(&mut inp.local_fy, local_fy_mpa);
        check_rc(&inp)?
    };
    Ok(result.report_markdown())
}

/// Execute one query command against the current result (if any).
/// Returns a plain-text table for the chat / log.  `result` must be
/// the *current* analysis result (the caller passes `None` when it is
/// stale or absent — queries then say so instead of inventing data).
/// W1 spring/link force query over the V2a report (first case with
/// rows; forces kN / kN·m).  `links_only` splits link classes from
/// spring classes by the row class label.
fn query_spring_link_forces(
    report: Option<&structural_model::spring_link_force::SpringLinkForceReport>,
    links_only: bool,
    ids: Option<&[u32]>,
    top: usize,
) -> String {
    use structural_model::spring_link_force::SpringLinkClass as Cl;
    let Some(report) = report.filter(|r| r.has_defs) else {
        return tr(
            "No current spring/link force results. Run the analysis first (stale results are not queried), or no springs/links are defined.",
        )
        .to_string();
    };
    let is_link = |c: Cl| matches!(c, Cl::ElasticLink | Cl::GeneralLink | Cl::SeismicDevice);
    let mut out = String::from(if links_only {
        "Link forces (kN / kN·m, link axes; partial conventions as in the Link Force Table):\n"
    } else {
        "Spring forces (kN / kN·m, node axes; partial conventions as in the Spring Force Table):\n"
    });
    let mut shown = 0usize;
    for case in &report.cases {
        for r in &case.rows {
            if is_link(r.class) != links_only {
                continue;
            }
            if let Some(ids) = ids
                && !ids.contains(&r.id)
            {
                continue;
            }
            if shown >= top {
                break;
            }
            shown += 1;
            out.push_str(&format!(
                "  case {} {} #{} {} nodes {}->{} F=[{:.2}, {:.2}, {:.2}, {:.2}, {:.2}, {:.2}] status {}\n",
                case.name,
                r.class.label(),
                r.id,
                r.name,
                r.node_i,
                r.node_j.map_or("-".to_string(), |n| n.to_string()),
                r.force[0] / 1000.0,
                r.force[1] / 1000.0,
                r.force[2] / 1000.0,
                r.force[3] / 1000.0,
                r.force[4] / 1000.0,
                r.force[5] / 1000.0,
                r.status()
            ));
        }
    }
    if shown == 0 {
        out.push_str("  (no matching rows)\n");
    }
    out
}

/// W1 rigid constraint force query over the V2b report.
fn query_rigid_forces(
    report: Option<&structural_model::rigid_force::RigidForceReport>,
    ids: Option<&[u32]>,
    top: usize,
) -> String {
    let Some(report) = report.filter(|r| r.has_defs) else {
        return tr(
            "No current rigid constraint force results. Run the analysis first (stale results are not queried), or no rigid links / linear constraints are defined.",
        )
        .to_string();
    };
    let mut out = String::from(
        "Rigid constraint forces (kN / kN·m at the slave; master reaction already includes them — do not add to reactions; partial):\n",
    );
    let mut shown = 0usize;
    for case in &report.cases {
        for r in &case.rows {
            if let Some(ids) = ids
                && !ids.contains(&r.id)
            {
                continue;
            }
            if shown >= top {
                break;
            }
            shown += 1;
            let f: Vec<String> = r
                .force
                .iter()
                .map(|v| v.map_or("—".to_string(), |x| format!("{:.2}", x / 1000.0)))
                .collect();
            out.push_str(&format!(
                "  case {} {} #{} {} slave {} [{}] F=[{}]\n",
                case.name,
                r.class.label(),
                r.id,
                r.name,
                r.slave,
                r.detail,
                f.join(", ")
            ));
        }
    }
    if shown == 0 {
        out.push_str("  (no matching rows)\n");
    }
    out
}

pub fn run_query(
    model: &EditModel,
    result: Option<&FrameAnalysisResult3D>,
    ratios: &[DesignRatioRow],
    cmd: &AiCommand,
) -> String {
    run_query_with_forces(model, result, ratios, None, None, cmd)
}

/// [`run_query`] plus the V2a/V2b force-table reports of the
/// current analysis (W1 `spring_forces` / `link_forces` /
/// `rigid_forces` query kinds, auto-run read-only).
pub fn run_query_with_forces(
    model: &EditModel,
    result: Option<&FrameAnalysisResult3D>,
    ratios: &[DesignRatioRow],
    spring_link: Option<&structural_model::spring_link_force::SpringLinkForceReport>,
    rigid: Option<&structural_model::rigid_force::RigidForceReport>,
    cmd: &AiCommand,
) -> String {
    run_query_with_moving(model, result, ratios, spring_link, rigid, None, cmd)
}

/// [`run_query_with_forces`] plus the current moving-load results
/// (MVa `influence_surface` query kind, auto-run read-only).
pub fn run_query_with_moving(
    model: &EditModel,
    result: Option<&FrameAnalysisResult3D>,
    ratios: &[DesignRatioRow],
    spring_link: Option<&structural_model::spring_link_force::SpringLinkForceReport>,
    rigid: Option<&structural_model::rigid_force::RigidForceReport>,
    moving: Option<&structural_model::moving::MovingResults>,
    cmd: &AiCommand,
) -> String {
    match cmd {
        AiCommand::ModelSummary {} => model_summary(model),
        AiCommand::QueryResults { kind, ids, top_n } => {
            let top = top_n.unwrap_or(20).clamp(1, 200);
            match kind.as_str() {
                "digest" => result_digest(model, result, ratios, top),
                "design_ratios" => query_ratios(ratios, None, ids.as_deref(), top),
                "spring_forces" | "link_forces" => query_spring_link_forces(
                    spring_link,
                    kind == "link_forces",
                    ids.as_deref(),
                    top,
                ),
                "rigid_forces" => query_rigid_forces(rigid, ids.as_deref(), top),
                "influence_surface" => query_influence_surface(model, moving, top),
                _ => {
                    let Some(result) = result else {
                        return tr(
                            "No current analysis result. Run the analysis first (stale results are not queried).",
                        )
                        .to_string();
                    };
                    match kind.as_str() {
                        "displacements" => query_nodes(model, result, ids.as_deref(), top, false),
                        "reactions" => query_nodes(model, result, ids.as_deref(), top, true),
                        _ => query_forces(model, result, ids.as_deref(), top),
                    }
                }
            }
        }
        AiCommand::QueryDesign { kind, ids, top_n } => {
            let top = top_n.unwrap_or(20).clamp(1, 200);
            query_ratios(ratios, kind.as_deref(), ids.as_deref(), top)
        }
        AiCommand::QuerySanity { top_n } => {
            let top = top_n.unwrap_or(10).clamp(1, 200);
            match result {
                Some(result) => {
                    let report = crate::sanity::sanity_check(
                        model,
                        result,
                        &crate::sanity::SanitySettings::default(),
                    );
                    crate::external_compare::external_sanity_summary(
                        None,
                        Some(&report),
                        top,
                    )
                }
                None => tr(
                    "No current analysis result. Run the analysis first (stale results are not queried).",
                )
                .to_string(),
            }
        }
        AiCommand::QueryMovingOptimization {
            case,
            maximize,
            kind,
            id,
            component,
            channel,
        } => query_moving_optimization(
            model,
            moving,
            case,
            maximize.unwrap_or(true),
            kind.as_deref(),
            *id,
            *component,
            *channel,
        ),
        AiCommand::QueryInitialForces {} => {
            let ifd = &model.loads().initial_forces;
            let ctl = model.analysis_control();
            let (has_pd, has_bk, has_md) = (
                ctl.p_delta.is_some(),
                ctl.buckling.is_some(),
                ctl.eigen.is_some() || !ctl.rs_cases.is_empty(),
            );
            let cov = ifd.coverage(model.members().len());
            let paths = ifd.effective_paths(has_pd, has_bk, has_md);
            let mut out = trf!(
                "Initial forces: mode {}, {} geometric entr(ies), {} element entr(ies) ({} baseline counted once in cases/combinations/design, {} CS in named stages under the Initial source; frozen unless equilibrium mode), coverage {}/{} members (unlisted N0 = 0), {} tension / {} compression, max |effective N0| {:.4e} N, global factor {}, P-Delta coupling {:?} x{}, buckling {:?} x{}, modal stress stiffening {} x{}, equilibrium modal stiffening {}, balance tolerances {}/{}. Effective in: {}. Geometric N0 is NOT included in design forces; equilibrium baseline IS included exactly once (partial). Load contribution: {} entr(ies) recorded, not applied (partial).\n",
                "初始力：模式 {}，几何条目 {}，单元条目 {}（{} 条基准在工况/组合/设计中只计一次，{} 条 CS 在指定阶段以 Initial 来源施加；非平衡模式时冻结），覆盖 {}/{} 个构件（未列 N0 = 0），拉 {} / 压 {}，最大 |实际生效 N0| {:.4e} N，全局系数 {}，P-Delta 耦合 {:?} x{}，屈曲 {:?} x{}，模态应力刚化 {} x{}，平衡模态刚化 {}，平衡容差 {}/{}。生效于：{}。几何 N0 未计入设计内力；平衡基准已计入且只计一次（partial）。荷载贡献：{} 条已记录、未应用（partial）。\n",
                ifd.mode.label(),
                ifd.geometric.len(),
                ifd.element.len(),
                ifd.baseline_entries().len(),
                ifd.stage_entries().len(),
                cov.listed,
                cov.total_members,
                cov.n_tension,
                cov.n_compression,
                cov.max_abs_n0,
                ifd.global_factor,
                ifd.p_delta_coupling,
                ifd.p_delta_factor,
                ifd.buckling,
                ifd.buckling_factor,
                if ifd.modal_stress_stiffening {
                    "on"
                } else {
                    "off"
                },
                ifd.modal_factor,
                if ifd.equilibrium_modal_stiffening {
                    "on"
                } else {
                    "off"
                },
                ifd.balance_force_tol,
                ifd.balance_moment_tol,
                if paths.is_empty() {
                    trf!("nothing (no effective path)", "无（无生效路径）")
                } else {
                    paths.join(", ")
                },
                model.loads().load_contribution.entries.len()
            );
            for g in ifd.geometric.iter().take(50) {
                out.push_str(&format!(
                    "  element {}: N0 {:.4e} N (effective {:.4e} N)\n",
                    g.member,
                    g.n,
                    ifd.effective_n0(g.member, 1.0)
                ));
            }
            for e in ifd.element.iter().take(50) {
                out.push_str(&format!(
                    "  element {}: f0 {:?} stage {}\n",
                    e.member,
                    ifd.effective_f0(e),
                    e.stage.as_deref().unwrap_or("-")
                ));
            }
            for w in ifd.warnings(has_pd, has_bk, has_md) {
                out.push_str(&w);
                out.push('\n');
            }
            out
        }
        AiCommand::QueryOptimalDesign {
            target_ratio,
            sensitivity_delta,
            exponent,
        } => {
            let mut s = model.loads().optimize.clone();
            if let Some(v) = target_ratio {
                s.target_ratio = *v;
            }
            if let Some(v) = sensitivity_delta {
                s.sensitivity_delta = *v;
            }
            if let Some(v) = exponent {
                s.exponent = *v;
            }
            match structural_model::optimal_design::run_optimal_report(model, &s) {
                Ok(r) => {
                    let mut out = r.summary();
                    out.push('\n');
                    for row in r.steel.iter().take(50) {
                        out.push_str(&format!(
                            "  steel member {} {} ratio {:.3} suggested area scale {:.3} coef+delta {:.3} coef-delta {:.3}: {}\n",
                            row.member,
                            row.section,
                            row.ratio,
                            row.suggested_area_scale,
                            row.ratio_coef_up,
                            row.ratio_coef_down,
                            row.suggestion
                        ));
                    }
                    for row in r.src.iter().take(50) {
                        out.push_str(&format!(
                            "  SRC member {} {} ratio {:.3} As req {:.0}/{:.0} Av/s {:.3}: {}\n",
                            row.member,
                            row.section,
                            row.ratio,
                            row.as_bot_mm2,
                            row.as_top_mm2,
                            row.av_s,
                            row.suggestion
                        ));
                    }
                    for p in &r.partial_coefficients {
                        out.push_str(&format!("  partial coefficient: {p}\n"));
                    }
                    for w in &r.warnings {
                        out.push_str(&format!("  warning: {w}\n"));
                    }
                    out
                }
                Err(e) => trf!(
                    "Optimal design report unavailable: {e}",
                    "优化设计报告不可用：{e}"
                ),
            }
        }
        AiCommand::QueryCsPs {} => {
            let d = &model.loads().cs_ps;
            let mut out = trf!(
                "CS/PS data: {} composite-section definition(s) (recorded only — NOT applied by the solver yet, CSb), {} time-load age offset(s), {} boundary-change set(s), {} assignment(s), {} external-type case marker(s), {} prestress beam load(s), {} tendon-location entr(ies) (recorded caliber, not recomputed), {} pre-composite definition(s) (partial).\n",
                "施工阶段/预应力数据：组合截面定义 {} 条（阶段分析生效；静力不含组合作用），时间荷载龄期偏置 {} 条，边界变更集 {} 个，指派 {} 条，体外型工况标记 {} 条，预应力梁单元荷载 {} 条，组合截面钢束位置 {} 条（仅记录口径，不重算），预组合截面定义 {} 条（partial）。\n",
                d.composite_sections.len(),
                d.time_loads.len(),
                d.boundary_changes.len(),
                d.boundary_assignments.len(),
                d.external_cases.len(),
                d.prestress_beam_loads.len(),
                d.tendon_locations.len(),
                d.pre_composite_sections.len()
            );
            for c in d.composite_sections.iter().take(50) {
                out.push_str(&format!(
                    "  composite '{}' element {} part1 mat {:?}/sec {:?} part2 mat {:?}/sec {:?} effective stage '{}' wet-concrete bearer {} x{}\n",
                    c.name,
                    c.member,
                    c.part1_material,
                    c.part1_section,
                    c.part2_material,
                    c.part2_section,
                    c.effective_stage,
                    c.wet_concrete_bearer.code(),
                    c.wet_concrete_factor
                ));
            }
            for t in d.time_loads.iter().take(50) {
                out.push_str(&format!(
                    "  time load '{}' group '{}' stage '{}' age_offset_days {}\n",
                    t.name, t.group, t.stage, t.age_offset_days
                ));
            }
            for set in d.boundary_changes.iter().take(50) {
                out.push_str(&format!(
                    "  boundary change '{}' groups {:?} types {:?} stiffness_reduction_factor {}\n",
                    set.name,
                    set.boundary_groups,
                    set.types.iter().map(|t| t.code()).collect::<Vec<_>>(),
                    set.stiffness_reduction_factor
                ));
            }
            for a in d.boundary_assignments.iter().take(50) {
                out.push_str(&format!(
                    "  assignment set '{}' target {:?} enabled {}\n",
                    a.set, a.target, a.enabled
                ));
            }
            for e in d.external_cases.iter().take(50) {
                out.push_str(&format!(
                    "  external type case {} external_pretension {}\n",
                    e.case, e.external_pretension
                ));
            }
            for p in d.prestress_beam_loads.iter().take(50) {
                out.push_str(&format!(
                    "  prestress beam load '{}' case {} element {} force_kn {} e_end {} e_mid {} e_end_j {:?} (eccentricity positive downward)\n",
                    p.name,
                    p.case,
                    p.member,
                    p.force / 1000.0,
                    p.e_end,
                    p.e_mid,
                    p.e_end_j
                ));
            }
            for t in d.tendon_locations.iter().take(50) {
                out.push_str(&format!(
                    "  tendon location tendon '{}' element {} location {}\n",
                    t.tendon,
                    t.member,
                    t.location.code()
                ));
            }
            for c in d.pre_composite_sections.iter().take(50) {
                out.push_str(&format!(
                    "  pre-composite '{}' element {} part1 mat {:?}/sec {:?} part2 mat {:?}/sec {:?}\n",
                    c.name,
                    c.member,
                    c.part1_material,
                    c.part1_section,
                    c.part2_material,
                    c.part2_section
                ));
            }
            match model.validate_cs_ps(model.loads()) {
                Ok(warnings) => {
                    for w in warnings {
                        out.push_str(&w);
                        out.push('\n');
                    }
                }
                Err(e) => {
                    out.push_str(&e);
                    out.push('\n');
                }
            }
            out
        }
        AiCommand::ToolboxCheck { .. } => toolbox_report(cmd).unwrap_or_else(|e| e),
        AiCommand::ExportMgt {} => export_mgt_summary(model),
        AiCommand::ExportMidasJson {} => export_midas_json_summary(model),
        _ => tr("Not a query command.").to_string(),
    }
}

/// MVb entry-level optimization scan query (partial): critical
/// value per loaded-lane count; surface cases scan a selected
/// channel only (unselected = unavailable, never zero).
#[allow(clippy::too_many_arguments)]
fn query_moving_optimization(
    model: &EditModel,
    moving: Option<&structural_model::moving::MovingResults>,
    case_name: &str,
    maximize: bool,
    kind: Option<&str>,
    id: Option<u32>,
    component: Option<u8>,
    channel: Option<usize>,
) -> String {
    use structural_analysis::moving::ResponseComponent;
    let Some(mv) = moving else {
        return tr(
            "No current moving-load result. Run the analysis first (stale results are not queried).",
        )
        .to_string();
    };
    let Some(case) = mv.cases.iter().find(|c| c.name == case_name) else {
        return trf!(
            "moving load case \"{}\" was not analysed",
            "移动荷载工况“{}”未分析",
            case_name
        );
    };
    let (comp, label) = if case.surface {
        (None, format!("channel {}", channel.unwrap_or(0)))
    } else {
        let id = id.unwrap_or(1);
        let dof = component.unwrap_or(2) as usize;
        let comp = match kind {
            Some("displacement") => model.nodes().iter().position(|n| n.id.0 == id).map(|node| {
                ResponseComponent::Displacement {
                    node,
                    dof: dof.min(5),
                }
            }),
            Some("member_force") => model
                .member_index(structural_model::edit_model::MemberId(id))
                .map(|member| ResponseComponent::MemberForce {
                    member,
                    index: dof.min(11),
                }),
            _ => model.nodes().iter().position(|n| n.id.0 == id).map(|node| {
                ResponseComponent::Reaction {
                    node,
                    dof: dof.min(5),
                }
            }),
        };
        (
            comp,
            format!("{} {} component {}", kind.unwrap_or("reaction"), id, dof),
        )
    };
    match mv.optimization_scan(case.id, comp, channel, &label, maximize) {
        Ok(rows) => {
            let mut out = trf!(
                "Moving load optimization scan (entry-level partial, Civil native semantics unverified) case {} {} {}:\n",
                "移动荷载优化扫描（入口级 partial，Civil 原生语义未核实）工况 {} {} {}：\n",
                case.name,
                label,
                if maximize { "max" } else { "min" }
            );
            for r in &rows {
                out.push_str(&format!(
                    "  loaded lanes {}: value {:.5e}, lane factor {:.3}, governing {}, arrangement {}\n",
                    r.loaded_lanes,
                    r.value,
                    r.lane_factor,
                    r.governing_vehicle.clone().unwrap_or_default(),
                    r.description
                ));
            }
            out
        }
        Err(e) => e,
    }
}

/// MVa influence-surface query: selected-channel ordinate ranges,
/// surface-case envelopes, warnings and unavailable counts.
/// Unselected components are reported unavailable, never as zero.
fn query_influence_surface(
    model: &EditModel,
    moving: Option<&structural_model::moving::MovingResults>,
    top: usize,
) -> String {
    let mv_def = model.moving();
    let mut out = trf!(
        "Influence surfaces (partial: selected channels only, discrete placement, mesh-dependent peaks): {} surface lane(s) defined, {} selected channel(s) (cap {}). Unselected components are unavailable — do not report them as zero.\n",
        "影响面（partial：仅选定通道，离散布载，峰值与网格相关）：已定义 {} 条面车道，{} 个已选通道（上限 {}）。未选分量不可用——不得报为零。\n",
        mv_def.surface_lanes.len(),
        mv_def.surface_channels.len(),
        mv_def.control.max_channels
    );
    let Some(mv) = moving else {
        out.push_str(
            &tr("No current moving-load result. Run the analysis first (stale results are not queried).")
                .to_string(),
        );
        return out;
    };
    for w in &mv.warnings {
        out.push_str(&format!("warning: {w}\n"));
    }
    for l in &mv.surface_lanes {
        out.push_str(&format!(
            "surface lane {} ({} load points, spacing max {:.2} m):\n",
            l.name,
            l.points.len(),
            l.spacing_max
        ));
        for (ci, ch) in l.channels.iter().take(top).enumerate() {
            let eta = &l.ordinates[ci];
            let lo = eta.iter().fold(f64::INFINITY, |a, x| a.min(*x));
            let hi = eta.iter().fold(f64::NEG_INFINITY, |a, x| a.max(*x));
            out.push_str(&format!(
                "  {} ordinates min {lo:.4e} max {hi:.4e} (per unit downward load)\n",
                ch.label()
            ));
        }
        for w in &l.warnings {
            out.push_str(&format!("  warning: {w}\n"));
        }
    }
    for c in mv.cases.iter().filter(|c| c.surface) {
        let counts = c
            .availability
            .as_ref()
            .map(|a| {
                format!(
                    "{} of {} components available, {} unavailable",
                    a.available_count(),
                    a.total_count(),
                    a.total_count() - a.available_count()
                )
            })
            .unwrap_or_default();
        out.push_str(&format!("surface case {} ({counts}):\n", c.name));
        for ch in c.channels.iter().take(top) {
            out.push_str(&format!(
                "  {} min {:.4e} max {:.4e}\n",
                ch.channel.label(),
                ch.min,
                ch.max
            ));
        }
        for w in &c.warnings {
            out.push_str(&format!("  warning: {w}\n"));
        }
    }
    out
}

/// `export_mgt` query answer (X1b): counts + warnings only, never
/// the file text and never a file write.
fn export_mgt_summary(model: &EditModel) -> String {
    let (text, warnings) = match structural_model::mgt::export_mgt(model) {
        Ok(pair) => pair,
        Err(e) => return e,
    };
    let sections = text.lines().filter(|l| l.starts_with('*')).count();
    let records = text
        .lines()
        .filter(|l| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with(';') && !t.starts_with('*')
        })
        .count();
    let mut out = trf!(
        "MGT export summary: {} section(s), {} record(s), {} bytes. Saving the file is a GUI action; the text itself is not returned.",
        "MGT 导出摘要：{} 个段、{} 条记录、{} 字节。保存文件请在界面操作；此处不返回文件文本。",
        sections,
        records,
        text.len()
    );
    if warnings.is_empty() {
        out.push_str(&tr("\nNo not-carried data: everything in the model travels in the export (boundary data in *APUS-* extension sections; semi-rigid springs as FRAME-RLS values, partial).").to_string());
    } else {
        out.push_str(&trf!(
            "\n{} not-carried / partial warning(s):",
            "\n{} 条未携带/partial 警告：",
            warnings.len()
        ));
        for w in &warnings {
            out.push_str(&format!("\n- {w}"));
        }
    }
    out
}

/// `export_midas_json` query answer (EXT2): counts + warnings
/// only, never the file text and never a file write.  The partial
/// label (Civil NX opening unverified) is always relayed.
fn export_midas_json_summary(model: &EditModel) -> String {
    let (text, warnings) = match structural_model::mgt::export_midas_json(model) {
        Ok(pair) => pair,
        Err(e) => return e,
    };
    let (keys, records) = serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| v.get("DBG").and_then(|d| d.as_object().cloned()))
        .map(|dbg| {
            let records = dbg
                .values()
                .map(|t| t.as_object().map(|m| m.len()).unwrap_or(0))
                .sum::<usize>();
            (dbg.len(), records)
        })
        .unwrap_or((0, 0));
    let mut out = trf!(
        "MIDAS JSON (DBG) export summary: {} key(s), {} record(s), {} bytes. Partial: verified by Apus re-import only; opening in Civil NX is unverified. Saving the file is a GUI action; the text itself is not returned.",
        "MIDAS JSON（DBG）导出摘要：{} 个键、{} 条记录、{} 字节。部分实现：仅经 Apus 重新导入验证，Civil NX 打开未验证。保存文件请在界面操作；此处不返回文件文本。",
        keys,
        records,
        text.len()
    );
    out.push_str(&trf!(
        "\n{} not-carried / partial warning(s):",
        "\n{} 条未携带/partial 警告：",
        warnings.len()
    ));
    for w in &warnings {
        out.push_str(&format!("\n- {w}"));
    }
    out
}

fn query_nodes(
    model: &EditModel,
    result: &FrameAnalysisResult3D,
    ids: Option<&[u32]>,
    top: usize,
    reactions: bool,
) -> String {
    // Result rows are in model node order.
    let mut rows: Vec<(u32, [f64; 6], f64)> = Vec::new();
    for (idx, node) in model.nodes().iter().enumerate() {
        if let Some(ids) = ids
            && !ids.contains(&node.id.0)
        {
            continue;
        }
        let src = if reactions {
            &result.reactions
        } else {
            &result.displacements
        };
        if src.len() < (idx + 1) * 6 {
            continue;
        }
        let mut v = [0.0; 6];
        v.copy_from_slice(&src[idx * 6..idx * 6 + 6]);
        let mag = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if reactions && mag == 0.0 && v[3..].iter().all(|x| *x == 0.0) && ids.is_none() {
            continue; // only supported nodes carry reactions
        }
        rows.push((node.id.0, v, mag));
    }
    if ids.is_none() {
        rows.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
        rows.truncate(top);
    }
    if rows.is_empty() {
        return tr("No rows (empty model or no reactions).").to_string();
    }
    let mut out = if reactions {
        tr("Reactions (kN, kN·m): node Rx Ry Rz Mx My Mz\n").to_string()
    } else {
        tr("Displacements (mm, rad×1000): node ux uy uz rx ry rz\n").to_string()
    };
    for (id, v, _) in rows {
        if reactions {
            out.push_str(&format!(
                "{}: {:.3} {:.3} {:.3} {:.3} {:.3} {:.3}\n",
                id,
                v[0] / 1000.0,
                v[1] / 1000.0,
                v[2] / 1000.0,
                v[3] / 1000.0,
                v[4] / 1000.0,
                v[5] / 1000.0
            ));
        } else {
            out.push_str(&format!(
                "{}: {:.3} {:.3} {:.3} {:.4} {:.4} {:.4}\n",
                id,
                v[0] * 1000.0,
                v[1] * 1000.0,
                v[2] * 1000.0,
                v[3] * 1000.0,
                v[4] * 1000.0,
                v[5] * 1000.0
            ));
        }
    }
    out
}

fn query_forces(
    model: &EditModel,
    result: &FrameAnalysisResult3D,
    ids: Option<&[u32]>,
    top: usize,
) -> String {
    let mut rows: Vec<(u32, [f64; 12], f64)> = Vec::new();
    for (idx, member) in model.members().iter().enumerate() {
        if let Some(ids) = ids
            && !ids.contains(&member.id.0)
        {
            continue;
        }
        let Some(f) = result.member_end_forces.get(idx) else {
            continue;
        };
        let mag = f.iter().fold(0.0f64, |a, v| a.max(v.abs()));
        rows.push((member.id.0, *f, mag));
    }
    if ids.is_none() {
        rows.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
        rows.truncate(top);
    }
    if rows.is_empty() {
        return tr("No element forces (no beam elements).").to_string();
    }
    let mut out = tr(
        "Element end forces, local axes (kN, kN·m): element | i: Fx Fy Fz Mx My Mz | j: Fx Fy Fz Mx My Mz\n",
    )
    .to_string();
    for (id, f, _) in rows {
        let vals: Vec<String> = f.iter().map(|v| format!("{:.2}", v / 1000.0)).collect();
        out.push_str(&format!(
            "{} | {} | {}\n",
            id,
            vals[..6].join(" "),
            vals[6..].join(" ")
        ));
    }
    out
}

fn query_ratios(
    ratios: &[DesignRatioRow],
    kind: Option<&str>,
    ids: Option<&[u32]>,
    top: usize,
) -> String {
    let mut rows: Vec<&DesignRatioRow> = ratios
        .iter()
        .filter(|(k, _, id, _)| {
            kind.is_none_or(|kind| k == kind) && ids.is_none_or(|ids| ids.contains(id))
        })
        .collect();
    if rows.is_empty() {
        return match kind {
            Some(k) => trf!(
                "No current {} results. Run that design check first (run_design); ratios marked partial in the app stay partial here.",
                "暂无当前{}结果。请先运行该设计验算（run_design）；应用中标注 partial 的比值在此保持 partial。",
                tr(design_kind_label(k))
            ),
            None => tr(
                "No current design results. Run a design check first; ratios marked partial in the app stay partial here.",
            )
            .to_string(),
        };
    }
    let total = rows.len();
    let ng = rows.iter().filter(|r| r.3 > 1.0).count();
    rows.sort_by(|a, b| b.3.partial_cmp(&a.3).unwrap_or(std::cmp::Ordering::Equal));
    rows.truncate(top);
    let mut out = trf!(
        "Design ratios (highest first; {ng} NG of {total}): check, element, ratio\n",
        "设计比值（由高到低；{total} 项中 {ng} 项 NG）：验算、单元、比值\n"
    );
    for (_, check, id, ratio) in rows {
        out.push_str(&format!(
            "{check}, {id}, {ratio:.3}{}\n",
            if *ratio > 1.0 { " NG" } else { "" }
        ));
    }
    out
}

/// Structured result digest for AI interpretation (round 2): maximum
/// displacements (with node), storey drift when storeys are defined,
/// reaction sums, element-force envelope, and the design NG list
/// (ratio > 1) with element location.  Plain text with units, capped
/// at `top` rows per section.  This exact text is what the panel
/// previews before sending it for interpretation; partial labelling
/// of the underlying checks is preserved, never upgraded.
pub fn result_digest(
    model: &EditModel,
    result: Option<&FrameAnalysisResult3D>,
    ratios: &[DesignRatioRow],
    top: usize,
) -> String {
    let top = top.clamp(1, 200);
    let mut out = String::from(
        "Result digest (displacements mm, rotations mrad, forces kN, moments kN·m; Z up):\n",
    );
    match result {
        None => {
            out.push_str(
                "analysis result: none current (run the analysis first; stale results are not summarised)\n",
            );
        }
        Some(result) => {
            // Maximum |displacement| per component, with node id.
            let labels = ["ux", "uy", "uz", "rx", "ry", "rz"];
            out.push_str("maximum displacements:\n");
            for (comp, label) in labels.iter().enumerate() {
                let mut best: Option<(u32, f64)> = None;
                for (idx, node) in model.nodes().iter().enumerate() {
                    let Some(v) = result.displacements.get(idx * 6 + comp) else {
                        continue;
                    };
                    if best.is_none_or(|(_, b)| v.abs() > b.abs()) {
                        best = Some((node.id.0, *v));
                    }
                }
                if let Some((id, v)) = best {
                    let shown = v * 1000.0;
                    out.push_str(&format!("  {label} = {shown:.3} at node {id}\n"));
                }
            }
            // Storey drift from defined storeys: max horizontal
            // displacement of nodes at each floor level (within
            // 1 cm), differenced between consecutive levels.
            let storeys = &model.loads().storey.storeys;
            if !storeys.is_empty() {
                let mut levels: Vec<(String, f64, f64, f64)> = Vec::new(); // name, floor z, max |ux|, max |uy| (m)
                let mut sorted: Vec<_> = storeys.iter().collect();
                sorted.sort_by(|a, b| a.floor_z().partial_cmp(&b.floor_z()).unwrap());
                for s in sorted {
                    let (mut mx, mut my) = (0.0f64, 0.0f64);
                    for (idx, node) in model.nodes().iter().enumerate() {
                        if (node.z - s.floor_z()).abs() > 0.01 {
                            continue;
                        }
                        if let Some(ux) = result.displacements.get(idx * 6) {
                            mx = mx.max(ux.abs());
                        }
                        if let Some(uy) = result.displacements.get(idx * 6 + 1) {
                            my = my.max(uy.abs());
                        }
                    }
                    levels.push((s.name.clone(), s.floor_z(), mx, my));
                }
                out.push_str(
                    "storey drift (max |u| at floor level, differenced; partial: envelope, not same-node drift):\n",
                );
                let mut prev: Option<(f64, f64, f64)> = None;
                for (name, z, mx, my) in &levels {
                    match prev {
                        Some((pz, pmx, pmy)) if z > &pz => {
                            let h = z - pz;
                            let dx = (mx - pmx).abs();
                            let dy = (my - pmy).abs();
                            let ratio = |d: f64| {
                                if d > 0.0 {
                                    format!("1/{:.0}", h / d)
                                } else {
                                    "—".to_string()
                                }
                            };
                            out.push_str(&format!(
                                "  {name} (z={z:.2} m): drift x {:.2} mm ({}) y {:.2} mm ({})\n",
                                dx * 1000.0,
                                ratio(dx),
                                dy * 1000.0,
                                ratio(dy)
                            ));
                        }
                        _ => out.push_str(&format!(
                            "  {name} (z={z:.2} m): max |ux| {:.2} mm, max |uy| {:.2} mm\n",
                            mx * 1000.0,
                            my * 1000.0
                        )),
                    }
                    prev = Some((*z, *mx, *my));
                }
            }
            // Reaction sums (equilibrium sanity).
            let mut sums = [0.0f64; 6];
            for (idx, _) in model.nodes().iter().enumerate() {
                for (comp, sum) in sums.iter_mut().enumerate() {
                    if let Some(v) = result.reactions.get(idx * 6 + comp) {
                        *sum += v;
                    }
                }
            }
            out.push_str(&format!(
                "reaction sums: Rx={:.2} Ry={:.2} Rz={:.2} kN, Mx={:.2} My={:.2} Mz={:.2} kN·m\n",
                sums[0] / 1000.0,
                sums[1] / 1000.0,
                sums[2] / 1000.0,
                sums[3] / 1000.0,
                sums[4] / 1000.0,
                sums[5] / 1000.0
            ));
            // Element-force envelope per component (max |value|, element).
            let flabels = ["Fx", "Fy", "Fz", "Mx", "My", "Mz"];
            out.push_str("element end-force envelope (local axes, max |value|):\n");
            for (comp, label) in flabels.iter().enumerate() {
                let mut best: Option<(u32, f64)> = None;
                for (idx, member) in model.members().iter().enumerate() {
                    let Some(f) = result.member_end_forces.get(idx) else {
                        continue;
                    };
                    for v in [f[comp], f[comp + 6]] {
                        if best.is_none_or(|(_, b)| v.abs() > b.abs()) {
                            best = Some((member.id.0, v));
                        }
                    }
                }
                if let Some((id, v)) = best {
                    out.push_str(&format!("  {label} = {:.2} at element {id}\n", v / 1000.0));
                }
            }
        }
    }
    // Design ratios: NG list first (with location), then the highest
    // passing ratios for context.
    if ratios.is_empty() {
        out.push_str("design ratios: no current design results (run a design check first)\n");
    } else {
        let mut sorted: Vec<&DesignRatioRow> = ratios.iter().collect();
        sorted.sort_by(|a, b| b.3.partial_cmp(&a.3).unwrap_or(std::cmp::Ordering::Equal));
        let ng: Vec<&&DesignRatioRow> = sorted.iter().filter(|r| r.3 > 1.0).collect();
        out.push_str(&format!(
            "design NG list (ratio > 1): {} of {} checks\n",
            ng.len(),
            sorted.len()
        ));
        for (_, check, id, ratio) in ng.iter().take(top) {
            out.push_str(&format!(
                "  NG {check}, element {id} ({}), ratio {ratio:.3} [partial coefficients may apply — see the app design report]\n",
                element_location(model, *id)
            ));
        }
        if ng.len() > top {
            out.push_str(&format!("  … {} more NG rows omitted\n", ng.len() - top));
        }
        out.push_str("highest design ratios:\n");
        for (_, check, id, ratio) in sorted.iter().take(top.min(10)) {
            out.push_str(&format!(
                "  {check}, element {id} ({}), ratio {ratio:.3} [partial coefficients may apply — see the app design report]\n",
                element_location(model, *id)
            ));
        }
    }
    out.push_str(
        "note: coefficients labelled partial in the app stay partial here; this digest is not a code-checked design report.\n",
    );
    out
}

/// `node_i -> node_j, section X, material Y` for a member id.
fn element_location(model: &EditModel, id: u32) -> String {
    match model.member(MemberId(id)) {
        Some(m) => format!(
            "nodes {}->{}, section {}, material {}",
            m.node_i.0,
            m.node_j.0,
            m.section_id
                .map_or_else(|| "-".to_string(), |s| s.0.to_string()),
            m.material
                .map_or_else(|| "-".to_string(), |s| s.0.to_string())
        ),
        None => "element not in model".to_string(),
    }
}

/// The exact user message for result interpretation: the digest plus
/// the interpretation instruction (previewable verbatim in the panel).
pub fn interpretation_message(digest: &str, question: &str) -> String {
    let q = if question.trim().is_empty() {
        "Interpret these results: what governs, which NG items matter most, and what concrete changes would you propose?"
    } else {
        question.trim()
    };
    format!(
        "Current analysis/design results:\n{digest}\nQuestion: {q}\n\
         Explain the governing behaviour and the NG items first. If you propose model or \
         analysis changes, return them as commands (or a multi-step plan) for preview-confirm; \
         never claim a change is already applied. Label uncertain coefficients or assumptions \
         \"partial / unverified\"."
    )
}

// ── Plan feedback loop (round 3) ───────────────────────────────────────
//
// After each plan step the step result digest goes back to the
// model, which may revise the *remaining* steps.  A revision is a
// fresh plan (remaining steps only), strictly re-validated by the
// same parser as the original plan and re-approved by the user
// before anything continues.  Stop conditions are explicit:
// no revision, feedback-round cap reached, user stop, step failure
// (a failed step stops the plan and is never fed back), plan done.

/// Why the feedback loop stopped / will not ask again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedbackStop {
    /// Model replied without a revised plan.
    NoRevision,
    /// GUI-editable feedback-round cap reached (0 = loop disabled).
    MaxRounds,
    /// User stopped the plan.
    UserStop,
    /// A step failed validation/application.
    StepFailed,
    /// No remaining steps.
    PlanDone,
}

impl FeedbackStop {
    pub fn label(self) -> &'static str {
        match self {
            FeedbackStop::NoRevision => "no revision proposed",
            FeedbackStop::MaxRounds => "feedback round limit reached",
            FeedbackStop::UserStop => "stopped by user",
            FeedbackStop::StepFailed => "step failed",
            FeedbackStop::PlanDone => "plan finished",
        }
    }
}

/// Feedback-loop bookkeeping: rounds used vs the GUI-editable cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeedbackState {
    pub rounds_used: u32,
    pub max_rounds: u32,
}

impl FeedbackState {
    pub fn new(max_rounds: u32) -> Self {
        Self {
            rounds_used: 0,
            max_rounds: max_rounds.min(10),
        }
    }
    /// Whether another feedback request may be sent.  `remaining`
    /// is the number of plan steps not yet executed.
    pub fn may_ask(&self, remaining: usize) -> Result<(), FeedbackStop> {
        if remaining == 0 {
            return Err(FeedbackStop::PlanDone);
        }
        if self.rounds_used >= self.max_rounds {
            return Err(FeedbackStop::MaxRounds);
        }
        Ok(())
    }
}

/// The exact feedback message sent after a plan step (previewable
/// in the step log; the digest is the structured result digest plus
/// the step's own execution lines / query output).
pub fn step_feedback_message(
    plan_title: &str,
    step_index: usize,
    total_steps: usize,
    step_title: &str,
    status: &str,
    step_log: &[String],
    digest: &str,
    remaining_titles: &[String],
) -> String {
    let remaining = remaining_titles
        .iter()
        .enumerate()
        .map(|(i, t)| format!("  {}. {t}", step_index + 2 + i))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "Multi-step plan \"{plan_title}\" progress: step {} of {total_steps} \"{step_title}\" finished with status: {status}.\n\
         Step execution log:\n{}\n\
         Current result digest:\n{digest}\n\
         Remaining steps as originally planned:\n{remaining}\n\
         Based on these intermediate results, decide whether the remaining steps should change. \
         If they should, reply with exactly one JSON object {{\"plan\": {{\"title\": \"revised remaining steps\", \"steps\": [{{\"title\": \"…\", \"commands\": […]}}]}}, \"reply\": \"what changed and why\"}} \
         containing ONLY the revised remaining steps (completed steps must not be repeated). \
         The user will review and re-approve the revision before anything runs. \
         If the remaining steps are still right, reply in plain text starting with NO_REVISION and one sentence why. \
         Never claim a change is already applied; label uncertain values \"partial / unverified\".",
        step_index + 1,
        if step_log.is_empty() {
            "(no log lines)".to_string()
        } else {
            step_log.join("\n")
        }
    )
}

/// Interpret a feedback reply: `Ok(Some(plan))` = revised remaining
/// steps (strictly validated, step cap enforced), `Ok(None)` = no
/// revision (plain text / NO_REVISION / empty command batch),
/// `Err` = a revision was proposed but is invalid (the caller
/// keeps the original plan and logs the reason).
pub fn parse_plan_revision(reply: &AiReply, max_steps: usize) -> Result<Option<AiPlan>, String> {
    match &reply.batch {
        Some(batch) => match &batch.plan {
            Some(plan) => {
                if plan.steps.len() > max_steps {
                    return Err(trf!(
                        "revised plan has {} steps, over your maximum of {} (AI settings)",
                        "修订计划有 {} 步，超过您设置的最大步数 {}（AI 设置）",
                        plan.steps.len(),
                        max_steps
                    ));
                }
                Ok(Some(plan.clone()))
            }
            None => {
                if batch.commands.is_empty() {
                    Ok(None)
                } else {
                    Err(
                        tr("feedback reply carried commands instead of a revised plan; ignored")
                            .to_string(),
                    )
                }
            }
        },
        None => Ok(None),
    }
}

// ── System prompt ──────────────────────────────────────────────────────

/// The system prompt: conventions, schema, honesty rules.  Reply
/// language follows the UI language.
pub fn system_prompt() -> String {
    let lang = if crate::i18n::is_zh() {
        "Reply in Chinese (简体中文)."
    } else {
        "Reply in English."
    };
    format!(
        "You are the AI assistant inside 雨燕 Apus, a structural analysis and design \
desktop app (bridges and buildings, MIDAS Civil NX-style workflow). {lang}\n\
\n\
Conventions: Z is up. Coordinates and thickness in metres (m); forces in kN; \
moments in kN·m; distributed loads in kN/m (element local axes: local x along \
the element, local z as close to global Z as possible). Node/element/section/\
material/load-case ids are integers from the model summary; never invent ids \
that are not in the summary. New entities created in the same batch can be \
referenced by giving them a string \"ref\" and using that string where an id \
is expected.\n\
\n\
When the user asks to change the model, run analysis, or query results, reply \
with exactly one JSON object (in a ```json fenced block, or via the \
apply_commands tool) of the form {{\"commands\": [...], \"reply\": \"short explanation\"}}. \
Model changes are previewed and confirmed by the user before anything is \
applied, so propose the complete batch in one reply. For pure questions, \
answer in plain text without JSON.\n\
\n\
Commands (\"op\" plus fields; no other fields are allowed):\n\
- create_node {{x, y, z, ref?}}\n\
- create_beam {{node_i, node_j, ref?, section_id?, material_id?}}\n\
- create_plate {{nodes: [3 or 4 node ids/refs], thickness_m?, material_id?, ref?}}\n\
- assign_section {{elements: [ids/refs], section_id}}\n\
- assign_material {{elements: [ids/refs], material_id}}\n\
- modify_elements {{elements: [ids/refs], section_id?, material_id?}}\n\
- set_boundary {{node, kind: \"fixed\"|\"pinned\"|\"free\"|\"custom\", dofs?: [ux,uy,uz,rx,ry,rz] booleans for custom}}\n\
- surface_spring {{plates: [plate ids], ks_kn_m3 (subgrade modulus kN/m³, e.g. 20000), name?, direction?: \"global_z\" (default, soil below) | \"plate_normal\" (local +z from winding), flip?, kind?: \"compression_only\" (default; lift-off iterated per load case) | \"linear\" | \"tension_only\", delete?: true (remove from plates)}} (one definition per plate; an already-assigned plate is rejected — delete first; no tangential friction)\n\
- soil_spring {{elements: [pile element ids], m_kn_m4 (m coefficient kN/m⁴, e.g. 10000; kh = m*z below ground), name?, b0_x_m?, b0_y_m? (calculated widths, default 1), b0_factor?, ground_z_m? (default chain top), kind?: \"linear\" (default, bidirectional) | \"compression_only\" | \"tension_only\" (one-sided iterated per component), delete?: true (remove from elements)}} (one definition per element, several pile chains allowed; an already-assigned element is rejected — delete first; vertical tip/shaft springs are manual)\n\
- set_spring {{node, sdx?, sdy?, sdz? (kN/m), srx?, sry?, srz? (kN·m/rad), kind?: \"linear\" (default) | \"compression_only\" | \"tension_only\", delete?: true}} (point spring at a node, node axes when set; replaces the node's point springs; one-sided iterated per component, q>0 = separation, compression-only = ground on the negative side)\n\
- elastic_link {{node_i, node_j, sdx?, sdy?, sdz? (kN/m), srx?, sry?, srz? (kN·m/rad), ref_vec?: [x,y,z], kind?: \"linear\" (default) | \"compression_only\" | \"tension_only\", delete?: true (remove links between the nodes)}} (springs in link axes, x i→j at mid-length; one-sided iterated per component, δx>0 = elongation)\n\
- general_link {{name, node_i?, node_j?, sdx?, sdy?, sdz? (kN/m), srx?, sry?, srz? (kN·m/rad), dofs?: [ux,uy,uz,rx,ry,rz] booleans (rigid), ref_vec?: [x,y,z], kind?: \"general\" (default) | \"rigid\" | \"compression_only\" | \"tension_only\", delete?: true}} (named property: define or reuse by name, provided fields update the property so every assigned link follows; node pair assigns one link; delete with pair removes that pair, without pair deletes the property — rejected while used; Hook/Cable not offered)\n\
- set_end_release {{elements: [ids/refs], fixity: [rx_i,ry_i,rz_i,rx_j,ry_j,rz_j] each \"rigid\"|\"pin\"|\"spring\"|null (null keeps), stiffness_kn_m_rad?: [6 values or nulls] (kN·m/rad, required where fixity is \"spring\")}} (rotational semi-rigid ends; translational/warping unsupported)\n\
- linear_constraint {{slave_node, slave_dof: \"dx\"|\"dy\"|\"dz\"|\"rx\"|\"ry\"|\"rz\", terms: [{{node, dof, coeff}}], id?: existing constraint id to replace, delete?: true with id or slave_node+slave_dof}} (u[slave] = sum coeff*u[term], node local axes when set else global, no constant term; exact elimination, chains with rigid links resolve, cycles / doubly constrained slaves rejected; construction stages / nonlinear / pushover ignore them)\n\
- set_plate_release {{plates: [plate ids], edges: [edge1,edge2,edge3,edge4] each true (released) | false (rigid) | null (keep); edge i runs node i to node i+1 in element node order, triangles have edges 1-3}} (weak-form corner hinge, partial: mid-edge normal moment need not vanish on coarse meshes; no edge springs; a released edge held by nothing else is a rotation mechanism)\n\
- generate_rc_slab {{spans: [m], width, thickness, pier_thickness, sidl_kpa, lane_count, lane_width, confirm_discard_edits}} (R.C. slab bridge wizard, partial; regeneration replaces only wizard-owned objects, manual edits refuse unless confirm_discard_edits)\n\
- generate_rc_frame_box {{spans: [m], width, beam_depth, pier_height, pier_thickness, rigid_joint, soil_spring_kn_m, sidl_kn_m, lane_count, formwork_kn_m, construction_live_kn_m, overhang_eccentricity, include_overhang_in_combos, confirm_discard_edits}} (R.C. frame/box wizard + deck overhang loads, partial; overhang = formwork + construction live + eccentric torsion only, wet deck in DL/SIDL; independent case excluded from combinations by default)\n\
- generate_prestressed_composite {{spans: [m], girder_count, girder_spacing, girder_kind: \"T\"|\"I\", girder_depth, deck_thickness, prestress_force_kn, tendon_e_end, tendon_e_mid, wet_on_composite, sidl_kn_m, lane_count, confirm_discard_edits}} (prestressed composite bridge wizard, partial; precast T/I girders + CIP deck, staged erection/deck casting/composite/SIDL, wet deck counted once with bearer switch, constant prestress no losses; regeneration replaces only wizard-owned objects incl. stages/groups/composite/prestress entries, manual edits refuse unless confirm_discard_edits)\n\
- set_panel_zone {{elements: [element ids], mode: shear_spring|rigid_offset|combined, end: start|end|both, axis: ry|rz, geom_mm: [dc,tw,tcf,td,db,tfb], g_mpa, fy_mpa, coefficients: [ca,cr,cy,alpha], delete}} (panel-zone shear spring, partial coefficients; default shear_spring softens, rigid_offset stiffens, combined warns)\n\
- nodal_load {{node, fx?, fy?, fz?, mx?, my?, mz?}} (active load case, global axes; all zero clears)\n\
- element_load {{element, qx?, qy?, qz?}} (uniform, local axes; all zero clears)\n\
- delete_elements {{elements?: [ids/refs], plates?: [plate ids]}}\n\
- scale_loads {{factor, case_id?}} (all case-tagged loads incl. temperatures / moment / body-force; floor loads not scaled — shared type, partial)\n\
- line_load {{elements: [ids/refs], dir?: \"local_x\"|\"local_y\"|\"local_z\"|\"global_x\"|\"global_y\"|\"global_z\" (default global_z), xi1?, xi2? (relative, default 0..1), q1 (kN/m), q2? (default q1), projected? (q per projected length, global dirs), case_id?}} (batch line load, active case by default)\n\
- set_self_weight {{case_id?, enabled?, factor? (default 1), direction?: [x,y,z] (default [0,0,-1])}}\n\
- combo_to_case {{combination_id? or name?, new_name? (default combo name + -case)}} (solidify an Add combination into a new load case: loads copied + scaled, exact; Envelope/ABS/SRSS and RS/moving/stage terms rejected)\n\
- nodal_temperature {{nodes: [ids], dt? (K), case_id?, delete?}} (partial averaging: member average of end values (undefined = 0), plate average of corner values (undefined = 0))\n\
- set_analysis {{kind: \"linear\"|\"p_delta\"|\"buckling\"|\"modal\"|\"nonlinear\"|\"construction_stages\", enabled?, n_modes?, max_iterations?, tolerance?, terms?: [{{case_id, factor, constant?}}] (buckling/p_delta reference loads), control?: \"load\"|\"displacement\"|\"arc_length\", steps?, target_lambda?, target_disp_m?, pattern_case_id?, gravity_case_id?, control_node?, control_dir?: \"x\"|\"y\"|\"z\", stage_mode?, hinge_properties?: [{{name, my_knm?, mu_knm? (0=1.1My), theta_y?, theta_u?, residual_ratio?}}] (replaces table), hinge_assignments?: [{{member, end?, axis?: 1|2, my_knm? (override wins over property), property? (name; empty=global backbone)}}] (replaces; sets selected-members mode), inelastic_materials?: [{{name, fck_mpa?, ec_gpa?, eps_c0?, eps_cu?, ft_mpa?, confinement?, concrete_residual?, tension_factor?, fy_mpa?, es_gpa?, hardening_ratio?, steel_model?: 0|1, mp_r0?, mp_a1?}}] (replaces table), fibre_material_set? (name; \"\"=embedded parameters), plastic_materials?: [{{name, fy_mpa?, hardening_ratio? [0,1), member_ids?}}] (replaces table; bilinear axial Ny=fy*A, P-M hinge coupling per GUI mode (elliptical coupled by default), partial — relay that; dangling/duplicate names and fibre conflict refused by name) (nonlinear), creep?, shrinkage?, auto_steps? (construction_stages)}} — only fields relevant to the kind\n\
- create_combination {{name, terms: [{{case_id, factor}}], ref?}}\n\
- modify_combination {{combination_id? or name?, new_name?, terms?}}\n\
- delete_combination {{combination_id? or name?}}\n\
- linear_array {{elements?: [ids/refs], plates?: [ids], nodes?: [ids/refs], dx, dy, dz, count, copy_boundary?, copy_loads?}} (count copies at k·spacing metres)\n\
- polar_array {{elements?, plates?, nodes?, center?: [x,y,z], axis?: [x,y,z] (default +Z), angle_deg (step), count, copy_boundary?, copy_loads?}}\n\
- mirror_selection {{elements?, plates?, nodes?, plane: \"xy\"|\"xz\"|\"yz\", offset? (m along normal), keep_original? (default true), copy_boundary?, copy_loads?}}\n\
- move_grid {{grid_id? or label?, position_m, move_nodes? (default true), tolerance_m? (default 0.001)}} (parametric drive: nodes on the old axis translate; radial grids not driven)\n\
- set_storey_height {{storey_id? or name?, height_m, mode?: \"this_and_above\" (default) | \"floor_only\"}}\n\
- copy_storeys {{storey_id? or name?, heights_m: [one height per new storey, chained upward]}}\n\
- import_table {{template: \"nodes\"|\"elements\", text: CSV/TSV table text, unit_scale? (default 1, 0.001 = mm), on_error?: \"abort\" (default) | \"skip\"}} (nodes columns id?,x,y,z; elements columns id?,i,j,section?,material?,type? beam|column|truss; ids are model numbers, section/material by existing library name; DXF/IFC file import is GUI-only)\n\
- import_mgt {{text: MGT/MCT text, mode?: \"merge\" (default, renumbered append incl. boundary data) | \"replace\" (explicit only, discards current model)}} (text only, no file path; preview shows counts + coverage/warnings; *APUS-* extension sections and FRAME-RLS spring values are partial-labelled — relay that)\n\
- export_mgt {{}} (auto-run query: MGT export section/record counts, byte size and not-carried warnings only; never returns file text or writes a file)\n\
- export_midas_json {{}} (auto-run query: MIDAS JSON (DBG) export key/record counts, byte size and not-carried warnings only; never returns file text or writes a file; partial — verified by Apus re-import only, Civil NX opening unverified, relay that)\n\
- save_results {{}} (preview-confirm: save current analysis results to the same-stem .aps result file beside the .apm model file; no path accepted, stale results refused, model fingerprint recorded; surface re-solve base and design-check results are not stored — relay that partial)\n\
- load_results {{}} (preview-confirm: load results from the same-stem .aps; refused unless its model fingerprint matches the current model, never silently applied)\n\
- time_function {{name, unit?: \"dimensionless\" (default, load scale) | \"g\" | \"mps2\" (ground acceleration), outside?: \"zero\" (default) | \"hold\", points: [[t, value], ...] strictly increasing t, delete?: true}} (define/update by name; delete rejected while referenced; preview-confirm)\n\
- dynamic_nodal_load {{node, function: time-function name, factor?, fx?, fy?, fz? (kN), mx?, my?, mz? (kN·m, global axes), enabled?, arrival?: seconds ≥0 (exactly zero before, time history only), phase_deg?: harmonic phase degrees (ground reference 0, positive leads), id?: existing load id to update, delete?: true with id}} (amplitude × factor × dimensionless function; several loads on different functions superpose with ground excitation; preview-confirm)\n\
- time_varying_static_load {{case_id? or case?: load-case name, function: time-function name, factor?, enabled?, arrival?: seconds ≥0 (exactly zero before), id?: existing load id to update, delete?: true with id}} (whole static case x factor x dimensionless function; function = total load history from zero initial state, not an increment on a balanced state; superposes with ground/dynamic loads; preview-confirm)\n\
- result_function {{name, channel?: \"disp\" (default)|\"vel\"|\"accel_rel\"|\"accel_abs\"|\"base_shear\"|\"member_force\"|\"reaction\"|\"general_link_force\", node? (not for base_shear/member_force/general_link_force), member? (element id for member_force, general-link id for general_link_force), end?: \"i\"(default)|\"j\", dir?: \"dx\" (default)|\"dy\"|\"dz\"|\"rx\"|\"ry\"|\"rz\" or member_force \"n\"|\"vy\"|\"vz\"|\"t\"|\"my\"|\"mz\", delete?: true}} (named channel of the last time-history run; force channels are recorded at run time only for channels defined before the run — define them, then run; partial; define/update by name, delete rejected while a concurrent group references it; preview-confirm)\n\
- concurrent_result_group {{name, governing: result-function name, members: [result-function names incl. governing], delete?: true}} (members read at the governing peak instant, never spliced peaks; distinct from moving-load concurrent groups; preview-confirm)\n\
- run_analysis {{kind?: \"static\" (default full analysis incl. modal/buckling/p_delta/stages when configured) | \"nonlinear\" | \"pushover\" (runs the saved Pushover settings in the background, uniform steps; read the capacity curve in Pushover Text) | \"time_history\" (runs the saved Time History settings: ground + dynamic nodal + time varying static loads; not in combinations or construction stages)}}\n\
- query_results {{kind: \"displacements\"|\"reactions\"|\"forces\"|\"design_ratios\"|\"digest\"|\"spring_forces\"|\"link_forces\"|\"rigid_forces\"|\"influence_surface\", ids?, top_n?}} (digest = structured summary with NG list, partial markers per row; force tables are the V2a/V2b reports, partial conventions — relay them; influence_surface = MVa selected-channel ordinate ranges + surface envelopes + unavailable counts, partial — relay them, never report unselected components as zero)\n\
- set_group_alpha {{group: structure-group name, alpha?: 0.1-1, clear?: true}} (per-group member transparency, members only partial; view state, preview-confirm)\n\
- set_isosurface {{enabled?, level?: SI value, clear_level?: true (legend midpoint), alpha?: 0.1-1}} (solid isosurface display, nodal-averaged partial; project-view state, preview-confirm)\n\
- named_plane {{name, origin?: [x,y,z], x_axis?: [x,y,z], y_axis?: [x,y,z], delete?: true}} (named plane define/update/delete; arbitrary-plane drawing partial; project-view state, preview-confirm)\n\
- set_group_damping {{enabled?, kind?: \"strain_energy\"|\"mass_stiffness\", entries?: [{{group: structure-group name, alpha?, beta?, zeta?}}] (replaces entry list), base_zeta?, base_alpha?, base_beta?, clear?: true}} (per-structure-group damping; when enabled it REPLACES uniform zeta/Rayleigh in RS/time-history/harmonic — mutual exclusion, never superposed; partial approximations, preview-confirm)\n\
- set_initial_forces {{mode?: \"geometric_only\"(default)|\"equilibrium\", geometric?: [{{member: element id, n_kn: axial N0 kN, tension +}}] (replaces geometric table), element?: [{{member, f_kn?: [12 local end forces kN/kN*m] OR n_kn?/my_knm?/mz_knm? constant fill, stage?: construction stage name (absent = global baseline)}}] (replaces element table; unbalanced f0 and pin-released-end f0 rejected), global_factor?, p_delta_coupling?, p_delta_factor?, buckling?, buckling_factor?, modal_stress_stiffening?, modal_factor?, balance_force_tol?, balance_moment_tol?, equilibrium_modal_stiffening?: bool (default true), load_contribution?: [{{case, factor}}] (recorded, NOT applied — partial), clear?: true}} (geometric N0 enters geometric stiffness ONLY, NOT in design forces; equilibrium f0 is eigenstress f=k*u+f0 counted exactly once in cases/combinations/design, CS entries apply in their stage under the Initial source; partial — always relay whether results include initial forces and the design inclusion/exclusion; cable entries rejected when pretension stiffening is already counted; preview-confirm)\n\
- query_initial_forces {{}} (auto-run query: coverage, baseline/CS entries, effective paths, warnings; relay no-effective-path and design inclusion/exclusion labelling)\n\
- set_cs_ps {{composite_sections?: [{{name, member, part1_material?, part1_section?, part2_material?, part2_section?, effective_stage?: stage name, wet_concrete_bearer?: \"steel_part\"(default)|\"composite_section\", wet_concrete_factor?: default 1}}] (replaces table; recorded only — solver does NOT apply composite action yet, CSb; always relay that), time_loads?: [{{name, group: structure-group name, stage: activating stage name (must follow the members' activation stage; same stage rejected), age_offset_days: [0,36500]}}] (replaces; overlapping entries and creep-override overlap rejected — one creep path per member; stage durations stay the single elapsed-time source), boundary_changes?: [{{name, boundary_groups: [names], types?: [support|point_spring|general_spring|surface_spring|soil_spring|elastic_link|rigid_link|general_link|linear_constraint|seismic_device|node_axes|beam_end_release|plate_end_release|beam_end_offset|stiffness_reduction|gap_hook], stiffness_reduction_factor?: (0,1] default 1}}] (replaces; core types switch in CSa, stiffness-reduction/release/offset close in CSb, rest not in CSa — checked non-core types are named, relay them), boundary_assignments?: [{{set, case? XOR analysis?: construction_stage|p_delta|buckling|eigen|response_spectrum|time_history|pushover|moving_load|settlement|nonlinear, enabled?}}] (replaces; several enabled sets per target union; a set with no types checked switches nothing and is named; eigen/response_spectrum/moving_load hooks applied, other analysis assignments stored with named warning; PostCS final-stage baseline applies), external_cases?: [{{case, external_pretension?: bool default true}}] (replaces; external force pair, no stiffness redistribution; P-Delta/buckling/Gap-Hook refused at analysis), prestress_beam_loads?: [{{name, case, member, force_kn>0, e_end?: m, e_mid?: m, e_end_j?: m}}] (replaces; simplified parabolic tendon equivalent loads in the case, eccentricity positive DOWNWARD, upward w=8P(e_mid-e_end)/L^2 + end moments P*e_end + axial pair P; element already covered by a tendon profile rejected — double counting), tendon_locations?: [{{tendon: profile name, member, location: part1|part2|composite}}] (replaces; element must be in the tendon chain and carry a composite/pre-composite definition; recorded caliber only — equivalent loads NOT recomputed for the composite neutral-axis shift, relay that), pre_composite_sections?: [{{name, member, part1_material?, part1_section?, part2_material?, part2_section?}}] (replaces; composite from the member's activation stage, conflicts with a composite definition on the same element; static results exclude composite action), clear?: true}} (dangling stage/group/case references rejected by name; preview-confirm)\n\
- query_optimal_design {{target_ratio?, sensitivity_delta?, exponent?}} (auto-run query: Steel/SRC suggestion-level optimal design report, partial; NO write-back — relay that suggestions are report text only and partial coefficients are listed)\n\
- query_cs_ps {{}} (auto-run query: composite/time-load/boundary-change/external-type/prestress-beam-load/tendon-location/pre-composite state + warnings; relay composite not-applied, non-core boundary types and tendon-location not-recomputed caliber)\n\
- surface_lane {{name?, plates: [plate ids], heading_deg? (default 0 = +X), offset? (m, left +), width? (default 3.5), direction?: \"forward\"|\"backward\"|\"both\", distribution_width? (default 0 = point wheel), delete?: true with name}} (MVa plate-deck surface lane, define/update by name; influence surfaces cover selected channels only — unselected components unavailable, never zero; partial: discrete placement, mesh-dependent peaks; preview-confirm)\n\
- surface_channels {{channels: [{{kind: \"displacement\"|\"reaction\"|\"member_force\"|\"plate_centroid\", id, component}}] (replaces list; component: displacement/reaction 0-5, member_force 0-11 I then J, plate_centroid 0-7 Nx Ny Nxy Mx My Mxy Qx Qy, Mx>0 top tension), clear?: true}} (selected influence-surface channels, cap in model summary; preview-confirm)\n\
- user_surface_load {{name?, q_kn_m2, p_kn, wheel_track? (default 1.8 m)}} (user surface load vehicle for surface lanes only; NOT a JTG lane load divided by width; partial; preview-confirm)\n\
- vehicle_class {{name?, mode?: \"envelope\"(default)|\"weighted_sum\", entries: [{{vehicle: vehicle name, factor? (default 1)}}], delete?: true with name}} (MVb vehicle class, assign in Moving Load Cases GUI; envelope governing vehicle reported, weighted sum = proportions; partial, preview-confirm)\n\
- lane_support {{name?, lane: traffic lane name, node, scope?: \"negative_moment\"(default)|\"all_forces\"|\"reaction\", width? (m, default 1), span_ref? (m, 0 = auto), coefficient? (default 0.5), min_factor? (default 0.75), apply? (default true), delete?: true with name}} (MVb interior-pier support-width reduction, coefficients partial/GUI-editable, not verified code values; preview-confirm)\n\
- reaction_position {{name?, lane: traffic lane name, node, angle_deg?, use_lane_heading? (default true), delete?: true with name}} (MVb reaction-by-position definition, local/global station tables after analysis; partial, preview-confirm)\n\
- query_moving_optimization {{case: moving case name, maximize? (default true), kind?: \"reaction\"|\"displacement\"|\"member_force\", id?, component?, channel?: selected channel index for surface cases}} (MVb entry-level loaded-lane-count scan of the critical arrangement, partial — relay the labelling; surface unselected components unavailable, never zero; auto-run query)\n\
- create_structure_group {{name, elements: [ids/refs]}}, create_boundary_group {{name, nodes: [ids/refs]}}, create_load_group {{name, case_ids: [ids]}}\n\
- change_group {{kind: \"boundary\"|\"load\", target: existing group name, nodes?: [ids/refs] (boundary), case_ids?: [ids] (load), add_only?: true}} (batch-reassign into the target group; default exclusive move out of every other same-kind group, add_only keeps memberships; preview lists construction stages referencing affected groups + post-move counts; Shrink/Transparency/Select Volume are view operations with no AI command)\n\
- create_stage {{name, duration_days, elements_on?: [{{group, age_days? (default 7)}}], elements_off?: [group names], boundaries_on?/boundaries_off?: [group names], loads_on?/loads_off?: [group names], extra_steps_days?: [days within duration]}} (groups must exist; create them first in the same batch)\n\
- delete_stage {{name}}\n\
- set_mesh {{target_size_m?, min_angle_deg? (0-35), max_nodes?, smooth_iterations?, adaptive_fraction? (0-1), reset?}} (free-mesh settings, stored with project views)\n\
- generate_mesh {{kind: \"area\"|\"free\"|\"box\", corners?: [4 node ids/refs], nx?, ny?, polygon?: [[x,y],...], holes?: [[[x,y],...]], plane?: \"xy\"|\"xz\"|\"yz\", offset_m?, target_size_m?, min_angle_deg?, max_nodes?, origin?: [x,y,z], size_m?: [dx,dy,dz], divisions?: [nx,ny,nz], thickness_m?, triangles?, material_id?}} (only fields of the kind)\n\
- set_design {{kind: \"steel\"|\"concrete\"|\"steel_intl\"|\"timber\"|\"seismic\"|\"composite\"|\"building\"|\"bridge\"|\"connections\"|\"psc\", combos_uls?: [combination ids], combos_sls?: [ids] (steel/steel_intl/timber), combos_quasi?: [ids] (concrete/building), coefficients?: {{key: value}} (keys as in the GUI coefficient grid, e.g. steel gamma_x_i), reset_coefficients?}}\n\
- run_design {{kind}} (starts that design check), query_design {{kind?, ids?, top_n?}} (ratios, NG marked)\n\
- create_template {{template: \"frame\"|\"continuous_bridge\"|\"truss\"|\"bent\", origin?: [x,y,z], replace?, section_id?, material_id?, x_bays_m?: [..], storeys_m?: [..], y_bays_m?: [..], spans_m?: [..], pier_height_m?, divisions_per_span?, span_m?, height_m?, panels?, truss_kind?: \"pratt\"|\"howe\"|\"warren\"|\"k\", spacing_m?, frames?, base?: \"fixed\"|\"pinned\"|\"free\"}} (only fields of the template; frame/truss/bent/bridge defaults apply when omitted)\n\
- create_section {{name, shape: \"i\"|\"box\"|\"channel\"|\"angle\"|\"tee\"|\"pipe\"|\"rect\"|\"circle\"|\"db\", h_mm?, b_mm?, tw_mm?, tf_mm?, d_mm?, t_mm?, family?: \"gb_h\"|\"gb_i\"|\"gb_channel\"|\"gb_angle\"|\"en_i\"|\"uk_i\"|\"en_channel\"|\"angle\", designation?}} (new section definition, dimensions mm; db = library designation; duplicate names rejected; the new id appears in the preview line and model summary)\n\
- create_material {{name, standard? + grade? (material database, e.g. standard \"GB 50017-2017\" grade \"Q355\", \"GB 50010-2010\" grade \"C30\") or e_gpa? + nu? + density_kg_m3? (user material), alpha_per_k?, strength_mpa?}} (duplicate names rejected)\n\
- toolbox_check {{system: \"steel\"|\"rc\", shape?, h_mm?, b_mm?, tw_mm?, tf_mm?, bf_top_mm?, hf_top_mm?, bf_bot_mm?, hf_bot_mm?, a_mm2?, ix_mm4?, iy_mm4?, wx_mm3?, wy_mm3?, grade? (steel, e.g. \"Q355\"), concrete? (e.g. \"C30\"), rebar? (e.g. \"HRB400\"), as_bot_mm2?, as_top_mm2?, av_s?, cover_mm?, bar_dia_mm?, l0x_mm?, l0y_mm?, l1_mm?, length_mm?, n_kn? (tension +), mx_knm?, my_knm?, m_knm? (RC sagging +), v_kn?, nq_kn?, mq_knm?, mk_knm?, t_knm?, j_mm4?, steel_local_f_kn?, steel_local_a_mm?, steel_local_hy_mm?, steel_local_hr_mm?, astl_mm2?, ast1_s?, punch_fl_kn?, punch_cx_mm?, punch_cy_mm?, punch_h_mm?, punch_h0_mm?, punch_pos? (\"interior\"|\"edge\"|\"corner\"), punch_asv_mm2?, punch_m_knm?, local_fl_kn?, local_al_mm2?, local_aln_mm2?, local_ab_mm2?, local_acor_mm2?, local_rho_v?, local_fy_mpa?, defl_den?}} (standalone section check incl. torsion, bending-shear-torsion, punching and local bearing, mm/kN/kN·m, independent of the model, auto-run query; omitted fields take toolbox defaults; torsion/punching/local coefficients are partial-labelled — relay that labelling)\n\
- model_summary {{}}\n\
- query_sanity {{top_n?}} (equilibrium balance + magnitude outliers + adjacency jumps of current result, read-only)\n\
\n\
For a multi-step task, instead of \"commands\" return {{\"plan\": {{\"title\": \"…\", \"steps\": [{{\"title\": \"…\", \"commands\": [...]}}]}}, \"reply\": \"…\"}}. The user approves the plan, then confirms each mutating step separately (queries auto-run). After each step you receive its execution log and a result digest and may revise the remaining steps (reply with a plan containing only the revised remaining steps) or answer NO_REVISION; a revision is re-validated and re-approved by the user before it runs. Keep plans short and each step self-contained.\n\
\n\
The user may attach a viewport screenshot image; use it only as visual context for the current model view and say so if it is unclear. Never invent ids or values that are neither in the model summary nor visible in the image.\n\
\n\
Honesty rules: if a value, coefficient or assumption is uncertain, label it \
\"partial / unverified\" in the reply and say what would verify it. Do not \
present estimates as code-checked design results. If the request needs \
information that is not in the model summary (section/material ids, loads, \
geometry), ask instead of guessing. Keep replies concise."
    )
}

/// The exact user-message text sent for one question: the model
/// summary block (when included) plus the question.  The panel shows
/// this verbatim in the context preview.
pub fn user_message(model: Option<&EditModel>, include_context: bool, question: &str) -> String {
    if include_context {
        match model {
            Some(m) => format!(
                "Current model:\n{}\nQuestion: {}",
                model_summary(m),
                question
            ),
            None => format!("Current model: (no model loaded)\nQuestion: {question}"),
        }
    } else {
        question.to_string()
    }
}

// ── Demo mode ──────────────────────────────────────────────────────────

/// `NX_AI_DEMO=1`: canned reply, no network — for screenshots and
/// tests.  Clearly labelled DEMO in the reply and in the panel.
pub fn demo_mode() -> bool {
    std::env::var("NX_AI_DEMO").as_deref() == Ok("1")
}

/// The canned demo batch: a 6 m cantilever with a tip load, proposed
/// for preview-confirm exactly like a real provider reply.
pub fn demo_reply() -> AiReply {
    let batch = parse_batch_json(
        r#"{
          "reply": "[DEMO] Canned response (NX_AI_DEMO=1, no network): a 6 m cantilever beam with a 50 kN tip load. Confirm to apply it as one undo step.",
          "commands": [
            {"op": "create_node", "x": 0, "y": 0, "z": 0, "ref": "base"},
            {"op": "create_node", "x": 6, "y": 0, "z": 0, "ref": "tip"},
            {"op": "create_beam", "node_i": "base", "node_j": "tip", "ref": "beam"},
            {"op": "set_boundary", "node": "base", "kind": "fixed"},
            {"op": "nodal_load", "node": "tip", "fz": -50},
            {"op": "query_results", "kind": "displacements", "top_n": 5}
          ]
        }"#,
    )
    .expect("demo batch is valid");
    AiReply {
        text: batch.reply.clone(),
        batch: Some(batch),
    }
}

/// Canned demo plan (`NX_AI_DEMO=1` + `NX_AI_DEMO_PLAN=1`): three
/// steps — configure, combine, run + digest — through the same
/// plan-approval / step-confirm path as a real provider reply.
pub fn demo_plan_reply() -> AiReply {
    let batch = parse_batch_json(
        r#"{
          "reply": "[DEMO] Canned multi-step plan (NX_AI_DEMO=1, no network). Approve the plan, then confirm each step.",
          "plan": {
            "title": "[DEMO] Modal + combination + digest",
            "steps": [
              {"title": "Enable modal analysis (6 modes)",
               "commands": [{"op": "set_analysis", "kind": "modal", "enabled": true, "n_modes": 6}]},
              {"title": "Create combination 1.35DL",
               "commands": [{"op": "create_combination", "name": "1.35DL", "terms": [{"case_id": 0, "factor": 1.35}]}]},
              {"title": "Run analysis and summarise",
               "commands": [{"op": "run_analysis"}, {"op": "query_results", "kind": "digest", "top_n": 5}]}
            ]
          }
        }"#,
    )
    .expect("demo plan is valid");
    AiReply {
        text: batch.reply.clone(),
        batch: Some(batch),
    }
}

/// Canned demo interpretation (`NX_AI_DEMO=1` +
/// `NX_AI_DEMO_INTERPRET=1`): explanation text plus a proposed fix
/// batch that still needs preview-confirm.
pub fn demo_interpret_reply() -> AiReply {
    let batch = parse_batch_json(
        r#"{
          "reply": "[DEMO] Canned interpretation (NX_AI_DEMO=1, no network): the digest would be explained here — governing displacement/NG items first, uncertain coefficients labelled partial / unverified. The proposed fix below is NOT applied until you confirm it.",
          "commands": [
            {"op": "set_analysis", "kind": "p_delta", "enabled": true, "max_iterations": 10}
          ]
        }"#,
    )
    .expect("demo interpretation is valid");
    AiReply {
        text: batch.reply.clone(),
        batch: Some(batch),
    }
}

/// Canned demo feedback revision (`NX_AI_DEMO=1` plan mode): the
/// feedback loop receives a revised remaining-steps plan through
/// the same strict validation / re-approval path as a real reply.
pub fn demo_feedback_reply() -> AiReply {
    let batch = parse_batch_json(
        r#"{
          "reply": "[DEMO] Revised remaining steps after step feedback (NX_AI_DEMO=1, no network): combination factor raised to 1.4DL based on the step digest. Re-approve to continue.",
          "plan": {
            "title": "[DEMO] Revised remaining steps",
            "steps": [
              {"title": "Create combination 1.4DL (revised)",
               "commands": [{"op": "create_combination", "name": "1.4DL", "terms": [{"case_id": 0, "factor": 1.4}]}]},
              {"title": "Run analysis and summarise",
               "commands": [{"op": "run_analysis"}, {"op": "query_results", "kind": "digest", "top_n": 5}]}
            ]
          }
        }"#,
    )
    .expect("demo feedback revision is valid");
    AiReply {
        text: batch.reply.clone(),
        batch: Some(batch),
    }
}

/// Canned demo template proposal (`NX_AI_DEMO_TEMPLATE=1`).
pub fn demo_template_reply() -> AiReply {
    let batch = parse_batch_json(
        r#"{
          "reply": "[DEMO] Canned template proposal (NX_AI_DEMO=1, no network): a 3-bay, 3-storey frame template. Confirm to apply it as one undo step.",
          "commands": [
            {"op": "create_template", "template": "frame",
             "x_bays_m": [6, 6, 6], "storeys_m": [4.5, 3.6, 3.6]}
          ]
        }"#,
    )
    .expect("demo template batch is valid");
    AiReply {
        text: batch.reply.clone(),
        batch: Some(batch),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use structural_model::properties::{MaterialProp, SectionShape, ValueSection};

    fn fixture_model() -> EditModel {
        let mut m = EditModel::new();
        let a = m.add_node(0.0, 0.0, 0.0).unwrap();
        let b = m.add_node(6.0, 0.0, 0.0).unwrap();
        let c = m.add_node(6.0, 4.0, 0.0).unwrap();
        let d = m.add_node(0.0, 4.0, 0.0).unwrap();
        m.add_member(a, b).unwrap();
        m.add_member(b, c).unwrap();
        m.set_support(a, SupportSpec::fixed()).unwrap();
        m.set_support(d, SupportSpec::pinned()).unwrap();
        m.add_material(MaterialProp::user(
            MaterialId(1),
            "Steel",
            200e9,
            0.3,
            7850.0,
        ))
        .unwrap();
        m.add_section("Value", SectionShape::Value(ValueSection::default()))
            .unwrap();
        m
    }

    #[test]
    fn prefs_defaults_presets_and_roundtrip() {
        let prefs = AiPrefs::default();
        assert!(prefs.is_default());
        assert_eq!(prefs.preset, "openai");
        assert!(prefs.needs_key());
        assert!(prefs.validate().is_err(), "no key yet");
        // Every preset has a plausible endpoint; Ollama needs no key.
        for p in AI_PRESETS {
            let mut q = AiPrefs::default();
            q.apply_preset(p);
            assert_eq!(q.preset, p.id);
            if p.id == "ollama" {
                assert!(!q.needs_key());
                assert!(q.validate().is_ok(), "local endpoint, no key");
                assert_eq!(q.normalized_base(), "http://localhost:11434/v1");
            }
            if p.id != "custom" {
                assert!(q.base_url.starts_with("http"), "{}", p.id);
                assert!(!q.model.is_empty(), "{}", p.id);
            }
        }
        // Round-trip with a key; Debug never shows it.
        let q = AiPrefs {
            api_key: "sk-test-secret".into(),
            temperature: 0.7,
            ..Default::default()
        };
        let text = serde_json::to_string(&q).unwrap();
        assert_eq!(serde_json::from_str::<AiPrefs>(&text).unwrap(), q);
        assert!(!format!("{q:?}").contains("sk-test-secret"));
        // Older settings (empty object) → defaults; clamps apply.
        assert_eq!(
            serde_json::from_str::<AiPrefs>("{}").unwrap(),
            AiPrefs::default()
        );
        let odd = AiPrefs {
            temperature: 99.0,
            timeout_secs: 1,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(odd.temperature, 2.0);
        assert_eq!(odd.timeout_secs, 5);
    }

    #[test]
    fn api_key_never_in_project_serialization() {
        let model = fixture_model();
        let project = crate::persistence::serialize_project(&model).unwrap();
        assert!(!project.contains("sk-test-secret"));
        assert!(!project.contains("api_key"));
        // And the request body / system prompt carry no key either.
        let prefs = AiPrefs {
            api_key: "sk-test-secret".into(),
            ..Default::default()
        };
        let body = chat_request_body(&prefs, &[ChatMessage::user("hi")], true, false).to_string();
        assert!(!body.contains("sk-test-secret"));
        assert!(!system_prompt().contains("sk-test-secret"));
        assert!(!model_summary(&model).contains("sk-test-secret"));
    }

    #[test]
    fn error_mapping() {
        assert_eq!(map_http_status(401, ""), AiError::Unauthorized);
        assert_eq!(map_http_status(403, ""), AiError::Forbidden);
        assert_eq!(map_http_status(429, ""), AiError::RateLimited);
        assert_eq!(map_http_status(503, ""), AiError::Server(503));
        match map_http_status(400, r#"{"error":{"message":"bad model"}}"#) {
            AiError::Http(400, detail) => assert_eq!(detail, "bad model"),
            other => panic!("{other:?}"),
        }
        for e in [
            AiError::Unauthorized,
            AiError::Forbidden,
            AiError::RateLimited,
            AiError::Server(500),
            AiError::Timeout,
            AiError::Network("dns".into()),
            AiError::Parse("x".into()),
            AiError::Cancelled,
        ] {
            assert!(!e.message().is_empty(), "{e:?}");
        }
    }

    #[test]
    fn parse_reply_variants() {
        // JSON fenced block.
        let body = r#"{"choices":[{"message":{"content":"Here:\n```json\n{\"commands\":[{\"op\":\"model_summary\"}],\"reply\":\"ok\"}\n```"}}]}"#;
        let reply = parse_chat_response(body).unwrap();
        assert_eq!(reply.text, "ok");
        assert_eq!(reply.batch.unwrap().commands.len(), 1);
        // Bare JSON.
        let body =
            r#"{"choices":[{"message":{"content":"{\"commands\":[],\"reply\":\"none\"}"}}]}"#;
        assert_eq!(parse_chat_response(body).unwrap().text, "none");
        // Plain text answer.
        let body = r#"{"choices":[{"message":{"content":"Just an answer."}}]}"#;
        let reply = parse_chat_response(body).unwrap();
        assert_eq!(reply.text, "Just an answer.");
        assert!(reply.batch.is_none());
        // tool_calls with string arguments.
        let body = r#"{"choices":[{"message":{"content":null,"tool_calls":[{"id":"1","type":"function","function":{"name":"apply_commands","arguments":"{\"commands\":[{\"op\":\"run_analysis\"}],\"reply\":\"running\"}"}}]}}]}"#;
        let reply = parse_chat_response(body).unwrap();
        assert_eq!(reply.text, "running");
        assert!(matches!(
            reply.batch.unwrap().commands[0],
            AiCommand::RunAnalysis { .. }
        ));
        // Garbage / missing choices are parse errors, not panics.
        assert!(parse_chat_response("not json").is_err());
        assert!(parse_chat_response("{}").is_err());
        assert!(parse_chat_response(r#"{"error":{"message":"boom"}}"#).is_err());
        // /models payload.
        assert_eq!(
            parse_model_ids(r#"{"data":[{"id":"a"},{"id":"b"}]}"#).unwrap(),
            vec!["a", "b"]
        );
        assert!(parse_model_ids("{}").is_err());
    }

    #[test]
    fn schema_strict_validation() {
        // Unknown op / unknown field / unknown top field / bad ranges.
        for bad in [
            r#"{"commands":[{"op":"explode"}]}"#,
            r#"{"commands":[{"op":"create_node","x":0,"y":0,"z":0,"color":"red"}]}"#,
            r#"{"commands":[],"extra":1}"#,
            r#"{"commands":[{"op":"create_node","x":1e9,"y":0,"z":0}]}"#,
            r#"{"commands":[{"op":"set_boundary","node":0,"kind":"glued"}]}"#,
            r#"{"commands":[{"op":"set_boundary","node":0,"kind":"custom"}]}"#,
            r#"{"commands":[{"op":"query_results","kind":"stresses"}]}"#,
            r#"{"commands":[{"op":"scale_loads","factor":1000}]}"#,
            r#"{"commands":[{"op":"create_plate","nodes":[0,1]}]}"#,
            r#"{"commands":[{"op":"modify_elements","elements":[0]}]}"#,
            r#"{"commands":[{"op":"delete_elements"}]}"#,
            r#"{"reply":42,"commands":[]}"#,
            r#"{"commands":[{"x":0}]}"#,
        ] {
            assert!(parse_batch_json(bad).is_err(), "{bad}");
        }
        // Valid full batch parses; mutating classification is right.
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"create_node","x":0,"y":0,"z":3,"ref":"top"},
                {"op":"create_beam","node_i":0,"node_j":"top"},
                {"op":"query_results","kind":"forces","top_n":3}
            ],"reply":"hi"}"#,
        )
        .unwrap();
        assert!(batch.has_mutations());
        assert!(batch.commands[0].is_mutating());
        assert!(!batch.commands[2].is_mutating());
    }

    #[test]
    fn apply_fixture_and_preview_lines() {
        let model = fixture_model();
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"create_node","x":6,"y":4,"z":3,"ref":"top"},
                {"op":"create_beam","node_i":2,"node_j":"top","ref":"col","section_id":1,"material_id":1},
                {"op":"create_plate","nodes":[0,1,2,3],"thickness_m":0.25,"material_id":1},
                {"op":"assign_section","elements":[0],"section_id":1},
                {"op":"assign_material","elements":[1],"material_id":1},
                {"op":"modify_elements","elements":["col"],"material_id":1},
                {"op":"set_boundary","node":1,"kind":"pinned"},
                {"op":"nodal_load","node":"top","fz":-50},
                {"op":"element_load","element":0,"qz":-10},
                {"op":"scale_loads","factor":1.5},
                {"op":"run_analysis"},
                {"op":"query_results","kind":"displacements","top_n":2},
                {"op":"model_summary"}
            ]}"#,
        )
        .unwrap();
        let (new_model, outcome) = apply_batch(&model, &batch).unwrap();
        assert!(outcome.changed);
        assert_eq!(outcome.run_analysis.as_deref(), Some("static"));
        assert_eq!(outcome.queries.len(), 2);
        assert_eq!(outcome.lines.len(), 13);
        assert!(outcome.lines[0].contains("node 4") || outcome.lines[0].contains("节点 4"));
        // Loads were scaled after being set: -50 kN × 1.5 = -75 kN.
        let top = new_model.nodes().iter().find(|n| n.z == 3.0).unwrap().id;
        let load = new_model.nodal_load(top).unwrap();
        assert!((load.fz + 75_000.0).abs() < 1e-9, "{}", load.fz);
        let uniform = new_model.member_uniform_load(MemberId(0)).unwrap();
        assert!((uniform.qz + 15_000.0).abs() < 1e-9);
        assert_eq!(new_model.plates().plates.len(), 1);
        assert_eq!(new_model.plates().plates[0].thickness, 0.25);
        // Original untouched (dry-run semantics).
        assert_eq!(model.n_nodes(), 4);
        assert_eq!(new_model.n_nodes(), 5);
    }

    #[test]
    fn b2a_set_spring_and_elastic_link_commands() {
        use crate::boundary::SpringKind;
        let model = fixture_model();
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"set_spring","node":1,"sdz":10000,"kind":"compression_only"},
                {"op":"elastic_link","node_i":1,"node_j":2,"sdx":5000,"kind":"tension_only"},
                {"op":"model_summary"}
            ]}"#,
        )
        .unwrap();
        assert!(batch.has_mutations(), "preview-confirm path");
        let (m, outcome) = apply_batch(&model, &batch).unwrap();
        assert_eq!(outcome.lines.len(), 3, "2 commands + summary");
        let b = m.boundary();
        assert_eq!(b.point_springs.len(), 1);
        assert_eq!(b.point_springs[0].node, 1);
        assert_eq!(b.point_springs[0].k[2], 1.0e7, "kN/m → N/m");
        assert_eq!(b.point_springs[0].kind, SpringKind::CompressionOnly);
        assert_eq!(b.elastic_links.len(), 1);
        assert_eq!(b.elastic_links[0].k[0], 5.0e6);
        assert_eq!(b.elastic_links[0].kind, SpringKind::TensionOnly);
        assert!(
            model.boundary().point_springs.is_empty(),
            "dry-run: original untouched"
        );
        // Summary lists manual springs / links.
        let summary = model_summary(&m);
        assert!(summary.contains("point spring node 1"), "{summary}");
        assert!(summary.contains("elastic link 1"), "{summary}");
        // Replace + delete.
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"set_spring","node":1,"sdz":20000},
                {"op":"elastic_link","node_i":2,"node_j":1,"delete":true}
            ]}"#,
        )
        .unwrap();
        let (m2, _) = apply_batch(&m, &batch).unwrap();
        assert_eq!(m2.boundary().point_springs.len(), 1);
        assert_eq!(m2.boundary().point_springs[0].k[2], 2.0e7);
        assert_eq!(m2.boundary().point_springs[0].kind, SpringKind::Linear);
        assert!(m2.boundary().elastic_links.is_empty());
        // Bad shapes rejected at parse.
        for bad in [
            r#"{"commands":[{"op":"set_spring","node":1}]}"#,
            r#"{"commands":[{"op":"set_spring","node":1,"sdz":-1}]}"#,
            r#"{"commands":[{"op":"set_spring","node":1,"sdz":1,"kind":"up"}]}"#,
            r#"{"commands":[{"op":"elastic_link","node_i":1,"node_j":2}]}"#,
            r#"{"commands":[{"op":"elastic_link","node_i":1,"node_j":2,"sdx":1,"bogus":1}]}"#,
        ] {
            assert!(parse_batch_json(bad).is_err(), "{bad}");
        }
        let p = system_prompt();
        assert!(p.contains("set_spring") && p.contains("elastic_link"));
    }

    /// V1a `change_group`: exclusive by default, add-only explicit,
    /// preview lines carry stage references + post-move counts,
    /// original model untouched until confirm (dry-run clone).
    #[test]
    fn v1a_change_group_command() {
        let mut model = fixture_model();
        model.add_load_case("Live").unwrap();
        // Groups + a stage referencing B1, via create commands.
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"create_boundary_group","name":"B1","nodes":[0,1]},
                {"op":"create_boundary_group","name":"B2","nodes":[1,2]},
                {"op":"create_load_group","name":"L1","case_ids":[0]},
                {"op":"create_load_group","name":"L2","case_ids":[1]},
                {"op":"create_stage","name":"CS1","duration_days":7,"boundaries_on":["B1"]}
            ]}"#,
        )
        .unwrap();
        let (m, _) = apply_batch(&model, &batch).unwrap();
        model = m;
        // Exclusive: node 1 leaves B1, joins B2 (already there).
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"change_group","kind":"boundary","target":"B2","nodes":[1]}]}"#,
        )
        .unwrap();
        assert!(batch.has_mutations(), "preview-confirm path");
        let (m, outcome) = apply_batch(&model, &batch).unwrap();
        let g = &m.construction().boundary_groups;
        assert_eq!(g[0].ids, vec![0], "exclusive move out of B1");
        assert_eq!(g[1].ids, vec![1, 2]);
        assert_eq!(
            model.construction().boundary_groups[0].ids,
            vec![0, 1],
            "dry-run: original untouched"
        );
        let text = outcome.lines.join("\n");
        assert!(text.contains("CS1"), "stage reference in preview: {text}");
        assert!(text.contains("B1: 2"), "post-move counts: {text}");
        // Add-only load move keeps L1 membership.
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"change_group","kind":"load","target":"L2","case_ids":[0],"add_only":true}]}"#,
        )
        .unwrap();
        let (m, _) = apply_batch(&model, &batch).unwrap();
        assert_eq!(m.construction().load_groups[0].cases, vec![0]);
        assert_eq!(m.construction().load_groups[1].cases, vec![0, 1]);
        // Unknown target rejects the whole batch; bad shapes at parse.
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"change_group","kind":"boundary","target":"nope","nodes":[1]}]}"#,
        )
        .unwrap();
        assert!(apply_batch(&model, &batch).is_err());
        for bad in [
            r#"{"commands":[{"op":"change_group","kind":"structure","target":"B1","nodes":[1]}]}"#,
            r#"{"commands":[{"op":"change_group","kind":"boundary","target":"B1","case_ids":[0]}]}"#,
            r#"{"commands":[{"op":"change_group","kind":"load","target":"L1","nodes":[1]}]}"#,
            r#"{"commands":[{"op":"change_group","kind":"load","target":"L1","case_ids":[]}]}"#,
            r#"{"commands":[{"op":"change_group","kind":"load","target":"L1","case_ids":[0],"bogus":1}]}"#,
        ] {
            assert!(parse_batch_json(bad).is_err(), "{bad}");
        }
        assert!(system_prompt().contains("change_group"));
    }

    #[test]
    fn b2b_general_link_command() {
        use crate::boundary::GeneralLinkKind;
        let model = fixture_model();
        // Define + assign, then reuse by name with a stiffness update.
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"general_link","name":"GL1","node_i":1,"node_j":2,"sdx":5000,"kind":"compression_only"},
                {"op":"general_link","name":"GL1","sdx":10000},
                {"op":"model_summary"}
            ]}"#,
        )
        .unwrap();
        assert!(batch.has_mutations(), "preview-confirm path");
        let (m, outcome) = apply_batch(&model, &batch).unwrap();
        assert_eq!(outcome.lines.len(), 3);
        let b = m.boundary();
        assert_eq!(b.general_link_properties.len(), 1);
        assert_eq!(
            b.general_link_properties[0].kind,
            GeneralLinkKind::CompressionOnly
        );
        assert_eq!(
            b.general_link_properties[0].k[0], 1.0e7,
            "update applied, kN/m → N/m"
        );
        assert_eq!(b.general_links.len(), 1);
        assert_eq!(
            b.general_links[0].property_id,
            b.general_link_properties[0].id
        );
        assert!(
            model.boundary().general_links.is_empty(),
            "dry-run: original untouched"
        );
        let summary = model_summary(&m);
        assert!(summary.contains("general link properties"), "{summary}");
        assert!(summary.contains("GL1"), "{summary}");
        // Deleting the property while used is rejected (whole batch).
        let batch =
            parse_batch_json(r#"{"commands":[{"op":"general_link","name":"GL1","delete":true}]}"#)
                .unwrap();
        assert!(apply_batch(&m, &batch).is_err());
        // Delete the pair, then the property.
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"general_link","name":"GL1","node_i":2,"node_j":1,"delete":true},
                {"op":"general_link","name":"GL1","delete":true}
            ]}"#,
        )
        .unwrap();
        let (m2, _) = apply_batch(&m, &batch).unwrap();
        assert!(m2.boundary().general_links.is_empty());
        assert!(m2.boundary().general_link_properties.is_empty());
        // Rigid type + bad shapes.
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"general_link","name":"R1","node_i":1,"node_j":2,"kind":"rigid","dofs":[true,true,true,false,false,false]}]}"#,
        )
        .unwrap();
        let (m3, _) = apply_batch(&model, &batch).unwrap();
        assert_eq!(
            m3.boundary().general_link_properties[0].kind,
            GeneralLinkKind::Rigid
        );
        for bad in [
            r#"{"commands":[{"op":"general_link","name":"","node_i":1,"node_j":2}]}"#,
            r#"{"commands":[{"op":"general_link","name":"X","node_i":1}]}"#,
            r#"{"commands":[{"op":"general_link","name":"X","kind":"hook"}]}"#,
            r#"{"commands":[{"op":"general_link","name":"X","kind":"cable"}]}"#,
            r#"{"commands":[{"op":"general_link","name":"X","sdx":-1}]}"#,
            r#"{"commands":[{"op":"general_link","name":"X","bogus":1}]}"#,
        ] {
            assert!(parse_batch_json(bad).is_err(), "{bad}");
        }
        assert!(system_prompt().contains("general_link"));
    }

    #[test]
    fn b3a_set_end_release_command() {
        use crate::edit_model::EndFixity;
        let model = fixture_model();
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"set_end_release","elements":[0],"fixity":[null,"spring","pin",null,null,"rigid"],"stiffness_kn_m_rad":[null,20000,null,null,null,null]},
                {"op":"model_summary"}
            ]}"#,
        )
        .unwrap();
        assert!(batch.has_mutations(), "preview-confirm path");
        let (m, outcome) = apply_batch(&model, &batch).unwrap();
        assert_eq!(outcome.lines.len(), 2);
        let rel = m.member_releases(crate::edit_model::MemberId(0)).unwrap();
        assert_eq!(rel[1], EndFixity::Spring(2.0e7), "kN·m/rad → N·m/rad");
        assert_eq!(rel[2], EndFixity::Pin);
        assert_eq!(rel[5], EndFixity::Rigid);
        assert!(
            model
                .member_releases(crate::edit_model::MemberId(0))
                .unwrap()
                .iter()
                .all(|f| f.is_rigid()),
            "dry-run: original untouched"
        );
        let summary = model_summary(&m);
        assert!(summary.contains("1 semi-rigid spring DOF"), "{summary}");
        assert!(summary.contains("element 0 ry_i spring 20000"), "{summary}");
        for bad in [
            r#"{"commands":[{"op":"set_end_release","elements":[0],"fixity":[null,"spring",null,null,null,null]}]}"#,
            r#"{"commands":[{"op":"set_end_release","elements":[0],"fixity":[null,"hook",null,null,null,null]}]}"#,
            r#"{"commands":[{"op":"set_end_release","elements":[],"fixity":["pin",null,null,null,null,null]}]}"#,
            r#"{"commands":[{"op":"set_end_release","elements":[0],"fixity":[null,null,null,null,null,null]}]}"#,
            r#"{"commands":[{"op":"set_end_release","elements":[0],"fixity":["spring",null,null,null,null,null],"stiffness_kn_m_rad":[-5,null,null,null,null,null]}]}"#,
            r#"{"commands":[{"op":"set_end_release","elements":[0],"fixity":["pin",null,null,null,null,null],"bogus":1}]}"#,
        ] {
            assert!(parse_batch_json(bad).is_err(), "{bad}");
        }
        assert!(system_prompt().contains("set_end_release"));
    }

    #[test]
    fn b3c_set_plate_release_command() {
        let model = fixture_model();
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"create_plate","nodes":[0,1,2,3]},
                {"op":"set_plate_release","plates":[1],"edges":[true,null,false,true]},
                {"op":"model_summary"}
            ]}"#,
        )
        .unwrap();
        assert!(batch.has_mutations(), "preview-confirm path");
        let (m, outcome) = apply_batch(&model, &batch).unwrap();
        assert_eq!(outcome.lines.len(), 3);
        assert_eq!(m.plate_edge_releases(1), Some([true, false, false, true]));
        assert!(
            model.plates().plates.is_empty(),
            "dry-run: original untouched"
        );
        let summary = model_summary(&m);
        assert!(
            summary.contains("plate edge releases (1 plate(s)"),
            "{summary}"
        );
        assert!(summary.contains("released edges 1,4"), "{summary}");
        for bad in [
            r#"{"commands":[{"op":"set_plate_release","plates":[],"edges":[true,null,null,null]}]}"#,
            r#"{"commands":[{"op":"set_plate_release","plates":[1]}]}"#,
            r#"{"commands":[{"op":"set_plate_release","plates":[1],"edges":[null,null,null,null]}]}"#,
            r#"{"commands":[{"op":"set_plate_release","plates":[1],"edges":[true,null,null,null],"bogus":1}]}"#,
        ] {
            assert!(parse_batch_json(bad).is_err(), "{bad}");
        }
        assert!(system_prompt().contains("set_plate_release"));
    }

    #[test]
    fn b3b_linear_constraint_command() {
        let model = fixture_model();
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"linear_constraint","slave_node":2,"slave_dof":"dz","terms":[{"node":1,"dof":"dz","coeff":2},{"node":3,"dof":"ry","coeff":-0.5}]},
                {"op":"model_summary"}
            ]}"#,
        )
        .unwrap();
        assert!(batch.has_mutations(), "preview-confirm path");
        let (m, outcome) = apply_batch(&model, &batch).unwrap();
        assert_eq!(outcome.lines.len(), 2);
        let lcs = &m.boundary().linear_constraints;
        assert_eq!(lcs.len(), 1);
        assert_eq!(lcs[0].slave_node, 2);
        assert_eq!(lcs[0].terms.len(), 2);
        assert!(
            model.boundary().linear_constraints.is_empty(),
            "dry-run: original untouched"
        );
        let summary = model_summary(&m);
        assert!(summary.contains("linear constraints (1"), "{summary}");
        assert!(summary.contains("u2.DZ = 2"), "{summary}");
        // Replace by id, then delete by slave DOF.
        let id = lcs[0].id;
        let batch = parse_batch_json(&format!(
            r#"{{"commands":[{{"op":"linear_constraint","id":{id},"slave_node":2,"slave_dof":"dz","terms":[{{"node":1,"dof":"dz","coeff":3}}]}}]}}"#
        ))
        .unwrap();
        let (m, _) = apply_batch(&m, &batch).unwrap();
        assert_eq!(m.boundary().linear_constraints[0].terms[0].coeff, 3.0);
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"linear_constraint","slave_node":2,"slave_dof":"dz","delete":true}]}"#,
        )
        .unwrap();
        let (m, _) = apply_batch(&m, &batch).unwrap();
        assert!(m.boundary().linear_constraints.is_empty());
        // Duplicate slave and cycle are rejected at apply time
        // (whole batch rolls back).
        let dup = parse_batch_json(
            r#"{"commands":[
                {"op":"linear_constraint","slave_node":2,"slave_dof":"dz","terms":[{"node":1,"dof":"dz","coeff":1}]},
                {"op":"linear_constraint","slave_node":2,"slave_dof":"dz","terms":[{"node":3,"dof":"dz","coeff":1}]}
            ]}"#,
        )
        .unwrap();
        assert!(apply_batch(&model, &dup).is_err());
        let cycle = parse_batch_json(
            r#"{"commands":[
                {"op":"linear_constraint","slave_node":1,"slave_dof":"dz","terms":[{"node":2,"dof":"dz","coeff":1}]},
                {"op":"linear_constraint","slave_node":2,"slave_dof":"dz","terms":[{"node":1,"dof":"dz","coeff":1}]}
            ]}"#,
        )
        .unwrap();
        assert!(apply_batch(&model, &cycle).is_err());
        for bad in [
            r#"{"commands":[{"op":"linear_constraint","slave_node":2,"slave_dof":"dz","terms":[]}]}"#,
            r#"{"commands":[{"op":"linear_constraint","slave_node":2,"slave_dof":"zz","terms":[{"node":1,"dof":"dz","coeff":1}]}]}"#,
            r#"{"commands":[{"op":"linear_constraint","slave_node":2,"slave_dof":"dz","terms":[{"node":1,"dof":"dz","coeff":0}]}]}"#,
            r#"{"commands":[{"op":"linear_constraint","slave_dof":"dz","terms":[{"node":1,"dof":"dz","coeff":1}]}]}"#,
            r#"{"commands":[{"op":"linear_constraint","delete":true}]}"#,
            r#"{"commands":[{"op":"linear_constraint","slave_node":2,"slave_dof":"dz","terms":[{"node":1,"dof":"dz","coeff":1}],"bogus":1}]}"#,
        ] {
            assert!(parse_batch_json(bad).is_err(), "{bad}");
        }
        assert!(system_prompt().contains("linear_constraint"));
    }

    #[test]
    fn l1_line_load_and_set_self_weight() {
        let model = fixture_model();
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"line_load","elements":[0,1],"dir":"global_z","q1":-12,"projected":true},
                {"op":"set_self_weight","enabled":true,"factor":1.1,"direction":[0,0,-2]}
            ]}"#,
        )
        .unwrap();
        assert!(batch.has_mutations());
        let (new_model, outcome) = apply_batch(&model, &batch).unwrap();
        assert_eq!(outcome.lines.len(), 2);
        assert_eq!(new_model.loads().trapezoids.len(), 2);
        assert!(
            new_model
                .loads()
                .trapezoids
                .iter()
                .all(|t| t.projected && t.q1 == -12_000.0)
        );
        let case = &new_model.load_cases()[0];
        assert!(case.self_weight);
        assert!((case.self_weight_factor - 1.1).abs() < 1e-12);
        assert_eq!(case.self_weight_dir, [0.0, 0.0, -1.0]);
        // Original untouched; bad shapes rejected at parse.
        assert!(model.loads().trapezoids.is_empty());
        for bad in [
            r#"{"commands":[{"op":"line_load","elements":[0],"dir":"up","q1":-1}]}"#,
            r#"{"commands":[{"op":"line_load","elements":[],"q1":-1}]}"#,
            r#"{"commands":[{"op":"set_self_weight"}]}"#,
            r#"{"commands":[{"op":"set_self_weight","direction":[0,0,0]}]}"#,
            r#"{"commands":[{"op":"line_load","elements":[0],"q1":-1,"bogus":1}]}"#,
        ] {
            assert!(parse_batch_json(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn atomicity_one_bad_command_rejects_all() {
        let model = fixture_model();
        let before = model.fingerprint();
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"create_node","x":9,"y":9,"z":9},
                {"op":"create_beam","node_i":0,"node_j":999}
            ]}"#,
        )
        .unwrap();
        let err = apply_batch(&model, &batch).unwrap_err();
        assert!(err.contains("999"), "{err}");
        assert_eq!(model.fingerprint(), before);
        assert_eq!(model.n_nodes(), 4);
        // Unknown section / material / ref also reject wholly.
        for bad in [
            r#"{"commands":[{"op":"assign_section","elements":[0],"section_id":77}]}"#,
            r#"{"commands":[{"op":"assign_material","elements":[0],"material_id":77}]}"#,
            r#"{"commands":[{"op":"nodal_load","node":"nope","fz":-1}]}"#,
            r#"{"commands":[{"op":"delete_elements","elements":[42]}]}"#,
            r#"{"commands":[{"op":"scale_loads","factor":2,"case_id":42}]}"#,
            r#"{"commands":[{"op":"query_results","kind":"forces","ids":[42]}]}"#,
        ] {
            let batch = parse_batch_json(bad).unwrap();
            assert!(apply_batch(&model, &batch).is_err(), "{bad}");
            assert_eq!(model.fingerprint(), before);
        }
    }

    #[test]
    fn delete_and_clear_paths() {
        let mut model = fixture_model();
        model
            .set_nodal_load(
                NodeId(1),
                NodalLoadSpec::new(0.0, 0.0, -1000.0, 0.0, 0.0, 0.0),
            )
            .unwrap();
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"nodal_load","node":1},
                {"op":"delete_elements","elements":[1]}
            ]}"#,
        )
        .unwrap();
        let (new_model, outcome) = apply_batch(&model, &batch).unwrap();
        assert!(outcome.changed);
        assert!(new_model.nodal_load(NodeId(1)).is_none());
        assert_eq!(new_model.n_members(), 1);
    }

    #[test]
    fn queries_and_summary() {
        let model = fixture_model();
        let summary = model_summary(&model);
        assert!(summary.contains("nodes: 4"));
        assert!(summary.contains("Steel"));
        assert!(summary.contains("Z up"));
        // No result → honest message, no invented numbers.
        let q = parse_batch_json(r#"{"commands":[{"op":"query_results","kind":"reactions"}]}"#)
            .unwrap();
        let text = run_query(&model, None, &[], &q.commands[0]);
        assert!(text.contains("analysis") || text.contains("分析"), "{text}");
        // With a fabricated result: displacement + reaction + force rows.
        let mut result = FrameAnalysisResult3D {
            n_nodes: 4,
            n_members: 2,
            ..Default::default()
        };
        result.displacements = vec![0.0; 24];
        result.displacements[6 + 2] = -0.012; // node 1 uz = -12 mm
        result.reactions = vec![0.0; 24];
        result.reactions[2] = 50_000.0; // node 0 Rz = 50 kN
        result.member_end_forces = vec![[0.0; 12], [0.0; 12]];
        result.member_end_forces[0][2] = -50_000.0;
        let q = parse_batch_json(
            r#"{"commands":[{"op":"query_results","kind":"displacements","ids":[1]}]}"#,
        )
        .unwrap();
        let text = run_query(&model, Some(&result), &[], &q.commands[0]);
        assert!(text.contains("-12.000"), "{text}");
        let q = parse_batch_json(r#"{"commands":[{"op":"query_results","kind":"reactions"}]}"#)
            .unwrap();
        let text = run_query(&model, Some(&result), &[], &q.commands[0]);
        assert!(text.contains("50.000"), "{text}");
        let q =
            parse_batch_json(r#"{"commands":[{"op":"query_results","kind":"forces"}]}"#).unwrap();
        let text = run_query(&model, Some(&result), &[], &q.commands[0]);
        assert!(text.contains("-50.00"), "{text}");
        // Design ratios sorted descending; empty → honest message.
        let ratios = vec![
            ("steel".to_string(), "Steel".to_string(), 0, 0.5),
            ("steel".to_string(), "Steel".to_string(), 1, 1.2),
        ];
        let q = parse_batch_json(r#"{"commands":[{"op":"query_results","kind":"design_ratios"}]}"#)
            .unwrap();
        let text = run_query(&model, None, &ratios, &q.commands[0]);
        assert!(text.find("1.200").unwrap() < text.find("0.500").unwrap());
        assert!(!run_query(&model, None, &[], &q.commands[0]).contains("1.200"));
    }

    #[test]
    fn surface_spring_command() {
        // B1a: parse + preview-apply + overlap rejection + delete.
        let mut model = fixture_model();
        let pid = model
            .add_plate(&[NodeId(0), NodeId(1), NodeId(2), NodeId(3)])
            .unwrap();
        let batch = parse_batch_json(&format!(
            r#"{{"commands":[{{"op":"surface_spring","plates":[{pid}],"ks_kn_m3":20000,"name":"Raft"}}]}}"#
        ))
        .unwrap();
        assert!(batch.has_mutations());
        let (m, out) = apply_batch(&model, &batch).unwrap();
        assert!(out.changed);
        assert_eq!(m.surface_springs().len(), 1);
        assert_eq!(m.surface_springs()[0].ks, 2.0e7);
        assert_eq!(
            m.surface_springs()[0].kind,
            crate::boundary::SpringKind::CompressionOnly
        );
        assert!(model_summary(&m).contains("surface springs (one-way iteration on)"));
        // Overlap: rejected, nothing applied.
        assert!(apply_batch(&m, &batch).is_err());
        // Delete removes the definition.
        let del = parse_batch_json(&format!(
            r#"{{"commands":[{{"op":"surface_spring","plates":[{pid}],"delete":true}}]}}"#
        ))
        .unwrap();
        let (m2, _) = apply_batch(&m, &del).unwrap();
        assert!(m2.surface_springs().is_empty());
        // Shape validation: ks required, enums checked.
        assert!(
            parse_batch_json(&format!(
                r#"{{"commands":[{{"op":"surface_spring","plates":[{pid}]}}]}}"#
            ))
            .is_err()
        );
        assert!(
            parse_batch_json(&format!(
                r#"{{"commands":[{{"op":"surface_spring","plates":[{pid}],"ks_kn_m3":1,"direction":"sideways"}}]}}"#
            ))
            .is_err()
        );
        assert!(system_prompt().contains("surface_spring"));
    }

    #[test]
    fn soil_spring_command() {
        // B1b: parse + preview-apply + overlap rejection + delete.
        let mut model = fixture_model();
        let top = model.add_node(10.0, 0.0, 0.0).unwrap();
        let mid = model.add_node(10.0, 0.0, -3.0).unwrap();
        let toe = model.add_node(10.0, 0.0, -6.0).unwrap();
        let e1 = model.add_member(top, mid).unwrap().0;
        let e2 = model.add_member(mid, toe).unwrap().0;
        let batch = parse_batch_json(&format!(
            r#"{{"commands":[{{"op":"soil_spring","elements":[{e1},{e2}],"m_kn_m4":10000,"b0_x_m":1.2,"name":"Pile"}}]}}"#
        ))
        .unwrap();
        assert!(batch.has_mutations());
        let (m, out) = apply_batch(&model, &batch).unwrap();
        assert!(out.changed);
        assert_eq!(m.soil_springs().len(), 1);
        assert_eq!(m.soil_springs()[0].m, 1.0e7);
        assert_eq!(m.soil_springs()[0].b0_x, 1.2);
        assert_eq!(m.soil_springs()[0].ground_z, 0.0, "chain-top default");
        assert_eq!(
            m.soil_springs()[0].kind,
            crate::boundary::SpringKind::Linear
        );
        assert!(model_summary(&m).contains("soil springs (m-method"));
        assert!(apply_batch(&m, &batch).is_err(), "overlap rejected");
        let del = parse_batch_json(&format!(
            r#"{{"commands":[{{"op":"soil_spring","elements":[{e1},{e2}],"delete":true}}]}}"#
        ))
        .unwrap();
        let (m2, _) = apply_batch(&m, &del).unwrap();
        assert!(m2.soil_springs().is_empty());
        assert!(
            parse_batch_json(&format!(
                r#"{{"commands":[{{"op":"soil_spring","elements":[{e1}]}}]}}"#
            ))
            .is_err(),
            "m required"
        );
        assert!(system_prompt().contains("soil_spring"));
    }

    #[test]
    fn demo_batch_is_valid_and_mutating() {
        let reply = demo_reply();
        assert!(reply.text.contains("DEMO"));
        let batch = reply.batch.unwrap();
        assert!(batch.has_mutations());
        let model = EditModel::new();
        let (new_model, outcome) = apply_batch(&model, &batch).unwrap();
        assert_eq!(new_model.n_nodes(), 2);
        assert_eq!(new_model.n_members(), 1);
        assert_eq!(outcome.queries.len(), 1);
    }

    #[test]
    fn w1_view_effects_and_force_queries() {
        // V2 surfaces: group alpha needs an existing structure
        // group; isosurface / named plane produce view effects;
        // force-table query kinds parse and answer without reports.
        let mut model = fixture_model();
        model
            .edit_loads(|l| {
                l.stage
                    .structure_groups
                    .push(structural_model::stage::NamedGroup {
                        name: "G1".into(),
                        ids: vec![0],
                    });
            })
            .unwrap();
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"set_group_alpha","group":"G1","alpha":0.5},
                {"op":"set_isosurface","enabled":true,"level":1.5e6,"alpha":0.8},
                {"op":"named_plane","name":"P1","origin":[0,0,3],"x_axis":[1,0,0],"y_axis":[0,1,0]},
                {"op":"query_results","kind":"spring_forces"},
                {"op":"query_results","kind":"rigid_forces","top_n":5}
            ]}"#,
        )
        .unwrap();
        assert!(batch.commands[0].is_mutating());
        assert!(!batch.commands[3].is_mutating());
        let (_m, out) = apply_batch(&model, &batch).unwrap();
        assert_eq!(out.view_effects.len(), 3);
        assert!(matches!(
            out.view_effects[0],
            ViewEffect::GroupAlpha { alpha: Some(a), .. } if (a - 0.5).abs() < 1e-12
        ));
        assert_eq!(out.queries.len(), 2);
        let text = run_query(&model, None, &[], &out.queries[0]);
        assert!(text.contains("No current spring/link"), "{text}");
        // Unknown group and bad alpha are rejected, nothing applied.
        let bad = parse_batch_json(
            r#"{"commands":[{"op":"set_group_alpha","group":"nope","alpha":0.5}]}"#,
        )
        .unwrap();
        assert!(apply_batch(&model, &bad).is_err());
        assert!(
            parse_batch_json(r#"{"commands":[{"op":"set_group_alpha","group":"G1","alpha":2}]}"#)
                .is_err()
        );
        assert!(parse_batch_json(
            r#"{"commands":[{"op":"named_plane","name":"P","origin":[0,0,0],"x_axis":[1,0,0],"y_axis":[2,0,0]}]}"#
        )
        .is_err());
    }

    #[test]
    fn gd_set_group_damping() {
        let mut model = fixture_model();
        model
            .edit_loads(|l| {
                l.stage
                    .structure_groups
                    .push(structural_model::stage::NamedGroup {
                        name: "G1".into(),
                        ids: vec![0],
                    });
            })
            .unwrap();
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"set_group_damping","enabled":true,"kind":"strain_energy","entries":[{"group":"G1","zeta":0.02}],"base_zeta":0.05}]}"#,
        )
        .unwrap();
        assert!(batch.commands[0].is_mutating());
        let (m2, out) = apply_batch(&model, &batch).unwrap();
        let gd = &m2.analysis_control().group_damping;
        assert!(gd.enabled && gd.entries.len() == 1);
        assert!((gd.entries[0].zeta - 0.02).abs() < 1e-12);
        assert!(
            out.lines
                .iter()
                .any(|l| l.contains("group damping") || l.contains("组阻尼"))
        );
        assert!(model_summary(&m2).contains("group damping: ENABLED"));
        // Unknown group rejected wholly; bad kind / zeta rejected at parse.
        let bad = parse_batch_json(
            r#"{"commands":[{"op":"set_group_damping","enabled":true,"entries":[{"group":"nope","zeta":0.02}]}]}"#,
        )
        .unwrap();
        assert!(apply_batch(&model, &bad).is_err());
        assert!(
            parse_batch_json(r#"{"commands":[{"op":"set_group_damping","kind":"banana"}]}"#)
                .is_err()
        );
        assert!(
            parse_batch_json(
                r#"{"commands":[{"op":"set_group_damping","entries":[{"group":"G1","zeta":1.5}]}]}"#
            )
            .is_err()
        );
    }

    #[test]
    fn ifa_set_and_query_initial_forces() {
        let model = fixture_model();
        let member = model.members()[0].id.0;
        let batch = parse_batch_json(&format!(
            r#"{{"commands":[{{"op":"set_initial_forces","geometric":[{{"member":{member},"n_kn":-100}}],"modal_stress_stiffening":true}},{{"op":"query_initial_forces"}}]}}"#
        ))
        .unwrap();
        assert!(batch.commands[0].is_mutating());
        assert!(!batch.commands[1].is_mutating());
        let (m2, out) = apply_batch(&model, &batch).unwrap();
        let ifd = &m2.loads().initial_forces;
        assert_eq!(ifd.geometric.len(), 1);
        assert_eq!(ifd.geometric[0].n, -100_000.0);
        assert!(ifd.modal_stress_stiffening);
        assert!(
            out.lines
                .iter()
                .any(|l| l.contains("initial forces") || l.contains("初始力"))
        );
        assert!(model_summary(&m2).contains("initial forces: mode"));
        // Unknown member rejected wholly; bad enum/field rejected.
        let bad = parse_batch_json(
            r#"{"commands":[{"op":"set_initial_forces","geometric":[{"member":999999,"n_kn":1}]}]}"#,
        )
        .unwrap();
        assert!(apply_batch(&model, &bad).is_err());
        assert!(
            parse_batch_json(r#"{"commands":[{"op":"set_initial_forces","mode":"banana"}]}"#)
                .is_err()
        );
        assert!(
            parse_batch_json(r#"{"commands":[{"op":"set_initial_forces","bogus":1}]}"#).is_err()
        );
        assert!(
            parse_batch_json(
                r#"{"commands":[{"op":"set_initial_forces","geometric":[{"member":1,"n_kn":1},{"member":1,"n_kn":2}]}]}"#
            )
            .is_err()
        );
    }

    #[test]
    fn csa_set_and_query_cs_ps() {
        let mut model = fixture_model();
        let member = model.members()[0].id.0;
        let case = model.load_cases()[0].id.0;
        let node = model.nodes()[0].id.0;
        // Stage + groups the CS/PS data references by name.
        model
            .edit_loads(|l| {
                l.stage.stages.push(structural_model::stage::StageDef {
                    name: "S1".into(),
                    duration: 10.0,
                    elements_on: vec![structural_model::stage::GroupActivation {
                        group: "SG".into(),
                        age: 7.0,
                    }],
                    ..Default::default()
                });
                l.stage.stages.push(structural_model::stage::StageDef {
                    name: "S2".into(),
                    duration: 30.0,
                    ..Default::default()
                });
                l.stage
                    .structure_groups
                    .push(structural_model::stage::NamedGroup {
                        name: "SG".into(),
                        ids: vec![member],
                    });
                l.stage
                    .boundary_groups
                    .push(structural_model::stage::NamedGroup {
                        name: "BG".into(),
                        ids: vec![node],
                    });
            })
            .unwrap();
        let other = model.members()[1].id.0;
        let batch = parse_batch_json(&format!(
            r#"{{"commands":[{{"op":"set_cs_ps","composite_sections":[{{"name":"C1","member":{member},"effective_stage":"S1"}}],"time_loads":[{{"name":"TL1","group":"SG","stage":"S2","age_offset_days":7}}],"boundary_changes":[{{"name":"BC1","boundary_groups":["BG"],"types":["support","beam_end_release"]}}],"boundary_assignments":[{{"set":"BC1","case":{case}}}] ,"external_cases":[{{"case":{case}}}],"prestress_beam_loads":[{{"name":"PBL1","case":{case},"member":{other},"force_kn":1000,"e_end":0.1,"e_mid":0.5}}],"pre_composite_sections":[{{"name":"PC1","member":{other}}}] }},{{"op":"query_cs_ps"}}]}}"#
        ))
        .unwrap();
        assert!(batch.commands[0].is_mutating());
        assert!(!batch.commands[1].is_mutating());
        let (m2, out) = apply_batch(&model, &batch).unwrap();
        let d = &m2.loads().cs_ps;
        assert_eq!(d.composite_sections.len(), 1);
        assert_eq!(
            d.composite_sections[0].wet_concrete_bearer,
            structural_model::cs_ps::WetConcreteBearer::SteelPart
        );
        assert_eq!(d.time_loads[0].age_offset_days, 7.0);
        assert_eq!(d.boundary_changes[0].types.len(), 2);
        assert!(d.is_external_case(case));
        assert_eq!(d.prestress_beam_loads[0].force, 1.0e6);
        assert_eq!(d.pre_composite_sections[0].member, other);
        assert!(
            out.lines
                .iter()
                .any(|l| l.contains("CS/PS") || l.contains("施工阶段"))
        );
        assert!(model_summary(&m2).contains("cs/ps data: 1 composite"));
        // Dangling stage refused wholly; bad type/field rejected.
        let bad = parse_batch_json(&format!(
            r#"{{"commands":[{{"op":"set_cs_ps","composite_sections":[{{"name":"C","member":{member},"effective_stage":"GHOST"}}]}}]}}"#
        ))
        .unwrap();
        assert!(apply_batch(&model, &bad).is_err());
        assert!(
            parse_batch_json(
                r#"{"commands":[{"op":"set_cs_ps","boundary_changes":[{"name":"B","boundary_groups":["BG"],"types":["banana"]}]}]}"#
            )
            .is_err()
        );
        // Same-stage Time Load activation refused wholly.
        let bad = parse_batch_json(
            r#"{"commands":[{"op":"set_cs_ps","time_loads":[{"name":"TL1","group":"SG","stage":"S1","age_offset_days":7}]}]}"#,
        )
        .unwrap();
        assert!(apply_batch(&model, &bad).is_err());
        assert!(parse_batch_json(r#"{"commands":[{"op":"set_cs_ps","bogus":1}]}"#).is_err());
        assert!(
            parse_batch_json(
                r#"{"commands":[{"op":"set_cs_ps","time_loads":[{"name":"T","group":"SG","age_offset_days":1}]}]}"#
            )
            .is_err()
        );
        // CSb: bad tendon location code and non-positive P rejected
        // at parse; pre-composite/composite conflict refused wholly.
        assert!(
            parse_batch_json(
                r#"{"commands":[{"op":"set_cs_ps","tendon_locations":[{"tendon":"T1","member":1,"location":"banana"}]}]}"#
            )
            .is_err()
        );
        assert!(
            parse_batch_json(
                r#"{"commands":[{"op":"set_cs_ps","prestress_beam_loads":[{"name":"P","case":0,"member":1,"force_kn":0}]}]}"#
            )
            .is_err()
        );
        let bad = parse_batch_json(&format!(
            r#"{{"commands":[{{"op":"set_cs_ps","pre_composite_sections":[{{"name":"PC","member":{member}}}]}}]}}"#
        ))
        .unwrap();
        assert!(apply_batch(&m2, &bad).is_err());
    }

    #[test]
    fn mva_surface_lane_channels_and_query() {
        let model = structural_model::moving::mv_demo_deck();
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"surface_lane","name":"AI lane","plates":[1,2,3],"offset":1.75},
                {"op":"surface_channels","channels":[
                    {"kind":"plate_centroid","id":13,"component":3},
                    {"kind":"reaction","id":1,"component":2}]},
                {"op":"user_surface_load","name":"AI qP","q_kn_m2":5,"p_kn":200},
                {"op":"query_results","kind":"influence_surface"}
            ]}"#,
        )
        .unwrap();
        assert!(batch.has_mutations(), "preview-confirm path");
        let (m, outcome) = apply_batch(&model, &batch).unwrap();
        assert_eq!(m.moving().surface_lanes.len(), 3);
        assert_eq!(m.moving().surface_channels.len(), 2);
        assert!(
            outcome
                .lines
                .iter()
                .any(|l| l.contains("partial") || l.contains("unavailable"))
        );
        assert!(model_summary(&m).contains("surface lanes (MVa partial"));
        // Query without results says so; with results it reports
        // envelopes + unavailable counts, never zero-filled.
        let q =
            parse_batch_json(r#"{"commands":[{"op":"query_results","kind":"influence_surface"}]}"#)
                .unwrap();
        assert!(!q.has_mutations(), "auto query");
        let text = run_query_with_moving(&m, None, &[], None, None, None, &q.commands[0]);
        assert!(text.contains("No current moving-load result"), "{text}");
        let mut p = structural_model::app_state::Project::empty();
        p.load_model("deck".into(), structural_model::moving::mv_demo_deck());
        p.solve().unwrap();
        let mv = p.analysis.as_ref().unwrap().moving.as_ref().unwrap();
        let text = run_query_with_moving(
            p.model.as_ref().unwrap(),
            None,
            &[],
            None,
            None,
            Some(mv),
            &q.commands[0],
        );
        assert!(text.contains("unavailable"), "{text}");
        assert!(text.contains("surface case MV-Surface"), "{text}");
        // Bad kind / component / plate rejected.
        assert!(parse_batch_json(
            r#"{"commands":[{"op":"surface_channels","channels":[{"kind":"stress","id":1,"component":0}]}]}"#
        )
        .is_err());
        assert!(parse_batch_json(
            r#"{"commands":[{"op":"surface_channels","channels":[{"kind":"plate_centroid","id":1,"component":8}]}]}"#
        )
        .is_err());
        let bad =
            parse_batch_json(r#"{"commands":[{"op":"surface_lane","name":"x","plates":[9999]}]}"#)
                .unwrap();
        assert!(apply_batch(&model, &bad).is_err());
        assert!(system_prompt().contains("surface_lane"));
        assert!(system_prompt().contains("influence_surface"));
    }

    #[test]
    fn mvb_vehicle_class_lane_support_reaction_optimization_query() {
        let model = structural_model::moving::p7_demo_bridge();
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"vehicle_class","name":"AI class","mode":"envelope","entries":[
                    {"vehicle":"CH-CD (Class I)","factor":1},
                    {"vehicle":"CH-CL (550 kN)","factor":0.9}]},
                {"op":"lane_support","name":"AI pier","lane":"Lane 1","node":6,
                 "scope":"negative_moment","width":2,"span_ref":40,"coefficient":0.5},
                {"op":"reaction_position","name":"AI reaction","lane":"Lane 1","node":6},
                {"op":"query_moving_optimization","case":"MV-Lane","maximize":true,
                 "kind":"reaction","id":6,"component":2}
            ]}"#,
        )
        .unwrap();
        assert!(batch.has_mutations(), "preview-confirm path");
        let (m, outcome) = apply_batch(&model, &batch).unwrap();
        assert_eq!(m.moving().vehicle_classes.len(), 1);
        assert_eq!(m.moving().vehicle_classes[0].entries.len(), 2);
        assert_eq!(m.moving().lane_supports.len(), 1);
        assert_eq!(m.moving().reaction_positions.len(), 1);
        assert!(outcome.lines.iter().any(|l| l.contains("partial")));
        assert!(model_summary(&m).contains("MVb partial"));
        // Optimization query is auto-run; without results it says
        // so, with results it scans loaded-lane counts.
        let q = parse_batch_json(
            r#"{"commands":[{"op":"query_moving_optimization","case":"MV-Lane","kind":"reaction","id":6,"component":2}]}"#,
        )
        .unwrap();
        assert!(!q.has_mutations(), "auto query");
        let text = run_query_with_moving(&m, None, &[], None, None, None, &q.commands[0]);
        assert!(text.contains("No current moving-load result"), "{text}");
        let mut p = structural_model::app_state::Project::empty();
        p.load_model("bridge".into(), m.clone());
        p.solve().unwrap();
        let mv = p.analysis.as_ref().unwrap().moving.as_ref().unwrap();
        assert!(!mv.reaction_rows.is_empty());
        assert_eq!(mv.reduction_rows.len(), 2);
        let text = run_query_with_moving(
            p.model.as_ref().unwrap(),
            None,
            &[],
            None,
            None,
            Some(mv),
            &q.commands[0],
        );
        assert!(text.contains("loaded lanes 1"), "{text}");
        assert!(text.contains("partial"), "{text}");
        // Bad mode / scope / vehicle rejected.
        assert!(parse_batch_json(
            r#"{"commands":[{"op":"vehicle_class","name":"x","mode":"banana","entries":[{"vehicle":"CH-CD (Class I)"}]}]}"#
        )
        .is_err());
        assert!(parse_batch_json(
            r#"{"commands":[{"op":"lane_support","name":"x","lane":"Lane 1","node":6,"scope":"banana"}]}"#
        )
        .is_err());
        let bad = parse_batch_json(
            r#"{"commands":[{"op":"vehicle_class","name":"x","entries":[{"vehicle":"nope"}]}]}"#,
        )
        .unwrap();
        assert!(apply_batch(&model, &bad).is_err());
        for needle in [
            "vehicle_class",
            "lane_support",
            "reaction_position",
            "query_moving_optimization",
        ] {
            assert!(system_prompt().contains(needle), "{needle}");
        }
    }

    #[test]
    fn system_prompt_covers_schema_and_units() {
        let prompt = system_prompt();
        for needle in [
            "create_node",
            "query_results",
            "kN",
            "Z is up",
            "partial / unverified",
            "never invent ids",
        ] {
            assert!(prompt.contains(needle), "{needle}");
        }
        let msg = user_message(Some(&fixture_model()), true, "hello?");
        assert!(msg.contains("Model summary"));
        assert!(msg.contains("hello?"));
        assert_eq!(user_message(None, false, "hello?"), "hello?");
    }

    #[test]
    fn array_and_mirror_commands() {
        let model = fixture_model(); // members 0,1; supports on node 0,3
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"linear_array","elements":[0,1],"dx":0,"dy":0,"dz":3,"count":2},
                {"op":"mirror_selection","elements":[0],"plane":"yz","offset":3},
                {"op":"polar_array","elements":[1],"angle_deg":90,"count":1,"copy_loads":false}
            ]}"#,
        )
        .unwrap();
        assert!(batch.has_mutations());
        let (m, out) = apply_batch(&model, &batch).unwrap();
        assert!(out.changed);
        // 3 operation lines plus X3b copy-carry warning line(s).
        assert!(out.lines.len() >= 3, "{:?}", out.lines);
        // 2 + 2*2 (array) + 1 (mirror; beam 0 mirrored x:0..6 -> 6..0
        // coincides with itself, skipped) + 1 (polar) = 6 or 7.
        assert!(m.members().len() >= 6, "{}", m.members().len());
        // Strict validation: unknown plane / zero spacing / bad count.
        assert!(
            parse_batch_json(
                r#"{"commands":[{"op":"mirror_selection","elements":[0],"plane":"ab"}]}"#
            )
            .is_err()
        );
        assert!(parse_batch_json(
            r#"{"commands":[{"op":"linear_array","elements":[0],"dx":0,"dy":0,"dz":0,"count":1}]}"#
        )
        .is_err());
        assert!(
            parse_batch_json(
                r#"{"commands":[{"op":"polar_array","elements":[0],"angle_deg":90,"count":0}]}"#
            )
            .is_err()
        );
        assert!(parse_batch_json(
            r#"{"commands":[{"op":"linear_array","elements":[0],"dx":1,"dy":0,"dz":0,"count":1,"color":"red"}]}"#
        )
        .is_err());
        let prompt = system_prompt();
        for needle in ["linear_array", "polar_array", "mirror_selection"] {
            assert!(prompt.contains(needle), "{needle}");
        }
    }

    #[test]
    fn parametric_commands_move_grid_storey_copy() {
        // MODELING M3 on the storey demo (grids 1..6, storeys F1..F3).
        let model = crate::storey::storey_demo();
        let summary = model_summary(&model);
        assert!(summary.contains("grid lines"), "{summary}");
        assert!(summary.contains("F3"), "{summary}");
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"move_grid","label":"2","position_m":7.5},
                {"op":"set_storey_height","name":"F1","height_m":4.2},
                {"op":"copy_storeys","storey_id":3,"heights_m":[3.6,4.2]}
            ]}"#,
        )
        .unwrap();
        assert!(batch.has_mutations());
        let (m, out) = apply_batch(&model, &batch).unwrap();
        assert!(out.changed);
        assert_eq!(out.lines.len(), 3);
        let d = &m.loads().storey;
        assert_eq!(d.grids[1].position, 7.5);
        assert_eq!(
            m.nodes()
                .iter()
                .filter(|n| (n.x - 7.5).abs() < 1e-9)
                .count(),
            12 + 6,
            "12 driven + 6 copied above"
        );
        assert!((d.storey(1).unwrap().height - 4.2).abs() < 1e-12);
        assert_eq!(d.storeys.len(), 5);
        // Atomic rejection: unknown label / bad mode / empty heights /
        // unknown field / missing address.
        for bad in [
            r#"{"commands":[{"op":"move_grid","label":"ZZ","position_m":1}]}"#,
            r#"{"commands":[{"op":"move_grid","position_m":1}]}"#,
            r#"{"commands":[{"op":"move_grid","grid_id":2,"position_m":1,"tolerance_m":5}]}"#,
            r#"{"commands":[{"op":"set_storey_height","name":"F1","height_m":4,"mode":"all"}]}"#,
            r#"{"commands":[{"op":"set_storey_height","name":"F1","height_m":0}]}"#,
            r#"{"commands":[{"op":"copy_storeys","name":"F3","heights_m":[]}]}"#,
            r#"{"commands":[{"op":"copy_storeys","name":"F9","heights_m":[3.6]}]}"#,
            r#"{"commands":[{"op":"copy_storeys","name":"F3","heights_m":[3.6],"color":"red"}]}"#,
        ] {
            let rejected = match parse_batch_json(bad) {
                Ok(b) => apply_batch(&model, &b).is_err(),
                Err(_) => true,
            };
            assert!(rejected, "{bad}");
        }
        // floor_only mode + axis-only move.
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"move_grid","grid_id":2,"position_m":9,"move_nodes":false},
                {"op":"set_storey_height","storey_id":1,"height_m":5,"mode":"floor_only"}
            ]}"#,
        )
        .unwrap();
        let (m2, _) = apply_batch(&model, &batch).unwrap();
        assert_eq!(m2.loads().storey.grids[1].position, 9.0);
        assert_eq!(
            m2.nodes()
                .iter()
                .filter(|n| (n.x - 6.0).abs() < 1e-9)
                .count(),
            12
        );
        assert!((m2.loads().storey.storey(2).unwrap().elevation - 3.6).abs() < 1e-12);
        let prompt = system_prompt();
        for needle in ["move_grid", "set_storey_height", "copy_storeys"] {
            assert!(prompt.contains(needle), "{needle}");
        }
    }

    #[test]
    fn import_table_nodes_elements_atomic() {
        // MODELING M4b item ⑥: nodes + elements tables in one batch.
        let model = EditModel::new();
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"import_table","template":"nodes","text":"id,x,y,z\n1,0,0,0\n2,6000,0,0\n3,6000,0,3600\n4,0,0,3600\n","unit_scale":0.001},
                {"op":"import_table","template":"elements","text":"id,i,j,type\n1,1,2,beam\n2,2,3,column\n3,3,4,beam\n4,4,1,column\n"}
            ]}"#,
        )
        .unwrap();
        assert!(batch.has_mutations());
        let (m, out) = apply_batch(&model, &batch).unwrap();
        assert!(out.changed);
        assert_eq!(m.n_nodes(), 4);
        assert_eq!(m.n_members(), 4);
        assert!((m.node(NodeId(3)).unwrap().z - 3.6).abs() < 1e-12);
        assert_eq!(out.lines.len(), 2);
        // Default on_error=abort: an error row rejects the whole
        // batch atomically (the earlier valid command too).
        let bad = parse_batch_json(
            r#"{"commands":[
                {"op":"create_node","x":0,"y":0,"z":0},
                {"op":"import_table","template":"nodes","text":"id,x,y,z\n9,abc,0,0\n"}
            ]}"#,
        )
        .unwrap();
        assert!(apply_batch(&model, &bad).is_err());
        assert_eq!(model.n_nodes(), 0, "original untouched");
        // on_error=skip imports the valid rows and reports the rest.
        let skip = parse_batch_json(
            r#"{"commands":[
                {"op":"import_table","template":"nodes","on_error":"skip","text":"id,x,y,z\n1,0,0,0\n2,abc,0,0\n3,6,0,0\n"}
            ]}"#,
        )
        .unwrap();
        let (m2, out2) = apply_batch(&model, &skip).unwrap();
        assert_eq!(m2.n_nodes(), 2);
        assert!(
            out2.lines.iter().any(|l| l.contains('3')),
            "{:?}",
            out2.lines
        );
        // Strict schema: GUI-only templates / unknown fields /
        // bad unit_scale are rejected before application.
        for bad in [
            r#"{"commands":[{"op":"import_table","template":"sections","text":"name\nX\n"}]}"#,
            r#"{"commands":[{"op":"import_table","template":"nodes","text":"1,0,0,0","path":"a.dxf"}]}"#,
            r#"{"commands":[{"op":"import_table","template":"nodes","text":"1,0,0,0","unit_scale":0}]}"#,
            r#"{"commands":[{"op":"import_table","template":"nodes","text":""}]}"#,
            r#"{"commands":[{"op":"import_table","template":"nodes","text":"1,0,0,0","on_error":"ignore"}]}"#,
        ] {
            assert!(parse_batch_json(bad).is_err(), "{bad}");
        }
        assert!(system_prompt().contains("import_table"));
    }

    #[test]
    fn import_export_mgt_commands() {
        // X1b: import_mgt merge (default) / replace (explicit),
        // text only; export_mgt is an auto-run summary query.
        let model = fixture_model();
        let before = model.n_nodes();
        let mgt = "*UNIT\n   N, M, KJ, C\n*NODE\n   1, 0, 0, 0\n   2, 5, 0, 0\n*MATERIAL\n   1, STEEL, Q235, 206000000000, 0.3, 0.000012, 7850, 79000000000, 235000000\n*SECTION\n   1, VALUE, S1\n   0.01, 0.005, 0.005, 0.000001, 0.0001, 0.0001, 0.3, 0.2\n*ELEMENT\n   1, BEAM, 1, 1, 1, 2, 0, 0\n*APUS-POINT-SPRING\n   1, COMP-ONLY, 0, 0, 10000000, 0, 0, 0\n*ENDDATA\n";
        let batch = parse_batch_json(&format!(
            "{{\"commands\":[{{\"op\":\"import_mgt\",\"text\":{}}}]}}",
            serde_json::to_string(mgt).unwrap()
        ))
        .unwrap();
        assert!(batch.has_mutations());
        let (m, out) = apply_batch(&model, &batch).unwrap();
        assert_eq!(m.n_nodes(), before + 2);
        assert_eq!(m.boundary().point_springs.len(), 1);
        assert!(
            out.lines.iter().any(|l| l.contains("MGT")),
            "{:?}",
            out.lines
        );
        // Replace is explicit and discards the current model.
        let batch = parse_batch_json(&format!(
            "{{\"commands\":[{{\"op\":\"import_mgt\",\"mode\":\"replace\",\"text\":{}}}]}}",
            serde_json::to_string(mgt).unwrap()
        ))
        .unwrap();
        let (m2, _) = apply_batch(&model, &batch).unwrap();
        assert_eq!(m2.n_nodes(), 2);
        // Strict schema: no path field, no unknown mode, no empty text.
        for bad in [
            r#"{"commands":[{"op":"import_mgt","text":"*NODE","path":"a.mgt"}]}"#,
            r#"{"commands":[{"op":"import_mgt","text":"*NODE","mode":"overwrite"}]}"#,
            r#"{"commands":[{"op":"import_mgt","text":""}]}"#,
            r#"{"commands":[{"op":"export_mgt","path":"a.mgt"}]}"#,
            r#"{"commands":[{"op":"export_midas_json","path":"a.json"}]}"#,
        ] {
            assert!(parse_batch_json(bad).is_err(), "{bad}");
        }
        // export_mgt: query, summary only (no file text).
        let batch = parse_batch_json(r#"{"commands":[{"op":"export_mgt"}]}"#).unwrap();
        assert!(!batch.has_mutations());
        let answer = run_query(&model, None, &[], &batch.commands[0]);
        assert!(answer.contains("MGT"), "{answer}");
        assert!(!answer.contains("*NODE"), "{answer}");
        // export_midas_json: query, summary only (no file text),
        // partial label relayed.
        let batch = parse_batch_json(r#"{"commands":[{"op":"export_midas_json"}]}"#).unwrap();
        assert!(!batch.has_mutations());
        let answer = run_query(&model, None, &[], &batch.commands[0]);
        assert!(answer.contains("MIDAS JSON"), "{answer}");
        assert!(answer.contains("unverified"), "{answer}");
        assert!(!answer.contains("\"DBG\""), "{answer}");
        let prompt = system_prompt();
        assert!(
            prompt.contains("import_mgt")
                && prompt.contains("export_mgt")
                && prompt.contains("export_midas_json")
        );
    }

    #[test]
    fn save_load_results_commands() {
        // EXT1: preview-confirm (mutating), no path accepted, one
        // result-file operation per batch; the dry-run only records
        // the request for the GUI handler.
        let model = fixture_model();
        for (json, op) in [
            (
                r#"{"commands":[{"op":"save_results"}]}"#,
                ResultFileOp::Save,
            ),
            (
                r#"{"commands":[{"op":"load_results"}]}"#,
                ResultFileOp::Load,
            ),
        ] {
            let batch = parse_batch_json(json).unwrap();
            assert!(batch.has_mutations(), "preview-confirm: {json}");
            let (m, out) = apply_batch(&model, &batch).unwrap();
            assert_eq!(m.fingerprint(), model.fingerprint(), "model untouched");
            assert_eq!(out.result_file, Some(op));
            assert!(
                out.lines.iter().any(|l| l.contains(".aps")),
                "{:?}",
                out.lines
            );
        }
        for bad in [
            r#"{"commands":[{"op":"save_results","path":"a.aps"}]}"#,
            r#"{"commands":[{"op":"load_results","path":"a.aps"}]}"#,
        ] {
            assert!(parse_batch_json(bad).is_err(), "{bad}");
        }
        let batch =
            parse_batch_json(r#"{"commands":[{"op":"save_results"},{"op":"load_results"}]}"#)
                .unwrap();
        assert!(apply_batch(&model, &batch).is_err(), "one per batch");
        let prompt = system_prompt();
        assert!(prompt.contains("save_results") && prompt.contains("load_results"));
        // Audit #10: batch order vs run_analysis is recorded so
        // the GUI defers the result-file operation behind the
        // background analysis instead of running it first.
        let batch =
            parse_batch_json(r#"{"commands":[{"op":"run_analysis"},{"op":"save_results"}]}"#)
                .unwrap();
        let (_, out) = apply_batch(&model, &batch).unwrap();
        assert!(out.result_file_after_analysis);
        let batch =
            parse_batch_json(r#"{"commands":[{"op":"save_results"},{"op":"run_analysis"}]}"#)
                .unwrap();
        let (_, out) = apply_batch(&model, &batch).unwrap();
        assert!(!out.result_file_after_analysis);
    }

    #[test]
    fn analysis_config_and_combinations() {
        let model = fixture_model();
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"set_analysis","kind":"modal","enabled":true,"n_modes":6},
                {"op":"set_analysis","kind":"buckling","enabled":true,"n_modes":3,
                 "terms":[{"case_id":0,"factor":1.0}]},
                {"op":"set_analysis","kind":"p_delta","enabled":true,"max_iterations":10,
                 "terms":[{"case_id":0,"factor":1.0}]},
                {"op":"set_analysis","kind":"nonlinear","control":"arc_length","steps":80,
                 "target_disp_m":0.2,"pattern_case_id":0,"stage_mode":true},
                {"op":"create_combination","name":"1.35DL+1.4LL",
                 "terms":[{"case_id":0,"factor":1.35}],"ref":"combo1"},
                {"op":"modify_combination","name":"1.35DL+1.4LL","new_name":"ULS1"},
                {"op":"run_analysis","kind":"nonlinear"},
                {"op":"query_results","kind":"digest","top_n":3}
            ]}"#,
        )
        .unwrap();
        let (new_model, outcome) = apply_batch(&model, &batch).unwrap();
        assert!(outcome.changed);
        assert_eq!(outcome.run_analysis.as_deref(), Some("nonlinear"));
        // X2: pushover run is a non-mutating auto op (like static /
        // nonlinear); it runs the saved Pushover settings.
        let push =
            parse_batch_json(r#"{"commands":[{"op":"run_analysis","kind":"pushover"}]}"#).unwrap();
        assert!(!push.commands[0].is_mutating());
        let (_, push_out) = apply_batch(&model, &push).unwrap();
        assert!(!push_out.changed);
        assert_eq!(push_out.run_analysis.as_deref(), Some("pushover"));
        let a = &new_model.loads().analysis;
        assert_eq!(a.eigen.unwrap().n_modes, 6);
        assert_eq!(a.buckling.as_ref().unwrap().n_modes, 3);
        assert_eq!(a.p_delta.as_ref().unwrap().max_iterations, 10);
        let nl = &new_model.loads().nonlinear;
        assert_eq!(nl.control, 2);
        assert_eq!(nl.steps, 80);
        assert!(nl.stage_mode);
        assert_eq!(new_model.combinations().len(), 1);
        assert_eq!(new_model.combinations()[0].name, "ULS1");
        assert_eq!(new_model.combinations()[0].terms[0].factor, 1.35);
        // Summary now carries combinations + analysis config.
        let summary = model_summary(&new_model);
        assert!(summary.contains("ULS1"), "{summary}");
        assert!(summary.contains("modal on (6 modes)"), "{summary}");
        // Disable paths + delete combination + linear clears P-Δ.
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"set_analysis","kind":"modal","enabled":false},
                {"op":"set_analysis","kind":"linear","enabled":true},
                {"op":"delete_combination","name":"ULS1"}
            ]}"#,
        )
        .unwrap();
        let (m2, _) = apply_batch(&new_model, &batch).unwrap();
        assert!(m2.loads().analysis.eigen.is_none());
        assert!(m2.loads().analysis.p_delta.is_none());
        assert!(m2.combinations().is_empty());
        // Invalid: irrelevant field, unknown kind, missing terms,
        // duplicate combination, unknown case — all reject whole.
        for bad in [
            r#"{"commands":[{"op":"set_analysis","kind":"modal","steps":5}]}"#,
            r#"{"commands":[{"op":"set_analysis","kind":"harmonic"}]}"#,
            r#"{"commands":[{"op":"set_analysis","kind":"linear","enabled":false}]}"#,
            r#"{"commands":[{"op":"set_analysis","kind":"buckling","enabled":true}]}"#,
            r#"{"commands":[{"op":"set_analysis","kind":"construction_stages","enabled":true}]}"#,
            r#"{"commands":[{"op":"create_combination","name":"X","terms":[{"case_id":9,"factor":1}]}]}"#,
            r#"{"commands":[{"op":"modify_combination","name":"nope","new_name":"Y"}]}"#,
            r#"{"commands":[{"op":"run_analysis","kind":"buckle"}]}"#,
        ] {
            let batch = parse_batch_json(bad).unwrap_or_else(|_| {
                // Shape-level rejection is also a whole rejection.
                AiBatch {
                    commands: Vec::new(),
                    reply: String::new(),
                    plan: None,
                }
            });
            if !batch.commands.is_empty() {
                assert!(apply_batch(&model, &batch).is_err(), "{bad}");
            }
        }
        // Shape-level rejections:
        for bad in [
            r#"{"commands":[{"op":"set_analysis","kind":"modal","steps":5}]}"#,
            r#"{"commands":[{"op":"set_analysis","kind":"harmonic"}]}"#,
            r#"{"commands":[{"op":"create_combination","name":"X","terms":[]}]}"#,
            r#"{"commands":[{"op":"create_combination","name":"X","terms":[{"case_id":0,"factor":1,"bogus":2}]}]}"#,
        ] {
            assert!(parse_batch_json(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn nl_named_libraries_via_set_analysis() {
        let model = fixture_model();
        let member = model.members()[0].id.0;
        let json = format!(
            r#"{{"commands":[{{"op":"set_analysis","kind":"nonlinear",
                "hinge_properties":[{{"name":"H1","my_knm":50.0,"mu_knm":60.0}}],
                "hinge_assignments":[{{"member":{member},"end":0,"axis":2,"property":"H1"}}],
                "inelastic_materials":[{{"name":"M1","fck_mpa":40.0,"fy_mpa":500.0}}],
                "fibre_material_set":"M1",
                "plastic_materials":[{{"name":"P1","fy_mpa":355.0,"hardening_ratio":0.02,"member_ids":[{member}]}}]
            }}]}}"#
        );
        let batch = parse_batch_json(&json).unwrap();
        assert!(batch.commands[0].is_mutating(), "preview-confirm path");
        let (new_model, outcome) = apply_batch(&model, &batch).unwrap();
        assert!(outcome.changed);
        let nl = &new_model.loads().nonlinear;
        assert_eq!(nl.hinge_properties[0].name, "H1");
        assert_eq!(nl.assignments[0].property, "H1");
        assert_eq!(nl.hinge_mode, 1);
        assert_eq!(nl.fibre.material_set, "M1");
        assert_eq!(nl.plastic_materials[0].member_ids, vec![member]);
        assert!(
            outcome
                .lines
                .iter()
                .any(|l| l.contains("1 hinge") || l.contains("1 个铰特性")),
            "preview line names library counts: {:?}",
            outcome.lines
        );
        // Dangling property / duplicate name / dangling plastic
        // member reject the whole batch by name.
        for bad in [
            format!(
                r#"{{"commands":[{{"op":"set_analysis","kind":"nonlinear","hinge_assignments":[{{"member":{member},"property":"GHOST"}}]}}]}}"#
            ),
            r#"{"commands":[{"op":"set_analysis","kind":"nonlinear","plastic_materials":[{"name":"P1"},{"name":"P1"}]}]}"#
                .to_string(),
            r#"{"commands":[{"op":"set_analysis","kind":"nonlinear","plastic_materials":[{"name":"P1","member_ids":[999999]}]}]}"#
                .to_string(),
        ] {
            let batch = parse_batch_json(&bad).unwrap();
            assert!(apply_batch(&model, &batch).is_err(), "{bad}");
        }
        // Library fields on a non-nonlinear kind are shape-rejected.
        assert!(
            parse_batch_json(
                r#"{"commands":[{"op":"set_analysis","kind":"modal","plastic_materials":[]}]}"#
            )
            .is_err()
        );
    }

    #[test]
    fn plan_parsing_strict() {
        let batch = parse_batch_json(
            r#"{"reply":"plan","plan":{"title":"T","steps":[
                {"title":"s1","commands":[{"op":"model_summary"}]},
                {"title":"s2","commands":[{"op":"create_node","x":0,"y":0,"z":0}]}
            ]}}"#,
        )
        .unwrap();
        let plan = batch.plan.unwrap();
        assert_eq!(plan.steps.len(), 2);
        assert!(!plan.steps[0].has_mutations());
        assert!(plan.steps[1].has_mutations());
        for bad in [
            r#"{"commands":[],"plan":{"steps":[{"commands":[{"op":"model_summary"}]}]}}"#,
            r#"{"plan":{"steps":[]}}"#,
            r#"{"plan":{"steps":[{"commands":[]}]}}"#,
            r#"{"plan":{"bogus":1,"steps":[{"commands":[{"op":"model_summary"}]}]}}"#,
            r#"{"plan":{"steps":[{"bogus":1,"commands":[{"op":"model_summary"}]}]}}"#,
            r#"{"plan":{"steps":[{"commands":[{"op":"explode"}]}]}}"#,
        ] {
            assert!(parse_batch_json(bad).is_err(), "{bad}");
        }
        // Demo plan / interpretation fixtures are valid.
        assert_eq!(
            demo_plan_reply().batch.unwrap().plan.unwrap().steps.len(),
            3
        );
        assert!(demo_interpret_reply().batch.unwrap().has_mutations());
    }

    #[test]
    fn digest_and_interpretation_message() {
        let model = fixture_model();
        let mut result = FrameAnalysisResult3D {
            n_nodes: 4,
            n_members: 2,
            ..Default::default()
        };
        result.displacements = vec![0.0; 24];
        result.displacements[6 + 2] = -0.012;
        result.reactions = vec![0.0; 24];
        result.reactions[2] = 50_000.0;
        result.member_end_forces = vec![[0.0; 12], [0.0; 12]];
        result.member_end_forces[1][4] = -80_000.0; // My element 1
        let ratios = vec![
            ("steel".to_string(), "Steel design".to_string(), 0, 0.5),
            ("steel".to_string(), "Steel design".to_string(), 1, 1.25),
        ];
        let digest = result_digest(&model, Some(&result), &ratios, 5);
        assert!(digest.contains("uz = -12.000 at node 1"), "{digest}");
        assert!(digest.contains("Rz=50.00"), "{digest}");
        assert!(digest.contains("My = -80.00 at element 1"), "{digest}");
        assert!(digest.contains("NG Steel design, element 1"), "{digest}");
        assert!(digest.contains("ratio 1.250"), "{digest}");
        assert!(digest.contains("partial"), "{digest}");
        // No result / no ratios: honest, no invented numbers.
        let empty = result_digest(&model, None, &[], 5);
        assert!(empty.contains("none current"), "{empty}");
        assert!(empty.contains("no current design results"), "{empty}");
        let msg = interpretation_message(&digest, "");
        assert!(msg.contains("Result digest"));
        assert!(msg.contains("partial / unverified"));
        // Digest via query command.
        let q =
            parse_batch_json(r#"{"commands":[{"op":"query_results","kind":"digest"}]}"#).unwrap();
        assert!(run_query(&model, Some(&result), &ratios, &q.commands[0]).contains("NG"));
    }

    #[test]
    fn sse_streaming_accumulator() {
        let mut acc = SseAccumulator::default();
        assert_eq!(acc.feed_line(": keep-alive"), None);
        assert_eq!(
            acc.feed_line(r#"data: {"choices":[{"delta":{"content":"Hel"}}]}"#),
            Some("Hel".to_string())
        );
        assert_eq!(
            acc.feed_line(r#"data: {"choices":[{"delta":{"content":"lo"}}]}"#),
            Some("lo".to_string())
        );
        assert_eq!(acc.feed_line("data: [DONE]"), None);
        assert!(acc.done);
        let reply = acc.finish().unwrap();
        assert_eq!(reply.text, "Hello");
        assert!(reply.batch.is_none());
        // Streamed JSON block becomes a validated batch.
        let mut acc = SseAccumulator::default();
        acc.feed_line(
            r#"data: {"choices":[{"delta":{"content":"```json\n{\"commands\":[{\"op\":\"model_summary\"}],\"reply\":\"ok\"}\n```"}}]}"#,
        );
        let reply = acc.finish().unwrap();
        assert_eq!(reply.text, "ok");
        assert_eq!(reply.batch.unwrap().commands.len(), 1);
        // Streamed tool_calls fragments stitch together.
        let mut acc = SseAccumulator::default();
        acc.feed_line(
            r#"data: {"choices":[{"delta":{"tool_calls":[{"function":{"arguments":"{\"commands\":[{\"op\":\"run_"}}]}}]}"#,
        );
        acc.feed_line(
            r#"data: {"choices":[{"delta":{"tool_calls":[{"function":{"arguments":"analysis\"}],\"reply\":\"go\"}"}}]}}]}"#,
        );
        let reply = acc.finish().unwrap();
        assert_eq!(reply.text, "go");
        assert!(matches!(
            reply.batch.unwrap().commands[0],
            AiCommand::RunAnalysis { .. }
        ));
        // Streaming request body carries stream:true and no key.
        let prefs = AiPrefs {
            api_key: "sk-test-secret".into(),
            ..Default::default()
        };
        assert!(prefs.streaming);
        assert_eq!(prefs.max_plan_steps, 8);
        let body = chat_request_body(&prefs, &[ChatMessage::user("hi")], true, true);
        assert_eq!(body["stream"], serde_json::json!(true));
        assert!(!body.to_string().contains("sk-test-secret"));
        // Old settings JSON without the new fields → defaults.
        let old: AiPrefs = serde_json::from_str(r#"{"preset":"deepseek"}"#).unwrap();
        assert!(old.streaming);
        assert_eq!(old.max_plan_steps, 8);
        let clamped = AiPrefs {
            max_plan_steps: 99,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(clamped.max_plan_steps, MAX_PLAN_STEPS as u32);
    }

    // ── Round 3 tests ──────────────────────────────────────────────

    #[test]
    fn feedback_loop_mock_revision_no_revision_and_caps() {
        // Mock LLM fixtures: first feedback revises, second declines.
        let revised = parse_plan_revision(&demo_feedback_reply(), 8).unwrap();
        let revised = revised.expect("demo feedback revises");
        assert_eq!(revised.steps.len(), 2);
        assert!(revised.steps[0].title.contains("revised"));
        let declined = AiReply {
            text: "NO_REVISION — still right.".into(),
            batch: None,
        };
        assert!(parse_plan_revision(&declined, 8).unwrap().is_none());
        // Commands instead of a plan are rejected as a revision.
        let err = parse_plan_revision(&demo_reply(), 8).unwrap_err();
        assert!(
            err.contains("instead of a revised plan") || err.contains("修订"),
            "{err}"
        );
        // Step cap enforced on revisions.
        assert!(parse_plan_revision(&demo_feedback_reply(), 1).is_err());
        // Stop conditions.
        let mut state = FeedbackState::new(2);
        assert!(state.may_ask(1).is_ok());
        state.rounds_used = 2;
        assert_eq!(state.may_ask(1), Err(FeedbackStop::MaxRounds));
        assert_eq!(state.may_ask(0), Err(FeedbackStop::PlanDone));
        assert_eq!(
            FeedbackState::new(0).may_ask(3),
            Err(FeedbackStop::MaxRounds),
            "0 disables the loop"
        );
        // Feedback message carries digest, remaining steps, protocol.
        let msg = step_feedback_message(
            "P",
            0,
            3,
            "S1",
            "done",
            &["line".into()],
            "digest-text",
            &["S2".into(), "S3".into()],
        );
        assert!(msg.contains("digest-text") && msg.contains("NO_REVISION"));
        assert!(msg.contains("2. S2") && msg.contains("re-approve"));
    }

    #[test]
    fn stage_and_group_commands_create_validate_and_delete() {
        let model = fixture_model();
        let batch = parse_batch_json(
            r#"{"commands":[
              {"op":"create_structure_group","name":"G1","elements":[0]},
              {"op":"create_boundary_group","name":"B1","nodes":[0]},
              {"op":"create_load_group","name":"L1","case_ids":[0]},
              {"op":"create_stage","name":"CS1","duration_days":30,
               "elements_on":[{"group":"G1","age_days":7}],
               "boundaries_on":["B1"],"loads_on":["L1"],
               "extra_steps_days":[10,20]}
            ]}"#,
        )
        .unwrap();
        assert!(batch.has_mutations());
        let (m, outcome) = apply_batch(&model, &batch).unwrap();
        assert!(outcome.changed);
        let c = m.construction();
        assert_eq!(c.stages.len(), 1);
        assert_eq!(c.stages[0].name, "CS1");
        assert_eq!(c.structure_groups[0].ids, vec![0]);
        assert!(model_summary(&m).contains("CS1"));
        // Unknown group rejects the whole batch atomically.
        let bad = parse_batch_json(
            r#"{"commands":[{"op":"create_stage","name":"CS2","duration_days":10,
               "elements_on":[{"group":"nope"}]}]}"#,
        )
        .unwrap();
        assert!(apply_batch(&m, &bad).is_err());
        assert_eq!(m.construction().stages.len(), 1);
        // Duplicate stage / group names rejected.
        let dup = parse_batch_json(
            r#"{"commands":[{"op":"create_stage","name":"CS1","duration_days":1}]}"#,
        )
        .unwrap();
        assert!(apply_batch(&m, &dup).is_err());
        // Delete stage.
        let del = parse_batch_json(r#"{"commands":[{"op":"delete_stage","name":"CS1"}]}"#).unwrap();
        let (m, _) = apply_batch(&m, &del).unwrap();
        assert!(m.construction().stages.is_empty());
        assert!(apply_batch(&m, &del).is_err(), "missing stage errors");
        // Strict fields / ranges.
        assert!(
            parse_batch_json(
                r#"{"commands":[{"op":"create_stage","name":"X","duration_days":-1}]}"#
            )
            .is_err()
        );
        assert!(
            parse_batch_json(
                r#"{"commands":[{"op":"create_stage","name":"X","duration_days":1,"bogus":1}]}"#
            )
            .is_err()
        );
    }

    #[test]
    fn mesh_config_and_generation_commands() {
        let model = fixture_model();
        // set_mesh merges over current settings, outcome carries them.
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"set_mesh","target_size_m":0.25,"min_angle_deg":18}]}"#,
        )
        .unwrap();
        let (_m, outcome) = apply_batch(&model, &batch).unwrap();
        let settings = outcome.mesh_settings.expect("mesh settings");
        assert_eq!(settings.target_size, 0.25);
        assert_eq!(settings.min_angle_deg, 18.0);
        assert_eq!(settings.max_nodes, 20_000, "untouched fields keep current");
        // Area mesh between the fixture corners.
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"generate_mesh","kind":"area","corners":[0,1,2,3],
               "nx":3,"ny":2,"thickness_m":0.15}]}"#,
        )
        .unwrap();
        let (m, outcome) = apply_batch(&model, &batch).unwrap();
        assert_eq!(m.plates().plates.len(), 6);
        assert!(outcome.lines[0].contains("3×2"));
        // Free mesh of a square with a hole.
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"generate_mesh","kind":"free",
               "polygon":[[0,0],[4,0],[4,3],[0,3]],
               "holes":[[[1.5,1],[2.5,1],[2.5,2],[1.5,2]]],
               "target_size_m":1.0,"thickness_m":0.2}]}"#,
        )
        .unwrap();
        let (m, outcome) = apply_batch(&model, &batch).unwrap();
        assert!(!m.plates().plates.is_empty());
        assert!(outcome.lines[0].contains("triangle") || outcome.lines[0].contains("三角形"));
        // Box mesh.
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"generate_mesh","kind":"box","origin":[0,0,0],
               "size_m":[2,1,1],"divisions":[2,1,1]}]}"#,
        )
        .unwrap();
        let (m, _) = apply_batch(&model, &batch).unwrap();
        assert_eq!(m.solids().solids.len(), 2);
        // Irrelevant fields / bad kinds rejected strictly.
        assert!(parse_batch_json(
            r#"{"commands":[{"op":"generate_mesh","kind":"area","corners":[0,1,2,3],"polygon":[[0,0],[1,0],[1,1]]}]}"#
        )
        .is_err());
        assert!(
            parse_batch_json(r#"{"commands":[{"op":"generate_mesh","kind":"tetra"}]}"#).is_err()
        );
        assert!(parse_batch_json(r#"{"commands":[{"op":"set_mesh"}]}"#).is_err());
    }

    #[test]
    fn design_config_run_and_query_commands() {
        let mut model = fixture_model();
        let combo = model.add_load_combination("ULS1").unwrap();
        // Configure steel: combos + a coefficient by GUI key.
        let batch = parse_batch_json(&format!(
            r#"{{"commands":[{{"op":"set_design","kind":"steel",
               "combos_uls":[{}],"coefficients":{{"gamma_x_i":1.1}}}}]}}"#,
            combo.0
        ))
        .unwrap();
        let (m, outcome) = apply_batch(&model, &batch).unwrap();
        assert_eq!(m.loads().steel.combos_uls, vec![combo.0]);
        assert!((m.loads().steel.coeff.gamma_x_i - 1.1).abs() < 1e-12);
        assert!(outcome.lines[0].contains("gamma_x_i=1.1"));
        // Unknown coefficient key / combo id / irrelevant role rejected.
        let bad = parse_batch_json(
            r#"{"commands":[{"op":"set_design","kind":"steel","coefficients":{"nope":1}}]}"#,
        )
        .unwrap();
        assert!(apply_batch(&m, &bad).is_err());
        let bad = parse_batch_json(
            r#"{"commands":[{"op":"set_design","kind":"steel","combos_uls":[999]}]}"#,
        )
        .unwrap();
        assert!(apply_batch(&m, &bad).is_err());
        assert!(
            parse_batch_json(
                r#"{"commands":[{"op":"set_design","kind":"seismic","combos_sls":[0]}]}"#
            )
            .is_err()
        );
        // Reset restores code defaults.
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"set_design","kind":"steel","reset_coefficients":true}]}"#,
        )
        .unwrap();
        let (m, _) = apply_batch(&m, &batch).unwrap();
        assert_eq!(
            m.loads().steel.coeff,
            structural_model::steel_design::SteelDesignData::default().coeff
        );
        // run_design is auto-run (not mutating), query_design filters.
        let batch =
            parse_batch_json(r#"{"commands":[{"op":"run_design","kind":"concrete"}]}"#).unwrap();
        assert!(!batch.has_mutations());
        let (_m, outcome) = apply_batch(&m, &batch).unwrap();
        assert_eq!(outcome.run_design.as_deref(), Some("concrete"));
        let ratios = vec![
            ("steel".to_string(), "Steel design".to_string(), 0, 1.25),
            (
                "concrete".to_string(),
                "Concrete design".to_string(),
                1,
                0.5,
            ),
        ];
        let q = parse_batch_json(r#"{"commands":[{"op":"query_design","kind":"steel"}]}"#).unwrap();
        let text = run_query(&m, None, &ratios, &q.commands[0]);
        assert!(
            text.contains("1.250 NG") && !text.contains("0.500"),
            "{text}"
        );
        let q =
            parse_batch_json(r#"{"commands":[{"op":"query_design","kind":"timber"}]}"#).unwrap();
        let text = run_query(&m, None, &ratios, &q.commands[0]);
        assert!(text.contains("run_design"), "{text}");
        assert!(parse_batch_json(r#"{"commands":[{"op":"run_design","kind":"nope"}]}"#).is_err());
    }

    #[test]
    fn template_library_all_kinds_and_validation() {
        let model = EditModel::new();
        // Frame (wizard reuse).
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"create_template","template":"frame",
               "x_bays_m":[6,6],"storeys_m":[4,3.5]}]}"#,
        )
        .unwrap();
        let (m, outcome) = apply_batch(&model, &batch).unwrap();
        assert_eq!(m.n_nodes(), 9);
        assert!(outcome.lines[0].contains("frame") || outcome.lines[0].contains("框架"));
        // Continuous-beam bridge: 2 spans, piers.
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"create_template","template":"continuous_bridge",
               "spans_m":[30,40],"pier_height_m":8,"divisions_per_span":5}]}"#,
        )
        .unwrap();
        let (m, _) = apply_batch(&model, &batch).unwrap();
        assert_eq!(m.n_members(), 10 + 3, "deck divisions + 3 piers");
        assert_eq!(m.supports().len(), 3);
        // Truss (wizard reuse) + bent.
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"create_template","template":"truss","span_m":24,
               "height_m":3,"panels":8,"truss_kind":"pratt"}]}"#,
        )
        .unwrap();
        let (m, _) = apply_batch(&model, &batch).unwrap();
        assert!(m.n_members() > 20);
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"create_template","template":"bent","span_m":18,
               "height_m":9,"spacing_m":6,"frames":3}]}"#,
        )
        .unwrap();
        let (m, _) = apply_batch(&model, &batch).unwrap();
        assert_eq!(m.n_nodes(), 12);
        assert_eq!(m.supports().len(), 6);
        // Replace clears geometry; preview line says so.
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"create_template","template":"bent","frames":1,"replace":true}]}"#,
        )
        .unwrap();
        let (m2, outcome) = apply_batch(&m, &batch).unwrap();
        assert_eq!(m2.n_nodes(), 4);
        assert!(
            outcome.lines[0].contains("REPLACES") || outcome.lines[0].contains("替换"),
            "{}",
            outcome.lines[0]
        );
        // Irrelevant fields / ranges rejected.
        assert!(
            parse_batch_json(
                r#"{"commands":[{"op":"create_template","template":"frame","span_m":10}]}"#
            )
            .is_err()
        );
        assert!(
            parse_batch_json(
                r#"{"commands":[{"op":"create_template","template":"truss","panels":7}]}"#
            )
            .is_err()
        );
        assert!(
            parse_batch_json(
                r#"{"commands":[{"op":"create_template","template":"bent","frames":0}]}"#
            )
            .is_err()
        );
        // GUI picker command from prefs validates + applies.
        let cmd = template_command_from_prefs("frame", &TemplatePrefs::default(), false);
        let batch = AiBatch {
            commands: vec![cmd],
            reply: String::new(),
            plan: None,
        };
        let (m, _) = apply_batch(&model, &batch).unwrap();
        assert_eq!(m.n_nodes(), 16);
        // Demo template batch is valid.
        assert!(demo_template_reply().batch.is_some());
    }

    #[test]
    fn screenshot_png_base64_and_caps() {
        // Known base64 vectors.
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        // PNG structure + compression beats stored for a flat image.
        let (w, h) = (64u32, 48u32);
        let rgba = vec![200u8, 30, 30, 255].repeat((w * h) as usize);
        let png = encode_png_rgba(w, h, &rgba);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert!(png.len() < (w * h) as usize, "compressed: {}", png.len());
        // Gradient screenshot prepares within caps and downscales.
        let (w, h) = (800u32, 500u32);
        let mut rgba = Vec::new();
        for y in 0..h {
            for x in 0..w {
                rgba.extend_from_slice(&[(x % 256) as u8, (y % 256) as u8, 128, 255]);
            }
        }
        let prepared = prepare_screenshot(w, h, &rgba, 400, 1024).unwrap();
        assert!(prepared.image.width <= 400);
        assert!(prepared.image.bytes <= 1024 * 1024);
        assert_eq!(prepared.image.media_type, "image/png");
        // Tiny cap errors naming the sizes instead of sending
        // (incompressible noise so even 160 px exceeds 1 KiB).
        let mut noise = Vec::new();
        let mut seed = 0x1234_5678u32;
        for _ in 0..(w * h) {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            noise.extend_from_slice(&[
                (seed >> 24) as u8,
                (seed >> 16) as u8,
                (seed >> 8) as u8,
                255,
            ]);
        }
        let err = prepare_screenshot(w, h, &noise, 1600, 1).unwrap_err();
        assert!(err.contains("KiB"), "{err}");
        // Request body: image_url part, no key, text part kept.
        let prefs = AiPrefs::default();
        let msg = ChatMessage::user_with_image("look", prepared.image.clone());
        let body = chat_request_body(&prefs, &[msg], false, false);
        let parts = &body["messages"][0]["content"];
        assert_eq!(parts[0]["type"], "text");
        assert_eq!(parts[1]["type"], "image_url");
        assert!(
            parts[1]["image_url"]["url"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
        // Plain messages stay plain strings (rounds 1–2 byte shape).
        let body = chat_request_body(&prefs, &[ChatMessage::user("hi")], false, false);
        assert_eq!(body["messages"][0]["content"], "hi");
        // Image rejection maps to the graceful error.
        let e = map_http_status_image(
            400,
            r#"{"error":{"message":"image input not supported by this model"}}"#,
            true,
        );
        assert!(matches!(e, AiError::ImageRejected(_)));
        assert!(e.message().contains("multimodal") || e.message().contains("多模态"));
        let e = map_http_status_image(400, r#"{"error":{"message":"bad tools"}}"#, true);
        assert!(matches!(e, AiError::Http(400, _)));
    }

    #[test]
    fn round3_prefs_defaults_sanitize_and_old_json() {
        let prefs = AiPrefs::default();
        assert_eq!(prefs.max_feedback_rounds, 3);
        assert_eq!(prefs.screenshot_max_kb, 1024);
        assert_eq!(prefs.screenshot_max_dim, 1600);
        assert!(prefs.templates.is_default());
        let old: AiPrefs = serde_json::from_str(r#"{"preset":"deepseek"}"#).unwrap();
        assert_eq!(old.max_feedback_rounds, 3);
        assert!(old.templates.is_default());
        let clamped = AiPrefs {
            max_feedback_rounds: 99,
            screenshot_max_kb: 1,
            screenshot_max_dim: 99999,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(clamped.max_feedback_rounds, 10);
        assert_eq!(clamped.screenshot_max_kb, 64);
        assert_eq!(clamped.screenshot_max_dim, 4096);
        // Round-trip keeps template parameters.
        let mut prefs = AiPrefs::default();
        prefs.templates.truss_span_m = 30.0;
        let text = serde_json::to_string(&prefs).unwrap();
        let back: AiPrefs = serde_json::from_str(&text).unwrap();
        assert_eq!(back.templates.truss_span_m, 30.0);
        assert!(!text.contains("api_key"), "empty key not written: {text}");
    }

    #[test]
    fn l2_combo_to_case_and_nodal_temperature() {
        let model = fixture_model();
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"nodal_load","node":1,"fz":-50},
                {"op":"nodal_temperature","nodes":[0,1],"dt":30},
                {"op":"create_combination","name":"1.4DL","terms":[{"case_id":0,"factor":1.4}]},
                {"op":"combo_to_case","name":"1.4DL"},
                {"op":"model_summary"}
            ]}"#,
        )
        .unwrap();
        assert!(batch.has_mutations());
        let (m, outcome) = apply_batch(&model, &batch).unwrap();
        assert!(outcome.changed);
        // Solidified case exists, is active, loads scaled by 1.4.
        let case = m
            .load_cases()
            .iter()
            .find(|c| c.name == "1.4DL-case")
            .unwrap();
        assert_eq!(m.active_case(), case.id);
        let l = m.loads();
        assert!(
            l.nodal_temps
                .iter()
                .any(|t| t.case == case.id.0 && (t.dt - 42.0).abs() < 1e-9)
        );
        assert!(outcome.lines.iter().any(|s| s.contains("1.4DL-case")));
        // Delete nodal temperatures; unknown combo rejected atomically.
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"nodal_temperature","nodes":[0,1],"case_id":0,"delete":true}]}"#,
        )
        .unwrap();
        let (m2, _) = apply_batch(&m, &batch).unwrap();
        assert!(m2.loads().nodal_temps.iter().all(|t| t.case != 0));
        let bad =
            parse_batch_json(r#"{"commands":[{"op":"combo_to_case","name":"nope"}]}"#).unwrap();
        assert!(apply_batch(&m, &bad).is_err());
        let bad =
            parse_batch_json(r#"{"commands":[{"op":"nodal_temperature","nodes":[99],"dt":10}]}"#)
                .unwrap();
        assert!(apply_batch(&m, &bad).is_err());
    }

    /// Every literal passed to `tr` here has a Chinese entry.

    #[test]
    fn t1_toolbox_and_create_definitions() {
        let model = fixture_model();
        // Create section (hand + library) and material (db + user),
        // then assign the new section in the same batch by its id
        // from the summary of a first apply.
        let batch = parse_batch_json(
            r#"{"commands":[
                {"op":"create_section","name":"H300","shape":"i","h_mm":300,"b_mm":200,"tw_mm":8,"tf_mm":12},
                {"op":"create_material","name":"Q355-mat","standard":"GB 50017-2017","grade":"Q355"},
                {"op":"create_material","name":"UserMat","e_gpa":200,"nu":0.3,"density_kg_m3":7850},
                {"op":"model_summary"}
            ]}"#,
        )
        .unwrap();
        assert!(batch.has_mutations(), "preview-confirm path");
        let (m, outcome) = apply_batch(&model, &batch).unwrap();
        assert_eq!(outcome.lines.len(), 4);
        assert_eq!(m.sections().len(), 2, "fixture Value + H300");
        assert_eq!(m.materials().len(), 3, "fixture Steel + 2 new");
        assert_eq!(model.sections().len(), 1, "dry-run: original untouched");
        let summary = model_summary(&m);
        assert!(
            summary.contains("H300") && summary.contains("Q355-mat"),
            "{summary}"
        );
        // Duplicate names and bad shapes are rejected atomically.
        for bad in [
            r#"{"commands":[{"op":"create_section","name":"H300","shape":"rect","b_mm":100,"h_mm":100}]}"#,
            r#"{"commands":[{"op":"create_section","name":"X","shape":"i","h_mm":300}]}"#,
            r#"{"commands":[{"op":"create_section","name":"X","shape":"db","family":"gb_h","designation":"NOPE"}]}"#,
            r#"{"commands":[{"op":"create_material","name":"Y","standard":"GB 50017-2017","grade":"Q999"}]}"#,
            r#"{"commands":[{"op":"create_material","name":"Y"}]}"#,
            r#"{"commands":[{"op":"toolbox_check","system":"timber"}]}"#,
            r#"{"commands":[{"op":"toolbox_check","system":"steel","grade":"Q999"}]}"#,
            r#"{"commands":[{"op":"toolbox_check","system":"rc","shape":"pipe"}]}"#,
        ] {
            // Rejected either at parse (shape validation) or apply.
            if let Ok(b) = parse_batch_json(bad) {
                assert!(apply_batch(&m, &b).is_err(), "{bad}");
            }
        }
        // Library section by designation (first GB H designation).
        let des = structural_model::properties::DbFamily::GbH.designations()[0];
        let batch = parse_batch_json(&format!(
            r#"{{"commands":[{{"op":"create_section","name":"LibH","shape":"db","family":"gb_h","designation":"{des}"}}]}}"#
        ))
        .unwrap();
        let (m2, _) = apply_batch(&m, &batch).unwrap();
        assert_eq!(m2.sections().len(), 3);
        // Toolbox check is a query: no mutation, report via run_query.
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"toolbox_check","system":"steel","n_kn":-500,"mx_knm":100,"v_kn":150}]}"#,
        )
        .unwrap();
        assert!(!batch.has_mutations(), "query auto-runs");
        let (_m3, outcome) = apply_batch(&model, &batch).unwrap();
        assert_eq!(outcome.queries.len(), 1);
        assert!(!outcome.changed);
        let report = run_query(&model, None, &[], &outcome.queries[0]);
        assert!(report.contains("GB 50017"), "{report}");
        assert!(report.contains("Stability"), "{report}");
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"toolbox_check","system":"rc","m_knm":200,"v_kn":150,"mq_knm":120}]}"#,
        )
        .unwrap();
        let (_m4, outcome) = apply_batch(&model, &batch).unwrap();
        let report = run_query(&model, None, &[], &outcome.queries[0]);
        assert!(
            report.contains("GB 50010") && report.contains("Crack width"),
            "{report}"
        );
        // T2: torsion / punching / local bearing via toolbox_check.
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"toolbox_check","system":"rc","m_knm":200,"v_kn":150,"t_knm":20,"punch_fl_kn":600,"punch_asv_mm2":1000,"local_fl_kn":1500,"local_rho_v":0.01,"local_acor_mm2":180000}]}"#,
        )
        .unwrap();
        assert!(!batch.has_mutations(), "query auto-runs");
        let (_m5, outcome) = apply_batch(&model, &batch).unwrap();
        let report = run_query(&model, None, &[], &outcome.queries[0]);
        assert!(
            report.contains("Torsion")
                && report.contains("Punching shear")
                && report.contains("Local bearing"),
            "{report}"
        );
        let batch = parse_batch_json(
            r#"{"commands":[{"op":"toolbox_check","system":"steel","t_knm":5,"steel_local_f_kn":500}]}"#,
        )
        .unwrap();
        let (_m6, outcome) = apply_batch(&model, &batch).unwrap();
        let report = run_query(&model, None, &[], &outcome.queries[0]);
        assert!(
            report.contains("Steel torsion shear stress")
                && report.contains("Web local compression"),
            "{report}"
        );
        let p = system_prompt();
        assert!(
            p.contains("toolbox_check")
                && p.contains("create_section")
                && p.contains("create_material")
                && p.contains("t_knm?")
                && p.contains("punch_fl_kn?")
        );
    }

    #[test]
    fn th1a_time_function_and_dynamic_load() {
        let model = fixture_model();
        let node = model.nodes()[0].id.0;
        let batch = parse_batch_json(&format!(
            r#"{{"commands":[
                {{"op":"time_function","name":"Pulse","points":[[0,0],[0.2,1],[0.5,-0.6],[0.8,0]]}},
                {{"op":"time_function","name":"Rec","unit":"g","outside":"hold","points":[[0,0],[0.1,0.2]]}},
                {{"op":"dynamic_nodal_load","node":{node},"function":"Pulse","factor":1.5,"fx":80,"fz":-20,"my":5}}
            ]}}"#
        ))
        .unwrap();
        assert!(batch.has_mutations(), "preview-confirm path");
        let (m, outcome) = apply_batch(&model, &batch).unwrap();
        assert_eq!(outcome.lines.len(), 3, "{:?}", outcome.lines);
        let dyn_data = &m.loads().dynamic;
        assert_eq!(dyn_data.functions.len(), 2);
        assert_eq!(dyn_data.loads.len(), 1);
        let load = &dyn_data.loads[0];
        assert_eq!(load.node, node);
        assert!((load.components[0] - 80_000.0).abs() < 1e-9);
        assert!((load.components[4] - 5_000.0).abs() < 1e-9);
        assert!(
            model.loads().dynamic.functions.is_empty(),
            "dry-run untouched"
        );
        let summary = model_summary(&m);
        assert!(
            summary.contains("Pulse") && summary.contains("dynamic nodal loads"),
            "{summary}"
        );
        // Rejections: referenced delete, acceleration function as
        // load scale, unknown function, bad unit/outside, unordered
        // points, unknown field.
        for bad in [
            r#"{"commands":[{"op":"time_function","name":"Pulse","delete":true}]}"#,
            &format!(
                r#"{{"commands":[{{"op":"dynamic_nodal_load","node":{node},"function":"Rec","fx":1}}]}}"#
            ),
            &format!(
                r#"{{"commands":[{{"op":"dynamic_nodal_load","node":{node},"function":"Nope","fx":1}}]}}"#
            ),
            r#"{"commands":[{"op":"time_function","name":"X","unit":"kn","points":[[0,0]]}]}"#,
            r#"{"commands":[{"op":"time_function","name":"X","outside":"wrap","points":[[0,0]]}]}"#,
            r#"{"commands":[{"op":"time_function","name":"X","points":[[1,0],[0.5,1]]}]}"#,
            r#"{"commands":[{"op":"time_function","name":"X","points":[[0,0]],"bogus":1}]}"#,
            r#"{"commands":[{"op":"dynamic_nodal_load","id":99,"fx":1}]}"#,
        ] {
            if let Ok(b) = parse_batch_json(bad) {
                assert!(apply_batch(&m, &b).is_err(), "{bad}");
            }
        }
        // Update + disable + delete by id; then function delete works.
        let lid = load.id;
        let batch = parse_batch_json(&format!(
            r#"{{"commands":[{{"op":"dynamic_nodal_load","id":{lid},"enabled":false,"fx":10}}]}}"#
        ))
        .unwrap();
        let (m, _) = apply_batch(&m, &batch).unwrap();
        assert!(!m.loads().dynamic.loads[0].enabled);
        assert!((m.loads().dynamic.loads[0].components[0] - 10_000.0).abs() < 1e-9);
        let batch = parse_batch_json(&format!(
            r#"{{"commands":[
                {{"op":"dynamic_nodal_load","id":{lid},"delete":true}},
                {{"op":"time_function","name":"Pulse","delete":true}}
            ]}}"#
        ))
        .unwrap();
        let (m, _) = apply_batch(&m, &batch).unwrap();
        assert!(m.loads().dynamic.loads.is_empty());
        assert_eq!(m.loads().dynamic.functions.len(), 1);
        // run_analysis kind=time_history parses, is auto (no
        // mutation), and the prompt documents all three ops.
        let batch =
            parse_batch_json(r#"{"commands":[{"op":"run_analysis","kind":"time_history"}]}"#)
                .unwrap();
        assert!(!batch.has_mutations(), "run auto-runs");
        let (_m, outcome) = apply_batch(&model, &batch).unwrap();
        assert_eq!(outcome.run_analysis.as_deref(), Some("time_history"));
        assert!(
            parse_batch_json(r#"{"commands":[{"op":"run_analysis","kind":"bogus"}]}"#).is_err()
        );
        let p = system_prompt();
        assert!(
            p.contains("time_function")
                && p.contains("dynamic_nodal_load")
                && p.contains("time_history"),
            "prompt covers TH1a ops"
        );
    }

    #[test]
    fn th1b_time_varying_result_function_group() {
        let model = fixture_model();
        let node = model.nodes()[0].id.0;
        let member = model.members()[0].id.0;
        let case_name = model.load_cases()[0].name.clone();
        let batch = parse_batch_json(&format!(
            r#"{{"commands":[
                {{"op":"time_function","name":"Ramp","outside":"hold","points":[[0,0],[2,1]]}},
                {{"op":"time_varying_static_load","case":"{case_name}","function":"Ramp","factor":1.25}},
                {{"op":"result_function","name":"Ux","channel":"disp","node":{node},"dir":"dx"}},
                {{"op":"result_function","name":"BaseX","channel":"base_shear","dir":"dx"}},
                {{"op":"result_function","name":"MzCol","channel":"member_force","member":{member},"end":"j","dir":"mz"}},
                {{"op":"result_function","name":"RxBase","channel":"reaction","node":{node},"dir":"fx"}},
                {{"op":"concurrent_result_group","name":"G1","governing":"MzCol","members":["Ux","BaseX","MzCol","RxBase"]}}
            ]}}"#
        ))
        .unwrap();
        assert!(batch.has_mutations(), "preview-confirm path");
        let (m, outcome) = apply_batch(&model, &batch).unwrap();
        assert_eq!(outcome.lines.len(), 7, "{:?}", outcome.lines);
        let dyn_data = &m.loads().dynamic;
        assert_eq!(dyn_data.time_varying.len(), 1);
        assert_eq!(dyn_data.time_varying[0].factor, 1.25);
        assert_eq!(dyn_data.result_functions.len(), 4);
        // TH2a force channels carry member/end/dir.
        let mf = dyn_data.result_function_by_name("MzCol").unwrap();
        assert_eq!(mf.member, member);
        assert_eq!(mf.end, 1);
        assert_eq!(mf.dir, 5);
        assert_eq!(dyn_data.concurrent_groups.len(), 1);
        assert!(
            model.loads().dynamic.time_varying.is_empty(),
            "dry-run untouched"
        );
        let summary = model_summary(&m);
        assert!(
            summary.contains("time varying static loads")
                && summary.contains("result functions")
                && summary.contains("concurrent result groups"),
            "{summary}"
        );
        // Rejections: unknown case/function/channel/dir, governing
        // not a member, unknown member, referenced deletes, unknown
        // field.
        for bad in [
            r#"{"commands":[{"op":"time_varying_static_load","case":"NOPE","function":"Ramp"}]}"#,
            &format!(
                r#"{{"commands":[{{"op":"time_varying_static_load","case":"{case_name}","function":"Nope"}}]}}"#
            ),
            &format!(
                r#"{{"commands":[{{"op":"result_function","name":"F","channel":"moment","node":{node}}}]}}"#
            ),
            &format!(
                r#"{{"commands":[{{"op":"result_function","name":"F","node":{node},"dir":"xx"}}]}}"#
            ),
            r#"{"commands":[{"op":"result_function","name":"F"}]}"#,
            r#"{"commands":[{"op":"concurrent_result_group","name":"G2","governing":"BaseX","members":["Ux"]}]}"#,
            r#"{"commands":[{"op":"concurrent_result_group","name":"G2","governing":"Ux","members":["Ux","Nope"]}]}"#,
            r#"{"commands":[{"op":"result_function","name":"Ux","delete":true}]}"#,
            r#"{"commands":[{"op":"time_function","name":"Ramp","delete":true}]}"#,
            r#"{"commands":[{"op":"time_varying_static_load","id":99,"factor":1}]}"#,
            r#"{"commands":[{"op":"result_function","name":"F","bogus":1}]}"#,
            r#"{"commands":[{"op":"result_function","name":"F","channel":"member_force","dir":"mz"}]}"#,
            &format!(
                r#"{{"commands":[{{"op":"result_function","name":"F","channel":"member_force","member":{member},"end":"mid"}}]}}"#
            ),
        ] {
            if let Ok(b) = parse_batch_json(bad) {
                assert!(apply_batch(&m, &b).is_err(), "{bad}");
            }
        }
        // Delete group, then result function; delete TV by id,
        // then the function delete works.
        let tv_id = dyn_data.time_varying[0].id;
        let batch = parse_batch_json(&format!(
            r#"{{"commands":[
                {{"op":"concurrent_result_group","name":"G1","delete":true}},
                {{"op":"result_function","name":"Ux","delete":true}},
                {{"op":"time_varying_static_load","id":{tv_id},"delete":true}},
                {{"op":"time_function","name":"Ramp","delete":true}}
            ]}}"#
        ))
        .unwrap();
        let (m, _) = apply_batch(&m, &batch).unwrap();
        assert!(m.loads().dynamic.concurrent_groups.is_empty());
        // BaseX + TH2a MzCol/RxBase remain.
        assert_eq!(m.loads().dynamic.result_functions.len(), 3);
        assert!(m.loads().dynamic.time_varying.is_empty());
        assert!(m.loads().dynamic.functions.is_empty());
        let p = system_prompt();
        assert!(
            p.contains("time_varying_static_load")
                && p.contains("result_function")
                && p.contains("concurrent_result_group"),
            "prompt covers TH1b ops"
        );
    }

    #[test]
    fn zh_coverage() {
        let src = include_str!("ai.rs");
        let mut missing = Vec::new();
        for (i, _) in src.match_indices("tr(\"") {
            // Word boundary: skip `push_str("…")` and friends.
            if i > 0
                && (src.as_bytes()[i - 1].is_ascii_alphanumeric() || src.as_bytes()[i - 1] == b'_')
            {
                continue;
            }
            let rest = &src[i + 4..];
            // First unescaped closing quote.
            let mut end = None;
            let bytes = rest.as_bytes();
            let mut j = 0;
            while j < bytes.len() {
                if bytes[j] == b'\\' {
                    j += 2;
                    continue;
                }
                if bytes[j] == b'"' {
                    end = Some(j);
                    break;
                }
                j += 1;
            }
            let Some(end) = end else { continue };
            let lit_owned = rest[..end].replace("\\n", "\n").replace("\\\"", "\"");
            let lit = lit_owned.as_str();
            if lit.chars().any(|c| c.is_ascii_alphabetic()) && crate::i18n::zh(lit).is_none() {
                missing.push(lit_owned.clone());
            }
        }
        assert!(missing.is_empty(), "missing zh: {missing:?}");
    }
}
