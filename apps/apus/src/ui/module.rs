//! MIDAS-style work modules (U2 removed the module tab strip;
//! the Ribbon tab drives the module).
//!
//! A [`WorkModule`] is the coarse-grained task the user is currently
//! performing.  The active module selects which inspector sections are
//! shown.  Modules are *not* documents — there is still exactly one model.

/// The active work module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkModule {
    /// Geometry, materials and support editing.
    #[default]
    Model,
    /// Section builder (placeholder — implemented in a later task).
    Section,
    /// Nodal and member load editing.
    Load,
    /// Solve trigger and solver options.
    Analysis,
    /// Result display controls.
    Results,
}

impl WorkModule {
    /// Short label (command id / palette).
    pub const fn label(self) -> &'static str {
        match self {
            WorkModule::Model => "Model",
            WorkModule::Section => "Section",
            WorkModule::Load => "Load",
            WorkModule::Analysis => "Analysis",
            WorkModule::Results => "Results",
        }
    }
}
