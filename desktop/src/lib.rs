//! Couchlab desktop core: talks to Android TV devices over adb, measures,
//! reports, and applies reversible changes. The CLI (`main.rs`) and the local
//! web UI (`server.rs`) are thin layers over these modules.

// Collapsing these needs let-chains (Rust 1.88); the crate supports 1.85.
#![allow(clippy::collapsible_if)]

pub mod adb;
pub mod bench;
pub mod capabilities;
pub mod companion;
pub mod diagnosis;
pub mod ident;
pub mod instance;
pub mod inventory;
pub mod optimizer;
pub mod platform_tools;
pub mod protect;
pub mod repair;
pub mod report;
pub mod scan;
pub mod server;
pub mod snapshot;
pub mod stats;
pub mod store;
pub mod unzip;

use adb::{Adb, AdbError};
use ident::Serial;

/// Pick the device to work with: the requested serial, or the only usable
/// device. Fails with a message that tells the user what to do.
pub fn select_device(adb: &Adb, requested: Option<&Serial>) -> Result<Adb, AdbError> {
    let devices = adb.devices()?;
    let pick = match requested {
        Some(s) => {
            devices.iter().find(|d| &d.serial == s).ok_or_else(|| AdbError::Device(format!("{s} is not connected.")))?
        }
        None => {
            let usable: Vec<_> = devices.iter().filter(|d| d.usable()).collect();
            match usable.as_slice() {
                [one] => *one,
                [] => {
                    let hint = devices.iter().find_map(|d| d.state_help()).unwrap_or(
                        "No TV is connected. Turn on USB debugging or network debugging on the TV, then connect it.",
                    );
                    return Err(AdbError::Device(hint.into()));
                }
                many => {
                    let list: Vec<_> = many.iter().map(|d| d.serial.to_string()).collect();
                    return Err(AdbError::Device(format!(
                        "Several devices are connected ({}); choose one.",
                        list.join(", ")
                    )));
                }
            }
        }
    };
    if let Some(help) = pick.state_help() {
        return Err(AdbError::Device(help.into()));
    }
    Ok(adb.with_serial(pick.serial.clone()))
}
