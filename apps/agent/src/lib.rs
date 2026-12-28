// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

pub mod audit;
pub mod desktop;
mod host_runtime;
#[cfg(windows)]
mod launcher;
#[cfg(windows)]
mod pipe;
pub mod policy;
pub mod protocol;
pub mod sas;
pub mod service;
#[cfg(windows)]
mod trusted;
pub mod unattended;
#[cfg(windows)]
pub mod windows_service;
