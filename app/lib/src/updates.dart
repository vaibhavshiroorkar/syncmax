// The update check (docs/plans/app-settings.md G9, D36): ask GitHub which
// release is the latest and whether it is newer than this build. The app
// only tells the user; it downloads and installs nothing (that is G16).

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

const _repo = 'vaibhavshiroorkar/syncmax';
const latestReleaseUrl = 'https://api.github.com/repos/$_repo/releases/latest';

/// How long an answer from GitHub holds before the app asks again.
const updateCheckEvery = Duration(hours: 24);

/// The release page of [version]: what is new, and the files.
String releasePage(String version) =>
    'https://github.com/$_repo/releases/tag/v$version';

/// Where a bug is reported. A public page.
const newIssueUrl = 'https://github.com/$_repo/issues/new';

/// Why a check gave no answer, in words for the user.
class UpdateError implements Exception {
  const UpdateError(this.message);

  final String message;

  @override
  String toString() => message;
}

/// Fetches the body of [latestReleaseUrl]; tests pass their own.
typedef FetchLatest = Future<String> Function();

class Release {
  const Release(this.version, this.files);

  /// `0.3.0`, without the tag's `v`.
  final String version;

  /// The names of the files to download.
  final List<String> files;

  /// Whether it has a file for this device. Releases so far carry only an
  /// Android APK, and a PC must not be sent to one.
  bool fits({required bool phone}) => files.any(
    (f) => phone
        ? f.endsWith('.apk')
        : f.toLowerCase().contains(Platform.operatingSystem),
  );
}

/// The numbers of `1.2.3`, or null if [version] is anything else.
List<int>? _numbers(String version) {
  final m = RegExp(r'^(\d{1,6})\.(\d{1,6})\.(\d{1,6})$').firstMatch(version);
  return m == null ? null : [for (var i = 1; i <= 3; i++) int.parse(m[i]!)];
}

/// Whether version [a] is newer than [b], by number: 0.10.0 beats 0.9.9.
/// A text that is no version is never newer.
bool isNewer(String a, String b) {
  final x = _numbers(a), y = _numbers(b);
  if (x == null || y == null) return false;
  for (var i = 0; i < 3; i++) {
    if (x[i] != y[i]) return x[i] > y[i];
  }
  return false;
}

/// Read GitHub's answer. Throws [UpdateError] if it is not a release.
Release parseRelease(String body) {
  try {
    final json = jsonDecode(body) as Map<String, Object?>;
    final tag = json['tag_name']! as String;
    final version = tag.startsWith('v') ? tag.substring(1) : tag;
    if (_numbers(version) == null) throw FormatException('tag $tag');
    return Release(version, [
      for (final a in json['assets']! as List<Object?>)
        (a! as Map<String, Object?>)['name']! as String,
    ]);
  } on FormatException {
    throw const UpdateError('GitHub\'s answer could not be read.');
  } on TypeError {
    // A missing or differently typed field.
    throw const UpdateError('GitHub\'s answer could not be read.');
  }
}

/// Ask GitHub. The request names the app and nothing about the user.
Future<String> fetchLatestRelease() =>
    fetchRelease(Uri.parse(latestReleaseUrl));

/// [fetchLatestRelease] for any address, so a test can serve the answer.
Future<String> fetchRelease(
  Uri url, {
  Duration limit = const Duration(seconds: 20),
}) async {
  final client = HttpClient()..userAgent = 'Syncmax';
  try {
    return await _get(client, url).timeout(limit);
  } on IOException {
    // No network, no such host, or a bad certificate.
    throw const UpdateError('GitHub could not be reached.');
  } on TimeoutException {
    throw const UpdateError('GitHub did not answer in time.');
  } on FormatException {
    throw const UpdateError('GitHub\'s answer could not be read.');
  } finally {
    client.close(force: true);
  }
}

/// The largest answer to read; a real one is about 6 KB.
const _maxBytes = 1024 * 1024;

Future<String> _get(HttpClient client, Uri url) async {
  final request = await client.getUrl(url);
  request.headers.set(HttpHeaders.acceptHeader, 'application/vnd.github+json');
  final answer = await request.close();
  if (answer.statusCode != HttpStatus.ok) {
    throw UpdateError('GitHub answered with error ${answer.statusCode}.');
  }
  final bytes = BytesBuilder(copy: false);
  await for (final chunk in answer) {
    bytes.add(chunk);
    if (bytes.length > _maxBytes) {
      throw const UpdateError('GitHub\'s answer could not be read.');
    }
  }
  return utf8.decode(bytes.takeBytes());
}
