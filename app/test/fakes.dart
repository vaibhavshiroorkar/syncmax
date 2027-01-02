// The fake Rust side and sample data the widget tests draw screens with.

import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/host.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/updates.dart';
import 'package:syncmax/src/words.dart';

/// A fixed "now" for the sample data: 2026-12-19 10:30 local time.
final now = DateTime(2026, 12, 19, 10, 30);
int ago(Duration d) => now.subtract(d).millisecondsSinceEpoch;

VersionInfo version(
  int id,
  String path,
  String reason,
  Duration keptAgo, {
  int size = 12800,
  String device = 'Pixel 8',
}) => VersionInfo(
  id: id,
  path: path,
  size: size,
  modifiedMs: ago(keptAgo + const Duration(minutes: 40)),
  keptMs: ago(keptAgo),
  reason: reason,
  device: device,
);

ActivityInfo activity(
  int id,
  String action,
  String path, {
  String? from,
  String device = 'Pixel 8',
  bool dir = false,
  bool here = false,
  Duration when = const Duration(hours: 1),
}) => ActivityInfo(
  id: id,
  atMs: ago(when),
  action: action,
  path: path,
  from: from,
  isDir: dir,
  device: device,
  here: here,
);

final sampleLog = [
  activity(-5, 'left', '', device: 'OLD-PC', when: Duration.zero),
  activity(
    -4,
    'removed',
    '',
    device: 'TABLET',
    from: 'LAPTOP',
    when: Duration.zero,
  ),
  activity(-3, 'removed', '', device: 'PHONE', here: true, when: Duration.zero),
  activity(9, 'moved', 'Trips/plan.txt', from: 'plan.txt', here: true),
  activity(8, 'moved', 'ideas.txt', from: 'notes.txt', here: true),
  for (var i = 7; i > 4; i--)
    activity(i, 'added', 'Trips/IMG_$i.jpg', when: const Duration(hours: 2)),
  activity(4, 'changed', 'budget.xlsx', when: const Duration(hours: 3)),
  activity(3, 'restored', 'old.txt', here: true, when: const Duration(days: 1)),
  activity(2, 'deleted', 'old.txt', when: const Duration(days: 1)),
  activity(1, 'added', 'Trips', dir: true, when: const Duration(days: 2)),
  activity(-2, 'joined', '', device: 'LAPTOP', when: const Duration(days: 3)),
  activity(-1, 'paired', '', when: const Duration(days: 3)),
];

final sampleHistory = [
  version(7, 'Reports/2026/budget.xlsx', 'replaced', const Duration(hours: 1)),
  version(
    6,
    'notes.txt',
    'conflict resolved',
    const Duration(hours: 3),
    size: 2100,
    device: 'DESK-PC',
  ),
  version(
    5,
    'Reports/2026/budget.xlsx',
    'replaced',
    const Duration(days: 1),
    size: 11900,
  ),
  version(
    4,
    'Photos/old/beach-trip-with-a-rather-long-file-name.jpg',
    'deleted',
    const Duration(days: 9),
    size: 3400000,
  ),
];

ConflictInfo conflict(String path, String copyPath, {bool gone = false}) =>
    ConflictInfo(
      path: path,
      copyPath: copyPath,
      copy: SideInfo(
        device: 'Pixel 8',
        size: 1840,
        modifiedMs: ago(const Duration(hours: 2)),
      ),
      current: gone
          ? null
          : SideInfo(
              device: 'DESK-PC',
              size: 2100,
              modifiedMs: ago(const Duration(hours: 1, minutes: 50)),
            ),
    );

final sampleConflicts = [
  conflict('notes.txt', 'notes (conflict, Pixel 8, 2026-12-19 0830).txt'),
  conflict(
    'Reports/plan.docx',
    'Reports/plan (conflict, Pixel 8, 2026-12-19 0830).docx',
    gone: true,
  ),
];

FileInfo fileItem(
  String path, {
  bool dir = false,
  bool empty = false,
  int size = 12800,
  Duration changedAgo = const Duration(hours: 1),
  String? madeOn = 'Pixel 8',
  String? incomingFrom,
  bool incomingDeleted = false,
  bool local = true,
  bool removed = false,
  int? percent,
}) => FileInfo(
  name: path.substring(path.lastIndexOf('/') + 1),
  path: path,
  isDir: dir,
  empty: empty,
  size: dir ? 0 : size,
  modifiedMs: dir ? 0 : ago(changedAgo),
  local: local,
  removed: removed,
  percent: percent,
  madeOn: dir ? null : madeOn,
  notSent: false,
  madeHere: !dir && madeOn == null,
  incomingFrom: incomingFrom,
  incomingDeleted: incomingDeleted,
);

/// [f] under another path.
FileInfo renamed(FileInfo f, String path) => FileInfo(
  name: baseName(path),
  path: path,
  isDir: f.isDir,
  empty: f.empty,
  size: f.size,
  modifiedMs: f.modifiedMs,
  local: f.local,
  removed: f.removed,
  percent: f.percent,
  madeOn: f.madeOn,
  notSent: f.notSent,
  madeHere: f.madeHere,
  incomingFrom: f.incomingFrom,
  incomingDeleted: f.incomingDeleted,
);

/// A picture of one pixel, as an OS thumbnail.
final Uint8List pixel = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8/5+hHgAHggJ/'
  'PchI7wAAAABJRU5ErkJggg==',
);

/// A folder's tree as the index would list it: directory -> items,
/// subdirectories first.
final sampleFiles = <String, List<FileInfo>>{
  '': [
    fileItem('Photos', dir: true),
    fileItem('Reports', dir: true),
    fileItem('Summer 2027', dir: true, empty: true),
    fileItem('budget-notes.md', size: 2100, madeOn: null),
    fileItem(
      'notes.txt',
      size: 2100,
      changedAgo: const Duration(hours: 3),
      incomingFrom: 'Pixel 8',
    ),
    fileItem(
      'old-plan.docx',
      size: 48000,
      changedAgo: const Duration(days: 9),
      madeOn: 'DESK-PC',
      incomingFrom: 'Pixel 8',
      incomingDeleted: true,
    ),
  ],
  'Reports': [
    fileItem('Reports/2026', dir: true),
    fileItem('Reports/plan.docx', size: 1840),
  ],
  'Reports/2026': [
    fileItem('Reports/2026/budget.xlsx', changedAgo: const Duration(hours: 1)),
  ],
  'Photos': [
    fileItem(
      'Photos/beach-trip-with-a-rather-long-file-name.jpg',
      size: 3400000,
      changedAgo: const Duration(days: 9),
    ),
  ],
};

/// Answers the calls the screens make; never finishes a pairing.
class FakeApp implements SyncmaxApp {
  FakeApp({
    this.versions = const [],
    this.open = const [],
    this.files = const {},
    this.pageSize,
  });

  final List<VersionInfo> versions;
  final List<ConflictInfo> open;

  /// Directory -> its items, in list order.
  final Map<String, List<FileInfo>> files;

  /// If set, pages hold at most this many items, whatever is asked.
  final int? pageSize;
  final calls = <String>[];

  /// What `folders` answers; [controller] fills it, pausing changes it.
  List<FolderInfo> shown = const [];

  /// What "sync now" answers; null makes it wait for ever.
  SyncResult? syncNow = const SyncResult(
    synced: true,
    reason: 'synced',
    seconds: 3.2,
  );

  @override
  Future<void> setDirection({
    required String folderId,
    required SyncDirection direction,
    required bool keepDeleted,
  }) async {
    calls.add('direction $folderId ${direction.name} $keepDeleted');
    shown = [
      for (final f in shown)
        f.id == folderId
            ? withSettings(f, direction: direction, keepDeleted: keepDeleted)
            : f,
    ];
  }

  /// What addFiles refuses with, as Rust would a Receive only folder.
  String? addRefusal;

  /// Holds addFiles until it completes, as a long copy would.
  Future<void>? addHold;

  @override
  Future<List<AddedFile>> addFiles({
    required String folderId,
    required String dir,
    required List<PickedFile> files,
  }) async {
    calls.add('add $folderId "$dir" ${files.map((f) => f.name).join('|')}');
    await addHold;
    if (addRefusal != null) throw addRefusal!;
    return [
      for (final f in files)
        AddedFile(
          path: dir.isEmpty ? f.name : '$dir/${f.name}',
          ignored: f.name == '.DS_Store',
        ),
    ];
  }

  @override
  Future<List<AddedFile>> addPaths({
    required String folderId,
    required String dir,
    required List<String> paths,
  }) async {
    calls.add('drop $folderId "$dir" ${paths.join('|')}');
    await addHold;
    if (addRefusal != null) throw addRefusal!;
    return [
      for (final p in paths)
        AddedFile(path: p.split(r'\').last, ignored: false),
    ];
  }

  /// What setIgnores refuses, as Rust would an invalid pattern.
  String? badPattern;

  @override
  Future<void> setIgnores({
    required String folderId,
    required List<String> patterns,
    required bool defaults,
  }) async {
    calls.add('ignore $folderId ${patterns.join('|')} $defaults');
    if (badPattern != null && patterns.contains(badPattern)) {
      throw 'Pattern "$badPattern" is not valid';
    }
    shown = [
      for (final f in shown)
        f.id == folderId
            ? withSettings(
                f,
                ignorePatterns: patterns,
                ignoreDefaults: defaults,
              )
            : f,
    ];
  }

  /// What setRules answers next for the folder's waits; the fake has no
  /// network, so a test says what the rules wait for.
  List<WaitReason> waitAfterRules = const [];

  @override
  Future<void> setRules({
    required String folderId,
    required FolderRules rules,
  }) async {
    calls.add(
      'rules $folderId ${rules.noMobileData} ${rules.noMetered} '
      '${rules.onlyCharging}',
    );
    shown = [
      for (final f in shown)
        f.id == folderId
            ? withSettings(f, rules: rules, waiting: waitAfterRules)
            : f,
    ];
  }

  @override
  Future<FolderRules> backgroundRules() async {
    final live = shown.where((f) => !f.paused && f.peers.isNotEmpty);
    bool all(bool Function(FolderRules) need) =>
        live.isNotEmpty && live.every((f) => need(f.rules));
    return FolderRules(
      noMobileData: all((r) => r.noMobileData),
      noMetered: all((r) => r.noMetered),
      onlyCharging: all((r) => r.onlyCharging),
    );
  }

  @override
  Future<void> pushMine({required String folderId}) async {
    calls.add('push $folderId');
  }

  @override
  Future<void> undoLocal({required String folderId}) async {
    calls.add('undo $folderId');
  }

  @override
  Future<void> setPaused({
    required String folderId,
    required bool paused,
  }) async {
    calls.add('${paused ? 'pause' : 'resume'} $folderId');
    shown = [
      for (final f in shown) f.id == folderId ? withPaused(f, paused) : f,
    ];
  }

  @override
  Future<void> setAllPaused({required bool paused}) async {
    calls.add('${paused ? 'pause' : 'resume'} all');
    shown = [for (final f in shown) withPaused(f, paused)];
  }

  @override
  Future<SyncResult> syncFolderNow({
    required String folderId,
    required int budgetSecs,
    required int connectSecs,
  }) {
    calls.add('sync now $folderId');
    final r = syncNow;
    return r == null ? Completer<SyncResult>().future : Future.value(r);
  }

  /// If set, the second page of a list and later ones wait for it.
  Completer<void>? morePages;

  /// What the calls that change files refuse with.
  String? removeRefusal;

  /// Files that [removeHere] and [moveItems] say stay, with why.
  List<RefusedFile> staying = const [];

  /// Holds [removeHere], as a wait for another device's answer would.
  Future<void>? removeHold;

  void _replace(String path, FileInfo? Function(FileInfo) f) {
    for (final MapEntry(:key, :value) in files.entries.toList()) {
      files[key] = [for (final x in value) ?(x.path == path ? f(x) : x)];
    }
  }

  @override
  Future<int> deleteFiles({
    required String folderId,
    required List<String> paths,
  }) async {
    calls.add('delete $folderId ${paths.join('|')}');
    if (removeRefusal != null) throw removeRefusal!;
    for (final p in paths) {
      _replace(p, (_) => null);
    }
    return paths.length;
  }

  void _put(String dir, FileInfo f) {
    // Folders first, as Rust lists them.
    final all = [...?files[dir], f];
    files[dir] = [...all.where((x) => x.isDir), ...all.where((x) => !x.isDir)];
  }

  FileInfo _at(String path) =>
      files.values.expand((x) => x).firstWhere((f) => f.path == path);

  /// [name] in [dir], numbered like Rust does it if it is taken. Enough for
  /// names with one dot.
  String _free(String dir, String name) {
    final taken = {for (final f in files[dir] ?? const <FileInfo>[]) f.name};
    var free = name;
    for (var n = 2; taken.contains(free); n++) {
      final dot = name.lastIndexOf('.');
      free = dot > 0
          ? '${name.substring(0, dot)} ($n)${name.substring(dot)}'
          : '$name ($n)';
    }
    return dir.isEmpty ? free : '$dir/$free';
  }

  /// Move the item at [from], with what a folder holds, to [to].
  void _moveTo(String from, String to) {
    final f = _at(from);
    _replace(from, (_) => null);
    _put(dirName(to), renamed(f, to));
    for (final key in files.keys.toList()) {
      if (key != from && !key.startsWith('$from/')) continue;
      files['$to${key.substring(from.length)}'] = [
        for (final x in files.remove(key)!)
          renamed(x, '$to${x.path.substring(from.length)}'),
      ];
    }
  }

  @override
  Future<String> renameItem({
    required String folderId,
    required String path,
    required String name,
  }) async {
    calls.add('rename $folderId $path to "$name"');
    if (removeRefusal != null) throw removeRefusal!;
    final dir = dirName(path);
    final to = _free(dir, name.trim());
    _moveTo(path, to);
    return to;
  }

  @override
  Future<MovedInfo> moveItems({
    required String folderId,
    required List<String> paths,
    required String dir,
  }) async {
    calls.add('move $folderId ${paths.join('|')} to "$dir"');
    if (removeRefusal != null) throw removeRefusal!;
    final stay = {for (final r in staying) r.path};
    final gone = paths.where((p) => !stay.contains(p)).toList();
    final moved = <String>[];
    for (final p in gone) {
      moved.add(_free(dir, baseName(p)));
      _moveTo(p, moved.last);
    }
    return MovedInfo(moved: moved, refused: staying);
  }

  @override
  Future<String> makeDir({
    required String folderId,
    required String dir,
    required String name,
  }) async {
    calls.add('make dir $folderId "$dir" "$name"');
    if (removeRefusal != null) throw removeRefusal!;
    final path = dir.isEmpty ? name.trim() : '$dir/${name.trim()}';
    _put(dir, fileItem(path, dir: true, empty: true));
    return path;
  }

  @override
  Future<RemovedInfo> removeHere({
    required String folderId,
    required List<String> paths,
  }) async {
    calls.add('remove here $folderId ${paths.join('|')}');
    await removeHold;
    if (removeRefusal != null) throw removeRefusal!;
    final stay = {for (final r in staying) r.path};
    final gone = paths.where((p) => !stay.contains(p)).toList();
    for (final p in gone) {
      _replace(
        p,
        (f) => fileItem(p, size: f.size, local: false, removed: true),
      );
    }
    return RemovedInfo(files: gone.length, refused: staying);
  }

  @override
  Future<int> downloadHere({
    required String folderId,
    required List<String> paths,
  }) async {
    calls.add('download $folderId ${paths.join('|')}');
    if (removeRefusal != null) throw removeRefusal!;
    for (final p in paths) {
      _replace(p, (f) => fileItem(p, size: f.size, local: false));
    }
    return paths.length;
  }

  /// What [readFile] reads, by path.
  Map<String, Uint8List> contents = {};

  @override
  Future<FileBytes> readFile({
    required String folderId,
    required String path,
    required int limit,
  }) async {
    calls.add('read "$path"');
    final all = contents[path];
    if (all == null) throw '$path is gone';
    final cut = all.length > limit;
    return FileBytes(bytes: cut ? all.sublist(0, limit) : all, cut: cut);
  }

  @override
  Future<FileListing> listFiles({
    required String folderId,
    required String dir,
    required FileSort sort,
    required String search,
    String? cursor,
    required int limit,
  }) async {
    final how = [
      if (sort != FileSort.name) ' ${sort.name}',
      if (search.isNotEmpty) ' "$search"',
    ].join();
    calls.add('list $folderId "$dir" ${cursor ?? '-'}$how');
    if (cursor != null) await morePages?.future;
    final all = search.isEmpty
        ? files[dir] ?? const <FileInfo>[]
        : [
            for (final f in files.values.expand((x) => x))
              if (!f.isDir && f.path.contains(search)) f,
          ];
    final start = cursor == null ? 0 : int.parse(cursor);
    final n = pageSize ?? limit;
    final end = (start + n).clamp(0, all.length);
    return FileListing(
      items: all.sublist(start, end),
      next: end < all.length ? '$end' : null,
    );
  }

  /// What the folder tree asked for, one entry per call. Apart from
  /// [calls]: the tree is on every wide Files page.
  final treeCalls = <List<String>>[];

  /// If set, the tree's answers wait for it.
  Completer<void>? treeWaits;
  Object? treeError;

  @override
  Future<List<List<DirInfo>>> listDirs({
    required String folderId,
    required List<String> dirs,
  }) async {
    treeCalls.add(dirs);
    await treeWaits?.future;
    if (treeError != null) throw treeError!;
    bool dir(FileInfo f) => f.isDir;
    return [
      for (final d in dirs)
        [
          for (final f in (files[d] ?? const <FileInfo>[]).where(dir))
            DirInfo(
              name: f.name,
              path: f.path,
              hasDirs: files[f.path]?.any(dir) ?? false,
            ),
        ],
    ];
  }

  /// The log, newest first; [activity] reads it.
  List<ActivityInfo> log = const [];

  @override
  Future<List<ActivityInfo>> activity({
    required String folderId,
    String? path,
    String? find,
    required int limit,
  }) async => [
    for (final a in log)
      if (path == null || a.path == path || a.from == path)
        if (find == null || a.path.toLowerCase().contains(find.toLowerCase()))
          a,
  ].take(limit).toList();

  @override
  Future<List<VersionInfo>> history({required String folderId}) async =>
      versions;

  @override
  Future<List<ConflictInfo>> conflicts({required String folderId}) async =>
      open;

  @override
  Future<String> restore({required String folderId, required int id}) async {
    calls.add('restore $folderId $id');
    return 'restored';
  }

  @override
  Future<void> resolve({
    required String folderId,
    required String copyPath,
    required KeepSide keep,
  }) async => calls.add('resolve $folderId ${keep.name} $copyPath');

  /// What the guard holds back, and whether it still does at the yes.
  HeldChanges? held;
  bool stillHeld = true;

  @override
  Future<HeldChanges?> heldChanges({required String folderId}) async => held;

  @override
  Future<bool> approveHeld({
    required String folderId,
    required int seen,
  }) async {
    calls.add('approve $folderId $seen');
    return stillHeld;
  }

  @override
  Future<void> renameFolder({
    required String folderId,
    required String name,
  }) async {
    if (shown.any((f) => f.name == name)) throw 'Name taken';
    shown = [
      for (final f in shown)
        if (f.id == folderId) withSettings(f, name: name) else f,
    ];
  }

  /// What setHistorySettings and emptyHistory answer: how many versions
  /// went. The fake keeps no versions, so a test says.
  int prunedNext = 0;

  @override
  Future<int> setHistorySettings({
    required String folderId,
    int? keepDays,
    int? maxBytes,
  }) async {
    calls.add('history $folderId $keepDays $maxBytes');
    if (keepDays == 0) throw 'Keep history for at least one day.';
    final gone = prunedNext;
    shown = [
      for (final f in shown)
        if (f.id == folderId)
          withSettings(
            f,
            historyKeepDays: () => keepDays,
            historyMaxBytes: () => maxBytes,
            historyVersions: f.historyVersions - gone,
          )
        else
          f,
    ];
    return gone;
  }

  @override
  Future<int> emptyHistory({required String folderId}) async {
    calls.add('empty history $folderId');
    final f = shown.firstWhere((f) => f.id == folderId);
    shown = [
      for (final x in shown)
        if (x.id == folderId)
          withSettings(x, historyVersions: 0, historyBytes: 0)
        else
          x,
    ];
    return f.historyVersions;
  }

  /// This build's version.
  String versionNow = '0.2.6';

  @override
  String version() => versionNow;

  /// The device is set up until a test erases it.
  bool isSetUpNow = true;

  @override
  bool isSetUp() => isSetUpNow;

  @override
  Future<void> start() async => calls.add('start');

  /// What the app's settings file holds.
  AppSettings saved = defaultSettings;

  @override
  Future<AppSettings> appSettings() async => saved;

  @override
  Future<void> setAppSettings({required AppSettings settings}) async {
    calls.add('settings ${settings.theme.name}');
    saved = settings;
  }

  @override
  Future<DeviceInfo> renameDevice({required String name}) async {
    calls.add('rename device "$name"');
    if (name.isEmpty) throw 'Enter a device name on one line.';
    if (name.length > 64) {
      throw 'Use at most 64 characters for the device name.';
    }
    return DeviceInfo(
      id: sampleDeviceId,
      name: name,
      listens: true,
      port: 45170,
    );
  }

  @override
  Future<int> leaveAllFolders() async {
    calls.add('leave all');
    final n = shown.length;
    shown = const [];
    return n;
  }

  /// What erasing throws, if anything.
  Object? eraseFails;

  @override
  Future<void> eraseDevice() async {
    calls.add('erase');
    final fail = eraseFails;
    if (fail != null) throw fail;
    isSetUpNow = false;
    shown = const [];
  }

  @override
  Future<void> removeFolder({required String folderId}) async {
    shown = shown.where((f) => f.id != folderId).toList();
  }

  /// What [removeDevice] fails with, if it does.
  String? removeDeviceFails;

  @override
  Future<void> removeDevice({
    required String folderId,
    required String deviceId,
  }) async {
    if (removeDeviceFails case final why?) throw Exception(why);
    calls.add('remove device $folderId $deviceId');
  }

  @override
  Future<List<FolderInfo>> folders() async => shown;

  /// What newNotices answers next; like Rust, it tells each once.
  List<NoticeInfo> news = const [];

  @override
  Future<List<NoticeInfo>> newNotices() async {
    final told = news;
    news = const [];
    return told;
  }

  /// What diagnostics throws, if anything.
  Object? reportFails;

  @override
  Future<String> diagnostics({required String os}) async {
    final fail = reportFails;
    if (fail != null) throw fail;
    return sampleReport;
  }

  @override
  String homeDir() => r'C:\Users\me\AppData\Roaming\syncmax';

  /// What adding a folder throws, if anything.
  Object? addFails;

  @override
  Future<FolderInfo> addFolderIn({
    required String parent,
    required String name,
  }) => _add('add in $parent "$name"', name, '$parent\\$name');

  @override
  Future<FolderInfo> addFolder({required String location, String? name}) =>
      _add('add $location', name ?? location.split(r'\').last, location);

  Future<FolderInfo> _add(String call, String name, String location) async {
    calls.add(call);
    final fail = addFails;
    if (fail != null) throw fail;
    final f = folder(name, location);
    shown = [...shown, f];
    return f;
  }

  @override
  Future<PairResult> pairJoinTake({
    required String code,
    required String location,
  }) async {
    calls.add('take $location');
    return const PairResult(peerName: 'DESK-PC', folderName: 'Notes');
  }

  @override
  Future<PairResult> pairJoinTakeInto({
    required String code,
    required String parent,
  }) async {
    calls.add('take into $parent');
    return const PairResult(peerName: 'DESK-PC', folderName: 'Notes');
  }

  @override
  Future<PairResult> pairJoinGive({
    required String code,
    String? folder,
  }) async {
    calls.add('give $folder');
    return PairResult(peerName: 'DESK-PC', folderName: folder ?? 'Notes');
  }

  static const _code = 'syncmax:1:give:EXAMPLE-ONLY-NOT-A-REAL-CODE-7Q2M9X4K8B';

  @override
  Future<String> pairShowGive({String? folder}) async {
    calls.add('show give $folder');
    return _code;
  }

  @override
  Future<String> pairShowTake({required String location}) async {
    calls.add('show take $location');
    return _code;
  }

  @override
  Future<String> pairShowTakeInto({required String parent}) async {
    calls.add('show take into $parent');
    return _code;
  }

  @override
  Future<PairResult> pairWait({required int timeoutSecs}) =>
      Completer<PairResult>().future;

  @override
  void pairCancel() {}

  @override
  dynamic noSuchMethod(Invocation i) => super.noSuchMethod(i);
}

/// The PC's default parent in the sample data (D26).
const sampleParent = DefaultParent(
  path: r'C:\Users\me\Documents\Syncmax',
  note: null,
);

class FakeHost implements Host {
  FakeHost({required this.isPhone, DefaultParent? parent})
    : parent = isPhone ? null : (parent ?? sampleParent);

  @override
  final bool isPhone;

  /// What [defaultParent] answers: null on a phone.
  DefaultParent? parent;

  /// What the folder picker answers; null is "cancelled".
  String? picked;

  /// What the file picker answers; empty is "cancelled".
  List<PickedFile> pickedFiles = const [];

  @override
  Future<List<PickedFile>> pickFiles(PickFrom from) async {
    calls.add('pick ${from.name}');
    return pickedFiles;
  }

  /// What the window tells of dragged files.
  final dragging = StreamController<DragEvent>.broadcast(sync: true);

  @override
  Stream<DragEvent> get drags => dragging.stream;

  /// Files shared to Syncmax and not yet taken or dropped (D35).
  List<PickedFile> shared = const [];

  @override
  Future<List<String>> sharedNames() async => [for (final f in shared) f.name];

  @override
  Future<List<PickedFile>> takeShared() async {
    calls.add('take shared');
    final taken = shared;
    shared = const [];
    return taken;
  }

  @override
  Future<void> dropShared() async {
    calls.add('drop shared');
    shared = const [];
  }

  /// What the app registered for shares that arrive while it runs.
  void Function()? onShare;

  @override
  void listenForShares(void Function() onShare) => this.onShare = onShare;

  /// What the screens handed to the OS.
  final calls = <String>[];

  @override
  Future<void> scheduleBackgroundSync(FolderRules rules) async =>
      calls.add('schedule ${jobRules(rules)}');

  @override
  Future<void> syncNowInBackground(FolderRules rules) async =>
      calls.add('sync now ${jobRules(rules)}');

  @override
  Future<DefaultParent?> defaultParent() async => parent;

  @override
  Future<String?> pickFolder() async {
    calls.add('pick');
    return picked;
  }

  @override
  Future<void> open(String location, String path, {required bool dir}) async =>
      calls.add('open${dir ? ' dir' : ''} $location "$path"');

  /// What [thumbnail] answers, by path; null for the rest.
  Map<String, Uint8List> thumbs = const {};
  final thumbsAsked = <String>[];

  @override
  Future<Uint8List?> thumbnail(
    String location,
    String path, {
    required bool video,
    required int px,
  }) async {
    thumbsAsked.add('$path $px${video ? ' video' : ''}');
    return thumbs[path];
  }

  @override
  Future<void> share(String location, List<String> paths) async =>
      calls.add('share $location "${paths.join('|')}"');

  @override
  Future<void> openLink(String url) async => calls.add('link $url');

  @override
  Future<void> notify(NoticeInfo notice) async =>
      calls.add('notify ${notice.tag}: ${notice.title}');

  /// Whether Android allows notifications; null on a PC.
  bool? allowed;

  /// What the user answers when Android asks.
  bool answer = false;

  @override
  Future<bool?> notificationsAllowed() async => allowed;

  @override
  Future<bool> askNotifications() async {
    calls.add('ask notifications');
    return allowed = answer;
  }

  @override
  Future<void> openNotificationSettings() async =>
      calls.add('notification settings');

  /// Whether the user picks a place to save a text, or cancels.
  bool savesText = true;

  @override
  Future<bool> saveText(String name, String text) async {
    calls.add('save $name');
    return savesText;
  }

  /// Start with Windows as the fake registry holds it; null on a phone.
  StartupInfo? startupNow;

  @override
  Future<StartupInfo?> startup() async => startupNow;

  @override
  Future<void> setStartup({required bool on, required bool minimised}) async {
    calls.add('startup $on $minimised');
    startupNow = StartupInfo(enabled: on, minimised: minimised);
  }

  @override
  Future<void> showInFolder(String location, String path) async =>
      calls.add('show $location "$path"');

  @override
  dynamic noSuchMethod(Invocation i) => super.noSuchMethod(i);
}

const noRules = FolderRules(
  noMobileData: false,
  noMetered: false,
  onlyCharging: false,
);

/// A phone's rules for a new folder: wait for Wi-Fi (D29).
const phoneRules = FolderRules(
  noMobileData: true,
  noMetered: false,
  onlyCharging: false,
);

PeerInfo peer(String name, {bool connected = true, bool caughtUp = true}) =>
    PeerInfo(
      id: "a582b39f",
      lastSeenMs: 0,
      name: name,
      connected: connected,
      caughtUp: caughtUp,
    );

/// Each folder made here looks different from the one before.
int _mark = 0;

FolderInfo folder(
  String name,
  String location, {
  List<PeerInfo> peers = const [],
  int needs = 0,
  int conflicts = 0,
  int? guardWaiting,
  int? historyMaxBytes,
  String? lastError,
  bool paused = false,
  FolderRules rules = noRules,
  List<WaitReason> waiting = const [],
  int historyVersions = 0,
  int historyBytes = 0,
}) => FolderInfo(
  mark: _mark++,
  state: '1',
  rules: rules,
  waiting: waiting,
  id: name,
  name: name,
  location: location,
  hasStatus: true,
  idle: needs == 0,
  needs: needs,
  inFlight: 0,
  held: const [],
  guardWaiting: guardWaiting,
  stopped: null,
  lastError: lastError,
  updatedMs: 1,
  conflicts: conflicts,
  peers: peers,
  direction: SyncDirection.twoWay,
  keepDeleted: false,
  notSent: 0,
  ignorePatterns: const [],
  ignoreDefaults: true,
  ignored: 0,
  ignoredIncoming: 0,
  historyKeepDays: 30,
  historyMaxBytes: historyMaxBytes,
  historyVersions: historyVersions,
  historyBytes: historyBytes,
  notApplied: 0,
  paused: paused,
  syncingOnce: false,
);

/// [f] with its auto sync setting changed.
FolderInfo withPaused(FolderInfo f, bool paused) =>
    withSettings(f, paused: paused);

FolderInfo withSettings(
  FolderInfo f, {
  String? name,
  bool? paused,
  FolderRules? rules,
  List<WaitReason>? waiting,
  SyncDirection? direction,
  bool? keepDeleted,
  int? notSent,
  int? notApplied,
  List<String>? ignorePatterns,
  bool? ignoreDefaults,
  int? ignored,
  int? ignoredIncoming,
  int? Function()? historyKeepDays,
  int? Function()? historyMaxBytes,
  int? historyVersions,
  int? historyBytes,
  String? state,
  int? inFlight,
  int? needs,
}) => FolderInfo(
  mark: _mark++,
  state: state ?? f.state,
  historyKeepDays: historyKeepDays == null
      ? f.historyKeepDays
      : historyKeepDays(),
  historyMaxBytes: historyMaxBytes == null
      ? f.historyMaxBytes
      : historyMaxBytes(),
  historyVersions: historyVersions ?? f.historyVersions,
  historyBytes: historyBytes ?? f.historyBytes,
  rules: rules ?? f.rules,
  waiting: waiting ?? f.waiting,
  direction: direction ?? f.direction,
  keepDeleted: keepDeleted ?? f.keepDeleted,
  notSent: notSent ?? f.notSent,
  ignorePatterns: ignorePatterns ?? f.ignorePatterns,
  ignoreDefaults: ignoreDefaults ?? f.ignoreDefaults,
  ignored: ignored ?? f.ignored,
  ignoredIncoming: ignoredIncoming ?? f.ignoredIncoming,
  notApplied: notApplied ?? f.notApplied,
  id: f.id,
  name: name ?? f.name,
  location: f.location,
  hasStatus: f.hasStatus,
  idle: f.idle,
  needs: needs ?? f.needs,
  inFlight: inFlight ?? f.inFlight,
  held: f.held,
  guardWaiting: f.guardWaiting,
  stopped: f.stopped,
  lastError: f.lastError,
  updatedMs: f.updatedMs,
  conflicts: f.conflicts,
  peers: f.peers,
  paused: paused ?? f.paused,
  syncingOnce: f.syncingOnce,
);

/// A device ID as long as a real one (64 hex digits of the public key).
const sampleDeviceId =
    '7c1e9a40d25f83b6e0a4c7d19f2b5e8a3d6c0f9b4e7a1d2c5f8b0e3a6d9c2f15';

/// A diagnostic report as crates/app/src/report.rs writes it, cut short.
const sampleReport = '''
Syncmax diagnostic report
No names, paths, device IDs, addresses or keys are in here.

Made: 2026-12-19 05:00 UTC
Version: 0.2.7
System: windows x86_64, Windows 11 Pro
Accepts connections: yes
Syncing: yes

Folders: 1

Folder 1: path, two-way
  state: has run yes, idle yes, paused no, stopped no, rules waiting 0
  last error: none
  device 1: connected yes, has everything yes, met before yes

Log: the last 2 lines, without their details
2026-12-19 04:58:10 Syncmax opened
2026-12-19 04:58:11 listening
''';

/// GitHub's answer for the latest release, cut to what the app reads.
String releaseJson(String version, {List<String>? files}) => jsonEncode({
  'tag_name': 'v$version',
  'assets': [
    for (final f in files ?? ['syncmax-$version-arm64.apk']) {'name': f},
  ],
});

AppController controller({
  required bool phone,
  List<VersionInfo> versions = const [],
  List<ConflictInfo> open = const [],
  Map<String, List<FileInfo>> files = const {},
  int? pageSize,
  FetchLatest? latest,
  bool Function()? inFront,
}) {
  final c = AppController(
    FakeApp(versions: versions, open: open, files: files, pageSize: pageSize),
    FakeHost(isPhone: phone),
    // Never the real GitHub from a test.
    fetchLatest: latest ?? () async => releaseJson('0.2.6'),
    inFront: inFront ?? () => true,
  );
  c.device = DeviceInfo(
    id: sampleDeviceId,
    name: phone ? 'Pixel 8' : 'DESK-PC',
    listens: !phone,
    port: phone ? 0 : 45170,
  );
  if (!phone) {
    const off = StartupInfo(enabled: false, minimised: false);
    (c.host as FakeHost).startupNow = off;
    c.startup = off;
  }
  c.folders = phone
      ? [
          folder(
            'Camera',
            'Phone storage/DCIM/Camera',
            peers: [peer('DESK-PC')],
            rules: phoneRules,
          ),
          folder(
            'Notes',
            'Phone storage/Documents/Notes',
            peers: [peer('DESK-PC')],
            needs: 12,
            conflicts: 2,
            rules: phoneRules,
          ),
        ]
      : [
          folder(
            r'Documents',
            r'C:\Users\me\Documents',
            peers: [peer('Pixel 8')],
            conflicts: 2,
          ),
          folder(
            'Photos',
            r'D:\Photos',
            peers: [peer('Pixel 8', connected: false)],
          ),
          folder('Music', r'D:\Music', paused: true),
        ];
  (c.app as FakeApp).shown = c.folders;
  return c;
}
