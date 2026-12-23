// The license page's entries for the Rust crates inside the app. Flutter
// adds the Dart and Flutter packages itself; `scripts/rust_licenses.py`
// writes this file, and ci_local.sh fails if it is out of date.

import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

const _asset = 'assets/rust_licenses.json';

/// Read only when the license page opens.
Stream<LicenseEntry> rustLicenses() async* {
  final entries = jsonDecode(await rootBundle.loadString(_asset)) as List;
  for (final e in entries.cast<Map<String, Object?>>()) {
    yield LicenseEntryWithLineBreaks(
      (e['packages']! as List).cast<String>(),
      e['text']! as String,
    );
  }
}
