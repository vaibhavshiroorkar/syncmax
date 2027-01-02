// End to end, the PC half (M4 step 9). Run by app/e2e/run.sh, which runs
// the phone half (e2e_phone_test.dart) on the emulator at the same time
// and passes files between the two. Not part of `flutter test`.
//
// The real PC app UI and Rust core: set up, add a folder, show the pairing
// QR (saved as a PNG for the phone), wait for the phone to pair, then wait
// for the phone's files: one synced live, one by a WorkManager job.
//
// Needs SYNCMAX_E2E_DIR (an empty folder). Listens on port 45171.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/main.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/rust/frb_generated.dart';

import 'pc_app_test.dart' show FakeHost, pumpUntil, qrPng;

String join(String a, String b) => '$a${Platform.pathSeparator}$b';

Future<void> main() async {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(() async => RustLib.init());

  testWidgets('PC half: pair the phone by QR, then get its files', (
    tester,
  ) async {
    final e2e = Platform.environment['SYNCMAX_E2E_DIR'];
    if (e2e == null) fail('SYNCMAX_E2E_DIR is not set: run app/e2e/run.sh');
    final folder = Directory(join(e2e, 'pc-folder'))
      ..createSync(recursive: true);
    File(join(folder.path, 'from-pc.txt')).writeAsStringSync('made on the pc');

    // Not the app's own port: a Syncmax in use on this PC holds that one.
    final app = await openApp(home: join(e2e, 'home-pc'));
    await app.setUp(name: 'e2e-pc', port: 45171);
    final pc = AppController(
      app,
      FakeHost(isPhone: false, folder: folder.path, parent: e2e),
      fetchLatest: () async => throw 'no update check in tests',
    );
    await tester.pumpWidget(SyncmaxUi(c: pc, suggestedName: 'e2e-pc'));
    await pc.load();
    await pumpUntil(
      tester,
      () => find.byKey(const Key('add-folder')).evaluate().isNotEmpty,
      what: 'the home page',
    );
    await tester.tap(find.byKey(const Key('add-folder')));
    await pumpUntil(
      tester,
      () => find.byKey(const Key('new-folder-name')).evaluate().isNotEmpty,
      what: 'the add-folder sheet',
    );
    await tester.enterText(
      find.byKey(const Key('new-folder-name')),
      'pc-folder',
    );
    await tester.pump();
    await tester.tap(find.byKey(const Key('create-folder')));
    // The sheet's own text field shows the name too: wait for it to close.
    await pumpUntil(
      tester,
      () =>
          find.byKey(const Key('new-folder-name')).evaluate().isEmpty &&
          find.text('pc-folder').evaluate().isNotEmpty,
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
    expect(code, endsWith('/give'));
    // The QR exactly as the page shows it, as a PNG the phone will read.
    await qrPng(tester, join(e2e, 'pair.png.part'));
    File(join(e2e, 'pair.png.part')).renameSync(join(e2e, 'pair.png'));
    stdout.writeln('e2e-pc: QR written');

    await pumpUntil(
      tester,
      () => find.byKey(const Key('pair-result')).evaluate().isNotEmpty,
      what: 'the phone to pair',
      limit: const Duration(minutes: 10),
    );
    stdout.writeln('e2e-pc: paired');

    final live = File(join(folder.path, 'from-phone.txt'));
    await pumpUntil(
      tester,
      live.existsSync,
      what: 'the file synced live from the phone',
      limit: const Duration(minutes: 5),
    );
    expect(live.readAsStringSync().trim(), 'made on the phone');
    stdout.writeln('e2e-pc: got from-phone.txt');

    final job = File(join(folder.path, 'from-phone-job.txt'));
    await pumpUntil(
      tester,
      job.existsSync,
      what: 'the file synced by the WorkManager job',
      limit: const Duration(minutes: 10),
    );
    expect(job.readAsStringSync().trim(), 'made while syncmax was closed');
    stdout.writeln('e2e-pc: got from-phone-job.txt');
    // Stay up until the phone's job has confirmed the sync: it needs the
    // PC connected for a moment after the last file.
    await pumpUntil(
      tester,
      File(join(e2e, 'end')).existsSync,
      what: 'the script to see the job end',
      limit: const Duration(minutes: 10),
    );

    // The phone's job has ended, so the PC waits for it; nothing is left
    // to fetch and nothing stopped.
    await pc.refresh();
    final f = pc.folders.single;
    expect(f.stopped, isNull);
    expect(f.needs, 0);
    expect(f.lastError, isNull);
    await pc.stop();
  }, timeout: const Timeout(Duration(minutes: 30)));
}
