// How the files, history and conflicts screens put sizes, times and
// reasons into words. Pure functions, so tests can pin them down.

import 'rust/api/app.dart';

const _months = [
  'Jan',
  'Feb',
  'Mar',
  'Apr',
  'May',
  'Jun',
  'Jul',
  'Aug',
  'Sep',
  'Oct',
  'Nov',
  'Dec',
];

/// `512 bytes`, `1.5 KB`, `12 KB`, `3.4 MB`: units of 1024, as Windows
/// Explorer shows them; one decimal below 10.
String sizeText(int bytes) {
  if (bytes == 1) return '1 byte';
  if (bytes < 1024) return '$bytes bytes';
  const units = ['KB', 'MB', 'GB', 'TB'];
  var v = bytes / 1024;
  var i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  final n = v < 10 ? v.toStringAsFixed(1) : v.round().toString();
  return '$n ${units[i]}';
}

/// The clock [whenText] reads; tests pin it so screenshots do not change
/// with the hour they are drawn at.
DateTime Function() clock = DateTime.now;

/// A moment in local time, as short as is clear: `today 14:02`,
/// `yesterday 09:15`, `18 Dec 14:02`, `18 Dec 2025 14:02`.
String whenText(int ms, {DateTime? now}) {
  final t = DateTime.fromMillisecondsSinceEpoch(ms);
  final n = now ?? clock();
  String two(int v) => v.toString().padLeft(2, '0');
  final hhmm = '${two(t.hour)}:${two(t.minute)}';
  final day = DateTime(t.year, t.month, t.day);
  final today = DateTime(n.year, n.month, n.day);
  // Rounded: a day with a clock change is 23 or 25 hours long.
  final days = (today.difference(day).inHours / 24).round();
  if (days == 0) return 'today $hhmm';
  if (days == 1) return 'yesterday $hhmm';
  final date = '${t.day} ${_months[t.month - 1]}';
  if (t.year == n.year) return '$date $hhmm';
  return '$date ${t.year} $hhmm';
}

/// A moment in full, for a details list: `18 Dec 2026, 14:02`.
String dateText(int ms) {
  final t = DateTime.fromMillisecondsSinceEpoch(ms);
  String two(int v) => v.toString().padLeft(2, '0');
  return '${t.day} ${_months[t.month - 1]} ${t.year}, '
      '${two(t.hour)}:${two(t.minute)}';
}

/// `2000000` -> `2,000,000`.
String _grouped(int n) => n.toString().replaceAllMapped(
  RegExp(r'(\d)(?=(\d{3})+$)'),
  (m) => '${m[1]},',
);

/// `1.9 MB (2,000,000 bytes)`; the bytes alone for a tiny file.
String exactSizeText(int bytes) => bytes < 1024
    ? sizeText(bytes)
    : '${sizeText(bytes)} (${_grouped(bytes)} bytes)';

/// `4000 x 3000 (12 megapixels)`.
String pixelsText(int w, int h) {
  final mp = w * h / 1e6;
  if (mp < 0.1) return '$w x $h';
  final n = mp < 10 ? mp.toStringAsFixed(1) : mp.round().toString();
  return '$w x $h ($n megapixels)';
}

/// `1 file`, `60 files`.
String countText(int n, String thing) => n == 1 ? '1 $thing' : '$n ${thing}s';

/// What held changes would do on this device (ARCHITECTURE rule 5).
String heldText(HeldChanges h) {
  final parts = [
    if (h.deletes > 0) 'delete ${countText(h.deletes, 'file')}',
    if (h.edits > 0) 'replace ${countText(h.edits, 'file')}',
  ];
  return 'Your other devices want to ${parts.join(' and ')} here.';
}

/// Where a replaced or deleted file of [f] goes, and for how long (D31).
String keptText(FolderInfo f) {
  final days = f.historyKeepDays;
  final time = days == null ? '' : ' for ${countText(days, 'day')}';
  final room = f.historyMaxBytes == null
      ? ''
      : ', or until History passes ${sizeText(f.historyMaxBytes!)}';
  return 'The versions you have now stay in History$time$room, and you can '
      'restore them there.';
}

/// Why a version was kept, as a person would say it.
String reasonText(String reason) => switch (reason) {
  'replaced' => 'Replaced',
  'deleted' => 'Deleted',
  'conflict resolved' => 'Set aside in a conflict',
  'conflict duplicate' => 'Duplicate conflict copy',
  _ => reason.isEmpty ? 'Kept' : reason[0].toUpperCase() + reason.substring(1),
};

/// The last part of a folder-relative path (`a/b/c.txt` -> `c.txt`).
/// What Add files says once it is done (D34); [into] names the folder
/// when the user did not just look at it (a share, D35).
String addedText(List<AddedFile> added, {String? into}) {
  final n = added.length;
  final to = into == null ? '' : ' to $into';
  final line = 'Added ${n == 1 ? '1 file' : '$n files'}$to.';
  final kept = added.where((a) => a.ignored).length;
  if (kept == 0) return line;
  final which = kept == 1
      ? '1 of them matches this folder\'s ignore patterns and stays'
      : '$kept of them match this folder\'s ignore patterns and stay';
  return '$line $which on this device.';
}

/// The name a diagnostic report is saved under (G10).
String reportFileName(DateTime t) {
  String two(int v) => v.toString().padLeft(2, '0');
  return 'syncmax-report-${t.year}-${two(t.month)}-${two(t.day)}.txt';
}

/// How the update check stands (G9), in one line.
String updateText({
  required bool checking,
  required String? problem,
  required String? update,
  required int checkedMs,
}) {
  if (checking) return 'Checking...';
  if (problem != null) return 'The last check failed. $problem';
  if (update != null) return 'Version $update is available.';
  if (checkedMs == 0) return 'Not checked yet.';
  return 'No newer version for this device. Checked ${whenText(checkedMs)}.';
}

/// Where a folder lives, as a person reads it. An Android tree URI
/// (`content://.../tree/primary%3ADocuments%2FSyncmax`) shows the path
/// inside the phone's storage: `Documents/Syncmax`. Anything else as is.
String locationText(String location) {
  if (!location.startsWith('content://')) return location;
  final i = location.indexOf('/tree/');
  if (i < 0) return location;
  final encoded = location.substring(i + '/tree/'.length).split('/').first;
  final String id;
  try {
    id = Uri.decodeComponent(encoded);
  } on ArgumentError {
    return location; // Not valid percent-encoding: show what was stored.
  }
  if (!id.startsWith('primary:')) return id;
  final path = id.substring('primary:'.length);
  return path.isEmpty ? 'Phone storage' : path;
}

String baseName(String path) => path.substring(path.lastIndexOf('/') + 1);

/// The folder part of a path, or '' at the top (`a/b/c.txt` -> `a/b`).
String dirName(String path) {
  final i = path.lastIndexOf('/');
  return i < 0 ? '' : path.substring(0, i);
}

/// A file's size, when it changed and on which device:
/// `12 KB, changed today 09:30 on Pixel 8`. A directory has none.
String fileMeta(FileInfo f) {
  if (f.isDir) return 'Folder';
  // Where it was changed would read as where it is.
  if (f.removed) return '${sizeText(f.size)}, not on this device';
  final where = f.madeHere
      ? ' on this device'
      : (f.madeOn == null ? '' : ' on ${f.madeOn}');
  return '${sizeText(f.size)}, changed ${whenText(f.modifiedMs)}$where';
}

/// The order of a files list, on its button and in its menu.
String sortText(FileSort sort) => switch (sort) {
  FileSort.name => 'Name',
  FileSort.newest => 'Newest first',
  FileSort.largest => 'Largest first',
  FileSort.type => 'Type',
};

/// What waits to arrive for a file, if anything.
String? incomingText(FileInfo f) {
  if (f.removed) return null;
  final from = f.incomingFrom;
  // Its own file, removed here and wanted again: any device may send it.
  if (from == null && !f.local) return '${sizeText(f.size)}, on its way';
  if (from == null) return null;
  if (!f.local) {
    return f.percent == null
        ? '${sizeText(f.size)}, on its way from $from'
        : '${f.percent}% of ${sizeText(f.size)} from $from';
  }
  return f.incomingDeleted
      ? '$from deleted it; that change is on its way'
      : 'A newer version from $from is on its way';
}

/// One item by its name, several as `2 folders and 3 files`.
String itemsText(List<FileInfo> files) {
  if (files.length == 1) return files.single.name;
  final dirs = files.where((f) => f.isDir).length;
  final rest = files.length - dirs;
  return [
    if (dirs > 0) countText(dirs, 'folder'),
    if (rest > 0) countText(rest, 'file'),
  ].join(' and ');
}

/// Said once a new folder is made.
String madeText(String path) => 'Made ${baseName(path)}.';

/// How renaming [from] to [asked] went; [now] is its name (D58).
String renamedText(String from, String asked, String now) => now == asked
    ? 'Renamed $from to $now.'
    : 'Renamed $from to $now, as $asked is taken.';

/// How moving [files] to [where] went.
String movedText(List<FileInfo> files, MovedInfo r, String where) {
  final to = baseName(where);
  final names = {for (final f in files) baseName(f.path)};
  final numbered = [
    for (final p in r.moved)
      if (!names.contains(baseName(p))) baseName(p),
  ];
  if (r.refused.isEmpty) {
    if (numbered.isEmpty) return 'Moved ${itemsText(files)} to $to.';
    if (files.length == 1) {
      return 'Moved ${itemsText(files)} to $to as ${numbered.single}, as the '
          'name is taken there.';
    }
    return 'Moved ${itemsText(files)} to $to. Taken names got a number, '
        'like ${numbered.first}.';
  }
  final first = r.refused.first;
  final done = r.moved.isEmpty
      ? 'Nothing was moved.'
      : 'Moved ${countText(r.moved.length, 'item')} to $to.';
  final name = baseName(first.path);
  return r.refused.length == 1
      ? '$done $name stays: ${first.why}.'
      : '$done ${r.refused.length} items stay, $name for one: ${first.why}.';
}

/// What the user is asked before [files] are deleted on every device (D47).
String deleteText(FolderInfo folder, List<FileInfo> files) {
  final names = [for (final p in folder.peers) p.name];
  final from = names.isEmpty
      ? 'this device'
      : names.length == 1
      ? 'this device and ${names.single}'
      : 'this device and ${names.length} others';
  if (files.every((f) => f.empty)) {
    return files.length == 1
        ? 'The folder is empty. It goes from $from.'
        : 'The folders are empty. They go from $from.';
  }
  final days = folder.historyKeepDays;
  final time = days == null ? '' : ' for ${countText(days, 'day')}';
  if (files.length > 1) {
    final inside = files.any((f) => f.isDir)
        ? ' A folder goes with everything in it.'
        : '';
    return 'They go from $from.$inside A copy of each file stays in '
        'History$time, and you can restore it there.';
  }
  return files.single.isDir
      ? 'The folder and everything in it goes from $from. The files stay in '
            'History$time, and you can restore them there.'
      : 'It goes from $from. A copy stays in History$time, and you can '
            'restore it there.';
}

/// What the user is asked before [files] are removed from this device only.
String removeText(List<FileInfo> files) {
  final one = files.length == 1;
  // A folder's size is not known here.
  final frees = !files.any((f) => f.isDir)
      ? sizeText(sizeOf(files))
      : one
      ? 'the space the folder takes'
      : 'the space they take';
  return one && !files.single.isDir
      ? 'This frees $frees here. The file stays on your other devices, and '
            'you can download it again.'
      : 'This frees $frees here. The files stay on your other devices, and '
            'you can download them again.';
}

/// The bytes of the files among [files]; a folder counts as none.
int sizeOf(Iterable<FileInfo> files) =>
    files.fold(0, (sum, f) => sum + f.size.toInt());

/// How removing [files] from this device went.
String removedText(List<FileInfo> files, RemovedInfo r) {
  final stayed = r.refused.length;
  if (stayed == 0) return 'Removed ${itemsText(files)} from this device.';
  final why = r.refused.first.why;
  if (files.length == 1 && !files.single.isDir) {
    return '${files.single.name} stays on this device: $why.';
  }
  final done = r.files == 0
      ? 'Nothing was removed.'
      : 'Removed ${countText(r.files, 'file')} from this device.';
  final first = baseName(r.refused.first.path);
  return stayed == 1
      ? '$done $first stays: $why.'
      : '$done $stayed files stay, $first for one: $why.';
}

/// What some rows of the log say together (D60): `Added notes.txt`,
/// `Moved 24 files to Trips`.
String activityText(List<ActivityInfo> g) {
  final a = g.first;
  if (a.action == 'paired') return 'Paired with ${a.device}';
  if (a.action == 'joined') return '${a.device} joined the folder';
  if (a.action == 'left') return '${a.device} removed this device';
  if (a.action == 'removed') {
    return a.here ? 'You removed ${a.device}' : '${a.from} removed ${a.device}';
  }
  final name = baseName(a.path);
  final what = g.length == 1
      ? (a.isDir ? 'folder $name' : name)
      : countText(g.length, a.isDir ? 'folder' : 'file');
  final from = a.from;
  if (a.action == 'moved' && from != null) {
    final dir = dirName(a.path);
    final renamed = baseName(from) != name;
    if (dir == dirName(from)) {
      return 'Renamed ${g.length == 1 ? '${baseName(from)} to $name' : what}';
    }
    final to = dir.isEmpty ? 'the top folder' : dir;
    if (g.length > 1) return 'Moved $what to $to';
    return 'Moved ${baseName(from)} to $to${renamed ? ' as $name' : ''}';
  }
  final did = switch (a.action) {
    'added' => a.isDir ? 'Made' : 'Added',
    'changed' => 'Changed',
    'deleted' => 'Deleted',
    'restored' => 'Restored',
    _ => a.action,
  };
  return '$did $what';
}

/// Who did it, when, and where: `On Pixel 8 today 14:02, in Trips`.
String activityWhere(ActivityInfo a) {
  final when = whenText(a.atMs);
  if (a.path.isEmpty) {
    return when.replaceFirst(when[0], when[0].toUpperCase());
  }
  final dir = dirName(a.path);
  final who = a.here ? 'this device' : a.device;
  return 'On $who, $when${dir.isEmpty ? '' : ', in $dir'}';
}

/// One row of an opened group.
String activityName(ActivityInfo a) {
  final from = a.from;
  final name = baseName(a.path);
  return from == null || baseName(from) == name
      ? name
      : '${baseName(from)} to $name';
}
