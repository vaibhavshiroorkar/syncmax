import 'package:material_ui/material_ui.dart';

import '../words.dart';
import '../controller.dart';
import '../rust/api/app.dart';
import '../updates.dart';
import 'add_folder_sheet.dart';
import 'drop_area.dart';
import 'approval_page.dart';
import 'conflicts_page.dart';
import 'files_page.dart';
import 'folder_settings_sheet.dart';
import 'history_page.dart';
import 'pair_join_page.dart';
import 'line_icon.dart';
import 'pair_show_page.dart';
import 'parts.dart';
import 'settings_page.dart';
import 'theme.dart';

/// The folders and how each one stands, with the main actions.
class HomePage extends StatelessWidget {
  const HomePage({super.key, required this.c});

  final AppController c;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: c,
      builder: (context, _) => Scaffold(
        appBar: ColumnAppBar(
          title: _Brand(device: c.device?.name ?? ''),
          actions: [
            if (c.host.isPhone)
              Tooltip(
                message: 'Sync in the background now',
                child: TextButton.icon(
                  key: const Key('sync-now'),
                  icon: const LineIcon(LinePaths.refresh, size: 20),
                  label: const Text('Sync now'),
                  onPressed: c.syncInBackground,
                ),
              ),
            if (c.folders.isNotEmpty) _PauseAll(c: c),
            IconButton(
              key: const Key('app-settings'),
              tooltip: 'Settings',
              icon: const LineIcon(LinePaths.gear, semanticLabel: 'Settings'),
              onPressed: () => Navigator.push(
                context,
                MaterialPageRoute(builder: (_) => SettingsPage(c: c)),
              ),
            ),
            const SizedBox(width: Space.s),
          ],
        ),
        body: PageList(
          children: [
            if (c.error != null) ...[
              Note(danger: true, child: Text(c.error!)),
              const SizedBox(height: Space.l),
            ],
            if (c.updateNotice != null) ...[
              _UpdateNote(c: c, version: c.updateNotice!),
              const SizedBox(height: Space.l),
            ],
            SectionTitle(
              'Folders',
              count: c.folders.isEmpty ? null : '${c.folders.length}',
            ),
            if (c.folders.isEmpty)
              const EmptyHint(
                'No folders yet. Add a folder to sync, or join a folder '
                'that another device shares.',
              ),
            for (final f in c.folders) ...[
              DropArea(
                key: ValueKey('drop-${f.id}'),
                c: c,
                folder: f,
                radius: Radii.card,
                child: _FolderCard(c: c, f: f),
              ),
              const SizedBox(height: Space.m),
            ],
          ],
        ),
        bottomNavigationBar: _Actions(c: c),
      ),
    );
  }
}

/// A newer version is out (G9, D36): where to get it, or never mind.
class _UpdateNote extends StatelessWidget {
  const _UpdateNote({required this.c, required this.version});

  final AppController c;
  final String version;

  Future<void> _do(BuildContext context, Future<void> Function() f) async {
    try {
      await f();
    } catch (e) {
      if (context.mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(errorText(e))));
      }
    }
  }

  @override
  Widget build(BuildContext context) => Note(
    key: const Key('update-note'),
    icon: LinePaths.info,
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text('Syncmax $version is available. You have ${c.app.version()}.'),
        const SizedBox(height: Space.s),
        Wrap(
          spacing: Space.s,
          runSpacing: Space.s,
          children: [
            FilledButton(
              key: const Key('update-get'),
              onPressed: () =>
                  _do(context, () => c.host.openLink(releasePage(version))),
              child: const Text('Get the update'),
            ),
            TextButton(
              key: const Key('update-skip'),
              onPressed: () => _do(context, () => c.skipUpdate(version)),
              child: const Text('Skip'),
            ),
          ],
        ),
      ],
    ),
  );
}

/// Pause all, or Resume all once every folder is paused (D25). A phone's
/// app bar has no room for a second label next to Sync now, so there it
/// is an icon with a tooltip and a screen-reader label (docs/DESIGN.md,
/// Icons).
class _PauseAll extends StatelessWidget {
  const _PauseAll({required this.c});

  final AppController c;

  @override
  Widget build(BuildContext context) {
    final label = c.pauseAllLabel;
    final icon = c.allPaused ? LinePaths.play : LinePaths.pause;
    final tip = c.allPaused
        ? 'Sync every folder live again'
        : 'Stop syncing every folder until you resume';
    if (c.host.isPhone) {
      return IconButton(
        key: const Key('pause-all'),
        tooltip: label,
        icon: LineIcon(icon, semanticLabel: label),
        onPressed: c.togglePauseAll,
      );
    }
    return Tooltip(
      message: tip,
      child: TextButton.icon(
        key: const Key('pause-all'),
        icon: LineIcon(icon, size: 20),
        label: Text(label),
        onPressed: c.togglePauseAll,
      ),
    );
  }
}

/// The app's name and this device's name, as the app bar title. No logo
/// inside the app: the S lives only in the app icon (user, 2026-12-17).
class _Brand extends StatelessWidget {
  const _Brand({required this.device});

  final String device;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(
          'Syncmax',
          style: text.titleLarge!.copyWith(
            fontSize: 18,
            fontWeight: FontWeight.w700,
          ),
        ),
        if (device.isNotEmpty)
          Text(device, style: text.labelSmall, overflow: TextOverflow.ellipsis),
      ],
    );
  }
}

/// The line icon for a state from [folderState].
String _stateIcon(String state) {
  if (state == 'Up to date') return LinePaths.done;
  if (state.startsWith('Syncing')) return LinePaths.refresh;
  if (state.startsWith('Paused')) return LinePaths.pause;
  if (state.startsWith('Stopped')) return LinePaths.warning;
  if (state.startsWith('Waiting') ||
      state.startsWith('Checking') ||
      state == 'Starting') {
    return LinePaths.clock;
  }
  return LinePaths.folder;
}

class _FolderCard extends StatelessWidget {
  const _FolderCard({required this.c, required this.f});

  final AppController c;
  final FolderInfo f;

  void _open(BuildContext context, Widget page) =>
      Navigator.push(context, MaterialPageRoute(builder: (_) => page));

  /// Every action on the folder card, in button order. The one place to
  /// add one; a folder's options go in its settings sheet instead
  /// (docs/plans/folder-options.md).
  List<_CardAction> _cardActions(BuildContext context) => [
    if (f.paused)
      _CardAction(
        key: 'resume',
        icon: LinePaths.play,
        label: 'Resume',
        tooltip: 'Sync this folder live again',
        onPressed: () => _resume(context),
      ),
    if (f.guardWaiting != null && f.stopped == null)
      _CardAction(
        key: 'approve',
        icon: LinePaths.check,
        label: 'Review changes',
        tooltip: 'See what is held back, and let it through',
        onPressed: () => _open(context, ApprovalPage(c: c, folder: f)),
      ),
    _CardAction(
      key: 'files',
      icon: LinePaths.file,
      label: 'Files',
      onPressed: () => _open(context, FilesPage(c: c, folder: f)),
    ),
    _CardAction(
      key: 'history',
      icon: LinePaths.history,
      label: 'History',
      onPressed: () => _open(context, HistoryPage(c: c, folder: f)),
    ),
    _CardAction(
      key: 'conflicts',
      icon: LinePaths.copies,
      label: f.conflicts > 0 ? 'Conflicts ${f.conflicts}' : 'Conflicts',
      onPressed: () => _open(context, ConflictsPage(c: c, folder: f)),
    ),
    _CardAction(
      key: 'open',
      icon: LinePaths.external,
      label: 'Open folder',
      tooltip: c.host.isPhone ? 'Open in the Files app' : 'Open in Explorer',
      onPressed: () => _openOutside(context),
    ),
    _CardAction(
      key: 'settings',
      icon: LinePaths.sliders,
      label: 'Settings',
      tooltip: 'Auto sync and other options for this folder',
      onPressed: () => showFolderSettings(context, c, f),
    ),
  ];

  Future<void> _resume(BuildContext context) async {
    try {
      await c.setPaused(f, false);
    } catch (e) {
      if (context.mounted) _say(context, errorText(e));
    }
  }

  /// Hand the folder to Explorer or the Files app (D24).
  Future<void> _openOutside(BuildContext context) async {
    try {
      await c.host.open(f.location, '', dir: true);
    } catch (e) {
      if (context.mounted) _say(context, errorText(e));
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = folderState(f);
    final showDirection = f.direction != SyncDirection.twoWay;
    final showCount = f.notSent > 0 || f.notApplied > 0;
    final replaceState = showDirection && showCount && state == 'Up to date';
    final summary = replaceState ? directionText(f) : state;
    final colors = MaxColors.of(context);
    final text = Theme.of(context).textTheme;
    final meta = text.bodySmall;
    final danger = meta!.copyWith(color: colors.danger);
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(Space.l),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Container(
                  width: 40,
                  height: 40,
                  alignment: Alignment.center,
                  decoration: BoxDecoration(
                    color: colors.raised,
                    borderRadius: BorderRadius.circular(Radii.field),
                  ),
                  child: LineIcon(
                    _stateIcon(summary),
                    size: 22,
                    semanticLabel: summary,
                  ),
                ),
                const SizedBox(width: Space.m),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(f.name, style: text.titleSmall),
                      const SizedBox(height: 2),
                      Text(summary, style: text.bodyMedium),
                      if (showDirection && !replaceState)
                        Text(directionText(f), style: meta),
                      if (f.conflicts > 0)
                        Text(
                          f.conflicts == 1
                              ? '1 conflict to resolve'
                              : '${f.conflicts} conflicts to resolve',
                          style: text.bodyMedium,
                        ),
                      const SizedBox(height: Space.xs),
                      if (f.peers.isNotEmpty)
                        Text(
                          'With: ${f.peers.map((p) => p.name).join(', ')}',
                          style: meta,
                        ),
                      Text(locationText(f.location), style: meta),
                      if (f.lastError != null)
                        Text('Last error: ${f.lastError}', style: danger),
                      for (final h in f.held)
                        Text('Held back: $h', style: meta),
                    ],
                  ),
                ),
              ],
            ),
            const SizedBox(height: Space.m),
            Wrap(
              spacing: Space.s,
              runSpacing: Space.s,
              children: [
                for (final a in _cardActions(context))
                  _CardButton(a: a, folderId: f.id),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

/// One button on a folder card. Its widget key is `<key>-<folder id>`.
class _CardAction {
  const _CardAction({
    required this.key,
    required this.icon,
    required this.label,
    required this.onPressed,
    this.tooltip,
  });

  final String key;
  final String icon;
  final String label;
  final VoidCallback onPressed;
  final String? tooltip;
}

class _CardButton extends StatelessWidget {
  const _CardButton({required this.a, required this.folderId});

  final _CardAction a;
  final String folderId;

  @override
  Widget build(BuildContext context) {
    final button = OutlinedButton.icon(
      key: Key('${a.key}-$folderId'),
      icon: LineIcon(a.icon, size: 20),
      label: Text(a.label),
      onPressed: a.onPressed,
    );
    final tip = a.tooltip;
    return tip == null ? button : Tooltip(message: tip, child: button);
  }
}

class _Actions extends StatelessWidget {
  const _Actions({required this.c});

  final AppController c;

  @override
  Widget build(BuildContext context) {
    final phone = c.host.isPhone;
    return ActionBar(
      children: [
        FilledButton.icon(
          key: const Key('add-folder'),
          icon: const LineIcon(LinePaths.folderPlus),
          label: const Text('Add folder'),
          onPressed: () async {
            try {
              // A PC names the folder and gets Documents/Syncmax/<name>; a
              // phone's picker opens at Documents/Syncmax (D26).
              final name = phone
                  ? await c.addFolder()
                  : await showAddFolder(context, c);
              if (name != null && context.mounted) {
                _say(context, 'Syncing $name');
              }
            } catch (e) {
              if (context.mounted) _say(context, errorText(e));
            }
          },
        ),
        if (!phone)
          OutlinedButton.icon(
            key: const Key('pair-phone'),
            icon: const LineIcon(LinePaths.qr),
            label: const Text('Pair a phone'),
            onPressed: c.folders.isEmpty
                ? null
                : () => Navigator.push(
                    context,
                    MaterialPageRoute(builder: (_) => PairShowPage(c: c)),
                  ),
          ),
        OutlinedButton.icon(
          key: const Key('join'),
          icon: const LineIcon(LinePaths.scan),
          label: Text(phone ? 'Join a PC folder' : 'Use a code'),
          onPressed: () => Navigator.push(
            context,
            MaterialPageRoute(builder: (_) => PairJoinPage(c: c)),
          ),
        ),
      ],
    );
  }
}

void _say(BuildContext context, String text) =>
    ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(text)));
