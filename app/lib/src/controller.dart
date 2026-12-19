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

/// One line that says how a folder stands.
String folderState(FolderInfo f) {
  if (f.stopped != null) return 'Stopped: ${f.stopped}';
  if (f.peers.isEmpty) return 'Not shared yet';
  final away = f.peers.where((p) => !p.connected).map((p) => p.name).toList();
  if (!f.hasStatus) return 'Starting';
  if (f.guardWaiting != null) {
    return 'Paused: ${f.guardWaiting} changes wait for approval';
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
