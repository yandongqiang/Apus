//! Structural toolbox (yan 2026-12-23 placeholder; T1 first batch,
//! T2 torsion / punching / local bearing): standalone section
//! checks independent of the current model.
//!
//! All eleven rows are live — axial tension / compression,
//! bending, shear, combined (incl. bending–shear–torsion),
//! stability, crack width, deflection, torsion, punching, local
//! bearing — for steel (GB 50017) and RC (GB 50010), reusing the
//! design modules through [`design_codes::toolbox`]; inapplicable
//! rows state why.  Units are the code units
//! mm / kN / kN·m / MPa, stated in the dialog (the model is SI, the
//! toolbox is not).  Wired through the ribbon (Apps › This App) and
//! the command palette only.

use crate::ViewportApp;
use crate::ui::dock::DockableWindow;
use apus::building_design::PlateCoeffMirror;
use apus::concrete_design::ConcreteCoeffMirror;
use apus::i18n::{tr, trs};
use apus::properties::{DbFamily, SectionShape, compute};
use apus::steel_design::SteelCoeffMirror;
use design_codes::gb50010;
use design_codes::gb50017;
use design_codes::plate_rc;
use design_codes::toolbox::T2Coefficients;
use design_codes::toolbox::{RcInput, SteelInput, ToolboxResult, ToolboxRow};
use egui;

use super::super::theme;

/// Toolbox dialog state (not saved with the project: a standalone
/// calculator; coefficients start from the code defaults each launch).
pub struct ToolboxState {
    pub open: bool,
    /// 0 = steel GB 50017, 1 = RC GB 50010.
    pub system: u8,
    pub steel: SteelInput,
    pub rc: RcInput,
    pub steel_coeff: SteelCoeffMirror,
    pub rc_coeff: ConcreteCoeffMirror,
    pub plate_coeff: PlateCoeffMirror,
    /// Steel section source: 0 library, 1 hand shape, 2 hand values.
    pub source: u8,
    pub family: DbFamily,
    pub designation: String,
    /// Stirrup helper inputs (dia mm, legs, spacing mm) → Av/s.
    pub stirrup_dia: f64,
    pub stirrup_legs: f64,
    pub stirrup_spacing: f64,
    pub result: Option<ToolboxResult>,
    pub error: Option<String>,
}

impl Default for ToolboxState {
    fn default() -> Self {
        Self {
            open: false,
            system: 0,
            steel: SteelInput::default(),
            rc: RcInput::default(),
            steel_coeff: SteelCoeffMirror::default(),
            rc_coeff: ConcreteCoeffMirror::default(),
            plate_coeff: PlateCoeffMirror::default(),
            source: 1,
            family: DbFamily::GbH,
            designation: DbFamily::GbH
                .designations()
                .first()
                .map(|s| s.to_string())
                .unwrap_or_default(),
            stirrup_dia: 8.0,
            stirrup_legs: 2.0,
            stirrup_spacing: 200.0,
            result: None,
            error: None,
        }
    }
}

impl ToolboxState {
    fn calculate(&mut self) {
        let r = if self.system == 0 {
            let mut inp = self.steel.clone();
            inp.coeff = self.steel_coeff.to_crate();
            if self.source == 1 {
                // Hand shape: analytic properties from dimensions.
                inp.a = 0.0;
                inp.ix = 0.0;
                inp.iy = 0.0;
                inp.wx = 0.0;
                inp.wy = 0.0;
                inp.s_na = 0.0;
            }
            design_codes::toolbox::check_steel(&inp)
        } else {
            let mut inp = self.rc.clone();
            inp.coeff = self.rc_coeff.to_crate();
            inp.punching_coeff = self.plate_coeff.to_crate();
            design_codes::toolbox::check_rc(&inp)
        };
        match r {
            Ok(r) => {
                self.result = Some(r);
                self.error = None;
            }
            Err(e) => {
                self.result = None;
                self.error = Some(e);
            }
        }
    }

    /// Fill the steel input from the section library (tabulated
    /// values via the same `compute` the section dialog uses).
    fn fill_from_library(&mut self) {
        use section_properties::section_library::steel::{AngleSection, ChannelSection, ISection};
        let shape = SectionShape::Db {
            family: self.family,
            designation: self.designation.clone(),
        };
        let values = match compute(&shape) {
            Ok(v) => v,
            Err(e) => {
                self.error = Some(apus::properties::translate_civil_error(&e));
                return;
            }
        };
        let d = self.designation.as_str();
        let (kind, dims) = match self.family {
            DbFamily::EnI | DbFamily::UkI | DbFamily::GbI | DbFamily::GbH => {
                match ISection::from_designation(d) {
                    Some(s) => (
                        gb50017::ShapeKind::I,
                        gb50017::PlateDims {
                            h: s.height * 1e3,
                            b: s.flange_width * 1e3,
                            tw: s.web_thickness * 1e3,
                            tf: s.flange_thickness * 1e3,
                        },
                    ),
                    None => return,
                }
            }
            DbFamily::EnChannel | DbFamily::GbChannel => {
                match ChannelSection::from_designation(d) {
                    Some(s) => (
                        gb50017::ShapeKind::Channel,
                        gb50017::PlateDims {
                            h: s.height * 1e3,
                            b: s.flange_width * 1e3,
                            tw: s.web_thickness * 1e3,
                            tf: s.flange_thickness * 1e3,
                        },
                    ),
                    None => return,
                }
            }
            DbFamily::Angle | DbFamily::GbAngle => match AngleSection::from_designation(d) {
                Some(s) => (
                    gb50017::ShapeKind::Angle,
                    gb50017::PlateDims {
                        h: s.leg_a * 1e3,
                        b: s.leg_b * 1e3,
                        tw: s.thickness * 1e3,
                        tf: s.thickness * 1e3,
                    },
                ),
                None => return,
            },
        };
        let s = &mut self.steel;
        s.kind = kind;
        s.dims = dims;
        s.a = values.area * 1e6;
        s.ix = values.iy * 1e12;
        s.iy = values.iz * 1e12;
        s.wx = if values.depth > 0.0 {
            s.ix / (values.depth * 1e3 / 2.0)
        } else {
            0.0
        };
        s.wy = if values.width > 0.0 {
            s.iy / (values.width * 1e3 / 2.0)
        } else {
            0.0
        };
        s.s_na = design_codes::toolbox::steel_props_from_dims(kind, &dims)
            .map(|p| p.5)
            .unwrap_or(0.0);
        s.a_net = 0.0;
        s.rolled = true;
        self.error = None;
    }
}

impl ViewportApp {
    /// Open the structural toolbox dialog (ribbon / palette).
    pub(crate) fn open_toolbox(&mut self) {
        self.toolbox.open = true;
    }
}

fn num(ui: &mut egui::Ui, v: &mut f64, speed: f64) {
    ui.add(egui::DragValue::new(v).speed(speed).max_decimals(4));
}

fn row2(
    ui: &mut egui::Ui,
    lw: f32,
    l1: &str,
    v1: &mut f64,
    s1: f64,
    l2: &str,
    v2: &mut f64,
    s2: f64,
) {
    theme::form_row(ui, lw, tr(l1), |ui| {
        num(ui, v1, s1);
        ui.label(theme::small(tr(l2)));
        num(ui, v2, s2);
    });
}

fn steel_en_label(key: &str) -> &str {
    match key {
        "gamma_x_i" => "γx I-section strong axis, S1–S3 (§6.1.2)",
        "gamma_y_i" => "γy I-section weak axis, S1–S3 (§6.1.2)",
        "gamma_box" => "γ box section, S1–S3 (§6.1.2)",
        "gamma_other" => "γ other sections meeting S3 (Table 8.1.1)",
        "phi_b_corr_a" => "φb correction a: φb′ = a − b/φb (C.0.1-7)",
        "phi_b_corr_b" => "φb correction b (C.0.1-7)",
        "phi_b_approx_den" => "C.0.5 approximate φb denominator",
        "box_exempt_h_b0" => "Box beam exemption h/b0 limit (§6.2.4)",
        "box_exempt_l1_b0" => "Box beam exemption l1/b0 coefficient (§6.2.4)",
        "eta_closed" => "η closed-section factor (§8.2.1)",
        "nex_factor" => "N′Ex denominator factor (§8.2.1-2)",
        "net_fracture" => "Net-section fracture limit ×fu (§7.1.1-2)",
        "lambda_allow_comp" => "Allowable slenderness, compression (Table 7.4.6)",
        "lambda_allow_tens" => "Allowable slenderness, tension (Table 7.4.7)",
        "defl_limit_den" => "Deflection limit L/n (Appendix B, floor main beam)",
        "beta_b_default" => "βb default, pure bending (Table C.0.1)",
        "beta_m_default" => "βmx/βtx default (§8.2.1)",
        "web_s1_a" => "Web S1 limit a: (a+b·α0^n)·εk (Table 3.5.1)",
        "web_s1_b" => "Web S1 limit b: (a+b·α0^n)·εk (Table 3.5.1)",
        "web_s1_n" => "Web S1 limit n: (a+b·α0^n)·εk (Table 3.5.1)",
        "web_s2_a" => "Web S2 limit a: (a+b·α0^n)·εk (Table 3.5.1)",
        "web_s2_b" => "Web S2 limit b: (a+b·α0^n)·εk (Table 3.5.1)",
        "web_s2_n" => "Web S2 limit n: (a+b·α0^n)·εk (Table 3.5.1)",
        "web_s3_a" => "Web S3 limit a: (a+b·α0^n)·εk (Table 3.5.1)",
        "web_s3_b" => "Web S3 limit b: (a+b·α0^n)·εk (Table 3.5.1)",
        "web_s3_n" => "Web S3 limit n: (a+b·α0^n)·εk (Table 3.5.1)",
        "web_s4_a" => "Web S4 limit a: (a+b·α0^n)·εk (Table 3.5.1)",
        "web_s4_b" => "Web S4 limit b: (a+b·α0^n)·εk (Table 3.5.1)",
        "web_s4_n" => "Web S4 limit n: (a+b·α0^n)·εk (Table 3.5.1)",
        "e_mpa" => "E elastic modulus (MPa)",
        "flange_s1" => "Flange width-thickness limit S1 ×εk (Table 3.5.1)",
        "box_flange_s1" => "Box flange width-thickness limit S1 ×εk (Table 3.5.1, partial)",
        "pipe_s1" => "Pipe D/t limit S1 ×εk² (Table 3.5.1, partial)",
        "flange_s2" => "Flange width-thickness limit S2 ×εk (Table 3.5.1)",
        "box_flange_s2" => "Box flange width-thickness limit S2 ×εk (Table 3.5.1, partial)",
        "pipe_s2" => "Pipe D/t limit S2 ×εk² (Table 3.5.1, partial)",
        "flange_s3" => "Flange width-thickness limit S3 ×εk (Table 3.5.1)",
        "box_flange_s3" => "Box flange width-thickness limit S3 ×εk (Table 3.5.1, partial)",
        "pipe_s3" => "Pipe D/t limit S3 ×εk² (Table 3.5.1, partial)",
        "flange_s4" => "Flange width-thickness limit S4 ×εk (Table 3.5.1)",
        "box_flange_s4" => "Box flange width-thickness limit S4 ×εk (Table 3.5.1, partial)",
        "pipe_s4" => "Pipe D/t limit S4 ×εk² (Table 3.5.1, partial)",
        "curve_a_alpha1" => "Buckling curve a alpha1 (Table D.0.5)",
        "curve_a_alpha2" => "Buckling curve a alpha2 (Table D.0.5)",
        "curve_a_alpha3" => "Buckling curve a alpha3 (Table D.0.5)",
        "curve_b_alpha1" => "Buckling curve b alpha1 (Table D.0.5)",
        "curve_b_alpha2" => "Buckling curve b alpha2 (Table D.0.5)",
        "curve_b_alpha3" => "Buckling curve b alpha3 (Table D.0.5)",
        "curve_c_alpha1" => "Buckling curve c alpha1 (Table D.0.5)",
        "curve_c_alpha2" => "Buckling curve c alpha2 (Table D.0.5)",
        "curve_c_alpha3" => "Buckling curve c alpha3 (Table D.0.5)",
        "curve_d_alpha1" => "Buckling curve d alpha1 (Table D.0.5)",
        "curve_d_alpha2" => "Buckling curve d alpha2 (Table D.0.5)",
        "curve_d_alpha3" => "Buckling curve d alpha3 (Table D.0.5)",
        k => k,
    }
}

fn rc_en_label(key: &str) -> &str {
    match key {
        "gamma0" => "γ0 structural importance factor, class II (§3.3.2)",
        "eps_cu_base" => "εcu base, ≤ C50 (§6.2.1)",
        "eps_cu_slope" => "εcu reduction per MPa above C50 (§6.2.1)",
        "ea_min_mm" => "ea minimum additional eccentricity, mm (§6.2.5)",
        "ea_div" => "ea = h / n divisor (§6.2.5)",
        "cm_a" => "Cm = a + b·M1/M2, a (§6.2.4)",
        "cm_b" => "Cm coefficient b (§6.2.4)",
        "eta_ns_den" => "ηns denominator 1300 (§6.2.4)",
        "zeta_c_k" => "ζc = k·fc·A/N (§6.2.4)",
        "axial_comp_factor" => "Axial compression factor 0.9φ (§6.2.15)",
        "alpha_cv_flex" => "αcv shear, ordinary flexural members (§6.3.4)",
        "shear_conc_ecc" => "Eccentric shear concrete term 1.75/(λ+1) (§6.3.12)",
        "shear_n_comp" => "Eccentric-compression shear +k·N (§6.3.12)",
        "shear_n_tens" => "Eccentric-tension shear −k·N (§6.3.14)",
        "shear_section_4" => "Section limit k, hw/b ≤ 4 (§6.3.1)",
        "shear_section_6" => "Section limit k, hw/b ≥ 6 (§6.3.1)",
        "torsion_conc" => "Torsion concrete term 0.35·ft·Wt (§6.4.4)",
        "torsion_steel" => "Torsion steel term 1.2·√ζ (§6.4.4)",
        "zeta_min" => "ζ lower bound (§6.4.4)",
        "zeta_max" => "ζ upper bound (§6.4.4)",
        "crack_alpha_flex" => "αcr crack factor, flexure/ecc. compression (§7.1.2)",
        "crack_alpha_axial" => "αcr crack factor, axial tension (§7.1.2)",
        "crack_alpha_ecc_tens" => "αcr crack factor, eccentric tension (§7.1.2)",
        "crack_psi_a" => "ψ = a − b·ftk/(ρte·σs), a (§7.1.2)",
        "crack_psi_b" => "ψ coefficient b (§7.1.2)",
        "w_lim" => "wlim crack width limit, mm (Table 3.4.5)",
        "bs_a" => "Bs denominator 1.15ψ (§7.2.3)",
        "bs_b" => "Bs denominator constant 0.2 (§7.2.3)",
        "bs_c" => "Bs denominator 6αEρ term (§7.2.3)",
        "bs_d" => "Bs flange term 3.5γf′ (§7.2.3)",
        "theta_a" => "θ long-term factor, ρ′ = 0 (§7.2.5)",
        "theta_b" => "θ reduction at ρ′ = ρ (§7.2.5)",
        "defl_limit_den" => "Deflection limit L/n (Table 3.4.3)",
        "rho_min_tens_base" => "ρmin tension base 0.20% (§8.5.1)",
        "rho_min_tens_k" => "ρmin tension 45·ft/fy (§8.5.1)",
        "rho_min_comp_side" => "ρmin compression, one side (§8.5.1)",
        "rho_min_comp_total_300" => "ρmin compression total, 300 MPa grade (§8.5.1)",
        "rho_min_comp_total_400" => "ρmin compression total, 400 MPa grade (§8.5.1)",
        "rho_min_comp_total_500" => "ρmin compression total, 500 MPa grade (§8.5.1)",
        "rho_max_comp" => "ρmax compression total (§8.5.1)",
        "rho_sv_min_k" => "ρsv,min = k·ft/fyv (§9.2.9)",
        "cover_min" => "Minimum cover, beam/column, mm (Table 8.2.1)",
        "lambda_limit_l0b" => "Column slenderness limit l0/b",
        "biaxial_alpha" => "Biaxial contour exponent α (§6.2.21, partial)",
        "beta_t_num" => "βt numerator a (§6.4.8)",
        "beta_t_k" => "βt denominator coefficient b (§6.4.8-2)",
        "beta_t_k_conc" => "βt concentrated-load coefficient k·(λ+1) (§6.4.8-5)",
        "beta_t_min" => "βt lower bound (§6.4.8)",
        "beta_t_max" => "βt upper bound (§6.4.8)",
        "torsion_axial_comp_k" => "Torsion axial-compression gain k·N·Wt/A (§6.4.7)",
        "torsion_axial_comp_cap" => "Torsion axial-compression cap k·fc·A (§6.4.7)",
        "torsion_axial_tens_k" => "Torsion axial-tension term (0.35ft−k·Nt/A)·Wt, k (§6.4.11)",
        "torsion_axial_tens_cap" => "Torsion axial-tension cap k·ft·A (§6.4.11)",
        k => k,
    }
}

fn t2_en_label(key: &str) -> &str {
    match key {
        "steel_torsion_k" => "Steel elastic torsion τ ≤ k·fv (partial)",
        "steel_eq_beta1_same" => "Steel converted-stress β1, same sign or σc = 0 (§6.1.5)",
        "steel_eq_beta1_opp" => "Steel converted-stress β1, opposite signs (§6.1.5)",
        "steel_local_psi" => "Steel web local compression ψ (§6.1.4)",
        "steel_local_lz_hy" => "Steel lz = a + k·hy + k2·hR, k (§6.1.4-3)",
        "steel_local_lz_hr" => "Steel lz simplified form k2 (§6.1.4-3)",
        "steel_local_lz_k" => "Steel lz cube-root k·cbrt((IR+If)/tw) (§6.1.4-2)",
        "rc_local_section_k" => "RC local section limit k·βc·βl·fc·Aln (§6.6.1)",
        "rc_local_k" => "RC local bearing factor k (§6.6.3)",
        "rc_local_indirect_k" => "RC local indirect term k·α·ρv·βcor·fy (§6.6.3)",
        "rc_local_alpha" => "RC local α at ≤ C50 (§6.2.16, partial)",
        "rc_local_alpha_80" => "RC local α at C80 (§6.2.16, partial)",
        "rc_local_beta_cor_ratio" => "βcor = 1 limit Acor/Al (§6.6.3)",
        "rect_torsion_alpha_r1" => "Solid rectangle torsion alpha, ratio 1 (partial)",
        "rect_torsion_beta_r1" => "Solid rectangle torsion beta, ratio 1 (partial)",
        "rect_torsion_alpha_r15" => "Solid rectangle torsion alpha, ratio 1.5 (partial)",
        "rect_torsion_beta_r15" => "Solid rectangle torsion beta, ratio 1.5 (partial)",
        "rect_torsion_alpha_r2" => "Solid rectangle torsion alpha, ratio 2 (partial)",
        "rect_torsion_beta_r2" => "Solid rectangle torsion beta, ratio 2 (partial)",
        "rect_torsion_alpha_r3" => "Solid rectangle torsion alpha, ratio 3 (partial)",
        "rect_torsion_beta_r3" => "Solid rectangle torsion beta, ratio 3 (partial)",
        "rect_torsion_alpha_r4" => "Solid rectangle torsion alpha, ratio 4 (partial)",
        "rect_torsion_beta_r4" => "Solid rectangle torsion beta, ratio 4 (partial)",
        "rect_torsion_alpha_r6" => "Solid rectangle torsion alpha, ratio 6 (partial)",
        "rect_torsion_beta_r6" => "Solid rectangle torsion beta, ratio 6 (partial)",
        "rect_torsion_alpha_r10" => "Solid rectangle torsion alpha, ratio 10 (partial)",
        "rect_torsion_beta_r10" => "Solid rectangle torsion beta, ratio 10 (partial)",
        k => k,
    }
}

fn punching_en_label(key: &str) -> &str {
    match key {
        "punching_k" => "Punching capacity (k·βh·ft + k2·σpc,m)·η·um·h0, k (§6.5.1)",
        "punching_sigma_k" => "Punching prestress term k·σpc,m (§6.5.1)",
        "punching_beta_s_min" => "Punching βs lower bound (§6.5.1)",
        "punching_beta_s_max" => "Punching βs upper bound (§6.5.1)",
        "punching_eta1_a" => "Punching η1 = a + b/βs, a (§6.5.1)",
        "punching_eta1_b" => "Punching η1 coefficient b (§6.5.1)",
        "punching_eta2_a" => "Punching η2 = a + αs·h0/(b·um), a (§6.5.1)",
        "punching_eta2_b" => "Punching η2 denominator factor b (§6.5.1)",
        "punching_alpha_interior" => "Punching αs, interior column (§6.5.1)",
        "punching_alpha_edge" => "Punching αs, edge column (§6.5.1)",
        "punching_alpha_corner" => "Punching αs, corner column (§6.5.1)",
        "punching_beta_h_800" => "Punching βh at h ≤ 800 mm (§6.5.1)",
        "punching_beta_h_2000" => "Punching βh at h ≥ 2000 mm (§6.5.1)",
        "punching_stirrup_k" => "Punching stirrup term k·fyv·Asv (§6.5.3)",
        "punching_stirrup_conc_k" => {
            "Punching concrete term with stirrups (k·ft + k2·σpc,m)·η·um·h0, k (§6.5.3)"
        }
        "punching_section_k" => "Punching section limit k·ft·η·um·h0 (§6.5.3)",
        "punching_moment_k" => "Punching unbalanced-moment factor (0 = off, partial)",
        k => k,
    }
}

fn steel_ui(ui: &mut egui::Ui, st: &mut ToolboxState) {
    let lw = theme::form_label_width(ui);
    theme::form_row(ui, lw, tr("Section source"), |ui| {
        ui.radio_value(&mut st.source, 0, tr("Section library"));
        ui.radio_value(&mut st.source, 1, tr("Hand shape"));
        ui.radio_value(&mut st.source, 2, tr("Hand values"));
    });
    if st.source == 0 {
        theme::form_row(ui, lw, tr("Library family"), |ui| {
            egui::ComboBox::from_id_salt("toolbox_family")
                .selected_text(st.family.label())
                .show_ui(ui, |ui| {
                    for f in DbFamily::ALL {
                        if ui.selectable_value(&mut st.family, f, f.label()).changed() {
                            st.designation = f
                                .designations()
                                .first()
                                .map(|s| s.to_string())
                                .unwrap_or_default();
                        }
                    }
                });
        });
        theme::form_row(ui, lw, tr("Designation"), |ui| {
            egui::ComboBox::from_id_salt("toolbox_designation")
                .selected_text(st.designation.clone())
                .show_ui(ui, |ui| {
                    for d in st.family.designations() {
                        ui.selectable_value(&mut st.designation, d.to_string(), *d);
                    }
                });
            if ui.button(tr("Fill section")).clicked() {
                st.fill_from_library();
            }
        });
    }
    let s = &mut st.steel;
    if st.source != 0 {
        theme::form_row(ui, lw, tr("Shape"), |ui| {
            egui::ComboBox::from_id_salt("toolbox_steel_kind")
                .selected_text(tr(s.kind.label()))
                .show_ui(ui, |ui| {
                    for k in [
                        gb50017::ShapeKind::I,
                        gb50017::ShapeKind::Box,
                        gb50017::ShapeKind::Channel,
                        gb50017::ShapeKind::Angle,
                        gb50017::ShapeKind::Tee,
                        gb50017::ShapeKind::Pipe,
                        gb50017::ShapeKind::SolidRect,
                        gb50017::ShapeKind::SolidCircle,
                        gb50017::ShapeKind::Other,
                    ] {
                        ui.selectable_value(&mut s.kind, k, tr(k.label()));
                    }
                });
        });
    }
    row2(
        ui,
        lw,
        "Height h (mm)",
        &mut s.dims.h,
        1.0,
        "Width b (mm)",
        &mut s.dims.b,
        1.0,
    );
    row2(
        ui,
        lw,
        "Web tw (mm)",
        &mut s.dims.tw,
        0.1,
        "Flange tf (mm)",
        &mut s.dims.tf,
        0.1,
    );
    if st.source != 1 {
        row2(
            ui,
            lw,
            "A (mm²)",
            &mut s.a,
            10.0,
            "A net (mm², 0 = A)",
            &mut s.a_net,
            10.0,
        );
        row2(
            ui,
            lw,
            "Ix (mm⁴)",
            &mut s.ix,
            1e5,
            "Iy (mm⁴)",
            &mut s.iy,
            1e5,
        );
        row2(
            ui,
            lw,
            "Wx (mm³)",
            &mut s.wx,
            1e4,
            "Wy (mm³)",
            &mut s.wy,
            1e4,
        );
        theme::form_row(ui, lw, tr("S first moment (mm³, 0 = auto)"), |ui| {
            num(ui, &mut s.s_na, 1e4);
        });
    }
    theme::form_row(ui, lw, tr("Steel grade"), |ui| {
        egui::ComboBox::from_id_salt("toolbox_steel_grade")
            .selected_text(s.grade.clone())
            .show_ui(ui, |ui| {
                for g in ["Q235", "Q355", "Q390", "Q420", "Q460"] {
                    ui.selectable_value(&mut s.grade, g.to_string(), g);
                }
            });
        ui.label(theme::small(tr("Plate thickness (mm, 0 = thickest)")));
        num(ui, &mut s.thickness, 0.5);
    });
    row2(
        ui,
        lw,
        "f override (MPa, 0 = table)",
        &mut s.f,
        1.0,
        "fv override (MPa, 0 = table)",
        &mut s.fv,
        1.0,
    );
    row2(
        ui, lw, "l0x (mm)", &mut s.l0x, 10.0, "l0y (mm)", &mut s.l0y, 10.0,
    );
    row2(
        ui,
        lw,
        "Lateral spacing l1 (mm)",
        &mut s.l1,
        10.0,
        "βb (0 = default)",
        &mut s.beta_b,
        0.01,
    );
    row2(
        ui,
        lw,
        "βmx (0 = default)",
        &mut s.beta_mx,
        0.01,
        "βtx (0 = βmx)",
        &mut s.beta_tx,
        0.01,
    );
    theme::form_row(ui, lw, tr("Buckling curves x / y"), |ui| {
        for (id, v) in [
            ("toolbox_curve_x", &mut s.curve_x),
            ("toolbox_curve_y", &mut s.curve_y),
        ] {
            egui::ComboBox::from_id_salt(id)
                .selected_text(match *v {
                    0 => "a",
                    1 => "b",
                    2 => "c",
                    3 => "d",
                    _ => "auto",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(v, -1, tr("auto"));
                    for (n, l) in [(0, "a"), (1, "b"), (2, "c"), (3, "d")] {
                        ui.selectable_value(v, n, l);
                    }
                });
        }
        ui.checkbox(&mut s.rolled, tr("Rolled section"));
        ui.checkbox(
            &mut s.flange_restrained,
            tr("Compression flange restrained"),
        );
    });
    theme::form_row(ui, lw, tr("Actions"), |ui| {
        ui.label(theme::small(tr("N (kN, tension +)")));
        num(ui, &mut s.n_kn, 10.0);
        ui.label(theme::small(tr("Mx (kN·m)")));
        num(ui, &mut s.mx_knm, 10.0);
    });
    theme::form_row(ui, lw, tr(""), |ui| {
        ui.label(theme::small(tr("My (kN·m)")));
        num(ui, &mut s.my_knm, 10.0);
        ui.label(theme::small(tr("V (kN)")));
        num(ui, &mut s.v_kn, 10.0);
    });
    theme::form_row(ui, lw, tr("Deflection δ/L = 1/n (0 = skip)"), |ui| {
        num(ui, &mut s.defl_den, 10.0);
    });
    theme::section_head(ui, "Torsion / local bearing (T2)");
    row2(
        ui,
        lw,
        "Torque T (kN·m, 0 = skip)",
        &mut s.t_knm,
        1.0,
        "J (mm⁴, 0 = analytic)",
        &mut s.j_mm4,
        1e4,
    );
    row2(
        ui,
        lw,
        "Local load F (kN, 0 = skip)",
        &mut s.local_f_kn,
        10.0,
        "Bearing length a (mm)",
        &mut s.local_a_mm,
        10.0,
    );
    row2(
        ui,
        lw,
        "hy (mm, 0 = tf)",
        &mut s.local_hy_mm,
        1.0,
        "Rail height hR (mm)",
        &mut s.local_hr_mm,
        1.0,
    );
    row2(
        ui,
        lw,
        "Rail inertia IR (mm⁴, 0 = none)",
        &mut s.local_ir_mm4,
        1e4,
        "Flange inertia If (mm⁴, 0 = b·tf³/12)",
        &mut s.local_if_mm4,
        1e4,
    );
    theme::form_row(ui, lw, tr("lz method (§6.1.4)"), |ui| {
        ui.radio_value(&mut s.local_lz_cube, true, tr("Cube-root (6.1.4-2)"));
        ui.radio_value(&mut s.local_lz_cube, false, tr("Simplified (6.1.4-3)"));
    });
    ui.collapsing(tr("T2 coefficients (GUI-editable)"), |ui| {
        let rows = T2Coefficients::provenance();
        theme::coeff_grid(
            ui,
            &rows,
            st.steel.t2.fields_mut(),
            "toolbox_steel_t2_coeff",
            t2_en_label,
        );
    });
    ui.collapsing(tr("Code coefficients (GUI-editable)"), |ui| {
        let rows = gb50017::Coefficients::provenance();
        theme::coeff_grid(
            ui,
            &rows,
            st.steel_coeff.fields_mut(),
            "toolbox_steel_coeff",
            steel_en_label,
        );
    });
}

fn rc_ui(ui: &mut egui::Ui, st: &mut ToolboxState) {
    let lw = theme::form_label_width(ui);
    let s = &mut st.rc;
    theme::form_row(ui, lw, tr("Shape"), |ui| {
        egui::ComboBox::from_id_salt("toolbox_rc_kind")
            .selected_text(tr(s.kind.label()))
            .show_ui(ui, |ui| {
                for k in [
                    gb50010::ShapeKind::Rect,
                    gb50010::ShapeKind::Tee,
                    gb50010::ShapeKind::I,
                    gb50010::ShapeKind::Circular,
                ] {
                    ui.selectable_value(&mut s.kind, k, tr(k.label()));
                }
            });
    });
    row2(
        ui,
        lw,
        "Width b (mm)",
        &mut s.b,
        10.0,
        "Height h (mm)",
        &mut s.h,
        10.0,
    );
    if matches!(s.kind, gb50010::ShapeKind::Tee | gb50010::ShapeKind::I) {
        row2(
            ui,
            lw,
            "Top flange bf (mm)",
            &mut s.bf_top,
            10.0,
            "Top flange hf (mm)",
            &mut s.hf_top,
            5.0,
        );
        row2(
            ui,
            lw,
            "Bottom flange bf (mm)",
            &mut s.bf_bot,
            10.0,
            "Bottom flange hf (mm)",
            &mut s.hf_bot,
            5.0,
        );
    }
    theme::form_row(ui, lw, tr("Concrete grade"), |ui| {
        egui::ComboBox::from_id_salt("toolbox_concrete")
            .selected_text(s.concrete.clone())
            .show_ui(ui, |ui| {
                for g in gb50010::concrete_grades() {
                    ui.selectable_value(&mut s.concrete, g.name.to_string(), g.name);
                }
            });
        ui.label(theme::small(tr("Rebar grade")));
        egui::ComboBox::from_id_salt("toolbox_rebar")
            .selected_text(s.rebar.clone())
            .show_ui(ui, |ui| {
                for g in gb50010::rebar_grades() {
                    ui.selectable_value(&mut s.rebar, g.name.to_string(), g.name);
                }
            });
    });
    row2(
        ui,
        lw,
        "fc override (MPa, 0 = table)",
        &mut s.fc,
        0.1,
        "fy override (MPa, 0 = table)",
        &mut s.fy,
        1.0,
    );
    row2(
        ui,
        lw,
        "As bottom (mm²)",
        &mut s.as_bot,
        10.0,
        "As' top (mm²)",
        &mut s.as_top,
        10.0,
    );
    theme::form_row(ui, lw, tr("Stirrups Av/s (mm²/mm)"), |ui| {
        num(ui, &mut s.av_s, 0.01);
        ui.label(theme::small(tr("dia / legs / spacing (mm)")));
        num(ui, &mut st.stirrup_dia, 1.0);
        num(ui, &mut st.stirrup_legs, 1.0);
        num(ui, &mut st.stirrup_spacing, 10.0);
        if ui.button(tr("Fill Av/s")).clicked() && st.stirrup_spacing > 0.0 {
            s.av_s = st.stirrup_legs * std::f64::consts::PI * st.stirrup_dia.powi(2)
                / 4.0
                / st.stirrup_spacing;
        }
    });
    row2(
        ui,
        lw,
        "Cover (mm)",
        &mut s.cover,
        1.0,
        "Bar diameter (mm)",
        &mut s.bar_dia,
        1.0,
    );
    row2(
        ui,
        lw,
        "as bottom (mm)",
        &mut s.a_s,
        1.0,
        "as' top (mm)",
        &mut s.a_s_top,
        1.0,
    );
    row2(
        ui, lw, "l0x (mm)", &mut s.l0x, 10.0, "l0y (mm)", &mut s.l0y, 10.0,
    );
    theme::form_row(ui, lw, tr("Member length (mm)"), |ui| {
        num(ui, &mut s.length, 10.0);
        ui.checkbox(&mut s.concentrated_shear, tr("Concentrated-load shear"));
    });
    theme::form_row(ui, lw, tr("Actions"), |ui| {
        ui.label(theme::small(tr("N (kN, tension +)")));
        num(ui, &mut s.n_kn, 10.0);
        ui.label(theme::small(tr("M (kN·m, sagging +)")));
        num(ui, &mut s.m_knm, 10.0);
        ui.label(theme::small(tr("V (kN)")));
        num(ui, &mut s.v_kn, 10.0);
    });
    theme::form_row(ui, lw, tr("Serviceability"), |ui| {
        ui.label(theme::small(tr("Nq (kN)")));
        num(ui, &mut s.nq_kn, 10.0);
        ui.label(theme::small(tr("Mq (kN·m)")));
        num(ui, &mut s.mq_knm, 10.0);
        ui.label(theme::small(tr("Mk (kN·m, 0 = Mq)")));
        num(ui, &mut s.mk_knm, 10.0);
    });
    theme::form_row(
        ui,
        lw,
        tr("Elastic deflection δ/L = 1/n (0 = skip)"),
        |ui| {
            num(ui, &mut s.defl_den, 10.0);
        },
    );
    theme::section_head(ui, "Torsion / punching / local bearing (T2, partial)");
    row2(
        ui,
        lw,
        "Torque T (kN·m, 0 = skip)",
        &mut s.t_knm,
        1.0,
        "Astl (mm², 0 = As + As')",
        &mut s.astl,
        10.0,
    );
    theme::form_row(ui, lw, tr("Ast1/s (mm²/mm, 0 = Av/s / 2)"), |ui| {
        num(ui, &mut s.ast1_s, 0.01);
    });
    row2(
        ui,
        lw,
        "Punching Fl (kN, 0 = skip)",
        &mut s.punch_fl_kn,
        10.0,
        "Unbalanced moment (kN·m)",
        &mut s.punch_m_knm,
        10.0,
    );
    row2(
        ui,
        lw,
        "Column cx (mm)",
        &mut s.punch_cx,
        10.0,
        "Column cy (mm)",
        &mut s.punch_cy,
        10.0,
    );
    row2(
        ui,
        lw,
        "Slab h (mm)",
        &mut s.punch_h,
        10.0,
        "Slab h0 (mm, 0 = h − 40)",
        &mut s.punch_h0,
        10.0,
    );
    theme::form_row(ui, lw, tr("Column position"), |ui| {
        ui.radio_value(&mut s.punch_pos, 0, tr("Interior"));
        ui.radio_value(&mut s.punch_pos, 1, tr("Edge"));
        ui.radio_value(&mut s.punch_pos, 2, tr("Corner"));
        ui.label(theme::small(tr("Asv (mm²)")));
        num(ui, &mut s.punch_asv, 10.0);
        ui.label(theme::small(tr("σpc,m (MPa)")));
        num(ui, &mut s.punch_sigma_pc_m, 0.1);
    });
    row2(
        ui,
        lw,
        "Local Fl (kN, 0 = skip)",
        &mut s.local_fl_kn,
        10.0,
        "Al (mm²)",
        &mut s.local_al,
        1000.0,
    );
    row2(
        ui,
        lw,
        "Aln (mm², 0 = Al)",
        &mut s.local_aln,
        1000.0,
        "Ab (mm²)",
        &mut s.local_ab,
        1000.0,
    );
    row2(
        ui,
        lw,
        "Acor (mm², 0 = none)",
        &mut s.local_acor,
        1000.0,
        "ρv indirect (fraction)",
        &mut s.local_rho_v,
        0.001,
    );
    theme::form_row(ui, lw, tr("Indirect fy (MPa, 0 = fyv)"), |ui| {
        num(ui, &mut s.local_fy, 1.0);
    });
    ui.collapsing(tr("T2 coefficients (GUI-editable)"), |ui| {
        let rows = T2Coefficients::provenance();
        theme::coeff_grid(
            ui,
            &rows,
            st.rc.t2.fields_mut(),
            "toolbox_rc_t2_coeff",
            t2_en_label,
        );
    });
    ui.collapsing(tr("Punching coefficients (GUI-editable)"), |ui| {
        let rows = plate_rc::Coefficients::provenance();
        let fields: Vec<(&'static str, &mut f64)> = st
            .plate_coeff
            .fields_mut()
            .into_iter()
            .filter(|(k, _)| k.starts_with("punching_"))
            .collect();
        theme::coeff_grid(
            ui,
            &rows,
            fields,
            "toolbox_punching_coeff",
            punching_en_label,
        );
    });
    ui.collapsing(tr("Code coefficients (GUI-editable)"), |ui| {
        let rows = gb50010::Coefficients::provenance();
        theme::coeff_grid(
            ui,
            &rows,
            st.rc_coeff.fields_mut(),
            "toolbox_rc_coeff",
            rc_en_label,
        );
    });
}

fn result_ui(ui: &mut egui::Ui, r: &ToolboxResult) {
    ui.separator();
    theme::section_head(ui, "Check results");
    ui.label(theme::small(trs(r.input_echo.clone())));
    egui::Grid::new("toolbox_rows")
        .num_columns(6)
        .striped(true)
        .spacing([10.0, 4.0])
        .show(ui, |ui| {
            for h in ["Check", "Clause", "Ratio", "Demand", "Capacity", "Result"] {
                ui.strong(tr(h));
            }
            ui.end_row();
            for row in &r.rows {
                ui.label(theme::body(tr(row.row.label())));
                match &row.governing {
                    Some(c) => {
                        ui.label(trs(c.clause));
                        let color = if c.ok() {
                            egui::Color32::from_rgb(0x2e, 0x9e, 0x5b)
                        } else {
                            egui::Color32::from_rgb(0xc0, 0x39, 0x2b)
                        };
                        ui.label(
                            egui::RichText::new(format!("{:.3}", c.ratio))
                                .color(color)
                                .strong(),
                        );
                        ui.label(fmt_num(c.demand));
                        ui.label(fmt_num(c.capacity));
                        ui.label(if c.ok() { "OK" } else { "NG" });
                    }
                    None => {
                        ui.label("—");
                        ui.label("—");
                        ui.label("—");
                        ui.label("—");
                        ui.label(theme::small(tr(row.note)));
                    }
                }
                ui.end_row();
            }
        });
    for w in &r.warnings {
        theme::warning_row(ui, &trs(w.clone()));
    }
    ui.collapsing(tr("All checks"), |ui| {
        egui::Grid::new("toolbox_all_checks")
            .num_columns(5)
            .striped(true)
            .spacing([10.0, 4.0])
            .show(ui, |ui| {
                for c in &r.checks {
                    ui.label(theme::small(tr(c.label)));
                    ui.label(trs(c.clause));
                    ui.label(format!("{:.3}", c.ratio));
                    ui.label(format!("{} / {}", fmt_num(c.demand), fmt_num(c.capacity)));
                    ui.label(theme::small(
                        c.detail
                            .iter()
                            .map(|(k, v)| format!("{k}={v:.3}"))
                            .collect::<Vec<_>>()
                            .join(", "),
                    ));
                    ui.end_row();
                }
            });
    });
}

pub fn show_windows(app: &mut ViewportApp, ctx: &egui::Context) {
    if !app.toolbox.open {
        return;
    }
    let mut open = true;
    let id = egui::Id::unique("nx_toolbox");
    egui::Window::new(tr("Structural Toolbox"))
        .id(id)
        .collapsible(true)
        .resizable(true)
        .default_width(760.0)
        .default_height(720.0)
        .dockable(ctx, id, tr("Structural Toolbox"))
        .open(&mut open)
        .show_scrolled_ro(ctx, |ui| {
            let st = &mut app.toolbox;
            ui.horizontal(|ui| {
                theme::section_head(ui, "Structural Toolbox");
                theme::partial_badge(ui);
            });
            ui.label(theme::small(tr(
                "Standalone section checks, independent of the current model. Units: mm, kN, kN·m, MPa (the model itself is SI). Axial tension/compression, bending, shear, combined (incl. bending–shear–torsion), stability, crack width, deflection, torsion, punching, local bearing — steel GB 50017 / RC GB 50010, same formulas as the design modules; partial coefficients are labelled and GUI-editable.",
            )));
            ui.horizontal(|ui| {
                ui.radio_value(&mut st.system, 0, tr("Steel GB 50017"));
                ui.radio_value(&mut st.system, 1, tr("RC GB 50010"));
            });
            ui.separator();
            if st.system == 0 {
                steel_ui(ui, st);
            } else {
                rc_ui(ui, st);
            }
            ui.separator();
            ui.horizontal(|ui| {
                if theme::footer_button(ui, "Calculate", true, true) {
                    st.calculate();
                }
                if let Some(r) = &st.result {
                    if ui.button(tr("Copy Markdown report")).clicked() {
                        ui.ctx().copy_text(r.report_markdown());
                    }
                }
            });
            if let Some(e) = &st.error {
                theme::warning_row(ui, &trs(e.clone()));
            }
            if let Some(r) = &st.result {
                result_ui(ui, r);
            }
            let _ = ToolboxRow::ALL;
        });
    if !open {
        app.toolbox.open = false;
    }
}

/// Demand/capacity display: plain decimals, scientific for the
/// N·mm-scale RC values so the grid stays readable.
fn fmt_num(v: f64) -> String {
    if v.abs() >= 1.0e7 {
        format!("{v:.3e}")
    } else if v.abs() >= 100.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.4}")
    }
}

/// Debug screenshot hook: `NX_TOOLBOX_DEMO=1` opens the toolbox
/// (steel, calculated), `=2` the RC side, `=3` steel torsion +
/// local bearing, `=4` RC torsion + punching + local bearing.
#[cfg(debug_assertions)]
pub(crate) fn apply_demo(app: &mut ViewportApp) {
    match std::env::var("NX_TOOLBOX_DEMO").as_deref() {
        Ok("1") => {
            app.open_toolbox();
            app.toolbox.calculate();
        }
        Ok("2") => {
            app.open_toolbox();
            app.toolbox.system = 1;
            app.toolbox.calculate();
        }
        Ok("3") => {
            app.open_toolbox();
            app.toolbox.steel.t_knm = 5.0;
            app.toolbox.steel.local_f_kn = 500.0;
            app.toolbox.calculate();
        }
        Ok("4") => {
            app.open_toolbox();
            app.toolbox.system = 1;
            app.toolbox.rc.t_knm = 20.0;
            app.toolbox.rc.punch_fl_kn = 600.0;
            app.toolbox.rc.punch_asv = 1000.0;
            app.toolbox.rc.local_fl_kn = 1500.0;
            app.toolbox.rc.local_rho_v = 0.01;
            app.toolbox.rc.local_acor = 180000.0;
            app.toolbox.calculate();
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t2_rows_labelled_and_translated() {
        assert_eq!(ToolboxRow::ALL.len(), 11);
        for row in ToolboxRow::ALL {
            assert!(
                apus::i18n::zh(row.label()).is_some(),
                "missing zh for toolbox row {:?}",
                row.label()
            );
        }
    }

    #[test]
    fn steel_coeff_labels_and_zh() {
        for r in gb50017::Coefficients::provenance() {
            assert_ne!(
                steel_en_label(r.key),
                r.key,
                "no English label for {}",
                r.key
            );
            assert!(
                apus::i18n::zh(steel_en_label(r.key)).is_some(),
                "no Chinese label for {}",
                r.key
            );
        }
    }

    #[test]
    fn default_state_calculates_both_systems() {
        let mut st = ToolboxState::default();
        st.calculate();
        assert!(st.error.is_none(), "{:?}", st.error);
        assert_eq!(st.result.as_ref().unwrap().rows.len(), 11);
        st.system = 1;
        st.calculate();
        assert!(st.error.is_none(), "{:?}", st.error);
        assert_eq!(st.result.as_ref().unwrap().rows.len(), 11);
    }
}
