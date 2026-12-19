// The files list (D24): what it shows, what it asks Rust for, and what it
// hands to the OS, over the fake Rust side and host.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/ui/files_page.dart';
import 'package:syncmax/src/ui/history_page.dart';
import 'package:syncmax/src/ui/home_page.dart';
import 'package:syncmax/src/ui/theme.dart';
import 'package:syncmax/src/words.dart';

import 'fakes.dart';

Future<AppController> show(
  WidgetTester tester,
  Widget Function(AppController c) page, {
  bool phone = false,
  int? pageSize,
  Size size = const Size(1280, 900),
  Map<String, List<FileInfo>>? files,
}) async {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  clock = () => now;
  final c = controller(
    phone: phone,
    versions: sampleHistory,
    files: files ?? sampleFiles,
    pageSize: pageSize,
  );
  await tester.pumpWidget(
    MaterialApp(
      theme: maxTheme(Brightness.light, platform: TargetPlatform.windows),
      home: page(c),
    ),
  );
  await tester.pumpAndSettle();
  return c;
}

List<String> rustCalls(AppController c) => (c.app as FakeApp).calls;
List<String> osCalls(AppController c) => (c.host as FakeHost).calls;

FilesPage top(AppController c) => FilesPage(c: c, folder: c.folders.first);

void main() {
  testWidgets('the top lists folders, then files with size, time and device', (
    tester,
  ) async {
    final c = await show(tester, top);
    expect(rustCalls(c), ['list Documents "" -']);
    final names = tester
        .widgetList<Text>(find.byType(Text))
        .map((t) => t.data)
        .where((t) => const ['Photos', 'Reports', 'notes.txt'].contains(t))
        .toList();
    expect(names, ['Photos', 'Reports', 'notes.txt']);
    expect(find.text('2.1 KB, changed today 07:30 on Pixel 8'), findsOne);
    expect(find.text('2.1 KB, changed today 09:30 on this device'), findsOne);
    expect(find.text('A newer version from Pixel 8 is on its way'), findsOne);
    expect(
      find.text('Pixel 8 deleted it; that change is on its way'),
      findsOne,
    );
  });

  testWidgets('a subfolder opens as its own page; Back goes up', (
    tester,
  ) async {
    final c = await show(tester, top);
    await tester.tap(find.byKey(const Key('file-Reports')));
    await tester.pumpAndSettle();
    expect(find.text('Documents/Reports'), findsOneWidget);
    await tester.tap(find.byKey(const Key('file-Reports/2026')));
    await tester.pumpAndSettle();
    expect(find.text('budget.xlsx'), findsOneWidget);
    expect(rustCalls(c).last, 'list Documents "Reports/2026" -');
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.text('plan.docx'), findsOneWidget);
  });

  testWidgets('a file opens in its app, and its menu shows it or its history', (
    tester,
  ) async {
    final c = await show(tester, top);
    const loc = r'C:\Users\me\Documents';
    await tester.tap(find.byKey(const Key('file-notes.txt')));
    await tester.pump();
    expect(osCalls(c), ['open $loc "notes.txt"']);

    await tester.tap(find.byKey(const Key('menu-notes.txt')));
    await tester.pumpAndSettle();
    expect(find.text('Show in Explorer'), findsOneWidget);
    await tester.tap(find.byKey(const Key('show-notes.txt')));
    await tester.pumpAndSettle();
    expect(osCalls(c).last, 'show $loc "notes.txt"');

    await tester.tap(find.byKey(const Key('files-open-here')));
    await tester.pump();
    expect(osCalls(c).last, 'open dir $loc ""');

    await tester.tap(find.byKey(const Key('menu-notes.txt')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('file-history-notes.txt')));
    await tester.pumpAndSettle();
    final page = tester.widget<HistoryPage>(find.byType(HistoryPage));
    expect(page.path, 'notes.txt');
    // Only that file's versions, and no filter field.
    expect(find.text('Set aside in a conflict today 07:30'), findsOne);
    expect(find.text('budget.xlsx'), findsNothing);
    expect(find.byKey(const Key('history-filter')), findsNothing);
  });

  testWidgets('on a phone the menu names the Files app', (tester) async {
    await show(tester, top, phone: true);
    await tester.tap(find.byKey(const Key('menu-notes.txt')));
    await tester.pumpAndSettle();
    expect(find.text('Show in Files app'), findsOneWidget);
  });

  testWidgets('a long list loads page by page as it scrolls', (tester) async {
    final c = await show(tester, top, pageSize: 2, size: const Size(1280, 300));
    // The first page, and the next as its tail row came into view.
    expect(rustCalls(c).first, 'list Documents "" -');
    await tester.scrollUntilVisible(
      find.text('old-plan.docx'),
      200,
      scrollable: find.byType(Scrollable),
    );
    await tester.pumpAndSettle();
    expect(rustCalls(c), [
      'list Documents "" -',
      'list Documents "" 2',
      'list Documents "" 4',
    ]);
    expect(find.byType(LinearProgressIndicator), findsNothing);
  });

  testWidgets('an empty folder says so', (tester) async {
    await show(tester, top, files: const {});
    expect(find.textContaining('Nothing here yet'), findsOneWidget);
  });

  testWidgets('the folder card opens the files list and the folder', (
    tester,
  ) async {
    final c = await show(tester, (c) => HomePage(c: c));
    await tester.tap(find.byKey(const Key('open-Photos')));
    await tester.pump();
    expect(osCalls(c), [r'open dir D:\Photos ""']);
    await tester.tap(find.byKey(const Key('files-Documents')));
    await tester.pumpAndSettle();
    expect(find.byType(FilesPage), findsOneWidget);
    expect(find.text('notes.txt'), findsOneWidget);
  });
}
