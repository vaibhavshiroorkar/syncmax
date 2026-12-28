// Share to Syncmax (D35): a share opens Save to Syncmax, a folder choice
// copies the files in, and Back drops the share. Over the fake Rust side
// and host, through the app's root so the start-up check runs too.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/main.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/ui/home_page.dart';
import 'package:syncmax/src/ui/share_page.dart';
import 'package:syncmax/src/ui/theme.dart';

import 'fakes.dart';

const photos = [
  PickedFile(name: 'IMG_0001.jpg', fd: 41),
  PickedFile(name: 'IMG_0002.jpg', fd: 42),
];

Future<AppController> app(
  WidgetTester tester, {
  List<PickedFile> shared = const [],
  bool phone = true,
  void Function(AppController c)? before,
}) async {
  tester.view.physicalSize = const Size(390, 844);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final c = controller(phone: phone);
  (c.host as FakeHost).shared = shared;
  before?.call(c);
  await tester.pumpWidget(
    SyncmaxUi(
      c: c,
      suggestedName: 'Pixel 8',
      navigator: GlobalKey<NavigatorState>(),
    ),
  );
  await tester.pumpAndSettle();
  return c;
}

/// Save to Syncmax on its own, for one shared file.
Future<void> page(WidgetTester tester, AppController c) async {
  tester.view.physicalSize = const Size(390, 844);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: maxTheme(Brightness.light, platform: TargetPlatform.android),
      home: SharePage(c: c, names: const ['a.jpg']),
    ),
  );
}

FakeHost host(AppController c) => c.host as FakeHost;
FakeApp rust(AppController c) => c.app as FakeApp;

void oneFolder(AppController c) => c.folders = [c.folders.first];

void main() {
  testWidgets('a share at start asks for a folder and copies the files in', (
    tester,
  ) async {
    final c = await app(tester, shared: photos);
    expect(find.byType(SharePage), findsOne);
    expect(find.text('2 files'), findsOne);
    expect(find.text('IMG_0002.jpg'), findsOne);

    await tester.tap(find.byKey(const Key('share-to-Camera')));
    await tester.pumpAndSettle();
    expect(host(c).calls, contains('take shared'));
    expect(rust(c).calls, contains('add Camera "" IMG_0001.jpg|IMG_0002.jpg'));
    expect(find.byType(SharePage), findsNothing);
    expect(find.text('Added 2 files to Camera.'), findsOne);
    expect(host(c).calls, isNot(contains('drop shared')));
  });

  testWidgets('a share while open shows the page; Back drops it', (
    tester,
  ) async {
    final c = await app(tester);
    expect(find.byType(SharePage), findsNothing);
    host(c).shared = photos;
    host(c).onShare!();
    await tester.pumpAndSettle();
    expect(find.byType(SharePage), findsOne);

    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.byType(SharePage), findsNothing);
    expect(host(c).calls, contains('drop shared'));
    expect(rust(c).calls.where((x) => x.startsWith('add ')), isEmpty);
  });

  testWidgets('a Receive only folder cannot take the files', (tester) async {
    final c = controller(phone: true);
    c.folders = [
      withSettings(c.folders.first, direction: SyncDirection.receiveOnly),
      ...c.folders.skip(1),
    ];
    await page(tester, c);
    final row = tester.widget<ListTile>(
      find.byKey(const Key('share-to-Camera')),
    );
    expect(row.enabled, isFalse);
    expect(
      find.text('Receive only on this phone, so files added here are not sent'),
      findsOne,
    );
  });

  testWidgets('with no folder it says to add one first', (tester) async {
    await page(tester, controller(phone: true)..folders = []);
    expect(
      find.text('Add a folder in Syncmax first, then share the files again.'),
      findsOne,
    );
  });

  testWidgets('with one folder a share saves without asking', (tester) async {
    final c = await app(tester, shared: photos, before: oneFolder);
    expect(rust(c).calls.where((x) => x.startsWith('add ')), [
      'add Camera "" IMG_0001.jpg|IMG_0002.jpg',
    ]);
    expect(find.byType(SharePage), findsNothing);
    expect(find.text('Added 2 files to Camera.'), findsOne);
  });

  testWidgets('a long save without asking says so meanwhile', (tester) async {
    final hold = Completer<void>();
    final c = await app(tester, before: oneFolder);
    rust(c).addHold = hold.future;
    host(c).shared = photos;
    host(c).onShare!();
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pump(const Duration(milliseconds: 500));
    expect(find.text('Saving 2 files to Camera ...'), findsOne);
    expect(find.byType(SharePage), findsNothing);
    hold.complete();
    await tester.pumpAndSettle();
    expect(find.text('Saving 2 files to Camera ...'), findsNothing);
    expect(find.text('Added 2 files to Camera.'), findsOne);
  });

  testWidgets('one folder that only receives saves nothing by itself', (
    tester,
  ) async {
    final c = await app(
      tester,
      shared: photos,
      before: (c) => c.folders = [
        withSettings(c.folders.first, direction: SyncDirection.receiveOnly),
      ],
    );
    expect(find.byType(SharePage), findsOne);
    expect(host(c).calls, isNot(contains('take shared')));
  });

  testWidgets('a save without asking that fails stays open and says why', (
    tester,
  ) async {
    await app(
      tester,
      shared: photos,
      before: (c) {
        oneFolder(c);
        rust(c).addRefusal = 'The disk is full.';
      },
    );
    expect(find.byType(SharePage), findsOne);
    expect(find.byKey(const Key('share-error')), findsOne);
    expect(find.textContaining('The disk is full.'), findsOne);
  });

  testWidgets('Back during a save closes only the share page', (tester) async {
    final hold = Completer<void>();
    final c = await app(tester);
    rust(c).addHold = hold.future;
    host(c).shared = photos;
    host(c).onShare!();
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('share-to-Camera')));
    await tester.pump();
    await tester.pageBack();
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    hold.complete();
    await tester.pumpAndSettle();
    expect(find.byType(SharePage), findsNothing);
    expect(find.byType(HomePage), findsOne);
    expect(find.text('Added 2 files to Camera.'), findsOne);
  });

  testWidgets('a long share lists five names and a count', (tester) async {
    await app(
      tester,
      shared: [for (var i = 1; i <= 7; i++) PickedFile(name: 'f$i.txt', fd: i)],
    );
    expect(find.text('7 files'), findsOne);
    expect(find.text('f5.txt'), findsOne);
    expect(find.text('f6.txt'), findsNothing);
    expect(find.text('and 2 more'), findsOne);
  });

  testWidgets('a PC never looks for shares', (tester) async {
    final c = await app(tester, shared: photos, phone: false);
    expect(find.byType(SharePage), findsNothing);
    expect(host(c).onShare, isNull);
  });
}
