// A folder's settings (D25, docs/plans/folder-options.md): a bottom sheet
// from the folder card, one section per option. Auto sync is the first;
// direction, ignore patterns and network rules join it as later sections.

import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../rust/api/app.dart';
import 'line_icon.dart';
import 'parts.dart';
import 'theme.dart';

/// Open the settings sheet of folder [f] (one sheet at a time: it is
/// modal).
Future<void> showFolderSettings(
  BuildContext context,
  AppController c,
  FolderInfo f,
) => showModalBottomSheet<void>(
  context: context,
  showDragHandle: true,
  isScrollControlled: true,
  builder: (_) => FolderSettingsSheet(c: c, folderId: f.id),
);

/// The sheet's content. It follows the controller, so the folder it shows
/// stays current while it is open.
class FolderSettingsSheet extends StatelessWidget {
  const FolderSettingsSheet({
    super.key,
    required this.c,
    required this.folderId,
  });

  final AppController c;
  final String folderId;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: c,
    builder: (context, _) {
      final f = c.folders.where((x) => x.id == folderId).firstOrNull;
      if (f == null) return const SizedBox.shrink();
      final text = Theme.of(context).textTheme;
      return SafeArea(
        child: SingleChildScrollView(
          padding: const EdgeInsets.fromLTRB(Space.xl, 0, Space.xl, Space.xl),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              Text('${f.name} settings', style: text.titleMedium),
              Text(
                f.location,
                style: text.bodySmall,
                overflow: TextOverflow.ellipsis,
              ),
              const SizedBox(height: Space.l),
              // One entry per section, in order; later options add theirs.
              _AutoSync(c: c, f: f),
            ],
          ),
        ),
      );
    },
  );
}

/// A titled group of settings in the sheet.
class _Section extends StatelessWidget {
  const _Section({required this.title, required this.children});

  final String title;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: Space.l),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(title, style: Theme.of(context).textTheme.titleSmall),
        const SizedBox(height: Space.s),
        ...children,
      ],
    ),
  );
}

/// Live or paused, and "Sync now" for a paused folder.
class _AutoSync extends StatefulWidget {
  const _AutoSync({required this.c, required this.f});

  final AppController c;
  final FolderInfo f;

  @override
  State<_AutoSync> createState() => _AutoSyncState();
}

class _AutoSyncState extends State<_AutoSync> {
  bool _busy = false;
  String? _result;
  bool _failed = false;

  FolderInfo get f => widget.f;

  String get _explain {
    if (f.paused) {
      return 'Nothing goes in or out for this folder on this device until '
          'you resume. Sync now runs one sync and keeps it paused.';
    }
    return widget.c.host.isPhone
        ? 'Changes go out and come in as soon as they happen while Syncmax '
              'is open, and about every 15 minutes in the background.'
        : 'Changes go out and come in as soon as they happen.';
  }

  Future<void> _set(bool paused) async {
    setState(() => _result = null);
    try {
      await widget.c.setPaused(f, paused);
    } catch (e) {
      _show(errorText(e), failed: true);
    }
  }

  Future<void> _syncOnce() async {
    setState(() {
      _busy = true;
      _result = null;
    });
    try {
      final r = await widget.c.syncFolderNow(f);
      _show(
        r.synced
            ? 'Synced in ${r.seconds.round()} s. The folder stays paused.'
            : 'Not synced: ${r.reason}.',
        failed: !r.synced,
      );
    } catch (e) {
      _show(errorText(e), failed: true);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  void _show(String text, {required bool failed}) {
    if (!mounted) return;
    setState(() {
      _result = text;
      _failed = failed;
    });
  }

  @override
  Widget build(BuildContext context) {
    final running = _busy || f.syncingOnce;
    final text = Theme.of(context).textTheme;
    return _Section(
      title: 'Auto sync',
      children: [
        ChoiceTrack<bool>(
          value: f.paused,
          onChanged: running ? null : _set,
          options: [
            Choice(
              false,
              'Live',
              icon: LinePaths.refresh,
              key: Key('live-${f.id}'),
            ),
            Choice(
              true,
              'Paused',
              icon: LinePaths.pause,
              key: Key('paused-${f.id}'),
            ),
          ],
        ),
        const SizedBox(height: Space.s),
        Text(_explain, style: text.bodySmall),
        if (f.paused) ...[
          const SizedBox(height: Space.m),
          Align(
            alignment: Alignment.centerLeft,
            child: OutlinedButton.icon(
              key: Key('sync-once-${f.id}'),
              icon: const LineIcon(LinePaths.refresh, size: 20),
              label: Text(running ? 'Syncing...' : 'Sync now'),
              onPressed: running ? null : _syncOnce,
            ),
          ),
        ],
        if (_result != null) ...[
          const SizedBox(height: Space.m),
          Note(
            danger: _failed,
            icon: _failed ? null : LinePaths.done,
            child: Text(_result!, key: const Key('sync-result')),
          ),
        ],
      ],
    );
  }
}
