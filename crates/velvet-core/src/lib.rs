//! Velvet core: domain rules and engine over TaskChampion.

pub mod account;
pub mod agenda;
mod current;
pub mod engine;
pub mod error;
pub mod export;
pub mod import_google;
pub mod index;
pub mod iter;
pub mod join;
pub mod key;
pub mod keys;
pub mod model;
pub mod order;
pub mod pairing;
pub mod record;
pub mod reminders;
#[cfg(feature = "native")]
pub mod repair;
pub mod repeat;
pub(crate) mod restore;
pub mod rotation;
pub mod search;
pub mod store;
pub mod strength;
pub mod successor;
pub mod sync;
pub mod tags;
pub mod taskwarrior;
mod timed;
#[cfg(feature = "ts")]
pub mod ts;
pub mod tw_json;
pub mod views;
#[cfg(feature = "native")]
pub mod waiting;

pub use error::{Result, VelvetError};
pub use model::*;

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
