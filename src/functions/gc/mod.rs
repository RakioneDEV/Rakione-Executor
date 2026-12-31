// SPDX-License-Identifier: AGPL-3.0-or-later
#[cfg(target_os = "linux")]
pub(crate) mod getgc;
#[cfg(target_os = "linux")]
pub(crate) mod filtergc;
