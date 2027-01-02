import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../rust/api/app.dart';
import '../words.dart';
import 'activity_list.dart';
import 'parts.dart';
import 'theme.dart';

/// What happened in a folder (D60), and its kept versions, one card per
/// file, newest first. Restore puts a version back at its path; the file
/// there goes to history first. With [path], only that file's (from the
/// files list, D24), its versions first: that is what it is opened for.
class HistoryPage extends StatefulWidget {
  const HistoryPage({
    super.key,
    required this.c,
    required this.folder,
    this.path,
  });

  final AppController c;
  final FolderInfo folder;

  /// Show only this file's (folder-relative, with `/`).
  final String? path;

  @override
  State<HistoryPage> createState() => _HistoryPageState();
}

class _HistoryPageState extends State<HistoryPage> {
  late bool log = widget.path == null;
  List<VersionInfo>? versions;
  String? error;
  String filter = '';

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final v = await widget.c.app.history(folderId: widget.folder.id);
      if (!mounted) return;
      setState(() {
        versions = v;
        error = null;
      });
    } catch (e) {
      if (mounted) setState(() => error = errorText(e));
    }
  }

  Future<void> _restore(VersionInfo v) async {
    final name = baseName(v.path);
    final ok = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text('Restore $name?'),
        content: Text(
          'The version from ${whenText(v.modifiedMs)} goes back to '
          '${v.path}. If there is a file there now, it is kept in '
          'history, so you can switch back.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            key: const Key('restore-confirm'),
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Restore'),
          ),
        ],
      ),
    );
    if (ok != true || !mounted) return;
    final messenger = ScaffoldMessenger.of(context);
    try {
      await widget.c.app.restore(folderId: widget.folder.id, id: v.id);
      messenger.showSnackBar(SnackBar(content: Text('Restored $name')));
    } catch (e) {
      messenger.showSnackBar(SnackBar(content: Text(errorText(e))));
    }
    await _load();
  }

  @override
  Widget build(BuildContext context) {
    final only = widget.path;
    final all = only == null
        ? versions
        : versions?.where((v) => v.path == only).toList();
    final shown = all == null
        ? null
        : _byPath(all.where((v) => _matches(v.path)).toList());
    return Scaffold(
      appBar: ColumnAppBar(
        title: PageTitle(
          'History',
          subtitle: only == null
              ? widget.folder.name
              : '${widget.folder.name}/$only',
        ),
      ),
      body: PageList(
        children: [
          ChoiceTrack<bool>(
            value: log,
            options: const [
              Choice(true, 'Activity', key: Key('history-activity')),
              Choice(false, 'Old versions', key: Key('history-versions')),
            ],
            onChanged: (v) {
              setState(() => log = v);
              // A file deleted meanwhile has a version now.
              if (!v) _load();
            },
          ),
          const SizedBox(height: Space.l),
          if (log)
            ActivityList(c: widget.c, folder: widget.folder, path: only)
          else
            ..._versions(all, shown),
        ],
      ),
    );
  }

  List<Widget> _versions(
    List<VersionInfo>? all,
    Map<String, List<VersionInfo>>? shown,
  ) {
    final only = widget.path;
    return [
      if (error != null) ...[
        Note(danger: true, child: Text(error!)),
        const SizedBox(height: Space.l),
      ],
      if (all == null && error == null) const LoadingBar(),
      if (all != null && all.isEmpty)
        EmptyHint(
          only == null
              ? 'Nothing kept yet. When a file here is replaced or '
                    'deleted, its old version is kept for 30 days and '
                    'shows up here.'
              : 'No kept versions of ${baseName(only)} yet. When it is '
                    'replaced or deleted, its old version is kept for 30 '
                    'days and shows up here.',
        ),
      if (all != null && all.isNotEmpty) ...[
        if (only == null) ...[
          SearchField(
            key: const Key('history-filter'),
            hint: 'Filter by file name',
            onChanged: (t) => setState(() => filter = t),
          ),
          const SizedBox(height: Space.l),
        ],
        SectionTitle('Files', count: '${shown!.length}'),
        if (shown.isEmpty) EmptyHint('No kept file matches "$filter".'),
        for (final entry in shown.entries) ...[
          _FileCard(
            path: entry.key,
            versions: entry.value,
            onRestore: _restore,
          ),
          const SizedBox(height: Space.m),
        ],
      ],
    ];
  }

  bool _matches(String path) =>
      filter.isEmpty || path.toLowerCase().contains(filter.toLowerCase());
}

/// Versions grouped by path, in the order of each path's newest version
/// (the list comes newest first).
Map<String, List<VersionInfo>> _byPath(List<VersionInfo> versions) {
  final out = <String, List<VersionInfo>>{};
  for (final v in versions) {
    out.putIfAbsent(v.path, () => []).add(v);
  }
  return out;
}

class _FileCard extends StatelessWidget {
  const _FileCard({
    required this.path,
    required this.versions,
    required this.onRestore,
  });

  final String path;
  final List<VersionInfo> versions;
  final ValueChanged<VersionInfo> onRestore;

  @override
  Widget build(BuildContext context) {
    final c = MaxColors.of(context);
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(Space.l),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            FileHeading(path),
            for (final v in versions) ...[
              const SizedBox(height: Space.m),
              Divider(height: 1, color: c.line),
              const SizedBox(height: Space.m),
              _VersionRow(v: v, onRestore: () => onRestore(v)),
            ],
          ],
        ),
      ),
    );
  }
}

class _VersionRow extends StatelessWidget {
  const _VersionRow({required this.v, required this.onRestore});

  final VersionInfo v;
  final VoidCallback onRestore;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return Row(
      children: [
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                '${reasonText(v.reason)} ${whenText(v.keptMs)}',
                style: text.bodyMedium,
              ),
              Text(
                '${sizeText(v.size)}, from ${v.device}, '
                'changed ${whenText(v.modifiedMs)}',
                style: text.bodySmall,
              ),
            ],
          ),
        ),
        const SizedBox(width: Space.s),
        OutlinedButton(
          key: Key('restore-${v.id}'),
          onPressed: onRestore,
          child: const Text('Restore'),
        ),
      ],
    );
  }
}
