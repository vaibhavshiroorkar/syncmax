// The app's state for the UI: the open home, its folders and whether the
// daemon runs. Every action goes to Rust through the bridge.

import 'dart:async';

import 'dart:io' show Platform;

import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/widgets.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart';

import 'host.dart';
import 'rust/api/app.dart';
import 'updates.dart';
import 'words.dart';

class AppController extends ChangeNotifier {
  AppController(
    this.app,
    this.host, {
    this.fetchLatest = fetchLatestRelease,
    this.inFront = _appInFront,
  });

  final SyncmaxApp app;
  final Host host;

  /// Asks GitHub for the latest release (D36).
  final FetchLatest fetchLatest;

  /// Whether the user looks at Syncmax now. Then the screen tells the
  /// news and no notification does (G5).
  final bool Function() inFront;

  DeviceInfo? device;
  List<FolderInfo> folders = const [];

  /// The app's own settings (G3 theme and later ones), defaults until
  /// [load] reads them.
  AppSettings settings = defaultSettings;

  /// Start with Windows (G4); null on Android or until [load] reads it.
  StartupInfo? startup;
  String? error;
  Timer? _poll;

  /// Whether Android lets Syncmax show notifications (G5); null on a PC
  /// or until [start] reads it.
  bool? notificationsAllowed;
  bool _telling = false;

  /// False if the settings file could not be read. Then no update check
  /// runs on its own: it might be turned off there, and saving its result
  /// would replace the file.
  bool _settingsRead = true;
  Timer? _updateTimer;
  bool _disposed = false;

  /// A check is waiting for GitHub.
  bool checkingUpdate = false;

  /// Why the last check gave no answer, or null.
  String? updateProblem;

  bool get isSetUp => app.isSetUp();
  bool get running => app.isRunning();

  /// Load the settings, then the device, and start syncing if the device
  /// is set up. A settings file that cannot be read keeps the defaults
  /// and says so on the home screen; saving a setting writes a good one.
  Future<void> load() async {
    try {
      settings = await app.appSettings();
    } catch (e) {
      _settingsRead = false;
      error = 'App settings could not be read, so defaults apply: $e';
    }
    try {
      startup = await host.startup();
    } catch (e) {
      error = 'Start with Windows could not be read: $e';
    }
    if (!isSetUp) return;
    device = await app.device();
    // Idempotent: keeps an already scheduled job (Android).
    await _schedule();
    await start();
  }

  Future<void> setUp(String name) async {
    device = await app.setUp(
      name: name,
      port: host.isPhone ? null : defaultPort(),
    );
    await _schedule();
    await start();
  }

  Future<void> start() => _guard(() async {
    await app.start();
    _poll ??= Timer.periodic(const Duration(seconds: 1), (_) => _look());
    // Hourly, so a PC that runs for days asks within an hour of the check
    // being due, and one that was offline tries again.
    _updateTimer ??= Timer.periodic(
      const Duration(hours: 1),
      (_) => checkUpdateIfDue(),
    );
    unawaited(checkUpdateIfDue());
    // Again each time the phone app comes back: the user may have been in
    // Android's settings.
    notificationsAllowed = await host.notificationsAllowed();
    await refresh();
  });

  Future<void> stop() => _guard(() async {
    _cancelTimers();
    await app.stop();
    notifyListeners();
  });

  /// Read the folders again and draw them. After an action of the user,
  /// which may have changed anything.
  Future<void> refresh() async {
    await _read();
    if (!_disposed) notifyListeners();
  }

  /// The look at the folders once a second. It draws only what is new:
  /// drawing the same screen again was most of an idle app's work (D50).
  Future<void> _look() async {
    final before = _shown;
    await _read();
    if (_disposed) return;
    if (!listEquals(before, _shown)) notifyListeners();
    looks.value++;
  }

  /// What a look can change on the screen.
  List<Object?> get _shown => [
    error,
    notificationsAllowed,
    for (final f in folders) f.mark,
  ];

  /// Counts the looks at the folders, for a page that has to try again
  /// though nothing changed.
  final looks = ValueNotifier<int>(0);

  Future<void> _read() async {
    try {
      folders = await app.folders();
      await _tellNews();
      error = null;
    } catch (e) {
      error = '$e';
    }
  }

  /// Show what is new in the folders as notifications (G5). While the
  /// user looks at Syncmax the news counts as told: the cards show it.
  Future<void> _tellNews() async {
    // Settings that cannot be read hold the switches; [load] said so. One
    // at a time: the permission dialog below can outlast a poll.
    if (!isSetUp || !_settingsRead || _telling) return;
    _telling = true;
    try {
      for (final n in await app.newNotices()) {
        if (!inFront()) await host.notify(n);
      }
      // Once there is a folder to have news about, and only once.
      if (notificationsAllowed == false &&
          !settings.notifyAsked &&
          folders.isNotEmpty &&
          inFront()) {
        await _saveSettings((s) => s.copyWith(notifyAsked: true));
        notificationsAllowed = await host.askNotifications();
      }
    } finally {
      _telling = false;
    }
  }

  /// Turn one kind of notification on or off (G5).
  Future<void> setNotify({
    bool? conflicts,
    bool? stopped,
    bool? approval,
    bool? firstSync,
  }) => _saveSettings(
    (s) => s.copyWith(
      notifyConflicts: conflicts,
      notifyStopped: stopped,
      notifyApproval: approval,
      notifyFirstSync: firstSync,
    ),
  );

  /// Ask Android for notifications, or open its settings if it no longer
  /// asks.
  Future<void> allowNotifications() async {
    notificationsAllowed = await host.askNotifications();
    notifyListeners();
    if (notificationsAllowed == false) await host.openNotificationSettings();
  }

  /// The diagnostic report (G10).
  Future<String> diagnostics() =>
      app.diagnostics(os: Platform.operatingSystemVersion);

  /// Every folder is paused, so the app bar and the tray offer Resume all.
  bool get allPaused => folders.isNotEmpty && folders.every((f) => f.paused);

  /// The words of the Pause all button and tray item.
  String get pauseAllLabel => allPaused ? 'Resume all' : 'Pause all';

  /// Light, dark, or as the system says (G3).
  Future<void> setTheme(AppTheme theme) =>
      _saveSettings((s) => s.copyWith(theme: theme));

  /// Closing the window keeps syncing in the tray, or quits (G4).
  Future<void> setCloseToTray(bool on) =>
      _saveSettings((s) => s.copyWith(closeToTray: on));

  /// How the Files page orders a folder, and whether as tiles (D39).
  Future<void> setFilesView({FileSort? sort, bool? grid}) =>
      _saveSettings((s) => s.copyWith(filesSort: sort, filesGrid: grid));

  Future<void> _lastSave = Future.value();

  /// Change and save the settings, one change at a time: the update check
  /// saves on its own, and must not undo a choice made at that moment.
  Future<void> _saveSettings(AppSettings Function(AppSettings) change) {
    final save = _lastSave.then((_) async {
      final next = change(settings);
      await app.setAppSettings(settings: next);
      settings = next;
      _settingsRead = true;
      if (!_disposed) notifyListeners();
    });
    // The caller sees a failure; the next save still runs.
    _lastSave = save.catchError((_) {});
    return save;
  }

  /// The newer version the last check found, or null. Gone by itself once
  /// that version is installed.
  String? get update {
    final found = settings.updateFound;
    return found != null && isNewer(found, app.version()) ? found : null;
  }

  /// The version the home screen tells about: not a skipped one, and none
  /// with the check turned off.
  String? get updateNotice =>
      settings.checkUpdates && update != settings.updateSkipped ? update : null;

  /// Ask GitHub if the last answer is a day old and the user has not
  /// turned the check off. A failure shows in Settings only: being offline
  /// is no news on the home screen.
  Future<void> checkUpdateIfDue() async {
    if (!_settingsRead || !settings.checkUpdates || !isSetUp) return;
    final age = clock().millisecondsSinceEpoch - settings.updateCheckedMs;
    // A negative age: the clock was ahead at the last check.
    if (age >= 0 && age < updateCheckEvery.inMilliseconds) return;
    await _checkUpdate(asked: false);
  }

  /// Ask GitHub now, also with the daily check off.
  Future<void> checkUpdateNow() => _checkUpdate(asked: true);

  Future<void> _checkUpdate({required bool asked}) async {
    if (checkingUpdate) return;
    checkingUpdate = true;
    notifyListeners();
    try {
      final latest = parseRelease(await fetchLatest());
      // Turned off, erased or closed while GitHub was asked: save nothing.
      if (_disposed || !isSetUp || !(asked || settings.checkUpdates)) return;
      final found =
          isNewer(latest.version, app.version()) &&
          latest.fits(phone: host.isPhone);
      AppSettings answered(AppSettings s) => s.copyWith(
        updateCheckedMs: clock().millisecondsSinceEpoch,
        updateFound: () => found ? latest.version : null,
      );
      final news = found && latest.version != settings.updateFound;
      if (_settingsRead) {
        await _saveSettings(answered);
      } else {
        settings = answered(settings);
      }
      updateProblem = null;
      if (news && updateNotice != null && !asked && !inFront()) {
        await host.notify(
          NoticeInfo(
            tag: 'update',
            title: 'Syncmax ${latest.version} is available',
            text: 'Open Syncmax to get it.',
          ),
        );
      }
    } catch (e) {
      updateProblem = errorText(e);
    } finally {
      checkingUpdate = false;
      if (!_disposed) notifyListeners();
    }
  }

  /// Turn the daily check on or off (G9).
  Future<void> setCheckUpdates(bool on) async {
    await _saveSettings((s) => s.copyWith(checkUpdates: on));
    if (on) unawaited(checkUpdateIfDue());
  }

  /// Do not tell about [version] again; a later one still shows.
  Future<void> skipUpdate(String version) =>
      _saveSettings((s) => s.copyWith(updateSkipped: () => version));

  void _cancelTimers() {
    _poll?.cancel();
    _poll = null;
    _updateTimer?.cancel();
    _updateTimer = null;
  }

  /// Start at sign-in, in the tray if [minimised], or not (G4).
  Future<void> setStartup({required bool on, required bool minimised}) async {
    await host.setStartup(on: on, minimised: minimised);
    startup = await host.startup();
    notifyListeners();
  }

  /// Change this device's name (G1). Throws what Rust says.
  Future<void> renameDevice(String name) async {
    device = await app.renameDevice(name: name);
    notifyListeners();
  }

  /// Let the user pick files and copy them into [dir] of [folder] (D34).
  /// Returns a line for the user, or null if they picked nothing. Throws
  /// what Rust says (a Receive only or missing folder adds nothing).
  Future<String?> addFiles(
    FolderInfo folder,
    String dir, {
    PickFrom from = PickFrom.files,
  }) async {
    final picked = await host.pickFiles(from);
    if (picked.isEmpty) return null;
    final added = await app.addFiles(
      folderId: folder.id,
      dir: dir,
      files: picked,
    );
    await refresh();
    return addedText(added);
  }

  /// Copy files and folders dropped on the window into [dir] of [folder]
  /// (D46). Returns a line for the user. Throws what Rust says.
  Future<String> addDropped(
    FolderInfo folder,
    String dir,
    List<String> paths,
  ) async {
    final added = await app.addPaths(
      folderId: folder.id,
      dir: dir,
      paths: paths,
    );
    await refresh();
    if (added.isEmpty) return 'There were no files to add.';
    return addedText(added, into: dir.isEmpty ? folder.name : baseName(dir));
  }

  /// Save the files shared to Syncmax into the top of [folder] (D35).
  /// Returns a line for the user. Throws what Rust says.
  Future<String> saveShared(FolderInfo folder) async {
    final files = await host.takeShared();
    if (files.isEmpty) {
      throw HostError('Nothing to save. Share the files to Syncmax again.');
    }
    final added = await app.addFiles(
      folderId: folder.id,
      dir: '',
      files: files,
    );
    await refresh();
    return addedText(added, into: folder.name);
  }

  /// Stop syncing every folder here; files stay (G15). Returns how many
  /// folders this device left.
  Future<int> leaveAllFolders() async {
    final n = await app.leaveAllFolders();
    await refresh();
    await _guard(_schedule);
    return n;
  }

  /// Erase what Syncmax keeps on this device (G15). The app then shows
  /// setup, as on first start. Throws what Rust says.
  Future<void> eraseDevice() async {
    _cancelTimers();
    try {
      await app.eraseDevice();
    } catch (_) {
      // Still set up: keep the status line moving.
      if (isSetUp) await start();
      rethrow;
    }
    device = null;
    folders = const [];
    settings = defaultSettings;
    error = null;
    // The Run value is Syncmax's too: a new device starts only if asked.
    if (startup?.enabled == true) {
      await _guard(() => setStartup(on: false, minimised: false));
    }
    notifyListeners();
  }

  Future<void> renameFolder(FolderInfo f, String name) async {
    await app.renameFolder(folderId: f.id, name: name);
    await refresh();
  }

  /// Change how much history this device keeps for [f] (D31); returns
  /// how many kept versions the change removed.
  Future<int> setHistorySettings(
    FolderInfo f, {
    required int? keepDays,
    required int? maxBytes,
  }) async {
    final gone = await app.setHistorySettings(
      folderId: f.id,
      keepDays: keepDays,
      maxBytes: maxBytes,
    );
    await refresh();
    return gone;
  }

  /// Remove every kept version of [f] here; returns how many went.
  Future<int> emptyHistory(FolderInfo f) async {
    final gone = await app.emptyHistory(folderId: f.id);
    await refresh();
    return gone;
  }

  /// Let the [seen] held changes the user was shown go ahead (rule 5).
  /// False if nothing waits any more.
  Future<bool> approveHeld(FolderInfo f, int seen) async {
    final waited = await app.approveHeld(folderId: f.id, seen: seen);
    await refresh();
    return waited;
  }

  Future<void> removeFolder(FolderInfo f) async {
    await app.removeFolder(folderId: f.id);
    await refresh();
    await _guard(_schedule);
  }

  /// Take a device out of a folder, everywhere (D62).
  Future<void> removeDevice(FolderInfo f, PeerInfo p) async {
    await app.removeDevice(folderId: f.id, deviceId: p.id);
    await refresh();
    await _guard(_schedule);
  }

  /// Turn auto sync off or back on for one folder (D25).
  Future<void> setPaused(FolderInfo f, bool paused) async {
    await app.setPaused(folderId: f.id, paused: paused);
    await refresh();
    await _schedule();
  }

  /// Pause every folder, or resume them all if every one is paused.
  Future<void> togglePauseAll() => _guard(() async {
    await app.setAllPaused(paused: !allPaused);
    await refresh();
    await _schedule();
  });

  /// Set when folder [f] syncs on this device (D29). The background job
  /// follows: it waits for what every live folder needs.
  Future<void> setRules(FolderInfo f, FolderRules rules) async {
    await app.setRules(folderId: f.id, rules: rules);
    await refresh();
    await _schedule();
  }

  /// One background sync job now (Android), with the job's constraints.
  Future<void> syncInBackground() async =>
      host.syncNowInBackground(await app.backgroundRules());

  /// (Re)schedule the periodic job with constraints from the rules.
  Future<void> _schedule() async =>
      host.scheduleBackgroundSync(await app.backgroundRules());

  /// One sync of a paused or waiting folder; it stays paused or waiting.
  /// Throws what Rust says.
  Future<SyncResult> syncFolderNow(FolderInfo f) async {
    try {
      return await app.syncFolderNow(
        folderId: f.id,
        budgetSecs: syncNowBudgetSecs,
        connectSecs: syncNowConnectSecs,
      );
    } finally {
      await refresh();
    }
  }

  /// Start syncing a new folder [name] at `parent/name`, made if missing
  /// (D26). Returns its name; throws what Rust says.
  Future<String> addFolderIn(String parent, String name) async {
    final f = await app.addFolderIn(parent: parent, name: name);
    await refresh();
    return f.name;
  }

  /// Ask the user for a folder and start syncing it. Returns its name.
  Future<String?> addFolder() async {
    final location = await host.pickFolder();
    if (location == null) return null;
    final f = await app.addFolder(location: location);
    await refresh();
    return f.name;
  }

  Future<void> _guard(Future<void> Function() f) async {
    try {
      await f();
      error = null;
    } catch (e) {
      error = '$e';
      notifyListeners();
    }
  }

  @override
  void dispose() {
    _disposed = true;
    _cancelTimers();
    looks.dispose();
    super.dispose();
  }
}

/// The settings before any are saved.
const defaultSettings = AppSettings(
  theme: AppTheme.system,
  closeToTray: true,
  checkUpdates: true,
  updateCheckedMs: 0,
  notifyConflicts: true,
  notifyStopped: true,
  notifyApproval: true,
  notifyFirstSync: true,
  notifyAsked: false,
  filesSort: FileSort.name,
  filesGrid: false,
);

/// On Windows `resumed` means the window has the focus; hidden in the tray,
/// or never shown, it does not.
bool _appInFront() =>
    WidgetsBinding.instance.lifecycleState == AppLifecycleState.resumed;

extension ChangeSettings on AppSettings {
  /// These settings with some changed. The nullable ones take a function,
  /// so that null can be set.
  AppSettings copyWith({
    AppTheme? theme,
    bool? closeToTray,
    bool? checkUpdates,
    int? updateCheckedMs,
    String? Function()? updateFound,
    String? Function()? updateSkipped,
    bool? notifyConflicts,
    bool? notifyStopped,
    bool? notifyApproval,
    bool? notifyFirstSync,
    bool? notifyAsked,
    FileSort? filesSort,
    bool? filesGrid,
  }) => AppSettings(
    theme: theme ?? this.theme,
    closeToTray: closeToTray ?? this.closeToTray,
    checkUpdates: checkUpdates ?? this.checkUpdates,
    updateCheckedMs: updateCheckedMs ?? this.updateCheckedMs,
    updateFound: updateFound == null ? this.updateFound : updateFound(),
    updateSkipped: updateSkipped == null ? this.updateSkipped : updateSkipped(),
    notifyConflicts: notifyConflicts ?? this.notifyConflicts,
    notifyStopped: notifyStopped ?? this.notifyStopped,
    notifyApproval: notifyApproval ?? this.notifyApproval,
    notifyFirstSync: notifyFirstSync ?? this.notifyFirstSync,
    notifyAsked: notifyAsked ?? this.notifyAsked,
    filesSort: filesSort ?? this.filesSort,
    filesGrid: filesGrid ?? this.filesGrid,
  );
}

/// How long a "sync now" on a paused or waiting folder may take, and how long it
/// waits for a paired device to answer.
const syncNowBudgetSecs = 30 * 60;
const syncNowConnectSecs = 20;

/// One line that says how a folder stands. "Paused" means only the user's
/// pause (D25); the mass-change guard says "Waiting for approval", and a
/// network or power rule "Waiting for Wi-Fi" (D29).
String folderState(FolderInfo f) {
  if (f.stopped != null) return 'Stopped: ${f.stopped}';
  if (f.paused) {
    return f.syncingOnce ? 'Syncing once, then paused' : 'Paused';
  }
  final wait = waitText(f.waiting);
  if (wait != null) {
    return f.syncingOnce ? 'Syncing once, then waiting' : wait;
  }
  if (f.peers.isEmpty) return 'Not shared yet';
  final away = f.peers.where((p) => !p.connected).map((p) => p.name).toList();
  if (!f.hasStatus) return 'Starting';
  if (f.guardWaiting != null) {
    return 'Waiting for approval: ${f.guardWaiting} changes';
  }
  if (f.needs > 0 || f.inFlight > 0) {
    return 'Syncing: ${f.needs} to fetch';
  }
  if (away.isNotEmpty) return 'Waiting for ${away.join(', ')}';
  if (f.idle && f.peers.every((p) => p.caughtUp)) return 'Up to date';
  return 'Syncing';
}

/// Why a folder waits for its network and power rules, or null if it does
/// not: `Waiting for Wi-Fi and charging`.
String? waitText(List<WaitReason> w) {
  if (w.isEmpty) return null;
  if (w.contains(WaitReason.checking)) return 'Checking network and power';
  final parts = [
    for (final r in w)
      switch (r) {
        WaitReason.wifi => 'Wi-Fi',
        WaitReason.unmetered => 'an unmetered network',
        WaitReason.charging => 'charging',
        WaitReason.checking => '',
      },
  ];
  return 'Waiting for ${parts.join(' and ')}';
}

/// An error as a sentence for the user: a refusal from Rust carries one
/// ("notes.txt is still syncing; try again shortly").
String errorText(Object e) => e is AnyhowException ? e.message : '$e';
