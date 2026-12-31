// Files dropped on the window (D46), through the real UI and the real Rust
// core: what the Windows runner sends in, files in the folder out. Needs no
// port, so it can run next to an installed Syncmax,
// with a home of its own (else it shows that one's window and ends, D53):
//
//   SYNCMAX_HOME=/tmp/home flutter test integration_test/drop_app_test.dart -d windows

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

/// The real one, but it only dials out and never touches the user's
/// startup entry or notifications.
class QuietHost extends DesktopHost {
  @override
  bool get isPhone => true;
  @override
  Future<StartupInfo?> startup() async => null;
  @override
  Future<void> notify(NoticeInfo notice) async {}
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(() async => RustLib.init());

  testWidgets('a folder dropped on the card is copied in', (tester) async {
    final tmp = await Directory.systemTemp.createTemp('syncmax-drop-it');
    String at(List<String> parts) =>
        [tmp.path, ...parts].join(Platform.pathSeparator);
    final source = File(at(['Trip', 'May', 'beach.txt']))
      ..createSync(recursive: true)
      ..writeAsStringSync('dropped');
    Directory(at(['docs'])).createSync();

    final c = AppController(
      await openApp(home: at(['home'])),
      QuietHost(),
      fetchLatest: () async => throw 'no update check in tests',
    );
    await c.setUp('test-pc');
    await c.app.addFolder(location: at(['docs']));
    await c.refresh();
    await tester.pumpWidget(SyncmaxUi(c: c, suggestedName: 'test-pc'));
    await tester.pump(const Duration(seconds: 1));

    final card = find.byKey(ValueKey('drop-${c.folders.single.id}'));
    final point = tester.getCenter(card) * tester.view.devicePixelRatio;
    Future<void> send(String method, List<String> paths) =>
        tester.binding.defaultBinaryMessenger.handlePlatformMessage(
          'dev.syncmax/drop',
          const StandardMethodCodec().encodeMethodCall(
            MethodCall(method, {'x': point.dx, 'y': point.dy, 'paths': paths}),
          ),
          (_) {},
        );
    await send('over', const []);
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('Add to docs'), findsOneWidget);
    await send('drop', [
      at(['Trip']),
    ]);

    final got = File(at(['docs', 'Trip', 'May', 'beach.txt']));
    final end = DateTime.now().add(const Duration(seconds: 30));
    while (find.text('Added 1 file to docs.').evaluate().isEmpty) {
      if (DateTime.now().isAfter(end)) fail('timed out waiting for the copy');
      await tester.pump(const Duration(milliseconds: 200));
    }
    expect(got.readAsStringSync(), 'dropped');
    expect(source.existsSync(), isTrue);
    await c.stop();
  });
}
