// What happened in a folder, and on which device (D60). It follows changes
// while it is open.

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../rust/api/app.dart';
import '../words.dart';
import 'line_icon.dart';
import 'parts.dart';
import 'theme.dart';

/// Rows next to each other that are one act to the user, such as 24 photos
/// added together.
List<List<ActivityInfo>> grouped(List<ActivityInfo> rows) {
  const gap = 5 * 60 * 1000;
  bool together(ActivityInfo a, ActivityInfo b) =>
      a.action == b.action &&
      a.action != 'paired' &&
      a.isDir == b.isDir &&
      a.device == b.device &&
      dirName(a.path) == dirName(b.path) &&
      (a.from == null) == (b.from == null) &&
      dirName(a.from ?? '') == dirName(b.from ?? '') &&
      (a.atMs - b.atMs).abs() < gap;
  final out = <List<ActivityInfo>>[];
  for (final r in rows) {
    if (out.isNotEmpty && together(out.last.last, r)) {
      out.last.add(r);
    } else {
      out.add([r]);
    }
  }
  return out;
}

class ActivityList extends StatefulWidget {
  const ActivityList({
    super.key,
    required this.c,
    required this.folder,
    this.path,
  });

  final AppController c;
  final FolderInfo folder;

  /// Only what happened to this file.
  final String? path;

  @override
  State<ActivityList> createState() => _ActivityListState();
}

class _ActivityListState extends State<ActivityList> {
  static const _page = 200;

  List<ActivityInfo>? rows;
  String? error;
  String find = '';
  int limit = _page;
  bool more = false;
  bool _asking = false;
  late final Timer _timer;

  /// Groups shown in full, by their newest row: it stays when older rows
  /// join.
  final _open = <int>{};

  @override
  void initState() {
    super.initState();
    _load();
    _timer = Timer.periodic(const Duration(seconds: 2), (_) => _load());
  }

  @override
  void dispose() {
    _timer.cancel();
    super.dispose();
  }

  Future<void> _load() async {
    if (_asking) return;
    _asking = true;
    final asked = (find, limit);
    try {
      final got = await widget.c.app.activity(
        folderId: widget.folder.id,
        path: widget.path,
        find: find.isEmpty ? null : find,
        // One more tells whether there are older ones.
        limit: limit + 1,
      );
      if (!mounted) return;
      final shown = got.take(limit).toList();
      if (error != null || !listEquals(shown, rows)) {
        setState(() {
          rows = shown;
          more = got.length > limit;
          error = null;
        });
      }
    } catch (e) {
      if (mounted) setState(() => error = errorText(e));
    } finally {
      _asking = false;
    }
    // The user typed on meanwhile.
    if (mounted && asked != (find, limit)) await _load();
  }

  @override
  Widget build(BuildContext context) {
    final rows = this.rows;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (error != null) ...[
          Note(danger: true, child: Text(error!)),
          const SizedBox(height: Space.l),
        ],
        if (rows == null && error == null) const LoadingBar(),
        if (rows != null && widget.path == null) ...[
          SearchField(
            key: const Key('activity-filter'),
            hint: 'Filter by file name',
            onChanged: (t) {
              find = t.trim();
              _load();
            },
          ),
          const SizedBox(height: Space.l),
        ],
        if (rows != null && rows.isEmpty)
          EmptyHint(
            find.isNotEmpty
                ? 'Nothing logged for "$find".'
                : 'Nothing logged yet. Files added, changed, moved or deleted '
                      'from now on show up here, for 90 days.',
          ),
        if (rows != null && rows.isNotEmpty)
          Card(
            child: Column(
              children: [
                for (final (i, g) in grouped(rows).indexed) ...[
                  if (i > 0)
                    Divider(height: 1, color: MaxColors.of(context).line),
                  _group(context, g),
                ],
              ],
            ),
          ),
        if (more) ...[
          const SizedBox(height: Space.m),
          Align(
            alignment: Alignment.centerLeft,
            child: OutlinedButton(
              key: const Key('activity-more'),
              onPressed: () {
                limit += _page;
                _load();
              },
              child: const Text('Show older'),
            ),
          ),
        ],
      ],
    );
  }

  Widget _group(BuildContext context, List<ActivityInfo> g) {
    final text = Theme.of(context).textTheme;
    final first = g.first;
    final open = _open.contains(first.id);
    final row = Padding(
      padding: const EdgeInsets.all(Space.l),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Padding(
            padding: const EdgeInsets.only(top: 1),
            child: LineIcon(_icon(first), size: 20),
          ),
          const SizedBox(width: Space.m),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(activityText(g), style: text.bodyMedium),
                Text(activityWhere(first), style: text.bodySmall),
                if (open)
                  for (final a in g)
                    Padding(
                      padding: const EdgeInsets.only(top: Space.xs),
                      child: Text(activityName(a), style: text.bodySmall),
                    ),
              ],
            ),
          ),
          if (g.length > 1)
            RotatedBox(
              quarterTurns: open ? 2 : 0,
              child: const LineIcon(LinePaths.chevronDown, size: 20),
            ),
        ],
      ),
    );
    if (g.length == 1) return row;
    return InkWell(
      key: Key('activity-${first.id}'),
      onTap: () =>
          setState(() => open ? _open.remove(first.id) : _open.add(first.id)),
      child: row,
    );
  }
}

String _icon(ActivityInfo a) => switch (a.action) {
  'added' => a.isDir ? LinePaths.folderPlus : LinePaths.plus,
  'changed' => LinePaths.refresh,
  'moved' => a.isDir ? LinePaths.folder : LinePaths.file,
  'deleted' => LinePaths.trash,
  'restored' => LinePaths.history,
  _ => LinePaths.phone,
};
