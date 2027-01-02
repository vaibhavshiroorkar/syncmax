import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../rust/api/app.dart';
import '../words.dart';
import 'line_icon.dart';
import 'parts.dart';
import 'theme.dart';

/// A folder's open conflicts (ARCHITECTURE rule 4): two devices changed a
/// file before they synced, and both versions were kept. The user picks
/// one; the other goes to history.
class ConflictsPage extends StatefulWidget {
  const ConflictsPage({super.key, required this.c, required this.folder});

  final AppController c;
  final FolderInfo folder;

  @override
  State<ConflictsPage> createState() => _ConflictsPageState();
}

class _ConflictsPageState extends State<ConflictsPage> {
  List<ConflictInfo>? conflicts;
  String? error;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final list = await widget.c.app.conflicts(folderId: widget.folder.id);
      if (!mounted) return;
      setState(() {
        conflicts = list;
        error = null;
      });
    } catch (e) {
      if (mounted) setState(() => error = errorText(e));
    }
  }

  Future<void> _resolve(ConflictInfo x, KeepSide keep) async {
    final messenger = ScaffoldMessenger.of(context);
    try {
      await widget.c.app.resolve(
        folderId: widget.folder.id,
        copyPath: x.copyPath,
        keep: keep,
      );
      messenger.showSnackBar(SnackBar(content: Text(_done(x, keep))));
    } catch (e) {
      messenger.showSnackBar(SnackBar(content: Text(errorText(e))));
    }
    await _load();
    await widget.c.refresh();
  }

  @override
  Widget build(BuildContext context) {
    final list = conflicts;
    final text = Theme.of(context).textTheme;
    return Scaffold(
      appBar: ColumnAppBar(
        title: PageTitle('Conflicts', subtitle: widget.folder.name),
      ),
      body: PageList(
        children: [
          if (error != null) ...[
            Note(danger: true, child: Text(error!)),
            const SizedBox(height: Space.l),
          ],
          if (list == null && error == null) const LoadingBar(),
          if (list != null && list.isEmpty)
            const EmptyHint(
              'No conflicts. When two devices change the same file before '
              'they sync, both versions are kept and show up here.',
            ),
          if (list != null && list.isNotEmpty) ...[
            Text(
              'Two devices changed these files before they synced, so '
              'Syncmax kept both versions. Pick the one to keep; the other '
              'goes to history, so nothing is lost.',
              style: text.bodySmall,
            ),
            const SizedBox(height: Space.l),
            SectionTitle('Files', count: '${list.length}'),
            for (final x in list) ...[
              _ConflictCard(x: x, onKeep: (keep) => _resolve(x, keep)),
              const SizedBox(height: Space.m),
            ],
          ],
        ],
      ),
    );
  }
}

/// The snack bar line once a conflict is resolved.
String _done(ConflictInfo x, KeepSide keep) => switch (keep) {
  KeepSide.current =>
    x.current == null
        ? 'Set the copy of ${baseName(x.path)} aside in history'
        : 'Kept the version from ${x.current!.device}; the other is in history',
  KeepSide.copy =>
    'Kept the version from ${x.copy.device}; the other is in history',
  KeepSide.both => 'Kept both versions of ${baseName(x.path)}',
};

class _ConflictCard extends StatelessWidget {
  const _ConflictCard({required this.x, required this.onKeep});

  final ConflictInfo x;
  final ValueChanged<KeepSide> onKeep;

  @override
  Widget build(BuildContext context) {
    final c = MaxColors.of(context);
    final current = x.current;
    final key = x.copyPath;
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(Space.l),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            FileHeading(x.path, icon: LinePaths.copies),
            const SizedBox(height: Space.m),
            if (current != null)
              _Side(
                side: current,
                where: 'At ${baseName(x.path)}',
                button: OutlinedButton(
                  key: Key('keep-current-$key'),
                  onPressed: () => onKeep(KeepSide.current),
                  child: const Text('Keep this'),
                ),
              )
            else
              _Gone(path: x.path),
            const SizedBox(height: Space.s),
            _Side(
              side: x.copy,
              where: 'Kept as ${baseName(x.copyPath)}',
              button: OutlinedButton(
                key: Key('keep-copy-$key'),
                onPressed: () => onKeep(KeepSide.copy),
                child: const Text('Keep this'),
              ),
            ),
            const SizedBox(height: Space.m),
            Divider(height: 1, color: c.line),
            const SizedBox(height: Space.s),
            const SizedBox(height: Space.xs),
            Wrap(
              spacing: Space.m,
              runSpacing: Space.s,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                if (current != null)
                  OutlinedButton(
                    key: Key('keep-both-$key'),
                    onPressed: () => onKeep(KeepSide.both),
                    child: const Text('Keep both'),
                  )
                else
                  OutlinedButton(
                    key: Key('drop-copy-$key'),
                    onPressed: () => onKeep(KeepSide.current),
                    child: const Text('Keep neither'),
                  ),
                Text(
                  current != null
                      ? 'The copy gets a plain name, like '
                            '${_plainName(x.path)}'
                      : 'The copy goes to history',
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

/// `notes.txt` -> `notes (2).txt`: the name "keep both" gives the copy when
/// it is free (the engine counts up from 2).
String _plainName(String path) {
  final name = baseName(path);
  final dot = name.lastIndexOf('.');
  if (dot <= 0) return '$name (2)';
  return '${name.substring(0, dot)} (2)${name.substring(dot)}';
}

/// One side of a conflict: whose version, when it changed, how big, where
/// it is now, and a button to keep it.
class _Side extends StatelessWidget {
  const _Side({required this.side, required this.where, required this.button});

  final SideInfo side;
  final String where;
  final Widget button;

  @override
  Widget build(BuildContext context) {
    final c = MaxColors.of(context);
    final text = Theme.of(context).textTheme;
    return Container(
      padding: const EdgeInsets.all(Space.m),
      decoration: BoxDecoration(
        color: c.raised,
        borderRadius: BorderRadius.circular(Radii.field),
      ),
      child: Row(
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text('From ${side.device}', style: text.titleSmall),
                Text(
                  'Changed ${whenText(side.modifiedMs)}, ${sizeText(side.size)}',
                  style: text.bodySmall,
                ),
                Text(where, style: text.bodySmall),
              ],
            ),
          ),
          const SizedBox(width: Space.s),
          button,
        ],
      ),
    );
  }
}

/// The file at the path was deleted after the conflict.
class _Gone extends StatelessWidget {
  const _Gone({required this.path});

  final String path;

  @override
  Widget build(BuildContext context) {
    final c = MaxColors.of(context);
    return Container(
      width: double.infinity,
      padding: const EdgeInsets.all(Space.m),
      decoration: BoxDecoration(
        color: c.raised,
        borderRadius: BorderRadius.circular(Radii.field),
      ),
      child: Text(
        '${baseName(path)} was deleted since. Keep the copy to bring it '
        'back at ${baseName(path)}.',
        style: Theme.of(context).textTheme.bodySmall,
      ),
    );
  }
}
