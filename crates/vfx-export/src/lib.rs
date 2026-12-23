//! Turns what solvers give into files for games and film.
//!
//! So far these are smoke and fire as OpenVDB ([`Smoke`]), and picture sheets: [`Shots`] takes pictures of an effect without anything
//! behind it at the steps that [`Shot`] tells, [`Fit`] finds out how near the eye can go, and [`Sheet`] lays the pictures next
//! to each other.

mod sheet;
mod shots;
mod vdb;

pub use sheet::{Fit, Sheet, Shots};
pub use shots::{Shot, mix};
pub use vdb::{Smoke, Up};
