// The SPIKE_RESULT lines are the output of this spike, so print is intended.
// ignore_for_file: avoid_print

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:frb_hello/main.dart';
import 'package:frb_hello/src/rust/api/simple.dart';
import 'package:frb_hello/src/rust/frb_generated.dart';
import 'package:integration_test/integration_test.dart';

// Spike M1 (d). Each test prints one SPIKE_RESULT line; the results file in
// lab/results/ copies them from the test log.
void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(() async => await RustLib.init());

  testWidgets('Can call rust function', (WidgetTester tester) async {
    await tester.pumpWidget(const MyApp());
    expect(find.textContaining('Result: `Hello, Tom!`'), findsOneWidget);
  });

  test('sync bridge call cost', () {
    const calls = 10000;
    addOne(x: BigInt.zero); // warm-up
    final watch = Stopwatch()..start();
    var x = BigInt.zero;
    for (var i = 0; i < calls; i++) {
      x = addOne(x: x);
    }
    watch.stop();
    expect(x, BigInt.from(calls));
    final perCallU64 = watch.elapsedMicroseconds / calls;

    addOneU32(x: 0); // warm-up
    watch
      ..reset()
      ..start();
    var y = 0;
    for (var i = 0; i < calls; i++) {
      y = addOneU32(x: y);
    }
    watch.stop();
    expect(y, calls);
    final perCallU32 = watch.elapsedMicroseconds / calls;
    print(
      'SPIKE_RESULT ${Platform.operatingSystem} sync_call_us_u64=${perCallU64.toStringAsFixed(2)} '
      'sync_call_us_u32=${perCallU32.toStringAsFixed(2)} calls=$calls',
    );
  });

  test('async Rust work leaves the Dart event loop free', () async {
    // A timer ticking during the call proves the UI isolate was not blocked.
    var ticks = 0;
    final timer = Timer.periodic(
      const Duration(milliseconds: 5),
      (_) => ticks++,
    );
    final result = await chunkBench(mib: 64);
    timer.cancel();
    expect(result.chunks, greaterThan(1000));
    expect(ticks, greaterThan(0));
    print(
      'SPIKE_RESULT ${Platform.operatingSystem} chunk_mib_s=${result.mibPerS.toStringAsFixed(0)} '
      'chunks=${result.chunks} ms=${result.millis.toStringAsFixed(1)} timer_ticks_during_call=$ticks',
    );
  });
}
