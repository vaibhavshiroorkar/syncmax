// Files dragged from Explorer onto the window (D46), over the fake host.

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/host.dart';
import 'package:syncmax/src/ui/files_page.dart';
import 'package:syncmax/src/ui/home_page.dart';
import 'package:syncmax/src/ui/theme.dart';

import 'fakes.dart';

/// A window at 150%, as many laptops have: drags come in physical pixels.
const scale = 1.5;

Future<AppController> pump(
  WidgetTester tester,
  Widget Function(AppController c) page,
) async {
  tester.view.physicalSize = const Size(1280, 900) * scale;
  tester.view.devicePixelRatio = scale;
  addTearDown(tester.view.reset);
  final c = controller(
    phone: false,
    files: {
      '': [fileItem('Photos', dir: true)],
      'Photos': [fileItem('Photos/a.txt')],
    },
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

FakeApp rust(AppController c) => c.app as FakeApp;

Iterable<String> drops(AppController c) =>
    rust(c).calls.where((x) => x.startsWith('drop '));

void drag(AppController c, Offset? at, [List<String>? dropped]) =>
    (c.host as FakeHost).dragging.add(
      DragEvent(at == null ? null : at * scale, dropped: dropped),
    );

/// How much of the "Add to" cover over [area] shows.
double cover(WidgetTester tester, Finder area) => tester
    .widget<AnimatedOpacity>(
      find.descendant(of: area, matching: find.byType(AnimatedOpacity)).last,
    )
    .opacity;

void main() {
  testWidgets('a drop on a folder card goes into that folder only', (
    tester,
  ) async {
    final c = await pump(tester, (c) => HomePage(c: c));
    final [first, second, ...] = c.folders;
    final (a, b) = (
      find.byKey(ValueKey('drop-${first.id}')),
      find.byKey(ValueKey('drop-${second.id}')),
    );
    drag(c, tester.getCenter(b));
    await tester.pumpAndSettle();
    expect((cover(tester, a), cover(tester, b)), (0, 1));

    drag(c, tester.getCenter(b), [r'C:\x\one.txt', r'C:\x\Trip']);
    await tester.pumpAndSettle();
    expect(drops(c), [
      r'drop '
          '${second.id}'
          r' "" C:\x\one.txt|C:\x\Trip',
    ]);
    expect(find.text('Added 2 files to ${second.name}.'), findsOneWidget);
    expect(cover(tester, b), 0);
  });

  testWidgets('dragged past, nothing is added', (tester) async {
    final c = await pump(tester, (c) => HomePage(c: c));
    final area = find.byKey(ValueKey('drop-${c.folders.first.id}'));
    drag(c, tester.getCenter(area));
    drag(c, null);
    await tester.pumpAndSettle();
    expect(cover(tester, area), 0);
    // Beside the cards.
    drag(c, const Offset(3, 3), [r'C:\x\one.txt']);
    await tester.pumpAndSettle();
    expect(drops(c), isEmpty);
  });

  testWidgets('of several open pages only the top one takes the drop', (
    tester,
  ) async {
    final c = await pump(
      tester,
      (c) => FilesPage(c: c, folder: c.folders.first),
    );
    await tester.tap(find.byKey(const Key('file-Photos')));
    await tester.pumpAndSettle();
    drag(c, const Offset(640, 450), [r'C:\x\one.txt']);
    await tester.pumpAndSettle();
    expect(drops(c), [
      'drop ${c.folders.first.id} "Photos" '
          r'C:\x\one.txt',
    ]);
    expect(find.text('Added 1 file to Photos.'), findsOneWidget);
  });

  testWidgets('a long copy says so, and a refusal says why', (tester) async {
    final c = await pump(
      tester,
      (c) => FilesPage(c: c, folder: c.folders.first),
    );
    final hold = Completer<void>();
    rust(c)
      ..addHold = hold.future
      ..addRefusal = 'This folder is Receive only on this device';
    drag(c, const Offset(640, 450), [r'C:\x\one.txt']);
    await tester.pump();
    expect(find.text('Adding to ${c.folders.first.name} ...'), findsOneWidget);
    expect(cover(tester, find.byType(FilesPage)), 1);
    // A second drop meanwhile is not taken.
    drag(c, const Offset(640, 450), [r'C:\x\two.txt']);
    hold.complete();
    await tester.pumpAndSettle();
    expect(drops(c), hasLength(1));
    expect(find.textContaining('Receive only on this device'), findsOneWidget);
    expect(cover(tester, find.byType(FilesPage)), 0);
  });

  test('the window\'s messages become drags', () async {
    TestWidgetsFlutterBinding.ensureInitialized();
    final got = <(Offset?, List<String>?)>[];
    DesktopHost().drags.listen((e) => got.add((e.at, e.dropped)));
    Future<void> send(String method, List<String> paths) =>
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
            .handlePlatformMessage(
              'dev.syncmax/drop',
              const StandardMethodCodec().encodeMethodCall(
                MethodCall(method, {'x': 3.0, 'y': 4.0, 'paths': paths}),
              ),
              (_) {},
            );
    await send('over', []);
    await send('drop', [r'C:\caf\u00e9.txt']);
    await send('leave', []);
    expect(got[0], (const Offset(3, 4), null));
    expect(got[1].$2, [r'C:\caf\u00e9.txt']);
    expect(got[2], (null, null));
  });
}
