// While nothing changes the app looks once a second but draws nothing
// again (D50).

import 'package:flutter_test/flutter_test.dart';
import 'package:syncmax/src/rust/api/app.dart';

import 'fakes.dart';

void main() {
  testWidgets('a look that finds nothing new redraws nothing', (tester) async {
    final c = controller(phone: false);
    final rust = c.app as FakeApp;
    await c.start();
    var redraws = 0;
    c.addListener(() => redraws++);
    await tester.pump(const Duration(seconds: 5));
    expect(redraws, 0);

    rust.shown = [
      withSettings(c.folders.first, state: 'new'),
      ...c.folders.skip(1),
    ];
    await tester.pump(const Duration(seconds: 1));
    await tester.pump();
    expect(redraws, 1);
    expect(c.folders.first.state, 'new');

    rust.shown = <FolderInfo>[];
    await tester.pump(const Duration(seconds: 1));
    await tester.pump();
    expect(redraws, 2);

    // An action of the user always draws: it may have changed anything.
    await c.refresh();
    expect(redraws, 3);
    await c.stop();
  });
}
