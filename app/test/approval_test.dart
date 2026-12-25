// Changes the mass-change guard holds back (ARCHITECTURE rule 5): the
// folder card offers a review, and the page sends the number it showed.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/ui/home_page.dart';
import 'package:syncmax/src/ui/theme.dart';
import 'package:syncmax/src/words.dart';

import 'fakes.dart';

const _held = HeldChanges(
  deletes: 60,
  edits: 1,
  files: [
    HeldFile(path: 'Photos/beach.jpg', deleted: true),
    HeldFile(path: 'budget.xlsx', deleted: false),
  ],
);

FakeApp rust(AppController c) => c.app as FakeApp;

Future<AppController> openReview(
  WidgetTester tester, {
  HeldChanges? held = _held,
}) async {
  tester.view.physicalSize = const Size(420, 900);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final c = controller(phone: true);
  addTearDown(c.dispose);
  final f = folder(
    'Notes',
    r'C:\Notes',
    peers: [peer('Laptop')],
    needs: 61,
    guardWaiting: 61,
  );
  c.folders = [f];
  rust(c).shown = [f];
  rust(c).held = held;
  await tester.pumpWidget(
    MaterialApp(
      theme: maxTheme(Brightness.light),
      home: HomePage(c: c),
    ),
  );
  await tester.pump();
  await tester.tap(find.byKey(const Key('approve-Notes')));
  await tester.pumpAndSettle();
  return c;
}

void main() {
  testWidgets('the card has no review button when nothing is held', (
    tester,
  ) async {
    final c = controller(phone: true);
    addTearDown(c.dispose);
    c.folders = [
      folder('Notes', r'C:\Notes', peers: [peer('Laptop')]),
    ];
    await tester.pumpWidget(
      MaterialApp(
        theme: maxTheme(Brightness.light),
        home: HomePage(c: c),
      ),
    );
    expect(find.byKey(const Key('approve-Notes')), findsNothing);
  });

  testWidgets('the review says what would happen, and Not now does nothing', (
    tester,
  ) async {
    final c = await openReview(tester);
    expect(
      find.text(
        'Your other devices want to delete 60 files and replace 1 file here.',
      ),
      findsOneWidget,
    );
    expect(find.text('beach.jpg'), findsOneWidget);
    expect(find.text('Delete'), findsOneWidget);
    expect(find.text('Replace'), findsOneWidget);
    expect(find.text('And 59 more.'), findsOneWidget);
    await tester.tap(find.byKey(const Key('leave-held')));
    await tester.pumpAndSettle();
    expect(rust(c).calls.where((x) => x.startsWith('approve')), isEmpty);
    expect(find.byKey(const Key('approve-Notes')), findsOneWidget);
  });

  testWidgets('the yes covers the number on the page', (tester) async {
    final c = await openReview(tester);
    await tester.tap(find.byKey(const Key('approve-held')));
    await tester.pumpAndSettle();
    expect(rust(c).calls, contains('approve Notes 61'));
    expect(find.text('Letting 61 changes through'), findsOneWidget);
    expect(find.byKey(const Key('approve-held')), findsNothing);
  });

  testWidgets('says so when nothing waits any more', (tester) async {
    await openReview(tester, held: null);
    expect(find.text('Nothing is waiting any more.'), findsOneWidget);
    expect(find.byKey(const Key('approve-held')), findsNothing);
  });

  test('says how long the versions here stay in History', () {
    final f = folder('Notes', r'C:\Notes');
    expect(keptText(f), contains('stay in History for 30 days, and'));
    final small = folder('Notes', r'C:\Notes', historyMaxBytes: 1 << 30);
    expect(
      keptText(small),
      contains('30 days, or until History passes 1.0 GB'),
    );
    final forever = withSettings(f, historyKeepDays: () => null);
    expect(keptText(forever), contains('stay in History, and'));
  });
}
