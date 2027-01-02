// The viewer (D40): which files open in the app, photos with swipe and
// zoom, text in its encodings, and Markdown.

import 'dart:async';
import 'dart:convert';

import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/ui/files_page.dart';
import 'package:syncmax/src/ui/markdown_view.dart';
import 'package:syncmax/src/ui/theme.dart';
import 'package:syncmax/src/ui/thumbs.dart';
import 'package:syncmax/src/ui/viewer.dart';
import 'package:syncmax/src/words.dart';

import 'fakes.dart';

/// A JPEG of 40 x 20 pixels that its EXIF data turns on its side, as phones
/// save a photo held upright.
final _turned = base64Decode(
  '/9j/4QAiRXhpZgAASUkqAAgAAAABABIBAwABAAAABgAAAAAAAAD/4AAQSkZJRgABAQEAYABg'
  'AAD/2wBDAAMCAgMCAgMDAwMEAwMEBQgFBQQEBQoHBwYIDAoMDAsKCwsNDhIQDQ4RDgsLEBYQ'
  'ERMUFRUVDA8XGBYUGBIUFRT/2wBDAQMEBAUEBQkFBQkUDQsNFBQUFBQUFBQUFBQUFBQUFBQU'
  'FBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBT/wAARCAAUACgDASIAAhEBAxEB/8QA'
  'HwAAAQUBAQEBAQEAAAAAAAAAAAECAwQFBgcICQoL/8QAtRAAAgEDAwIEAwUFBAQAAAF9AQID'
  'AAQRBRIhMUEGE1FhByJxFDKBkaEII0KxwRVS0fAkM2JyggkKFhcYGRolJicoKSo0NTY3ODk6'
  'Q0RFRkdISUpTVFVWV1hZWmNkZWZnaGlqc3R1dnd4eXqDhIWGh4iJipKTlJWWl5iZmqKjpKWm'
  'p6ipqrKztLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uHi4+Tl5ufo6erx8vP09fb3+Pn6/8QA'
  'HwEAAwEBAQEBAQEBAQAAAAAAAAECAwQFBgcICQoL/8QAtREAAgECBAQDBAcFBAQAAQJ3AAEC'
  'AxEEBSExBhJBUQdhcRMiMoEIFEKRobHBCSMzUvAVYnLRChYkNOEl8RcYGRomJygpKjU2Nzg5'
  'OkNERUZHSElKU1RVVldYWVpjZGVmZ2hpanN0dXZ3eHl6goOEhYaHiImKkpOUlZaXmJmaoqOk'
  'paanqKmqsrO0tba3uLm6wsPExcbHyMnK0tPU1dbX2Nna4uPk5ebn6Onq8vP09fb3+Pn6/9oA'
  'DAMBAAIRAxEAPwD8qqKKKACiiigAooooAKKKKACiiigAooooA//Z',
);

Uint8List _bytes(String s) => utf8.encode(s);

Future<AppController> show(
  WidgetTester tester,
  List<FileInfo> files, {
  Map<String, Uint8List> contents = const {},
  bool phone = false,
  int? pageSize,
  Completer<void>? gate,
}) async {
  PaintingBinding.instance.imageCache.clear();
  tester.view.physicalSize = Size(phone ? 400 : 1000, 800);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final c = controller(phone: phone, files: {'': files}, pageSize: pageSize);
  (c.app as FakeApp)
    ..contents = contents
    ..morePages = gate;
  await tester.pumpWidget(
    MaterialApp(
      theme: maxTheme(Brightness.light),
      home: FilesPage(c: c, folder: c.folders.first),
    ),
  );
  // Its loading bar never settles.
  gate == null ? await tester.pumpAndSettle() : await tester.pump();
  await tester.pump();
  return c;
}

/// Decoding runs outside the test's clock.
Future<void> settle(WidgetTester tester) async {
  for (var i = 0; i < 3; i++) {
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 60)),
    );
    await tester.pump(const Duration(milliseconds: 400));
  }
  await tester.pumpAndSettle();
}

Future<void> open(WidgetTester tester, String path) async {
  await tester.tap(find.byKey(Key('file-$path')));
  await settle(tester);
}

List<String> reads(AppController c) => [
  for (final x in (c.app as FakeApp).calls)
    if (x.startsWith('read')) x,
];

void main() {
  test('photos, text and Markdown open here, the rest elsewhere', () {
    expect(viewOf('a/Beach.JPG'), FileView.photo);
    expect(viewOf('a.heic'), FileView.photo);
    expect(viewOf('logo.svg'), isNull);
    expect(viewOf('notes.md'), FileView.markdown);
    expect(viewOf('run.bat'), FileView.text);
    for (final other in ['a.mp4', 'a.pdf', 'a.html', 'a.csv', 'README']) {
      expect(viewOf(other), isNull, reason: other);
    }
  });

  testWidgets('a text file has details too, without pixels', (tester) async {
    final c = await show(
      tester,
      [fileItem('notes.txt', madeOn: null, size: 2)],
      contents: {'notes.txt': _bytes('hi')},
    );
    await open(tester, 'notes.txt');
    await tester.tap(find.byKey(const Key('viewer-details')));
    await settle(tester);
    expect(find.text(c.folders.first.name), findsOneWidget);
    expect(find.text('TXT document'), findsOneWidget);
    expect(find.text('2 bytes'), findsOneWidget);
    expect(find.text('This device'), findsOneWidget);
    expect(find.byKey(const Key('detail-pixels')), findsNothing);
  });

  test('words of the details', () {
    expect(pixelsText(4000, 3000), '4000 x 3000 (12 megapixels)');
    expect(pixelsText(1600, 1200), '1600 x 1200 (1.9 megapixels)');
    expect(exactSizeText(1023), '1023 bytes');
    expect(typeText('a/README'), 'File');
    expect(typeText('main.rs'), 'RS file');
  });

  group('photos', () {
    final four = [
      fileItem('a.jpg'),
      fileItem('b.mp4'),
      fileItem('c.jpg'),
      fileItem('d.txt'),
      fileItem('e.jpg'),
    ];
    final pictures = {'a.jpg': pixel, 'c.jpg': pixel, 'e.jpg': pixel};

    testWidgets('swiping goes through the photos only', (tester) async {
      final c = await show(tester, four, contents: pictures, phone: true);
      await open(tester, 'a.jpg');
      expect(find.text('a.jpg'), findsOneWidget);
      expect(reads(c), ['read "a.jpg"', 'read "c.jpg"']);
      await tester.fling(
        find.byKey(const Key('photos')),
        const Offset(-300, 0),
        1000,
      );
      await settle(tester);
      expect(find.text('c.jpg'), findsOneWidget);
      expect(find.text('a.jpg'), findsNothing);
    });

    // Seen on the emulator (2026-12-26): one long first move is enough for
    // the zoom view to take the gesture away from the pages.
    testWidgets('a flick in one move turns the page', (tester) async {
      await show(tester, four, contents: pictures, phone: true);
      await open(tester, 'a.jpg');
      Future<void> flick(double dx) async {
        final g = await tester.startGesture(const Offset(200, 400));
        await tester.pump(const Duration(milliseconds: 16));
        await g.moveBy(Offset(dx, 0));
        await tester.pump(const Duration(milliseconds: 16));
        await g.up();
        await settle(tester);
      }

      await flick(-150);
      expect(find.text('c.jpg'), findsOneWidget);
      await flick(150);
      expect(find.text('a.jpg'), findsOneWidget);
      await flick(-40);
      expect(find.text('a.jpg'), findsOneWidget);
    });

    testWidgets('swiping loads the rest of the list', (tester) async {
      final c = await show(
        tester,
        [
          fileItem('a.jpg'),
          for (var i = 0; i < 40; i++) fileItem('b$i.mp4'),
          fileItem('z.jpg'),
        ],
        contents: {'a.jpg': pixel, 'z.jpg': pixel},
        pageSize: 20,
      );
      await open(tester, 'a.jpg');
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await settle(tester);
      expect(find.text('z.jpg'), findsOneWidget);
      expect(reads(c), ['read "a.jpg"', 'read "z.jpg"']);
      expect(find.byKey(const Key('photo-next')), findsNothing);
      await tester.tap(find.byKey(const Key('photo-previous')));
      await settle(tester);
      expect(find.text('a.jpg'), findsOneWidget);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await settle(tester);
      expect(find.byKey(const Key('files-search')), findsOneWidget);
    });

    testWidgets('photos listed behind the open one are not skipped', (
      tester,
    ) async {
      final names = ['a.jpg', 'b.jpg', 'c.jpg', 'd.jpg', 'e.jpg'];
      final gate = Completer<void>();
      final c = await show(
        tester,
        [for (final n in names) fileItem(n)],
        contents: {for (final n in names) n: pixel},
        pageSize: 4,
        gate: gate,
      );
      await tester.tap(find.byKey(const Key('file-a.jpg')));
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      gate.complete();
      await settle(tester);
      for (var i = 0; i < 4; i++) {
        await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
        await settle(tester);
      }
      expect(find.text('e.jpg'), findsOneWidget);
      expect(reads(c), hasLength(5));
    });

    testWidgets('a double tap zooms in, and a drag then stays on the photo', (
      tester,
    ) async {
      await show(tester, four, contents: pictures, phone: true);
      await open(tester, 'a.jpg');
      final photos = find.byKey(const Key('photos'));
      double scale() => tester
          .widget<InteractiveViewer>(find.byType(InteractiveViewer).first)
          .transformationController!
          .value
          .getMaxScaleOnAxis();
      Future<void> doubleTap() async {
        await tester.tapAt(const Offset(200, 400));
        await tester.pump(const Duration(milliseconds: 80));
        await tester.tapAt(const Offset(200, 400));
        await settle(tester);
      }

      await doubleTap();
      expect(scale(), closeTo(2.5, 0.01));
      await tester.fling(photos, const Offset(-300, 0), 1000);
      await settle(tester);
      expect(find.text('a.jpg'), findsOneWidget);
      await doubleTap();
      expect(scale(), closeTo(1, 0.01));
      await tester.fling(photos, const Offset(-300, 0), 1000);
      await settle(tester);
      expect(find.text('c.jpg'), findsOneWidget);
    });

    testWidgets('the mouse wheel zooms and does not turn the page', (
      tester,
    ) async {
      await show(tester, four, contents: pictures);
      await open(tester, 'a.jpg');
      const middle = Offset(500, 400);
      final mouse = TestPointer(1, PointerDeviceKind.mouse)..hover(middle);
      for (var i = 0; i < 3; i++) {
        await tester.sendEventToBinding(mouse.scroll(const Offset(0, -100)));
      }
      await settle(tester);
      final view = tester.widget<InteractiveViewer>(
        find.byType(InteractiveViewer).first,
      );
      final scale = view.transformationController!.value.getMaxScaleOnAxis();
      expect(scale, greaterThan(1.5));
      expect(find.text('a.jpg'), findsOneWidget);
    });

    testWidgets('a pinch zooms and does not turn the page', (tester) async {
      await show(tester, four, contents: pictures, phone: true);
      await open(tester, 'a.jpg');
      final one = await tester.startGesture(const Offset(180, 400));
      final two = await tester.startGesture(const Offset(220, 400));
      for (var i = 0; i < 10; i++) {
        await one.moveBy(const Offset(-10, 0));
        await two.moveBy(const Offset(10, 0));
        await tester.pump(const Duration(milliseconds: 16));
      }
      await one.up();
      await two.up();
      await settle(tester);
      expect(find.text('a.jpg'), findsOneWidget);
      final v = tester.widget<InteractiveViewer>(
        find.byType(InteractiveViewer).first,
      );
      expect(
        v.transformationController!.value.getMaxScaleOnAxis(),
        greaterThan(1.5),
      );
    });

    testWidgets('details tell what is known, and the pixels as shown', (
      tester,
    ) async {
      final photo = fileItem('a.jpg', size: 2000000);
      await show(tester, [photo], contents: {'a.jpg': _turned}, phone: true);
      await open(tester, 'a.jpg');
      await tester.tap(find.byKey(const Key('viewer-details')));
      await tester.pump();
      final line = find.byKey(const Key('detail-pixels'));
      await tester.pump(const Duration(seconds: 1));
      final top = tester.getTopLeft(find.byKey(const Key('detail-changed')));
      await settle(tester);
      String detail(String name) =>
          tester.widget<Text>(find.byKey(Key('detail-$name'))).data!;
      expect(line, findsOneWidget);
      expect(detail('pixels'), '20 x 40');
      // Nothing moved when the pixels came.
      expect(tester.getTopLeft(find.byKey(const Key('detail-changed'))), top);
      expect(detail('name'), 'a.jpg');
      expect(detail('type'), 'JPG photo');
      expect(detail('size'), '1.9 MB (2,000,000 bytes)');
      expect(detail('changed on'), 'Pixel 8');
      expect(detail('changed'), dateText(photo.modifiedMs));
    });

    testWidgets('a photo Flutter cannot read has unknown pixels', (
      tester,
    ) async {
      await show(
        tester,
        [fileItem('a.heic')],
        contents: {'a.heic': _bytes('x')},
      );
      await open(tester, 'a.heic');
      await tester.tap(find.byKey(const Key('viewer-details')));
      await settle(tester);
      expect(find.text('Unknown'), findsOneWidget);
    });

    testWidgets('a tap hides the bar; share and open leave the app', (
      tester,
    ) async {
      final c = await show(tester, four, contents: pictures, phone: true);
      await open(tester, 'a.jpg');
      await tester.tap(find.byKey(const Key('viewer-share')));
      await tester.tap(find.byKey(const Key('viewer-open')));
      await settle(tester);
      final os = (c.host as FakeHost).calls;
      expect(os[os.length - 2], endsWith('"a.jpg"'));
      expect(os[os.length - 2], startsWith('share '));
      expect(os.last, startsWith('open '));
      await tester.tapAt(const Offset(200, 500));
      await settle(tester);
      expect(find.text('a.jpg'), findsNothing);
      await tester.tapAt(const Offset(200, 500));
      await settle(tester);
      expect(find.text('a.jpg'), findsOneWidget);
    });

    testWidgets('one Flutter cannot decode comes from the OS, or says so', (
      tester,
    ) async {
      final c = await show(
        tester,
        [fileItem('a.heic'), fileItem('b.heic')],
        contents: {'a.heic': _bytes('heic'), 'b.heic': _bytes('heic')},
      );
      final host = c.host as FakeHost;
      host.thumbs = {'a.heic': pixel};
      await open(tester, 'a.heic');
      expect(host.thumbsAsked, contains('a.heic 2048'));
      expect(find.byKey(const Key('photo-error')), findsNothing);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await settle(tester);
      expect(find.textContaining('cannot show this photo'), findsOneWidget);
    });
  });

  group('text', () {
    String? read(List<int> b, {bool cut = false}) =>
        textOf(FileBytes(bytes: Uint8List.fromList(b), cut: cut));

    test('every common encoding, and no binary', () {
      expect(read(utf8.encode('caf\u00e9\r\nb')), 'caf\u00e9\nb');
      expect(read([0xef, 0xbb, 0xbf, 0x61]), 'a');
      expect(read([0xff, 0xfe, 0x61, 0, 0xe9, 0]), 'a\u00e9');
      expect(read([0xfe, 0xff, 0, 0x61]), 'a');
      expect(read([0x63, 0xe9]), 'c\u00e9');
      expect(read([0x61, 0, 0x62]), isNull);
      // A cut in the middle of a character loses only its line.
      expect(read([...utf8.encode('one\ntwo '), 0xc3], cut: true), 'one');
    });

    testWidgets('a long file shows its start and says so', (tester) async {
      final c = await show(
        tester,
        [fileItem('big.log')],
        contents: {'big.log': _bytes('line of a log\n' * 30000)},
      );
      await open(tester, 'big.log');
      expect(find.textContaining('the start of a long file'), findsOneWidget);
      expect(reads(c), ['read "big.log"']);
    });

    testWidgets('empty, binary and missing files say so', (tester) async {
      await show(
        tester,
        [fileItem('empty.txt'), fileItem('gone.txt'), fileItem('odd.txt')],
        contents: {'empty.txt': _bytes(''), 'odd.txt': _bytes('a\u0000b')},
      );
      for (final (path, says) in [
        ('empty.txt', 'This file is empty.'),
        ('odd.txt', 'does not look like text'),
        ('gone.txt', 'gone.txt is gone'),
      ]) {
        await open(tester, path);
        expect(find.textContaining(says), findsOneWidget);
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        Navigator.of(tester.element(find.byType(TextPage))).pop();
        await settle(tester);
      }
    });
  });

  group('Markdown', () {
    Finder rich(String text) => find.byWidgetPredicate(
      (w) => w is SelectableText && w.textSpan?.toPlainText() == text,
    );

    testWidgets('blocks, lists, tables and code', (tester) async {
      await show(
        tester,
        [fileItem('n.md')],
        contents: {
          'n.md': _bytes(
            '---\ntags: a\n---\n# Trip & more\n\nSome **bold** and `code`.\n\n'
            '- one\n  - deep\n- [x] done\n- [ ] open\n\n3. three\n4. four\n\n'
            '| A | B |\n|---|---|\n| 1 | 2 |\n\n> said\n\n'
            '```\nlet x = 1 < 2;\n```\n\n![sea](https://x.test/a.png)\n',
          ),
        },
      );
      await open(tester, 'n.md');
      expect(find.text('tags: a'), findsOneWidget);
      for (final t in [
        'Trip & more', 'Some bold and code.', 'one', 'deep', 'three', //
        'A', '2', 'said', '[picture: sea]',
      ]) {
        expect(rich(t), findsOneWidget, reason: t);
      }
      expect(find.bySemanticsLabel('Done'), findsOneWidget);
      expect(find.text('3.'), findsOneWidget);
      expect(find.text('4.'), findsOneWidget);
      expect(find.text('let x = 1 < 2;'), findsOneWidget);
      expect(find.byType(Image), findsNothing);
    });

    testWidgets('a web link opens, a file link does not', (tester) async {
      final c = await show(
        tester,
        [fileItem('n.md')],
        contents: {
          'n.md': _bytes('[web](https://x.test/)\n\n[run](file:///c:/a.exe)\n'),
        },
      );
      await open(tester, 'n.md');
      final before = (c.host as FakeHost).calls.length;
      await tester.tapAt(tester.getTopLeft(rich('run')) + const Offset(8, 8));
      await settle(tester);
      expect((c.host as FakeHost).calls, hasLength(before));
      await tester.tapAt(tester.getTopLeft(rich('web')) + const Offset(8, 8));
      await settle(tester);
      expect((c.host as FakeHost).calls.last, 'link https://x.test/');
      expect(isWebLink('javascript:alert(1)'), isFalse);
    });
  });
}
