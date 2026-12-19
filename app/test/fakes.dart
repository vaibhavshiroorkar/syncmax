// The fake Rust side and sample data the widget tests draw screens with.

import 'dart:async';

import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/host.dart';
import 'package:syncmax/src/rust/api/app.dart';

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

/// Answers the calls the screens make; never finishes a pairing.
class FakeApp implements SyncmaxApp {
  FakeApp({this.versions = const [], this.open = const []});

  final List<VersionInfo> versions;
  final List<ConflictInfo> open;
  final calls = <String>[];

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

  @override
  Future<List<FolderInfo>> folders() async => const [];

  @override
  Future<String> pairShowGive({String? folder}) async =>
      'syncmax:1:give:EXAMPLE-ONLY-NOT-A-REAL-CODE-7Q2M9X4K8B';

  @override
  Future<PairResult> pairWait({required int timeoutSecs}) =>
      Completer<PairResult>().future;

  @override
  void pairCancel() {}

  @override
  dynamic noSuchMethod(Invocation i) => super.noSuchMethod(i);
}

class FakeHost implements Host {
  FakeHost({required this.isPhone});

  @override
  final bool isPhone;

  @override
  dynamic noSuchMethod(Invocation i) => super.noSuchMethod(i);
}

PeerInfo peer(String name, {bool connected = true, bool caughtUp = true}) =>
    PeerInfo(name: name, connected: connected, caughtUp: caughtUp);

FolderInfo folder(
  String name,
  String location, {
  List<PeerInfo> peers = const [],
  int needs = 0,
  int conflicts = 0,
  String? lastError,
}) => FolderInfo(
  id: name,
  name: name,
  location: location,
  hasStatus: true,
  idle: needs == 0,
  needs: needs,
  inFlight: 0,
  held: const [],
  guardWaiting: null,
  stopped: null,
  lastError: lastError,
  updatedMs: 1,
  conflicts: conflicts,
  peers: peers,
);

AppController controller({
  required bool phone,
  List<VersionInfo> versions = const [],
  List<ConflictInfo> open = const [],
}) {
  final c = AppController(
    FakeApp(versions: versions, open: open),
    FakeHost(isPhone: phone),
  );
  c.device = DeviceInfo(
    id: 'd',
    name: phone ? 'Pixel 8' : 'DESK-PC',
    listens: !phone,
  );
  c.folders = phone
      ? [
          folder(
            'Camera',
            'Phone storage/DCIM/Camera',
            peers: [peer('DESK-PC')],
          ),
          folder(
            'Notes',
            'Phone storage/Documents/Notes',
            peers: [peer('DESK-PC')],
            needs: 12,
            conflicts: 2,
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
          folder('Music', r'D:\Music'),
        ];
  return c;
}
