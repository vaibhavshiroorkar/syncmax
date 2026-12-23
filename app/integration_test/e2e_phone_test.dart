// End to end, the phone half (M4 step 9), on the emulator. Run by
// app/e2e/run.sh with the PC half (e2e_pc_test.dart). Not part of
// `flutter test`.
//
// The real Android app: its home, the Kotlin host, SAF and WorkManager.
// The script talks to this test through files in the app's own `files/e2e`
// folder (it writes them with `adb shell run-as`):
//
//   pair.png  the PC's QR; read with the app's own scanner code
//   stop      close the live daemon, as when the app leaves the screen
//   bg        run one WorkManager "sync now" job
//   end       the script has seen the job's result; finish
//
// and the test answers with `joined` and `stopped`. The synced folder is
// the SAF tree the self-test granted (`primary:SyncmaxTest`).

import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/main.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/host.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/rust/frb_generated.dart';
import 'package:syncmax/src/ui/pair_join_page.dart';

import 'pc_app_test.dart' show pumpUntil;

const channel = MethodChannel('dev.syncmax/host');

Future<void> main() async {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(() async => RustLib.init());

  testWidgets('phone half: join by QR image, sync live and in a job', (tester) async {
    final host = AndroidHost();
    final home = await host.homeDir();
    final e2e = Directory('${Directory(home).parent.path}/e2e');
    File sig(String name) => File('${e2e.path}/$name');
    Future<void> waitFor(String name, {int minutes = 10}) => pumpUntil(
        tester, sig(name).existsSync,
        what: 'the script to write $name', limit: Duration(minutes: minutes));

    // A fresh phone: no device, no folders. WorkManager jobs use this home.
    if (Directory(home).existsSync()) Directory(home).deleteSync(recursive: true);
    final trees = await channel.invokeListMethod<String>('grantedTrees') ?? [];
    final tree = trees.where((t) => t.endsWith('SyncmaxTest')).firstOrNull;
    if (tree == null) {
      fail('no SAF grant for SyncmaxTest ($trees): run the self-test first (run.sh does)');
    }

    final c = AppController(
      await openApp(home: home),
      host,
      fetchLatest: () async => throw 'no update check in tests',
    );
    await tester.pumpWidget(SyncmaxUi(c: c, suggestedName: 'e2e-phone'));
    await tester.tap(find.byKey(const Key('set-up')));
    await pumpUntil(tester, () => c.isSetUp, what: 'set up');
    expect(c.device!.listens, isFalse);

    await waitFor('pair.png');
    final code = await codeFromImage(sig('pair.png').path);
    expect(code, isNotNull, reason: 'the scanner found no Syncmax code in the PNG');
    expect(code, endsWith('/give'));
    final joined = await joinWithCode(c, code!, location: tree);
    expect(joined!.peerName, 'e2e-pc');
    sig('joined').writeAsStringSync('ok');

    // Live sync runs while the script checks files on both sides.
    await waitFor('stop');
    await c.stop();
    sig('stopped').writeAsStringSync('ok');

    await waitFor('bg');
    await c.syncInBackground();
    await waitFor('end', minutes: 15);
  }, timeout: const Timeout(Duration(minutes: 40)));
}
