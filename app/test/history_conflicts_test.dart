// What the history and conflicts screens send to Rust when the user acts,
// over the fake Rust side.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/ui/conflicts_page.dart';
import 'package:syncmax/src/ui/history_page.dart';
import 'package:syncmax/src/ui/home_page.dart';
import 'package:syncmax/src/ui/theme.dart';
import 'package:syncmax/src/words.dart';

import 'fakes.dart';

Future<AppController> show(
  WidgetTester tester,
  Widget Function(AppController c) page, {
  bool log = false,
}) async {
  tester.view.physicalSize = const Size(1280, 900);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  clock = () => now;
  final c = controller(
    phone: false,
    versions: sampleHistory,
    open: sampleConflicts,
  );
  await tester.pumpWidget(
    MaterialApp(
      theme: maxTheme(Brightness.light, platform: TargetPlatform.windows),
      home: page(c),
    ),
  );
  await tester.pump();
  final versions = find.byKey(const Key('history-versions'));
  if (log) {
    // Its timer must not outlive the test.
    addTearDown(() => tester.pumpWidget(const SizedBox()));
  } else if (versions.evaluate().isNotEmpty) {
    await tester.tap(versions);
    await tester.pump();
  }
  return c;
}

List<String> calls(AppController c) => (c.app as FakeApp).calls;

void main() {
  testWidgets('the log tells who did what, and groups what belongs together', (
    tester,
  ) async {
    await show(tester, (c) {
      (c.app as FakeApp).log = sampleLog;
      return HistoryPage(c: c, folder: c.folders.first);
    }, log: true);
    await tester.pump();
    expect(find.text('Moved plan.txt to Trips'), findsOne);
    expect(find.text('Renamed notes.txt to ideas.txt'), findsOne);
    expect(find.text('On this device, today 09:30'), findsOne);
    expect(find.text('Changed budget.xlsx'), findsOne);
    expect(find.text('Made folder Trips'), findsOne);
    expect(find.text('Paired with Pixel 8'), findsOne);
    expect(find.text('LAPTOP joined the folder'), findsOne);
    expect(find.text('LAPTOP removed TABLET'), findsOne);
    expect(find.text('You removed PHONE'), findsOne);
    expect(find.text('OLD-PC removed this device'), findsOne);
    expect(find.text('Added 3 files'), findsOne);
    expect(find.text('IMG_6.jpg'), findsNothing);
    await tester.tap(find.byKey(const Key('activity-7')));
    await tester.pump();
    expect(find.text('IMG_6.jpg'), findsOne);
  });

  testWidgets('the log follows changes and a filter by itself', (tester) async {
    final c = await show(tester, (c) {
      (c.app as FakeApp).log = [activity(1, 'added', 'a.txt')];
      return HistoryPage(c: c, folder: c.folders.first);
    }, log: true);
    await tester.pump();
    (c.app as FakeApp).log = [
      activity(2, 'deleted', 'b.txt'),
      activity(1, 'added', 'a.txt'),
    ];
    await tester.pump(const Duration(seconds: 2));
    await tester.pump();
    expect(find.text('Deleted b.txt'), findsOne);
    await tester.enterText(find.byKey(const Key('activity-filter')), 'A.t');
    await tester.pump(const Duration(seconds: 1));
    await tester.pump();
    expect(find.text('Deleted b.txt'), findsNothing);
    expect(find.text('Added a.txt'), findsOne);
  });

  testWidgets('history groups versions by file, newest first', (tester) async {
    await show(tester, (c) => HistoryPage(c: c, folder: c.folders.first));
    expect(find.text('budget.xlsx'), findsOneWidget);
    expect(find.text('in Reports/2026'), findsOneWidget);
    expect(find.text('Replaced today 09:30'), findsOneWidget);
    expect(find.text('Replaced yesterday 10:30'), findsOneWidget);
    expect(find.text('Set aside in a conflict today 07:30'), findsOneWidget);
    expect(find.text('2.1 KB, from DESK-PC, changed today 06:50'), findsOne);
  });

  testWidgets('restore asks first, then calls Rust', (tester) async {
    final c = await show(
      tester,
      (c) => HistoryPage(c: c, folder: c.folders.first),
    );
    await tester.tap(find.byKey(const Key('restore-5')));
    await tester.pumpAndSettle();
    expect(find.text('Restore budget.xlsx?'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(calls(c), isEmpty);

    await tester.tap(find.byKey(const Key('restore-5')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('restore-confirm')));
    await tester.pumpAndSettle();
    expect(calls(c), ['restore Documents 5']);
    expect(find.text('Restored budget.xlsx'), findsOneWidget);
  });

  testWidgets('the filter narrows the files', (tester) async {
    await show(tester, (c) => HistoryPage(c: c, folder: c.folders.first));
    await tester.enterText(find.byKey(const Key('history-filter')), 'NOTES');
    await tester.pump();
    expect(find.text('notes.txt'), findsOneWidget);
    expect(find.text('budget.xlsx'), findsNothing);
    await tester.enterText(find.byKey(const Key('history-filter')), 'zzz');
    await tester.pump();
    expect(find.text('No kept file matches "zzz".'), findsOneWidget);
  });

  testWidgets('each way to resolve a conflict reaches Rust', (tester) async {
    final c = await show(
      tester,
      (c) => ConflictsPage(c: c, folder: c.folders.first),
    );
    const notes = 'notes (conflict, Pixel 8, 2026-12-19 0830).txt';
    const plan = 'Reports/plan (conflict, Pixel 8, 2026-12-19 0830).docx';
    expect(find.text('From DESK-PC'), findsOneWidget);
    expect(find.text('From Pixel 8'), findsNWidgets(2));
    expect(
      find.text('The copy gets a plain name, like notes (2).txt'),
      findsOne,
    );
    // The file at the path of plan.docx was deleted: no "keep this" there.
    expect(find.byKey(const Key('keep-current-$plan')), findsNothing);

    for (final key in [
      'keep-current-$notes',
      'keep-copy-$notes',
      'keep-both-$notes',
      'drop-copy-$plan',
      'keep-copy-$plan',
    ]) {
      await tester.ensureVisible(find.byKey(Key(key)));
      await tester.tap(find.byKey(Key(key)));
      await tester.pumpAndSettle();
      if (key == 'keep-current-$notes') {
        // Snack bars queue, so only the first one is checked.
        expect(
          find.text('Kept the version from DESK-PC; the other is in history'),
          findsOneWidget,
        );
      }
    }
    expect(calls(c), [
      'resolve Documents current $notes',
      'resolve Documents copy $notes',
      'resolve Documents both $notes',
      'resolve Documents current $plan',
      'resolve Documents copy $plan',
    ]);
  });

  testWidgets('the folder card opens both pages and shows the count', (
    tester,
  ) async {
    await show(tester, (c) => HomePage(c: c));
    expect(find.text('2 conflicts to resolve'), findsOneWidget);
    expect(find.text('Conflicts 2'), findsOneWidget);
    await tester.tap(find.byKey(const Key('conflicts-Documents')));
    await tester.pumpAndSettle();
    expect(find.byType(ConflictsPage), findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('history-Documents')));
    await tester.pumpAndSettle();
    expect(find.byType(HistoryPage), findsOneWidget);
  });
}
