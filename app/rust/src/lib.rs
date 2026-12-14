//! The bridge between the Flutter app and `syncmax-app`. Everything the
//! UI may do is in `api`; flutter_rust_bridge generates the Dart side.

pub mod api;
mod frb_generated;
