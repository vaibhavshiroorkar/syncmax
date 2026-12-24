import 'package:flutter_test/flutter_test.dart';
import 'package:syncmax/main.dart' as app;

void main() {
  // 0.2.8 shipped with an older Rust core and stayed on its logo, with the
  // reason only in the log. Unit tests have no Rust library, so the core
  // cannot load here either.
  testWidgets('a core that cannot load says so on screen', (tester) async {
    await tester.runAsync(app.main);
    await tester.pump();
    expect(find.textContaining('Syncmax cannot start.'), findsOneWidget);
  });
}
