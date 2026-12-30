//! Analysis round (2026-12): time-history, pushover and harmonic
//! analysis settings + runners, code auto load combinations
//! (GB 50068-2018 / ASCE 7), lateral-load generators (GB 50009 wind /
//! GB 50011 equivalent lateral force) and the HL-93 / EN 1991-2 LM1 /
//! AS 5100 vehicle library presets.
//!
//! Honest status: the integrators are verified against analytic SDOF
//! solutions and hand calculations (see structural-analysis tests).
//! Code values (combination factors, wind/seismic coefficients, vehicle
//! axle loads, hinge backbone defaults) come from secondary sources and
//! are labelled **partial / verified-secondary** in the GUI; every value
//! is GUI-editable with reset.  Nonlinear time history beyond the
//! pushover hinges, FEMA 356 hinge tables and the full wind/seismic
//! code procedures are not modelled.

use serde::{Deserialize, Serialize};
/// Rayleigh `[α, β]` from ζ anchored at two frequencies (dialog
/// read-only display, TH1a decision 9).
pub use structural_analysis::rayleigh_from_freqs;
use structural_analysis::{
    EigenOptions, ForceChannelKind, ForceChannelSpec, FrameSolver3D, HarmonicResult,
    PushoverHingeSpec, PushoverOptions, PushoverResult, ThExcitation, ThForcePattern,
    TimeHistoryOptions, TimeHistoryResult, capacity_spectrum, harmonic_response,
    harmonic_response_per_mode, modal_analysis_with, performance_point, pushover,
    time_history_direct, time_history_modal,
};

use crate::dynamic_loads::{DynamicLoadData, ResultChannel, TimeFunction, TimeFunctionUnit};
use crate::edit_model::{ComboTerm, EditModel, LoadCaseId, NodalLoadSpec, NodeId};
use crate::moving::{Vehicle, VehicleKind};
use crate::nonlinear::{NonlinearOutput, NonlinearThOutput, rayleigh_anchored, run_nonlinear_th};
use nx_i18n::trf;

// ---------------------------------------------------------------------------
// Settings (persisted in LoadsData::analysis_round)
// ---------------------------------------------------------------------------

/// Ground-motion source of the time-history dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum GroundSource {
    /// Built-in synthetic record (deterministic filtered noise).
    #[default]
    Synthetic,
    /// Imported CSV/txt acceleration record (path in the dialog).
    /// Legacy: the file is read at run time; importing it into the
    /// time-function library embeds it in the project (TH1a).
    File,
    /// Embedded ground-acceleration function from the time-function
    /// library (`ThSettings::ground_function`, TH1a).
    Library,
}

/// Time-history settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThSettings {
    /// 0 = direct Newmark, 1 = modal superposition,
    /// 2 = nonlinear direct (F4: hinges/fibre/gaps/devices).
    pub method: u8,
    /// Excitation direction 0/1/2 = X/Y/Z.
    pub dir: u8,
    pub dt: f64,
    pub duration: f64,
    pub gamma: f64,
    pub beta: f64,
    pub zeta: f64,
    /// Peak ground acceleration scale (m/s²) for the synthetic record /
    /// file scaling target when `scale_to_pga` is on.
    pub pga: f64,
    pub scale_to_pga: bool,
    pub n_modes: u32,
    pub source: GroundSource,
    pub record_path: String,
    /// Output node id (0 = highest node).
    pub out_node: u32,
    /// PP2a spectrum view: channel index into
    /// `signal::ThChannel::ALL` (default absolute acceleration).
    #[serde(default = "default_fft_channel")]
    pub fft_channel: u8,
    /// PP2a: Hann window on the FFT (default on).
    #[serde(default = "yes")]
    pub fft_hann: bool,
    /// PP2a: demean before the FFT (default on).
    #[serde(default = "yes")]
    pub fft_demean: bool,
    /// PP2a: FFT plot upper frequency (Hz); 0 = Nyquist.
    #[serde(default)]
    pub fft_f_max: f64,
    /// PP2a floor response spectrum: SDOF damping ratio.
    #[serde(default = "default_floor_zeta")]
    pub floor_zeta: f64,
    /// PP2a floor response spectrum period grid (s, log-spaced).
    #[serde(default = "default_floor_t_min")]
    pub floor_t_min: f64,
    #[serde(default = "default_floor_t_max")]
    pub floor_t_max: f64,
    #[serde(default = "default_floor_count")]
    pub floor_count: u32,
    /// TH1a: ground excitation switch (superposition with dynamic
    /// nodal loads is allowed; both off is an error, never a
    /// silent zero run).
    #[serde(default = "yes")]
    pub ground_enabled: bool,
    /// TH1a: dynamic nodal loads switch.
    #[serde(default = "yes")]
    pub dynamic_enabled: bool,
    /// TH1b: time varying static loads switch (760).
    #[serde(default = "yes")]
    pub time_varying_enabled: bool,
    /// TH1a: ground function id when `source == Library` (0 = none).
    #[serde(default)]
    pub ground_function: u32,
    /// TH1a: unit of the legacy record file (default m/s², the old
    /// implicit assumption, now explicit).
    #[serde(default = "default_record_unit")]
    pub record_unit: TimeFunctionUnit,
    /// TH1a pitfall 9: warn when a used function's shortest point
    /// spacing is below `ratio × dt` (sampling may miss the peak).
    /// GUI-editable; 0 disables the check.
    #[serde(default = "default_dt_warn_ratio")]
    pub function_dt_warn_ratio: f64,
    /// TH1a pitfall 6: warn when the total mass is below this
    /// threshold (kg).  GUI-editable; 0 disables.
    #[serde(default = "default_min_mass_warn_kg")]
    pub min_mass_warn_kg: f64,
    /// TH2a: cap on run-time-recorded force channels (member /
    /// reaction / general-link result functions).  GUI-editable
    /// with Reset; over-cap runs are refused before solving,
    /// never silently truncated.
    #[serde(default = "default_force_channel_cap")]
    pub force_channel_cap: u32,
    /// TH2a: warn when the estimated recorded-channel memory
    /// (steps × channels × 8 B) exceeds this many MiB.
    /// GUI-editable with Reset; 0 disables.
    #[serde(default = "default_force_channel_mem_warn_mb")]
    pub force_channel_mem_warn_mb: f64,
}

fn default_force_channel_cap() -> u32 {
    200
}
fn default_force_channel_mem_warn_mb() -> f64 {
    64.0
}

fn default_record_unit() -> TimeFunctionUnit {
    TimeFunctionUnit::Mps2
}
fn default_dt_warn_ratio() -> f64 {
    2.0
}
fn default_min_mass_warn_kg() -> f64 {
    1.0
}

fn yes() -> bool {
    true
}
fn default_fft_channel() -> u8 {
    3 // AccelAbs
}
fn default_floor_zeta() -> f64 {
    0.05
}
fn default_floor_t_min() -> f64 {
    0.02
}
fn default_floor_t_max() -> f64 {
    5.0
}
fn default_floor_count() -> u32 {
    100
}

impl Default for ThSettings {
    fn default() -> Self {
        Self {
            method: 0,
            dir: 0,
            dt: 0.01,
            duration: 10.0,
            gamma: 0.5,
            beta: 0.25,
            zeta: 0.05,
            pga: 2.0,
            scale_to_pga: true,
            n_modes: 12,
            source: GroundSource::Synthetic,
            record_path: String::new(),
            out_node: 0,
            fft_channel: default_fft_channel(),
            fft_hann: true,
            fft_demean: true,
            fft_f_max: 0.0,
            floor_zeta: default_floor_zeta(),
            floor_t_min: default_floor_t_min(),
            floor_t_max: default_floor_t_max(),
            floor_count: default_floor_count(),
            ground_enabled: true,
            dynamic_enabled: true,
            time_varying_enabled: true,
            ground_function: 0,
            record_unit: default_record_unit(),
            function_dt_warn_ratio: default_dt_warn_ratio(),
            min_mass_warn_kg: default_min_mass_warn_kg(),
            force_channel_cap: default_force_channel_cap(),
            force_channel_mem_warn_mb: default_force_channel_mem_warn_mb(),
        }
    }
}

/// Harmonic settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HarmonicSettings {
    pub dir: u8,
    pub f_min: f64,
    pub f_max: f64,
    pub n_freq: u32,
    pub zeta: f64,
    /// Ground acceleration amplitude (m/s²).
    pub amplitude: f64,
    pub n_modes: u32,
    pub out_node: u32,
    /// TH1a excitation: 0 = ground amplitude, 1 = dynamic nodal
    /// load amplitudes, 2 = both in phase.  Harmonic response is a
    /// steady-state amplitude sweep — time functions do not apply
    /// (the dialog says so; pitfall 11).
    #[serde(default)]
    pub excitation: u8,
}

impl Default for HarmonicSettings {
    fn default() -> Self {
        Self {
            dir: 0,
            f_min: 0.1,
            f_max: 10.0,
            n_freq: 200,
            zeta: 0.02,
            amplitude: 1.0,
            n_modes: 12,
            out_node: 0,
            excitation: 0,
        }
    }
}

/// Pushover settings.  Backbone defaults are partial (no verified
/// FEMA 356 table); every value is GUI-editable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PushoverSettings {
    /// Lateral direction 0/1 = X/Y.
    pub dir: u8,
    /// 0 = mass×height pattern, 1 = uniform pattern.
    pub pattern: u8,
    /// Gravity load case id for the preload (u32::MAX = none).
    pub gravity_case: u32,
    pub target_disp: f64,
    pub steps: u32,
    /// Yield moment M_y (kN·m).
    pub yield_moment_knm: f64,
    /// Ultimate moment M_u (kN·m); 0 = 1.1·M_y.
    pub ultimate_moment_knm: f64,
    pub theta_y: f64,
    pub theta_u: f64,
    /// Control node id (0 = highest node).
    pub control_node: u32,
    /// Demand spectrum for the performance point: Ca / Cv (ATC-40,
    /// partial defaults).
    pub demand_ca: f64,
    pub demand_cv: f64,
    /// Capacity-spectrum conversion (ATC-40 style, partial):
    /// Sd = Δ_roof / (Γ·φ_roof), Sa = V / (α·W).  GUI-editable
    /// (X2: these were hard-coded 1.3 / 0.8 and invisible in the
    /// report); defaults are the ATC-40 typical values.
    #[serde(default = "default_capacity_gamma_phi")]
    pub capacity_gamma_phi: f64,
    #[serde(default = "default_capacity_alpha")]
    pub capacity_alpha: f64,
    /// F2: run the pushover with fibre elements (section +
    /// assignment from the Nonlinear dialog settings) instead of
    /// lumped hinges, via the nonlinear solver.
    pub use_fibre: bool,
    /// X2: when the Nonlinear dialog hinge assignment is in
    /// selected-members mode, pushover hinges only at the assigned
    /// member ends/axes with the Nonlinear backbone (per-hinge My
    /// override honoured) instead of hinging every end.  Default
    /// on; turning it off restores all-ends hinging and the run
    /// warns that the assignment is being ignored.
    #[serde(default = "yes")]
    pub use_nonlinear_hinges: bool,
}

fn default_capacity_gamma_phi() -> f64 {
    1.3
}
fn default_capacity_alpha() -> f64 {
    0.8
}

impl Default for PushoverSettings {
    fn default() -> Self {
        Self {
            dir: 0,
            pattern: 0,
            gravity_case: 0,
            target_disp: 0.15,
            steps: 50,
            yield_moment_knm: 100.0,
            ultimate_moment_knm: 0.0,
            theta_y: 0.005,
            theta_u: 0.02,
            control_node: 0,
            demand_ca: 0.16,
            demand_cv: 0.24,
            capacity_gamma_phi: default_capacity_gamma_phi(),
            capacity_alpha: default_capacity_alpha(),
            use_fibre: false,
            use_nonlinear_hinges: true,
        }
    }
}

/// Load-case type for auto combinations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaseType {
    Dead,
    Live,
    Wind,
    Seismic,
    Snow,
    Other,
}

impl CaseType {
    pub const ALL: [CaseType; 6] = [
        CaseType::Dead,
        CaseType::Live,
        CaseType::Wind,
        CaseType::Seismic,
        CaseType::Snow,
        CaseType::Other,
    ];
    pub const fn label(self) -> &'static str {
        match self {
            CaseType::Dead => "Dead (D/G)",
            CaseType::Live => "Live (L/Q)",
            CaseType::Wind => "Wind (W)",
            CaseType::Seismic => "Seismic (E)",
            CaseType::Snow => "Snow (S)",
            CaseType::Other => "Other",
        }
    }
    /// Guess from the case name (DL/LL/WL/EQ…); the GUI mapping overrides.
    pub fn guess(name: &str) -> CaseType {
        let n = name.to_ascii_uppercase();
        if n.contains("EQ") || n.contains("SEIS") || n == "E" || n.contains("地震") {
            CaseType::Seismic
        } else if n.contains("WIND") || n == "WL" || n == "W" || n.contains("风") {
            CaseType::Wind
        } else if n.contains("SNOW") || n == "SL" || n.contains("雪") {
            CaseType::Snow
        } else if n.contains("LIVE") || n == "LL" || n == "L" || n.contains("活") {
            CaseType::Live
        } else if n.contains("DEAD") || n == "DL" || n == "D" || n == "G" || n.contains("恒") {
            CaseType::Dead
        } else {
            CaseType::Other
        }
    }
}

/// Auto-combination factors (GUI-editable; defaults partial /
/// verified-secondary — see module docs).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoComboSettings {
    /// 0 = GB 50068-2018, 1 = ASCE 7 LRFD, 2 = ASCE 7 ASD.
    pub code: u8,
    /// GB: γG unfavourable / favourable.
    pub gb_gamma_g: f64,
    pub gb_gamma_g_fav: f64,
    /// GB: γQ.
    pub gb_gamma_q: f64,
    /// GB: combination value coefficient ψc (live / wind / snow).
    pub gb_psi_live: f64,
    pub gb_psi_wind: f64,
    pub gb_psi_snow: f64,
    /// GB seismic combination: γG / γEh / ψ (gravity representative).
    pub gb_seis_gamma_g: f64,
    pub gb_seis_gamma_e: f64,
    pub gb_seis_psi: f64,
    /// ASCE: live-load factor in combos with W/E (0.5, or 1.0 for
    /// garages / public assembly — editable).
    pub asce_live_factor: f64,
    /// Case-type overrides `(case id, type)`.
    pub case_types: Vec<(u32, CaseType)>,
}

impl Default for AutoComboSettings {
    fn default() -> Self {
        Self {
            code: 0,
            gb_gamma_g: 1.3,
            gb_gamma_g_fav: 1.0,
            gb_gamma_q: 1.5,
            gb_psi_live: 0.7,
            gb_psi_wind: 0.6,
            gb_psi_snow: 0.7,
            gb_seis_gamma_g: 1.2,
            gb_seis_gamma_e: 1.3,
            gb_seis_psi: 0.5,
            asce_live_factor: 0.5,
            case_types: Vec::new(),
        }
    }
}

/// Lateral-load generator settings (partial defaults, all editable).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LateralSettings {
    /// 0 = GB 50009 wind, 1 = GB 50011 seismic ELF.
    pub kind: u8,
    /// Direction 0/1 = X/Y.
    pub dir: u8,
    /// Wind: basic wind pressure w0 (kN/m²).
    pub w0_knm2: f64,
    /// Wind: shape coefficient μs, gust factor βz, loaded width (m).
    pub mu_s: f64,
    pub beta_z: f64,
    pub width: f64,
    /// Wind: μz height exponent (terrain B ≈ 0.30, partial).
    pub mu_z_exp: f64,
    /// Seismic: αmax, Tg (s), damping ζ, period T1 (s; 0 = modal).
    pub alpha_max: f64,
    pub tg: f64,
    pub zeta: f64,
    pub period: f64,
    /// Seismic: equivalent-weight factor (0.85) and height exponent k.
    pub eq_factor: f64,
    pub height_exp: f64,
}

impl Default for LateralSettings {
    fn default() -> Self {
        Self {
            kind: 0,
            dir: 0,
            w0_knm2: 0.45,
            mu_s: 1.3,
            beta_z: 1.0,
            width: 12.0,
            mu_z_exp: 0.30,
            alpha_max: 0.16,
            tg: 0.40,
            zeta: 0.05,
            period: 0.0,
            eq_factor: 0.85,
            height_exp: 1.0,
        }
    }
}

/// All analysis-round settings.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AnalysisRoundData {
    pub th: ThSettings,
    pub harmonic: HarmonicSettings,
    pub pushover: PushoverSettings,
    pub auto_combo: AutoComboSettings,
    pub lateral: LateralSettings,
}

impl AnalysisRoundData {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

// ---------------------------------------------------------------------------
// Ground motion
// ---------------------------------------------------------------------------

/// Deterministic synthetic ground acceleration (m/s²): filtered noise
/// (sum of decaying sinusoids, fixed seed) scaled to `pga`, with a
/// build-up/decay envelope.  For method checking, not a design record.
pub fn synthetic_record(dt: f64, duration: f64, pga: f64) -> Vec<f64> {
    let n = ((duration / dt).round() as usize).max(2) + 1;
    // LCG phases/frequencies, fixed seed → reproducible.
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut rnd = move || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 11) as f64) / (1u64 << 53) as f64
    };
    let comps: Vec<(f64, f64, f64)> = (0..40)
        .map(|_| {
            let f = 0.3 + 9.7 * rnd();
            let amp = 1.0 / (1.0 + f);
            let phase = 2.0 * std::f64::consts::PI * rnd();
            (f, amp, phase)
        })
        .collect();
    let mut out: Vec<f64> = (0..n)
        .map(|i| {
            let t = i as f64 * dt;
            let env = (t / (0.15 * duration)).min(1.0)
                * (-((t - 0.35 * duration).max(0.0)) / (0.35 * duration)).exp();
            env * comps
                .iter()
                .map(|(f, a, p)| a * (2.0 * std::f64::consts::PI * f * t + p).sin())
                .sum::<f64>()
        })
        .collect();
    let peak = out.iter().map(|v| v.abs()).fold(0.0, f64::max);
    if peak > 0.0 {
        for v in &mut out {
            *v *= pga / peak;
        }
    }
    out
}

/// Parsed acceleration record with provenance warnings (TH1a
/// pitfall 9: non-uniform sampling is reported, never silently
/// averaged away; importing keeps the original point times).
#[derive(Debug, Clone)]
pub struct ParsedRecord {
    /// Uniform step for the legacy file run (mean spacing when the
    /// record is non-uniform — the warning says so).
    pub dt: f64,
    pub accel: Vec<f64>,
    /// `(t - t_first, accel)` points for embedding into the
    /// time-function library (original spacing preserved).
    pub points: Vec<[f64; 2]>,
    pub warnings: Vec<String>,
}

/// Parse an acceleration record: one column (accel, dt from the
/// dialog) or two columns (time, accel).  Comment lines (`#`, `;`,
/// `%`) and non-numeric headers are skipped.
pub fn parse_record_detailed(text: &str, fallback_dt: f64) -> Result<ParsedRecord, String> {
    let mut times = Vec::new();
    let mut accel = Vec::new();
    let mut skipped = 0usize;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(['#', ';', '%']) {
            continue;
        }
        let nums: Vec<f64> = line
            .split(|c: char| c == ',' || c == '\t' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f64>().ok())
            .collect();
        match nums.len() {
            0 => skipped += 1,
            1 => accel.push(nums[0]),
            _ => {
                times.push(nums[0]);
                accel.push(nums[1]);
            }
        }
    }
    if accel.len() < 2 {
        return Err(trf!(
            "acceleration record: fewer than 2 numeric samples",
            "加速度记录：数值采样少于 2 个"
        ));
    }
    if accel.iter().any(|v| !v.is_finite()) {
        return Err(trf!(
            "acceleration record: samples must be finite",
            "加速度记录：采样值必须为有限值"
        ));
    }
    let mut warnings = Vec::new();
    if skipped > 0 {
        warnings.push(trf!(
            "record: {skipped} non-numeric line(s) skipped (headers/comments)",
            "记录：已跳过 {skipped} 行非数值行（表头/注释）"
        ));
    }
    let (dt, points) = if times.len() == accel.len() && times.len() > 1 {
        for w in times.windows(2) {
            if w[1] <= w[0] {
                return Err(trf!(
                    "acceleration record: times must strictly increase ({} after {}); not sorted automatically",
                    "加速度记录：时刻必须严格递增（{} 在 {} 之后）；不会自动排序",
                    w[1],
                    w[0]
                ));
            }
        }
        let spacings: Vec<f64> = times.windows(2).map(|w| w[1] - w[0]).collect();
        let d_min = spacings.iter().copied().fold(f64::INFINITY, f64::min);
        let d_max = spacings.iter().copied().fold(0.0, f64::max);
        let mean = (times[times.len() - 1] - times[0]) / (times.len() - 1) as f64;
        if d_max > 1.01 * d_min {
            warnings.push(trf!(
                "record: non-uniform sampling (spacing {d_min:.6}..{d_max:.6} s); the file run uses the mean dt {mean:.6} s — import into the time-function library to keep the original times",
                "记录：非均匀采样（间距 {d_min:.6}..{d_max:.6} s）；文件运行时使用平均 dt {mean:.6} s——导入时间函数库可保留原始时刻"
            ));
        }
        if times[0] != 0.0 {
            warnings.push(trf!(
                "record: first time is {} s; shifted to start at 0",
                "记录：首个时刻为 {} s；已平移到 0 起始",
                times[0]
            ));
        }
        let t0 = times[0];
        (
            if mean > 0.0 { mean } else { fallback_dt },
            times
                .iter()
                .zip(&accel)
                .map(|(t, a)| [t - t0, *a])
                .collect(),
        )
    } else {
        warnings.push(trf!(
            "record: single column, dt = {fallback_dt} s assumed from the dialog",
            "记录：单列数据，dt 按对话框取 {fallback_dt} s"
        ));
        (
            fallback_dt,
            accel
                .iter()
                .enumerate()
                .map(|(i, a)| [i as f64 * fallback_dt, *a])
                .collect(),
        )
    };
    Ok(ParsedRecord {
        dt,
        accel,
        points,
        warnings,
    })
}

/// Legacy wrapper returning `(dt, accel)`.
pub fn parse_record(text: &str, fallback_dt: f64) -> Result<(f64, Vec<f64>), String> {
    let r = parse_record_detailed(text, fallback_dt)?;
    Ok((r.dt, r.accel))
}

// ---------------------------------------------------------------------------
// Runners on the edit model
// ---------------------------------------------------------------------------

fn highest_node(model: &EditModel) -> Option<usize> {
    model
        .nodes()
        .iter()
        .enumerate()
        .max_by(|a, b| {
            a.1.z
                .partial_cmp(&b.1.z)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(i, _)| i)
}

fn node_index(model: &EditModel, id: u32) -> usize {
    if id != 0 {
        if let Some(i) = model.node_index(NodeId(id)) {
            return i;
        }
    }
    highest_node(model).unwrap_or(0)
}

/// Output bundle of one analysis-round run (job payload / GUI state).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum AnalysisRoundOutput {
    TimeHistory {
        result: Box<TimeHistoryResult>,
        node: usize,
        dir: usize,
        method: u8,
    },
    Harmonic {
        result: Box<HarmonicResult>,
        node: usize,
        dir: usize,
    },
    Nonlinear {
        output: Box<NonlinearOutput>,
    },
    NonlinearTimeHistory {
        output: Box<NonlinearThOutput>,
        node: usize,
        dir: usize,
    },
    Optimize {
        proposal: Box<crate::section_optimize::OptimizeProposal>,
    },
    Pushover {
        result: Box<PushoverResult>,
        /// Capacity spectrum (Sd m, Sa g) and performance point.
        capacity: Vec<[f64; 2]>,
        demand: Vec<[f64; 2]>,
        performance: Option<[f64; 2]>,
    },
}

impl AnalysisRoundOutput {
    pub fn summary(&self) -> String {
        match self {
            AnalysisRoundOutput::TimeHistory { result, method, .. } => trf!(
                "Time history ({}): {} steps, peak |u| = {:.4} m at t = {:.2} s{}",
                "时程分析（{}）：{} 步，峰值 |u| = {:.4} m，t = {:.2} s{}",
                if *method == 0 {
                    "Newmark direct"
                } else {
                    "modal"
                },
                result.times.len(),
                result.peak_disp,
                result.peak_time,
                // X2: run warnings (e.g. Rayleigh anchoring failure)
                // ride the summary, never silent.
                if result.warnings.is_empty() {
                    String::new()
                } else {
                    format!(" — WARNING: {}", result.warnings.join("; "))
                }
            ),
            AnalysisRoundOutput::Harmonic { result, .. } => trf!(
                "Harmonic sweep: {} frequencies, resonances at {:?} Hz",
                "谐响应扫频：{} 个频率，共振频率 {:?} Hz",
                result.freqs_hz.len(),
                result
                    .resonances_hz
                    .iter()
                    .map(|f| format!("{f:.2}"))
                    .collect::<Vec<_>>()
            ),
            AnalysisRoundOutput::Nonlinear { output } => output.summary(),
            AnalysisRoundOutput::NonlinearTimeHistory { output, .. } => output.summary(),
            AnalysisRoundOutput::Optimize { proposal } => proposal.summary(),
            AnalysisRoundOutput::Pushover {
                result,
                performance,
                ..
            } => trf!(
                "Pushover: {} hinges, peak base shear {:.1} kN at {:.3} m{} (capacity spectrum Γ·φ={:.3}, α={:.3})",
                "推覆分析：{} 个铰，峰值基底剪力 {:.1} kN，位移 {:.3} m{}（能力谱 Γ·φ={:.3}，α={:.3}）",
                result.hinges.len(),
                result.peak_shear / 1000.0,
                result.final_disp,
                match performance {
                    Some(p) => format!(", performance point Sd={:.3} m Sa={:.3} g", p[0], p[1]),
                    None => String::new(),
                },
                result.capacity_gamma_phi,
                result.capacity_alpha
            ),
        }
    }
}

/// TH1a: one dynamic nodal load as a solver force pattern
/// (full 6-per-node vector in node frames; the stored components
/// are global-axis, rotated into the node frame when the node has
/// local axes) times its factor.
fn dynamic_pattern(
    model: &EditModel,
    frame: &structural_analysis::FrameModel3D,
    load: &crate::dynamic_loads::DynamicNodalLoad,
) -> Result<Vec<f64>, String> {
    let idx = model.node_index(NodeId(load.node)).ok_or_else(|| {
        trf!(
            "dynamic nodal load #{}: node {} does not exist",
            "动力节点荷载 #{}：节点 {} 不存在",
            load.id,
            load.node
        )
    })?;
    let mut comp = load.components;
    if let Some(r) = frame.node_axes(idx) {
        // local = R · global per 3-block (rows of R are the axes).
        for blk in 0..2 {
            let g = [comp[blk * 3], comp[blk * 3 + 1], comp[blk * 3 + 2]];
            for a in 0..3 {
                comp[blk * 3 + a] = r[a][0] * g[0] + r[a][1] * g[1] + r[a][2] * g[2];
            }
        }
    }
    let mut pattern = vec![0.0; frame.n_dof()];
    for c in 0..6 {
        pattern[6 * idx + c] = comp[c] * load.factor;
    }
    Ok(pattern)
}

/// TH1a pitfall 9 warnings for one used function on the run grid.
fn function_grid_warnings(f: &TimeFunction, dt: f64, ratio: f64, out: &mut Vec<String>) {
    if ratio > 0.0
        && let Some(sp) = f.min_spacing()
        && sp < ratio * dt
    {
        out.push(trf!(
            "time function '{}': shortest point spacing {sp:.6} s < {ratio:.2}×dt ({:.6} s) — the sampled peak may be missed; reduce dt or accept the sampling (no silent resampling)",
            "时间函数“{}”：最短点距 {sp:.6} s < {ratio:.2}×dt（{:.6} s）——采样可能漏掉峰值；请减小 dt 或接受该采样（不会静默重采样）",
            f.name,
            ratio * dt
        ));
    }
    let (peak, t_peak) = f.peak();
    if peak > 0.0 && dt > 0.0 {
        let frac = (t_peak / dt).fract();
        if frac > 1e-6 && frac < 1.0 - 1e-6 {
            out.push(trf!(
                "time function '{}': peak at t = {t_peak:.6} s is not on the dt = {dt:.6} s grid — sampled peak may be lower",
                "时间函数“{}”：峰值时刻 t = {t_peak:.6} s 不在 dt = {dt:.6} s 网格上——采样峰值可能偏低",
                f.name
            ));
        }
    }
}

/// TH1a pitfall 6: mass-source summary for the time-history
/// dialog (read-only) and the run warnings.  Total is the
/// member-line + nodal part (plate/solid density mass excluded,
/// labelled).
pub fn mass_source_summary(model: &EditModel) -> String {
    let ctl = model.analysis_control();
    let st = &ctl.structure;
    let total = nodal_masses(model)
        .map(|v| v.iter().sum::<f64>())
        .unwrap_or(0.0);
    let l2m: Vec<String> = ctl
        .loads_to_masses
        .iter()
        .map(|l| format!("#{}×{:.3}", l.case, l.factor))
        .collect();
    trf!(
        "Mass source: self-weight→mass {} (factor {:.3}); nodal masses {}; loads→mass {}; {} mass matrix; total ≈ {:.1} kg (member+nodal; plate/solid density excluded)",
        "质量来源：自重转质量{}（系数 {:.3}）；节点质量 {} 个；荷载转质量 {}；{}质量矩阵；总质量 ≈ {:.1} kg（杆件+节点，不含板/实体密度）",
        if st.self_weight_mass {
            trf!("on", "开")
        } else {
            trf!("off", "关")
        },
        st.self_weight_mass_factor,
        model.loads().masses.len(),
        if l2m.is_empty() {
            trf!("none", "无")
        } else {
            l2m.join(", ")
        },
        if st.consistent {
            trf!("consistent", "一致")
        } else {
            trf!("lumped", "集中")
        },
        total
    )
}

/// TH1a decision 9: Rayleigh α/β preview anchored at modes 1–2
/// (read-only dialog display).  Returns `([α, β], [f1, f2] Hz)`
/// for the given ζ; α/β scale linearly with ζ at fixed anchor
/// frequencies, so the dialog caches the frequencies per revision.
pub fn rayleigh_anchor_freqs(model: &EditModel) -> Result<[f64; 2], String> {
    let first = model
        .load_cases()
        .first()
        .ok_or_else(|| trf!("no load case", "没有荷载工况"))?
        .id;
    let frame = model
        .to_frame_model_increment_for_case(first)
        .map_err(|e| e.message())?;
    let mass = model.mass_input()?;
    let solver = FrameSolver3D::from_model(&frame).map_err(|e| format!("{e}"))?;
    let modal = modal_analysis_with(&solver, &mass, 2, EigenOptions::default())
        .map_err(|e| format!("{e}"))?;
    match modal.omega.len() {
        0 => Err(trf!(
            "no modes found (check masses)",
            "未找到振型（请检查质量定义）"
        )),
        1 => Ok([modal.omega[0], modal.omega[0]]),
        _ => Ok([modal.omega[0], modal.omega[1]]),
    }
}

/// Assembled TH1a excitation plus its summary / warnings.
struct AssembledExcitation {
    exc: ThExcitation,
    dt: f64,
    summary: String,
    warnings: Vec<String>,
    /// TH2a force channels to record during the run.
    force_channels: Vec<ForceChannelSpec>,
}

/// TH2a: map the defined force-channel result functions to
/// solver channel specs (member / node / elastic-link indices),
/// enforcing the GUI-editable cap before the run (refused, never
/// truncated) and warning on estimated channel memory.
fn force_channel_specs(
    model: &EditModel,
    n_steps: usize,
) -> Result<(Vec<ForceChannelSpec>, Vec<String>), String> {
    let s = &model.loads().analysis_round.th;
    let dyn_data = &model.loads().dynamic;
    let defined: Vec<_> = dyn_data
        .result_functions
        .iter()
        .filter(|f| f.channel.is_force())
        .collect();
    let mut warnings = Vec::new();
    if defined.len() > s.force_channel_cap as usize {
        return Err(trf!(
            "time history: {} force channels are defined but the recorded-channel cap is {} (Time History settings) — reduce the channels or raise the cap; the run was not started and no channel was silently dropped",
            "时程分析：已定义 {} 个内力通道，超过记录通道上限 {}（时程设置）——请减少通道或提高上限；本次未运行，也未静默丢弃任何通道",
            defined.len(),
            s.force_channel_cap
        ));
    }
    if s.force_channel_mem_warn_mb > 0.0 && !defined.is_empty() {
        let est_mb = n_steps as f64 * defined.len() as f64 * 8.0 / (1024.0 * 1024.0);
        if est_mb > s.force_channel_mem_warn_mb {
            warnings.push(trf!(
                "force-channel recording: {} channels × {} steps ≈ {:.1} MiB exceeds the {:.1} MiB warning threshold (Time History settings)",
                "内力通道记录：{} 个通道 × {} 步 ≈ {:.1} MiB，超过 {:.1} MiB 警告阈值（时程设置）",
                defined.len(),
                n_steps,
                est_mb,
                s.force_channel_mem_warn_mb
            ));
        }
    }
    // General-link index in the frame model link order (elastic
    // links, GL spring types, seismic devices, rigid-link
    // slaves, GL rigid types — edit_model/boundary expansion).
    let b = model.boundary();
    let gl_link_index = |gl_id: u32| -> Option<usize> {
        let gl = b.general_links.iter().find(|l| l.id == gl_id)?;
        let prop = b.general_link_property(gl.property_id)?;
        if prop.kind.spring_kind().is_some() {
            let pos = b
                .general_links
                .iter()
                .take_while(|l| l.id != gl_id)
                .filter(|l| {
                    b.general_link_property(l.property_id)
                        .is_some_and(|p| p.kind.spring_kind().is_some())
                })
                .count();
            Some(b.elastic_links.len() + pos)
        } else {
            let spring_gl = b
                .general_links
                .iter()
                .filter(|l| {
                    b.general_link_property(l.property_id)
                        .is_some_and(|p| p.kind.spring_kind().is_some())
                })
                .count();
            let rigid_slaves: usize = b.rigid_links.iter().map(|r| r.slaves.len()).sum();
            let pos = b
                .general_links
                .iter()
                .take_while(|l| l.id != gl_id)
                .filter(|l| {
                    b.general_link_property(l.property_id)
                        .is_some_and(|p| p.kind.spring_kind().is_none())
                })
                .count();
            Some(b.elastic_links.len() + spring_gl + b.seismic_devices.len() + rigid_slaves + pos)
        }
    };
    let mut specs = Vec::new();
    for f in defined {
        let kind = match f.channel {
            ResultChannel::MemberForce => {
                let member = model
                    .members()
                    .iter()
                    .position(|m| m.id.0 == f.member)
                    .ok_or_else(|| {
                        trf!(
                            "result function '{}': element {} does not exist",
                            "结果函数“{}”：单元 {} 不存在",
                            f.name,
                            f.member
                        )
                    })?;
                ForceChannelKind::Member {
                    member,
                    end: f.end as usize,
                    comp: f.dir as usize,
                }
            }
            ResultChannel::Reaction => {
                let node = model.node_index(NodeId(f.node)).ok_or_else(|| {
                    trf!(
                        "result function '{}': node {} does not exist",
                        "结果函数“{}”：节点 {} 不存在",
                        f.name,
                        f.node
                    )
                })?;
                ForceChannelKind::Reaction {
                    node,
                    comp: f.dir as usize,
                }
            }
            ResultChannel::GeneralLinkForce => {
                let link = gl_link_index(f.member).ok_or_else(|| {
                    trf!(
                        "result function '{}': general link {} does not exist",
                        "结果函数“{}”：一般连接 {} 不存在",
                        f.name,
                        f.member
                    )
                })?;
                ForceChannelKind::Link {
                    link,
                    comp: f.dir as usize,
                }
            }
            _ => unreachable!(),
        };
        specs.push(ForceChannelSpec {
            id: f.id,
            key: f.channel_key(),
            kind,
        });
    }
    Ok((specs, warnings))
}

/// Build the time-history excitation from the stored settings:
/// ground (synthetic / legacy file / embedded library function),
/// dynamic nodal loads (TH1a) and/or time varying static loads
/// (TH1b), sampled on one grid.  `record` is the legacy file
/// content read by the GUI.
fn assemble_th_excitation(
    model: &EditModel,
    frame: &structural_analysis::FrameModel3D,
    record: Option<(f64, Vec<f64>)>,
) -> Result<AssembledExcitation, String> {
    let s = &model.loads().analysis_round.th;
    let dyn_data: &DynamicLoadData = &model.loads().dynamic;
    if !s.ground_enabled && !s.dynamic_enabled && !s.time_varying_enabled {
        return Err(trf!(
            "time history: ground excitation, dynamic nodal loads and time varying static loads are all switched off — enable at least one",
            "时程分析：地面激励、动力节点荷载与时变静力荷载均已关闭——请至少启用一项"
        ));
    }
    let mut warnings = Vec::new();
    let mut summary_parts: Vec<String> = Vec::new();
    // Grid: legacy file record fixes dt / step count; everything
    // else samples on the dialog dt × duration grid.
    let file_record = if s.ground_enabled && s.source == GroundSource::File {
        match record {
            Some(r) => Some(r),
            None => {
                return Err(trf!(
                    "ground-motion file not read — check the record path, or import the record into the time-function library",
                    "地震波文件未读取——请检查记录路径，或将记录导入时间函数库"
                ));
            }
        }
    } else {
        None
    };
    let (dt, n_steps) = if let Some((rdt, accel)) = &file_record {
        (*rdt, accel.len())
    } else {
        if !(s.dt > 0.0) || !s.dt.is_finite() {
            return Err(trf!("time step dt must be > 0", "时间步 dt 必须 > 0"));
        }
        (s.dt, ((s.duration / s.dt).round() as usize).max(1) + 1)
    };
    let mut exc = ThExcitation::default();
    if s.ground_enabled {
        let mut accel = match s.source {
            GroundSource::Synthetic => synthetic_record(dt, s.duration, s.pga),
            GroundSource::File => {
                if !s.record_unit.is_acceleration() {
                    return Err(trf!(
                        "record unit is dimensionless; set the record unit to g or m/s² in the Time History dialog",
                        "记录单位为无量纲；请在时程对话框中将记录单位设为 g 或 m/s²"
                    ));
                }
                let (_, a) = file_record.clone().unwrap();
                let k = s.record_unit.to_canonical();
                a.iter().map(|v| v * k).collect()
            }
            GroundSource::Library => {
                let f = dyn_data.function(s.ground_function).ok_or_else(|| {
                    trf!(
                        "ground function #{} does not exist — pick one in the Time History dialog",
                        "地面函数 #{} 不存在——请在时程对话框中选择",
                        s.ground_function
                    )
                })?;
                if !f.unit.is_acceleration() {
                    return Err(trf!(
                        "ground function '{}' is dimensionless; ground motion needs a g or m/s² function (unit would be guessed otherwise)",
                        "地面函数“{}”为无量纲；地面运动需要 g 或 m/s² 单位的函数（否则单位只能猜测）",
                        f.name
                    ));
                }
                function_grid_warnings(f, dt, s.function_dt_warn_ratio, &mut warnings);
                summary_parts.push(trf!(
                    "ground '{}' ({}, {})",
                    "地面“{}”({}，{})",
                    f.name,
                    f.unit.token(),
                    f.outside.token()
                ));
                f.sample(dt, n_steps)
            }
        };
        if s.source == GroundSource::Synthetic {
            summary_parts.push(trf!("ground synthetic", "地面合成波"));
        } else if s.source == GroundSource::File {
            summary_parts.push(trf!(
                "ground file '{}' ({})",
                "地面文件“{}”({})",
                s.record_path,
                s.record_unit.token()
            ));
        }
        if s.scale_to_pga && s.source != GroundSource::Synthetic {
            let peak = accel.iter().map(|v| v.abs()).fold(0.0, f64::max);
            if peak > 0.0 && (peak - s.pga).abs() > 1e-12 {
                for v in &mut accel {
                    *v *= s.pga / peak;
                }
                warnings.push(trf!(
                    "ground acceleration scaled to PGA {:.4} m/s² (peak was {:.4})",
                    "地面加速度已缩放至 PGA {:.4} m/s²（原峰值 {:.4}）",
                    s.pga,
                    peak
                ));
            }
        }
        let dir = (s.dir.min(2)) as usize;
        let mut d = [0.0; 3];
        d[dir] = 1.0;
        exc.ground = Some((d, accel));
    }
    if s.dynamic_enabled {
        let mut used: Vec<String> = Vec::new();
        for load in dyn_data.enabled_loads() {
            let f = dyn_data.function(load.function).ok_or_else(|| {
                trf!(
                    "dynamic nodal load #{}: time function #{} does not exist",
                    "动力节点荷载 #{}：时间函数 #{} 不存在",
                    load.id,
                    load.function
                )
            })?;
            if !used.contains(&f.name) {
                used.push(f.name.clone());
                function_grid_warnings(f, dt, s.function_dt_warn_ratio, &mut warnings);
            }
            let pattern = dynamic_pattern(model, frame, load)?;
            // TH2b arrival: exactly zero before it (never the
            // outside=HOLD value), function shifted by it.
            exc.forces.push(ThForcePattern::new(
                pattern,
                f.sample_with_arrival(dt, n_steps, load.arrival),
            ));
        }
        if !used.is_empty() {
            summary_parts.push(trf!(
                "{} dynamic nodal load(s) on function(s) {}",
                "{} 个动力节点荷载，函数 {}",
                dyn_data.enabled_loads().count(),
                used.join(", ")
            ));
        } else if s.ground_enabled || s.time_varying_enabled {
            warnings.push(trf!(
                "dynamic nodal loads are enabled but none are defined/enabled — they do not participate in this run",
                "动力节点荷载已启用但没有定义/启用的荷载——本次不参与"
            ));
        }
    }
    // TH1b Time Varying Static Loads (760): the whole static
    // case's assembled load vector (nodal + member equivalent
    // nodal + plate/solid surface + self weight when the case
    // has it on) × factor × dimensionless function, through the
    // same multi-pattern channel.  The function is the total
    // history from the zero initial state (decision 4).
    let mut n_time_varying = 0usize;
    if s.time_varying_enabled {
        let mut used: Vec<String> = Vec::new();
        for load in dyn_data.enabled_time_varying() {
            let f = dyn_data.function(load.function).ok_or_else(|| {
                trf!(
                    "time varying static load #{}: time function #{} does not exist",
                    "时变静力荷载 #{}：时间函数 #{} 不存在",
                    load.id,
                    load.function
                )
            })?;
            if f.unit.is_acceleration() {
                return Err(trf!(
                    "time varying static load #{}: function '{}' is a ground-acceleration function; a dimensionless scale function is required",
                    "时变静力荷载 #{}：函数“{}”是地面加速度函数；需要无量纲比例函数",
                    load.id,
                    f.name
                ));
            }
            let case_def = model.load_case(LoadCaseId(load.case)).ok_or_else(|| {
                trf!(
                    "time varying static load #{}: load case #{} does not exist",
                    "时变静力荷载 #{}：荷载工况 #{} 不存在",
                    load.id,
                    load.case
                )
            })?;
            if !used.contains(&f.name) {
                used.push(f.name.clone());
                function_grid_warnings(f, dt, s.function_dt_warn_ratio, &mut warnings);
            }
            let case_frame = model
                .to_frame_model_increment_for_case(LoadCaseId(load.case))
                .map_err(|e| e.message())?;
            let solver = FrameSolver3D::from_model(&case_frame).map_err(|e| format!("{e}"))?;
            let mut pattern = solver.load_vector_node_frame();
            if pattern.len() != frame.n_dof() {
                return Err(trf!(
                    "time varying static load #{}: case '{}' load vector size {} does not match the model ({} DOF)",
                    "时变静力荷载 #{}：工况“{}”荷载向量长度 {} 与模型不一致（{} 自由度）",
                    load.id,
                    case_def.name,
                    pattern.len(),
                    frame.n_dof()
                ));
            }
            for v in &mut pattern {
                *v *= load.factor;
            }
            if pattern.iter().all(|v| *v == 0.0) {
                warnings.push(trf!(
                    "time varying static load #{}: load case '{}' has a zero assembled load vector — it excites nothing (check the case loads / self-weight switch)",
                    "时变静力荷载 #{}：荷载工况“{}”组装荷载向量为零——不产生激励（请检查工况荷载/自重开关）",
                    load.id,
                    case_def.name
                ));
            }
            // Prescribed displacements are BCs, not loads: they
            // cannot ride the force pattern — say so, never drop
            // them silently.
            let n_settle = model
                .loads()
                .settlements
                .iter()
                .filter(|x| x.case == load.case)
                .count();
            if n_settle > 0 {
                warnings.push(trf!(
                    "time varying static load #{}: load case '{}' has {} specified displacement(s) — prescribed displacements do not enter the time-varying pattern (partial)",
                    "时变静力荷载 #{}：荷载工况“{}”有 {} 个支座强制位移——强制位移不进入时变荷载 pattern（partial）",
                    load.id,
                    case_def.name,
                    n_settle
                ));
            }
            if f.value_at(0.0) != 0.0 {
                warnings.push(trf!(
                    "time varying static load #{}: function '{}' starts at {:.6} ≠ 0 — the case load is applied suddenly from the zero initial state (the function is the total history, not an increment on a balanced state)",
                    "时变静力荷载 #{}：函数“{}”初值 {:.6} ≠ 0——工况荷载将从零初值突加（函数为总历程，不是平衡态上的增量）",
                    load.id,
                    f.name,
                    f.value_at(0.0)
                ));
            }
            summary_parts.push(trf!(
                "time varying static case '{}' × {:.6} on function '{}'",
                "时变静力工况“{}”× {:.6}，函数“{}”",
                case_def.name,
                load.factor,
                f.name
            ));
            // TH2a: carry the per-member equivalent-load
            // decomposition beside the pattern (scaled by factor,
            // like the pattern) so member-force channels recover
            // the beam-load fixed-end terms truly.
            let member_equiv: Vec<[f64; 12]> = solver
                .member_equiv_loads()
                .iter()
                .map(|fe| {
                    let mut out = [0.0f64; 12];
                    for c in 0..12 {
                        out[c] = fe[c] * load.factor;
                    }
                    out
                })
                .collect();
            exc.forces.push(ThForcePattern {
                pattern,
                scale: f.sample_with_arrival(dt, n_steps, load.arrival),
                member_equiv,
                phase_deg: 0.0,
            });
            n_time_varying += 1;
        }
        if n_time_varying == 0 && (s.ground_enabled || s.dynamic_enabled) {
            warnings.push(trf!(
                "time varying static loads are enabled but none are defined/enabled — they do not participate in this run",
                "时变静力荷载已启用但没有定义/启用的荷载——本次不参与"
            ));
        }
        if n_time_varying > 0 && s.method == 2 {
            warnings.push(trf!(
                "nonlinear time history with time varying static loads: the gravity preload (Nonlinear settings) and the time-varying case load both act — if they are the same case the load is counted twice",
                "非线性时程含时变静力荷载：重力预载（非线性设置）与时变工况荷载同时作用——若为同一工况，荷载会被重复计量"
            ));
        }
    }
    if exc.ground.is_none() && exc.forces.is_empty() {
        return Err(trf!(
            "time history: no excitation — ground is off and no enabled dynamic nodal / time varying static loads are defined",
            "时程分析：无激励——地面激励已关闭，且没有定义/启用的动力节点荷载或时变静力荷载"
        ));
    }
    // Pitfall 5/8/12 caliber, always stated with the result.
    let method = match s.method {
        1 => trf!("modal superposition", "振型叠加"),
        2 => trf!("nonlinear direct", "非线性直接积分"),
        _ => trf!("direct Newmark", "直接 Newmark"),
    };
    let damping_desc = match crate::group_damping::damping_source_note(
        &model.analysis_control().group_damping,
    ) {
        Some(note) => format!(
            "{note}{}",
            if s.method == 1 {
                trf!("; per-mode ζ in modal superposition", "；振型叠加逐振型 ζ")
            } else {
                trf!(
                    "; direct/nonlinear use the equivalent Rayleigh pair anchored at the group-damping ζ1/ζ2 of modes 1-2 (partial approximation)",
                    "；直接/非线性法用等效 Rayleigh 对锚定振型 1–2 的组阻尼 ζ1/ζ2（partial 近似）"
                )
            }
        ),
        None => trf!(
            "damping ζ = {:.4} (Rayleigh anchored modes 1-2 for direct/nonlinear)",
            "阻尼 ζ = {:.4}（直接/非线性法 Rayleigh 锚定振型 1–2）",
            s.zeta
        ),
    };
    let summary = trf!(
        "excitation: {}; method {}; dt {:.6} s, {} steps; {}; zero initial state{}{}; time history is not in load combinations and does not run inside construction stages{}",
        "激励：{}；方法 {}；dt {:.6} s，共 {} 步；{}；零初值{}{}；时程不进荷载组合、不在施工阶段内运行{}",
        summary_parts.join(" + "),
        method,
        dt,
        n_steps,
        damping_desc,
        if n_time_varying > 0 {
            trf!(
                ", time varying static load function = total load history (not an increment on a balanced static state; pattern includes nodal + member equivalent nodal + plate/solid surface loads and case self weight when on)",
                "，时变静力荷载函数为总荷载历程（不是平衡静力态上的增量；pattern 含节点荷载+梁荷载等效节点力+板/实体面荷载及工况自重（开启时））"
            )
        } else {
            trf!(
                ", static load-case loads not included",
                "，静力工况荷载不参与"
            )
        },
        if s.method == 2 {
            trf!(
                " (nonlinear gravity preload per Nonlinear settings)",
                "（非线性重力预载按非线性设置）"
            )
        } else {
            String::new()
        },
        if exc.ground.is_none() {
            trf!(
                "; force excitation: ground acceleration is zero, absolute = relative acceleration, base shear includes the direct equilibrium of the applied forces",
                "；力激励：地面加速度为零，绝对加速度 = 相对加速度，基底剪力含外力直接平衡分量"
            )
        } else if !exc.forces.is_empty() {
            trf!(
                "; ground + force superposition: base shear includes the direct equilibrium of the applied forces",
                "；地面+力叠加：基底剪力含外力直接平衡分量"
            )
        } else {
            String::new()
        }
    );
    // Pitfall 6: small / zero total mass warning (solver hard-
    // errors on exactly zero mass in most paths).
    if s.min_mass_warn_kg > 0.0 {
        let total = nodal_masses(model)
            .map(|v| v.iter().sum::<f64>())
            .unwrap_or(0.0);
        if total < s.min_mass_warn_kg {
            warnings.push(trf!(
                "total mass ≈ {total:.3} kg is below the warning threshold {:.3} kg — check the mass source ({})",
                "总质量 ≈ {total:.3} kg 低于警告阈值 {:.3} kg——请检查质量来源（{}）",
                s.min_mass_warn_kg,
                mass_source_summary(model)
            ));
        }
    }
    // TH2a force channels (cap enforced here, before any solve).
    let (force_channels, channel_warnings) = force_channel_specs(model, n_steps)?;
    warnings.extend(channel_warnings);
    let summary = if force_channels.is_empty() {
        summary
    } else {
        format!(
            "{summary}{}",
            trf!(
                "; {} force channel(s) recorded at run time (member local N/Vy/Vz/T/My/Mz at i/j end; reaction global, dynamic-equilibrium R = K*u + C*v + M*a_abs - f_ext reconciling with base shear; general-link local; channels defined or re-pointed after the run need a rerun; plate/solid internal-force histories not recorded, partial{})",
                "；{} 个内力通道于运行期记录（构件局部 N/Vy/Vz/T/My/Mz 于 i/j 端；反力为整体坐标动力平衡口径 R = K*u + C*v + M*a_abs - f_ext，可与基底剪力对账；一般连接为连接局部轴；运行后新增/改指通道需重跑；板/实体内力时程未记录，partial{}）",
                force_channels.len(),
                if s.method == 2 {
                    trf!(
                        "; nonlinear channels record the true hinge/fibre internal-force state at stored samples, general-link channels unavailable (links outside the nonlinear tangent), gravity-preload member-load fixed-end terms not carried (partial)",
                        "；非线性通道在存储样本记录铰/纤维真内力状态，一般连接通道不可用（连接不在非线性切线内），重力预载的梁荷载固端项未携带（partial）"
                    )
                } else {
                    String::new()
                }
            )
        )
    };
    Ok(AssembledExcitation {
        exc,
        dt,
        summary,
        warnings,
        force_channels,
    })
}

/// GD: per-mode group-damping ratios for the first `n_modes`
/// modes, or `None` when group damping is disabled.  Returns
/// (zeta per mode, omega per mode, warnings).
fn gd_modal_zeta(
    model: &EditModel,
    frame: &structural_analysis::FrameModel3D,
    mass: &structural_analysis::MassInput,
    n_modes: usize,
) -> Result<Option<(Vec<f64>, Vec<f64>, Vec<String>)>, String> {
    if !model.analysis_control().group_damping.enabled {
        return Ok(None);
    }
    let solver = FrameSolver3D::from_model(frame).map_err(|e| format!("{e}"))?;
    let modal = modal_analysis_with(&solver, mass, n_modes.max(1), EigenOptions::default())
        .map_err(|e| trf!("group damping modal analysis: {e}", "组阻尼模态分析：{e}"))?;
    let gd = crate::group_damping::modal_group_damping(model, &modal, mass)?;
    Ok(gd.map(|gd| (gd.zeta, modal.omega.clone(), gd.warnings)))
}

/// GD equivalent Rayleigh pair from the first two modal ratios
/// (direct / nonlinear time history, partial approximation).
fn gd_equivalent_rayleigh(zeta: &[f64], omega: &[f64]) -> [f64; 2] {
    match (zeta.first(), omega.first(), zeta.get(1), omega.get(1)) {
        (Some(&z1), Some(&w1), Some(&z2), Some(&w2)) => {
            crate::group_damping::equivalent_rayleigh(z1, w1, z2, w2)
        }
        (Some(&z1), Some(&w1), _, _) => crate::group_damping::equivalent_rayleigh(z1, w1, z1, w1),
        _ => [0.0, 0.0],
    }
}

/// Run the time-history analysis from the stored settings.  `record`
/// is the legacy ground-motion file content (the GUI reads the
/// file; the runner stays IO-free).  TH1a: ground and dynamic
/// nodal loads superpose; the excitation summary and warnings ride
/// the result (CSV header included).
pub fn run_time_history(
    model: &EditModel,
    record: Option<(f64, Vec<f64>)>,
) -> Result<AnalysisRoundOutput, String> {
    // CSb Boundary Change: a time-history assignment governs
    // (boundary-changed clone; load-case assignments are not
    // composed on top).  Without one the original model — and
    // its first case's assignment / PostCS baseline — applies
    // as before.
    let (bc_model, bc_plan) = model.boundary_change_analysis_model("time_history")?;
    let bc_warnings = bc_plan.warnings.clone();
    let model = bc_model.as_ref().unwrap_or(model);
    let s = model.loads().analysis_round.th.clone();
    let first = model
        .load_cases()
        .first()
        .ok_or_else(|| trf!("no load case", "没有荷载工况"))?
        .id;
    let frame = model
        .to_frame_model_increment_for_case(first)
        .map_err(|e| e.message())?;
    let mass = model.mass_input()?;
    let assembled = assemble_th_excitation(model, &frame, record)?;
    let dir = (s.dir.min(2)) as usize;
    if s.method == 2 {
        // GD: equivalent Rayleigh pair replaces the uniform-ζ
        // anchoring (mutual exclusion).
        let gd = gd_modal_zeta(model, &frame, &mass, 2)?;
        let rayleigh_override = gd
            .as_ref()
            .map(|(zeta, omega, _)| gd_equivalent_rayleigh(zeta, omega));
        let mut output = run_nonlinear_th(
            model,
            assembled.dt,
            assembled.exc,
            s.gamma,
            s.beta,
            s.zeta,
            assembled.force_channels,
            rayleigh_override,
        )?;
        if let Some((_, _, gd_warnings)) = &gd {
            for w in gd_warnings {
                if !output.warnings.contains(w) {
                    output.warnings.push(w.clone());
                }
            }
        }
        for w in &bc_warnings {
            if !output.warnings.contains(w) {
                output.warnings.push(w.clone());
            }
        }
        if let Some(w) = model
            .loads()
            .initial_forces
            .not_followed_warning("time history", "时程分析")
        {
            output.warnings.push(w);
        }
        output.warnings.insert(0, assembled.summary);
        for w in assembled.warnings {
            if !output.warnings.contains(&w) {
                output.warnings.push(w);
            }
        }
        return Ok(AnalysisRoundOutput::NonlinearTimeHistory {
            output: Box::new(output),
            node: node_index(model, s.out_node),
            dir,
        });
    }
    // Rayleigh anchored at modes 1 and 2 (direct method); anchoring
    // failure warns explicitly instead of silently using zero
    // damping (X2).  Modal superposition applies ζ per mode and
    // does not use these coefficients, so it does not warn.
    let solver = FrameSolver3D::from_model(&frame).map_err(|e| format!("{e}"))?;
    // GD: group damping replaces uniform ζ / Rayleigh (mutual
    // exclusion).  Modal superposition takes per-mode ratios;
    // direct integration takes the equivalent Rayleigh pair
    // anchored at ζ1/ζ2 (partial approximation, summary-stated).
    let gd = gd_modal_zeta(model, &frame, &mass, s.n_modes as usize)?;
    let (rayleigh, rayleigh_warning, zeta_per_mode) = match &gd {
        Some((zeta, omega, _)) => (gd_equivalent_rayleigh(zeta, omega), None, zeta.clone()),
        None => {
            let (r, w) = rayleigh_anchored(&solver, &mass, s.zeta);
            (r, w, Vec::new())
        }
    };
    let opts = TimeHistoryOptions {
        dt: assembled.dt,
        gamma: s.gamma,
        beta: s.beta,
        rayleigh,
        zeta: s.zeta,
        zeta_per_mode,
        force_channels: assembled.force_channels.clone(),
        // X4a: modal-truncation warning threshold (GUI setting
        // in Eigenvalue Analysis Control; 0 = off).
        modal_mass_ratio_warn: model.analysis_control().modal_mass_ratio_warn_threshold,
        ..Default::default()
    };
    let mut result = if s.method == 0 {
        time_history_direct(&frame, &mass, &assembled.exc, &opts)
    } else {
        time_history_modal(&frame, &mass, &assembled.exc, s.n_modes as usize, &opts)
    }
    .map_err(|e| format!("{e}"))?;
    result.summary = assembled.summary;
    result.warnings.extend(bc_warnings.iter().cloned());
    result.warnings.extend(assembled.warnings);
    if let Some(w) = model
        .loads()
        .initial_forces
        .not_followed_warning("time history", "时程分析")
    {
        result.warnings.push(w);
    }
    if s.method == 0
        && let Some(w) = rayleigh_warning
    {
        result.warnings.push(w);
    }
    if let Some((_, _, gd_warnings)) = &gd {
        result.warnings.extend(gd_warnings.iter().cloned());
    }
    Ok(AnalysisRoundOutput::TimeHistory {
        node: node_index(model, s.out_node),
        dir,
        method: s.method,
        result: Box::new(result),
    })
}

/// Run the harmonic sweep from the stored settings.  TH1a: the
/// excitation may be the ground-acceleration amplitude, the dynamic
/// nodal load amplitudes, or both in phase.  This is a
/// steady-state amplitude sweep — time functions do not apply
/// (pitfall 11, labelled in the dialog and the CSV header).
pub fn run_harmonic(model: &EditModel) -> Result<AnalysisRoundOutput, String> {
    let s = model.loads().analysis_round.harmonic.clone();
    if s.excitation > 2 {
        return Err(trf!(
            "harmonic excitation {} is invalid (0 ground / 1 dynamic loads / 2 both)",
            "谐响应激励 {} 无效（0 地面 / 1 动力荷载 / 2 两者）",
            s.excitation
        ));
    }
    let first = model
        .load_cases()
        .first()
        .ok_or_else(|| trf!("no load case", "没有荷载工况"))?
        .id;
    let frame = model
        .to_frame_model_increment_for_case(first)
        .map_err(|e| e.message())?;
    let mass = model.mass_input()?;
    let dir = (s.dir.min(2)) as usize;
    let mut exc = ThExcitation::default();
    if s.excitation != 1 {
        let mut d = [0.0; 3];
        d[dir] = 1.0;
        exc.ground = Some((d, vec![s.amplitude]));
    }
    if s.excitation != 0 {
        for load in model.loads().dynamic.enabled_loads() {
            let pattern = dynamic_pattern(model, &frame, load)?;
            // Amplitude only: scale 1, the time function is NOT
            // applied in a harmonic sweep.  TH2b phase rides as
            // the complex factor e^{iφ} (ground phase 0).
            let mut fp = ThForcePattern::new(pattern, vec![1.0]);
            fp.phase_deg = load.phase_deg;
            exc.forces.push(fp);
        }
        if exc.forces.is_empty() && exc.ground.is_none() {
            return Err(trf!(
                "harmonic: dynamic nodal load excitation selected but no enabled dynamic nodal loads are defined",
                "谐响应：已选择动力节点荷载激励，但没有定义/启用的动力节点荷载"
            ));
        }
    }
    let n = s.n_freq.max(2) as usize;
    let freqs: Vec<f64> = (0..n)
        .map(|i| s.f_min + (s.f_max - s.f_min) * i as f64 / (n - 1) as f64)
        .collect();
    // GD: per-mode group-damping ratios replace the uniform
    // harmonic ζ (mutual exclusion).  A zero modal ratio is
    // floored for the sweep and stated, never silent.
    let gd = gd_modal_zeta(model, &frame, &mass, s.n_modes as usize)?;
    let mut gd_note = String::new();
    let mut result = match &gd {
        Some((zeta, _, gd_warnings)) => {
            let floored: Vec<f64> = zeta.iter().map(|z| z.max(1e-6)).collect();
            gd_note = format!(
                "; {}{}",
                crate::group_damping::damping_source_note(&model.analysis_control().group_damping,)
                    .unwrap_or_default(),
                if floored.iter().zip(zeta).any(|(f, z)| f != z) {
                    trf!(
                        "; zero modal ratio floored to 1e-6 for the sweep",
                        "；零振型阻尼比在扫频中钳制为 1e-6"
                    )
                } else {
                    String::new()
                }
            );
            if !gd_warnings.is_empty() {
                gd_note.push_str(&format!("; {}", gd_warnings.join("; ")));
            }
            harmonic_response_per_mode(&frame, &mass, &exc, &freqs, s.n_modes as usize, &floored)
        }
        None => harmonic_response(&frame, &mass, &exc, &freqs, s.n_modes as usize, s.zeta),
    }
    .map_err(|e| format!("{e}"))?;
    result.summary = trf!(
        "harmonic excitation: {} (steady-state amplitude sweep; time functions do not apply{})",
        "谐响应激励：{}（稳态幅值扫频；时间函数不参与{}）",
        match s.excitation {
            1 => trf!("dynamic nodal load amplitudes", "动力节点荷载幅值"),
            2 => trf!(
                "ground amplitude (phase 0) + dynamic nodal load amplitudes with per-load phase",
                "地面幅值（相位 0）+ 带逐荷载相位的动力节点荷载幅值"
            ),
            _ => trf!("ground acceleration amplitude", "地面加速度幅值"),
        },
        if s.excitation == 0 {
            String::new()
        } else {
            trf!("; load factor and components only", "；仅幅值系数与分量")
        }
    );
    result.summary.push_str(&gd_note);
    if s.excitation != 0 {
        result.summary.push_str(&trf!(
            "; dynamic-load phase in degrees, positive = load leads the ground reference (phase 0), complex factor e^{{iφ}}",
            "；动力荷载相位单位为度，正值 = 荷载超前地面参考（相位 0），复因子 e^{{iφ}}"
        ));
        // TH2b: arrival is a time-history concept — warn, never
        // silently drop it in the sweep.
        let n_arr = model
            .loads()
            .dynamic
            .enabled_loads()
            .filter(|l| l.arrival > 0.0)
            .count();
        if n_arr > 0 {
            result.summary.push_str(&trf!(
                "; WARNING: {} dynamic nodal load(s) have an arrival time — arrival does not participate in the harmonic sweep (time history only)",
                "；警告：{} 个动力节点荷载设有到达时间——到达时间不参与谐响应扫频（仅时程）",
                n_arr
            ));
        }
    }
    // TH1b: time varying static loads have no harmonic amplitude
    // entry — never ignore them silently.
    // IFa: harmonic sweep uses linear stiffness; stress
    // stiffening is not followed — label it.
    if let Some(w) = model
        .loads()
        .initial_forces
        .not_followed_warning("harmonic analysis", "谐响应分析")
    {
        result.summary.push_str("; ");
        result.summary.push_str(&w);
    }
    let n_tv = model.loads().dynamic.enabled_time_varying().count();
    if n_tv > 0 {
        result.summary.push_str(&trf!(
            "; {} enabled time varying static load(s) do not participate in the harmonic sweep (partial)",
            "；{} 个启用的时变静力荷载不参与谐响应扫频（partial）",
            n_tv
        ));
    }
    Ok(AnalysisRoundOutput::Harmonic {
        node: node_index(model, s.out_node),
        dir,
        result: Box::new(result),
    })
}

/// Nodal mass per node (kg) from the mass input (line masses lumped half
/// to each end + nodal masses), for patterns and lateral generators.
pub fn nodal_masses(model: &EditModel) -> Result<Vec<f64>, String> {
    let mass = model.mass_input()?;
    let mut out = vec![0.0; model.n_nodes()];
    for (mi, m) in model.members().iter().enumerate() {
        let mbar = mass.member_line_mass.get(mi).copied().unwrap_or(0.0);
        if mbar == 0.0 {
            continue;
        }
        let len = model.member_length(m.id).unwrap_or(0.0);
        if let (Some(i), Some(j)) = (model.node_index(m.node_i), model.node_index(m.node_j)) {
            out[i] += 0.5 * mbar * len;
            out[j] += 0.5 * mbar * len;
        }
    }
    for &(node, v) in &mass.nodal {
        if node < out.len() {
            out[node] += v[0].max(v[1]).max(v[2]);
        }
    }
    Ok(out)
}

/// Run the pushover analysis from the stored settings.
/// W1 Perform Pushover Analysis (Select): pushover with hinges
/// only at the selected members' ends (both bending axes, Nonlinear
/// backbone), on a clone — the stored settings are untouched.
/// Partial: Civil (Select) semantics unverified; fibre pushover is
/// not used for this entry.
pub fn run_pushover_selected(
    model: &EditModel,
    member_ids: &[u32],
) -> Result<AnalysisRoundOutput, String> {
    if member_ids.is_empty() {
        return Err(trf!(
            "Pushover (Select): no members selected — select members first, or use Perform Pushover Analysis (All)",
            "推覆（选定）：未选择单元——请先选择单元，或使用推覆分析（全部）"
        ));
    }
    let mut m = model.clone();
    m.edit_loads(|l| {
        l.analysis_round.pushover.use_fibre = false;
        l.analysis_round.pushover.use_nonlinear_hinges = true;
        l.nonlinear.hinge_mode = 1;
        l.nonlinear.assignments = member_ids
            .iter()
            .flat_map(|id| {
                (0..2).flat_map(move |end| {
                    (1..=2).map(move |axis| crate::nonlinear::HingeAssignDef {
                        member_id: *id,
                        end,
                        axis,
                        my_knm: 0.0,
                        property: String::new(),
                    })
                })
            })
            .collect();
    })
    .map_err(|e| e.message())?;
    run_pushover(&m)
}

/// Registry 244: the background pushover path steps uniformly and
/// ignores an enabled Pushover Increment Function (only the X2
/// dialog's synchronous repeated sub-run applies it) — named in
/// the run result, never silent.  Wiring it into the background
/// job would change its stepping contract, so warning is the
/// chosen disposition.
fn pushover_increment_warning(model: &EditModel) -> Option<String> {
    model.loads().pushover_increment.enabled.then(|| {
        trf!(
            "Pushover Increment Functions are enabled but this background pushover run ignores them (uniform stepping, partial) — use the Pushover Increment Functions dialog's synchronous run to apply the function",
            "Pushover 增量函数已启用，但本次后台推覆运行忽略它（均匀步进，partial）——请用 Pushover 增量函数对话框的同步运行施加该函数"
        )
    })
}

pub fn run_pushover(model: &EditModel) -> Result<AnalysisRoundOutput, String> {
    // CSb Boundary Change: a pushover assignment governs
    // (boundary-changed clone; load-case assignments are not
    // composed on top).  Without one the original model — and
    // its first / gravity case's assignment / PostCS baseline —
    // applies as before.
    let (bc_model, bc_plan) = model.boundary_change_analysis_model("pushover")?;
    let bc_warnings = bc_plan.warnings.clone();
    let model = bc_model.as_ref().unwrap_or(model);
    let s = model.loads().analysis_round.pushover.clone();
    if !(s.capacity_gamma_phi > 0.0) || !(s.capacity_alpha > 0.0) {
        return Err(trf!(
            "capacity-spectrum coefficients must be > 0 (Γ·φ = {}, α = {}) — edit them in the Pushover dialog (defaults 1.3 / 0.8)",
            "能力谱系数必须 > 0（Γ·φ = {}，α = {}）——请在推覆对话框中修改（默认 1.3 / 0.8）",
            s.capacity_gamma_phi,
            s.capacity_alpha
        ));
    }
    let first = model
        .load_cases()
        .first()
        .ok_or_else(|| trf!("no load case", "没有荷载工况"))?
        .id;
    let frame = model
        .to_frame_model_increment_for_case(first)
        .map_err(|e| e.message())?;
    let dir = (s.dir.min(1)) as usize;
    let masses = nodal_masses(model)?;
    let z_min = model
        .nodes()
        .iter()
        .map(|n| n.z)
        .fold(f64::INFINITY, f64::min);
    let mut pattern = vec![0.0; frame.n_dof()];
    let mut total = 0.0;
    for (i, node) in model.nodes().iter().enumerate() {
        let w = if s.pattern == 0 {
            masses[i] * (node.z - z_min).max(0.0)
        } else {
            masses[i]
        };
        pattern[6 * i + dir] = w;
        total += w;
    }
    if total <= 0.0 {
        return Err(trf!(
            "pushover pattern is zero — define masses (Structure Type / nodal masses)",
            "推覆荷载模式为零——请先定义质量（结构类型/节点质量）"
        ));
    }
    for v in &mut pattern {
        *v /= total;
    }
    // Gravity preload from the chosen case's load vector.
    // X4c: `u32::MAX` is the "none" sentinel and the default
    // `0` names case 0 (the usual first/DL case) — both keep
    // their meaning; any other id that no longer exists is a
    // dangling reference and is refused by name instead of
    // silently running without the gravity preload.
    let gravity = if s.gravity_case == u32::MAX {
        Vec::new()
    } else if model.load_case(LoadCaseId(s.gravity_case)).is_some() {
        let gframe = model
            .to_frame_model_increment_for_case(LoadCaseId(s.gravity_case))
            .map_err(|e| e.message())?;
        FrameSolver3D::from_model(&gframe)
            .map_err(|e| format!("{e}"))?
            .load_vector_global()
    } else {
        return Err(trf!(
            "pushover gravity load case {} not found — it was deleted after being selected; pick an existing case or None in the Pushover dialog (refusing to silently run without the gravity preload)",
            "推覆重力工况 {} 未找到——它在被选定后已被删除；请在推覆对话框中改选现有工况或“无”（拒绝静默地不加重力预载运行）",
            s.gravity_case
        ));
    };
    let control = node_index(model, s.control_node);
    if s.use_fibre {
        // F2 fibre pushover: displacement-controlled nonlinear run
        // with the fibre definition/assignment from the nonlinear
        // settings; pattern is normalised (sum = 1) so lambda is
        // the base shear.
        let nl = model.loads().nonlinear.clone();
        if nl.fibre.assign_mode == 0 {
            return Err(trf!(
                "fibre pushover is on but fibre assignment is off — enable it in the Fibre Section dialog",
                "已开启纤维推覆，但纤维指定为关闭——请在纤维截面对话框中启用"
            ));
        }
        nl.validate_libraries()?;
        let section = nl.effective_fibre()?.build_section()?;
        let mut fibres = Vec::new();
        let wanted: Vec<usize> = if nl.fibre.assign_mode == 1 {
            (0..model.members().len()).collect()
        } else {
            nl.fibre
                .member_ids
                .iter()
                .filter_map(|id| model.member_index(crate::edit_model::MemberId(*id)))
                .collect()
        };
        for mi in wanted {
            if model.members()[mi].releases.iter().any(|r| !r.is_rigid())
                || fibres
                    .iter()
                    .any(|f: &structural_analysis::FibreAssignment| f.member == mi)
            {
                continue;
            }
            fibres.push(structural_analysis::FibreAssignment {
                member: mi,
                section: section.clone(),
                ip_count: nl.fibre.ip_count.clamp(2, 12) as usize,
                sub_elements: nl.fibre.sub_elements.clamp(1, 16) as usize,
            });
        }
        if fibres.is_empty() {
            return Err(trf!(
                "fibre pushover: no eligible members (all released or not found)",
                "纤维推覆：没有可用单元（全部释放或未找到）"
            ));
        }
        let opts = structural_analysis::NonlinearOptions {
            pattern,
            gravity,
            control_dof: 6 * control + dir,
            target_disp: s.target_disp,
            steps: s.steps.max(1) as usize,
            control: structural_analysis::ControlMode::Displacement,
            fibres,
            hysteresis: nl.hysteresis.params(),
            pm_mode: match nl.pm_mode {
                0 => structural_analysis::PmMode::Check,
                2 => structural_analysis::PmMode::Off,
                _ => structural_analysis::PmMode::Coupled,
            },
            pm_warn_ratio: nl.pm_warn_ratio,
            pm_min_factor: nl.pm_min_factor,
            energy_residual_threshold: nl.energy_residual_threshold,
            ..Default::default()
        };
        let r = structural_analysis::nonlinear_frame(&frame, &opts).map_err(|e| format!("{e}"))?;
        let mut warnings = r.warnings.clone();
        warnings.extend(bc_warnings.iter().cloned());
        if let Some(w) = pushover_increment_warning(model) {
            warnings.push(w);
        }
        warnings.push(trf!(
            "fibre pushover via the nonlinear solver (displacement-based fibre elements, partial); hinge sequence not reported",
            "纤维推覆经非线性求解器计算（位移型纤维单元，partial）；不报告铰序"
        ));
        if nl.hinge_mode == 1 && !nl.assignments.is_empty() {
            warnings.push(trf!(
                "fibre pushover replaces lumped hinges: the {} assigned Nonlinear hinge(s) do not apply to this run",
                "纤维推覆取代集中铰：指定的 {} 个非线性铰不适用于本次计算",
                nl.assignments.len()
            ));
        }
        let result = PushoverResult {
            curve: r.curve.clone(),
            displacements: r.displacements.clone(),
            // Fibre path: per-step member forces / reactions / hinge
            // states are not recorded (W1 surfaces say so, partial).
            member_forces: Vec::new(),
            reactions: Vec::new(),
            hinge_states: Vec::new(),
            hinges: Vec::new(),
            mechanism: r.mechanism,
            peak_shear: r.curve.iter().map(|p| p[1].abs()).fold(0.0, f64::max),
            final_disp: r.final_disp,
            warnings,
            capacity_gamma_phi: s.capacity_gamma_phi,
            capacity_alpha: s.capacity_alpha,
        };
        let weight: f64 = masses.iter().sum::<f64>() * crate::edit_model::GRAVITY;
        let capacity = capacity_spectrum(
            &result.curve,
            s.capacity_gamma_phi,
            s.capacity_alpha * weight,
        );
        let demand: Vec<[f64; 2]> = (0..=40)
            .map(|i| {
                let sd = 0.005 + i as f64 * 0.01;
                let sa = (2.5 * s.demand_ca).min(
                    s.demand_cv * s.demand_cv / (4.0 * std::f64::consts::PI.powi(2) * sd.max(1e-6))
                        * 9.80665,
                );
                [sd, sa]
            })
            .collect();
        let performance = performance_point(&capacity, &demand);
        return Ok(AnalysisRoundOutput::Pushover {
            result: Box::new(result),
            capacity,
            demand,
            performance,
        });
    }
    // X2 hinge wiring: a selected-members assignment in the
    // Nonlinear dialog now reaches the pushover solver (it used to
    // be stored and ignored, pushover hinging every end).  The
    // Nonlinear backbone applies (per-hinge My override, Mu scaled
    // with it); the Pushover dialog backbone fields then do not.
    let nl = model.loads().nonlinear.clone();
    nl.validate_libraries()?;
    let mut hinge_warnings: Vec<String> = Vec::new();
    let hinges: Option<Vec<PushoverHingeSpec>> = if nl.hinge_mode == 1 {
        if !s.use_nonlinear_hinges {
            if !nl.assignments.is_empty() {
                hinge_warnings.push(trf!(
                    "pushover is hinging every member end: the {} assigned Nonlinear hinge(s) are ignored because 'Use Nonlinear hinge assignments' is off in the Pushover dialog",
                    "推覆在每个单元端设铰：指定的 {} 个非线性铰被忽略，因为推覆对话框中“使用非线性铰指定”已关闭",
                    nl.assignments.len()
                ));
            }
            None
        } else if nl.assignments.is_empty() {
            return Err(trf!(
                "Nonlinear hinge assignment is 'Selected members' but no hinge is assigned — assign hinges in the Nonlinear dialog, switch it to 'All member ends', or turn off 'Use Nonlinear hinge assignments' in the Pushover dialog",
                "非线性铰指定为“选定单元”但未指定任何铰——请在非线性对话框中指定铰、改回“全部单元端”，或在推覆对话框中关闭“使用非线性铰指定”"
            ));
        } else {
            let mut specs: Vec<PushoverHingeSpec> = Vec::new();
            for a in &nl.assignments {
                let end = a.end.min(1) as usize;
                let axis = a.axis.clamp(1, 2) as usize;
                let Some(mi) = model.member_index(crate::edit_model::MemberId(a.member_id)) else {
                    hinge_warnings.push(trf!(
                        "pushover hinge assignment: member {} not found — skipped",
                        "推覆铰指定：未找到单元 {}——已跳过",
                        a.member_id
                    ));
                    continue;
                };
                if specs
                    .iter()
                    .any(|p| p.member == mi && p.end == end && p.axis == axis)
                {
                    hinge_warnings.push(trf!(
                        "pushover hinge assignment: duplicate at member {} end {} axis {} — skipped",
                        "推覆铰指定：单元 {} 端 {} 轴 {} 重复——已跳过",
                        a.member_id,
                        end,
                        axis
                    ));
                    continue;
                }
                if model.members()[mi].releases[end * 3 + axis].is_pin() {
                    hinge_warnings.push(trf!(
                        "pushover hinge assignment: member {} end {} axis {} is released (pin) — skipped",
                        "推覆铰指定：单元 {} 端 {} 轴 {} 已释放（铰接）——已跳过",
                        a.member_id,
                        end,
                        axis
                    ));
                    continue;
                }
                // NL: named hinge property / My override priority.
                let bb = nl.backbone_for_assignment(a)?;
                specs.push(PushoverHingeSpec {
                    member: mi,
                    end,
                    axis,
                    my: bb.my,
                    mu: bb.mu,
                    theta_y: bb.theta_y,
                    theta_u: bb.theta_u,
                });
            }
            if specs.is_empty() {
                return Err(trf!(
                    "none of the assigned Nonlinear hinges could be used for pushover (see warnings: not found / duplicate / pinned) — fix the assignment in the Nonlinear dialog",
                    "指定的非线性铰均无法用于推覆（未找到/重复/铰接释放）——请在非线性对话框中修正指定"
                ));
            }
            hinge_warnings.push(trf!(
                "pushover hinges only at the {} assigned Nonlinear hinge location(s) with the Nonlinear backbone; the Pushover dialog My/Mu/θy/θu fields do not apply",
                "推覆仅在指定的 {} 个非线性铰位置设铰，采用非线性骨架；推覆对话框的 My/Mu/θy/θu 不适用",
                specs.len()
            ));
            Some(specs)
        }
    } else {
        None
    };
    let opts = PushoverOptions {
        pattern,
        gravity,
        control_dof: 6 * control + dir,
        target_disp: s.target_disp,
        yield_moment: s.yield_moment_knm * 1000.0,
        ultimate_moment: s.ultimate_moment_knm * 1000.0,
        theta_y: s.theta_y,
        theta_u: s.theta_u,
        steps: s.steps.max(1) as usize,
        hinges,
        ..Default::default()
    };
    let mut result = pushover(&frame, &opts).map_err(|e| format!("{e}"))?;
    if nl.pm_mode == 1 {
        result.warnings.push(trf!(
            "pushover backbone path does not apply the P-M capacity scaling (partial) — use the Nonlinear dialog for coupled P-M",
            "推覆骨架路径不施加 P-M 承载力折减（partial）——耦合 P-M 请用非线性对话框"
        ));
    }
    if let Some(w) = pushover_increment_warning(model) {
        result.warnings.push(w);
    }
    result.warnings.splice(0..0, hinge_warnings);
    result.warnings.splice(0..0, bc_warnings.iter().cloned());
    result.capacity_gamma_phi = s.capacity_gamma_phi;
    result.capacity_alpha = s.capacity_alpha;
    // Capacity spectrum with the GUI-editable coefficients (X2;
    // defaults Γ·φ_roof = 1.3, α = 0.8, ATC-40 typical, partial);
    // demand from Ca/Cv.
    let weight: f64 = masses.iter().sum::<f64>() * crate::edit_model::GRAVITY;
    let capacity = capacity_spectrum(
        &result.curve,
        s.capacity_gamma_phi,
        s.capacity_alpha * weight,
    );
    let demand: Vec<[f64; 2]> = (0..=40)
        .map(|i| {
            let sd = 0.005 + i as f64 * 0.01;
            // ATC-40 demand: Sa = min(2.5·Ca, Cv²/(4π²·Sd))… simplified
            // constant-velocity branch Sa = Cv/(2π·√(Sd·g))·g — kept as
            // the editable Ca/Cv shape below (partial).
            let sa = (2.5 * s.demand_ca).min(
                s.demand_cv * s.demand_cv / (4.0 * std::f64::consts::PI.powi(2) * sd.max(1e-6))
                    * 9.80665,
            );
            [sd, sa]
        })
        .collect();
    let performance = performance_point(&capacity, &demand);
    Ok(AnalysisRoundOutput::Pushover {
        result: Box::new(result),
        capacity,
        demand,
        performance,
    })
}

// ---------------------------------------------------------------------------
// CSV export
// ---------------------------------------------------------------------------

/// CSV of a time-history output (selected node/direction + base
/// shear).  PP2a: the acceleration columns are split into relative
/// (what the solver stores), absolute (relative + ground) and the
/// ground excitation itself — the old single `accel_m_s2` column was
/// relative acceleration and read as absolute.
pub fn th_csv(result: &TimeHistoryResult, node: usize, dir: usize) -> String {
    let mut out = String::new();
    if !result.summary.is_empty() {
        out.push_str(&format!("# {}\n", result.summary));
    }
    for w in &result.warnings {
        out.push_str(&format!("# warning: {w}\n"));
    }
    out.push_str(
        "time_s,disp_m,vel_m_s,accel_rel_m_s2,accel_abs_m_s2,ground_accel_m_s2,base_shear_x_N,base_shear_y_N,base_shear_z_N\n",
    );
    for i in 0..result.times.len() {
        let dof = 6 * node + dir;
        let rel = result.accel[i].get(dof).copied().unwrap_or(0.0);
        let ground = result.ground_accel.get(i).map_or(0.0, |g| g[dir.min(2)]);
        out.push_str(&format!(
            "{:.6},{:.8e},{:.8e},{:.8e},{:.8e},{:.8e},{:.3},{:.3},{:.3}\n",
            result.times[i],
            result.disp[i].get(dof).copied().unwrap_or(0.0),
            result.vel[i].get(dof).copied().unwrap_or(0.0),
            rel,
            rel + ground,
            ground,
            result.base_shear[i][0],
            result.base_shear[i][1],
            result.base_shear[i][2]
        ));
    }
    out
}

/// CSV of a nonlinear time-history output (F4).
pub fn nonlinear_th_csv(out: &NonlinearThOutput, node: usize, dir: usize) -> String {
    let r = &out.result;
    let mut s = String::new();
    for w in &out.warnings {
        s.push_str(&format!("# warning: {w}\n"));
    }
    s.push_str(&format!(
        "# pm_max_utilization,{:.6}\n# energy_residual_ratio,{:.6},threshold,{:.6},exceeded,{}\n",
        out.pm_status.max_utilization,
        out.energy.residual_ratio,
        out.energy.threshold,
        out.energy.exceeded
    ));
    s.push_str(
        "time_s,disp_m,vel_m_s,accel_rel_m_s2,accel_abs_m_s2,ground_accel_m_s2,base_shear_x_N,base_shear_y_N,base_shear_z_N\n",
    );
    for i in 0..r.times.len() {
        let dof = 6 * node + dir;
        let rel = r.accel[i].get(dof).copied().unwrap_or(0.0);
        let ground = r.ground_accel.get(i).map_or(0.0, |g| g[dir.min(2)]);
        s.push_str(&format!(
            "{:.6},{:.8e},{:.8e},{:.8e},{:.8e},{:.8e},{:.3},{:.3},{:.3}\n",
            r.times[i],
            r.disp[i].get(dof).copied().unwrap_or(0.0),
            r.vel[i].get(dof).copied().unwrap_or(0.0),
            rel,
            rel + ground,
            ground,
            r.base_shear[i][0],
            r.base_shear[i][1],
            r.base_shear[i][2]
        ));
    }
    s.push_str("\ndevice_id,dir,deform_mm,force_kN,peak_deform_mm,peak_force_kN,dissipated_J\n");
    for d in &out.devices {
        s.push_str(&format!(
            "{},{},{:.3},{:.3},{:.3},{:.3},{:.1}\n",
            d.device_id,
            d.dir,
            d.deform_mm,
            d.force_kn,
            d.peak_deform_mm,
            d.peak_force_kn,
            d.dissipated_j
        ));
    }
    if !out.hysteresis.is_empty() {
        s.push('\n');
        s.push_str(&crate::nonlinear::hysteresis_csv(out));
    }
    s
}

/// CSV of a harmonic output (selected node/direction amplitude/phase).
pub fn harmonic_csv(result: &HarmonicResult, node: usize, dir: usize) -> String {
    let mut out = String::new();
    if !result.summary.is_empty() {
        out.push_str(&format!("# {}\n", result.summary));
    }
    out.push_str("freq_hz,amplitude_m,phase_rad,peak_amplitude_m\n");
    for i in 0..result.freqs_hz.len() {
        let dof = 6 * node + dir;
        out.push_str(&format!(
            "{:.6},{:.8e},{:.6},{:.8e}\n",
            result.freqs_hz[i],
            result.amplitude[i].get(dof).copied().unwrap_or(0.0),
            result.phase[i].get(dof).copied().unwrap_or(0.0),
            result.peak[i]
        ));
    }
    out
}

/// CSV of a pushover capacity curve + hinge sequence.  The header
/// comments record the capacity-spectrum coefficients used and any
/// run warnings (X2: coefficients/warnings must not be invisible in
/// exported reports).
pub fn pushover_csv(result: &PushoverResult) -> String {
    let mut out = format!(
        "# pushover capacity spectrum: Gamma*phi_roof = {}, alpha = {} (Sd = disp/(Gamma*phi), Sa = shear/(alpha*W))\n",
        result.capacity_gamma_phi, result.capacity_alpha
    );
    for w in &result.warnings {
        out.push_str(&format!("# warning: {w}\n"));
    }
    out.push_str("control_disp_m,base_shear_N\n");
    for p in &result.curve {
        out.push_str(&format!("{:.8e},{:.3}\n", p[0], p[1]));
    }
    out.push_str("\nhinge,member,end,axis,lambda,control_disp_m,yield_moment_Nm\n");
    for (i, h) in result.hinges.iter().enumerate() {
        out.push_str(&format!(
            "{},{},{},{},{:.3},{:.8e},{:.1}\n",
            i + 1,
            h.member,
            h.end,
            h.axis,
            h.lambda,
            h.control_disp,
            h.moment
        ));
    }
    out
}

// ---------------------------------------------------------------------------
// Auto load combinations
// ---------------------------------------------------------------------------

/// One generated combination (preview before applying).
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedCombo {
    pub name: String,
    pub terms: Vec<(u32, f64)>,
}

fn cases_of(model: &EditModel, s: &AutoComboSettings, kind: CaseType) -> Vec<u32> {
    model
        .load_cases()
        .iter()
        .filter(|c| {
            let t = s
                .case_types
                .iter()
                .find(|(id, _)| *id == c.id.0)
                .map(|(_, t)| *t)
                .unwrap_or_else(|| CaseType::guess(&c.name));
            t == kind
        })
        .map(|c| c.id.0)
        .collect()
}

/// Generate code combinations from the typed load cases.  Factors are
/// the editable settings; defaults partial / verified-secondary.
pub fn generate_combinations(model: &EditModel) -> Vec<GeneratedCombo> {
    let s = &model.loads().analysis_round.auto_combo;
    let d = cases_of(model, s, CaseType::Dead);
    let l = cases_of(model, s, CaseType::Live);
    let w = cases_of(model, s, CaseType::Wind);
    let e = cases_of(model, s, CaseType::Seismic);
    let sn = cases_of(model, s, CaseType::Snow);
    let mut out: Vec<GeneratedCombo> = Vec::new();
    let mut push = |name: String, terms: Vec<(u32, f64)>| {
        let terms: Vec<(u32, f64)> = terms.into_iter().filter(|(_, f)| *f != 0.0).collect();
        if !terms.is_empty() {
            out.push(GeneratedCombo { name, terms });
        }
    };
    let scale =
        |cases: &[u32], f: f64| -> Vec<(u32, f64)> { cases.iter().map(|&c| (c, f)).collect() };
    match s.code {
        0 => {
            // GB 50068-2018 fundamental combinations (partial defaults):
            // γG·G + γQ·Q1 + ΣγQ·ψc·Qi, each variable action leading.
            let vars: Vec<(&[u32], f64, &str)> = vec![
                (&l, s.gb_psi_live, "L"),
                (&w, s.gb_psi_wind, "W"),
                (&sn, s.gb_psi_snow, "S"),
            ];
            for (lead, _, lname) in &vars {
                if lead.is_empty() {
                    continue;
                }
                let mut terms = scale(&d, s.gb_gamma_g);
                terms.extend(scale(lead, s.gb_gamma_q));
                for (other, psi, _) in &vars {
                    if !std::ptr::eq(*other, *lead) {
                        terms.extend(scale(other, s.gb_gamma_q * psi));
                    }
                }
                push(format!("GB-ULS-{lname}"), terms);
            }
            // Favourable permanent action.
            let mut terms = scale(&d, s.gb_gamma_g_fav);
            terms.extend(scale(&l, s.gb_gamma_q));
            terms.extend(scale(&w, s.gb_gamma_q * s.gb_psi_wind));
            push("GB-ULS-fav".into(), terms);
            // Seismic combination γG·G + γEh·E + ψ·L (GB 50011 style).
            if !e.is_empty() {
                let mut terms = scale(&d, s.gb_seis_gamma_g);
                terms.extend(scale(&e, s.gb_seis_gamma_e));
                terms.extend(scale(&l, s.gb_seis_psi));
                push("GB-SEIS".into(), terms);
                let mut terms = scale(&d, s.gb_seis_gamma_g);
                terms.extend(scale(&e, -s.gb_seis_gamma_e));
                terms.extend(scale(&l, s.gb_seis_psi));
                push("GB-SEIS-neg".into(), terms);
            }
            // Serviceability: characteristic / quasi-permanent.
            let mut terms = scale(&d, 1.0);
            terms.extend(scale(&l, 1.0));
            terms.extend(scale(&w, s.gb_psi_wind));
            push("GB-SLS-char".into(), terms);
            let mut terms = scale(&d, 1.0);
            terms.extend(scale(&l, s.gb_psi_live));
            push("GB-SLS-quasi".into(), terms);
        }
        1 => {
            // ASCE 7 LRFD (partial defaults, editable live factor).
            let lf = s.asce_live_factor;
            push("ASCE-LRFD-1".into(), scale(&d, 1.4));
            let mut t = scale(&d, 1.2);
            t.extend(scale(&l, 1.6));
            t.extend(scale(&sn, 0.5));
            push("ASCE-LRFD-2".into(), t);
            let mut t = scale(&d, 1.2);
            t.extend(scale(&sn, 1.6));
            t.extend(scale(&l, 1.0));
            push("ASCE-LRFD-3".into(), t);
            let mut t = scale(&d, 1.2);
            t.extend(scale(&w, 1.0));
            t.extend(scale(&l, lf));
            t.extend(scale(&sn, 0.5));
            push("ASCE-LRFD-4".into(), t);
            let mut t = scale(&d, 1.2);
            t.extend(scale(&e, 1.0));
            t.extend(scale(&l, lf));
            t.extend(scale(&sn, 0.2));
            push("ASCE-LRFD-5".into(), t);
            let mut t = scale(&d, 0.9);
            t.extend(scale(&w, 1.0));
            push("ASCE-LRFD-6".into(), t);
            let mut t = scale(&d, 0.9);
            t.extend(scale(&e, 1.0));
            push("ASCE-LRFD-7".into(), t);
        }
        _ => {
            // ASCE 7 ASD.
            push("ASCE-ASD-1".into(), scale(&d, 1.0));
            let mut t = scale(&d, 1.0);
            t.extend(scale(&l, 1.0));
            push("ASCE-ASD-2".into(), t);
            let mut t = scale(&d, 1.0);
            t.extend(scale(&sn, 1.0));
            push("ASCE-ASD-3".into(), t);
            let mut t = scale(&d, 1.0);
            t.extend(scale(&l, 0.75));
            t.extend(scale(&w, 0.75 * 0.6));
            push("ASCE-ASD-4".into(), t);
            let mut t = scale(&d, 1.0);
            t.extend(scale(&w, 0.6));
            push("ASCE-ASD-5".into(), t);
            let mut t = scale(&d, 1.0);
            t.extend(scale(&e, 0.7));
            push("ASCE-ASD-6".into(), t);
            let mut t = scale(&d, 0.6);
            t.extend(scale(&w, 0.6));
            push("ASCE-ASD-7".into(), t);
            let mut t = scale(&d, 0.6);
            t.extend(scale(&e, 0.7));
            push("ASCE-ASD-8".into(), t);
        }
    }
    out
}

/// Apply generated combinations (skipping names that already exist).
/// Returns how many were added.  Undoable via the caller's snapshot.
pub fn apply_combinations(
    model: &mut EditModel,
    combos: &[GeneratedCombo],
) -> Result<usize, String> {
    let mut added = 0;
    for c in combos {
        if model.combinations().iter().any(|x| x.name == c.name) {
            continue;
        }
        let id = model
            .add_load_combination(&c.name)
            .map_err(|e| e.message())?;
        let terms: Vec<ComboTerm> = c
            .terms
            .iter()
            .map(|&(case, factor)| ComboTerm {
                case: LoadCaseId(case),
                factor,
            })
            .collect();
        model
            .set_combination_terms(id, terms)
            .map_err(|e| e.message())?;
        added += 1;
    }
    Ok(added)
}

// ---------------------------------------------------------------------------
// Lateral load generators
// ---------------------------------------------------------------------------

/// Storey levels: nodes grouped by height (1 cm tolerance), ascending.
fn levels(model: &EditModel) -> Vec<(f64, Vec<usize>)> {
    let mut out: Vec<(f64, Vec<usize>)> = Vec::new();
    for (i, n) in model.nodes().iter().enumerate() {
        if let Some(l) = out.iter_mut().find(|(z, _)| (z - n.z).abs() < 0.01) {
            l.1.push(i);
        } else {
            out.push((n.z, vec![i]));
        }
    }
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// Wind storey forces (GB 50009 basic): w_k = βz·μs·μz·w0,
/// μz = max(1, (z/10)^exp) (terrain-B style, partial), force per level
/// = w_k × width × tributary height.  Returns `(level z, force N)`.
pub fn wind_storey_forces(model: &EditModel) -> Vec<(f64, f64)> {
    let s = &model.loads().analysis_round.lateral;
    let lv = levels(model);
    let z0 = lv.first().map(|l| l.0).unwrap_or(0.0);
    lv.iter()
        .enumerate()
        .map(|(i, (z, _))| {
            let h = z - z0;
            let trib = if lv.len() == 1 {
                h.max(1.0)
            } else if i == 0 {
                0.5 * (lv[1].0 - z)
            } else if i == lv.len() - 1 {
                0.5 * (z - lv[i - 1].0)
            } else {
                0.5 * (lv[i + 1].0 - lv[i - 1].0)
            };
            let mu_z = (h / 10.0).powf(s.mu_z_exp).max(1.0);
            let wk = s.beta_z * s.mu_s * mu_z * s.w0_knm2 * 1000.0; // N/m²
            (*z, wk * s.width * trib)
        })
        .collect()
}

/// Seismic equivalent-lateral-force storey forces (GB 50011):
/// F_Ek = α(T1)·c·G_eq, F_i = F_Ek·G_i·H_i^k / ΣG_j·H_j^k.
/// Returns `(level z, force N, alpha, period)`.
#[allow(clippy::type_complexity)]
pub fn seismic_storey_forces(model: &EditModel) -> Result<(Vec<(f64, f64)>, f64, f64), String> {
    let s = model.loads().analysis_round.lateral.clone();
    let masses = nodal_masses(model)?;
    let lv = levels(model);
    let z0 = lv.first().map(|l| l.0).unwrap_or(0.0);
    let period = if s.period > 0.0 {
        s.period
    } else {
        // First modal period when available.
        let first = model
            .load_cases()
            .first()
            .ok_or_else(|| trf!("no load case", "没有荷载工况"))?
            .id;
        let frame = model
            .to_frame_model_increment_for_case(first)
            .map_err(|e| e.message())?;
        let mass = model.mass_input()?;
        let solver = FrameSolver3D::from_model(&frame).map_err(|e| format!("{e}"))?;
        match modal_analysis_with(&solver, &mass, 1, EigenOptions::default()) {
            Ok(m) if !m.period.is_empty() => m.period[0],
            _ => 0.5,
        }
    };
    // GB 50011 §5.1.5 α(T) with editable αmax / Tg / ζ (same shape as
    // dynamics::gb50011_alpha, which takes them from tables).
    let (am, tg, z) = (s.alpha_max, s.tg.max(0.01), s.zeta);
    let gamma = 0.9 + (0.05 - z) / (0.3 + 6.0 * z);
    let eta1 = (0.02 + (0.05 - z) / (4.0 + 32.0 * z)).max(0.0);
    let eta2 = (1.0 + (0.05 - z) / (0.08 + 1.6 * z)).max(0.55);
    let alpha = if period < 0.1 {
        am * (0.45 + (10.0 * eta2 - 4.5) * period)
    } else if period <= tg {
        eta2 * am
    } else if period <= 5.0 * tg {
        (tg / period).powf(gamma) * eta2 * am
    } else {
        (eta2 * 0.2f64.powf(gamma) - eta1 * (period - 5.0 * tg)) * am
    };
    let g = crate::edit_model::GRAVITY;
    let level_weight: Vec<f64> = lv
        .iter()
        .map(|(_, nodes)| nodes.iter().map(|&i| masses[i]).sum::<f64>() * g)
        .collect();
    let total: f64 = level_weight.iter().sum();
    if total <= 0.0 {
        return Err(trf!(
            "seismic generator: total weight is zero — define masses first",
            "地震生成器：总重力为零——请先定义质量"
        ));
    }
    let f_ek = alpha * s.eq_factor * total;
    let denom: f64 = lv
        .iter()
        .zip(&level_weight)
        .map(|((z, _), w)| w * (z - z0).max(0.0).powf(s.height_exp))
        .sum();
    let forces: Vec<(f64, f64)> = lv
        .iter()
        .zip(&level_weight)
        .map(|((z, _), w)| {
            let f = if denom > 0.0 {
                f_ek * w * (z - z0).max(0.0).powf(s.height_exp) / denom
            } else {
                0.0
            };
            (*z, f)
        })
        .collect();
    Ok((forces, alpha, period))
}

/// Generate the lateral load case from the settings (new case, nodal
/// loads distributed over each level's nodes by mass, equal share when
/// massless).  Returns the case name.  Undoable via caller's snapshot.
pub fn generate_lateral_case(model: &mut EditModel) -> Result<String, String> {
    let s = model.loads().analysis_round.lateral.clone();
    let forces = if s.kind == 0 {
        wind_storey_forces(model)
    } else {
        seismic_storey_forces(model)?.0
    };
    let base = if s.kind == 0 { "WIND-GEN" } else { "SEIS-GEN" };
    let mut name = base.to_string();
    let mut k = 2;
    while model.load_cases().iter().any(|c| c.name == name) {
        name = format!("{base}-{k}");
        k += 1;
    }
    let case = model.add_load_case(&name).map_err(|e| e.message())?;
    let masses = nodal_masses(model).unwrap_or_else(|_| vec![0.0; model.n_nodes()]);
    let lv = levels(model);
    let dir = (s.dir.min(1)) as usize;
    model.set_active_case(case).map_err(|e| e.message())?;
    for ((z, nodes), (_, force)) in lv.iter().zip(&forces) {
        let _ = z;
        if *force == 0.0 || nodes.is_empty() {
            continue;
        }
        let msum: f64 = nodes.iter().map(|&i| masses[i]).sum();
        for &i in nodes {
            let share = if msum > 0.0 {
                masses[i] / msum
            } else {
                1.0 / nodes.len() as f64
            };
            let mut f = [0.0; 6];
            f[dir] = force * share;
            let id = model.nodes()[i].id;
            model
                .set_nodal_load(id, NodalLoadSpec::new(f[0], f[1], f[2], 0.0, 0.0, 0.0))
                .map_err(|e| e.message())?;
        }
    }
    Ok(name)
}

// ---------------------------------------------------------------------------
// Vehicle library presets (partial / verified-secondary, editable after
// insertion through the existing vehicle dialog)
// ---------------------------------------------------------------------------

/// One library preset: name, kind, note (verification status).
pub struct VehiclePreset {
    pub name: &'static str,
    pub kind: VehicleKind,
    pub note: &'static str,
}

/// HL-93 / EN 1991-2 LM1 / AS 5100 SM1600 presets.  Axle trains and
/// lane loads are separate entries (the moving-load engine takes one
/// vehicle per case; combine truck + lane by superposition of cases —
/// partial).  Values from secondary sources, labelled partial.
pub fn vehicle_presets() -> Vec<VehiclePreset> {
    let truck = |axles: &[(f64, f64)]| VehicleKind::UserTruck {
        axles: axles.iter().map(|&(d, p)| [d, p * 1000.0]).collect(),
    };
    let lane = |q_knm: f64| VehicleKind::UserLane {
        q: q_knm * 1000.0,
        p: 0.0,
        p_shear: 0.0,
    };
    vec![
        VehiclePreset {
            name: "HL-93 design truck",
            kind: truck(&[(0.0, 35.0), (4.3, 145.0), (4.3, 145.0)]),
            note: "AASHTO LRFD 3.6.1.2 (secondary): 35/145/145 kN, rear spacing 4.3–9.0 m variable (4.3 used, editable); IM 33% not included",
        },
        VehiclePreset {
            name: "HL-93 design tandem",
            kind: truck(&[(0.0, 110.0), (1.2, 110.0)]),
            note: "AASHTO LRFD 3.6.1.2 (secondary): 2×110 kN at 1.2 m; IM 33% not included",
        },
        VehiclePreset {
            name: "HL-93 lane load",
            kind: lane(9.3),
            note: "AASHTO LRFD 3.6.1.2 (secondary): 9.3 kN/m over 3.0 m lane",
        },
        VehiclePreset {
            name: "EN LM1 lane 1 tandem",
            kind: truck(&[(0.0, 300.0), (1.2, 300.0)]),
            note: "EN 1991-2 Table 4.2 (secondary): Q1k = 300 kN/axle; αQ = 1",
        },
        VehiclePreset {
            name: "EN LM1 lane 1 UDL",
            kind: lane(27.0),
            note: "EN 1991-2 Table 4.2 (secondary): q1k = 9 kN/m² × 3 m lane = 27 kN/m",
        },
        VehiclePreset {
            name: "EN LM1 lane 2 tandem",
            kind: truck(&[(0.0, 200.0), (1.2, 200.0)]),
            note: "EN 1991-2 Table 4.2 (secondary): Q2k = 200 kN/axle",
        },
        VehiclePreset {
            name: "EN LM1 lane 2/3 UDL",
            kind: lane(7.5),
            note: "EN 1991-2 Table 4.2 (secondary): qk = 2.5 kN/m² × 3 m lane = 7.5 kN/m",
        },
        VehiclePreset {
            name: "EN LM1 lane 3 tandem",
            kind: truck(&[(0.0, 100.0), (1.2, 100.0)]),
            note: "EN 1991-2 Table 4.2 (secondary): Q3k = 100 kN/axle",
        },
        VehiclePreset {
            name: "AS 5100 M1600 axle group",
            kind: truck(&[(0.0, 360.0), (1.25, 360.0), (3.75, 360.0), (1.25, 360.0)]),
            note: "AS 5100.2 SM1600/M1600 (partial — figure values from secondary excerpts, spacing unverified): 360 kN axles; lane UDL 6 kN/m separate",
        },
        VehiclePreset {
            name: "AS 5100 M1600 lane UDL",
            kind: lane(6.0),
            note: "AS 5100.2 (secondary): M1600 lane UDL 6 kN/m",
        },
        VehiclePreset {
            name: "AS 5100 S1600 axle group",
            kind: truck(&[(0.0, 240.0), (1.25, 240.0), (3.75, 240.0), (1.25, 240.0)]),
            note: "AS 5100.2 S1600 (partial — spacing unverified): 240 kN axles; lane UDL 24 kN/m separate",
        },
        VehiclePreset {
            name: "AS 5100 S1600 lane UDL",
            kind: lane(24.0),
            note: "AS 5100.2 (secondary): S1600 lane UDL 24 kN/m, DLA = 0",
        },
    ]
}

/// Insert a preset into the moving-load vehicle library (unique name).
/// Returns the vehicle name.  Undoable via the caller's snapshot.
pub fn add_vehicle_preset(model: &mut EditModel, preset: &VehiclePreset) -> Result<String, String> {
    let mut name = preset.name.to_string();
    let mut k = 2;
    while model.loads().moving.vehicles.iter().any(|v| v.name == name) {
        name = format!("{}-{k}", preset.name);
        k += 1;
    }
    let id =
        crate::moving::MovingLoadData::next_id(model.loads().moving.vehicles.iter().map(|v| v.id));
    let vehicle = Vehicle {
        id,
        name: name.clone(),
        kind: preset.kind.clone(),
        wheel_track: 1.8,
    };
    model
        .edit_loads(|d| d.moving.vehicles.push(vehicle))
        .map_err(|e| e.message())?;
    Ok(name)
}

#[cfg(test)]
#[path = "analysis_round_tests.rs"]
mod tests;
