// The update check (G9, D36): reading GitHub's answer, and when the app
// asks. The screens are in update_screens_test.dart: its widget binding
// would replace the HTTP client this file tests.

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:syncmax/src/controller.dart';
import 'package:syncmax/src/host.dart';
import 'package:syncmax/src/rust/api/app.dart';
import 'package:syncmax/src/updates.dart';
import 'package:syncmax/src/words.dart';

import 'fakes.dart';

FakeApp rust(AppController c) => c.app as FakeApp;

Matcher updateError(String part) =>
    throwsA(isA<UpdateError>().having((e) => '$e', 'message', contains(part)));

void main() {
  test('versions compare by number, and no version is never newer', () {
    expect(isNewer('0.2.7', '0.2.6'), isTrue);
    expect(isNewer('0.10.0', '0.9.9'), isTrue);
    expect(isNewer('1.0.0', '0.99.99'), isTrue);
    expect(isNewer('0.2.6', '0.2.6'), isFalse);
    expect(isNewer('0.2.5', '0.2.6'), isFalse);
    for (final bad in ['', '1.0', '1.0.0-beta', '../../evil', '0.3.0?x=1']) {
      expect(isNewer(bad, '0.2.6'), isFalse, reason: bad);
    }
  });

  test('a release is read from GitHub\'s answer', () {
    final r = parseRelease(releaseJson('0.3.0'));
    expect(r.version, '0.3.0');
    expect(r.files, ['syncmax-0.3.0-arm64.apk']);
    for (final bad in [
      '',
      'not json',
      '[]',
      '{}',
      '{"tag_name": 3, "assets": []}',
      '{"tag_name": "nightly", "assets": []}',
      '{"tag_name": "v0.3.0", "assets": [{"size": 1}]}',
    ]) {
      expect(() => parseRelease(bad), updateError('could not be read'));
    }
  });

  test('a PC is not sent to a release with only an Android file', () {
    const apk = Release('0.3.0', ['syncmax-0.3.0-arm64.apk']);
    expect(apk.fits(phone: true), isTrue);
    expect(apk.fits(phone: false), isFalse);
    final pc = Release('0.3.0', ['syncmax-${Platform.operatingSystem}.zip']);
    expect(pc.fits(phone: false), isTrue);
    expect(pc.fits(phone: true), isFalse);
  });

  test('a web page opens in the default browser', () {
    final url = releasePage('0.3.0');
    expect(
      url,
      'https://github.com/vaibhavshiroorkar/syncmax/releases/tag/v0.3.0',
    );
    expect(linkCommand('windows', url), [
      'rundll32.exe',
      'url.dll,FileProtocolHandler',
      url,
    ]);
    expect(linkCommand('linux', url), ['xdg-open', url]);
  });

  group('asking over HTTP', () {
    late HttpServer server;
    late Uri url;

    /// Serve every request with [answer].
    Future<void> serve(FutureOr<void> Function(HttpRequest) answer) async {
      server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      addTearDown(() => server.close(force: true));
      url = Uri.parse('http://127.0.0.1:${server.port}/latest');
      server.listen((r) async => answer(r));
    }

    test('returns the body, and says only which app asks', () async {
      late HttpHeaders sent;
      await serve((r) {
        sent = r.headers;
        r.response.write(releaseJson('0.3.0'));
        return r.response.close();
      });
      expect(parseRelease(await fetchRelease(url)).version, '0.3.0');
      expect(sent.value('user-agent'), 'Syncmax');
      final names = <String>{};
      sent.forEach((name, _) => names.add(name));
      expect(names, {'user-agent', 'accept', 'accept-encoding', 'host'});
    });

    test('an error status, a huge answer and silence are failures', () async {
      await serve((r) {
        r.response.statusCode = 403;
        return r.response.close();
      });
      await expectLater(fetchRelease(url), updateError('error 403'));

      await serve((r) async {
        try {
          r.response.add(List.filled(3 * 1024 * 1024, 32));
          await r.response.close();
        } on IOException {
          // The client hung up, as it should.
        }
      });
      await expectLater(fetchRelease(url), updateError('could not be read'));

      await serve((_) {});
      await expectLater(
        fetchRelease(url, limit: const Duration(milliseconds: 200)),
        updateError('in time'),
      );
    });

    test('no connection is a failure in plain words', () async {
      await serve((_) {});
      await server.close(force: true);
      await expectLater(fetchRelease(url), updateError('not be reached'));
    });
  });

  group('when the app asks', () {
    var asked = 0;
    late FetchLatest answer;

    AppController make({bool phone = true}) {
      asked = 0;
      final c = controller(
        phone: phone,
        latest: () {
          asked++;
          return answer();
        },
      );
      addTearDown(c.dispose);
      return c;
    }

    setUp(() {
      clock = () => now;
      answer = () async => releaseJson('0.3.0');
    });

    test('once a day, and remembers what it found', () async {
      final c = make();
      await c.checkUpdateIfDue();
      expect(c.update, '0.3.0');
      expect(c.updateNotice, '0.3.0');
      expect(rust(c).saved.updateFound, '0.3.0');
      expect(rust(c).saved.updateCheckedMs, now.millisecondsSinceEpoch);

      clock = () => now.add(const Duration(hours: 23));
      await c.checkUpdateIfDue();
      expect(asked, 1);
      clock = () => now.add(const Duration(hours: 24));
      await c.checkUpdateIfDue();
      expect(asked, 2);
      // The clock was set back: do not wait for it to catch up.
      clock = () => now.subtract(const Duration(days: 30));
      await c.checkUpdateIfDue();
      expect(asked, 3);
    });

    test('the notice goes once that version is installed', () async {
      final c = make();
      await c.checkUpdateIfDue();
      rust(c).versionNow = '0.3.0';
      expect(c.update, isNull);
      expect(c.updateNotice, isNull);
    });

    test('not with the check off, but Check now still works', () async {
      final c = make();
      await c.setCheckUpdates(false);
      await c.checkUpdateIfDue();
      expect(asked, 0);
      await c.checkUpdateNow();
      expect(asked, 1);
      expect(c.update, '0.3.0');
      expect(c.updateNotice, isNull);
    });

    test('not before setup', () async {
      final c = make();
      rust(c).isSetUpNow = false;
      await c.checkUpdateIfDue();
      expect(asked, 0);
    });

    test('a check that ends after an erase saves nothing', () async {
      final c = make();
      final late = Completer<String>();
      answer = () => late.future;
      final check = c.checkUpdateIfDue();
      await c.eraseDevice();
      rust(c).calls.clear();
      late.complete(releaseJson('0.3.0'));
      await check;
      expect(rust(c).calls, isEmpty);
      expect(c.update, isNull);
    });

    test('settings that cannot be read are not replaced', () async {
      final host = FakeHost(isPhone: true);
      final app = _BrokenSettings();
      final c = AppController(
        app,
        host,
        fetchLatest: () async {
          asked++;
          return releaseJson('0.3.0');
        },
      );
      addTearDown(c.dispose);
      asked = 0;
      await c.load();
      await c.checkUpdateIfDue();
      expect(asked, 0);
      await c.checkUpdateNow();
      expect(c.update, '0.3.0');
      expect(app.calls.where((s) => s.startsWith('settings')), isEmpty);
    });

    test('a check does not undo a choice made meanwhile', () async {
      final c = make();
      final check = c.checkUpdateIfDue();
      final theme = c.setTheme(AppTheme.dark);
      await Future.wait([check, theme]);
      expect(rust(c).saved.theme, AppTheme.dark);
      expect(rust(c).saved.updateFound, '0.3.0');
    });

    test('a failure keeps the last answer and stays due', () async {
      final c = make();
      answer = () async => throw const UpdateError('No luck.');
      await c.checkUpdateIfDue();
      expect(c.updateProblem, 'No luck.');
      expect(c.error, isNull);
      expect(rust(c).saved.updateCheckedMs, 0);
      answer = () async => releaseJson('0.3.0');
      await c.checkUpdateIfDue();
      expect(c.updateProblem, isNull);
      expect(c.update, '0.3.0');
    });

    test('a skipped version stays quiet; a later one shows', () async {
      final c = make();
      await c.checkUpdateIfDue();
      await c.skipUpdate('0.3.0');
      expect(c.updateNotice, isNull);
      expect(c.update, '0.3.0');
      answer = () async => releaseJson('0.3.1');
      await c.checkUpdateNow();
      expect(c.updateNotice, '0.3.1');
    });

    test('a PC hears nothing of an Android-only release', () async {
      final c = make(phone: false);
      await c.checkUpdateIfDue();
      expect(asked, 1);
      expect(c.update, isNull);
      expect(rust(c).saved.updateCheckedMs, now.millisecondsSinceEpoch);
    });
  });
}

class _BrokenSettings extends FakeApp {
  @override
  Future<AppSettings> appSettings() async => throw HostError('bad file');

  @override
  Future<DeviceInfo> device() async => const DeviceInfo(
    id: sampleDeviceId,
    name: 'Pixel 8',
    listens: false,
    port: 0,
  );

  @override
  bool isRunning() => true;
}
