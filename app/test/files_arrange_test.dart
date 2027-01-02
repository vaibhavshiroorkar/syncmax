// New folder, Rename and Move on the Files page (D52).

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/ui/arrange.dart';
import 'package:syncmax/src/ui/files_page.dart';
import 'package:syncmax/src/ui/files_parts.dart';
import 'package:syncmax/src/ui/theme.dart';
import 'package:syncmax/src/words.dart';

import 'fakes.dart';

Finder key(String k) => find.byKey(Key(k));

FakeApp rust(AppController c) => c.app as FakeApp;

List<String> changes(AppController c) =>
    rust(c).calls.where((x) => !x.startsWith('list ')).toList();

Future<void> tap(WidgetTester tester, String k) async {
  await tester.tap(key(k));
  await tester.pumpAndSettle();
}

Future<void> menu(WidgetTester tester, String path, String entry) async {
  await tap(tester, 'menu-$path');
  await tap(tester, '$entry-$path');
}

Future<void> type(WidgetTester tester, String name) async {
  await tester.enterText(key('name-field'), name);
  await tester.pump();
}

/// Trips (with a May in it) and Work, and two files.
Map<String, List<FileInfo>> sample() => {
  '': [
    fileItem('Trips', dir: true),
    fileItem('Work', dir: true),
    fileItem('a.jpg', size: 3000000),
    fileItem('b.tar.gz'),
  ],
  'Trips': [fileItem('Trips/May', dir: true), fileItem('Trips/c.jpg')],
  'Trips/May': [fileItem('Trips/May/d.jpg')],
  'Work': [fileItem('Work/plan.txt')],
};

Future<AppController> show(
  WidgetTester tester, {
  Map<String, List<FileInfo>>? files,
  bool phone = false,
}) async {
  tester.view.physicalSize = phone
      ? const Size(400, 800)
      : const Size(1280, 900);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  clock = () => now;
  final c = controller(phone: phone, files: files ?? sample());
  await tester.pumpWidget(
    MaterialApp(
      theme: maxTheme(
        Brightness.light,
        platform: phone ? TargetPlatform.android : TargetPlatform.windows,
      ),
      home: FilesPage(c: c, folder: c.folders.first),
    ),
  );
  await tester.pumpAndSettle();
  rust(c).calls.clear();
  return c;
}

String? textOf(WidgetTester tester, String k) => tester
    .widget<TextField>(key(k))
    .controller!
    .selection
    .textInside(tester.widget<TextField>(key(k)).controller!.text);

bool enabled(WidgetTester tester, String k) =>
    tester.widget<FilledButton>(key(k)).onPressed != null;

void main() {
  testWidgets('Rename picks the name without its extension', (tester) async {
    final c = await show(tester);
    await menu(tester, 'a.jpg', 'rename');
    expect(find.text('Rename file'), findsOne);
    expect(textOf(tester, 'name-field'), 'a');
    await type(tester, 'beach.jpg');
    await tap(tester, 'name-save');
    expect(changes(c), ['rename ${c.folders.first.id} a.jpg to "beach.jpg"']);
    expect(find.text('Renamed a.jpg to beach.jpg.'), findsOne);
    expect(key('file-beach.jpg'), findsOne);
    expect(key('file-a.jpg'), findsNothing);
  });

  testWidgets('a taken name gets a number, and the page says so', (
    tester,
  ) async {
    await show(tester);
    await menu(tester, 'a.jpg', 'rename');
    await type(tester, 'b.tar.gz');
    await tap(tester, 'name-save');
    expect(
      find.text('Renamed a.jpg to b.tar (2).gz, as b.tar.gz is taken.'),
      findsOne,
    );
    expect(key('file-b.tar (2).gz'), findsOne);
    expect(key('file-b.tar.gz'), findsOne);
  });

  test('a move says which names got a number', () {
    String text(List<String> from, List<String> to) => movedText(
      [for (final p in from) fileItem(p)],
      MovedInfo(moved: to, refused: const []),
      'Work',
    );
    expect(text(['a.jpg'], ['Work/a.jpg']), 'Moved a.jpg to Work.');
    expect(
      text(['a.jpg'], ['Work/a (2).jpg']),
      'Moved a.jpg to Work as a (2).jpg, as the name is taken there.',
    );
    expect(
      text(['a.jpg', 'b.jpg'], ['Work/a.jpg', 'Work/b (2).jpg']),
      'Moved 2 files to Work. Taken names got a number, like b (2).jpg.',
    );
  });

  testWidgets('a folder is renamed, its whole name picked', (tester) async {
    final c = await show(tester);
    await menu(tester, 'Trips', 'rename');
    expect(find.text('Rename folder'), findsOne);
    expect(textOf(tester, 'name-field'), 'Trips');
    await type(tester, 'Travel');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(changes(c), ['rename ${c.folders.first.id} Trips to "Travel"']);
    await tap(tester, 'file-Travel');
    expect(key('file-Travel/c.jpg'), findsOne);
  });

  testWidgets('a refused name shows in the dialog, which stays', (
    tester,
  ) async {
    final c = await show(tester);
    await menu(tester, 'a.jpg', 'rename');
    rust(c).removeRefusal = 'There is already an item named Work.';
    await type(tester, 'Work');
    await tap(tester, 'name-save');
    expect(find.text('There is already an item named Work.'), findsOne);
    expect(key('name-field'), findsOne);
    // Typing on takes the message away.
    rust(c).removeRefusal = null;
    await type(tester, 'Work.jpg');
    expect(find.text('There is already an item named Work.'), findsNothing);
    await tap(tester, 'name-save');
    expect(key('file-Work.jpg'), findsOne);
  });

  testWidgets('no name, no button; Cancel changes nothing', (tester) async {
    final c = await show(tester);
    await tap(tester, 'files-new-folder');
    expect(enabled(tester, 'name-save'), isFalse);
    await type(tester, '  ');
    expect(enabled(tester, 'name-save'), isFalse);
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(changes(c), isEmpty);
  });

  testWidgets('F2 renames the one item picked', (tester) async {
    await show(tester);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.tap(key('file-a.jpg'));
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.f2);
    await tester.pumpAndSettle();
    await type(tester, 'z.jpg');
    await tap(tester, 'name-save');
    expect(key('file-z.jpg'), findsOne);
    expect(find.text('1 selected'), findsNothing);
  });

  for (final phone in [false, true]) {
    testWidgets('a new folder is made where the page is '
        '(${phone ? 'phone' : 'PC'})', (tester) async {
      final c = await show(tester, phone: phone);
      await tap(tester, 'file-Trips');
      rust(c).calls.clear();
      if (phone) {
        await tap(tester, 'files-add');
        await tap(tester, 'add-new-folder');
      } else {
        await tap(tester, 'files-new-folder');
      }
      await type(tester, 'June');
      await tap(tester, 'name-save');
      expect(changes(c), ['make dir ${c.folders.first.id} "Trips" "June"']);
      expect(find.text('Made June.'), findsOne);
      expect(find.text('Empty'), findsOne);

      // Nothing to free, and nothing to find in History.
      await tap(tester, 'menu-Trips/June');
      expect(key('remove-Trips/June'), findsNothing);
      await tap(tester, 'delete-Trips/June');
      expect(
        find.textContaining('The folder is empty. It goes from this device'),
        findsOne,
      );
      await tap(tester, 'files-confirm');
      expect(key('file-Trips/June'), findsNothing);
    });
  }

  testWidgets('several items move to a folder further down', (tester) async {
    final c = await show(tester, phone: true);
    await tester.longPress(key('file-a.jpg'));
    await tester.pumpAndSettle();
    await tap(tester, 'file-Work');
    await tap(tester, 'pick-move');
    expect(find.text('1 folder and 1 file'), findsOne);
    // Both are here already, and a folder cannot go into itself.
    expect(enabled(tester, 'move-here'), isFalse);
    await tap(tester, 'move-to-Work');
    expect(find.text('Being moved'), findsOne);
    expect(key('file-a.jpg'), findsNothing);

    await tap(tester, 'move-to-Trips');
    await tap(tester, 'move-to-Trips/May');
    expect(find.text('No folders in here.'), findsOne);
    // Back goes up a level.
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(key('move-to-Trips/May'), findsOne);
    await tap(tester, 'move-to-Trips/May');
    await tap(tester, 'move-here');
    expect(changes(c), [
      'move ${c.folders.first.id} a.jpg|Work to "Trips/May"',
    ]);
    expect(find.text('Moved 1 folder and 1 file to May.'), findsOne);
    expect(key('file-a.jpg'), findsNothing);
    expect(find.text('2 selected'), findsNothing);
  });

  testWidgets('the list to move to stays where it is in every folder', (
    tester,
  ) async {
    await show(tester);
    await menu(tester, 'a.jpg', 'move');
    Offset at(String k) => tester.getTopLeft(key(k));
    Offset name() => tester.getTopLeft(
      find.descendant(
        of: find.byType(Crumbs),
        matching: find.text('Documents'),
      ),
    );
    final (first, path) = (at('move-to-Trips'), name());
    await tap(tester, 'move-to-Trips');
    expect(at('move-to-Trips/May'), first);
    expect(name(), path);
  });

  testWidgets('a folder made while moving is where it goes', (tester) async {
    final c = await show(tester);
    await menu(tester, 'a.jpg', 'move');
    await tap(tester, 'move-new-folder');
    await type(tester, 'Photos');
    await tap(tester, 'name-save');
    expect(find.text('Move to Photos'), findsOne);
    await tap(tester, 'move-here');
    expect(changes(c), [
      'make dir ${c.folders.first.id} "" "Photos"',
      'move ${c.folders.first.id} a.jpg to "Photos"',
    ]);
    expect(key('file-Photos'), findsOne);
  });

  testWidgets('a move back up, and one that is called off', (tester) async {
    final c = await show(tester);
    await tap(tester, 'file-Trips');
    await menu(tester, 'Trips/c.jpg', 'move');
    await tap(tester, 'move-cancel');
    expect(find.byType(MovePage), findsNothing);
    expect(changes(c), isEmpty);
    await menu(tester, 'Trips/c.jpg', 'move');
    await tester.tap(
      find.descendant(of: find.byType(MovePage), matching: key('crumb-')),
    );
    await tester.pumpAndSettle();
    await tap(tester, 'move-here');
    expect(changes(c), ['move ${c.folders.first.id} Trips/c.jpg to ""']);
    expect(key('file-Trips/c.jpg'), findsNothing);
  });

  testWidgets('a refused move says why and keeps the selection', (
    tester,
  ) async {
    final c = await show(tester, phone: true);
    await tester.longPress(key('file-a.jpg'));
    await tester.pumpAndSettle();
    await tap(tester, 'pick-move');
    await tap(tester, 'move-to-Trips');
    rust(c).removeRefusal = 'a.jpg is still syncing. Try again shortly.';
    await tap(tester, 'move-here');
    expect(find.text('a.jpg is still syncing. Try again shortly.'), findsOne);
    expect(find.text('1 selected'), findsOne);
    // One that stays behind is named.
    rust(c).removeRefusal = null;
    rust(c).staying = const [RefusedFile(path: 'a.jpg', why: 'it is open')];
    await tap(tester, 'pick-move');
    await tap(tester, 'move-to-Trips');
    await tap(tester, 'move-here');
    await tester.pump(const Duration(seconds: 5));
    await tester.pumpAndSettle();
    expect(find.text('Nothing was moved. a.jpg stays: it is open.'), findsOne);
  });

  testWidgets('what is not on this device has neither', (tester) async {
    await show(
      tester,
      files: {
        '': [fileItem('a.jpg'), fileItem('z.jpg', local: false, removed: true)],
      },
      phone: true,
    );
    await tap(tester, 'menu-z.jpg');
    expect(key('rename-z.jpg'), findsNothing);
    expect(key('move-z.jpg'), findsNothing);
    await tester.tapAt(const Offset(5, 5));
    await tester.pumpAndSettle();
    await tester.longPress(key('file-a.jpg'));
    await tester.pumpAndSettle();
    expect(key('pick-move'), findsOne);
    await tap(tester, 'file-z.jpg');
    expect(key('pick-move'), findsNothing);
  });
}
