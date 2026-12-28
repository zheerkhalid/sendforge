//! SendForge: files, photos and text between a phone and this PC, over the
//! local network, with nothing to install on the phone.

#![allow(clippy::type_complexity, clippy::too_many_arguments)]

pub mod cli;
pub mod clip;
pub mod clock;
pub mod config;
pub mod firewall;
pub mod hotspot;
pub mod http;
pub mod hub;
pub mod names;
pub mod nets;
pub mod secret;
pub mod selftest;
pub mod server;
pub mod shell;
pub mod single;
pub mod store;
pub mod sys;
pub mod thumbs;
pub mod ui;
pub mod wifi;
pub mod zipper;
