// Delete everywhere, Remove from this device and Download to this device
// on the Files page (D47): what is asked first, what goes to Rust, and
// how a file that is not here looks.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/ui/files_page.dart';
import 'package:syncmax/src/ui/history_page.dart';
import 'package:syncmax/src/ui/line_icon.dart';
import 'package:syncmax/src/ui/motion.dart';
import 'package:syncmax/src/ui/theme.dart';
import 'package:syncmax/src/ui/viewer.dart';
import 'package:syncmax/src/words.dart';

import 'fakes.dart';

Future<AppController> show(
  WidgetTester tester,
  List<FileInfo> files, {
  bool grid = false,
}) async {
  tester.view.physicalSize = const Size(1280, 900);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  clock = () => now;
  final c = controller(
    phone: false,
    versions: sampleHistory,
    files: {'': files},
  );
  if (grid) await c.setFilesView(grid: true);
  await tester.pumpWidget(
    MaterialApp(
      theme: maxTheme(Brightness.light, platform: TargetPlatform.windows),
      home: FilesPage(c: c, folder: c.folders.first),
    ),
  );
  await tester.pumpAndSettle();
  rust(c).calls.clear();
  return c;
}

FakeApp rust(AppController c) => c.app as FakeApp;

Iterable<String> changes(AppController c) =>
    rust(c).calls.where((x) => !x.startsWith('list '));

Future<void> choose(WidgetTester tester, String path, String act) async {
  await tester.tap(find.byKey(Key('menu-$path')));
  await tester.pumpAndSettle();
  await tester.tap(find.byKey(Key('$act-$path')));
  await tester.pumpAndSettle();
}

Future<void> confirm(WidgetTester tester) async {
  await tester.tap(find.byKey(const Key('files-confirm')));
  await tester.pumpAndSettle();
}

final cloud = find.byWidgetPredicate(
  (w) => w is LineIcon && w.path == LinePaths.cloud,
);

void main() {
  final a = fileItem('a.jpg', size: 3400000);
  final b = fileItem('b.txt');
  final away = fileItem('a.jpg', size: 3400000, local: false, removed: true);

  testWidgets('Delete everywhere asks, deletes, and the file goes', (
    tester,
  ) async {
    final c = await show(tester, [a, b]);
    await choose(tester, 'a.jpg', 'delete');
    expect(find.text('Delete a.jpg everywhere?'), findsOne);
    expect(find.textContaining('A copy stays in History'), findsOne);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(changes(c), isEmpty);

    await choose(tester, 'a.jpg', 'delete');
    await confirm(tester);
    expect(changes(c), ['delete Documents a.jpg']);
    expect(find.byKey(const Key('file-a.jpg')), findsNothing);
    expect(find.byKey(const Key('file-b.txt')), findsOne);
    expect(find.text('Deleted a.jpg. It is in History.'), findsOne);
  });

  testWidgets('Remove from this device keeps the file listed, as not here', (
    tester,
  ) async {
    final c = await show(tester, [a, b]);
    final hold = Completer<void>();
    rust(c).removeHold = hold.future;
    await choose(tester, 'a.jpg', 'remove');
    expect(
      find.textContaining('This frees ${sizeText(3400000)} here.'),
      findsOne,
    );
    await confirm(tester);
    expect(changes(c), ['remove here Documents a.jpg']);
    expect(find.text('Removing...'), findsOne);
    hold.complete();
    await tester.pumpAndSettle();
    expect(find.text('Removing...'), findsNothing);
    expect(find.text('${sizeText(3400000)}, not on this device'), findsOne);
    expect(find.text('Removed a.jpg from this device.'), findsOne);
    expect(cloud, findsOne);

    // It can be downloaded or deleted, not opened, shared or removed.
    await tester.tap(find.byKey(const Key('menu-a.jpg')));
    await tester.pumpAndSettle();
    for (final act in ['open', 'elsewhere', 'show', 'remove']) {
      expect(find.byKey(Key('$act-a.jpg')), findsNothing, reason: act);
    }
    expect(find.byKey(const Key('delete-a.jpg')), findsOne);
    expect(find.byKey(const Key('file-history-a.jpg')), findsOne);
    await tester.tap(find.byKey(const Key('download-a.jpg')));
    // Its ring turns, so the page does not settle.
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    expect(changes(c).last, 'download Documents a.jpg');
    expect(find.byType(ArrivingRing), findsOne);
    expect(find.text('${sizeText(3400000)}, on its way'), findsOne);
  });

  testWidgets('a tap on a file that is not here downloads it', (tester) async {
    final c = await show(tester, [away, b], grid: true);
    expect(find.text('Not on this device'), findsOne);
    expect(find.byType(ArrivingRing), findsNothing);
    await tester.tap(find.byKey(const Key('file-a.jpg')));
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    expect(changes(c), ['download Documents a.jpg']);
    expect(find.byType(PhotoPage), findsNothing);
  });

  testWidgets('a file that has to stay says why', (tester) async {
    final c = await show(tester, [a]);
    rust(c).staying = const [
      RefusedFile(
        path: 'a.jpg',
        why: 'no connected device has this version of it',
      ),
    ];
    await choose(tester, 'a.jpg', 'remove');
    await confirm(tester);
    expect(
      find.text(
        'a.jpg stays on this device: no connected device has this version '
        'of it.',
      ),
      findsOne,
    );
    expect(find.textContaining('not on this device'), findsNothing);
  });

  testWidgets('a refusal from Rust shows as it is', (tester) async {
    final c = await show(tester, [a]);
    rust(c).removeRefusal = 'Connect another device first.';
    await choose(tester, 'a.jpg', 'remove');
    await confirm(tester);
    expect(find.text('Connect another device first.'), findsOne);
    expect(find.text('Removing...'), findsNothing);
    expect(find.byKey(const Key('file-a.jpg')), findsOne);
  });

  testWidgets('a folder has the same choices', (tester) async {
    final c = await show(tester, [
      fileItem('Photos', dir: true),
      fileItem('Trips', dir: true, removed: true),
    ]);
    expect(find.text('Not all on this device'), findsOne);
    await tester.tap(find.byKey(const Key('menu-Photos')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('download-Photos')), findsNothing);
    expect(find.byKey(const Key('open-Photos')), findsNothing);
    await tester.tap(find.byKey(const Key('delete-Photos')));
    await tester.pumpAndSettle();
    expect(find.textContaining('everything in it'), findsOne);
    await confirm(tester);
    expect(changes(c), ['delete Documents Photos']);
    await choose(tester, 'Trips', 'remove');
    await confirm(tester);
    expect(changes(c).last, 'remove here Documents Trips');
  });

  testWidgets('a tile offers them on a right click, and History still opens', (
    tester,
  ) async {
    await show(tester, [away], grid: true);
    await tester.longPress(find.byKey(const Key('file-a.jpg')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('delete-a.jpg')), findsOne);
    await tester.tap(find.byKey(const Key('file-history-a.jpg')));
    await tester.pumpAndSettle();
    expect(find.byType(HistoryPage), findsOne);
  });

  test('a partly removed folder says how many stayed', () {
    final d = fileItem('Trips', dir: true);
    const one = RefusedFile(path: 'Trips/x.jpg', why: 'it changed just now');
    expect(
      removedText([d], const RemovedInfo(files: 3, refused: [one])),
      'Removed 3 files from this device. x.jpg stays: it changed just now.',
    );
    expect(
      removedText([d], const RemovedInfo(files: 1, refused: [one, one])),
      'Removed 1 file from this device. 2 files stay, x.jpg for one: it '
      'changed just now.',
    );
  });
}
