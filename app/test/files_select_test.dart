// Several files at once on the Files page (D51): how they are picked, and
// what Delete, Remove, Download and Share then ask and do.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/ui/files_page.dart';
import 'package:syncmax/src/ui/history_page.dart';
import 'package:syncmax/src/ui/theme.dart';
import 'package:syncmax/src/words.dart';

import 'fakes.dart';

Finder key(String k) => find.byKey(Key(k));

Future<AppController> show(
  WidgetTester tester,
  List<FileInfo> files, {
  bool phone = false,
  bool grid = false,
  int? pageSize,
}) async {
  tester.view.physicalSize = phone
      ? const Size(400, 800)
      : const Size(1280, 900);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  clock = () => now;
  final c = controller(
    phone: phone,
    versions: sampleHistory,
    files: {'': files},
    pageSize: pageSize,
  );
  if (grid) await c.setFilesView(grid: true);
  await tester.pumpWidget(
    MaterialApp(
      theme: maxTheme(
        Brightness.light,
        platform: phone ? TargetPlatform.android : TargetPlatform.windows,
      ),
      home: Builder(
        builder: (context) => TextButton(
          key: const Key('home'),
          onPressed: () => Navigator.push(
            context,
            MaterialPageRoute<void>(
              builder: (_) => FilesPage(c: c, folder: c.folders.first),
            ),
          ),
          child: const Text('home'),
        ),
      ),
    ),
  );
  await tester.tap(key('home'));
  await tester.pumpAndSettle();
  rust(c).calls.clear();
  return c;
}

FakeApp rust(AppController c) => c.app as FakeApp;

List<String> changes(AppController c) =>
    rust(c).calls.where((x) => !x.startsWith('list ')).toList();

List<String> osCalls(AppController c) => (c.host as FakeHost).calls;

Future<void> tap(WidgetTester tester, String k) async {
  await tester.tap(key(k));
  await tester.pumpAndSettle();
}

Future<void> hold(WidgetTester tester, String k) async {
  await tester.longPress(key(k));
  await tester.pumpAndSettle();
}

/// A click on [k] while [mod] is held down.
Future<void> clickWith(
  WidgetTester tester,
  LogicalKeyboardKey mod,
  String k,
) async {
  await tester.sendKeyDownEvent(mod);
  await tester.tap(key(k));
  await tester.sendKeyUpEvent(mod);
  await tester.pumpAndSettle();
}

Future<void> press(WidgetTester tester, LogicalKeyboardKey k) async {
  await tester.sendKeyEvent(k);
  await tester.pumpAndSettle();
}

Future<void> ctrlA(WidgetTester tester) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  await tester.sendKeyEvent(LogicalKeyboardKey.keyA);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  await tester.pumpAndSettle();
}

void main() {
  final trips = fileItem('Trips', dir: true);
  final a = fileItem('a.jpg', size: 3000000);
  final b = fileItem('b.txt', size: 1000000);
  final d = fileItem('d.pdf');
  final away = fileItem('z.jpg', local: false, removed: true);
  final coming = fileItem('new.mp4', local: false, incomingFrom: 'Pixel 8');

  for (final grid in [false, true]) {
    testWidgets('a long press on a phone picks, taps add and take back '
        '(${grid ? 'tiles' : 'list'})', (tester) async {
      final c = await show(tester, [a, b, d], phone: true, grid: grid);
      await hold(tester, 'file-a.jpg');
      expect(find.text('1 selected'), findsOne);
      await tap(tester, 'file-b.txt');
      expect(find.text('2 selected'), findsOne);
      expect(find.text(sizeText(4000000)), findsOne);
      expect(key('files-add'), findsNothing);
      expect(osCalls(c).where((x) => x.startsWith('open')), isEmpty);

      await tap(tester, 'file-a.jpg');
      await tap(tester, 'file-b.txt');
      expect(find.textContaining('selected'), findsNothing);
      expect(key('files-add'), findsOne);
    });
  }

  testWidgets('Delete asks once for all, then deletes them in one call', (
    tester,
  ) async {
    final c = await show(tester, [trips, a, b, d], phone: true);
    await hold(tester, 'file-Trips');
    await tap(tester, 'file-a.jpg');
    await tap(tester, 'file-b.txt');
    await tap(tester, 'pick-delete');
    expect(find.text('Delete 1 folder and 2 files everywhere?'), findsOne);
    expect(find.textContaining('everything in it'), findsOne);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(changes(c), isEmpty);
    expect(find.text('3 selected'), findsOne);

    await tap(tester, 'pick-delete');
    await tap(tester, 'files-confirm');
    expect(changes(c), ['delete Camera Trips|a.jpg|b.txt']);
    expect(
      find.text('Deleted 1 folder and 2 files. They are in History.'),
      findsOne,
    );
    expect(find.textContaining('selected'), findsNothing);
    expect(key('file-d.pdf'), findsOne);
  });

  testWidgets('Remove takes what is here, Download what is not', (
    tester,
  ) async {
    final c = await show(tester, [a, b, away], phone: true);
    await hold(tester, 'file-a.jpg');
    expect(key('pick-download'), findsNothing);
    await tap(tester, 'file-b.txt');
    await tap(tester, 'file-z.jpg');
    await tap(tester, 'pick-remove');
    expect(find.text('Remove 2 files from this device?'), findsOne);
    expect(
      find.textContaining('This frees ${sizeText(4000000)} here.'),
      findsOne,
    );
    await tap(tester, 'files-confirm');
    expect(changes(c), ['remove here Camera a.jpg|b.txt']);
    expect(find.text('Removed 2 files from this device.'), findsOne);

    await hold(tester, 'file-z.jpg');
    // Nothing of it is here.
    expect(key('pick-remove'), findsNothing);
    await tester.tap(key('pick-download'));
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    expect(changes(c).last, 'download Camera z.jpg');
  });

  testWidgets('a refusal keeps the selection', (tester) async {
    final c = await show(tester, [a, b, d], phone: true);
    rust(c).removeRefusal = 'Connect another device first.';
    await hold(tester, 'file-a.jpg');
    await tap(tester, 'file-b.txt');
    await tap(tester, 'pick-remove');
    await tap(tester, 'files-confirm');
    expect(find.text('Connect another device first.'), findsOne);
    expect(find.text('2 selected'), findsOne);
  });

  testWidgets('Share hands over all files, and says what it cannot share', (
    tester,
  ) async {
    final many = [for (var i = 0; i < 101; i++) fileItem('photo$i.jpg')];
    final c = await show(tester, [trips, a, b, away, ...many], phone: true);
    osCalls(c).clear();
    List<String> shared() =>
        osCalls(c).where((x) => x.startsWith('share')).toList();
    final at = c.folders.first.location;
    await hold(tester, 'file-a.jpg');
    await tap(tester, 'file-b.txt');
    await tap(tester, 'pick-share');
    expect(shared(), ['share $at "a.jpg|b.txt"']);

    await tap(tester, 'file-Trips');
    await tap(tester, 'pick-share');
    expect(find.textContaining('A folder cannot be shared'), findsOne);
    await tap(tester, 'file-Trips');
    ScaffoldMessenger.of(tester.element(key('pick-share'))).clearSnackBars();
    await tester.pumpAndSettle();
    await tap(tester, 'file-z.jpg');
    await tap(tester, 'pick-share');
    expect(find.textContaining('not on this device. Download'), findsOne);
    await tap(tester, 'file-z.jpg');
    await tap(tester, 'file-a.jpg');
    await tap(tester, 'file-b.txt');
    ScaffoldMessenger.of(tester.element(key('file-a.jpg'))).clearSnackBars();
    await tester.enterText(find.byType(EditableText), 'photo');
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    await hold(tester, 'file-photo0.jpg');
    await tap(tester, 'pick-all');
    await tap(tester, 'pick-share');
    expect(find.text('Share up to 100 files at a time.'), findsOne);
    expect(shared(), hasLength(1));
  });

  testWidgets('Back and the cross end the selection, not the page', (
    tester,
  ) async {
    await show(tester, [a, b], phone: true);
    await hold(tester, 'file-a.jpg');
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.textContaining('selected'), findsNothing);
    expect(key('file-a.jpg'), findsOne);
    await hold(tester, 'file-a.jpg');
    await tap(tester, 'pick-end');
    expect(find.textContaining('selected'), findsNothing);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(key('home'), findsOne);
  });

  testWidgets('one picked file still has its other actions', (tester) async {
    await show(tester, [a, b, trips], phone: true, grid: true);
    await hold(tester, 'file-a.jpg');
    await tap(tester, 'pick-more');
    expect(key('show-a.jpg'), findsOne);
    // These are in the bar.
    for (final act in ['select', 'share', 'remove', 'delete']) {
      expect(key('$act-a.jpg'), findsNothing, reason: act);
    }
    await tap(tester, 'file-history-a.jpg');
    expect(find.byType(HistoryPage), findsOne);
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.textContaining('selected'), findsNothing);

    await hold(tester, 'file-a.jpg');
    await tap(tester, 'file-b.txt');
    expect(key('pick-more'), findsNothing);
  });

  testWidgets('Select all takes the pages not loaded yet, not what is still '
      'on its way', (tester) async {
    final many = [for (var i = 100; i < 160; i++) fileItem('f$i.txt')];
    final c = await show(tester, [...many, coming], pageSize: 25);
    await tap(tester, 'menu-f100.txt');
    await tap(tester, 'select-f100.txt');
    // A ring turns once the last item shows.
    await tester.tap(key('pick-all'));
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('60 selected'), findsOne);
    await tester.tap(key('pick-delete'));
    await tester.pump(const Duration(seconds: 1));
    await tester.tap(key('files-confirm'));
    await tester.pump(const Duration(seconds: 1));
    expect(changes(c), [
      'delete Documents ${many.map((f) => f.path).join('|')}',
    ]);
  });

  testWidgets('on a PC: Ctrl and Shift clicks, Ctrl+A, Escape and Delete', (
    tester,
  ) async {
    final c = await show(tester, [trips, a, b, d]);
    await clickWith(tester, LogicalKeyboardKey.controlLeft, 'file-a.jpg');
    expect(find.text('1 selected'), findsOne);
    expect(key('pick-share'), findsNothing);
    await clickWith(tester, LogicalKeyboardKey.shiftLeft, 'file-d.pdf');
    expect(find.text('3 selected'), findsOne);
    await press(tester, LogicalKeyboardKey.escape);
    expect(find.textContaining('selected'), findsNothing);
    await ctrlA(tester);
    expect(find.text('4 selected'), findsOne);
    await tap(tester, 'file-Trips');
    await press(tester, LogicalKeyboardKey.delete);
    await tap(tester, 'files-confirm');
    expect(changes(c), ['delete Documents a.jpg|b.txt|d.pdf']);
  });

  testWidgets('keys typed into the search field stay there', (tester) async {
    await show(tester, [a, b]);
    await tester.tap(find.byType(EditableText));
    await tester.pumpAndSettle();
    await ctrlA(tester);
    expect(find.textContaining('selected'), findsNothing);
    await clickWith(tester, LogicalKeyboardKey.controlLeft, 'file-a.jpg');
    await tester.showKeyboard(find.byType(EditableText));
    await press(tester, LogicalKeyboardKey.delete);
    expect(key('files-confirm'), findsNothing);
  });

  testWidgets('what is not shown is not selected: a search ends it, and a '
      'file that goes drops out', (tester) async {
    final c = await show(tester, [a, b, d]);
    await clickWith(tester, LogicalKeyboardKey.controlLeft, 'file-a.jpg');
    await clickWith(tester, LogicalKeyboardKey.controlLeft, 'file-b.txt');
    rust(c).files[''] = [b, d];
    c.folders = [
      withSettings(c.folders.first, notSent: 1),
      ...c.folders.skip(1),
    ];
    rust(c).shown = c.folders;
    c.looks.value++;
    await tester.pumpAndSettle();
    expect(find.text('1 selected'), findsOne);
    await tester.enterText(find.byType(EditableText), 'd');
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(find.textContaining('selected'), findsNothing);
  });

  test('what several items are called', () {
    expect(itemsText([a]), 'a.jpg');
    expect(itemsText([trips, trips]), '2 folders');
    const one = RefusedFile(path: 'x.jpg', why: 'it changed just now');
    expect(
      removedText([a, b, d], const RemovedInfo(files: 2, refused: [one])),
      'Removed 2 files from this device. x.jpg stays: it changed just now.',
    );
    expect(
      removedText([a, b], const RemovedInfo(files: 0, refused: [one, one])),
      'Nothing was removed. 2 files stay, x.jpg for one: it changed just now.',
    );
  });
}
