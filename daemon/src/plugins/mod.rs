//! The plugin adapter. ZeroClaw is the plugin host: it loads, signs, checks
//! and runs WebAssembly components, and Hutch never loads one itself. This
//! adapter finds out whether the engine Hutch runs has that host, lists a
//! registry the person names, says what each plugin would need before it may
//! run, and keeps ZeroClaw's plugin settings closed.
//!
//! The pinned ZeroClaw 0.9.0 is built with its default features, which leave
//! out `plugins-wasm`, so there is no `zeroclaw plugin` command and no host.
//! Every step that needs one answers `plugin_host_unavailable`.

pub mod catalog;
pub mod host;
pub mod ops;
pub mod policy;
pub mod trust;
