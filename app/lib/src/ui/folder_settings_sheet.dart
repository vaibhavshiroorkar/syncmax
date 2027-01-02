// A folder's settings (D25, docs/plans/folder-options.md): a bottom sheet
// from the folder card, one section per option.

import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../words.dart';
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
                locationText(f.location),
                style: text.bodySmall,
                overflow: TextOverflow.ellipsis,
              ),
              const SizedBox(height: Space.l),
              _AutoSync(c: c, f: f),
              _NetworkPower(c: c, f: f),
              _Direction(c: c, f: f),
              _Ignored(c: c, f: f),
              _History(c: c, f: f),
              _Folder(c: c, f: f),
            ],
          ),
        ),
      );
    },
  );
}

/// A titled group of settings in the sheet.
class _Section extends StatelessWidget {
  const _Section({super.key, required this.title, required this.children});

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

/// Live or paused, and "Sync now" for a paused folder or one that waits
/// for its network and power rules (D29).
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

  /// The folder is held: paused, or waiting for a rule.
  bool get _held => f.paused || f.waiting.isNotEmpty;

  String get _explain {
    if (f.paused) {
      return 'Nothing goes in or out for this folder on this device until '
          'you resume. Sync now runs one sync and keeps it paused.';
    }
    final wait = waitText(f.waiting);
    if (wait != null) {
      return '$wait. The folder resumes on its own once its network and '
          'power rules are met. Sync now runs one sync anyway.';
    }
    if (f.direction != SyncDirection.twoWay) {
      return widget.c.host.isPhone
          ? 'Sync runs while the app is open and about every 15 minutes in the background.'
          : 'Sync runs as soon as a file changes.';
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
            ? 'Synced in ${r.seconds.round()} s. The folder '
                  '${f.paused ? 'stays paused' : 'waits again'}.'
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
        if (_held) ...[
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

/// Network and power rules (D29): when this device syncs the folder. A
/// phone has all three; a PC has no mobile data, so it shows the metered
/// and charging rules (Windows marks a hotspot or capped Wi-Fi metered).
class _NetworkPower extends StatefulWidget {
  const _NetworkPower({required this.c, required this.f});

  final AppController c;
  final FolderInfo f;

  @override
  State<_NetworkPower> createState() => _NetworkPowerState();
}

class _NetworkPowerState extends State<_NetworkPower> {
  bool _busy = false;
  String? _error;

  FolderInfo get f => widget.f;

  Future<void> _set(FolderRules r) async {
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await widget.c.setRules(f, r);
    } catch (e) {
      if (mounted) setState(() => _error = errorText(e));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Widget _rule(
    String key,
    String title,
    String subtitle,
    bool value,
    FolderRules Function(bool) next,
  ) => SwitchListTile(
    key: Key('$key-${f.id}'),
    contentPadding: EdgeInsets.zero,
    title: Text(title),
    subtitle: Text(subtitle),
    value: value,
    onChanged: _busy || f.syncingOnce ? null : (v) => _set(next(v)),
  );

  @override
  Widget build(BuildContext context) {
    final phone = widget.c.host.isPhone;
    final r = f.rules;
    final text = Theme.of(context).textTheme;
    return _Section(
      key: const Key('network-section'),
      title: 'Network and power',
      children: [
        Text(
          'When this device syncs the folder. A folder that waits resumes on '
          'its own. Other devices keep their own rules.',
          style: text.bodySmall,
        ),
        // A PC shows this rule only if it was set (from the CLI).
        if (phone || r.noMobileData)
          _rule(
            'rule-mobile',
            'Not on mobile data',
            'Waits for Wi-Fi or a wired network. A hotspot counts as Wi-Fi.',
            r.noMobileData,
            (v) => FolderRules(
              noMobileData: v,
              noMetered: r.noMetered,
              onlyCharging: r.onlyCharging,
            ),
          ),
        _rule(
          'rule-metered',
          'Not on metered connections',
          phone
              ? 'Also waits on Wi-Fi that is metered, such as a hotspot.'
              : 'Waits while Windows marks the connection metered, such as '
                    'a phone hotspot or a capped Wi-Fi.',
          r.noMetered,
          (v) => FolderRules(
            noMobileData: r.noMobileData,
            noMetered: v,
            onlyCharging: r.onlyCharging,
          ),
        ),
        _rule(
          'rule-charging',
          'Only while charging',
          phone
              ? 'Waits while the phone runs on battery.'
              : 'Waits while a laptop runs on battery.',
          r.onlyCharging,
          (v) => FolderRules(
            noMobileData: r.noMobileData,
            noMetered: r.noMetered,
            onlyCharging: v,
          ),
        ),
        if (_error != null) ...[
          const SizedBox(height: Space.s),
          Note(danger: true, child: Text(_error!)),
        ],
      ],
    );
  }
}

String directionText(FolderInfo f, {bool includeMode = true}) {
  final details = [
    if (includeMode && f.direction == SyncDirection.sendOnly) 'Send only',
    if (includeMode && f.direction == SyncDirection.receiveOnly) 'Receive only',
    if (f.notApplied > 0) '${f.notApplied} skipped',
    if (f.notSent > 0) '${f.notSent} changed here, not sent',
  ];
  return details.join(', ');
}

class _Direction extends StatefulWidget {
  const _Direction({required this.c, required this.f});
  final AppController c;
  final FolderInfo f;

  @override
  State<_Direction> createState() => _DirectionState();
}

class _DirectionState extends State<_Direction> {
  bool busy = false;
  String? error;
  FolderInfo get f => widget.f;

  Future<void> _run(Future<void> Function() action) async {
    setState(() {
      busy = true;
      error = null;
    });
    try {
      await action();
      await widget.c.refresh();
    } catch (e) {
      if (mounted) setState(() => error = errorText(e));
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  Future<bool> _confirm(String title, String body, String button) async {
    final yes = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(title),
        content: Text(body),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            key: const Key('direction-confirm'),
            onPressed: () => Navigator.pop(context, true),
            child: Text(button),
          ),
        ],
      ),
    );
    return yes == true && mounted;
  }

  Future<void> _set(SyncDirection mode, {bool keep = false}) async {
    if (f.direction == SyncDirection.receiveOnly && mode != f.direction) {
      if (!await _confirm(
        'Share local changes?',
        'This device will send its local edits and deletions to other devices.'
            '${f.keepDeleted && mode == SyncDirection.twoWay ? ' Files deleted elsewhere will move to history here.' : ''}',
        'Share changes',
      )) {
        return;
      }
    } else if (f.keepDeleted && !keep) {
      if (!await _confirm(
        'Apply deletions?',
        'Files already deleted elsewhere will move to history here when this folder syncs.',
        'Apply deletions',
      )) {
        return;
      }
    }
    await _run(
      () => widget.c.app.setDirection(
        folderId: f.id,
        direction: mode,
        keepDeleted: keep,
      ),
    );
  }

  Future<void> _agree() async {
    final send = f.direction == SyncDirection.sendOnly;
    final ok = send
        ? await _confirm(
            'Make the others match this device?',
            'Other devices will replace their edits and remove files that only exist there. They will keep those files in history first.',
            'Make them match',
          )
        : await _confirm(
            'Undo my changes here?',
            'Local edits and additions will move to history, including edits to files deleted elsewhere. Shared files return when a copy is available.',
            'Undo changes',
          );
    if (!ok) return;
    await _run(
      () => send
          ? widget.c.app.pushMine(folderId: f.id)
          : widget.c.app.undoLocal(folderId: f.id),
    );
  }

  @override
  Widget build(BuildContext context) {
    final disabled = busy || f.syncingOnce;
    final send = f.direction == SyncDirection.sendOnly;
    final receive = f.direction == SyncDirection.receiveOnly;
    final explanation = switch (f.direction) {
      SyncDirection.twoWay => 'Changes sync in both directions.',
      SyncDirection.sendOnly =>
        'This device sends changes and skips changes from other devices.',
      SyncDirection.receiveOnly =>
        'Changes from other devices come in. Edits here stay on this device.',
    };
    return _Section(
      title: 'Direction',
      children: [
        ChoiceTrack<SyncDirection>(
          value: f.direction,
          onChanged: disabled ? null : _set,
          options: const [
            Choice(SyncDirection.twoWay, 'Two-way'),
            Choice(SyncDirection.sendOnly, 'Send only'),
            Choice(SyncDirection.receiveOnly, 'Receive only'),
          ],
        ),
        const SizedBox(height: Space.s),
        Text(explanation, style: Theme.of(context).textTheme.bodySmall),
        if (receive)
          SwitchListTile(
            contentPadding: EdgeInsets.zero,
            title: const Text('Keep files deleted elsewhere'),
            value: f.keepDeleted,
            onChanged: disabled ? null : (v) => _set(f.direction, keep: v),
          ),
        if (send || receive) ...[
          const SizedBox(height: Space.s),
          if (f.notSent > 0 || f.notApplied > 0)
            Text(
              directionText(f, includeMode: false),
              style: Theme.of(context).textTheme.bodySmall,
            ),
          const SizedBox(height: Space.s),
          Align(
            alignment: Alignment.centerLeft,
            child: OutlinedButton(
              key: const Key('direction-action'),
              onPressed: disabled || (send ? f.notApplied == 0 : f.notSent == 0)
                  ? null
                  : _agree,
              child: Text(
                send
                    ? 'Make the others match this device'
                    : 'Undo my changes here',
              ),
            ),
          ),
        ],
        if (error != null) Note(danger: true, child: Text(error!)),
      ],
    );
  }
}

/// What the count line says about ignored items, or null for nothing.
String? ignoredText(FolderInfo f) {
  final parts = [
    if (f.ignored > 0)
      '${f.ignored} ${f.ignored == 1 ? 'item' : 'items'} left out here',
    if (f.ignoredIncoming > 0)
      '${f.ignoredIncoming} ${f.ignoredIncoming == 1 ? 'change' : 'changes'} '
          'from other devices not applied',
  ];
  return parts.isEmpty ? null : parts.join(', ');
}

/// Ignore patterns (D28): the system junk switch and the user's own
/// patterns, in gitignore syntax. They belong to this device only.
class _Ignored extends StatefulWidget {
  const _Ignored({required this.c, required this.f});
  final AppController c;
  final FolderInfo f;

  @override
  State<_Ignored> createState() => _IgnoredState();
}

class _IgnoredState extends State<_Ignored> {
  final _new = TextEditingController();
  bool _busy = false;
  String? _error;

  FolderInfo get f => widget.f;

  @override
  void dispose() {
    _new.dispose();
    super.dispose();
  }

  Future<void> _save(List<String> patterns, bool defaults) async {
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await widget.c.app.setIgnores(
        folderId: f.id,
        patterns: patterns,
        defaults: defaults,
      );
      _new.clear();
      await widget.c.refresh();
    } catch (e) {
      if (mounted) setState(() => _error = errorText(e));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  void _add() {
    final p = _new.text.trim();
    if (p.isEmpty || f.ignorePatterns.contains(p)) return;
    _save([...f.ignorePatterns, p], f.ignoreDefaults);
  }

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final count = ignoredText(f);
    final off = _busy || f.syncingOnce;
    return _Section(
      key: const Key('ignore-section'),
      title: 'Ignored files',
      children: [
        Text(
          'Matching files stay on this device and are not synced. Other '
          'devices keep their own list.',
          style: text.bodySmall,
        ),
        SwitchListTile(
          key: Key('ignore-defaults-${f.id}'),
          contentPadding: EdgeInsets.zero,
          title: const Text('Skip system files'),
          subtitle: const Text(
            '.DS_Store, Thumbs.db, desktop.ini, Office lock files',
          ),
          value: f.ignoreDefaults,
          onChanged: off ? null : (v) => _save(f.ignorePatterns, v),
        ),
        for (final (i, p) in f.ignorePatterns.indexed)
          ListTile(
            contentPadding: EdgeInsets.zero,
            dense: true,
            title: Text(p),
            trailing: IconButton(
              key: Key('ignore-remove-$i'),
              tooltip: 'Remove $p',
              icon: const LineIcon(LinePaths.close, size: 18),
              onPressed: off
                  ? null
                  : () => _save(
                      [...f.ignorePatterns]..removeAt(i),
                      f.ignoreDefaults,
                    ),
            ),
          ),
        Row(
          children: [
            Expanded(
              child: TextField(
                key: const Key('ignore-new'),
                controller: _new,
                enabled: !off,
                decoration: const InputDecoration(
                  labelText: 'Add a pattern',
                  hintText: 'node_modules/ or *.tmp',
                ),
                onSubmitted: (_) => _add(),
              ),
            ),
            const SizedBox(width: Space.s),
            IconButton(
              key: const Key('ignore-add'),
              tooltip: 'Add pattern',
              icon: const LineIcon(LinePaths.plus, size: 20),
              onPressed: off ? null : _add,
            ),
          ],
        ),
        const SizedBox(height: Space.s),
        Text(
          'Patterns work as in .gitignore: *.tmp anywhere, /build at the top '
          'only, logs/ for folders, !keep.tmp to take a file back. Case is '
          'ignored.',
          style: text.bodySmall,
        ),
        if (count != null) ...[
          const SizedBox(height: Space.s),
          Text(count, key: const Key('ignore-count'), style: text.bodySmall),
        ],
        if (_error != null) ...[
          const SizedBox(height: Space.s),
          Note(danger: true, child: Text(_error!)),
        ],
      ],
    );
  }
}

/// How long and how much history this device keeps, and "Empty
/// history" (D31). Each device keeps its own.
class _History extends StatefulWidget {
  const _History({required this.c, required this.f});

  final AppController c;
  final FolderInfo f;

  @override
  State<_History> createState() => _HistoryState();
}

const _gib = 1 << 30;

class _HistoryState extends State<_History> {
  bool _busy = false;

  /// Bumped after each change or cancel, so the dropdowns show the saved
  /// value again: a form field keeps the value the user picked.
  int _round = 0;
  String? _error;
  String? _result;

  FolderInfo get f => widget.f;

  static String daysText(int? days) => switch (days) {
    null => 'Forever',
    1 => '1 day',
    365 => '1 year',
    final d => '$d days',
  };

  static String limitText(int? bytes) => switch (bytes) {
    null => 'No limit',
    final b when b % _gib == 0 => '${b ~/ _gib} GB',
    final b => sizeText(b),
  };

  /// The change may remove kept versions now.
  bool _shrinks(int? days, int? max) {
    final shorter =
        days != null &&
        (f.historyKeepDays == null || days < f.historyKeepDays!);
    final smaller =
        max != null && (f.historyMaxBytes == null || max < f.historyMaxBytes!);
    return f.historyVersions > 0 && (shorter || smaller);
  }

  Future<bool> _confirm(String title, String body, String button) async {
    final yes = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(title),
        content: Text(body),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            key: const Key('history-confirm'),
            onPressed: () => Navigator.pop(context, true),
            child: Text(button),
          ),
        ],
      ),
    );
    return yes == true && mounted;
  }

  Future<void> _run(Future<int> Function() action) async {
    setState(() {
      _busy = true;
      _error = null;
      _result = null;
    });
    try {
      final gone = await action();
      if (mounted && gone > 0) {
        setState(
          () => _result = gone == 1
              ? 'Removed 1 kept version.'
              : 'Removed $gone kept versions.',
        );
      }
    } catch (e) {
      if (mounted) setState(() => _error = errorText(e));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _set(int? days, int? max) async {
    try {
      if (_shrinks(days, max) &&
          !await _confirm(
            'Remove older versions now?',
            'Kept versions older than ${daysText(days).toLowerCase()}'
                '${max == null ? '' : ', or past ${limitText(max)} in all,'} '
                'are removed from this device. Versions kept for less than a '
                'day stay. Other devices keep their own history.',
            'Remove',
          )) {
        return;
      }
      await _run(
        () => widget.c.setHistorySettings(f, keepDays: days, maxBytes: max),
      );
    } finally {
      if (mounted) setState(() => _round++);
    }
  }

  Future<void> _empty() async {
    if (!await _confirm(
      'Empty the history of ${f.name}?',
      'Removes ${f.historyVersions} kept '
          '${f.historyVersions == 1 ? 'version' : 'versions'} '
          '(${sizeText(f.historyBytes)}) from this device. They cannot be '
          'restored afterwards. Files in the folder stay, and other devices '
          'keep their own history.',
      'Empty history',
    )) {
      return;
    }
    await _run(() => widget.c.emptyHistory(f));
  }

  /// [current] joins the choices when the CLI set a value the list lacks.
  List<DropdownMenuItem<int?>> _items(
    List<int?> choices,
    int? current,
    String Function(int?) label,
  ) => [
    for (final v in {...choices, current})
      DropdownMenuItem(value: v, child: Text(label(v))),
  ];

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final kept = f.historyVersions == 0
        ? 'Nothing kept yet.'
        : '${f.historyVersions} '
              '${f.historyVersions == 1 ? 'version' : 'versions'}, '
              '${sizeText(f.historyBytes)} kept on this device.';
    final locked = _busy || f.syncingOnce;
    return _Section(
      key: const Key('history-section'),
      title: 'History',
      children: [
        Text(
          'Files replaced or deleted here are kept so you can restore them. '
          'Other devices keep their own history.',
          style: text.bodySmall,
        ),
        const SizedBox(height: Space.s),
        Text(kept, key: const Key('history-kept')),
        const SizedBox(height: Space.m),
        KeyedSubtree(
          key: ValueKey('history-days-$_round'),
          child: DropdownButtonFormField<int?>(
            key: Key('history-days-${f.id}'),
            initialValue: f.historyKeepDays,
            decoration: const InputDecoration(labelText: 'Keep versions for'),
            items: _items(
              const [7, 30, 90, 365, null],
              f.historyKeepDays,
              daysText,
            ),
            onChanged: locked
                ? null
                : (v) {
                    if (v != f.historyKeepDays) _set(v, f.historyMaxBytes);
                  },
          ),
        ),
        const SizedBox(height: Space.m),
        KeyedSubtree(
          key: ValueKey('history-limit-$_round'),
          child: DropdownButtonFormField<int?>(
            key: Key('history-limit-${f.id}'),
            initialValue: f.historyMaxBytes,
            decoration: const InputDecoration(
              labelText: 'Size limit',
              helperText:
                  'Oldest versions go first. A version kept for less '
                  'than a day stays.',
              helperMaxLines: 2,
            ),
            items: _items(
              const [null, _gib, 5 * _gib, 10 * _gib, 50 * _gib],
              f.historyMaxBytes,
              limitText,
            ),
            onChanged: locked
                ? null
                : (v) {
                    if (v != f.historyMaxBytes) _set(f.historyKeepDays, v);
                  },
          ),
        ),
        const SizedBox(height: Space.s),
        Align(
          alignment: Alignment.centerLeft,
          child: TextButton(
            key: Key('history-empty-${f.id}'),
            onPressed: locked || f.historyVersions == 0 ? null : _empty,
            child: Text(
              'Empty history',
              style: TextStyle(
                color: locked || f.historyVersions == 0
                    ? null
                    : Theme.of(context).colorScheme.error,
              ),
            ),
          ),
        ),
        if (_result != null)
          Text(
            _result!,
            key: const Key('history-result'),
            style: text.bodySmall,
          ),
        if (_error != null) ...[
          const SizedBox(height: Space.s),
          Note(danger: true, child: Text(_error!)),
        ],
      ],
    );
  }
}

class _Folder extends StatelessWidget {
  const _Folder({required this.c, required this.f});

  final AppController c;
  final FolderInfo f;

  Future<void> _edit(BuildContext context, {required bool remove}) async {
    final navigator = Navigator.of(context);
    final sheet = ModalRoute.of(context);
    var name = f.name;
    String? error;
    var busy = false;
    final saved = await showDialog<bool>(
      context: context,
      barrierDismissible: false,
      builder: (dialog) => StatefulBuilder(
        builder: (context, update) {
          Future<void> save() async {
            update(() => busy = true);
            try {
              if (remove) {
                await c.removeFolder(f);
              } else {
                await c.renameFolder(f, name.trim());
              }
              if (context.mounted) Navigator.pop(context, true);
            } catch (e) {
              if (context.mounted) {
                update(() {
                  busy = false;
                  error = errorText(e);
                });
              }
            }
          }

          return PopScope(
            canPop: !busy,
            child: AlertDialog(
              scrollable: true,
              title: Text(
                remove ? 'Remove ${f.name} from this device?' : 'Rename folder',
              ),
              content: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: [
                  Text(
                    remove
                        ? 'Sync stops here. Files stay on this device and on other devices. Pair again to sync this folder here.'
                        : 'Only the name in Syncmax on this device changes. The folder stays in place.',
                  ),
                  if (!remove) ...[
                    const SizedBox(height: Space.m),
                    TextFormField(
                      key: const Key('folder-name'),
                      autofocus: true,
                      enabled: !busy,
                      initialValue: name,
                      decoration: const InputDecoration(
                        labelText: 'Folder name',
                      ),
                      onChanged: (value) => update(() => name = value),
                    ),
                  ],
                  if (error != null)
                    Text(
                      error!,
                      style: TextStyle(
                        color: Theme.of(context).colorScheme.error,
                      ),
                    ),
                ],
              ),
              actions: [
                TextButton(
                  onPressed: busy ? null : () => Navigator.pop(context),
                  child: const Text('Cancel'),
                ),
                FilledButton(
                  key: const Key('folder-confirm'),
                  onPressed:
                      busy ||
                          (!remove &&
                              (name.trim().isEmpty || name.trim() == f.name))
                      ? null
                      : save,
                  child: Text(remove ? 'Remove' : 'Save'),
                ),
              ],
            ),
          );
        },
      ),
    );
    if (saved == true && remove && sheet?.isCurrent == true) navigator.pop();
  }

  String _status(PeerInfo p) {
    if (p.connected) {
      return p.caughtUp ? 'Connected, up to date' : 'Connected, syncing';
    }
    return p.lastSeenMs == 0
        ? 'No contact recorded'
        : 'Last seen ${whenText(p.lastSeenMs)}';
  }

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return _Section(
      key: const Key('folder-section'),
      title: 'Folder',
      children: [
        Text('Shared with', style: text.bodySmall),
        if (f.peers.isEmpty) const Text('No other devices'),
        for (final p in f.peers)
          Padding(
            padding: const EdgeInsets.only(top: Space.s),
            child: Row(
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        '${p.name} (${p.id.substring(0, p.id.length.clamp(0, 8))})',
                      ),
                      Text(_status(p), style: text.bodySmall),
                    ],
                  ),
                ),
                TextButton(
                  key: Key('device-remove-${p.id}'),
                  onPressed: f.syncingOnce
                      ? null
                      : () => showDialog<void>(
                          context: context,
                          barrierDismissible: false,
                          builder: (_) => _RemoveDevice(c: c, f: f, p: p),
                        ),
                  child: const Text('Remove'),
                ),
              ],
            ),
          ),
        const SizedBox(height: Space.m),
        Wrap(
          spacing: Space.s,
          runSpacing: Space.s,
          children: [
            OutlinedButton(
              key: const Key('folder-rename'),
              onPressed: f.syncingOnce
                  ? null
                  : () => _edit(context, remove: false),
              child: const Text('Rename'),
            ),
            TextButton(
              key: const Key('folder-remove'),
              onPressed: f.syncingOnce
                  ? null
                  : () => _edit(context, remove: true),
              child: Text(
                'Remove from this device',
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            ),
          ],
        ),
      ],
    );
  }
}

/// Asks before a device is taken out of a folder (D62).
class _RemoveDevice extends StatefulWidget {
  const _RemoveDevice({required this.c, required this.f, required this.p});

  final AppController c;
  final FolderInfo f;
  final PeerInfo p;

  @override
  State<_RemoveDevice> createState() => _RemoveDeviceState();
}

class _RemoveDeviceState extends State<_RemoveDevice> {
  bool busy = false;
  String? error;

  Future<void> _remove() async {
    setState(() => busy = true);
    try {
      await widget.c.removeDevice(widget.f, widget.p);
      if (mounted) Navigator.pop(context);
    } catch (e) {
      if (!mounted) return;
      setState(() {
        busy = false;
        error = errorText(e);
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    return PopScope(
      canPop: !busy,
      child: AlertDialog(
        scrollable: true,
        title: Text('Remove ${widget.p.name} from ${widget.f.name}?'),
        content: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            const Text(
              'It gets nothing new from this folder and cannot change it. '
              'It keeps the files it already has.',
            ),
            const SizedBox(height: Space.m),
            const Text(
              'Your other devices are told when they connect. Until then, or '
              'with a Syncmax older than 0.2.31, they still sync with it.',
            ),
            if (error != null) ...[
              const SizedBox(height: Space.m),
              Text(
                error!,
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            ],
          ],
        ),
        actions: [
          TextButton(
            onPressed: busy ? null : () => Navigator.pop(context),
            child: const Text('Cancel'),
          ),
          FilledButton(
            key: const Key('device-confirm'),
            onPressed: busy ? null : _remove,
            child: const Text('Remove'),
          ),
        ],
      ),
    );
  }
}
