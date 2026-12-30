// The PC app end to end on Windows, through its real UI and the real Rust
// core: set the device up, add a folder, show the pairing QR, let a second
// app (standing in for the phone, same process, its own home) join with the
// code read back from the QR image, and sync a file each way.
//
// Uses port 45170 and this machine's LAN address, like the real app: quit
// a running Syncmax first.

import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter/rendering.dart';
import 'package:syncmax/main.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/host.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/rust/frb_generated.dart';
import 'package:syncmax/src/ui/pair_join_page.dart';

class FakeHost implements Host {
  FakeHost({required this.isPhone, required this.folder, this.parent});

  @override
  final bool isPhone;
  final String folder;

  /// The default parent new folders go under (D26); null as on a phone.
  final String? parent;

  @override
  Future<String> homeDir() async => throw UnimplementedError();
  @override
  Future<String?> pickFolder() async => folder;
  @override
  Stream<DragEvent> get drags => const Stream.empty();
  @override
  Future<DefaultParent?> defaultParent() async =>
      parent == null ? null : DefaultParent(path: parent!, note: null);
  @override
  Future<String> deviceName() async => isPhone ? 'test-phone' : 'test-pc';
  @override
  Future<void> scheduleBackgroundSync(FolderRules rules) async {}
  @override
  Future<void> syncNowInBackground(FolderRules rules) async {}
  @override
  Future<void> open(String location, String path, {required bool dir}) async {}
  @override
  Future<void> share(String location, List<String> paths) async {}
  @override
  Future<void> showInFolder(String location, String path) async {}
  @override
  Future<Uint8List?> thumbnail(
    String location,
    String path, {
    required bool video,
    required int px,
  }) async => null;
  @override
  Future<void> openLink(String url) async {}
  @override
  Future<List<PickedFile>> pickFiles(PickFrom from) async => const [];
  @override
  Future<List<String>> sharedNames() async => const [];
  @override
  Future<List<PickedFile>> takeShared() async => const [];
  @override
  Future<void> dropShared() async {}
  @override
  void listenForShares(void Function() onShare) {}
  // Nor a real notification.
  @override
  Future<void> notify(NoticeInfo notice) async {}
  @override
  Future<bool?> notificationsAllowed() async => null;
  @override
  Future<bool> askNotifications() async => true;
  @override
  Future<void> openNotificationSettings() async {}
  @override
  Future<bool> saveText(String name, String text) async => false;
  // Never the user's real Run key from a test.
  @override
  Future<StartupInfo?> startup() async => null;
  @override
  Future<void> setStartup({required bool on, required bool minimised}) async =>
      throw UnimplementedError();
}

Future<void> pumpUntil(
  WidgetTester tester,
  bool Function() done, {
  String what = 'condition',
  Duration limit = const Duration(seconds: 60),
}) async {
  final end = DateTime.now().add(limit);
  while (!done()) {
    if (DateTime.now().isAfter(end)) fail('timed out waiting for $what');
    await tester.pump(const Duration(milliseconds: 200));
  }
}

/// The QR as the pairing page shows it, saved as a PNG: what a phone's
/// camera or a screenshot sees.
Future<File> qrPng(WidgetTester tester, String path) async {
  final box = tester.renderObject<RenderRepaintBoundary>(
    find.byKey(const Key('pair-qr-image')),
  );
  final image = await box.toImage(pixelRatio: 2);
  final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
  return File(path)..writeAsBytesSync(bytes!.buffer.asUint8List());
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(() async => RustLib.init());

  testWidgets('the PC app pairs a phone by QR and they sync', (tester) async {
    final tmp = await Directory.systemTemp.createTemp('syncmax-pc-it');
    final pcDir = Directory('${tmp.path}${Platform.pathSeparator}docs')
      ..createSync();
    final phoneDir = '${tmp.path}${Platform.pathSeparator}phone';
    File('${pcDir.path}${Platform.pathSeparator}hello.txt')
        .writeAsStringSync('from the pc');

    final pc = AppController(
      await openApp(home: '${tmp.path}${Platform.pathSeparator}home-pc'),
      FakeHost(isPhone: false, folder: pcDir.path, parent: tmp.path),
      fetchLatest: () async => throw 'no update check in tests',
    );
    await tester.pumpWidget(SyncmaxUi(c: pc, suggestedName: 'test-pc'));
    await tester.tap(find.byKey(const Key('set-up')));
    await pumpUntil(
      tester,
      () => find.byKey(const Key('add-folder')).evaluate().isNotEmpty,
      what: 'the home page',
    );
    expect(pc.device!.listens, isTrue);

    // The add-folder sheet with the default parent: `docs` exists there,
    // so it is used as it is (D26).
    await tester.tap(find.byKey(const Key('add-folder')));
    await pumpUntil(
      tester,
      () => find.byKey(const Key('new-folder-name')).evaluate().isNotEmpty,
      what: 'the add-folder sheet',
    );
    await tester.enterText(find.byKey(const Key('new-folder-name')), 'docs');
    await tester.pump();
    await tester.tap(find.byKey(const Key('create-folder')));
    // The sheet's own text field shows 'docs' too, so wait for the sheet
    // to close before looking for the card.
    await pumpUntil(
      tester,
      () =>
          find.byKey(const Key('new-folder-name')).evaluate().isEmpty &&
          find.text('docs').evaluate().isNotEmpty,
      what: 'the folder card',
    );

    await tester.tap(find.byKey(const Key('pair-phone')));
    await pumpUntil(
      tester,
      () => find.byKey(const Key('show-code')).evaluate().isNotEmpty,
      what: 'the pairing page',
    );
    await tester.tap(find.byKey(const Key('show-code')));
    await pumpUntil(
      tester,
      () => find.byKey(const Key('pair-qr')).evaluate().isNotEmpty,
      what: 'the QR code',
    );
    final code = tester
        .widget<SelectableText>(find.byKey(const Key('pair-code')))
        .data!;
    expect(code, startsWith('syncmax:'));
    expect(code, endsWith('/give'));
    final png = await qrPng(
      tester,
      '${tmp.path}${Platform.pathSeparator}pair.png',
    );
    expect(png.lengthSync(), greaterThan(1000));

    // The "phone": its own home, dial-only, keeps the folder at phoneDir.
    final phone = AppController(
      await openApp(home: '${tmp.path}${Platform.pathSeparator}home-phone'),
      FakeHost(isPhone: true, folder: phoneDir),
      fetchLatest: () async => throw 'no update check in tests',
    );
    await phone.setUp('test-phone');
    expect(phone.device!.listens, isFalse);
    final joined = await joinWithCode(phone, code);
    expect(joined!.peerName, 'test-pc');
    await pumpUntil(
      tester,
      () => find.byKey(const Key('pair-result')).evaluate().isNotEmpty,
      what: 'the PC to report the pairing',
    );
    expect(find.textContaining('Paired with test-phone'), findsOneWidget);

    final got = File('$phoneDir${Platform.pathSeparator}hello.txt');
    await pumpUntil(tester, got.existsSync, what: 'the PC file on the phone');
    expect(got.readAsStringSync(), 'from the pc');
    File('$phoneDir${Platform.pathSeparator}reply.txt')
        .writeAsStringSync('from the phone');
    final back = File('${pcDir.path}${Platform.pathSeparator}reply.txt');
    await pumpUntil(tester, back.existsSync, what: 'the phone file on the PC');

    // Back on the home page the folder reads as up to date.
    await tester.pageBack();
    await pumpUntil(
      tester,
      () => find.textContaining('Up to date').evaluate().isNotEmpty,
      what: 'up to date',
    );

    final docs = pc.folders.single;
    expect(docs.peers.single.lastSeenMs, greaterThan(0));
    await pc.renameFolder(docs, 'Work');
    expect(pc.folders.single.name, 'Work');
    expect(pc.folders.single.id, docs.id);
    await pc.removeFolder(pc.folders.single);
    expect(pc.folders, isEmpty);
    expect(back.readAsStringSync(), 'from the phone');
    expect(got.readAsStringSync(), 'from the pc');

    await phone.stop();
    await pc.stop();
  });
}
