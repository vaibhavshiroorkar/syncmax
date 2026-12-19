// The app's state for the UI: the open home, its folders and whether the
// daemon runs. Every action goes to Rust through the bridge.

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart';

import 'host.dart';
import 'rust/api/app.dart';

class AppController extends ChangeNotifier {
  AppController(this.app, this.host);

  final SyncmaxApp app;
  final Host host;

  DeviceInfo? device;
  List<FolderInfo> folders = const [];
  String? error;
  Timer? _poll;

  bool get isSetUp => app.isSetUp();
  bool get running => app.isRunning();

  /// Load the device and start syncing, if the device is set up.
  Future<void> load() async {
    if (!isSetUp) return;
    device = await app.device();
    // Idempotent: keeps an already scheduled job (Android).
    await host.scheduleBackgroundSync();
    await start();
  }

  Future<void> setUp(String name) async {
    device = await app.setUp(
      name: name,
      port: host.isPhone ? null : defaultPort(),
    );
    await host.scheduleBackgroundSync();
    await start();
  }

  Future<void> start() => _guard(() async {
    await app.start();
    _poll ??= Timer.periodic(const Duration(seconds: 1), (_) => refresh());
    await refresh();
  });

  Future<void> stop() => _guard(() async {
    _poll?.cancel();
    _poll = null;
    await app.stop();
    notifyListeners();
  });

  Future<void> refresh() async {
    try {
      folders = await app.folders();
      error = null;
    } catch (e) {
      error = '$e';
    }
    notifyListeners();
  }

  /// Every folder is paused, so the app bar and the tray offer Resume all.
  bool get allPaused => folders.isNotEmpty && folders.every((f) => f.paused);

  /// The words of the Pause all button and tray item.
  String get pauseAllLabel => allPaused ? 'Resume all' : 'Pause all';

  /// Turn auto sync off or back on for one folder (D25).
  Future<void> setPaused(FolderInfo f, bool paused) async {
    await app.setPaused(folderId: f.id, paused: paused);
    await refresh();
  }

  /// Pause every folder, or resume them all if every one is paused.
  Future<void> togglePauseAll() => _guard(() async {
    await app.setAllPaused(paused: !allPaused);
    await refresh();
  });

  /// One sync of a paused folder; it stays paused. Throws what Rust says.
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
    _poll?.cancel();
    super.dispose();
  }
}

/// How long a "sync now" on a paused folder may take, and how long it
/// waits for a paired device to answer.
const syncNowBudgetSecs = 30 * 60;
const syncNowConnectSecs = 20;

/// One line that says how a folder stands. "Paused" means only the user's
/// pause (D25); the mass-change guard says "Waiting for approval".
String folderState(FolderInfo f) {
  if (f.stopped != null) return 'Stopped: ${f.stopped}';
  if (f.paused) {
    return f.syncingOnce ? 'Syncing once, then paused' : 'Paused';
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

/// An error as a sentence for the user: a refusal from Rust carries one
/// ("notes.txt is still syncing; try again shortly").
String errorText(Object e) => e is AnyhowException ? e.message : '$e';
