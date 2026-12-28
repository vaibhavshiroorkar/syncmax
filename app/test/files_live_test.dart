// The files list follows its folder by itself (D45): what comes, goes or
// is on its way shows without a reload, eased into place.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/ui/files_page.dart';
import 'package:syncmax/src/ui/motion.dart';
import 'package:syncmax/src/ui/theme.dart';
import 'package:syncmax/src/words.dart';

import 'fakes.dart';

Future<AppController> show(
  WidgetTester tester,
  List<FileInfo> files, {
  int? pageSize,
  bool grid = false,
  bool still = false,
}) async {
  tester.view.physicalSize = const Size(1280, 900);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  clock = () => now;
  final c = controller(phone: false, files: {'': files}, pageSize: pageSize);
  if (grid) await c.setFilesView(grid: true);
  await tester.pumpWidget(
    MaterialApp(
      theme: maxTheme(Brightness.light, platform: TargetPlatform.windows),
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context).copyWith(disableAnimations: still),
        child: child!,
      ),
      home: FilesPage(c: c, folder: c.folders.first),
    ),
  );
  await tester.pumpAndSettle();
  rust(c).calls.clear();
  return c;
}

FakeApp rust(AppController c) => c.app as FakeApp;

/// The folder's next status, as the controller reads it once a second.
Future<void> look(
  AppController c, {
  List<FileInfo>? files,
  String? state,
  int? inFlight,
}) async {
  if (files != null) rust(c).files[''] = files;
  rust(c).shown = [
    withSettings(c.folders.first, state: state, inFlight: inFlight),
    ...c.folders.skip(1),
  ];
  await c.refresh();
}

Iterable<String> lists(AppController c) =>
    rust(c).calls.where((x) => x.startsWith('list '));

Finder item(String path) => find.byKey(Key('file-$path'));

void main() {
  final a = fileItem('a.txt');
  final b = fileItem('b.txt');
  final d = fileItem('d.txt');

  testWidgets('a new file shows by itself and eases in', (tester) async {
    final c = await show(tester, [a, d]);
    final before = tester.getTopLeft(item('d.txt')).dy;
    await look(c, files: [a, b, d], state: '2');
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 60));
    // It pushes the ones below down bit by bit.
    final during = tester.getTopLeft(item('d.txt')).dy;
    await tester.pumpAndSettle();
    final after = tester.getTopLeft(item('d.txt')).dy;
    expect(item('b.txt'), findsOne);
    expect(during, inExclusiveRange(before, after));
  });

  testWidgets('nothing changed, nothing listed again', (tester) async {
    final c = await show(tester, [a, b]);
    await look(c);
    await look(c);
    await tester.pumpAndSettle();
    expect(lists(c), isEmpty);
  });

  testWidgets('a deleted file eases out, then leaves the list', (tester) async {
    final c = await show(tester, [a, b, d]);
    await look(c, files: [a, d], state: '2');
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 60));
    expect(item('b.txt'), findsOne);
    await tester.pumpAndSettle();
    expect(item('b.txt'), findsNothing);
    expect(item('d.txt'), findsOne);
  });

  testWidgets('a file on its way shows a filling ring, then the file', (
    tester,
  ) async {
    FileInfo coming(int? percent) => fileItem(
      'b.txt',
      size: 2100,
      local: false,
      percent: percent,
      incomingFrom: 'Pixel 8',
    );
    final c = await show(tester, [a]);
    await look(c, files: [a, coming(null)], state: '1', inFlight: 1);
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    final ring = find.descendant(
      of: item('b.txt'),
      matching: find.byType(ArrivingRing),
    );
    expect(ring, findsOne);
    expect(find.text('2.1 KB, on its way from Pixel 8'), findsOne);
    final place = tester.getTopLeft(item('b.txt'));

    // Listed at every look while files come in, though the state is the same.
    await look(c, files: [a, coming(45)], inFlight: 1);
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    await tester.pump();
    expect(find.text('45% of 2.1 KB from Pixel 8'), findsOne);
    final bar = tester.widget<CircularProgressIndicator>(
      find.descendant(
        of: ring,
        matching: find.byType(CircularProgressIndicator),
      ),
    );
    expect(bar.value, closeTo(0.45, 0.01));

    // Not here yet, so there is nothing to open or to act on.
    await tester.tap(item('b.txt'));
    await tester.pump();
    expect((c.host as FakeHost).calls, isNot(contains(contains('open'))));
    expect(find.byKey(const Key('menu-b.txt')), findsNothing);

    await look(c, files: [a, b], state: '2', inFlight: 0);
    await tester.pumpAndSettle();
    expect(ring, findsNothing);
    expect(find.byKey(const Key('menu-b.txt')), findsOne);
    expect(tester.getTopLeft(item('b.txt')), place);
  });

  testWidgets('in the grid the others glide to their new places', (
    tester,
  ) async {
    final c = await show(tester, [a, d], grid: true);
    final from = tester.getTopLeft(item('d.txt'));
    await look(c, files: [a, b, d], state: '2');
    await tester.pump();
    await tester.pump();
    // Drawn where it was, then on its way.
    expect(tester.getTopLeft(item('d.txt')).dx, closeTo(from.dx, 1));
    await tester.pump(const Duration(milliseconds: 60));
    final during = tester.getTopLeft(item('d.txt')).dx;
    await tester.pumpAndSettle();
    final to = tester.getTopLeft(item('d.txt')).dx;
    expect(during, inExclusiveRange(from.dx, to));
  });

  testWidgets('without animations everything is in place at once', (
    tester,
  ) async {
    final c = await show(tester, [a, d], still: true);
    await look(c, files: [b, d], state: '2');
    await tester.pump();
    await tester.pump();
    await tester.pump();
    expect(item('a.txt'), findsNothing);
    final at = tester.getTopLeft(item('d.txt'));
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(item('d.txt')), at);
  });

  testWidgets('it keeps as much listed as was loaded', (tester) async {
    final many = [for (var i = 10; i < 70; i++) fileItem('f$i.txt')];
    final c = await show(tester, many, pageSize: 20);
    for (var i = 0; i < 3; i++) {
      await tester.drag(find.byType(CustomScrollView), const Offset(0, -400));
      await tester.pumpAndSettle();
    }
    final seen = find.byKey(const Key('file-f35.txt'));
    expect(seen, findsOne);
    final place = tester.getTopLeft(seen);
    await look(c, files: [...many, fileItem('g.txt')], state: '2');
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(seen), place);
  });

  testWidgets('a new date keeps the picture until the next one is ready', (
    tester,
  ) async {
    // A phone cannot set the date of a file it received, so the next scan
    // finds another one and the thumbnail is read again.
    FileInfo photo(int hours) =>
        fileItem('photo.jpg', changedAgo: Duration(hours: hours));
    final c = await show(tester, [photo(1)], grid: true);
    final host = c.host as FakeHost;
    host.thumbs = {'photo.jpg': pixel};
    Future<void> load() async {
      for (var i = 0; i < 4; i++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 20)),
        );
        await tester.pump();
      }
    }

    await look(c, files: [photo(2)], state: '2');
    await tester.pump();
    await load();
    await tester.pumpAndSettle();
    final icon = find.descendant(
      of: item('photo.jpg'),
      matching: find.byKey(const ValueKey('waiting')),
    );
    expect(icon, findsNothing);
    final asked = host.thumbsAsked.length;

    await look(c, files: [photo(3)], state: '3');
    for (var i = 0; i < 6; i++) {
      await tester.pump(const Duration(milliseconds: 16));
      expect(icon, findsNothing);
    }
    await load();
    await tester.pumpAndSettle();
    expect(host.thumbsAsked.length, greaterThan(asked));
    expect(icon, findsNothing);
  });

  testWidgets('under another page it waits, then catches up', (tester) async {
    final c = await show(tester, [a]);
    final nav = tester.state<NavigatorState>(find.byType(Navigator));
    nav.push(MaterialPageRoute<void>(builder: (_) => const Scaffold()));
    await tester.pumpAndSettle();
    await look(c, files: [a, b], state: '2');
    await tester.pumpAndSettle();
    expect(lists(c), isEmpty);
    nav.pop();
    await tester.pumpAndSettle();
    await look(c);
    await tester.pumpAndSettle();
    expect(item('b.txt'), findsOne);
  });
}
