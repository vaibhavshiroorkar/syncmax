// The folder tree beside the files on a PC (D55), and going from folder to
// folder in one page.

import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/ui/files_page.dart';
import 'package:syncmax/src/ui/motion.dart';
import 'package:syncmax/src/ui/theme.dart';

import 'fakes.dart';

Map<String, List<FileInfo>> tree() => {
  '': [
    fileItem('Photos', dir: true),
    fileItem('Reports', dir: true),
    fileItem('top.txt'),
  ],
  'Photos': [fileItem('Photos/beach.jpg')],
  'Reports': [
    fileItem('Reports/2025', dir: true),
    fileItem('Reports/2026', dir: true),
    fileItem('Reports/plan.docx'),
  ],
  'Reports/2025': [fileItem('Reports/2025/old.xlsx')],
  'Reports/2026': [
    fileItem('Reports/2026/May', dir: true),
    fileItem('Reports/2026/budget.xlsx'),
  ],
  'Reports/2026/May': [fileItem('Reports/2026/May/may.txt')],
};

Future<AppController> show(
  WidgetTester tester, {
  Map<String, List<FileInfo>>? files,
  double width = 1280,
  bool phone = false,
  bool still = false,
  int? pageSize,
}) async {
  tester.view.physicalSize = Size(width, 900);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final c = controller(
    phone: phone,
    files: files ?? tree(),
    pageSize: pageSize,
  );
  await tester.pumpWidget(
    MaterialApp(
      theme: maxTheme(Brightness.light, platform: TargetPlatform.windows),
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context).copyWith(disableAnimations: still),
        child: child!,
      ),
      // Opened from another page, as from a folder card.
      home: Builder(
        builder: (context) => TextButton(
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
  await tester.tap(find.text('home'));
  await tester.pumpAndSettle();
  return c;
}

FakeApp rust(AppController c) => c.app as FakeApp;

Finder row(String dir) => find.byKey(Key('tree-$dir'));
Finder arrow(String dir) => find.byKey(Key('tree-open-$dir'));
Finder item(String path) => find.byKey(Key('file-$path'));

Future<void> tap(WidgetTester tester, Finder f) async {
  await tester.tap(f);
  await tester.pumpAndSettle();
}

/// The row that stands out as the folder shown.
Iterable<String> current(WidgetTester tester) => tester
    .widgetList<Semantics>(
      find.descendant(
        of: find.byKey(const Key('folder-tree')),
        matching: find.byType(Semantics),
      ),
    )
    .where((s) => s.properties.selected ?? false)
    .map((s) => s.properties.label ?? '');

/// The folder's next status, as the controller reads it once a second.
Future<void> look(AppController c, {required int needs}) async {
  final f = c.folders.first;
  rust(c).shown = [withSettings(f, needs: needs), ...c.folders.skip(1)];
  await c.refresh();
}

void main() {
  testWidgets('it shows the top level, with an arrow where there is more', (
    tester,
  ) async {
    await show(tester);
    for (final dir in ['', 'Photos', 'Reports']) {
      expect(row(dir), findsOne);
    }
    expect(row('Reports/2026'), findsNothing);
    expect(arrow('Reports'), findsOne);
    expect(arrow('Photos'), findsNothing);
    expect(current(tester), ['Documents']);
    // Files are not in it.
    expect(row('top.txt'), findsNothing);
  });

  testWidgets('an arrow opens and closes a folder, the list stays', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, arrow('Reports'));
    expect(row('Reports/2025'), findsOne);
    expect(row('Reports/2026'), findsOne);
    expect(item('top.txt'), findsOne);
    await tap(tester, arrow('Reports/2026'));
    expect(row('Reports/2026/May'), findsOne);
    await tap(tester, arrow('Reports'));
    expect(row('Reports/2025'), findsNothing);
    expect(row('Reports/2026/May'), findsNothing);
    // What was open below is open again.
    await tap(tester, arrow('Reports'));
    expect(row('Reports/2026/May'), findsOne);
  });

  testWidgets('Right opens the folder with the focus, Left closes it', (
    tester,
  ) async {
    await show(tester);
    Focus.of(
      tester.element(
        find.descendant(of: row('Reports'), matching: find.text('Reports')),
      ),
    ).requestFocus();
    await tester.pump();
    Future<void> press(LogicalKeyboardKey key) async {
      await tester.sendKeyEvent(key);
      await tester.pumpAndSettle();
    }

    await press(LogicalKeyboardKey.arrowRight);
    expect(row('Reports/2025'), findsOne);
    expect(item('top.txt'), findsOne);
    await press(LogicalKeyboardKey.arrowLeft);
    expect(row('Reports/2025'), findsNothing);
  });

  testWidgets('a click on a name shows that folder, in the same page', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, arrow('Reports'));
    final page = tester.state(find.byType(FilesPage));
    await tap(tester, row('Reports/2025'));
    expect(item('Reports/2025/old.xlsx'), findsOne);
    expect(item('top.txt'), findsNothing);
    expect(current(tester), ['2025']);
    expect(tester.state(find.byType(FilesPage)), same(page));
    // Straight across to another branch.
    await tap(tester, row('Photos'));
    expect(item('Photos/beach.jpg'), findsOne);
    expect(find.byKey(const Key('crumb-')), findsOne);
  });

  testWidgets('a folder opened in the list is opened up to in the tree', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, item('Reports'));
    expect(current(tester), ['Reports']);
    await tap(tester, item('Reports/2026'));
    await tap(tester, item('Reports/2026/May'));
    expect(row('Reports/2026/May'), findsOne);
    expect(current(tester), ['May']);
  });

  testWidgets('Back goes up a level, and leaves from the top', (tester) async {
    await show(tester);
    await tap(tester, arrow('Reports'));
    await tap(tester, row('Reports/2026'));
    Future<void> systemBack() async {
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
    }

    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(item('Reports/plan.docx'), findsOne);
    await systemBack();
    expect(item('top.txt'), findsOne);
    await systemBack();
    expect(find.byType(FilesPage), findsNothing);
    expect(find.text('home'), findsOne);
  });

  testWidgets('a folder comes back scrolled as it was left', (tester) async {
    final files = tree();
    files['Reports']!.addAll([
      for (var i = 0; i < 900; i++) fileItem('Reports/r$i.txt'),
    ]);
    final c = await show(tester, files: files, pageSize: 100);
    await tap(tester, item('Reports'));
    final list = find.byKey(const Key('files-list'));
    for (var i = 0; i < 2; i++) {
      await tester.drag(list, const Offset(0, -8000));
      await tester.pumpAndSettle();
    }
    ScrollPosition at() => tester
        .state<ScrollableState>(
          find.descendant(of: list, matching: find.byType(Scrollable)).first,
        )
        .position;
    final left = at().pixels;
    expect(left, greaterThan(7000));
    await tap(tester, row('Photos'));
    expect(at().pixels, 0);
    await tap(tester, row('Reports'));
    expect(at().pixels, left);
    // As far as it was loaded, no further.
    final asked = rust(c).calls.where((x) => x.contains('"Reports"')).toList();
    final half = asked.length ~/ 2;
    expect(half, inInclusiveRange(2, 5));
    expect(asked.take(half), asked.skip(half));
  });

  testWidgets('a selection and a search end with the folder', (tester) async {
    await show(tester);
    await tester.enterText(find.byKey(const Key('files-search')), 'top');
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    await tap(tester, row('Reports'));
    expect(find.text('top'), findsNothing);
    expect(item('Reports/plan.docx'), findsOne);

    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.tap(item('Reports/plan.docx'));
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(find.text('1 selected'), findsOne);
    await tap(tester, row('Photos'));
    expect(find.text('1 selected'), findsNothing);
  });

  testWidgets('a search typed just before is not run in the next folder', (
    tester,
  ) async {
    final c = await show(tester);
    await tester.enterText(find.byKey(const Key('files-search')), 'top');
    await tap(tester, row('Photos'));
    await tester.pump(const Duration(milliseconds: 400));
    expect(rust(c).calls.where((x) => x.contains('"top"')), isEmpty);
  });

  testWidgets('it follows the folder, and asks only when that changed', (
    tester,
  ) async {
    final files = tree();
    final c = await show(tester, files: files);
    await tap(tester, arrow('Reports'));
    rust(c).treeCalls.clear();
    await look(c, needs: c.folders.first.needs);
    await tester.pumpAndSettle();
    expect(rust(c).treeCalls, isEmpty);

    files['Reports']!
      ..removeAt(0)
      ..insert(0, fileItem('Reports/2027', dir: true));
    await look(c, needs: 7);
    await tester.pumpAndSettle();
    expect(rust(c).treeCalls, [
      unorderedEquals(['', 'Reports']),
    ]);
    expect(row('Reports/2027'), findsOne);
    expect(row('Reports/2025'), findsNothing);
  });

  testWidgets('a new folder shows in it at once', (tester) async {
    final c = await show(tester);
    await tap(tester, find.byKey(const Key('files-new-folder')));
    await tester.enterText(find.byKey(const Key('name-field')), 'Goa');
    await tester.pump();
    await tap(tester, find.byKey(const Key('name-save')));
    expect(row('Goa'), findsOne);
    expect(rust(c).shown.first.needs, c.folders.first.needs);
  });

  testWidgets('a folder that is gone leaves it, with what was open in it', (
    tester,
  ) async {
    final files = tree();
    final c = await show(tester, files: files);
    await tap(tester, arrow('Reports'));
    files['']!.removeAt(1);
    await look(c, needs: 7);
    await tester.pumpAndSettle();
    expect(row('Reports'), findsNothing);
    expect(row('Reports/2026'), findsNothing);
    rust(c).treeCalls.clear();
    await look(c, needs: 8);
    await tester.pumpAndSettle();
    expect(rust(c).treeCalls, [
      [''],
    ]);
  });

  testWidgets('rows ease in and out, unless animations are off', (
    tester,
  ) async {
    await show(tester);
    await tester.tap(arrow('Reports'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 40));
    final early = tester.getTopLeft(find.byType(EasedItem).last);
    expect(row('Reports/2026'), findsOne);
    final half = tester.getSize(
      find.ancestor(of: row('Reports/2025'), matching: find.byType(EasedItem)),
    );
    await tester.pumpAndSettle();
    final whole = tester.getSize(
      find.ancestor(of: row('Reports/2025'), matching: find.byType(EasedItem)),
    );
    expect(half.height, lessThan(whole.height));
    expect(early, isNotNull);
    await tester.tap(arrow('Reports'));
    await tester.pump(const Duration(milliseconds: 60));
    expect(row('Reports/2025'), findsOne);
    await tester.pumpAndSettle();
    expect(row('Reports/2025'), findsNothing);
  });

  testWidgets('without animations it opens at once', (tester) async {
    await show(tester, still: true);
    await tester.tap(arrow('Reports'));
    await tester.pump();
    await tester.pump();
    expect(row('Reports/2025'), findsOne);
    await tester.tap(arrow('Reports'));
    await tester.pump();
    expect(row('Reports/2025'), findsNothing);
    await tester.pumpAndSettle();
  });

  testWidgets('a slow answer does not undo a later click', (tester) async {
    final c = await show(tester);
    final wait = rust(c).treeWaits = Completer();
    await tester.tap(arrow('Reports'));
    await tester.pump();
    await tester.tap(arrow('Reports'));
    await tester.pump();
    wait.complete();
    await tester.pumpAndSettle();
    expect(row('Reports/2025'), findsNothing);
  });

  testWidgets('a tree that cannot be read says so, the files still show', (
    tester,
  ) async {
    final c = await show(tester);
    rust(c).treeError = 'the disk is gone';
    await tap(tester, arrow('Reports'));
    expect(find.text('the disk is gone'), findsOne);
    expect(item('top.txt'), findsOne);
    rust(c).treeError = null;
    await look(c, needs: 7);
    await tester.pumpAndSettle();
    expect(find.text('the disk is gone'), findsNothing);
    expect(row('Reports/2025'), findsOne);
  });

  testWidgets('a folder far down is scrolled to', (tester) async {
    final files = tree();
    files['']!.insertAll(0, [
      for (var i = 100; i < 160; i++) fileItem('Dir $i', dir: true),
    ]);
    await show(tester, files: files);
    expect(row('Reports').hitTestable(), findsNothing);
    await tester.dragUntilVisible(
      item('Reports'),
      find.byKey(const Key('files-list')),
      const Offset(0, -300),
    );
    await tester.pumpAndSettle();
    await tap(tester, item('Reports'));
    expect(row('Reports').hitTestable(), findsOne);
  });

  testWidgets('no room or a phone: no tree', (tester) async {
    await show(tester, width: 700);
    expect(row(''), findsNothing);
    // Still one page, so making the window wider loses nothing.
    await tap(tester, item('Reports'));
    tester.view.physicalSize = const Size(1280, 900);
    await tester.pumpAndSettle();
    expect(item('Reports/plan.docx'), findsOne);
    expect(current(tester), ['Reports']);
  });

  testWidgets('a wide phone has no tree and a page per folder', (tester) async {
    final c = await show(tester, phone: true);
    expect(row(''), findsNothing);
    await tap(tester, item('Reports'));
    expect(find.byType(FilesPage, skipOffstage: false), findsNWidgets(2));
    expect(rust(c).treeCalls, isEmpty);
  });

  testWidgets('a mouse over a cut-off name shows it whole', (tester) async {
    final files = tree();
    const name = 'A very long folder name that does not fit in the tree';
    files['']!.insert(0, fileItem(name, dir: true));
    await show(tester, files: files);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    addTearDown(mouse.removePointer);
    await mouse.moveTo(tester.getCenter(row(name)));
    await tester.pump(const Duration(seconds: 1));
    expect(find.text(name), findsNWidgets(3));
  });
}
