// Every screen drawn in the family theme, light and dark, at phone and PC
// size, over a fake Rust side. A layout overflow fails the test.
//
// Screenshots for docs/DESIGN.md comparisons, with the real fonts (Windows
// dev machine only; writes app/build/screens/*.png):
//   flutter test --update-goldens --dart-define=SHOTS=true test/screens_test.dart

import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/ui/approval_page.dart';
import 'package:syncmax/src/ui/arrange.dart';
import 'package:syncmax/src/ui/conflicts_page.dart';
import 'package:syncmax/src/ui/diagnostics_page.dart';
import 'package:syncmax/src/ui/files_page.dart';
import 'package:syncmax/src/ui/viewer.dart';
import 'package:syncmax/src/ui/history_page.dart';
import 'package:syncmax/src/ui/home_page.dart';
import 'package:syncmax/src/ui/pair_join_page.dart';
import 'package:syncmax/src/ui/pair_show_page.dart';
import 'package:syncmax/src/ui/settings_page.dart';
import 'package:syncmax/src/ui/share_page.dart';
import 'package:syncmax/src/ui/setup_page.dart';
import 'package:syncmax/src/ui/share_folder_sheet.dart';
import 'package:syncmax/src/ui/theme.dart';
import 'package:syncmax/src/words.dart';

import 'fakes.dart';

const shots = bool.fromEnvironment('SHOTS');

AppController _withHeld(AppController c) {
  final f = folder(
    'Documents',
    r'C:\Users\me\Documents\Syncmax',
    peers: [peer('DESK-PC')],
    needs: 63,
    guardWaiting: 63,
  );
  (c.app as FakeApp).held = const HeldChanges(
    deletes: 60,
    edits: 3,
    files: [
      HeldFile(path: 'Photos/2026/beach.jpg', deleted: true),
      HeldFile(path: 'Photos/2026/harbour at sunset.jpg', deleted: true),
      HeldFile(path: 'notes.txt', deleted: true),
      HeldFile(path: 'Reports/2026/budget.xlsx', deleted: false),
    ],
  );
  return c..folders = [f];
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

/// Screens a phone does not have: it shows no code, and its add-folder
/// opens the system picker.
const _pcOnly = {'pair', 'add-folder'};

/// A PC opens its file dialog at once.
const _phoneOnly = {'files-add'};

Widget _textPage(AppController c, String path, String text) {
  (c.app as FakeApp).contents = {path: utf8.encode(text)};
  return TextPage(
    c: c,
    folder: c.folders.first,
    file: fileItem(path, size: text.length),
  );
}

const _notes =
    'Call the bank on Monday.\n\nMilk, bread, two lemons and a very long '
    'line that has to wrap on a phone.\n';

const _trip = '''
# Trip to the coast

Leave **early**, take the _slow_ road. See [the map](https://example.org).

## Packing

- Towels
  - the big ones
- [x] Sunscreen
- [ ] Book

1. Pick up Sam
2. Fuel

| Day | Plan |
|---|---|
| Friday | Drive |
| Saturday | Swim |

> Bring the tent, says Ann.

```
wake --at 05:30
```

![the beach](beach.jpg)
''';

/// Screens that need the fake to hold history, conflicts or files.
const _withData = {
  'history',
  'conflicts',
  'files',
  'files-sub',
  'files-tiles',
  'files-picked',
  'files-tiles-picked',
  'files-add',
  'files-rename',
  'move',
};

final screens = <String, Screen>{
  'setup': (c, phone) =>
      SetupPage(c: c, suggested: phone ? 'Pixel 8' : 'DESK-PC'),
  'home': (c, phone) => HomePage(c: c),
  // A newer version is out (D36).
  'home-update': (c, phone) => HomePage(c: _withUpdate(c)),
  'home-empty': (c, phone) => HomePage(c: c..folders = const []),
  'join': (c, phone) => PairJoinPage(c: c, android: phone),
  'pair': (c, phone) => PairShowPage(c: c),
  // The PC gets a folder from the phone (D59).
  'pair-gets': (c, phone) => PairShowPage(c: c),
  'share-folder': (c, phone) => Scaffold(body: ShareFolderSheet(c: c)),
  'history': (c, phone) => HistoryPage(c: c, folder: c.folders.first),
  // What happened in the folder (D60).
  'history-log': (c, phone) {
    (c.app as FakeApp).log = sampleLog;
    return HistoryPage(c: c, folder: c.folders.first);
  },
  'history-empty': (c, phone) => HistoryPage(c: c, folder: c.folders.first),
  'conflicts': (c, phone) => ConflictsPage(c: c, folder: c.folders.first),
  // Many changes held back (rule 5): the card, then the review.
  'home-held': (c, phone) => HomePage(c: _withHeld(c)),
  'approval': (c, phone) =>
      ApprovalPage(c: _withHeld(c), folder: c.folders.first),
  'files': (c, phone) => FilesPage(c: c, folder: c.folders.first),
  // Where to add files from, on a phone (D41).
  'files-add': (c, phone) => FilesPage(c: c, folder: c.folders.first),
  'files-rename': (c, phone) => FilesPage(c: c, folder: c.folders.first),
  'move': (c, phone) => MovePage(
    c: c,
    folder: c.folders.first,
    files: [fileItem('notes.txt'), fileItem('budget-notes.md')],
    start: '',
  ),
  // A file in the app (D40).
  'viewer-markdown': (c, phone) => _textPage(c, 'trip.md', _trip),
  'viewer-text': (c, phone) => _textPage(c, 'notes.txt', _notes),
  'viewer-details': (c, phone) => _textPage(c, 'notes.txt', _notes),
  // As tiles (D39).
  'files-tiles': (c, phone) => FilesPage(
    c: c..settings = c.settings.copyWith(filesGrid: true),
    folder: c.folders.first,
  ),
  'files-sub': (c, phone) =>
      FilesPage(c: c, folder: c.folders.first, dir: 'Reports/2026'),
  // Several files picked (D51).
  'files-picked': (c, phone) => FilesPage(c: c, folder: c.folders.first),
  'files-tiles-picked': (c, phone) => FilesPage(
    c: c..settings = c.settings.copyWith(filesGrid: true),
    folder: c.folders.first,
  ),
  'files-empty': (c, phone) => FilesPage(c: c, folder: c.folders.first),
  'conflicts-empty': (c, phone) => ConflictsPage(c: c, folder: c.folders.first),
  // The home screen with the first folder's settings sheet open (D25).
  'settings': (c, phone) => HomePage(c: c),
  'settings-backup': (c, phone) => HomePage(
    c: c
      ..folders = [
        withSettings(
          c.folders.first,
          direction: SyncDirection.receiveOnly,
          keepDeleted: true,
          notSent: 2,
        ),
        ...c.folders.skip(1),
      ],
  ),
  'settings-send': (c, phone) => HomePage(
    c: c
      ..folders = [
        withSettings(
          c.folders.first,
          direction: SyncDirection.sendOnly,
          notApplied: 3,
        ),
        ...c.folders.skip(1),
      ],
  ),
  // The settings sheet scrolled to ignore patterns (D28).
  'settings-ignore': (c, phone) => HomePage(
    c: c
      ..folders = [
        withSettings(
          c.folders.first,
          ignorePatterns: const ['node_modules/', '*.tmp', '/build'],
          ignored: 4,
          ignoredIncoming: 2,
        ),
        ...c.folders.skip(1),
      ],
  ),
  // The PC's add-folder sheet with Documents/Syncmax (D26).
  'add-folder': (c, phone) => HomePage(c: c),
  // The settings sheet scrolled to network and power rules, with the
  // folder waiting for one of them (D29).
  'settings-network': (c, phone) => HomePage(
    c: c
      ..folders = [
        withSettings(
          c.folders.first,
          rules: FolderRules(
            noMobileData: phone,
            noMetered: !phone,
            onlyCharging: false,
          ),
          waiting: [phone ? WaitReason.wifi : WaitReason.unmetered],
        ),
        ...c.folders.skip(1),
      ],
  ),
  'settings-folder': (c, phone) => HomePage(
    c: c
      ..folders = [
        folder(
          c.folders.first.name,
          c.folders.first.location,
          peers: [
            peer(phone ? 'DESK-PC' : 'Pixel 8'),
            PeerInfo(
              id: '5f8a324e',
              name: 'Laptop',
              connected: false,
              caughtUp: false,
              lastSeenMs: clock()
                  .subtract(const Duration(hours: 3))
                  .millisecondsSinceEpoch,
            ),
          ],
        ),
        ...c.folders.skip(1),
      ],
  ),
  // The settings sheet scrolled to History (D31), with versions kept and
  // a size limit.
  'settings-history': (c, phone) => HomePage(
    c: c
      ..folders = [
        withSettings(
          c.folders.first,
          historyVersions: 42,
          historyBytes: 180 << 20,
          historyMaxBytes: () => 5 << 30,
        ),
        ...c.folders.skip(1),
      ],
  ),
  'settings-paused': (c, phone) => HomePage(
    c: c..folders = [withPaused(c.folders.first, true), ...c.folders.skip(1)],
  ),
  // The app's Settings page (docs/plans/app-settings.md), top and bottom.
  'app-settings': (c, phone) => SettingsPage(c: c),
  'app-settings-end': (c, phone) => SettingsPage(c: c),
  // Notifications and Help (G5, G10); the phone does not allow them yet.
  'app-settings-notify': (c, phone) =>
      SettingsPage(c: c..notificationsAllowed = phone ? false : null),
  'diagnostics': (c, phone) => DiagnosticsPage(c: c),
  'app-settings-about': (c, phone) => SettingsPage(c: _withUpdate(c)),
  // Save to Syncmax, after a share from the gallery (D35).
  'share': (c, phone) => SharePage(
    c: c,
    names: const ['IMG_0001.jpg', 'IMG_0002.jpg', 'Trip notes.pdf'],
  ),
};

/// [c] after a check that found a newer version.
AppController _withUpdate(AppController c) => c
  ..settings = defaultSettings.copyWith(
    updateCheckedMs: ago(const Duration(hours: 1)),
    updateFound: () => '0.3.0',
  );

/// What to tap once a screen is drawn, to show a part that opens later.
String? _tapAfter(String screen, AppController c) => switch (screen) {
  'pair' => 'show-code',
  'history' || 'history-empty' => 'history-versions',
  'pair-gets' => 'pair-gets',
  'add-folder' => 'add-folder',
  'files-add' => 'files-add',
  'viewer-details' => 'viewer-details',
  'settings' ||
  'settings-backup' ||
  'settings-send' ||
  'settings-folder' ||
  'settings-history' ||
  'settings-ignore' ||
  'settings-network' ||
  'settings-paused' => 'settings-${c.folders.first.id}',
  _ => null,
};

void main() {
  setUpAll(() async {
    clock = () => now;
    if (shots) await loadFonts();
  });

  for (final phone in [true, false]) {
    for (final dark in [false, true]) {
      for (final entry in screens.entries) {
        if (phone && _pcOnly.contains(entry.key)) continue;
        if (!phone && _phoneOnly.contains(entry.key)) continue;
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
          final data = _withData.contains(entry.key);
          final c = controller(
            phone: phone,
            versions: data ? sampleHistory : const [],
            open: data ? sampleConflicts : const [],
            files: data ? sampleFiles : const {},
          );
          await tester.pumpWidget(
            MaterialApp(
              debugShowCheckedModeBanner: false,
              theme: maxTheme(Brightness.light, platform: platform),
              darkTheme: maxTheme(Brightness.dark, platform: platform),
              themeMode: dark ? ThemeMode.dark : ThemeMode.light,
              home: entry.value(c, phone),
            ),
          );
          final tap = _tapAfter(entry.key, c);
          if (tap != null) {
            await tester.tap(find.byKey(Key(tap)));
            await tester.pump(const Duration(milliseconds: 300));
          }
          if (entry.key == 'files-rename') {
            for (final k in ['menu-notes.txt', 'rename-notes.txt']) {
              await tester.pumpAndSettle();
              await tester.tap(find.byKey(Key(k)));
            }
            await tester.pumpAndSettle();
          }
          if (entry.key.endsWith('-picked')) {
            await tester.pump(const Duration(milliseconds: 300));
            await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
            for (final f in ['budget-notes.md', 'notes.txt']) {
              await tester.tap(find.byKey(Key('file-$f')));
              await tester.pump(const Duration(milliseconds: 300));
            }
            await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
            await tester.pump(const Duration(milliseconds: 300));
          }
          if (entry.key == 'settings-folder') {
            await tester.ensureVisible(find.byKey(const Key('folder-section')));
          }
          if (entry.key == 'settings-history') {
            await tester.ensureVisible(
              find.byKey(const Key('history-section')),
            );
          }
          if (entry.key == 'settings-ignore') {
            await tester.ensureVisible(find.byKey(const Key('ignore-section')));
          }
          if (entry.key == 'app-settings-end') {
            // A list builds lazily: scroll until the last group exists.
            await tester.scrollUntilVisible(
              find.byKey(const Key('reset-section')),
              200,
              // The page's list; the device ID's text scrolls too.
              scrollable: find.byType(Scrollable).first,
            );
          }
          if (entry.key == 'app-settings-notify') {
            await tester.scrollUntilVisible(
              find.byKey(const Key('notify-first-sync')),
              200,
              scrollable: find.byType(Scrollable).first,
            );
            await tester.pumpAndSettle();
          }
          if (entry.key == 'app-settings-about') {
            await tester.scrollUntilVisible(
              find.byKey(const Key('check-updates')),
              200,
              scrollable: find.byType(Scrollable).first,
            );
          }
          if (entry.key == 'settings-network') {
            await tester.ensureVisible(
              find.byKey(const Key('network-section')),
            );
          }
          await tester.pump(const Duration(milliseconds: 300));
          // What came in with that frame shows in the next.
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
