//! Typed `EditPlan` playbook subsystem (store, builder, revision diff, gate).

pub mod build;
pub mod gate;
pub mod revise;
pub mod store;

pub use gate::check_render_gate;
