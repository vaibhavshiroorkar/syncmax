// What differs between Windows and Android: where the home lives, how a
// folder is picked, and how background sync is scheduled. Disk and network
// work stays in Rust; this file only asks the OS (pickers, WorkManager).

import 'dart:io';

import 'package:file_selector/file_selector.dart' as fs;
import 'package:flutter/services.dart';

import 'rust/api/app.dart' as rust;

/// A failure the OS side explained in words meant for the user.
class HostError implements Exception {
  HostError(this.message);

  final String message;

  @override
  String toString() => message;
}

abstract class Host {
  /// The home folder for the Rust side.
  Future<String> homeDir();

  /// Let the user pick a folder to sync. Returns a path (Windows) or a SAF
  /// tree URI (Android), or null if they cancelled.
  Future<String?> pickFolder();

  /// A first guess at this device's name.
  Future<String> deviceName();

  /// A phone only dials; a desktop listens for its phones.
  bool get isPhone;

  /// Make sure the periodic background job is scheduled (Android).
  Future<void> scheduleBackgroundSync();

  /// Run one background sync job now (Android); returns at once.
  Future<void> syncNowInBackground();

  static Host forPlatform() =>
      Platform.isAndroid ? AndroidHost() : DesktopHost();
}

class DesktopHost implements Host {
  @override
  bool get isPhone => false;

  @override
  Future<String> homeDir() async =>
      Platform.environment['SYNCMAX_HOME'] ?? rust.defaultHome();

  @override
  Future<String?> pickFolder() =>
      fs.getDirectoryPath(confirmButtonText: 'Sync this folder');

  @override
  Future<String> deviceName() async =>
      Platform.environment['COMPUTERNAME'] ?? Platform.localHostname;

  @override
  Future<void> scheduleBackgroundSync() async {}

  @override
  Future<void> syncNowInBackground() async {}
}

/// Talks to `MainActivity.kt` over a method channel.
class AndroidHost implements Host {
  static const _channel = MethodChannel('dev.syncmax/host');

  @override
  bool get isPhone => true;

  @override
  Future<String> homeDir() async =>
      (await _channel.invokeMethod<String>('homeDir'))!;

  @override
  Future<String?> pickFolder() async {
    try {
      return await _channel.invokeMethod<String>('pickTree');
    } on PlatformException catch (e) {
      // MainActivity explains a refused folder in words for the user.
      throw HostError(e.message ?? e.code);
    }
  }

  @override
  Future<String> deviceName() async =>
      (await _channel.invokeMethod<String>('deviceName')) ?? 'Android phone';

  @override
  Future<void> scheduleBackgroundSync() =>
      _channel.invokeMethod<void>('schedulePeriodic');

  @override
  Future<void> syncNowInBackground() => _channel.invokeMethod<void>('syncNow');
}
