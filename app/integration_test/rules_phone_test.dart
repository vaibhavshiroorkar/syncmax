// Network and power rules on the emulator (D29), the phone half. Run by
// app/e2e/rules.sh, which flips the emulator's charger and Wi-Fi with
// `adb` and reads what the folder waits for. Not part of `flutter test`.
//
// The real Android app: MainActivity's `Conditions` watcher pushes the
// state into Rust over JNI; this test only reads `folders()`. It talks to
// the script through files in the app's own `files/rules` folder:
//
//   state     written by the test: the folder's wait reasons, or "none"
//   end       written by the script: finish
//
// Before the loop it schedules the WorkManager jobs with every rule on,
// so the script can read their constraints from `dumpsys jobscheduler`.

import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/host.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/rust/frb_generated.dart';

import 'pc_app_test.dart' show pumpUntil;

const channel = MethodChannel('dev.syncmax/host');

Future<void> main() async {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(() async => RustLib.init());

  testWidgets('phone: a folder waits for its rules and resumes', (
    tester,
  ) async {
    final host = AndroidHost();
    final home = await host.homeDir();
    final dir = Directory('${Directory(home).parent.path}/rules')
      ..createSync(recursive: true);
    final state = File('${dir.path}/state');
    final end = File('${dir.path}/end');

    final trees = await channel.invokeListMethod<String>('grantedTrees') ?? [];
    final tree = trees.where((t) => t.endsWith('SyncmaxTest')).firstOrNull;
    if (tree == null) {
      fail('no SAF grant for SyncmaxTest ($trees): run e2e/grant.sh first');
    }
    final c = AppController(
      await openApp(home: home),
      host,
      fetchLatest: () async => throw 'no update check in tests',
    );
    c.isSetUp ? await c.load() : await c.setUp('rules-phone');
    final f =
        (await c.app.folders()).firstOrNull ??
        await c.app.addFolder(location: tree);
    // A phone's default (D29).
    expect(f.rules.noMobileData, isTrue);
    await c.setRules(
      f,
      const FolderRules(
        noMobileData: true,
        noMetered: true,
        onlyCharging: true,
      ),
    );
    const all = FolderRules(
      noMobileData: true,
      noMetered: false,
      onlyCharging: true,
    );
    await host.scheduleBackgroundSync(all);
    await host.syncNowInBackground(all);

    var last = '';
    await pumpUntil(
      tester,
      () {
        final w = c.folders.firstOrNull?.waiting ?? const [];
        final now = w.isEmpty ? 'none' : w.map((r) => r.name).join(',');
        if (now != last) {
          last = now;
          state.writeAsStringSync(now);
          // ignore: avoid_print
          print('rules test: waiting $now (${folderState(c.folders.first)})');
        }
        return end.existsSync();
      },
      what: 'the script to finish',
      limit: const Duration(minutes: 10),
    );
    await c.stop();
  }, timeout: const Timeout(Duration(minutes: 15)));
}
