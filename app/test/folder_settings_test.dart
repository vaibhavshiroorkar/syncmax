// The folder settings sheet and pausing (D25): what the card, the sheet
// and the app bar show, and what they ask Rust for, over the fake Rust
// side.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/ui/home_page.dart';
import 'package:syncmax/src/ui/theme.dart';

import 'fakes.dart';

Future<AppController> home(WidgetTester tester, {bool phone = false}) async {
  tester.view.physicalSize = phone
      ? const Size(390, 844)
      : const Size(1280, 900);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final c = controller(phone: phone);
  await tester.pumpWidget(
    MaterialApp(
      theme: maxTheme(
        Brightness.light,
        platform: phone ? TargetPlatform.android : TargetPlatform.windows,
      ),
      home: HomePage(c: c),
    ),
  );
  await tester.pumpAndSettle();
  return c;
}

FakeApp rust(AppController c) => c.app as FakeApp;

Future<void> tapKey(WidgetTester tester, String key) async {
  await tester.tap(find.byKey(Key(key)));
  await tester.pumpAndSettle();
}

/// The text of the state line of a folder card.
bool shows(String text) => find.text(text).evaluate().isNotEmpty;

void main() {
  Future<void> manage(WidgetTester tester, String id) async {
    await tapKey(tester, 'settings-$id');
    await tester.ensureVisible(find.byKey(const Key('folder-section')));
    await tester.pumpAndSettle();
  }

  testWidgets('rename validates and updates the local label', (tester) async {
    final c = await home(tester);
    await manage(tester, 'Documents');
    expect(shows('Connected, up to date'), isTrue);
    await tapKey(tester, 'folder-rename');
    final input = find.byKey(const Key('folder-name'));
    await tester.enterText(input, 'Photos');
    await tester.pumpAndSettle();
    await tapKey(tester, 'folder-confirm');
    expect(shows('Name taken'), isTrue);
    await tester.enterText(input, ' Work ');
    await tester.pumpAndSettle();
    await tapKey(tester, 'folder-confirm');
    expect(shows('Work settings'), isTrue);
    expect(c.folders.first.id, 'Documents');
  });

  testWidgets('remove requires confirmation and closes the phone sheet', (
    tester,
  ) async {
    final c = await home(tester, phone: true);
    await manage(tester, 'Camera');
    await tapKey(tester, 'folder-remove');
    expect(find.textContaining('Files stay'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(c.folders.first.name, 'Camera');
    await tapKey(tester, 'folder-remove');
    await tapKey(tester, 'folder-confirm');
    expect(c.folders.any((f) => f.id == 'Camera'), isFalse);
    expect(find.byType(BottomSheet), findsNothing);
  });

  testWidgets('a device is removed only after a yes, and a refusal shows', (
    tester,
  ) async {
    final c = await home(tester, phone: true);
    await manage(tester, 'Camera');
    final key = 'device-remove-${c.folders.first.peers.single.id}';
    await tapKey(tester, key);
    expect(find.text('Remove DESK-PC from Camera?'), findsOne);
    expect(find.textContaining('keeps the files'), findsOne);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(rust(c).calls, isEmpty);
    await tapKey(tester, key);
    rust(c).removeDeviceFails = 'Start a new share instead.';
    await tapKey(tester, 'device-confirm');
    expect(find.textContaining('Start a new share instead.'), findsOne);
    rust(c).removeDeviceFails = null;
    await tapKey(tester, 'device-confirm');
    expect(find.byType(AlertDialog), findsNothing);
    expect(rust(c).calls.single, startsWith('remove device Camera '));
  });

  testWidgets('offline devices and unshared folders', (tester) async {
    final c = await home(tester);
    await manage(tester, 'Photos');
    expect(shows('No contact recorded'), isTrue);
    c.folders = [
      folder(
        'Photos',
        'photos',
        peers: const [
          PeerInfo(
            id: 'abc',
            name: 'Laptop',
            connected: false,
            caughtUp: false,
            lastSeenMs: 1000000000,
          ),
        ],
      ),
    ];
    rust(c).shown = c.folders;
    await c.refresh();
    await tester.pumpAndSettle();
    expect(find.textContaining('Last seen'), findsOneWidget);
    rust(c).shown = [folder('Photos', 'photos')];
    await c.refresh();
    await tester.pumpAndSettle();
    expect(shows('No other devices'), isTrue);
  });

  testWidgets('receive only can keep files and warns before sharing edits', (
    tester,
  ) async {
    final c = await home(tester, phone: true);
    await tapKey(tester, 'settings-Camera');
    // Below Auto sync and Network and power on a phone's screen.
    await tester.ensureVisible(find.text('Receive only'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Receive only'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Keep files deleted elsewhere'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Keep files deleted elsewhere'));
    await tester.pumpAndSettle();
    expect(rust(c).calls.last, 'direction Camera receiveOnly true');
    await tester.ensureVisible(find.text('Two-way'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Two-way'));
    await tester.pumpAndSettle();
    expect(find.text('Share local changes?'), findsOneWidget);
    await tapKey(tester, 'direction-confirm');
    expect(rust(c).calls.last, 'direction Camera twoWay false');
    expect(find.text('Keep files deleted elsewhere'), findsNothing);
  });

  for (final send in [true, false]) {
    testWidgets(
      'confirm or cancel ${send ? 'push' : 'undo'} with history explained',
      (tester) async {
        final c = await home(tester);
        rust(c).shown = [
          withSettings(
            c.folders.first,
            direction: send
                ? SyncDirection.sendOnly
                : SyncDirection.receiveOnly,
            notApplied: send ? 2 : 0,
            notSent: send ? 0 : 2,
          ),
        ];
        await c.refresh();
        await tester.pumpAndSettle();
        expect(
          find.textContaining(send ? '2 skipped' : '2 changed here, not sent'),
          findsOneWidget,
        );
        await tapKey(tester, 'settings-Documents');
        await tapKey(tester, 'direction-action');
        expect(
          find.descendant(
            of: find.byType(AlertDialog),
            matching: find.textContaining('history'),
          ),
          findsOneWidget,
        );
        await tester.tap(find.text('Cancel'));
        await tester.pumpAndSettle();
        expect(rust(c).calls, isEmpty);
        await tapKey(tester, 'direction-action');
        await tapKey(tester, 'direction-confirm');
        expect(rust(c).calls, [send ? 'push Documents' : 'undo Documents']);
      },
    );
  }
  testWidgets('a paused folder says Paused and offers Resume', (tester) async {
    final c = await home(tester);
    // Sample data: Music is paused, the others are live.
    expect(shows('Paused'), isTrue);
    expect(find.byKey(const Key('resume-Music')), findsOneWidget);
    expect(find.byKey(const Key('resume-Documents')), findsNothing);

    await tapKey(tester, 'resume-Music');
    expect(rust(c).calls, ['resume Music']);
    expect(c.folders.every((f) => !f.paused), isTrue);
    expect(find.byKey(const Key('resume-Music')), findsNothing);
  });

  testWidgets('the settings sheet pauses and resumes a folder', (tester) async {
    final c = await home(tester);
    await tapKey(tester, 'settings-Documents');
    expect(find.text('Documents settings'), findsOneWidget);
    expect(find.text('Auto sync'), findsOneWidget);
    expect(
      find.text('Changes go out and come in as soon as they happen.'),
      findsOneWidget,
    );
    expect(find.byKey(const Key('sync-once-Documents')), findsNothing);

    await tapKey(tester, 'paused-Documents');
    expect(rust(c).calls, ['pause Documents']);
    expect(c.folders.first.paused, isTrue);
    // The sheet follows the controller: it now explains the pause.
    expect(find.textContaining('Nothing goes in or out'), findsOneWidget);
    expect(find.byKey(const Key('sync-once-Documents')), findsOneWidget);

    await tapKey(tester, 'live-Documents');
    expect(rust(c).calls.last, 'resume Documents');
    expect(c.folders.first.paused, isFalse);
  });

  testWidgets('Sync now on a paused folder runs once and says so', (
    tester,
  ) async {
    final c = await home(tester);
    await tapKey(tester, 'settings-Music');
    await tapKey(tester, 'sync-once-Music');
    expect(rust(c).calls, ['sync now Music']);
    expect(
      find.text('Synced in 3 s. The folder stays paused.'),
      findsOneWidget,
    );
    expect(c.folders.last.paused, isTrue, reason: 'still paused');
  });

  testWidgets('a Sync now that runs disables the controls', (tester) async {
    final c = await home(tester);
    rust(c).syncNow = null; // never finishes
    await tapKey(tester, 'settings-Music');
    await tester.tap(find.byKey(const Key('sync-once-Music')));
    await tester.pump();
    expect(find.text('Syncing...'), findsOneWidget);
    final button = tester.widget<OutlinedButton>(
      find.ancestor(
        of: find.text('Syncing...'),
        matching: find.bySubtype<OutlinedButton>(),
      ),
    );
    expect(button.onPressed, isNull);
    await tester.tap(find.byKey(const Key('live-Music')));
    await tester.pump();
    expect(rust(c).calls, ['sync now Music'], reason: 'no resume mid-run');
  });

  testWidgets('a failed Sync now shows why', (tester) async {
    final c = await home(tester);
    rust(c).syncNow = const SyncResult(
      synced: false,
      reason: 'no paired device answered',
      seconds: 20,
    );
    await tapKey(tester, 'settings-Music');
    await tapKey(tester, 'sync-once-Music');
    expect(find.text('Not synced: no paired device answered.'), findsOneWidget);
  });

  testWidgets('Pause all and Resume all in the app bar', (tester) async {
    final c = await home(tester);
    expect(find.text('Pause all'), findsOneWidget);
    await tapKey(tester, 'pause-all');
    expect(rust(c).calls, ['pause all']);
    expect(c.allPaused, isTrue);
    expect(find.text('Resume all'), findsOneWidget);
    expect(find.byKey(const Key('resume-Documents')), findsOneWidget);

    await tapKey(tester, 'pause-all');
    expect(rust(c).calls.last, 'resume all');
    expect(c.folders.any((f) => f.paused), isFalse);
    expect(find.text('Pause all'), findsOneWidget);
  });

  testWidgets('no Pause all without folders', (tester) async {
    final c = await home(tester);
    rust(c).shown = const [];
    await c.refresh();
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('pause-all')), findsNothing);
  });

  testWidgets('a phone explains live sync in the background too', (
    tester,
  ) async {
    await home(tester, phone: true);
    expect(find.byKey(const Key('pause-all')), findsOneWidget);
    expect(find.byKey(const Key('sync-now')), findsOneWidget);
    await tapKey(tester, 'settings-Camera');
    expect(find.textContaining('every 15 minutes'), findsOneWidget);
  });

  testWidgets('ignored files: add, remove, defaults switch and a bad pattern', (
    tester,
  ) async {
    final c = await home(tester);
    rust(c).shown = [
      withSettings(c.folders.first, ignored: 3, ignoredIncoming: 1),
      ...c.folders.skip(1),
    ];
    await c.refresh();
    await tester.pumpAndSettle();
    final id = c.folders.first.id;
    await tapKey(tester, 'settings-$id');
    await tester.ensureVisible(find.byKey(const Key('ignore-section')));
    await tester.pumpAndSettle();
    expect(
      find.text(
        '3 items left out here, 1 change from other devices not applied',
      ),
      findsOneWidget,
    );
    await tester.enterText(
      find.byKey(const Key('ignore-new')),
      ' node_modules/ ',
    );
    await tapKey(tester, 'ignore-add');
    expect(rust(c).calls.last, 'ignore $id node_modules/ true');
    await tester.enterText(find.byKey(const Key('ignore-new')), '*.tmp');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(rust(c).calls.last, 'ignore $id node_modules/|*.tmp true');
    expect(find.text('*.tmp'), findsOneWidget);
    await tapKey(tester, 'ignore-remove-0');
    expect(rust(c).calls.last, 'ignore $id *.tmp true');
    await tester.ensureVisible(find.byKey(Key('ignore-defaults-$id')));
    await tapKey(tester, 'ignore-defaults-$id');
    expect(rust(c).calls.last, 'ignore $id *.tmp false');
    rust(c).badPattern = '[z-a';
    await tester.enterText(find.byKey(const Key('ignore-new')), '[z-a');
    await tapKey(tester, 'ignore-add');
    expect(find.textContaining('is not valid'), findsOneWidget);
    expect(c.folders.first.ignorePatterns, ['*.tmp']);
  });

  testWidgets('a phone has three network and power rules; Wi-Fi is on', (
    tester,
  ) async {
    final c = await home(tester, phone: true);
    await tapKey(tester, 'settings-Camera');
    await tester.ensureVisible(find.byKey(const Key('network-section')));
    expect(find.text('Network and power'), findsOneWidget);
    final wifi = tester.widget<SwitchListTile>(
      find.byKey(const Key('rule-mobile-Camera')),
    );
    expect(wifi.value, isTrue, reason: "a phone's default");
    expect(find.byKey(const Key('rule-metered-Camera')), findsOneWidget);
    rust(c).waitAfterRules = [WaitReason.wifi, WaitReason.charging];
    await tapKey(tester, 'rule-charging-Camera');
    expect(rust(c).calls, ['rules Camera true false true']);
    // The card says why the folder waits, and the sheet offers Sync now.
    expect(shows('Waiting for Wi-Fi and charging'), isTrue);
    expect(find.textContaining('resumes on its own once'), findsOneWidget);
    expect(find.byKey(const Key('sync-once-Camera')), findsOneWidget);
    // Notes needs only Wi-Fi, so the job waits for Wi-Fi, not charging.
    expect(
      (c.host as FakeHost).calls.last,
      'schedule {noMobileData: true, noMetered: false, onlyCharging: false}',
    );
  });

  testWidgets('Sync now on a waiting folder runs once and waits again', (
    tester,
  ) async {
    final c = await home(tester);
    rust(c).shown = [
      withSettings(
        c.folders.first,
        rules: const FolderRules(
          noMobileData: false,
          noMetered: true,
          onlyCharging: false,
        ),
        waiting: [WaitReason.unmetered],
      ),
      ...c.folders.skip(1),
    ];
    await c.refresh();
    await tester.pumpAndSettle();
    expect(shows('Waiting for an unmetered network'), isTrue);
    await tapKey(tester, 'settings-Documents');
    await tapKey(tester, 'sync-once-Documents');
    expect(rust(c).calls, ['sync now Documents']);
    expect(find.text('Synced in 3 s. The folder waits again.'), findsOneWidget);
  });

  testWidgets('a PC shows the metered and charging rules, off by default', (
    tester,
  ) async {
    final c = await home(tester);
    await tapKey(tester, 'settings-Documents');
    await tester.ensureVisible(find.byKey(const Key('network-section')));
    expect(find.byKey(const Key('rule-mobile-Documents')), findsNothing);
    for (final k in ['rule-metered-Documents', 'rule-charging-Documents']) {
      expect(tester.widget<SwitchListTile>(find.byKey(Key(k))).value, isFalse);
    }
    expect(find.textContaining('Windows marks the connection'), findsOneWidget);
    await tapKey(tester, 'rule-metered-Documents');
    expect(rust(c).calls, ['rules Documents false true false']);
    expect(c.folders.first.rules.noMetered, isTrue);
  });

  group('history settings (D31)', () {
    Future<AppController> withHistory(
      WidgetTester tester, {
      int versions = 3,
      int? keepDays = 30,
    }) async {
      final c = await home(tester);
      rust(c).shown = [
        for (final f in rust(c).shown)
          f.id == 'Documents'
              ? withSettings(
                  f,
                  historyVersions: versions,
                  historyBytes: versions << 20,
                  historyKeepDays: () => keepDays,
                )
              : f,
      ];
      await c.refresh();
      await tester.pumpAndSettle();
      await tapKey(tester, 'settings-Documents');
      await tester.ensureVisible(find.byKey(const Key('history-section')));
      await tester.pumpAndSettle();
      return c;
    }

    Future<void> pick(WidgetTester tester, String field, String item) async {
      await tapKey(tester, '$field-Documents');
      await tester.tap(find.text(item).last);
      await tester.pumpAndSettle();
    }

    Finder inField(String field, String text) => find.descendant(
      of: find.byKey(Key('$field-Documents')),
      matching: find.text(text),
    );

    testWidgets('longer keeps at once; shorter asks, and cancel keeps it', (
      tester,
    ) async {
      final c = await withHistory(tester);
      expect(
        find.text('3 versions, 3.0 MB kept on this device.'),
        findsOneWidget,
      );
      expect(inField('history-days', '30 days'), findsOneWidget);
      expect(inField('history-limit', 'No limit'), findsOneWidget);

      await pick(tester, 'history-days', '90 days');
      expect(find.text('Remove older versions now?'), findsNothing);
      expect(rust(c).calls, ['history Documents 90 null']);
      expect(inField('history-days', '90 days'), findsOneWidget);

      await pick(tester, 'history-days', '7 days');
      expect(find.text('Remove older versions now?'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(rust(c).calls, ['history Documents 90 null']);
      expect(inField('history-days', '90 days'), findsOneWidget);

      rust(c).prunedNext = 2;
      await pick(tester, 'history-days', '7 days');
      await tapKey(tester, 'history-confirm');
      expect(rust(c).calls.last, 'history Documents 7 null');
      expect(find.text('Removed 2 kept versions.'), findsOneWidget);
      expect(
        find.text('1 version, 3.0 MB kept on this device.'),
        findsOneWidget,
      );

      // A size limit also asks, since it may remove versions.
      rust(c).prunedNext = 0;
      await pick(tester, 'history-limit', '5 GB');
      await tapKey(tester, 'history-confirm');
      expect(rust(c).calls.last, 'history Documents 7 ${5 << 30}');
      expect(inField('history-limit', '5 GB'), findsOneWidget);
    });

    testWidgets('Empty history asks first, then removes every version', (
      tester,
    ) async {
      final c = await withHistory(tester, versions: 2);
      await tapKey(tester, 'history-empty-Documents');
      expect(find.text('Empty the history of Documents?'), findsOneWidget);
      expect(find.textContaining('Files in the folder stay'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(rust(c).calls, isEmpty);

      await tapKey(tester, 'history-empty-Documents');
      await tapKey(tester, 'history-confirm');
      expect(rust(c).calls, ['empty history Documents']);
      expect(find.text('Removed 2 kept versions.'), findsOneWidget);
      expect(find.text('Nothing kept yet.'), findsOneWidget);
      final empty = tester.widget<TextButton>(
        find.byKey(const Key('history-empty-Documents')),
      );
      expect(empty.onPressed, isNull);
    });

    testWidgets('a value set from the CLI shows in the list', (tester) async {
      await withHistory(tester, keepDays: 14);
      expect(inField('history-days', '14 days'), findsOneWidget);
    });

    testWidgets('forever shows as Forever', (tester) async {
      await withHistory(tester, keepDays: null);
      expect(inField('history-days', 'Forever'), findsOneWidget);
    });
  });
}
