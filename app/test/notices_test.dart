// Notifications and the diagnostic report (docs/plans/app-settings.md G5,
// G10): when the app shows news, asks Android, and what Settings offers.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/ui/diagnostics_page.dart';
import 'package:syncmax/src/ui/settings_page.dart';
import 'package:syncmax/src/ui/theme.dart';
import 'package:syncmax/src/words.dart';

import 'fakes.dart';

const conflictNews = NoticeInfo(
  tag: 'conflict-Notes',
  title: 'Notes: new conflict',
  text: 'Two devices changed the same file.',
);

FakeApp rust(AppController c) => c.app as FakeApp;
FakeHost host(AppController c) => c.host as FakeHost;

void main() {
  var front = false;
  late AppController c;

  AppController make({bool phone = true, String latest = '0.2.6'}) {
    c = controller(
      phone: phone,
      latest: () async => releaseJson(latest),
      inFront: () => front,
    );
    addTearDown(c.dispose);
    return c;
  }

  setUp(() {
    front = false;
    clock = () => now;
  });

  group('news about folders', () {
    test('shows once while the app is not in front', () async {
      make();
      rust(c).news = [conflictNews];
      await c.refresh();
      await c.refresh();
      expect(host(c).calls, ['notify conflict-Notes: Notes: new conflict']);
    });

    test('counts as told while the user looks at the app', () async {
      make();
      front = true;
      rust(c).news = [conflictNews];
      await c.refresh();
      front = false;
      await c.refresh();
      expect(host(c).calls, isEmpty);
      expect(rust(c).news, isEmpty);
    });

    test('a notification that fails says so in the app', () async {
      final failing = AppController(
        FakeApp()..news = [conflictNews],
        _NoNotices(),
        inFront: () => false,
      );
      addTearDown(failing.dispose);
      await failing.refresh();
      expect(failing.error, contains('no notification service'));
    });
  });

  group('asking Android', () {
    test('once, with a folder and the app in front', () async {
      make();
      c.notificationsAllowed = false;
      await c.refresh();
      expect(host(c).calls, isEmpty, reason: 'not in front');

      front = true;
      final had = rust(c).shown;
      rust(c).shown = const [];
      await c.refresh();
      expect(host(c).calls, isEmpty, reason: 'no folder yet');

      rust(c).shown = had;
      await c.refresh();
      await c.refresh();
      expect(host(c).calls, ['ask notifications']);
      expect(rust(c).saved.notifyAsked, isTrue);
      expect(c.notificationsAllowed, isFalse);
    });

    test('not where they are allowed, nor on a PC', () async {
      front = true;
      make();
      c.notificationsAllowed = true;
      await c.refresh();
      expect(host(c).calls, isEmpty);
      make(phone: false);
      await c.refresh();
      expect(host(c).calls, isEmpty);
    });
  });

  group('a new version', () {
    test('found by the daily check in the tray notifies once', () async {
      make(latest: '0.3.0');
      await c.checkUpdateIfDue();
      clock = () => now.add(const Duration(days: 1));
      await c.checkUpdateIfDue();
      expect(host(c).calls, ['notify update: Syncmax 0.3.0 is available']);
    });

    test('is not told when asked for, in front, or skipped', () async {
      make(latest: '0.3.0');
      await c.checkUpdateNow();
      expect(host(c).calls, isEmpty);

      make(latest: '0.3.0');
      front = true;
      await c.checkUpdateIfDue();
      expect(host(c).calls, isEmpty);

      make(latest: '0.3.0');
      front = false;
      await c.skipUpdate('0.3.0');
      await c.checkUpdateIfDue();
      expect(host(c).calls, isEmpty);
    });
  });

  group('Settings', () {
    Future<void> open(WidgetTester tester, Widget page) async {
      tester.view.physicalSize = const Size(700, 4000);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: maxTheme(Brightness.light),
          home: ListenableBuilder(listenable: c, builder: (_, _) => page),
        ),
      );
      await tester.pumpAndSettle();
    }

    Future<void> tap(WidgetTester tester, String key) async {
      await tester.tap(find.byKey(Key(key)));
      await tester.pumpAndSettle();
    }

    testWidgets('each switch saves its own kind', (tester) async {
      make(phone: false);
      await open(tester, SettingsPage(c: c));
      List<bool> saved() {
        final s = rust(c).saved;
        return [
          s.notifyConflicts,
          s.notifyStopped,
          s.notifyApproval,
          s.notifyFirstSync,
        ];
      }

      expect(saved(), [true, true, true, true]);
      await tap(tester, 'notify-conflicts');
      expect(saved(), [false, true, true, true]);
      await tap(tester, 'notify-stopped');
      expect(saved(), [false, false, true, true]);
      await tap(tester, 'notify-approval');
      expect(saved(), [false, false, false, true]);
      await tap(tester, 'notify-first-sync');
      expect(saved(), [false, false, false, false]);
      await tap(tester, 'notify-stopped');
      expect(saved(), [false, true, false, false]);
      expect(find.byKey(const Key('notifications-allow')), findsNothing);
    });

    testWidgets('a phone without the permission can allow it', (tester) async {
      make();
      c.notificationsAllowed = false;
      await open(tester, SettingsPage(c: c));
      expect(find.byKey(const Key('notifications-off')), findsOneWidget);
      // Android no longer asks: its settings are the only way.
      await tap(tester, 'notifications-allow');
      expect(host(c).calls, ['ask notifications', 'notification settings']);

      host(c).calls.clear();
      host(c).answer = true;
      await tap(tester, 'notifications-allow');
      expect(host(c).calls, ['ask notifications']);
      expect(find.byKey(const Key('notifications-off')), findsNothing);
    });

    testWidgets('Help opens the bug page, and the log only on a PC', (
      tester,
    ) async {
      make(phone: false);
      await open(tester, SettingsPage(c: c));
      await tap(tester, 'report-bug');
      await tap(tester, 'open-logs');
      expect(host(c).calls, [
        'link https://github.com/vaibhavshiroorkar/syncmax/issues/new',
        r'open dir C:\Users\me\AppData\Roaming\syncmax "logs"',
      ]);

      make();
      await open(tester, SettingsPage(c: c));
      expect(find.byKey(const Key('open-logs')), findsNothing);
      expect(find.byKey(const Key('diagnostics')), findsOneWidget);
    });

    testWidgets('the report is shown, copied and saved', (tester) async {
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
      make(phone: false);
      await open(tester, SettingsPage(c: c));
      await tap(tester, 'diagnostics');
      expect(find.textContaining('Folder 1: path, two-way'), findsOneWidget);
      await tap(tester, 'report-copy');
      expect(copied, sampleReport);

      host(c).savesText = false;
      await tap(tester, 'report-save');
      expect(host(c).calls, ['save syncmax-report-2026-12-19.txt']);
      expect(find.text('Report saved'), findsNothing);
    });

    testWidgets('a report that cannot be made says why', (tester) async {
      make(phone: false);
      rust(c).reportFails = 'The log could not be read';
      await open(tester, DiagnosticsPage(c: c));
      expect(find.text('The log could not be read'), findsOneWidget);
      expect(find.byKey(const Key('report-save')), findsNothing);
    });
  });
}

/// A host whose notifications fail.
class _NoNotices extends FakeHost {
  _NoNotices() : super(isPhone: false);

  @override
  Future<void> notify(NoticeInfo notice) async =>
      throw 'no notification service';
}
