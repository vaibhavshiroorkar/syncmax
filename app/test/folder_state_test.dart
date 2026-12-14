import 'package:flutter_test/flutter_test.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/rust/api/app.dart';

FolderInfo folder({
  bool hasStatus = true,
  bool idle = true,
  int needs = 0,
  int? guard,
  String? stopped,
  List<PeerInfo> peers = const [
    PeerInfo(name: 'phone', connected: true, caughtUp: true),
  ],
}) =>
    FolderInfo(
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
      peers: peers,
    );

void main() {
  test('a folder with no peers is not shared yet', () {
    expect(folderState(folder(peers: const [])), 'Not shared yet');
  });

  test('idle, linked and caught up is up to date', () {
    expect(folderState(folder()), 'Up to date');
  });

  test('a missing peer is named', () {
    final f = folder(peers: const [
      PeerInfo(name: 'phone', connected: false, caughtUp: false),
    ]);
    expect(folderState(f), 'Waiting for phone');
  });

  test('work to fetch, the guard and a stop come first', () {
    expect(folderState(folder(needs: 3, idle: false)), 'Syncing: 3 to fetch');
    expect(folderState(folder(guard: 1200)), contains('approval'));
    expect(folderState(folder(stopped: 'marker gone')), 'Stopped: marker gone');
  });

  test('no status yet is starting', () {
    expect(folderState(folder(hasStatus: false)), 'Starting');
  });
}
