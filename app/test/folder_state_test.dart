import 'package:flutter_test/flutter_test.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/rust/api/app.dart';

FolderInfo folder({
  bool hasStatus = true,
  bool idle = true,
  int needs = 0,
  int? guard,
  String? stopped,
  bool paused = false,
  bool syncingOnce = false,
  List<WaitReason> waiting = const [],
  List<PeerInfo> peers = const [
    PeerInfo(
      id: 'p',
      lastSeenMs: 0,
      name: 'phone',
      connected: true,
      caughtUp: true,
    ),
  ],
}) => FolderInfo(
  mark: 0,
  state: '1',
  rules: const FolderRules(
    noMobileData: false,
    noMetered: false,
    onlyCharging: false,
  ),
  waiting: waiting,
  id: 'f',
  name: 'Docs',
  location: r'C:\Docs',
  hasStatus: hasStatus,
  idle: idle,
  needs: needs,
  inFlight: 0,
  held: const [],
  guardWaiting: guard,
  stopped: stopped,
  updatedMs: 1,
  conflicts: 0,
  peers: peers,
  direction: SyncDirection.twoWay,
  keepDeleted: false,
  notSent: 0,
  ignorePatterns: const [],
  ignoreDefaults: true,
  ignored: 0,
  ignoredIncoming: 0,
  historyKeepDays: 30,
  historyVersions: 0,
  historyBytes: 0,
  notApplied: 0,
  paused: paused,
  syncingOnce: syncingOnce,
);

void main() {
  test('a folder with no peers is not shared yet', () {
    expect(folderState(folder(peers: const [])), 'Not shared yet');
  });

  test('idle, linked and caught up is up to date', () {
    expect(folderState(folder()), 'Up to date');
  });

  test('a missing peer is named', () {
    final f = folder(
      peers: const [
        PeerInfo(
          id: 'p',
          lastSeenMs: 0,
          name: 'phone',
          connected: false,
          caughtUp: false,
        ),
      ],
    );
    expect(folderState(f), 'Waiting for phone');
  });

  test('work to fetch, the guard and a stop come first', () {
    expect(folderState(folder(needs: 3, idle: false)), 'Syncing: 3 to fetch');
    expect(folderState(folder(guard: 1200)), contains('approval'));
    expect(folderState(folder(stopped: 'marker gone')), 'Stopped: marker gone');
  });

  test('a paused folder says so, before work, links and sharing', () {
    expect(folderState(folder(paused: true)), 'Paused');
    expect(folderState(folder(paused: true, needs: 3, idle: false)), 'Paused');
    expect(folderState(folder(paused: true, peers: const [])), 'Paused');
    expect(
      folderState(folder(paused: true, syncingOnce: true)),
      'Syncing once, then paused',
    );
    // "Paused" means only the user's pause; the guard waits for approval.
    expect(folderState(folder(guard: 12)), 'Waiting for approval: 12 changes');
    // A missing folder is still the first thing to say.
    expect(
      folderState(folder(paused: true, stopped: 'marker gone')),
      'Stopped: marker gone',
    );
  });

  test('no status yet is starting', () {
    expect(folderState(folder(hasStatus: false)), 'Starting');
  });

  test('a folder waiting for its rules says what for (D29)', () {
    expect(
      folderState(folder(waiting: [WaitReason.wifi])),
      'Waiting for Wi-Fi',
    );
    expect(
      folderState(folder(waiting: [WaitReason.wifi, WaitReason.charging])),
      'Waiting for Wi-Fi and charging',
    );
    expect(
      folderState(folder(waiting: [WaitReason.unmetered])),
      'Waiting for an unmetered network',
    );
    expect(
      folderState(folder(waiting: [WaitReason.checking])),
      'Checking network and power',
    );
    // Before work and links: a waiting folder has dropped them.
    expect(
      folderState(
        folder(waiting: [WaitReason.charging], needs: 3, idle: false),
      ),
      'Waiting for charging',
    );
    expect(
      folderState(folder(waiting: [WaitReason.wifi], syncingOnce: true)),
      'Syncing once, then waiting',
    );
    // The user's pause and a missing folder come first.
    expect(
      folderState(folder(waiting: [WaitReason.wifi], paused: true)),
      'Paused',
    );
    expect(
      folderState(folder(waiting: [WaitReason.wifi], stopped: 'gone')),
      'Stopped: gone',
    );
  });
}
