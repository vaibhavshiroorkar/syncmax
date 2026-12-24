// The app's settings (docs/plans/app-settings.md): one page from the home
// screen's app bar, one group per section. A folder's own options stay in
// its settings sheet.

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../rust/api/app.dart';
import '../updates.dart';
import '../words.dart';
import 'diagnostics_page.dart';
import 'line_icon.dart';
import 'parts.dart';
import 'theme.dart';

/// The Flutter theme mode for the theme the user picked (G3).
ThemeMode themeMode(AppTheme t) => switch (t) {
  AppTheme.system => ThemeMode.system,
  AppTheme.light => ThemeMode.light,
  AppTheme.dark => ThemeMode.dark,
};

class SettingsPage extends StatelessWidget {
  const SettingsPage({super.key, required this.c});

  final AppController c;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: c,
    builder: (context, _) => Scaffold(
      appBar: const ColumnAppBar(title: Text('Settings')),
      body: PageList(
        children: [
          if (c.device != null) _ThisDevice(c: c, d: c.device!),
          _Appearance(c: c),
          if (c.startup != null) _Startup(c: c, s: c.startup!),
          _Notifications(c: c),
          const _Privacy(),
          _Help(c: c),
          _About(c: c),
          _Reset(c: c),
        ],
      ),
    ),
  );
}

/// A titled card of settings.
class _Group extends StatelessWidget {
  const _Group({super.key, required this.title, required this.children});

  final String title;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: Space.l),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SectionTitle(title),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(Space.l),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: children,
            ),
          ),
        ),
      ],
    ),
  );
}

/// G1: the device's name, its ID, and how other devices reach it.
class _ThisDevice extends StatelessWidget {
  const _ThisDevice({required this.c, required this.d});

  final AppController c;
  final DeviceInfo d;

  Future<void> _rename(BuildContext context) async {
    var name = d.name;
    String? error;
    var busy = false;
    await showDialog<void>(
      context: context,
      barrierDismissible: false,
      builder: (_) => StatefulBuilder(
        builder: (context, update) {
          Future<void> save() async {
            update(() => busy = true);
            try {
              await c.renameDevice(name.trim());
              if (context.mounted) Navigator.pop(context);
            } catch (e) {
              if (context.mounted) {
                update(() {
                  busy = false;
                  error = errorText(e);
                });
              }
            }
          }

          final changed = name.trim().isNotEmpty && name.trim() != d.name;
          return PopScope(
            canPop: !busy,
            child: AlertDialog(
              scrollable: true,
              title: const Text('Rename this device'),
              content: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: [
                  const Text(
                    'Devices you pair from now on see the new name. '
                    'Devices paired before keep the name they know.',
                  ),
                  const SizedBox(height: Space.m),
                  TextFormField(
                    key: const Key('device-name'),
                    autofocus: true,
                    enabled: !busy,
                    initialValue: name,
                    decoration: const InputDecoration(labelText: 'Device name'),
                    onChanged: (v) => update(() => name = v),
                  ),
                  if (error != null)
                    Text(
                      error!,
                      key: const Key('device-error'),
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
                  key: const Key('device-confirm'),
                  onPressed: busy || !changed ? null : save,
                  child: const Text('Save'),
                ),
              ],
            ),
          );
        },
      ),
    );
  }

  Future<void> _copyId(BuildContext context) async {
    await Clipboard.setData(ClipboardData(text: d.id));
    if (context.mounted) _say(context, 'Device ID copied');
  }

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return _Group(
      key: const Key('device-section'),
      title: 'This device',
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                d.name,
                key: const Key('device-shown-name'),
                style: text.titleSmall,
              ),
            ),
            OutlinedButton(
              key: const Key('device-rename'),
              onPressed: () => _rename(context),
              child: const Text('Rename'),
            ),
          ],
        ),
        const SizedBox(height: Space.m),
        Text('Device ID', style: text.bodySmall),
        Row(
          children: [
            Expanded(
              child: SelectableText(
                d.id,
                key: const Key('device-id'),
                style: text.bodyMedium,
              ),
            ),
            IconButton(
              key: const Key('device-id-copy'),
              tooltip: 'Copy device ID',
              icon: const LineIcon(LinePaths.copies, size: 20),
              onPressed: () => _copyId(context),
            ),
          ],
        ),
        const SizedBox(height: Space.s),
        Text(
          d.listens
              ? 'Your other devices reach this one on port ${d.port}.'
              : 'This device connects to your PC; it does not wait for '
                    'connections.',
          style: text.bodySmall,
        ),
      ],
    );
  }
}

/// G3: light, dark or as the system says.
class _Appearance extends StatelessWidget {
  const _Appearance({required this.c});

  final AppController c;

  Future<void> _set(BuildContext context, AppTheme t) async {
    try {
      await c.setTheme(t);
    } catch (e) {
      if (context.mounted) _say(context, errorText(e));
    }
  }

  @override
  Widget build(BuildContext context) => _Group(
    key: const Key('appearance-section'),
    title: 'Appearance',
    children: [
      ChoiceTrack<AppTheme>(
        value: c.settings.theme,
        options: const [
          Choice(AppTheme.system, 'System', key: Key('theme-system')),
          Choice(AppTheme.light, 'Light', key: Key('theme-light')),
          Choice(AppTheme.dark, 'Dark', key: Key('theme-dark')),
        ],
        onChanged: (t) => _set(context, t),
      ),
      const SizedBox(height: Space.s),
      Text(
        'Text size follows the system setting.',
        style: Theme.of(context).textTheme.bodySmall,
      ),
    ],
  );
}

/// G4 (Windows): start at sign-in, in the tray or not, and what the
/// window's close button does.
class _Startup extends StatelessWidget {
  const _Startup({required this.c, required this.s});

  final AppController c;
  final StartupInfo s;

  Future<void> _do(BuildContext context, Future<void> Function() f) async {
    try {
      await f();
    } catch (e) {
      if (context.mounted) _say(context, errorText(e));
    }
  }

  @override
  Widget build(BuildContext context) => _Group(
    key: const Key('startup-section'),
    title: 'Startup and tray',
    children: [
      SwitchListTile(
        key: const Key('start-with-windows'),
        contentPadding: EdgeInsets.zero,
        title: const Text('Start Syncmax when you sign in to Windows'),
        value: s.enabled,
        onChanged: (on) => _do(
          context,
          () => c.setStartup(on: on, minimised: on && s.minimised),
        ),
      ),
      SwitchListTile(
        key: const Key('start-minimised'),
        contentPadding: EdgeInsets.zero,
        title: const Text('Start in the notification area'),
        subtitle: const Text('No window opens; the tray icon shows it.'),
        value: s.enabled && s.minimised,
        onChanged: s.enabled
            ? (m) => _do(context, () => c.setStartup(on: true, minimised: m))
            : null,
      ),
      SwitchListTile(
        key: const Key('close-to-tray'),
        contentPadding: EdgeInsets.zero,
        title: const Text('Keep syncing when the window is closed'),
        subtitle: Text(
          c.settings.closeToTray
              ? 'Closing the window leaves Syncmax in the notification area. '
                    'Quit from the tray icon to stop.'
              : 'Closing the window quits Syncmax and stops syncing.',
        ),
        value: c.settings.closeToTray,
        onChanged: (on) => _do(context, () => c.setCloseToTray(on)),
      ),
    ],
  );
}

/// G5: which news makes a system notification.
class _Notifications extends StatelessWidget {
  const _Notifications({required this.c});

  final AppController c;

  Future<void> _do(BuildContext context, Future<void> Function() f) async {
    try {
      await f();
    } catch (e) {
      if (context.mounted) _say(context, errorText(e));
    }
  }

  @override
  Widget build(BuildContext context) {
    final s = c.settings;
    Widget kind(
      String key,
      String title,
      bool value,
      Future<void> Function(bool on) set, {
      String? subtitle,
    }) => SwitchListTile(
      key: Key(key),
      contentPadding: EdgeInsets.zero,
      title: Text(title),
      subtitle: subtitle == null ? null : Text(subtitle),
      value: value,
      onChanged: (on) => _do(context, () => set(on)),
    );
    return _Group(
      key: const Key('notifications-section'),
      title: 'Notifications',
      children: [
        if (c.notificationsAllowed == false) ...[
          const Text(
            'Android does not let Syncmax show notifications.',
            key: Key('notifications-off'),
          ),
          const SizedBox(height: Space.s),
          OutlinedButton(
            key: const Key('notifications-allow'),
            onPressed: () => _do(context, c.allowNotifications),
            child: const Text('Allow notifications'),
          ),
          const SizedBox(height: Space.s),
        ],
        kind(
          'notify-conflicts',
          'A new conflict',
          s.notifyConflicts,
          (on) => c.setNotify(conflicts: on),
        ),
        kind(
          'notify-stopped',
          'A folder stopped syncing',
          s.notifyStopped,
          (on) => c.setNotify(stopped: on),
        ),
        kind(
          'notify-approval',
          'Many changes held back',
          s.notifyApproval,
          (on) => c.setNotify(approval: on),
          subtitle:
              'When other devices would replace or delete a large part of a '
              'folder at once.',
        ),
        kind(
          'notify-first-sync',
          'A new folder is in sync',
          s.notifyFirstSync,
          (on) => c.setNotify(firstSync: on),
        ),
        const SizedBox(height: Space.xs),
        Text(
          'None appear while you have Syncmax open in front of you.',
          style: Theme.of(context).textTheme.bodySmall,
        ),
      ],
    );
  }
}

/// G10: what to send with a bug report, and where.
class _Help extends StatelessWidget {
  const _Help({required this.c});

  final AppController c;

  Future<void> _do(BuildContext context, Future<void> Function() f) async {
    try {
      await f();
    } catch (e) {
      if (context.mounted) _say(context, errorText(e));
    }
  }

  @override
  Widget build(BuildContext context) => _Group(
    key: const Key('help-section'),
    title: 'Help',
    children: [
      const Text(
        'A diagnostic report helps to find a bug. It has no names, paths or '
        'keys in it, and nothing is sent until you attach it yourself.',
      ),
      const SizedBox(height: Space.m),
      Wrap(
        spacing: Space.s,
        runSpacing: Space.s,
        children: [
          OutlinedButton(
            key: const Key('diagnostics'),
            onPressed: () => Navigator.push(
              context,
              MaterialPageRoute<void>(builder: (_) => DiagnosticsPage(c: c)),
            ),
            child: const Text('Diagnostic report'),
          ),
          TextButton(
            key: const Key('report-bug'),
            onPressed: () => _do(context, () => c.host.openLink(newIssueUrl)),
            child: const Text('Report a bug'),
          ),
          // A phone keeps the log where no file manager can go.
          if (!c.host.isPhone)
            TextButton(
              key: const Key('open-logs'),
              onPressed: () => _do(
                context,
                () => c.host.open(c.app.homeDir(), 'logs', dir: true),
              ),
              child: const Text('Open log folder'),
            ),
        ],
      ),
      const SizedBox(height: Space.s),
      Text(
        c.host.isPhone
            ? 'Bug reports are public.'
            : 'Bug reports are public. The log folder has file and folder '
                  'names in it: attach the diagnostic report instead.',
        style: Theme.of(context).textTheme.bodySmall,
      ),
    ],
  );
}

/// G11: what Syncmax sends and to whom.
class _Privacy extends StatelessWidget {
  const _Privacy();

  @override
  Widget build(BuildContext context) => const _Group(
    key: Key('privacy-section'),
    title: 'Privacy',
    children: [
      Text(
        'Syncmax has no account and collects no usage data. Your devices '
        'connect to each other directly over an encrypted link; no '
        'Syncmax server sees your files or your folder list.',
      ),
      SizedBox(height: Space.s),
      Text(
        'Once a day Syncmax asks GitHub which version is the latest. GitHub '
        'sees your internet address, as any website does, and nothing about '
        'your files. You can turn this off under About.',
      ),
    ],
  );
}

/// G9: this version, what is new in it, the update check and the
/// licenses of what Syncmax is built from.
class _About extends StatelessWidget {
  const _About({required this.c});

  final AppController c;

  Future<void> _do(BuildContext context, Future<void> Function() f) async {
    try {
      await f();
    } catch (e) {
      if (context.mounted) _say(context, errorText(e));
    }
  }

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final version = c.app.version();
    final update = c.update;
    return _Group(
      key: const Key('about-section'),
      title: 'About',
      children: [
        Text(
          'Syncmax $version',
          key: const Key('about-version'),
          style: text.titleSmall,
        ),
        const SizedBox(height: Space.xs),
        Text(
          updateText(
            checking: c.checkingUpdate,
            problem: c.updateProblem,
            update: update,
            checkedMs: c.settings.updateCheckedMs,
          ),
          key: const Key('update-state'),
          style: text.bodySmall,
        ),
        const SizedBox(height: Space.m),
        Wrap(
          spacing: Space.s,
          runSpacing: Space.s,
          children: [
            if (update != null)
              FilledButton(
                key: const Key('about-get'),
                onPressed: () =>
                    _do(context, () => c.host.openLink(releasePage(update))),
                child: const Text('Get the update'),
              ),
            OutlinedButton(
              key: const Key('update-check'),
              onPressed: c.checkingUpdate ? null : c.checkUpdateNow,
              child: const Text('Check now'),
            ),
            TextButton(
              key: const Key('whats-new'),
              onPressed: () =>
                  _do(context, () => c.host.openLink(releasePage(version))),
              child: const Text('What\'s new'),
            ),
            TextButton(
              key: const Key('licenses'),
              onPressed: () => showLicensePage(
                context: context,
                applicationName: 'Syncmax',
                applicationVersion: version,
              ),
              child: const Text('Licenses'),
            ),
          ],
        ),
        const SizedBox(height: Space.s),
        SwitchListTile(
          key: const Key('check-updates'),
          contentPadding: EdgeInsets.zero,
          title: const Text('Check for updates once a day'),
          subtitle: const Text(
            'Syncmax tells you on the home screen. It installs nothing by '
            'itself.',
          ),
          value: c.settings.checkUpdates,
          onChanged: (on) => _do(context, () => c.setCheckUpdates(on)),
        ),
      ],
    );
  }
}

/// G15: leave every folder, or erase Syncmax from this device. Files in
/// folders are never deleted.
class _Reset extends StatelessWidget {
  const _Reset({required this.c});

  final AppController c;

  /// Ask with [title] and [body]; true if the user chose [action].
  Future<bool> _ask(
    BuildContext context, {
    required String title,
    required String body,
    required String action,
    required Key key,
  }) async =>
      await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          scrollable: true,
          title: Text(title),
          content: Text(body),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const Text('Cancel'),
            ),
            FilledButton(
              key: key,
              style: FilledButton.styleFrom(
                backgroundColor: MaxColors.of(context).danger,
              ),
              onPressed: () => Navigator.pop(context, true),
              child: Text(action),
            ),
          ],
        ),
      ) ==
      true;

  Future<void> _leaveAll(BuildContext context) async {
    final n = c.folders.length;
    final ok = await _ask(
      context,
      title: n == 1
          ? 'Stop syncing your folder here?'
          : 'Stop syncing all $n folders here?',
      body:
          'Files stay on this device and on your other devices. Pair '
          'again to sync a folder here.',
      action: 'Leave all',
      key: const Key('leave-confirm'),
    );
    if (!ok || !context.mounted) return;
    try {
      final left = await c.leaveAllFolders();
      if (context.mounted) {
        _say(context, left == 1 ? 'Left 1 folder' : 'Left $left folders');
      }
    } catch (e) {
      if (context.mounted) _say(context, errorText(e));
    }
  }

  /// Two questions, as the plan asks: what erasing means, then a last
  /// chance.
  Future<void> _erase(BuildContext context) async {
    final first = await _ask(
      context,
      title: 'Erase Syncmax from this device?',
      body:
          'This removes the device ID, its pairings, the folder list and '
          'the settings. Files in your folders stay, with the history '
          'kept in each one. Your other devices keep their files and '
          'stop syncing with this one. You then set Syncmax up here as a '
          'new device.',
      action: 'Continue',
      key: const Key('erase-continue'),
    );
    if (!first || !context.mounted) return;
    final sure = await _ask(
      context,
      title: 'Erase now?',
      body: 'This cannot be undone.',
      action: 'Erase',
      key: const Key('erase-confirm'),
    );
    if (!sure || !context.mounted) return;
    final navigator = Navigator.of(context);
    try {
      await c.eraseDevice();
      // The first route shows setup now that the device is not set up.
      navigator.popUntil((r) => r.isFirst);
    } catch (e) {
      if (context.mounted) _say(context, errorText(e));
    }
  }

  @override
  Widget build(BuildContext context) {
    final danger = TextButton.styleFrom(
      foregroundColor: MaxColors.of(context).danger,
    );
    final text = Theme.of(context).textTheme;
    return _Group(
      key: const Key('reset-section'),
      title: 'Reset',
      children: [
        Text(
          'Neither option deletes files in your folders.',
          style: text.bodySmall,
        ),
        const SizedBox(height: Space.s),
        Wrap(
          spacing: Space.s,
          runSpacing: Space.s,
          children: [
            TextButton(
              key: const Key('leave-all'),
              style: danger,
              onPressed: c.folders.isEmpty ? null : () => _leaveAll(context),
              child: const Text('Leave all folders'),
            ),
            TextButton(
              key: const Key('erase-device'),
              style: danger,
              onPressed: () => _erase(context),
              child: const Text('Erase this device'),
            ),
          ],
        ),
      ],
    );
  }
}

void _say(BuildContext context, String text) =>
    ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(text)));
