//! Centre workspace: the 3-D viewport.
//!
//! U2 de-duplication: the classic shell's centre Analysis / Results
//! pages were removed (they mirrored the right-panel Analysis section
//! and the Table window).  The centre is always the viewport; the
//! Table pane sits beside it as a switchable dock tab (see
//! `ui::dock::default_state`), and analysis controls live in the
//! Properties pane.  [`WorkModule`](super::module::WorkModule) still
//! selects the inspector sections and stays in sync with the Ribbon.

use egui;

use crate::ViewportApp;

/// Draw the centre workspace (the viewport).
pub fn show_center_workspace(app: &mut ViewportApp, ui: &mut egui::Ui) {
    super::frametime::timed("viewport", || super::viewport::show_viewport(app, ui));
}
