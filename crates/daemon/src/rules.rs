//! Network and power rules per folder (D29): "not on mobile data", "not on
//! metered connections" and "only while charging". A folder whose rule is
//! unmet waits through the same gate as a paused folder (D25), so a rule
//! that breaks mid-transfer leaves the folder as a pause or a crash would.
//!
//! The platform reports what the device is on ([`Facts`]) into one shared
//! [`Conditions`]; every folder's gate reads it. Windows reads it here
//! ([`follow_system`]); Android pushes it from Kotlin over JNI.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// What a folder needs before it syncs on this device. Absent fields read
/// as off, so a config written before D29 loads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rules {
    /// Wait while the device is on mobile data (cellular). A metered
    /// Wi-Fi, such as a phone's hotspot, is allowed.
    #[serde(default)]
    pub no_mobile_data: bool,
    /// Wait while the connection is metered: mobile data, a hotspot, or a
    /// network the user marked as metered.
    #[serde(default)]
    pub no_metered: bool,
    /// Wait while the device runs on battery.
    #[serde(default)]
    pub only_charging: bool,
}

const MOBILE_DATA: u8 = 1;
const METERED: u8 = 2;
const ON_BATTERY: u8 = 4;
/// No reading yet: every rule counts as unmet.
const UNKNOWN: u8 = 0x80;

impl Rules {
    /// What a folder with no saved rules gets on this device. A phone
    /// waits for Wi-Fi (ARCHITECTURE, "Rules the user sets"); a PC syncs
    /// on any network and power.
    pub fn platform_default() -> Self {
        if cfg!(target_os = "android") {
            Self {
                no_mobile_data: true,
                ..Self::default()
            }
        } else {
            Self::default()
        }
    }

    pub fn any(self) -> bool {
        self.bits() != 0
    }

    /// The rules every one of `all` has: what a background job may wait
    /// for without leaving any of them behind. None of `all` gives none.
    pub fn common(all: impl IntoIterator<Item = Rules>) -> Rules {
        let mut it = all.into_iter();
        let Some(first) = it.next() else {
            return Rules::default();
        };
        it.fold(first, |a, b| Rules {
            no_mobile_data: a.no_mobile_data && b.no_mobile_data,
            no_metered: a.no_metered && b.no_metered,
            only_charging: a.only_charging && b.only_charging,
        })
    }

    fn bits(self) -> u8 {
        (if self.no_mobile_data { MOBILE_DATA } else { 0 })
            | (if self.no_metered { METERED } else { 0 })
            | (if self.only_charging { ON_BATTERY } else { 0 })
    }

    fn from_bits(b: u8) -> Self {
        Self {
            no_mobile_data: b & MOBILE_DATA != 0,
            no_metered: b & METERED != 0,
            only_charging: b & ON_BATTERY != 0,
        }
    }
}

/// What the device is on now, as the OS reports it. With no network at
/// all, both network fields are false: nothing syncs anyway.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Facts {
    /// The connection in use is cellular.
    pub mobile_data: bool,
    /// The connection in use is metered (mobile data is too).
    pub metered: bool,
    /// No charger or AC power.
    pub on_battery: bool,
}

impl Facts {
    fn bits(self) -> u8 {
        (if self.mobile_data { MOBILE_DATA } else { 0 })
            | (if self.metered { METERED } else { 0 })
            | (if self.on_battery { ON_BATTERY } else { 0 })
    }

    /// The same facts as Android's `Conditions.kt` packs them for JNI.
    pub fn from_bits(b: u8) -> Self {
        Self {
            mobile_data: b & MOBILE_DATA != 0,
            metered: b & METERED != 0,
            on_battery: b & ON_BATTERY != 0,
        }
    }
}

/// Why a folder waits, in the order the card names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    /// The OS has not reported the network and power state yet.
    Checking,
    /// On mobile data; the folder needs Wi-Fi (or a wired network).
    Wifi,
    /// On a metered connection.
    Unmetered,
    /// On battery.
    Charging,
}

/// The device's current facts, shared by every folder's gate. Starts
/// unknown, so a folder with a rule waits until the first reading: a
/// phone on mobile data must not sync a Wi-Fi-only folder in the moment
/// before Android answers.
#[derive(Debug)]
pub struct Conditions {
    bits: AtomicU8,
}

impl Default for Conditions {
    fn default() -> Self {
        Self {
            bits: AtomicU8::new(UNKNOWN),
        }
    }
}

impl Conditions {
    pub fn set(&self, f: Facts) {
        self.bits.store(f.bits(), Ordering::SeqCst);
    }

    /// The latest reading, or None before the first one.
    pub fn facts(&self) -> Option<Facts> {
        let b = self.bits.load(Ordering::SeqCst);
        (b & UNKNOWN == 0).then(|| Facts::from_bits(b))
    }

    /// What `rules` wait for now; empty means the folder may sync.
    pub fn waits(&self, rules: Rules) -> Vec<Wait> {
        let need = rules.bits();
        let now = self.bits.load(Ordering::SeqCst);
        if need == 0 {
            return Vec::new();
        }
        if now & UNKNOWN != 0 {
            return vec![Wait::Checking];
        }
        let unmet = Rules::from_bits(need & now);
        let mut w = Vec::new();
        if unmet.no_mobile_data {
            w.push(Wait::Wifi);
        }
        // On mobile data, "Waiting for Wi-Fi" already says it.
        if unmet.no_metered && !unmet.no_mobile_data {
            w.push(Wait::Unmetered);
        }
        if unmet.only_charging {
            w.push(Wait::Charging);
        }
        w
    }

    /// A rule of `rules` is unmet (or cannot be checked yet).
    pub fn blocks(&self, rules: Rules) -> bool {
        let need = rules.bits();
        need != 0 && (self.bits.load(Ordering::SeqCst) & (need | UNKNOWN)) != 0
    }
}

/// How often the Windows reader looks again. A switch to a hotspot can
/// cost up to this much metered traffic (A: a few seconds of a sync is
/// small next to what the rule saves; events would close the gap).
pub const SYSTEM_POLL: Duration = Duration::from_secs(5);

/// Keep `c` current from the OS until `stop` is set: read once now, then
/// every [`SYSTEM_POLL`] on a thread. Refused where Syncmax cannot read
/// the state itself (Android pushes it from Kotlin instead), so a caller
/// can say that folders with rules will wait.
pub fn follow_system(c: Arc<Conditions>, stop: Arc<AtomicBool>) -> Result<(), String> {
    c.set(read_system()?);
    std::thread::Builder::new()
        .name("syncmax-conditions".into())
        .spawn(move || {
            let mut last_error = None;
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(SYSTEM_POLL);
                match read_system() {
                    Ok(f) => {
                        c.set(f);
                        last_error = None;
                    }
                    // Keep the last reading; say so once per new error.
                    Err(e) if last_error.as_ref() != Some(&e) => {
                        syncmax_types::log!("cannot read the network and power state", "{e}");
                        last_error = Some(e);
                    }
                    Err(_) => {}
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// The OS's answer now: the internet connection's cost and type, and
/// whether a power supply is present. Safe WinRT calls through the
/// `windows` crate, which iroh already builds (D29).
#[cfg(windows)]
pub fn read_system() -> Result<Facts, String> {
    use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
    use windows::System::Power::{PowerManager, PowerSupplyStatus};

    let err = |what: &str, e: windows::core::Error| format!("{what}: {e}");
    let on_battery = PowerManager::PowerSupplyStatus().map_err(|e| err("power supply", e))?
        == PowerSupplyStatus::NotPresent;
    // No internet profile: offline, so nothing syncs over the internet;
    // a LAN peer is not metered.
    let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() else {
        return Ok(Facts {
            on_battery,
            ..Facts::default()
        });
    };
    let mobile_data = profile
        .IsWwanConnectionProfile()
        .map_err(|e| err("connection type", e))?;
    let cost = profile
        .GetConnectionCost()
        .map_err(|e| err("connection cost", e))?;
    let kind = cost.NetworkCostType().map_err(|e| err("cost type", e))?;
    // Windows' own rule for "metered": a fixed or variable cost, or a
    // roaming or over-limit connection.
    let metered = mobile_data
        || kind == NetworkCostType::Fixed
        || kind == NetworkCostType::Variable
        || cost.Roaming().unwrap_or(false)
        || cost.OverDataLimit().unwrap_or(false);
    Ok(Facts {
        mobile_data,
        metered,
        on_battery,
    })
}

#[cfg(not(windows))]
pub fn read_system() -> Result<Facts, String> {
    Err("this system has no network and power reader; folders with rules wait".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIFI: Facts = Facts {
        mobile_data: false,
        metered: false,
        on_battery: false,
    };

    fn rules(m: bool, d: bool, c: bool) -> Rules {
        Rules {
            no_mobile_data: m,
            no_metered: d,
            only_charging: c,
        }
    }

    #[test]
    fn a_folder_with_rules_waits_until_the_first_reading() {
        let c = Conditions::default();
        assert_eq!(c.waits(rules(false, false, true)), vec![Wait::Checking]);
        assert!(c.blocks(rules(true, false, false)));
        // No rules: unknown does not matter.
        assert!(c.waits(Rules::default()).is_empty());
        assert!(!c.blocks(Rules::default()));
        c.set(WIFI);
        assert_eq!(c.facts(), Some(WIFI));
        assert!(!c.blocks(rules(true, true, true)));
    }

    #[test]
    fn each_rule_waits_for_its_own_fact() {
        let c = Conditions::default();
        let all = rules(true, true, true);
        c.set(Facts {
            mobile_data: true,
            metered: true,
            on_battery: true,
        });
        assert_eq!(c.waits(all), vec![Wait::Wifi, Wait::Charging]);
        c.set(Facts {
            metered: true,
            ..WIFI
        });
        assert_eq!(c.waits(all), vec![Wait::Unmetered]);
        assert!(
            c.waits(rules(true, false, true)).is_empty(),
            "hotspot is Wi-Fi"
        );
        assert!(c.blocks(all));
        c.set(Facts {
            on_battery: true,
            ..WIFI
        });
        assert_eq!(c.waits(all), vec![Wait::Charging]);
        assert!(!c.blocks(rules(true, true, false)));
    }

    #[test]
    fn a_job_needs_only_what_every_folder_needs() {
        assert_eq!(Rules::common([]), Rules::default());
        let a = rules(true, false, true);
        let b = rules(true, true, false);
        assert_eq!(Rules::common([a, b]), rules(true, false, false));
        assert_eq!(Rules::common([a]), a);
    }

    #[test]
    fn rules_absent_from_a_config_read_as_off() {
        let r: Rules = serde_json::from_str("{}").unwrap();
        assert_eq!(r, Rules::default());
        let r: Rules = serde_json::from_str(r#"{"only_charging":true}"#).unwrap();
        assert_eq!(r, rules(false, false, true));
    }

    #[test]
    fn facts_cross_jni_as_bits() {
        for b in 0..8 {
            assert_eq!(Facts::from_bits(b).bits(), b);
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_answers() {
        // The dev machine is on some network and some power; the call
        // must work without COM set up by the caller.
        read_system().unwrap();
    }
}
