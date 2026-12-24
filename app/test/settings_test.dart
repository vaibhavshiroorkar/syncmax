// The app's Settings page (docs/plans/app-settings.md step 1): this
// device, appearance, privacy and reset, over the fake Rust side.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/ui/home_page.dart';
import 'package:syncmax/src/ui/settings_page.dart';
import 'package:syncmax/src/ui/theme.dart';

import 'fakes.dart';

/// The home screen with Settings opened from its app bar.
Future<AppController> settings(
  WidgetTester tester, {
  bool phone = false,
}) async {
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
  await tapKey(tester, 'app-settings');
  expect(find.byType(SettingsPage), findsOneWidget);
  return c;
}

FakeApp rust(AppController c) => c.app as FakeApp;

Future<void> tapKey(WidgetTester tester, String key) async {
  // The page builds lazily: scroll its list from the top until the group
  // exists, since it may be above what is built now.
  if (find.byKey(Key(key)).evaluate().isEmpty) {
    final list = tester.state<ScrollableState>(find.byType(Scrollable).first);
    list.position.jumpTo(0);
    await tester.pump();
    await tester.scrollUntilVisible(
      find.byKey(Key(key)),
      200,
      scrollable: find.byType(Scrollable).first,
    );
  }
  await tester.ensureVisible(find.byKey(Key(key)));
  // The scroll takes effect in the next frame; tap where it is then.
  await tester.pump();
  await tester.tap(find.byKey(Key(key)));
  await tester.pumpAndSettle();
}

void main() {
  group('this device (G1)', () {
    testWidgets('shows the name, the ID and the port on a PC', (tester) async {
      await settings(tester);
      expect(find.byKey(const Key('device-shown-name')), findsOneWidget);
      expect(find.text('DESK-PC'), findsWidgets);
      expect(find.byKey(const Key('device-id')), findsOneWidget);
      expect(find.textContaining('port 45170'), findsOneWidget);
    });

    testWidgets('a phone says it only connects out', (tester) async {
      await settings(tester, phone: true);
      expect(find.textContaining('does not wait for connections'), findsOne);
      expect(find.textContaining('port'), findsNothing);
    });

    testWidgets('copy puts the device ID on the clipboard', (tester) async {
      String? copied;
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async {
          if (call.method == 'Clipboard.setData') {
            copied = (call.arguments as Map)['text'] as String;
          }
          return null;
        },
      );
      addTearDown(
        () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          SystemChannels.platform,
          null,
        ),
      );
      await settings(tester);
      await tapKey(tester, 'device-id-copy');
      expect(copied, sampleDeviceId);
      expect(find.text('Device ID copied'), findsOneWidget);
    });

    testWidgets('rename saves a new name and the app bar follows', (
      tester,
    ) async {
      final c = await settings(tester);
      await tapKey(tester, 'device-rename');
      // The same name cannot be saved; nothing would change.
      final save = find.byKey(const Key('device-confirm'));
      expect(tester.widget<FilledButton>(save).onPressed, isNull);
      await tester.enterText(find.byKey(const Key('device-name')), '  ');
      await tester.pump();
      expect(tester.widget<FilledButton>(save).onPressed, isNull);

      await tester.enterText(find.byKey(const Key('device-name')), ' Desk PC ');
      await tester.pump();
      await tapKey(tester, 'device-confirm');
      expect(rust(c).calls, contains('rename device "Desk PC"'));
      expect(c.device!.name, 'Desk PC');
      expect(find.byType(AlertDialog), findsNothing);
      expect(find.text('Desk PC'), findsOneWidget);
    });

    testWidgets('a refused name keeps the dialog open with the reason', (
      tester,
    ) async {
      final c = await settings(tester);
      await tapKey(tester, 'device-rename');
      await tester.enterText(find.byKey(const Key('device-name')), 'x' * 65);
      await tester.pump();
      await tapKey(tester, 'device-confirm');
      expect(find.byKey(const Key('device-error')), findsOneWidget);
      expect(find.textContaining('at most 64 characters'), findsOneWidget);
      expect(c.device!.name, 'DESK-PC');
    });
  });

  group('appearance (G3)', () {
    testWidgets('picking dark saves it and the controller follows', (
      tester,
    ) async {
      final c = await settings(tester);
      await tapKey(tester, 'theme-dark');
      expect(rust(c).calls, contains('settings dark'));
      expect(c.settings.theme, AppTheme.dark);
      expect(rust(c).saved.theme, AppTheme.dark);
    });

    test('each theme maps to a Flutter theme mode', () {
      expect(themeMode(AppTheme.system), ThemeMode.system);
      expect(themeMode(AppTheme.light), ThemeMode.light);
      expect(themeMode(AppTheme.dark), ThemeMode.dark);
    });

    test('load reads the saved theme, also before setup', () async {
      final c = controller(phone: false);
      rust(c)
        ..isSetUpNow = false
        ..saved = defaultSettings.copyWith(theme: AppTheme.light);
      await c.load();
      expect(c.settings.theme, AppTheme.light);
    });
  });

  group('startup and tray (G4)', () {
    FakeHost host(AppController c) => c.host as FakeHost;
    bool? on(WidgetTester t, String key) =>
        t.widget<SwitchListTile>(find.byKey(Key(key))).value;

    testWidgets('a phone has no startup group', (tester) async {
      await settings(tester, phone: true);
      expect(find.byKey(const Key('startup-section')), findsNothing);
    });

    testWidgets('start in the tray needs start with Windows first', (
      tester,
    ) async {
      final c = await settings(tester);
      final minimised = find.byKey(const Key('start-minimised'));
      await tester.ensureVisible(minimised);
      expect(tester.widget<SwitchListTile>(minimised).onChanged, isNull);

      await tapKey(tester, 'start-with-windows');
      expect(host(c).calls, contains('startup true false'));
      expect(on(tester, 'start-with-windows'), isTrue);
      expect(on(tester, 'start-minimised'), isFalse);

      await tapKey(tester, 'start-minimised');
      expect(host(c).calls, contains('startup true true'));
      expect(on(tester, 'start-minimised'), isTrue);

      // Off turns both off; on again starts with a window, as asked.
      await tapKey(tester, 'start-with-windows');
      expect(host(c).calls.last, 'startup false false');
      expect(on(tester, 'start-minimised'), isFalse);
    });

    testWidgets('close to tray is on by default and saves when off', (
      tester,
    ) async {
      final c = await settings(tester);
      expect(on(tester, 'close-to-tray'), isTrue);
      await tapKey(tester, 'close-to-tray');
      expect(rust(c).calls, contains('settings system'));
      expect(rust(c).saved.closeToTray, isFalse);
      expect(c.settings.closeToTray, isFalse);
      expect(find.textContaining('quits Syncmax'), findsOneWidget);
      // The theme keeps the close choice, and the other way round.
      await tapKey(tester, 'theme-dark');
      expect(rust(c).saved.closeToTray, isFalse);
    });

    testWidgets('erasing the device turns start with Windows off', (
      tester,
    ) async {
      final c = await settings(tester);
      await tapKey(tester, 'start-with-windows');
      await tapKey(tester, 'erase-device');
      await tapKey(tester, 'erase-continue');
      await tapKey(tester, 'erase-confirm');
      expect(host(c).calls.last, 'startup false false');
      expect(c.startup!.enabled, isFalse);
    });
  });

  testWidgets('privacy says there is no account and no usage data', (
    tester,
  ) async {
    await settings(tester);
    await tester.scrollUntilVisible(
      find.textContaining('no account'),
      200,
      scrollable: find.byType(Scrollable).first,
    );
    expect(find.textContaining('no account'), findsOneWidget);
  });

  group('reset (G15)', () {
    testWidgets('leave all asks first, then leaves every folder', (
      tester,
    ) async {
      final c = await settings(tester);
      final n = c.folders.length;
      await tapKey(tester, 'leave-all');
      expect(find.text('Stop syncing all $n folders here?'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(rust(c).calls, isNot(contains('leave all')));

      await tapKey(tester, 'leave-all');
      await tapKey(tester, 'leave-confirm');
      expect(rust(c).calls, contains('leave all'));
      expect(c.folders, isEmpty);
      expect(find.text('Left $n folders'), findsOneWidget);
      // Nothing left to leave.
      final leave = find.byKey(const Key('leave-all'));
      expect(tester.widget<TextButton>(leave).onPressed, isNull);
    });

    testWidgets('erase asks twice; cancelling the second erases nothing', (
      tester,
    ) async {
      final c = await settings(tester);
      await tapKey(tester, 'erase-device');
      expect(find.textContaining('Files in your folders stay'), findsOne);
      await tapKey(tester, 'erase-continue');
      expect(find.text('Erase now?'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(rust(c).calls, isNot(contains('erase')));
      expect(c.device, isNotNull);
    });

    testWidgets('erase forgets the device and goes back to the first page', (
      tester,
    ) async {
      final c = await settings(tester);
      await tapKey(tester, 'erase-device');
      await tapKey(tester, 'erase-continue');
      await tapKey(tester, 'erase-confirm');
      expect(rust(c).calls, contains('erase'));
      expect(c.device, isNull);
      expect(c.folders, isEmpty);
      expect(c.isSetUp, isFalse);
      expect(find.byType(SettingsPage), findsNothing);
    });

    testWidgets('a refused erase says why and keeps the device', (
      tester,
    ) async {
      final c = await settings(tester);
      rust(c).eraseFails =
          'Syncmax is syncing in the background; try '
          'again in a minute.';
      await tapKey(tester, 'erase-device');
      await tapKey(tester, 'erase-continue');
      await tapKey(tester, 'erase-confirm');
      expect(find.textContaining('syncing in the background'), findsOne);
      expect(c.device, isNotNull);
      expect(rust(c).calls, contains('start'));
      expect(find.byType(SettingsPage), findsOneWidget);
      // The failed erase restarted the status timer; stop it.
      c.dispose();
    });
  });
}
