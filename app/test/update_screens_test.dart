// What the update check shows (G9, D36): the note on the home screen and
// the About group in Settings.

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/licenses.dart';
import 'package:syncmax/src/ui/home_page.dart';
import 'package:syncmax/src/ui/settings_page.dart';
import 'package:syncmax/src/ui/theme.dart';
import 'package:syncmax/src/updates.dart';
import 'package:syncmax/src/words.dart';

import 'fakes.dart';

FakeHost host(AppController c) => c.host as FakeHost;

Future<AppController> show(
  WidgetTester tester,
  Widget Function(AppController) page, {
  FetchLatest? latest,
}) async {
  tester.view.physicalSize = const Size(390, 2400);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final c = controller(
    phone: true,
    latest: latest ?? () async => releaseJson('0.3.0'),
  );
  await tester.pumpWidget(
    MaterialApp(
      theme: maxTheme(Brightness.light, platform: TargetPlatform.android),
      home: page(c),
    ),
  );
  return c;
}

Future<void> tap(WidgetTester tester, String key) async {
  await tester.tap(find.byKey(Key(key)));
  await tester.pumpAndSettle();
}

String state(WidgetTester tester) =>
    tester.widget<Text>(find.byKey(const Key('update-state'))).data!;

void main() {
  setUp(() => clock = () => now);

  testWidgets('the home note opens the release page, or skips', (tester) async {
    final c = await show(tester, (c) => HomePage(c: c));
    expect(find.byKey(const Key('update-note')), findsNothing);
    await c.checkUpdateIfDue();
    await tester.pumpAndSettle();
    expect(
      find.text('Syncmax 0.3.0 is available. You have 0.2.6.'),
      findsOneWidget,
    );
    await tap(tester, 'update-get');
    expect(host(c).calls, ['link ${releasePage('0.3.0')}']);
    await tap(tester, 'update-skip');
    expect(find.byKey(const Key('update-note')), findsNothing);
    expect(c.settings.updateSkipped, '0.3.0');
  });

  testWidgets('About checks now and says how it went', (tester) async {
    final first = Completer<String>();
    Future<String> Function() answer = () => first.future;
    final c = await show(
      tester,
      (c) => SettingsPage(c: c),
      latest: () => answer(),
    );
    expect(find.text('Syncmax 0.2.6'), findsOneWidget);
    expect(state(tester), 'Not checked yet.');

    await tester.tap(find.byKey(const Key('update-check')));
    await tester.pump();
    expect(state(tester), 'Checking...');
    final button = find.byKey(const Key('update-check'));
    expect(tester.widget<OutlinedButton>(button).onPressed, isNull);
    first.complete(releaseJson('0.2.6'));
    await tester.pumpAndSettle();
    expect(
      state(tester),
      'No newer version for this device. Checked today 10:30.',
    );
    expect(find.byKey(const Key('about-get')), findsNothing);

    answer = () async => throw const UpdateError('Offline.');
    await tap(tester, 'update-check');
    expect(state(tester), 'The last check failed. Offline.');

    answer = () async => releaseJson('0.3.0');
    await tap(tester, 'update-check');
    expect(state(tester), 'Version 0.3.0 is available.');
    await tap(tester, 'about-get');
    await tap(tester, 'whats-new');
    expect(host(c).calls, [
      'link ${releasePage('0.3.0')}',
      'link ${releasePage('0.2.6')}',
    ]);
  });

  testWidgets('the daily check is on, and turning it off saves', (
    tester,
  ) async {
    final c = await show(tester, (c) => SettingsPage(c: c));
    expect(c.settings.checkUpdates, isTrue);
    await tap(tester, 'check-updates');
    expect((c.app as FakeApp).saved.checkUpdates, isFalse);
    expect(find.textContaining('asks GitHub'), findsOneWidget);
  });

  testWidgets('Licenses lists the Rust crates too', (tester) async {
    final all = await tester.runAsync(() => rustLicenses().toList());
    final names = {for (final e in all!) ...e.packages};
    expect(names, containsAll(['iroh', 'tokio', 'rusqlite', 'blake3']));

    // The real page, with one short entry instead of the whole file.
    LicenseRegistry.reset();
    LicenseRegistry.addLicense(
      () => Stream.value(
        const LicenseEntryWithLineBreaks(['iroh'], 'Sample license'),
      ),
    );
    await show(tester, (c) => SettingsPage(c: c));
    await tap(tester, 'licenses');
    expect(find.byType(LicensePage), findsOneWidget);
    expect(find.text('iroh'), findsOneWidget);
  });
}
