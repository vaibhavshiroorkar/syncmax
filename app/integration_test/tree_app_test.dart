// The folder tree of the Files page (D55), through the real UI and the real
// Rust core: folders on the disk in, what the tree shows out. Needs no
// port, so it can run next to an installed Syncmax,
// with a home of its own (else it shows that one's window and ends, D53):
//
//   SYNCMAX_HOME=/tmp/home flutter test integration_test/tree_app_test.dart -d windows

import 'dart:io';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:syncmax/main.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/host.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/rust/frb_generated.dart';

/// The real one, but it never touches the user's startup entry or
/// notifications.
class QuietHost extends DesktopHost {
  /// Set up as a phone, it only dials out; then the pages are a PC's.
  bool setUp = true;
  @override
  bool get isPhone => setUp;
  @override
  Future<StartupInfo?> startup() async => null;
  @override
  Future<void> notify(NoticeInfo notice) async {}
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(() async => RustLib.init());

  testWidgets('the tree shows the folders on the disk and follows them', (
    tester,
  ) async {
    final tmp = await Directory.systemTemp.createTemp('syncmax-tree-it');
    void write(String path) =>
        File([tmp.path, 'docs', ...path.split('/')].join('\\'))
          ..createSync(recursive: true)
          ..writeAsStringSync(path);
    for (final p in ['top.txt', 'Trips/2026/Goa/beach.txt', 'Work/plan.txt']) {
      write(p);
    }

    final host = QuietHost();
    final c = AppController(
      await openApp(home: '${tmp.path}\\home'),
      host,
      fetchLatest: () async => throw 'no update check in tests',
    );
    await c.setUp('test-pc');
    host.setUp = false;
    await c.app.addFolder(location: '${tmp.path}\\docs');
    await c.refresh();
    await tester.pumpWidget(SyncmaxUi(c: c, suggestedName: 'test-pc'));
    await tester.pump(const Duration(seconds: 1));

    Finder key(String k) => find.byKey(ValueKey(k));
    Future<void> shows(Finder f, String what, {bool gone = false}) async {
      final end = DateTime.now().add(const Duration(seconds: 30));
      while (f.evaluate().isEmpty != gone) {
        if (DateTime.now().isAfter(end)) fail('timed out waiting for $what');
        await tester.pump(const Duration(milliseconds: 100));
      }
      await tester.pump(const Duration(milliseconds: 400));
    }

    await tester.tap(key('files-${c.folders.single.id}'));
    await shows(key('tree-Trips'), 'the first scan');
    expect(key('tree-open-Trips'), findsOneWidget);
    expect(key('tree-open-Work'), findsNothing);

    await tester.tap(key('tree-open-Trips'));
    await shows(key('tree-open-Trips/2026'), 'the open folder');
    await tester.tap(key('tree-open-Trips/2026'));
    await shows(key('tree-Trips/2026/Goa'), 'the folder in it');
    await tester.tap(key('tree-Trips/2026/Goa'));
    await shows(key('file-Trips/2026/Goa/beach.txt'), 'its files');

    // Changed outside Syncmax: nobody presses anything.
    write('Work/2027/new.txt');
    await shows(key('tree-open-Work'), 'the new folder');
    Directory('${tmp.path}\\docs\\Trips').deleteSync(recursive: true);
    await shows(key('tree-Trips'), 'the folder to go', gone: true);

    await tester.tap(key('tree-'));
    await shows(key('file-top.txt'), 'the top again');
    await c.stop();
  });
}
