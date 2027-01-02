// SPDX-License-Identifier: GPL-3.0-or-later
//! Proof that an upgrade from 9.x keeps the archive, and that the viewer still answers alike.
//!
//! The released Python versions give the expected result. [`oracle`] runs the few calls
//! that need their code. Everything else, and every verdict, is here.
#![cfg(unix)]

pub mod answers;
pub mod archive;
pub mod compare;
pub mod dump;
pub mod files;
pub mod fixture;
pub mod images;
pub mod json;
pub mod migrations;
pub mod openapi;
pub mod oracle;
pub mod peer;
pub mod run;
pub mod schema;
pub mod search;
pub mod shapes;
pub mod time;
pub mod viewers;
