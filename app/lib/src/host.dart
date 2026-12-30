// What differs between Windows and Android: where the home lives, how a
// folder is picked, and how background sync is scheduled. Disk and network
// work stays in Rust; this file only asks the OS (pickers, WorkManager).

import 'dart:async';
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

/// Where the user picks files to add from (D41). MainActivity knows them by
/// these names.
enum PickFrom { camera, gallery, files }

/// Files dragged over the window from another app (D46).
class DragEvent {
  const DragEvent(this.at, {this.dropped});

  /// Where, in physical pixels of the window; null once they left it.
  final Offset? at;

  /// The paths let go of there; null while they are only held.
  final List<String>? dropped;
}

abstract class Host {
  /// The home folder for the Rust side.
  Future<String> homeDir();

  /// Let the user pick a folder to sync. Returns a path (Windows) or a SAF
  /// tree URI (Android), or null if they cancelled. On Android the picker
  /// opens at `Documents/Syncmax` (D26).
  Future<String?> pickFolder();

  /// Where new folders go on a desktop: `Documents/Syncmax`, or the home's
  /// `Syncmax` with a note saying why (D26). Null on Android, where only
  /// the picker reaches shared storage. Received quick-send files (0.4) go
  /// in its `Received` folder.
  Future<rust.DefaultParent?> defaultParent();

  /// A first guess at this device's name.
  Future<String> deviceName();

  /// A phone only dials; a desktop listens for its phones.
  bool get isPhone;

  /// Make sure the periodic background job is scheduled (Android), and
  /// that it waits for what [rules] need (D29): WorkManager constraints,
  /// so the job does not wake for nothing.
  Future<void> scheduleBackgroundSync(rust.FolderRules rules);

  /// Run one background sync job now (Android); returns at once.
  Future<void> syncNowInBackground(rust.FolderRules rules);

  /// Hand `path` (folder-relative with `/`; '' for the folder itself) in
  /// folder `location` to the OS: a file opens in its default app, a
  /// directory in the file manager. The only disk access the UI does, and
  /// it is the OS's (D24).
  Future<void> open(String location, String path, {required bool dir});

  /// Hand the files `paths` to an app the user picks from Android's share
  /// sheet (D40). Only on a phone.
  Future<void> share(String location, List<String> paths);

  /// Show `path` in the OS file manager: Explorer with the file selected
  /// on Windows, the containing folder in the Files app on Android.
  Future<void> showInFolder(String location, String path);

  /// The OS thumbnail of the file `path` in folder `location`, as an
  /// encoded image of about [px] on its longer side; null if the OS has
  /// none (D39).
  Future<Uint8List?> thumbnail(
    String location,
    String path, {
    required bool video,
    required int px,
  });

  /// Open a web page in the browser.
  Future<void> openLink(String url);

  /// Show a system notification (G5); one with the same tag is replaced.
  Future<void> notify(rust.NoticeInfo notice);

  /// Whether Android lets Syncmax show notifications; null where the user
  /// is not asked (a PC).
  Future<bool?> notificationsAllowed();

  /// Ask for that permission; returns whether it is there now. Android
  /// shows its dialog at most twice, then answers no by itself.
  Future<bool> askNotifications();

  /// Open Android's own notification settings for Syncmax.
  Future<void> openNotificationSettings();

  /// Save [text] where the user chooses, as [name] unless they change it.
  /// False if they cancelled.
  Future<bool> saveText(String name, String text);

  /// Let the user pick files to add to a folder (D34): paths on a PC, file
  /// descriptors the Rust side then owns on Android. Empty if they
  /// cancelled. A PC has one dialog for every [from].
  Future<List<rust.PickedFile>> pickFiles(PickFrom from);

  /// Names of files shared to Syncmax from another app and not yet saved
  /// (D35); empty on a PC.
  Future<List<String>> sharedNames();

  /// Open the shared files for [rust.SyncmaxApp.addFiles]; they are no
  /// longer pending after this.
  Future<List<rust.PickedFile>> takeShared();

  /// Forget the shared files without saving them.
  Future<void> dropShared();

  /// Call [onShare] when files are shared while Syncmax is open.
  void listenForShares(void Function() onShare);

  /// Files dragged over the window on a PC; nothing on a phone. For any
  /// number of listeners.
  Stream<DragEvent> get drags;

  /// Whether Syncmax starts at sign-in (G4, D33); null where the OS
  /// decides that itself (Android).
  Future<rust.StartupInfo?> startup();

  /// Start at sign-in, in the tray if [minimised], or not at all.
  Future<void> setStartup({required bool on, required bool minimised});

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
  Future<List<rust.PickedFile>> pickFiles(PickFrom from) async {
    final picked = await fs.openFiles(confirmButtonText: 'Add');
    return [
      for (final x in picked) rust.PickedFile(name: x.name, path: x.path),
    ];
  }

  @override
  Future<List<String>> sharedNames() async => const [];

  @override
  Future<List<rust.PickedFile>> takeShared() async => const [];

  @override
  Future<void> dropShared() async {}

  @override
  void listenForShares(void Function() onShare) {}

  @override
  late final Stream<DragEvent> drags = _listenForDrags();

  /// What `drop_target.cpp` in the Windows runner sends.
  static Stream<DragEvent> _listenForDrags() {
    final events = StreamController<DragEvent>.broadcast(sync: true);
    const MethodChannel('dev.syncmax/drop').setMethodCallHandler((call) async {
      final a = call.arguments as Map;
      final at = Offset(a['x'] as double, a['y'] as double);
      events.add(switch (call.method) {
        'over' => DragEvent(at),
        'leave' => const DragEvent(null),
        'drop' => DragEvent(at, dropped: (a['paths'] as List).cast<String>()),
        final other => throw MissingPluginException(other),
      });
    });
    return events.stream;
  }

  @override
  Future<rust.DefaultParent?> defaultParent() async => rust.defaultParent();

  @override
  Future<String> deviceName() async =>
      Platform.environment['COMPUTERNAME'] ?? Platform.localHostname;

  @override
  Future<void> scheduleBackgroundSync(rust.FolderRules rules) async {}

  @override
  Future<void> syncNowInBackground(rust.FolderRules rules) async {}

  @override
  Future<void> open(String location, String path, {required bool dir}) =>
      _run(openCommand(_os, location, path));

  @override
  Future<void> share(String location, List<String> paths) =>
      throw UnsupportedError('sharing is only on a phone');

  @override
  Future<void> showInFolder(String location, String path) =>
      _run(showCommand(_os, location, path));

  @override
  Future<Uint8List?> thumbnail(
    String location,
    String path, {
    required bool video,
    required int px,
  }) => rust.fileThumbnail(path: localPath(_os, location, path), px: px);

  @override
  Future<void> openLink(String url) => _run(linkCommand(_os, url));

  @override
  Future<void> notify(rust.NoticeInfo notice) async {
    // Linux and macOS have no app yet.
    if (Platform.isWindows) await rust.showNotice(notice: notice);
  }

  @override
  Future<bool?> notificationsAllowed() async => null;

  @override
  Future<bool> askNotifications() async => true;

  @override
  Future<void> openNotificationSettings() async {}

  @override
  Future<bool> saveText(String name, String text) async {
    final to = await fs.getSaveLocation(suggestedName: name);
    if (to == null) return false;
    await File(to.path).writeAsString(text);
    return true;
  }

  @override
  Future<rust.StartupInfo?> startup() async =>
      Platform.isWindows ? rust.startWithWindows() : null;

  @override
  Future<void> setStartup({required bool on, required bool minimised}) =>
      rust.setStartWithWindows(enabled: on, minimised: minimised);

  static String get _os => Platform.operatingSystem;

  /// Detached: Explorer stays open after the app closes, and its exit
  /// code means nothing (it returns 1 after opening a window).
  Future<void> _run(List<String> cmd) async {
    await Process.start(
      cmd.first,
      cmd.sublist(1),
      mode: ProcessStartMode.detached,
    );
  }
}

/// The rules as `SyncJobs.kt` reads them (`JobRules.from`).
Map<String, bool> jobRules(rust.FolderRules r) => {
  'noMobileData': r.noMobileData,
  'noMetered': r.noMetered,
  'onlyCharging': r.onlyCharging,
};

/// A folder-relative path under a desktop folder, with the OS's separator.
String localPath(String os, String location, String path) {
  if (path.isEmpty) return location;
  final sep = os == 'windows' ? r'\' : '/';
  final trimmed = location.endsWith(sep)
      ? location.substring(0, location.length - 1)
      : location;
  return '$trimmed$sep${path.replaceAll('/', sep)}';
}

/// The command that opens a file or directory with the OS default.
List<String> openCommand(String os, String location, String path) {
  final p = localPath(os, location, path);
  return switch (os) {
    'windows' => ['explorer.exe', p],
    'macos' => ['open', p],
    _ => ['xdg-open', p],
  };
}

/// The command that opens a web page in the default browser.
List<String> linkCommand(String os, String url) => switch (os) {
  'windows' => ['rundll32.exe', 'url.dll,FileProtocolHandler', url],
  'macos' => ['open', url],
  _ => ['xdg-open', url],
};

/// The command that shows a file in the file manager, selected where the
/// OS allows it. Explorer's documented form is `/select, <path>`, as two
/// arguments, so a path with spaces is quoted on its own.
List<String> showCommand(String os, String location, String path) {
  final p = localPath(os, location, path);
  return switch (os) {
    'windows' => ['explorer.exe', '/select,', p],
    'macos' => ['open', '-R', p],
    // No common way to select a file on Linux: open its folder.
    _ => ['xdg-open', localPath(os, location, _parent(path))],
  };
}

String _parent(String path) {
  final i = path.lastIndexOf('/');
  return i < 0 ? '' : path.substring(0, i);
}

/// Talks to `MainActivity.kt` over a method channel.
class AndroidHost implements Host {
  static const _channel = MethodChannel('dev.syncmax/host');

  @override
  bool get isPhone => true;

  @override
  Stream<DragEvent> get drags => const Stream.empty();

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

  /// The system's own pickers; MainActivity opens each file and detaches
  /// its descriptor for the Rust side.
  @override
  Future<List<rust.PickedFile>> pickFiles(PickFrom from) async {
    final List<Object?>? picked;
    try {
      picked = await _channel.invokeMethod<List<Object?>>('pickFiles', {
        'from': from.name,
      });
    } on PlatformException catch (e) {
      throw HostError(e.message ?? e.code);
    }
    return _picked(picked);
  }

  @override
  Future<List<String>> sharedNames() async =>
      (await _channel.invokeListMethod<String>('sharedNames')) ?? const [];

  @override
  Future<List<rust.PickedFile>> takeShared() async {
    final List<Object?>? shared;
    try {
      shared = await _channel.invokeMethod<List<Object?>>('takeShared');
    } on PlatformException catch (e) {
      throw HostError(e.message ?? e.code);
    }
    return _picked(shared);
  }

  @override
  Future<void> dropShared() => _channel.invokeMethod<void>('dropShared');

  @override
  void listenForShares(void Function() onShare) {
    _channel.setMethodCallHandler((call) async {
      if (call.method == 'shared') onShare();
    });
  }

  @override
  Future<rust.DefaultParent?> defaultParent() async => null;

  @override
  Future<rust.StartupInfo?> startup() async => null;

  @override
  Future<void> setStartup({required bool on, required bool minimised}) =>
      throw HostError('Android starts Syncmax\'s background sync itself.');

  @override
  Future<String> deviceName() async =>
      (await _channel.invokeMethod<String>('deviceName')) ?? 'Android phone';

  @override
  Future<void> scheduleBackgroundSync(rust.FolderRules rules) =>
      _channel.invokeMethod<void>('schedulePeriodic', jobRules(rules));

  @override
  Future<void> syncNowInBackground(rust.FolderRules rules) =>
      _channel.invokeMethod<void>('syncNow', jobRules(rules));

  @override
  Future<void> open(String location, String path, {required bool dir}) =>
      _ask('openDocument', {'tree': location, 'path': path, 'dir': dir});

  @override
  Future<void> share(String location, List<String> paths) =>
      _ask('shareDocuments', {'tree': location, 'paths': paths});

  @override
  Future<Uint8List?> thumbnail(
    String location,
    String path, {
    required bool video,
    required int px,
  }) => _channel.invokeMethod<Uint8List>('thumbnail', {
    'tree': location,
    'path': path,
    'video': video,
    'px': px,
  });

  @override
  Future<void> openLink(String url) => _ask('openLink', {'url': url});

  @override
  Future<void> notify(rust.NoticeInfo n) =>
      _ask('notify', {'tag': n.tag, 'title': n.title, 'text': n.text});

  @override
  Future<bool?> notificationsAllowed() =>
      _channel.invokeMethod<bool>('notificationsAllowed');

  @override
  Future<bool> askNotifications() async =>
      (await _channel.invokeMethod<bool>('askNotifications')) ?? false;

  @override
  Future<void> openNotificationSettings() =>
      _channel.invokeMethod<void>('openNotificationSettings');

  @override
  Future<bool> saveText(String name, String text) async {
    try {
      final args = {'name': name, 'text': text};
      return (await _channel.invokeMethod<bool>('saveText', args)) ?? false;
    } on PlatformException catch (e) {
      throw HostError(e.message ?? e.code);
    }
  }

  /// SAF cannot select a file in the Files app, so this opens the folder
  /// that holds it (D24).
  @override
  Future<void> showInFolder(String location, String path) => _ask(
    'openDocument',
    {'tree': location, 'path': _parent(path), 'dir': true},
  );

  /// MainActivity's answer: one `{name, fd}` map per file.
  static List<rust.PickedFile> _picked(List<Object?>? files) => [
    for (final f in (files ?? const <Object?>[]).cast<Map<Object?, Object?>>())
      rust.PickedFile(name: f['name']! as String, fd: f['fd']! as int),
  ];

  Future<void> _ask(String method, Map<String, Object> args) async {
    try {
      await _channel.invokeMethod<void>(method, args);
    } on PlatformException catch (e) {
      throw HostError(e.message ?? e.code);
    }
  }
}
