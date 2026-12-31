// SPDX-License-Identifier: AGPL-3.0-or-later
pub mod web_id;

#[cfg(target_os = "linux")]
pub(crate) mod client;
#[cfg(target_os = "linux")]
pub mod spoof;
#[cfg(target_os = "linux")]
pub(crate) mod api;
