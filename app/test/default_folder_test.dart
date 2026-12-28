// The default folder (D26): a PC adds `Documents/Syncmax/<name>` and keeps a
// shared folder there; a phone opens the picker. Over the fake Rust side.

import 'package:flutter_rust_bridge/flutter_rust_bridge.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/ui/home_page.dart';
import 'package:syncmax/src/ui/pair_join_page.dart';
import 'package:syncmax/src/ui/theme.dart';

import 'fakes.dart';

const parent = r'C:\Users\me\Documents\Syncmax';

Future<AppController> pump(
  WidgetTester tester,
  Widget Function(AppController c) page, {
  bool phone = false,
  DefaultParent? at,
}) async {
  tester.view.physicalSize = phone
      ? const Size(390, 844)
      : const Size(1280, 900);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final c = controller(phone: phone);
  if (at != null) host(c).parent = at;
  await tester.pumpWidget(
    MaterialApp(
      theme: maxTheme(
        Brightness.light,
        platform: phone ? TargetPlatform.android : TargetPlatform.windows,
      ),
      home: page(c),
    ),
  );
  await tester.pumpAndSettle();
  return c;
}

FakeApp rust(AppController c) => c.app as FakeApp;
FakeHost host(AppController c) => c.host as FakeHost;

Future<void> tapKey(WidgetTester tester, String key) async {
  await tester.tap(find.byKey(Key(key)));
  await tester.pumpAndSettle();
}

String textOf(WidgetTester tester, String key) =>
    tester.widget<Text>(find.byKey(Key(key))).data!;

void main() {
  testWidgets('a folder the phone cannot add says why in plain words', (
    tester,
  ) async {
    final c = await pump(tester, (c) => HomePage(c: c), phone: true);
    host(c).picked = 'content://documents/tree/primary%3ANotes';
    const why = 'This folder already syncs here, as "Notes".';
    rust(c).addFails = AnyhowException(why);
    await tapKey(tester, 'add-folder');
    expect(find.text(why), findsOneWidget);
  });

  group('Add folder on a PC', () {
    testWidgets('names the folder and adds it under Documents/Syncmax', (
      tester,
    ) async {
      final c = await pump(tester, (c) => HomePage(c: c));
      await tapKey(tester, 'add-folder');
      expect(textOf(tester, 'new-folder-path'), 'It goes in $parent');
      // Nothing to add until it has a name.
      final add = find.byKey(const Key('create-folder'));
      expect(tester.widget<FilledButton>(add).onPressed, isNull);

      await tester.enterText(find.byKey(const Key('new-folder-name')), 'Notes');
      await tester.pump();
      expect(
        textOf(tester, 'new-folder-path'),
        'It goes in $parent\\Notes, made if missing',
      );
      await tapKey(tester, 'create-folder');
      expect(rust(c).calls, ['add in $parent "Notes"']);
      expect(find.byKey(const Key('new-folder-name')), findsNothing);
      expect(find.text('Syncing Notes'), findsOneWidget);
      expect(c.folders.last.location, '$parent\\Notes');
    });

    testWidgets('Choose another folder opens the picker', (tester) async {
      final c = await pump(tester, (c) => HomePage(c: c));
      host(c).picked = r'D:\Work';
      await tapKey(tester, 'add-folder');
      await tapKey(tester, 'choose-folder');
      expect(host(c).calls, ['pick']);
      expect(rust(c).calls, [r'add D:\Work']);
      expect(find.text('Syncing Work'), findsOneWidget);
    });

    testWidgets('a cancelled picker keeps the sheet open', (tester) async {
      final c = await pump(tester, (c) => HomePage(c: c));
      await tapKey(tester, 'add-folder');
      await tapKey(tester, 'choose-folder');
      expect(host(c).calls, ['pick']);
      expect(rust(c).calls, isEmpty);
      expect(find.byKey(const Key('new-folder-name')), findsOneWidget);
    });

    testWidgets('a refused name shows why and keeps the sheet', (tester) async {
      final c = await pump(tester, (c) => HomePage(c: c));
      rust(c).addFails = Exception('"a:b" cannot be a folder name');
      await tapKey(tester, 'add-folder');
      await tester.enterText(find.byKey(const Key('new-folder-name')), 'a:b');
      await tester.pump();
      await tapKey(tester, 'create-folder');
      expect(find.byKey(const Key('add-folder-error')), findsOneWidget);
      expect(find.byKey(const Key('new-folder-name')), findsOneWidget);
    });

    testWidgets('Documents in OneDrive: the note says why it is elsewhere', (
      tester,
    ) async {
      const note =
          r'Documents is in OneDrive, so new folders go in C:\Users\me\Syncmax: '
          'two sync tools on the same files fight over them.';
      await pump(
        tester,
        (c) => HomePage(c: c),
        at: const DefaultParent(path: r'C:\Users\me\Syncmax', note: note),
      );
      await tapKey(tester, 'add-folder');
      expect(
        textOf(tester, 'new-folder-path'),
        r'It goes in C:\Users\me\Syncmax',
      );
      expect(textOf(tester, 'parent-note'), note);
    });
  });

  testWidgets('a phone opens the picker straight away', (tester) async {
    final c = await pump(tester, (c) => HomePage(c: c), phone: true);
    await tapKey(tester, 'add-folder');
    expect(host(c).calls, ['pick']);
    expect(find.byKey(const Key('new-folder-name')), findsNothing);
  });

  group('A shared folder', () {
    test('goes under the default parent on a PC', () async {
      final c = controller(phone: false);
      final r = await joinWith(c, 'code', gives: true);
      expect(r!.folderName, 'Notes');
      expect(rust(c).calls, ['take into $parent']);
      expect(host(c).calls, isEmpty);
    });

    test('goes to the chosen folder when there is one', () async {
      final c = controller(phone: false);
      await joinWith(c, 'code', gives: true, location: r'D:\Work');
      expect(rust(c).calls, [r'take D:\Work']);
    });

    test('goes where the phone user picks; cancel stops it', () async {
      final c = controller(phone: true);
      expect(await joinWith(c, 'code', gives: true), isNull);
      expect(rust(c).calls, isEmpty);
      host(c).picked = 'content://tree/primary%3ADocuments%2FSyncmax%2FNotes';
      await joinWith(c, 'code', gives: true);
      expect(rust(c).calls.single, startsWith('take content://'));
    });

    testWidgets('the PC join page says where, and can change it', (
      tester,
    ) async {
      final c = await pump(tester, (c) => PairJoinPage(c: c, android: false));
      expect(
        textOf(tester, 'join-where'),
        'In $parent, in a new folder with its name',
      );
      host(c).picked = r'D:\Work';
      await tapKey(tester, 'join-choose-folder');
      expect(textOf(tester, 'join-where'), r'In D:\Work');
    });

    testWidgets('the phone join page has no where row', (tester) async {
      await pump(tester, (c) => PairJoinPage(c: c, android: true), phone: true);
      expect(find.byKey(const Key('join-where')), findsNothing);
    });
  });
}
