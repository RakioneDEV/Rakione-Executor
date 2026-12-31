// SPDX-License-Identifier: AGPL-3.0-or-later
pub mod lz4;

#[cfg(target_os = "linux")]
pub(crate) mod api;
#[cfg(target_os = "linux")]
pub(crate) mod aes;
