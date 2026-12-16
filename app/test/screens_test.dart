// Every screen drawn in the family theme, light and dark, at phone and PC
// size, over a fake Rust side. A layout overflow fails the test.
//
// Screenshots for docs/DESIGN.md comparisons, with the real fonts (Windows
// dev machine only; writes app/build/screens/*.png):
//   flutter test --update-goldens --dart-define=SHOTS=true test/screens_test.dart

import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/host.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/ui/home_page.dart';
import 'package:syncmax/src/ui/pair_join_page.dart';
import 'package:syncmax/src/ui/pair_show_page.dart';
import 'package:syncmax/src/ui/setup_page.dart';
import 'package:syncmax/src/ui/theme.dart';

const shots = bool.fromEnvironment('SHOTS');

/// Answers the calls the screens make; never finishes a pairing.
class FakeApp implements SyncmaxApp {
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
  peers: peers,
);

AppController controller({required bool phone}) {
  final c = AppController(FakeApp(), FakeHost(isPhone: phone));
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
          ),
        ]
      : [
          folder(
            r'Documents',
            r'C:\Users\me\Documents',
            peers: [peer('Pixel 8')],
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

/// The fonts the theme names, from Windows and the Flutter SDK, so the
/// screenshots show real text instead of the test font's boxes.
Future<void> loadFonts() async {
  final sdk =
      Platform.environment['FLUTTER_ROOT'] ??
      File(Platform.resolvedExecutable).parent.parent.parent.parent.parent.path;
  final material = '$sdk/bin/cache/artifacts/material_fonts';
  const win = r'C:\Windows\Fonts';
  Future<void> family(String name, List<String> files) async {
    final loader = FontLoader(name);
    for (final f in files) {
      final bytes = File(f).readAsBytesSync();
      loader.addFont(Future.value(ByteData.sublistView(bytes)));
    }
    await loader.load();
  }

  await family('Roboto', [
    for (final w in ['regular', 'medium', 'bold']) '$material/roboto-$w.ttf',
  ]);
  // Static Segoe UI stands in for the variable Segoe UI Variable: Flutter's
  // test fonts do not pick a variable font's weights by name.
  await family('Segoe UI Variable Text', [
    '$win/segoeui.ttf',
    '$win/seguisb.ttf',
    '$win/segoeuib.ttf',
  ]);
  await family('MaterialIcons', ['$material/materialicons-regular.otf']);
}

typedef Screen = Widget Function(AppController c, bool phone);

final screens = <String, Screen>{
  'setup': (c, phone) =>
      SetupPage(c: c, suggested: phone ? 'Pixel 8' : 'DESK-PC'),
  'home': (c, phone) => HomePage(c: c),
  'home-empty': (c, phone) => HomePage(c: c..folders = const []),
  'join': (c, phone) => PairJoinPage(c: c, android: phone),
  'pair': (c, phone) => PairShowPage(c: c),
};

void main() {
  setUpAll(() async {
    if (shots) await loadFonts();
  });

  for (final phone in [true, false]) {
    for (final dark in [false, true]) {
      for (final entry in screens.entries) {
        if (phone && entry.key == 'pair') continue; // PC only
        final name =
            '${phone ? 'phone' : 'pc'}-${entry.key}-${dark ? 'dark' : 'light'}';
        testWidgets(name, (tester) async {
          tester.view.devicePixelRatio = phone ? 2 : 1;
          tester.view.physicalSize = phone
              ? const Size(720, 1560)
              : const Size(1280, 720);
          addTearDown(tester.view.reset);
          final platform = phone
              ? TargetPlatform.android
              : TargetPlatform.windows;
          final c = controller(phone: phone);
          await tester.pumpWidget(
            MaterialApp(
              debugShowCheckedModeBanner: false,
              theme: maxTheme(Brightness.light, platform: platform),
              darkTheme: maxTheme(Brightness.dark, platform: platform),
              themeMode: dark ? ThemeMode.dark : ThemeMode.light,
              home: entry.value(c, phone),
            ),
          );
          if (entry.key == 'pair') {
            await tester.tap(find.byKey(const Key('show-code')));
          }
          await tester.pump(const Duration(milliseconds: 300));
          expect(tester.takeException(), isNull);
          if (shots) {
            await expectLater(
              find.byType(MaterialApp),
              matchesGoldenFile('../build/screens/$name.png'),
            );
          }
        });
      }
    }
  }
}
