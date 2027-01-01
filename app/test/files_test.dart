// The files list (D24): what it shows, what it asks Rust for, and what it
// hands to the OS, over the fake Rust side and host.

import 'package:flutter/gestures.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/host.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/ui/add_files_sheet.dart';
import 'package:syncmax/src/ui/files_page.dart';
import 'package:syncmax/src/ui/history_page.dart';
import 'package:syncmax/src/ui/home_page.dart';
import 'package:syncmax/src/ui/theme.dart';
import 'package:syncmax/src/ui/thumbs.dart';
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
        .widgetList<Text>(
          find.descendant(
            of: find.byKey(const Key('files-list')),
            matching: find.byType(Text),
          ),
        )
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

  testWidgets('on a phone a subfolder opens as its own page; Back goes up', (
    tester,
  ) async {
    final c = await show(tester, top, phone: true);
    await tester.tap(find.byKey(const Key('file-Reports')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('crumb-')), findsOneWidget);
    await tester.tap(find.byKey(const Key('file-Reports/2026')));
    await tester.pumpAndSettle();
    expect(find.text('budget.xlsx'), findsOneWidget);
    expect(rustCalls(c).last, 'list Camera "Reports/2026" -');
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.text('plan.docx'), findsOneWidget);
  });

  testWidgets('the path above a subfolder jumps up to any folder on it', (
    tester,
  ) async {
    Finder crumb(String dir) => find.byKey(Key('crumb-$dir'));
    Future<void> tap(Finder f) async {
      await tester.tap(f);
      await tester.pumpAndSettle();
    }

    await show(tester, top);
    // Nowhere to go up to.
    expect(crumb(''), findsNothing);
    await tap(find.byKey(const Key('file-Reports')));
    await tap(find.byKey(const Key('file-Reports/2026')));
    expect(
      find.descendant(of: crumb(''), matching: find.text('Documents')),
      findsOne,
    );
    await tap(crumb('Reports'));
    expect(find.text('plan.docx'), findsOne);
    await tap(find.byKey(const Key('file-Reports/2026')));
    await tap(crumb(''));
    expect(find.text('notes.txt'), findsOne);
    expect(crumb(''), findsNothing);
  });

  for (final phone in [false, true]) {
    testWidgets('nothing moves from folder to folder '
        '(${phone ? 'phone' : 'PC'})', (tester) async {
      await show(
        tester,
        top,
        phone: phone,
        size: phone ? const Size(400, 800) : const Size(1280, 900),
      );
      List<Rect> places(String first) => [
        for (final k in ['search', 'sort', 'view'])
          tester.getRect(find.byKey(Key('files-$k'))),
        tester.getRect(find.byKey(Key('file-$first'))).topLeft & Size.zero,
      ];
      final before = places('Photos');
      await tester.tap(find.byKey(const Key('file-Reports')));
      await tester.pumpAndSettle();
      expect(places('Reports/2026'), before);
      await tester.tap(find.byKey(const Key('file-Reports/2026')));
      // Also not for a moment.
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 20));
      if (!phone) {
        expect(
          tester.getRect(find.byKey(const Key('files-search'))),
          before.first,
        );
      }
      await tester.pumpAndSettle();
      expect(places('Reports/2026/budget.xlsx'), before);
    });
  }

  testWidgets('a file opens in its app, and its menu shows it or its history', (
    tester,
  ) async {
    final c = await show(tester, top);
    const loc = r'C:\Users\me\Documents';
    await tester.tap(find.byKey(const Key('file-old-plan.docx')));
    await tester.pump();
    expect(osCalls(c), ['open $loc "old-plan.docx"']);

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
      scrollable: find
          .descendant(
            of: find.byKey(const Key('files-list')),
            matching: find.byType(Scrollable),
          )
          .first,
    );
    await tester.pumpAndSettle();
    expect(rustCalls(c), [
      'list Documents "" -',
      'list Documents "" 2',
      'list Documents "" 4',
    ]);
    expect(find.byType(LinearProgressIndicator), findsNothing);
  });

  testWidgets('a page is not loaded before the scrolling gets near it', (
    tester,
  ) async {
    final files = [for (var i = 0; i < 900; i++) fileItem('r$i.txt')];
    final c = await show(tester, top, pageSize: 100, files: {'': files});
    expect(rustCalls(c), ['list Documents "" -']);
    await tester.drag(
      find.byKey(const Key('files-list')),
      const Offset(0, -20000),
    );
    await tester.pumpAndSettle();
    expect(rustCalls(c), ['list Documents "" -', 'list Documents "" 100']);
  });

  group('order, search and tiles (D39)', () {
    testWidgets('a chosen order lists again and is kept', (tester) async {
      final c = await show(tester, top);
      await tester.tap(find.byKey(const Key('files-sort')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('sort-newest')));
      await tester.pumpAndSettle();
      expect(rustCalls(c).last, 'list Documents "" - newest');
      expect((c.app as FakeApp).saved.filesSort, FileSort.newest);
      // A subfolder opens in the same order.
      await tester.tap(find.byKey(const Key('file-Reports')));
      await tester.pumpAndSettle();
      expect(rustCalls(c).last, 'list Documents "Reports" - newest');
    });

    testWidgets('on a phone the page below follows another order', (
      tester,
    ) async {
      final c = await show(tester, top, phone: true);
      await tester.tap(find.byKey(const Key('file-Reports')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('files-sort')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('sort-type')));
      await tester.pumpAndSettle();
      expect(rustCalls(c), contains('list Camera "" - type'));
    });

    testWidgets('search waits for a pause, then says where files are', (
      tester,
    ) async {
      final c = await show(tester, top);
      rustCalls(c).clear();
      final field = find.byKey(const Key('files-search'));
      await tester.enterText(field, 'bud');
      await tester.pump(const Duration(milliseconds: 100));
      await tester.enterText(field, 'budget ');
      await tester.pumpAndSettle(const Duration(milliseconds: 300));
      expect(rustCalls(c), ['list Documents "" - "budget"']);
      expect(find.text('in Reports/2026'), findsOneWidget);
      expect(find.text('budget-notes.md'), findsOneWidget);
      expect(find.text('notes.txt'), findsNothing);

      await tester.enterText(field, 'zzz');
      await tester.pumpAndSettle(const Duration(milliseconds: 300));
      expect(find.text('No file here matches "zzz".'), findsOneWidget);

      await tester.tap(find.byKey(const Key('search-clear')));
      await tester.pumpAndSettle(const Duration(milliseconds: 300));
      expect(rustCalls(c).last, 'list Documents "" -');
      expect(find.text('notes.txt'), findsOneWidget);
    });

    testWidgets('tiles show thumbnails, and are kept', (tester) async {
      PaintingBinding.instance.imageCache.clear();
      final c = await show(
        tester,
        top,
        phone: true,
        size: const Size(400, 900),
        files: {
          '': [
            fileItem('Photos', dir: true),
            fileItem('beach.jpg', size: 3400000),
            fileItem('clip.mp4', size: 9000000),
            fileItem('plan.pdf', size: 2100),
          ],
        },
      );
      final host = c.host as FakeHost;
      host.thumbs = {'beach.jpg': pixel};
      PaintingBinding.instance.imageCache.clear();
      host.thumbsAsked.clear();
      await tester.tap(find.byKey(const Key('files-view')));
      await tester.pumpAndSettle();
      // Decoding runs outside the test's clock.
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 200)),
      );
      await tester.pumpAndSettle();
      expect((c.app as FakeApp).saved.filesGrid, isTrue);
      // A phone has thumbnails for pictures and videos only.
      expect(
        host.thumbsAsked,
        unorderedEquals(['beach.jpg 400', 'clip.mp4 400 video']),
      );
      final shown = tester
          .widgetList<RawImage>(find.byType(RawImage))
          .where((i) => i.image != null);
      expect(shown, hasLength(1));
      expect(find.text('JPG'), findsNothing);
      expect(find.text('MP4'), findsOneWidget);
      expect(find.text('PDF'), findsOneWidget);
    });

    testWidgets('a long press on a tile opens its menu', (tester) async {
      final c = await show(tester, top);
      await tester.tap(find.byKey(const Key('files-view')));
      await tester.pumpAndSettle();
      await tester.longPress(find.byKey(const Key('file-notes.txt')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('show-notes.txt')));
      await tester.pumpAndSettle();
      expect(osCalls(c).last, startsWith('show '));
      await tester.tap(
        find.byKey(const Key('file-notes.txt')),
        buttons: kSecondaryButton,
      );
      await tester.pumpAndSettle();
      expect(find.text('History'), findsOneWidget);
    });

    test('a kind comes from the extension, in any case', () {
      expect(kindOf('a/b.JPG'), FileKind.photo);
      expect(kindOf('a.b/clip.mp4'), FileKind.video);
      expect(kindOf('a.jpg/README'), FileKind.other);
      expect(kindOf('.gitignore'), FileKind.other);
      expect(extensionOf('x/archive.tar.gz'), 'gz');
    });
  });

  group('Add files (D34)', () {
    testWidgets('picked files are copied into the directory shown', (
      tester,
    ) async {
      final c = await show(tester, top);
      await tester.tap(find.byKey(const Key('file-Reports')));
      await tester.pumpAndSettle();
      (c.host as FakeHost).pickedFiles = const [
        PickedFile(name: 'plan.docx', path: r'C:\Users\me\plan.docx'),
        PickedFile(name: '.DS_Store', path: r'C:\Users\me\.DS_Store'),
      ];
      rustCalls(c).clear();
      await tester.tap(find.byKey(const Key('files-add')));
      await tester.pumpAndSettle();
      expect(osCalls(c), contains('pick files'));
      expect(rustCalls(c).first, 'add Documents "Reports" plan.docx|.DS_Store');
      // The list reloads, so the new files show.
      expect(rustCalls(c), contains('list Documents "Reports" -'));
      expect(
        find.text(
          'Added 2 files. 1 of them matches this folder\'s ignore '
          'patterns and stays on this device.',
        ),
        findsOne,
      );
    });

    testWidgets('cancelling the picker adds nothing', (tester) async {
      final c = await show(tester, top);
      rustCalls(c).clear();
      await tester.tap(find.byKey(const Key('files-add')));
      await tester.pumpAndSettle();
      expect(osCalls(c), ['pick files']);
      expect(rustCalls(c), isEmpty);
      expect(find.byType(SnackBar), findsNothing);
    });

    group('on a phone (D41)', () {
      Future<AppController> phone(
        WidgetTester tester, {
        SyncDirection direction = SyncDirection.twoWay,
      }) async {
        final c = await show(
          tester,
          (c) => FilesPage(
            c: c,
            folder: withSettings(c.folders.first, direction: direction),
          ),
          phone: true,
          size: const Size(400, 800),
        );
        (c.host as FakeHost).pickedFiles = const [
          PickedFile(name: 'IMG_1.jpg', fd: 7),
        ];
        rustCalls(c).clear();
        osCalls(c).clear();
        await tester.tap(find.byKey(const Key('files-add')));
        await tester.pumpAndSettle();
        return c;
      }

      for (final from in PickFrom.values) {
        testWidgets('Add offers ${from.name}', (tester) async {
          final c = await phone(tester);
          expect(osCalls(c), isEmpty);
          await tester.tap(find.byKey(Key('add-from-${from.name}')));
          await tester.pumpAndSettle();
          expect(osCalls(c).first, 'pick ${from.name}');
          expect(rustCalls(c).first, contains('IMG_1.jpg'));
          expect(find.text('Added 1 file.'), findsOne);
        });
      }

      testWidgets('the choices go camera, gallery, files, new folder', (
        tester,
      ) async {
        await phone(tester);
        final names = tester
            .widgetList<ListTile>(
              find.descendant(
                of: find.byType(AddFilesSheet),
                matching: find.byType(ListTile),
              ),
            )
            .map((t) => (t.title! as Text).data);
        expect(names, ['Camera', 'Gallery', 'Files', 'New folder']);
      });

      testWidgets('closing the choices adds nothing', (tester) async {
        final c = await phone(tester);
        await tester.tapAt(const Offset(200, 40));
        await tester.pumpAndSettle();
        expect(find.byKey(const Key('add-from-files')), findsNothing);
        expect(osCalls(c), isEmpty);
        expect(rustCalls(c), isEmpty);
      });

      testWidgets('a Receive only folder says so before a photo is taken', (
        tester,
      ) async {
        final c = await phone(tester, direction: SyncDirection.receiveOnly);
        expect(find.byKey(const Key('add-from-camera')), findsNothing);
        expect(find.textContaining('Receive only on this phone'), findsOne);
        expect(osCalls(c), isEmpty);
      });
    });

    testWidgets('a refusal shows in words', (tester) async {
      final c = await show(tester, top);
      (c.host as FakeHost).pickedFiles = const [
        PickedFile(name: 'a.txt', fd: 7),
      ];
      (c.app as FakeApp).addRefusal =
          'This folder is Receive only on this device.';
      await tester.tap(find.byKey(const Key('files-add')));
      await tester.pumpAndSettle();
      expect(
        find.text('This folder is Receive only on this device.'),
        findsOne,
      );
    });
  });

  test('addedText counts files and the ignored ones', () {
    const a = AddedFile(path: 'a', ignored: false);
    const b = AddedFile(path: 'b', ignored: true);
    expect(addedText([a]), 'Added 1 file.');
    expect(addedText([a, a, a]), 'Added 3 files.');
    expect(
      addedText([a, b, b]),
      'Added 3 files. 2 of them match this folder\'s ignore patterns and '
      'stay on this device.',
    );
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
