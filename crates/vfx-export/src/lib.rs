//! Turns what solvers give into files for games and film.
//!
//! So far these are picture sheets: [`Shots`] takes pictures of an effect without anything
//! behind it, [`Fit`] finds out how near the eye can go, and [`Sheet`] lays the pictures next
//! to each other.

mod sheet;

pub use sheet::{Fit, Sheet, Shots};
