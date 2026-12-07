//! Release builds opt in with `self-update`. All network/package work uses dedicated
//! threads, never the UI thread or the executor shared with library/artwork loading.
use crate::{
    components::{button, hint},
    state::{HostEvent, State},
};
use rune::{El, Waker, col};
use rune_kit::Kit;
use std::{path::Path, sync::mpsc, time::Duration};
use velopack::{UpdateCheck, UpdateInfo, UpdateManager, VelopackAsset};

const APP_ID: &str = "Paliago.Startpoint.App";
const REPOSITORY: &str = match option_env!("STARTPOINT_RELEASE_REPOSITORY") {
    Some(repository) => repository,
    None => "Paliago/startpoint",
};
const STARTUP_DELAY: Duration = Duration::from_secs(2);

pub fn supported_platform() -> bool {
    release_channel().is_some()
}

fn release_channel() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("win-x64-stable"),
        ("macos", "aarch64") => Some("osx-arm64-stable"),
        _ => None,
    }
}

pub enum Event {
    Checked(Result<(UpdateManager, Outcome), CheckFailure>),
    Progress(i16),
    Downloaded(bool),
    RestartPrepared(bool),
}

struct AvailableUpdate {
    manager: UpdateManager,
    update: Box<UpdateInfo>,
}

struct Download {
    offer: AvailableUpdate,
    progress: i16,
}

struct ReadyUpdate {
    manager: UpdateManager,
    asset: VelopackAsset,
}

impl AvailableUpdate {
    fn start(
        self,
        sender: async_channel::Sender<HostEvent>,
        wake: Waker,
    ) -> Result<Download, Self> {
        let manager = self.manager.clone();
        let update = self.update.clone();
        if dispatch(sender, wake, move |sender, wake| {
            let (progress, receiver) = mpsc::channel();
            let sender = sender.clone();
            let wake = wake.clone();
            let _ = std::thread::Builder::new()
                .name("startpoint-update-progress".into())
                .spawn(move || {
                    for value in receiver {
                        post(&sender, &wake, Event::Progress(value));
                    }
                });
            Event::Downloaded(manager.download_updates(&update, Some(progress)).is_ok())
        }) {
            Ok(Download {
                offer: self,
                progress: 0,
            })
        } else {
            Err(self)
        }
    }
}

impl Download {
    fn verified(self) -> ReadyUpdate {
        ReadyUpdate {
            manager: self.offer.manager,
            asset: self.offer.update.TargetFullRelease,
        }
    }
}

impl ReadyUpdate {
    fn prepare_restart(&self, sender: async_channel::Sender<HostEvent>, wake: Waker) -> bool {
        let manager = self.manager.clone();
        let asset = self.asset.clone();
        dispatch(sender, wake, move |_, _| {
            Event::RestartPrepared(
                manager
                    .wait_exit_then_apply_updates(&asset, false, true, Vec::<String>::new())
                    .is_ok(),
            )
        })
    }
}

enum Phase {
    Idle,
    Checking,
    Current,
    Available(AvailableUpdate),
    Downloading(Download),
    Ready(ReadyUpdate),
    Restarting(ReadyUpdate),
    Unavailable(&'static str),
}

impl Phase {
    fn busy(&self) -> bool {
        matches!(
            self,
            Self::Checking | Self::Downloading(_) | Self::Restarting(_)
        )
    }
    fn notification_visible(&self) -> bool {
        matches!(
            self,
            Self::Available(_) | Self::Downloading(_) | Self::Ready(_) | Self::Restarting(_)
        )
    }
    fn action_disabled(&self, restart_allowed: bool) -> bool {
        self.busy() || (matches!(self, Self::Ready(_)) && !restart_allowed)
    }
}

pub struct Updater {
    phase: Phase,
    error: Option<&'static str>,
}

impl Updater {
    pub fn new(enabled: bool) -> Self {
        Self {
            phase: if enabled {
                Phase::Idle
            } else {
                Phase::Unavailable(
                    "Automatic updates are disabled in development, example and unsupported platform builds.",
                )
            },
            error: None,
        }
    }

    pub fn check(&mut self, sender: async_channel::Sender<HostEvent>, wake: Waker, delayed: bool) {
        if !matches!(
            self.phase,
            Phase::Idle | Phase::Current | Phase::Available(_)
        ) {
            return;
        }
        if !dispatch(sender, wake, move |_, _| {
            if delayed {
                std::thread::sleep(STARTUP_DELAY);
            }
            Event::Checked(check_for_update())
        }) {
            self.error = Some("Could not start the update checker. Try again.");
            return;
        }
        self.phase = Phase::Checking;
        self.error = None;
    }

    pub fn action(
        &mut self,
        sender: async_channel::Sender<HostEvent>,
        wake: Waker,
        restart_allowed: bool,
    ) {
        if matches!(self.phase, Phase::Idle | Phase::Current) {
            self.check(sender, wake, false);
            return;
        }
        self.phase = match std::mem::replace(&mut self.phase, Phase::Idle) {
            Phase::Available(offer) => match offer.start(sender, wake) {
                Ok(download) => {
                    self.error = None;
                    Phase::Downloading(download)
                }
                Err(offer) => {
                    self.error = Some("Could not start the download. Try again.");
                    Phase::Available(offer)
                }
            },
            Phase::Ready(update) if restart_allowed => {
                if update.prepare_restart(sender, wake) {
                    self.error = None;
                    Phase::Restarting(update)
                } else {
                    self.error = Some("Could not start the updater. Try again.");
                    Phase::Ready(update)
                }
            }
            other => other,
        };
    }

    pub fn handle(&mut self, event: Event) -> bool {
        let mut quit = false;
        self.phase = match (std::mem::replace(&mut self.phase, Phase::Idle), event) {
            (Phase::Checking, Event::Checked(Ok((manager, outcome)))) => match outcome {
                Outcome::Current => Phase::Current,
                Outcome::Available(update) => Phase::Available(AvailableUpdate { manager, update }),
                Outcome::Pending(asset) => Phase::Ready(ReadyUpdate { manager, asset }),
            },
            (Phase::Checking, Event::Checked(Err(CheckFailure::Unavailable(reason)))) => {
                Phase::Unavailable(reason)
            }
            (Phase::Checking, Event::Checked(Err(CheckFailure::Network))) => {
                self.error =
                    Some("Could not check for updates. Check your connection and try again.");
                crate::diagnostics::record("update check failed");
                Phase::Idle
            }
            (Phase::Downloading(mut download), Event::Progress(progress)) => {
                download.progress = progress.clamp(0, 100);
                Phase::Downloading(download)
            }
            (Phase::Downloading(download), Event::Downloaded(true)) => {
                Phase::Ready(download.verified())
            }
            (Phase::Downloading(download), Event::Downloaded(false)) => {
                self.error = Some(
                    "Download or verification failed. Your current installation is unchanged; try again.",
                );
                Phase::Available(download.offer)
            }
            (Phase::Restarting(update), Event::RestartPrepared(false)) => {
                self.error = Some(
                    "Could not apply the update. Close other Startpoint instances and try again.",
                );
                Phase::Ready(update)
            }
            (phase @ Phase::Restarting(_), Event::RestartPrepared(true)) => {
                quit = true;
                phase
            }
            (phase, _) => phase,
        };
        quit
    }

    fn status(&self) -> String {
        match &self.phase {
            Phase::Idle => "Checks automatically shortly after launch.".into(),
            Phase::Checking => "Checking for updates…".into(),
            Phase::Current => "You're up to date.".into(),
            Phase::Available(offer) => format!(
                "Startpoint {} is available.",
                offer.update.TargetFullRelease.Version
            ),
            Phase::Downloading(download) => format!(
                "Downloading {} — {}%",
                download.offer.update.TargetFullRelease.Version, download.progress
            ),
            Phase::Ready(update) => format!(
                "Startpoint {} is ready. Restart to finish updating.",
                update.asset.Version
            ),
            Phase::Restarting(_) => "Restarting to update…".into(),
            Phase::Unavailable(reason) => (*reason).into(),
        }
    }

    fn action_label(&self) -> String {
        match &self.phase {
            Phase::Available(_) => "Download update".into(),
            Phase::Downloading(download) => format!("Downloading {}%", download.progress),
            Phase::Ready(_) => "Restart to update".into(),
            Phase::Restarting(_) => "Restarting…".into(),
            Phase::Checking => "Checking…".into(),
            _ => "Check for updates".into(),
        }
    }

    pub fn notification_status(&self) -> Option<String> {
        self.phase.notification_visible().then(|| self.status())
    }
}

fn restart_allowed(state: &State) -> bool {
    !state.busy()
        && matches!(
            state.overlay,
            crate::state::Overlay::None | crate::state::Overlay::Notifications
        )
}

pub fn settings(state: &State, kit: &Kit) -> El {
    let updater = &state.updater;
    let mut body = col().w_full().gap(12.0).child(hint(updater.status(), kit));
    if let Some(error) = updater.error {
        body = body.child(crate::components::error_message(error, kit));
    }
    if !matches!(updater.phase, Phase::Unavailable(_)) {
        body = body.child(
            crate::components::form_actions().child(
                button(&updater.action_label())
                    .disabled(updater.phase.action_disabled(restart_allowed(state)))
                    .on_press(|s: &mut State| {
                        if let Some(wake) = s.wake.clone() {
                            let allowed = restart_allowed(s);
                            s.updater.action(s.host_sender.clone(), wake, allowed);
                        }
                    })
                    .build(kit)
                    .key("update-action"),
            ),
        );
    }
    if matches!(updater.phase, Phase::Ready(_)) && !restart_allowed(state) {
        body = body.child(hint(
            "Finish active jobs and close editors before restarting.",
            kit,
        ));
    }
    body
}

fn post(sender: &async_channel::Sender<HostEvent>, wake: &Waker, event: Event) {
    let _ = sender.send_blocking(HostEvent::Update(event));
    wake();
}

fn dispatch(
    sender: async_channel::Sender<HostEvent>,
    wake: Waker,
    work: impl FnOnce(&async_channel::Sender<HostEvent>, &Waker) -> Event + Send + 'static,
) -> bool {
    std::thread::Builder::new()
        .name("startpoint-update".into())
        .spawn(move || {
            let event = work(&sender, &wake);
            post(&sender, &wake, event);
        })
        .is_ok()
}

pub enum Outcome {
    Current,
    Available(Box<UpdateInfo>),
    Pending(VelopackAsset),
}

#[derive(Debug)]
pub enum CheckFailure {
    Unavailable(&'static str),
    Network,
}

fn check_for_update() -> Result<(UpdateManager, Outcome), CheckFailure> {
    if !valid_repository(REPOSITORY) {
        return Err(CheckFailure::Unavailable(
            "This build has an invalid release repository.",
        ));
    }
    let channel = release_channel().ok_or(CheckFailure::Unavailable(
        "This platform does not have an update channel.",
    ))?;
    let options = velopack::UpdateOptions {
        ExplicitChannel: Some(channel.into()),
        MaximumDeltasBeforeFallback: -1,
        ..Default::default()
    };
    let manager = UpdateManager::new(ReleaseSource, Some(options), None).map_err(|_| {
        CheckFailure::Unavailable(
            "Install Startpoint using the release installer or portable package to enable updates.",
        )
    })?;
    query_manager(manager)
}

fn query_manager(manager: UpdateManager) -> Result<(UpdateManager, Outcome), CheckFailure> {
    if manager.get_app_id() != APP_ID {
        return Err(CheckFailure::Unavailable(
            "This installation has an unexpected application ID.",
        ));
    }
    // A downloaded update remains actionable even offline, including after an
    // unsuccessful apply. Partial downloads are not returned by Velopack.
    if let Some(asset) = manager.get_update_pending_restart() {
        return Ok((manager, Outcome::Pending(asset)));
    }
    let outcome = match manager
        .check_for_updates()
        .map_err(|_| CheckFailure::Network)?
    {
        UpdateCheck::UpdateAvailable(update) => Outcome::Available(update),
        UpdateCheck::NoUpdateAvailable => Outcome::Current,
        UpdateCheck::RemoteIsEmpty => return Err(CheckFailure::Network),
    };
    Ok((manager, outcome))
}

/// The latest stable release is a static HTTP feed: no GitHub API token/rate limit.
/// Downloads are pinned to a version tag so publishing another release mid-download
/// cannot change the URL. Full packages avoid dependencies on older release assets.
#[derive(Clone)]
struct ReleaseSource;

impl velopack::sources::UpdateSource for ReleaseSource {
    fn get_release_feed(
        &self,
        channel: &str,
        app: &velopack::bundle::Manifest,
        staged_user_id: &str,
    ) -> Result<velopack::VelopackAssetFeed, velopack::Error> {
        let source = http_source("latest/download", 10_000);
        let mut feed = source.get_release_feed(channel, app, staged_user_id)?;
        feed.Assets
            .retain(|asset| asset.Type.eq_ignore_ascii_case("Full"));
        for asset in &feed.Assets {
            validate_asset(asset)?;
        }
        Ok(feed)
    }

    fn download_release_entry(
        &self,
        asset: &VelopackAsset,
        local_file: &Path,
        progress: Option<mpsc::Sender<i16>>,
    ) -> Result<(), velopack::Error> {
        validate_asset(asset)?;
        http_source(&format!("download/v{}", asset.Version), 15 * 60 * 1_000)
            .download_release_entry(asset, local_file, progress)
    }
}

fn http_source(path: &str, timeout: u64) -> velopack::sources::HttpSource {
    velopack::sources::HttpSource::new_with_options(
        format!("https://github.com/{REPOSITORY}/releases/{path}"),
        velopack::HttpOptions {
            TimeoutMilliseconds: timeout,
            ..Default::default()
        },
    )
}

fn valid_repository(repository: &str) -> bool {
    let parts = repository.split('/').collect::<Vec<_>>();
    parts.len() == 2
        && parts.iter().all(|part| {
            !part.is_empty()
                && *part != "."
                && *part != ".."
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        })
}

fn validate_asset(asset: &VelopackAsset) -> Result<(), velopack::Error> {
    let version = semver::Version::parse(&asset.Version)?;
    let safe_name = asset.FileName.ends_with("-full.nupkg")
        && !asset.FileName.contains("..")
        && asset
            .FileName
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
    if asset.PackageId != APP_ID
        || !asset.Type.eq_ignore_ascii_case("Full")
        || !safe_name
        || !version.pre.is_empty()
        || !version.build.is_empty()
        || asset.Size == 0
        || asset.SHA256.len() != 64
        || !asset.SHA256.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(velopack::Error::InvalidPackage(
            "Unexpected release metadata".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        APP_ID, AvailableUpdate, Download, Event, Outcome, Phase, ReadyUpdate, Updater,
        query_manager, valid_repository, validate_asset,
    };
    use std::{
        io::Write,
        path::{Path, PathBuf},
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc::Sender,
        },
    };
    use velopack::{
        UpdateCheck, UpdateManager, VelopackAsset, VelopackAssetFeed, sources::UpdateSource,
    };

    fn asset() -> VelopackAsset {
        VelopackAsset {
            PackageId: APP_ID.into(),
            Version: "0.2.0".into(),
            Type: "Full".into(),
            FileName: format!("{APP_ID}-0.2.0-full.nupkg"),
            SHA256: "a".repeat(64),
            Size: 123,
            ..Default::default()
        }
    }

    #[test]
    fn accepts_stable_full_release() {
        assert!(validate_asset(&asset()).is_ok());
    }

    #[test]
    fn rejects_unsafe_package_paths() {
        for name in [
            "../evil-full.nupkg",
            "C:\\evil-full.nupkg",
            "/evil-full.nupkg",
            "https://evil/full.nupkg",
            "evil?x-full.nupkg",
        ] {
            let mut asset = asset();
            asset.FileName = name.into();
            assert!(validate_asset(&asset).is_err(), "{name}");
        }
    }

    #[test]
    fn rejects_wrong_app_and_unverified_packages() {
        let mut wrong_app = asset();
        wrong_app.PackageId = "Startpoint".into();
        assert!(validate_asset(&wrong_app).is_err());
        for hash in ["", "short", &"z".repeat(64)] {
            let mut asset = asset();
            asset.SHA256 = hash.into();
            assert!(validate_asset(&asset).is_err());
        }
        let mut empty = asset();
        empty.Size = 0;
        assert!(validate_asset(&empty).is_err());
    }

    #[test]
    fn rejects_prerelease_build_metadata_and_invalid_versions() {
        for version in [
            "0.2.0-beta.1",
            "0.2.0+build.1",
            "../../evil",
            "not-a-version",
        ] {
            let mut asset = asset();
            asset.Version = version.into();
            assert!(validate_asset(&asset).is_err());
        }
    }

    #[test]
    fn rejects_delta_packages() {
        let mut asset = asset();
        asset.Type = "Delta".into();
        assert!(validate_asset(&asset).is_err());
    }

    #[test]
    fn release_repository_is_only_an_owner_and_name() {
        assert!(valid_repository("Paliago/startpoint-releases"));
        for repository in [
            "",
            "owner",
            "owner/repo/path",
            "https://github.com/owner/repo",
            "../repo",
            "owner/repo?token=secret",
        ] {
            assert!(!valid_repository(repository), "{repository}");
        }
    }

    #[test]
    fn automatic_checks_and_failures_do_not_show_a_notification() {
        for phase in [
            Phase::Idle,
            Phase::Checking,
            Phase::Current,
            Phase::Unavailable("disabled"),
        ] {
            assert!(!phase.notification_visible());
        }
    }

    #[test]
    fn notification_tracks_download_progress_and_restart_readiness() {
        let installation = Installation::new("0.1.0", "0.2.0", false);
        let offer = AvailableUpdate {
            manager: installation.manager.clone(),
            update: installation.update(),
        };
        let mut updater = Updater {
            phase: Phase::Downloading(Download {
                offer,
                progress: 42,
            }),
            error: None,
        };
        assert_eq!(
            updater.notification_status().as_deref(),
            Some("Downloading 0.2.0 — 42%")
        );
        assert!(!updater.handle(Event::Progress(57)));
        assert_eq!(updater.action_label(), "Downloading 57%");
        assert!(!updater.handle(Event::Downloaded(true)));
        assert_eq!(
            updater.notification_status().as_deref(),
            Some("Startpoint 0.2.0 is ready. Restart to finish updating.")
        );
        assert_eq!(updater.action_label(), "Restart to update");
        assert!(!updater.handle(Event::RestartPrepared(true)));
        assert!(!updater.handle(Event::Downloaded(false)));
        assert!(matches!(updater.phase, Phase::Ready(_)));
    }

    #[test]
    fn notification_and_settings_actions_keep_restart_and_busy_guards() {
        let installation = Installation::new("0.1.0", "0.2.0", false);
        let ready = ReadyUpdate {
            manager: installation.manager.clone(),
            asset: asset(),
        };
        let mut updater = Updater {
            phase: Phase::Ready(ready),
            error: None,
        };
        assert!(updater.phase.action_disabled(false));
        assert!(!updater.phase.action_disabled(true));
        let Phase::Ready(ready) = updater.phase else {
            unreachable!()
        };
        updater.phase = Phase::Restarting(ready);
        assert!(updater.phase.action_disabled(true));
        assert!(updater.phase.notification_visible());
        assert!(updater.handle(Event::RestartPrepared(true)));
        assert!(!updater.handle(Event::RestartPrepared(false)));
        assert!(matches!(updater.phase, Phase::Ready(_)));
    }

    #[test]
    fn operations_disable_duplicate_actions() {
        let installation = Installation::new("0.1.0", "0.2.0", false);
        let offer = AvailableUpdate {
            manager: installation.manager.clone(),
            update: installation.update(),
        };
        let mut updater = Updater {
            phase: Phase::Downloading(Download { offer, progress: 0 }),
            error: None,
        };
        assert!(Phase::Checking.busy());
        assert!(updater.phase.action_disabled(true));
        assert!(!updater.handle(Event::Downloaded(false)));
        assert!(matches!(updater.phase, Phase::Available(_)));
        assert!(updater.phase.notification_visible());
        assert!(!updater.phase.busy());
    }

    #[derive(Clone)]
    struct FixtureSource {
        package: PathBuf,
        asset: VelopackAsset,
        offline: Arc<AtomicBool>,
        interrupted: Arc<AtomicBool>,
    }

    impl UpdateSource for FixtureSource {
        fn get_release_feed(
            &self,
            _: &str,
            _: &velopack::bundle::Manifest,
            _: &str,
        ) -> Result<VelopackAssetFeed, velopack::Error> {
            if self.offline.load(Ordering::Relaxed) {
                return Err(velopack::Error::Other("offline fixture".into()));
            }
            Ok(VelopackAssetFeed {
                Assets: vec![self.asset.clone()],
            })
        }

        fn download_release_entry(
            &self,
            _: &VelopackAsset,
            local: &Path,
            _: Option<Sender<i16>>,
        ) -> Result<(), velopack::Error> {
            if self.interrupted.load(Ordering::Relaxed) {
                std::fs::write(local, b"incomplete download")?;
                return Err(velopack::Error::Io(std::io::Error::from(
                    std::io::ErrorKind::Interrupted,
                )));
            }
            std::fs::copy(&self.package, local)?;
            Ok(())
        }
    }

    struct Installation {
        _directory: tempfile::TempDir,
        current: PathBuf,
        packages: PathBuf,
        source: FixtureSource,
        manager: UpdateManager,
    }

    fn manifest(version: &str) -> String {
        format!(
            r#"<?xml version="1.0"?><package><metadata><id>{APP_ID}</id><version>{version}</version><title>Startpoint</title><authors>test</authors><description>test</description><mainExe>startpoint.exe</mainExe><channel>win-x64-stable</channel></metadata></package>"#
        )
    }

    impl Installation {
        fn new(current_version: &str, remote_version: &str, invalid_hash: bool) -> Self {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path().join("installed");
            let current = root.join("current");
            let packages = root.join("packages");
            std::fs::create_dir_all(&current).unwrap();
            std::fs::create_dir_all(&packages).unwrap();
            std::fs::write(current.join("sq.version"), manifest(current_version)).unwrap();
            std::fs::write(current.join("startpoint.exe"), b"original installation").unwrap();
            std::fs::write(root.join("Update.exe"), b"fixture, never executed").unwrap();
            let remote = directory
                .path()
                .join(format!("{APP_ID}-{remote_version}-full.nupkg"));
            let mut archive = zip::ZipWriter::new(std::fs::File::create(&remote).unwrap());
            archive
                .start_file(
                    format!("{APP_ID}.nuspec"),
                    zip::write::SimpleFileOptions::default(),
                )
                .unwrap();
            archive
                .write_all(manifest(remote_version).as_bytes())
                .unwrap();
            archive
                .start_file(
                    "lib/app/startpoint.exe",
                    zip::write::SimpleFileOptions::default(),
                )
                .unwrap();
            archive.write_all(b"new installation").unwrap();
            archive.finish().unwrap();
            let (sha1, sha256) = velopack::misc::calculate_sha1_sha256(&remote).unwrap();
            let source = FixtureSource {
                package: remote.clone(),
                asset: VelopackAsset {
                    PackageId: APP_ID.into(),
                    Version: remote_version.into(),
                    Type: "Full".into(),
                    FileName: remote.file_name().unwrap().to_str().unwrap().into(),
                    SHA1: sha1,
                    SHA256: if invalid_hash { "0".repeat(64) } else { sha256 },
                    Size: remote.metadata().unwrap().len(),
                    ..Default::default()
                },
                offline: Arc::new(AtomicBool::new(false)),
                interrupted: Arc::new(AtomicBool::new(false)),
            };
            let manager = UpdateManager::new(
                source.clone(),
                None,
                Some(velopack::locator::VelopackLocatorConfig {
                    RootAppDir: root.clone(),
                    UpdateExePath: root.join("Update.exe"),
                    PackagesDir: packages.clone(),
                    ManifestPath: current.join("sq.version"),
                    CurrentBinaryDir: current.clone(),
                    IsPortable: true,
                }),
            )
            .unwrap();
            Self {
                _directory: directory,
                current,
                packages,
                source,
                manager,
            }
        }

        fn update(&self) -> Box<velopack::UpdateInfo> {
            match self.manager.check_for_updates().unwrap() {
                UpdateCheck::UpdateAvailable(update) => update,
                _ => panic!("expected newer fixture release"),
            }
        }

        fn assert_installed_unchanged(&self) {
            assert_eq!(
                std::fs::read(self.current.join("startpoint.exe")).unwrap(),
                b"original installation"
            );
            assert_eq!(self.manager.get_current_version_as_string(), "0.1.0");
        }
    }

    #[test]
    fn corrupt_download_cannot_become_pending_or_replace_installation() {
        let installation = Installation::new("0.1.0", "0.2.0", true);
        let error = installation
            .manager
            .download_updates(&installation.update(), None)
            .unwrap_err();
        assert!(matches!(error, velopack::Error::ChecksumInvalid(..)));
        assert!(installation.manager.get_update_pending_restart().is_none());
        assert!(
            !installation
                .packages
                .join(&installation.source.asset.FileName)
                .exists()
        );
        installation.assert_installed_unchanged();
    }

    #[test]
    fn interrupted_download_stays_partial_and_can_be_retried() {
        let installation = Installation::new("0.1.0", "0.2.0", false);
        let update = installation.update();
        installation
            .source
            .interrupted
            .store(true, Ordering::Relaxed);
        assert!(
            installation
                .manager
                .download_updates(&update, None)
                .is_err()
        );
        assert!(installation.manager.get_update_pending_restart().is_none());
        let target = installation
            .packages
            .join(&installation.source.asset.FileName);
        assert!(!target.exists());
        assert!(target.with_extension("partial").exists());
        installation.assert_installed_unchanged();
        installation
            .source
            .interrupted
            .store(false, Ordering::Relaxed);
        installation
            .manager
            .download_updates(&update, None)
            .unwrap();
        assert!(target.exists());
        assert_eq!(
            installation
                .manager
                .get_update_pending_restart()
                .unwrap()
                .Version,
            "0.2.0"
        );
        installation.assert_installed_unchanged();
    }

    #[test]
    fn verified_pending_update_is_available_without_network() {
        let installation = Installation::new("0.1.0", "0.2.0", false);
        installation
            .manager
            .download_updates(&installation.update(), None)
            .unwrap();
        installation.source.offline.store(true, Ordering::Relaxed);
        let (_, outcome) = query_manager(installation.manager.clone()).unwrap();
        assert!(matches!(outcome, Outcome::Pending(asset) if asset.Version == "0.2.0"));
        installation.assert_installed_unchanged();
    }

    #[test]
    fn older_remote_release_cannot_downgrade_installation() {
        let installation = Installation::new("0.2.0", "0.1.0", false);
        let (_, outcome) = query_manager(installation.manager.clone()).unwrap();
        assert!(matches!(outcome, Outcome::Current));
        assert_eq!(
            installation.manager.get_current_version_as_string(),
            "0.2.0"
        );
    }
}
