//! Routines: person-owned definitions of work an agent does on a schedule,
//! fired by Hutch's one scheduler (`scheduler/routine_runner.rs`) and
//! recorded in its one record store.

mod extras_parse;
pub mod model;
pub mod schedule_parse;
pub mod steps_parse;
pub mod store;
pub mod timing;

#[cfg(test)]
mod tests;
