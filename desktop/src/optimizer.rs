//! Planning, applying, and restoring reversible device changes.
//!
//! Invariants:
//! * Analysis (`plan`) only reads.
//! * Before a change is made, its prior state is written to the journal on
//!   disk. A crash between "journal written" and "change made" leaves an
//!   entry marked `pending`, which restore treats as possibly applied.
//! * Every apply and restore is verified by reading the state back; the
//!   journal records whether verification succeeded.
//! * Restore refuses to overwrite a value that something else changed after
//!   Couchlab did, and says so instead.

use crate::adb::{Adb, AdbError};
use crate::capabilities::{self, CapabilityId, Status};
use crate::ident::{Component, Namespace, PackageName, SettingKey, sh_quote};
use crate::inventory::{COUCHLAB_TV_PACKAGE, parse_package_list, parse_resolved_component};
use crate::protect;
use crate::snapshot::Snapshot;
use crate::store::{Kind, Store, iso8601, new_id, unix_now};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Change {
    /// `pm disable-user --user 0`; the package stays installed and can be re-enabled.
    DisablePackage {
        package: PackageName,
    },
    SetSetting {
        namespace: Namespace,
        key: SettingKey,
        value: String,
    },
    /// `pm set-home-activity` (experimental; only offered when the device's pm supports it).
    SetHomeActivity {
        component: Component,
    },
    /// `am kill-all`: one-time, nothing to restore.
    CloseBackgroundApps,
    /// `pm enable`: turns a disabled app back on (journaled like any change).
    EnablePackage {
        package: PackageName,
    },
}

impl Change {
    pub fn describe(&self) -> String {
        match self {
            Change::DisablePackage { package } => format!("Disable {package}"),
            Change::EnablePackage { package } => format!("Enable {package}"),
            Change::SetSetting { namespace, key, value } => {
                format!("Set {} {} = {value}", namespace.as_str(), key.as_str())
            }
            Change::SetHomeActivity { component } => format!("Make {component} the home screen"),
            Change::CloseBackgroundApps => "Close apps running in the background".into(),
        }
    }
}

/// State observed before a change, sufficient to undo it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Prior {
    PackageEnabled {
        enabled: bool,
    },
    /// `None` = the key did not exist (`settings get` printed `null`).
    Setting {
        value: Option<String>,
    },
    Home {
        component: Option<Component>,
    },
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanItem {
    pub change: Change,
    pub summary: String,
    pub prior: Option<Prior>,
    /// `Some(reason)` when Couchlab will not apply this change.
    pub blocked: Option<String>,
    /// Already in the requested state; applying would be a no-op.
    pub no_op: bool,
    /// A restriction or experimental status the user should know about.
    #[serde(default)]
    pub note: Option<String>,
    /// False for one-time actions with nothing to restore.
    #[serde(default = "yes")]
    pub reversible: bool,
    pub risk: Risk,
    pub explanation: String,
    pub restore: String,
}

/// Lines of `query-activities --brief` that are components.
pub fn parse_components(out: &str) -> Vec<Component> {
    out.lines().filter_map(|l| Component::parse(l.trim()).ok()).collect()
}

fn read_setting(adb: &Adb, ns: Namespace, key: &SettingKey) -> Result<Option<String>, AdbError> {
    let v = adb.shell(&format!("settings get {} {}", ns.as_str(), key.as_str()))?;
    let v = v.trim_end_matches('\n').to_string();
    Ok(if v == "null" { None } else { Some(v) })
}

/// Settings values Couchlab writes are restricted to a conservative charset
/// even though they are quoted, so a journal can never carry a payload.
fn valid_setting_value(v: &str) -> bool {
    !v.is_empty() && v.len() <= 256 && v.chars().all(|c| c.is_ascii_alphanumeric() || "._/:-".contains(c))
}

type CurrentSettings = HashMap<(Namespace, String), Option<String>>;

fn plan_one(view: &Snapshot, caps: &capabilities::Report, current: &CurrentSettings, change: Change) -> PlanItem {
    let summary = change.describe();
    match &change {
        Change::DisablePackage { package } => {
            let installed = view.installed.contains(package);
            let enabled = installed && !view.disabled.contains(package);
            let is_system = view.system.contains(package);
            let blocked = if !installed {
                Some("Not installed on this device.".to_string())
            } else if let Some(reason) = protect::static_reason(package) {
                Some(format!("Protected: {reason}."))
            } else if view.home.as_ref().is_some_and(|h| h.package() == package) {
                Some("This is the current home screen. Choose another home app first.".into())
            } else if view.ime_package.as_ref() == Some(package) {
                Some("This is the active keyboard.".into())
            } else {
                None
            };
            let (risk, explanation) = if !is_system {
                (
                    Risk::Low,
                    "A user-installed app. Disabling hides it and stops it from running; its data is kept.".to_string(),
                )
            } else if view.tv_launchable.contains(package) {
                (
                    Risk::Medium,
                    "A pre-installed app with its own home-screen entry. Disabling hides it and stops its \
                     background work. Other system features rarely depend on such apps, but Couchlab has not \
                     reviewed this package for your model."
                        .to_string(),
                )
            } else {
                (
                    Risk::High,
                    "A pre-installed background component with no home-screen entry. Its purpose cannot be \
                     determined from the device, and other features may depend on it. Measure before and \
                     after, and restore if anything misbehaves."
                        .to_string(),
                )
            };
            PlanItem {
                change: change.clone(),
                summary,
                prior: installed.then_some(Prior::PackageEnabled { enabled }),
                blocked,
                no_op: installed && !enabled,
                note: (view_is_fire(caps) && is_system).then(|| caps.get(CapabilityId::PackageDisable).reason.clone()),
                reversible: true,
                risk,
                explanation,
                restore: "The app is enabled again.".into(),
            }
        }
        Change::SetSetting { namespace, key, value } => {
            let current = current.get(&(*namespace, key.as_str().to_string())).cloned().flatten();
            let screensaver_key = key.as_str().starts_with("screensaver_");
            let saver = caps.get(CapabilityId::Screensaver);
            let blocked = if !valid_setting_value(value) {
                Some("Value contains unsupported characters.".to_string())
            } else if let Err(why) = reviewed_setting(*namespace, key.as_str(), value) {
                Some(why)
            } else if screensaver_key && !caps.usable(CapabilityId::Screensaver) {
                Some(saver.reason.clone())
            } else {
                None
            };
            let note = (screensaver_key && saver.status == Status::Limited).then(|| saver.reason.clone());
            PlanItem {
                change: change.clone(),
                summary,
                no_op: current.as_deref() == Some(value.as_str()),
                prior: Some(Prior::Setting { value: current }),
                blocked,
                note,
                reversible: true,
                risk: Risk::Low,
                explanation: setting_explanation(key.as_str()),
                restore: "The previous value is written back (or the key deleted if it did not exist).".into(),
            }
        }
        Change::SetHomeActivity { component } => {
            let home_cap = caps.get(CapabilityId::HomeScreen);
            let blocked = if home_cap.status == Status::Unavailable {
                Some(home_cap.reason.clone())
            } else if !view.supports_set_home {
                Some("This device's package manager has no set-home-activity command.".to_string())
            } else if component.package().as_str() != COUCHLAB_TV_PACKAGE {
                Some("Only the Couchlab TV home screen can be selected from here.".into())
            } else if !view.home_candidates.contains(component) {
                Some(
                    "Couchlab is not offered as a home screen yet. On the TV open Couchlab → Settings → \
                     'Offer Couchlab as home screen' first."
                        .into(),
                )
            } else {
                None
            };
            PlanItem {
                change: change.clone(),
                summary,
                no_op: view.home.as_ref() == Some(component),
                prior: Some(Prior::Home { component: view.home.clone() }),
                blocked,
                note: Some(home_cap.reason.clone()),
                reversible: true,
                risk: Risk::Medium,
                explanation: "Pressing Home opens Couchlab. The original launcher stays installed and enabled. \
                              Some Google TV builds re-select their own launcher after updates; the restore \
                              step and the TV's own Settings → Apps → Default apps can undo this."
                    .into(),
                restore: "The previous home activity is selected again.".into(),
            }
        }
        Change::EnablePackage { package } => {
            let installed = view.installed.contains(package);
            let enabled = installed && !view.disabled.contains(package);
            PlanItem {
                change: change.clone(),
                summary,
                prior: installed.then_some(Prior::PackageEnabled { enabled }),
                blocked: (!installed).then(|| "Not installed on this device.".to_string()),
                no_op: enabled,
                note: None,
                reversible: true,
                risk: Risk::Low,
                explanation: "Turns the app back on. It appears on the home screen again and may run in the \
                              background as before."
                    .into(),
                restore: "The app is disabled again.".into(),
            }
        }
        Change::CloseBackgroundApps => PlanItem {
            change: change.clone(),
            summary,
            prior: None,
            blocked: None,
            no_op: false,
            note: None,
            reversible: false,
            risk: Risk::Low,
            explanation: "Asks Android to stop apps that are cached in the background (am kill-all). Frees memory \
                          right now; apps start again normally when opened. Nothing is changed permanently."
                .into(),
            restore: "Nothing to undo: this is a one-time action.".into(),
        },
    }
}

/// Settings Couchlab will write, and the values it accepts for them. Any
/// other key (for example `adb_enabled`, which would cut Couchlab off) is
/// refused, whether it comes from a built-in or an imported profile.
pub fn reviewed_setting(ns: Namespace, key: &str, value: &str) -> Result<(), String> {
    match (ns, key) {
        (Namespace::Global, "window_animation_scale" | "transition_animation_scale" | "animator_duration_scale") => {
            match value.parse::<f64>() {
                Ok(v) if (0.0..=10.0).contains(&v) => Ok(()),
                _ => Err("Animation scales must be a number from 0 to 10.".into()),
            }
        }
        (Namespace::Secure, "screensaver_components") if value == "app.couchlab.tv/.AmbientDream" => Ok(()),
        (Namespace::Secure, "screensaver_components") => {
            Err("Only the Couchlab screensaver can be selected from here.".into())
        }
        _ => Err(format!("Couchlab does not change {} {key}; it only writes settings it has reviewed.", ns.as_str())),
    }
}

fn setting_explanation(key: &str) -> String {
    match key {
        "window_animation_scale" | "transition_animation_scale" | "animator_duration_scale" => {
            "Shortens system animations (the same switch as Developer options → Animation scale). Menus feel \
             quicker because animations are shorter; it does not make the processor faster."
                .into()
        }
        "screensaver_components" => "Selects which screensaver ('Daydream') the TV starts when idle.".into(),
        _ => "Changes a system setting.".into(),
    }
}

fn view_is_fire(caps: &capabilities::Report) -> bool {
    caps.platform.platform == capabilities::Platform::FireTv
}

/// Read the device once (one batched snapshot plus one batch for the
/// current values of every setting involved) and plan every change.
pub fn plan(adb: &Adb, changes: Vec<Change>) -> Result<Vec<PlanItem>, AdbError> {
    let snap = Snapshot::read(adb)?;
    plan_with(adb, &snap, changes)
}

pub fn plan_with(adb: &Adb, snap: &Snapshot, changes: Vec<Change>) -> Result<Vec<PlanItem>, AdbError> {
    let caps = capabilities::assess(snap);
    let mut keys: Vec<(Namespace, String)> = Vec::new();
    for c in &changes {
        if let Change::SetSetting { namespace, key, .. } = c {
            let k = (*namespace, key.as_str().to_string());
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
    }
    let cmds: Vec<String> = keys.iter().map(|(ns, k)| format!("settings get {} {k}", ns.as_str())).collect();
    let refs: Vec<&str> = cmds.iter().map(String::as_str).collect();
    let results = adb.shell_batch(&refs, adb.timeout)?;
    let mut current = CurrentSettings::new();
    for (k, r) in keys.into_iter().zip(results) {
        let v = r.require("settings get")?.trim_end_matches('\n').to_string();
        current.insert(k, if v == "null" { None } else { Some(v) });
    }
    Ok(changes.into_iter().map(|c| plan_one(snap, &caps, &current, c)).collect())
}

// ---------------------------------------------------------------- profiles

#[derive(Debug, Clone, Serialize)]
pub struct Profile {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub experimental: bool,
    pub changes: Vec<Change>,
    /// The user may add apps of their choice to disable (Low Memory, Custom).
    pub accepts_packages: bool,
    /// Earlier ids that still select this profile.
    #[serde(skip)]
    pub aliases: &'static [&'static str],
}

/// Reviewed profiles. They contain only changes whose effect is documented
/// by Android itself and that the journal can verify and reverse (or that
/// are one-time and harmless). There are no package lists for specific TV
/// models: they cannot be reviewed without the hardware, so apps are only
/// disabled when the user picks them.
pub fn profiles() -> Vec<Profile> {
    let setting = |ns, key: &str, value: &str| Change::SetSetting {
        namespace: ns,
        key: SettingKey::parse(key).expect("static key"),
        value: value.to_string(),
    };
    let animations = |window: &str, transition: &str, animator: &str| {
        vec![
            setting(Namespace::Global, "window_animation_scale", window),
            setting(Namespace::Global, "transition_animation_scale", transition),
            setting(Namespace::Global, "animator_duration_scale", animator),
        ]
    };
    vec![
        Profile {
            id: "balanced",
            title: "Balanced",
            description: "Slightly shorter window and screen transitions (75%). Menus keep their animations; \
                          a mild first step.",
            experimental: false,
            changes: animations("0.75", "0.75", "1.0"),
            accepts_packages: false,
            aliases: &[],
        },
        Profile {
            id: "fast-ui",
            title: "Fast UI",
            description: "Halves window, transition and animator durations. Menus feel quicker; the processor is \
                          not made faster.",
            experimental: false,
            changes: animations("0.5", "0.5", "0.5"),
            accepts_packages: false,
            aliases: &["shorter-animations"],
        },
        Profile {
            id: "low-memory",
            title: "Low Memory",
            description: "Closes apps cached in the background once, and optionally disables apps you choose and \
                          do not use.",
            experimental: false,
            changes: vec![Change::CloseBackgroundApps],
            accepts_packages: true,
            aliases: &[],
        },
        Profile {
            id: "clean-home",
            title: "Clean Home",
            description: "Selects the Couchlab home screen without disabling the original launcher.",
            experimental: true,
            changes: vec![Change::SetHomeActivity {
                component: Component::parse("app.couchlab.tv/.HomeAlias").expect("static component"),
            }],
            accepts_packages: false,
            aliases: &["couchlab-home"],
        },
        Profile {
            id: "ambient",
            title: "Ambient",
            description: "Uses the Couchlab ambient scenes as the TV screensaver. Needed on Google TV, which has \
                          no menu for third-party screensavers.",
            experimental: false,
            changes: vec![setting(Namespace::Secure, "screensaver_components", "app.couchlab.tv/.AmbientDream")],
            accepts_packages: false,
            aliases: &["couchlab-screensaver"],
        },
        Profile {
            id: "custom",
            title: "Custom",
            description: "Only the apps you choose to disable.",
            experimental: false,
            changes: vec![],
            accepts_packages: true,
            aliases: &[],
        },
    ]
}

/// A profile by id or by one of its earlier ids.
pub fn find_profile(id: &str) -> Option<Profile> {
    profiles().into_iter().find(|p| p.id == id || p.aliases.contains(&id))
}

// ------------------------------------------------- profile import / export

pub const PROFILE_FORMAT: &str = "couchlab-profile";

/// A profile as a file. It holds typed changes only, never commands: every
/// package name and setting is validated on import exactly as when Couchlab
/// plans its own changes, and planning re-checks it against the device.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileFile {
    pub format: String,
    pub version: u32,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub changes: Vec<Change>,
}

/// An imported profile as kept in the data folder.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfile {
    pub id: String,
    pub title: String,
    pub description: String,
    pub changes: Vec<Change>,
    pub imported_at: String,
}

pub fn export_profile(title: &str, description: &str, changes: Vec<Change>) -> ProfileFile {
    ProfileFile {
        format: PROFILE_FORMAT.into(),
        version: 1,
        title: title.into(),
        description: description.into(),
        changes,
    }
}

fn plain_text(s: &str, max: usize) -> bool {
    s.chars().count() <= max && !s.chars().any(|c| c.is_control() && c != '\n')
}

pub fn parse_profile_file(bytes: &[u8]) -> Result<ProfileFile, String> {
    if bytes.len() > 64 * 1024 {
        return Err("The profile file is too large.".into());
    }
    let f: ProfileFile = serde_json::from_slice(bytes).map_err(|e| format!("Not a valid Couchlab profile: {e}"))?;
    if f.format != PROFILE_FORMAT || f.version != 1 {
        return Err("Not a Couchlab profile (format or version not recognised).".into());
    }
    if f.title.trim().is_empty() || !plain_text(&f.title, 80) || !plain_text(&f.description, 500) {
        return Err("The profile's title or description is missing, too long or contains control characters.".into());
    }
    if f.changes.is_empty() || f.changes.len() > 50 {
        return Err("A profile must contain between 1 and 50 changes.".into());
    }
    for c in &f.changes {
        match c {
            Change::SetSetting { namespace, key, value } => {
                if !valid_setting_value(value) {
                    return Err(format!("{}: the value contains unsupported characters.", key.as_str()));
                }
                reviewed_setting(*namespace, key.as_str(), value)?;
            }
            Change::SetHomeActivity { component } if component.package().as_str() != COUCHLAB_TV_PACKAGE => {
                return Err("Only the Couchlab TV home screen can be selected.".into());
            }
            _ => {}
        }
    }
    Ok(f)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    Available,
    /// Every change is already in place.
    AlreadyApplied,
    /// Nothing in it can be applied to this device; `reason` says why.
    Unavailable,
}

/// How a profile fits one particular device.
#[derive(Debug, Clone, Serialize)]
pub struct ProfileFit {
    pub id: &'static str,
    pub availability: Availability,
    pub reason: Option<String>,
    /// All its changes can be undone from the journal.
    pub reversible: bool,
    /// Contains a one-time action with nothing to restore.
    pub one_time: bool,
    pub experimental: bool,
    pub notes: Vec<String>,
}

/// Assess every profile against one snapshot, reading current settings in a
/// single batch.
pub fn assess_profiles(adb: &Adb, snap: &Snapshot) -> Result<Vec<ProfileFit>, AdbError> {
    let all = profiles();
    let changes: Vec<Change> = all.iter().flat_map(|p| p.changes.clone()).collect();
    let mut items = plan_with(adb, snap, changes)?.into_iter();
    Ok(all
        .iter()
        .map(|p| {
            let its: Vec<PlanItem> = items.by_ref().take(p.changes.len()).collect();
            let usable: Vec<&PlanItem> = its.iter().filter(|i| i.blocked.is_none()).collect();
            let (availability, reason) = if its.is_empty() {
                (Availability::Available, None)
            } else if usable.is_empty() {
                (Availability::Unavailable, its.iter().find_map(|i| i.blocked.clone()))
            } else if usable.iter().all(|i| i.no_op && i.reversible) {
                (Availability::AlreadyApplied, None)
            } else {
                (Availability::Available, None)
            };
            let mut notes: Vec<String> = its.iter().filter_map(|i| i.note.clone()).collect();
            notes.dedup();
            ProfileFit {
                id: p.id,
                availability,
                reason,
                reversible: its.iter().all(|i| i.reversible),
                one_time: its.iter().any(|i| !i.reversible),
                experimental: p.experimental,
                notes,
            }
        })
        .collect())
}

// ------------------------------------------------------------------ journal

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryStatus {
    /// Prior state recorded; the change may or may not have been made.
    Pending,
    Applied,
    Failed,
    Skipped,
    Restored,
    RestoreFailed,
    /// Restore left the current state alone (changed by something else since).
    RestoreSkipped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JournalEntry {
    pub change: Change,
    /// `None` only for entries skipped before any state could be read.
    pub prior: Option<Prior>,
    pub status: EntryStatus,
    pub verified: bool,
    pub message: String,
    pub at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Journal {
    pub id: String,
    pub created: String,
    pub device_model: String,
    pub device_fingerprint: String,
    pub entries: Vec<JournalEntry>,
    /// Set once no entry is left to undo.
    pub restored_at: Option<String>,
    /// [`crate::store::device_key`] of the TV; absent in journals from 0.2.0.
    #[serde(default)]
    pub device_key: Option<String>,
}

impl Journal {
    /// Entries that an undo would still act on.
    pub fn restorable(&self) -> Vec<usize> {
        (0..self.entries.len())
            .filter(|&i| {
                let e = &self.entries[i];
                e.prior.is_some()
                    && matches!(e.status, EntryStatus::Applied | EntryStatus::Pending | EntryStatus::RestoreFailed)
            })
            .collect()
    }
}

fn package_enabled(adb: &Adb, pkg: &PackageName) -> Result<Option<bool>, AdbError> {
    if !parse_package_list(&adb.shell("pm list packages")?).contains(pkg) {
        return Ok(None);
    }
    Ok(Some(!parse_package_list(&adb.shell("pm list packages -d")?).contains(pkg)))
}

fn current_home(adb: &Adb) -> Result<Option<Component>, AdbError> {
    Ok(parse_resolved_component(
        &adb.shell(
            "cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.HOME",
        )?,
    ))
}

/// Make one change, then read back whether the device is in the target state.
fn perform(adb: &Adb, change: &Change) -> Result<bool, AdbError> {
    match change {
        Change::DisablePackage { package } => {
            adb.shell(&format!("pm disable-user --user 0 {package}"))?;
            Ok(package_enabled(adb, package)? == Some(false))
        }
        Change::EnablePackage { package } => {
            adb.shell(&format!("pm enable {package}"))?;
            Ok(package_enabled(adb, package)? == Some(true))
        }
        Change::SetSetting { namespace, key, value } => {
            if !valid_setting_value(value) {
                return Err(AdbError::Unexpected { what: "setting value".into(), output: value.clone() });
            }
            adb.shell(&format!("settings put {} {} {}", namespace.as_str(), key.as_str(), sh_quote(value)))?;
            Ok(read_setting(adb, *namespace, key)?.as_deref() == Some(value.as_str()))
        }
        Change::SetHomeActivity { component } => {
            adb.shell(&format!("pm set-home-activity --user 0 {component}"))?;
            Ok(current_home(adb)?.as_ref() == Some(component))
        }
        Change::CloseBackgroundApps => {
            adb.shell("am kill-all")?;
            Ok(true)
        }
    }
}

pub struct ApplyOutcome {
    pub journal: Journal,
    pub path: std::path::PathBuf,
}

/// Apply the selected, unblocked plan items. The journal is saved before
/// every device write.
pub fn apply(
    adb: &Adb,
    store: &Store,
    items: &[PlanItem],
    device_model: &str,
    device_fingerprint: &str,
) -> Result<ApplyOutcome, AdbError> {
    let id = new_id("changes");
    let mut journal = Journal {
        id: id.clone(),
        created: iso8601(unix_now()),
        device_model: device_model.to_string(),
        device_fingerprint: device_fingerprint.to_string(),
        entries: Vec::new(),
        restored_at: None,
        device_key: None,
    };
    let save = |j: &Journal| {
        store.save(Kind::Journal, &id, j).map_err(|e| AdbError::Unexpected {
            what: "saving change journal (nothing further was changed)".into(),
            output: e.to_string(),
        })
    };
    // Re-plan against the device as it is now; the UI's plan may be stale.
    let snap = Snapshot::read(adb)?;
    journal.device_key = Some(snap.device_key());
    let path = save(&journal)?;
    let fresh = plan_with(adb, &snap, items.iter().map(|i| i.change.clone()).collect())?;
    for item in fresh {
        let at = iso8601(unix_now());
        if !item.reversible {
            if item.blocked.is_some() {
                continue;
            }
            let (status, message) = match perform(adb, &item.change) {
                Ok(_) => (EntryStatus::Applied, "One-time action done; there is nothing to restore.".to_string()),
                Err(e) => (EntryStatus::Failed, e.to_string()),
            };
            journal.entries.push(JournalEntry {
                change: item.change,
                prior: None,
                status,
                verified: false,
                message,
                at,
            });
            save(&journal)?;
            continue;
        }
        let Some(prior) = item.prior.clone() else {
            journal.entries.push(JournalEntry {
                change: item.change,
                prior: None,
                status: EntryStatus::Skipped,
                verified: false,
                message: "No prior state could be read.".into(),
                at,
            });
            save(&journal)?;
            continue;
        };
        if let Some(reason) =
            item.blocked.clone().or_else(|| item.no_op.then(|| "Already in the requested state.".into()))
        {
            journal.entries.push(JournalEntry {
                change: item.change,
                prior: Some(prior),
                status: EntryStatus::Skipped,
                verified: false,
                message: reason,
                at,
            });
            save(&journal)?;
            continue;
        }
        journal.entries.push(JournalEntry {
            change: item.change.clone(),
            prior: Some(prior),
            status: EntryStatus::Pending,
            verified: false,
            message: String::new(),
            at,
        });
        save(&journal)?;
        let last = journal.entries.last_mut().expect("just pushed");
        match perform(adb, &item.change) {
            Ok(true) => {
                last.status = EntryStatus::Applied;
                last.verified = true;
                last.message = "Applied and verified by reading the state back.".into();
            }
            Ok(false) => {
                // The command ran but the device did not take the change. Keep
                // it restorable: the device may have applied it partially.
                last.status = EntryStatus::Applied;
                last.verified = false;
                last.message = "Command ran, but reading back shows a different state.".into();
            }
            Err(e) => {
                last.status = EntryStatus::Failed;
                last.message = e.to_string();
            }
        }
        save(&journal)?;
    }
    Ok(ApplyOutcome { journal, path })
}

/// Undo a journal in reverse order. Entries that failed or were skipped are
/// left alone. `pending` entries are restored too (the process may have died
/// after making the change but before recording it).
pub fn restore(adb: &Adb, store: &Store, id: &str) -> Result<Journal, AdbError> {
    restore_entries(adb, store, id, None)
}

/// Undo only the entries at `only` (all restorable ones when `None`), still
/// in reverse order. `restored_at` is set once nothing is left to undo.
pub fn restore_entries(adb: &Adb, store: &Store, id: &str, only: Option<&[usize]>) -> Result<Journal, AdbError> {
    let mut journal: Journal = store
        .load(Kind::Journal, id)
        .map_err(|e| AdbError::Unexpected { what: format!("loading journal {id}"), output: e.to_string() })?;
    if let Some(sel) = only {
        if let Some(bad) = sel.iter().find(|i| **i >= journal.entries.len()) {
            return Err(AdbError::Unexpected { what: "journal entry".into(), output: format!("no entry {bad}") });
        }
    }
    for idx in (0..journal.entries.len()).rev() {
        if only.is_some_and(|sel| !sel.contains(&idx)) {
            continue;
        }
        let entry = &journal.entries[idx];
        if !matches!(entry.status, EntryStatus::Applied | EntryStatus::Pending | EntryStatus::RestoreFailed) {
            continue;
        }
        let Some(prior) = &entry.prior else { continue };
        let (status, verified, message) = match undo(adb, &entry.change, prior) {
            Ok(Undo::Done) => (EntryStatus::Restored, true, "Restored and verified.".to_string()),
            Ok(Undo::Unverified) => (
                EntryStatus::RestoreFailed,
                false,
                "Restore command ran, but the device reports a different state.".to_string(),
            ),
            Ok(Undo::LeftAlone(why)) => (EntryStatus::RestoreSkipped, false, why),
            Err(e) => (EntryStatus::RestoreFailed, false, e.to_string()),
        };
        let e = &mut journal.entries[idx];
        e.status = status;
        e.verified = verified;
        e.message = message;
        e.at = iso8601(unix_now());
        store
            .save(Kind::Journal, id, &journal)
            .map_err(|e| AdbError::Unexpected { what: "saving journal".into(), output: e.to_string() })?;
    }
    // RestoreFailed entries stay restorable, so a failed undo can be retried.
    if journal.restorable().is_empty() {
        journal.restored_at = Some(iso8601(unix_now()));
    }
    store
        .save(Kind::Journal, id, &journal)
        .map_err(|e| AdbError::Unexpected { what: "saving journal".into(), output: e.to_string() })?;
    Ok(journal)
}

enum Undo {
    Done,
    Unverified,
    LeftAlone(String),
}

fn undo(adb: &Adb, change: &Change, prior: &Prior) -> Result<Undo, AdbError> {
    match (change, prior) {
        (Change::DisablePackage { package } | Change::EnablePackage { package }, Prior::PackageEnabled { enabled }) => {
            match package_enabled(adb, package)? {
                None => return Ok(Undo::LeftAlone(format!("{package} is no longer installed; nothing to restore."))),
                Some(now) if now == *enabled => return Ok(Undo::Done),
                Some(_) => {}
            }
            let verb = if *enabled { "enable" } else { "disable-user --user 0" };
            adb.shell(&format!("pm {verb} {package}"))?;
            Ok(if package_enabled(adb, package)? == Some(*enabled) { Undo::Done } else { Undo::Unverified })
        }
        (Change::SetSetting { namespace, key, value }, Prior::Setting { value: before }) => {
            let now = read_setting(adb, *namespace, key)?;
            if now == *before {
                return Ok(Undo::Done);
            }
            if now.as_deref() != Some(value.as_str()) {
                return Ok(Undo::LeftAlone(format!(
                    "{} was changed by something else after Couchlab set it (now {}); left as is.",
                    key.as_str(),
                    now.as_deref().unwrap_or("unset")
                )));
            }
            match before {
                Some(v) => {
                    adb.shell(&format!("settings put {} {} {}", namespace.as_str(), key.as_str(), sh_quote(v)))?
                }
                None => adb.shell(&format!("settings delete {} {}", namespace.as_str(), key.as_str()))?,
            };
            Ok(if read_setting(adb, *namespace, key)? == *before { Undo::Done } else { Undo::Unverified })
        }
        (Change::SetHomeActivity { component }, Prior::Home { component: before }) => {
            let now = current_home(adb)?;
            if now == *before {
                // On Android TV 11 set-home-activity makes Couchlab the HOME role holder while Home
                // still resolves to the system launcher, so "unchanged" here does not mean nothing
                // was changed. Selecting the previous home again also hands the role back.
                if let Some(before) = before {
                    adb.shell(&format!("pm set-home-activity --user 0 {before}"))?;
                }
                return Ok(Undo::Done);
            }
            if now.as_ref() != Some(component) {
                return Ok(Undo::LeftAlone("The home screen was changed by something else; left as is.".into()));
            }
            let Some(before) = before else {
                return Ok(Undo::LeftAlone(
                    "No single home app was selected before; choose one in the TV's settings.".into(),
                ));
            };
            adb.shell(&format!("pm set-home-activity --user 0 {before}"))?;
            Ok(if current_home(adb)?.as_ref() == Some(before) { Undo::Done } else { Undo::Unverified })
        }
        _ => Err(AdbError::Unexpected {
            what: "journal entry".into(),
            output: "prior state does not match change type".into(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setting_values_are_restricted() {
        assert!(valid_setting_value("0.5"));
        assert!(valid_setting_value("app.couchlab.tv/.AmbientDream"));
        for bad in ["", "a b", "x;reboot", "$(id)", "a'b", "`id`"] {
            assert!(!valid_setting_value(bad), "{bad:?}");
        }
    }

    #[test]
    fn profiles_are_valid() {
        for p in profiles() {
            // Only a profile built from the user's own choices may start empty.
            assert!(!p.changes.is_empty() || p.accepts_packages, "{}", p.id);
            for c in &p.changes {
                if let Change::SetSetting { value, .. } = c {
                    assert!(valid_setting_value(value));
                }
            }
        }
    }

    #[test]
    fn journal_json_shape_is_stable() {
        let e = JournalEntry {
            change: Change::DisablePackage { package: PackageName::parse("com.x.y").unwrap() },
            prior: Some(Prior::PackageEnabled { enabled: true }),
            status: EntryStatus::Applied,
            verified: true,
            message: String::new(),
            at: "t".into(),
        };
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["change"]["type"], "disable_package");
        assert_eq!(v["prior"]["type"], "package_enabled");
        let back: JournalEntry = serde_json::from_value(v).unwrap();
        assert_eq!(back.change, e.change);
    }

    #[test]
    fn only_reviewed_settings_are_written() {
        assert!(reviewed_setting(Namespace::Global, "window_animation_scale", "0.5").is_ok());
        assert!(reviewed_setting(Namespace::Global, "window_animation_scale", "99").is_err());
        assert!(reviewed_setting(Namespace::Global, "adb_enabled", "0").is_err());
        assert!(reviewed_setting(Namespace::Secure, "screensaver_components", "com.evil/.Dream").is_err());
        assert!(reviewed_setting(Namespace::Secure, "screensaver_components", "app.couchlab.tv/.AmbientDream").is_ok());
    }

    #[test]
    fn profile_files_round_trip_and_reject_unsafe_content() {
        let p = find_profile("fast-ui").unwrap();
        let mut changes = p.changes.clone();
        changes.push(Change::DisablePackage { package: PackageName::parse("org.example.app").unwrap() });
        let bytes = serde_json::to_vec(&export_profile("Mine", "", changes)).unwrap();
        let back = parse_profile_file(&bytes).unwrap();
        assert_eq!(back.changes.len(), 4);

        let bad = |json: serde_json::Value| parse_profile_file(&serde_json::to_vec(&json).unwrap()).unwrap_err();
        let base = |changes: serde_json::Value| serde_json::json!({"format": PROFILE_FORMAT, "version": 1, "title": "x", "changes": changes});
        assert!(bad(base(serde_json::json!([]))).contains("between 1 and 50"));
        assert!(
            bad(base(serde_json::json!([{"type": "disable_package", "package": "a.b; reboot"}]))).contains("valid")
        );
        assert!(
            bad(base(
                serde_json::json!([{"type": "set_setting", "namespace": "global", "key": "adb_enabled", "value": "0"}])
            ))
            .contains("reviewed")
        );
        assert!(bad(base(serde_json::json!([{"type": "shell", "command": "reboot"}]))).contains("valid"));
        assert!(
            bad(base(serde_json::json!([{"type": "set_home_activity", "component": "com.evil/.Home"}])))
                .contains("Couchlab TV home")
        );
        let mut extra = base(serde_json::json!([{"type": "close_background_apps"}]));
        extra["run"] = "x".into();
        assert!(bad(extra).contains("unknown field"));
        assert!(
            bad(serde_json::json!({"format": "other", "version": 1, "title": "x", "changes": []})).contains("format")
        );
    }

    #[test]
    fn journal_rejects_tampered_package_names() {
        let v = serde_json::json!({"type": "disable_package", "package": "com.x; reboot"});
        assert!(serde_json::from_value::<Change>(v).is_err());
    }
}
