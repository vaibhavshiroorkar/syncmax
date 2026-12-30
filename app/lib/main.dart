import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import 'src/controller.dart';
import 'src/host.dart';
import 'src/licenses.dart';
import 'src/rust/api/app.dart';
import 'src/rust/frb_generated.dart';
import 'src/tray.dart';
import 'src/ui/home_page.dart';
import 'src/ui/setup_page.dart';
import 'src/ui/settings_page.dart';
import 'src/ui/share_page.dart';
import 'src/ui/theme.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  LicenseRegistry.addLicense(rustLicenses);
  final host = Host.forPlatform();
  final AppController c;
  try {
    // Throws when the Rust core is from another build than this code.
    await RustLib.init();
    c = AppController(await openApp(home: await host.homeDir()), host);
    await c.load();
  } catch (e) {
    // Such as: the `syncmax` command has the home. On Windows a second
    // Syncmax never gets here (D53).
    runApp(_ErrorApp(message: errorText(e)));
    return;
  }
  final navigator = GlobalKey<NavigatorState>();
  if (Platform.isWindows) await DesktopTray(c, navigator).init();
  runApp(
    SyncmaxUi(
      c: c,
      suggestedName: await host.deviceName(),
      navigator: navigator,
    ),
  );
}

class SyncmaxUi extends StatefulWidget {
  const SyncmaxUi({
    super.key,
    required this.c,
    required this.suggestedName,
    this.navigator,
  });

  final AppController c;
  final String suggestedName;

  /// Lets the tray menu open Settings.
  final GlobalKey<NavigatorState>? navigator;

  @override
  State<SyncmaxUi> createState() => _SyncmaxUiState();
}

class _SyncmaxUiState extends State<SyncmaxUi> {
  AppLifecycleListener? _life;
  // Built once: the root rebuilds on every status poll to follow the
  // theme setting.
  final _light = maxTheme(Brightness.light);
  final _dark = maxTheme(Brightness.dark);

  @override
  void initState() {
    super.initState();
    // A phone syncs live only while Syncmax is on screen; WorkManager jobs
    // take over when it is not (D17). A desktop syncs until Quit.
    if (widget.c.host.isPhone) {
      _life = AppLifecycleListener(
        onResume: () {
          if (widget.c.isSetUp) widget.c.start();
        },
        onPause: () async {
          await widget.c.stop();
          await widget.c.syncInBackground();
        },
      );
      // Files shared to Syncmax (D35): the share that started the app,
      // and any that arrive while it runs.
      widget.c.host.listenForShares(_showShare);
      WidgetsBinding.instance.addPostFrameCallback((_) => _showShare());
    }
  }

  bool _sharing = false;

  Future<void> _showShare() async {
    final nav = widget.navigator?.currentState;
    if (_sharing || nav == null) return;
    final names = await widget.c.host.sharedNames();
    if (names.isEmpty || !nav.mounted) return;
    _sharing = true;
    final only = onlyFolder(widget.c);
    final failed = only == null
        ? null
        : await _saveShare(
            ScaffoldMessenger.of(nav.context),
            only,
            names.length,
          );
    if (only == null || failed != null) {
      await nav.push(
        MaterialPageRoute<void>(
          builder: (_) => SharePage(c: widget.c, names: names, error: failed),
        ),
      );
      _sharing = false;
    } else {
      _sharing = false;
      // Another share may have come in during the copy.
      await _showShare();
    }
  }

  /// Save a share into [folder] without asking (D44). Answers why that
  /// failed, or null.
  Future<String?> _saveShare(
    ScaffoldMessengerState messenger,
    FolderInfo folder,
    int count,
  ) async {
    // Most copies end sooner; then only the result shows.
    final slow = Timer(const Duration(milliseconds: 400), () {
      messenger.showSnackBar(
        SnackBar(
          duration: const Duration(days: 1),
          content: Text(
            'Saving ${count == 1 ? '1 file' : '$count files'} to '
            '${folder.name} ...',
          ),
        ),
      );
    });
    try {
      final line = await widget.c.saveShared(folder);
      messenger
        ..hideCurrentSnackBar()
        ..showSnackBar(SnackBar(content: Text(line)));
      return null;
    } catch (e) {
      messenger.hideCurrentSnackBar();
      return errorText(e);
    } finally {
      slow.cancel();
    }
  }

  @override
  void dispose() {
    _life?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: widget.c,
      builder: (context, _) => MaterialApp(
        title: 'Syncmax',
        navigatorKey: widget.navigator,
        // Light or dark follows the system unless Settings picks one
        // (docs/DESIGN.md, Color).
        theme: _light,
        darkTheme: _dark,
        themeMode: themeMode(widget.c.settings.theme),
        home: widget.c.isSetUp
            ? HomePage(c: widget.c)
            : SetupPage(c: widget.c, suggested: widget.suggestedName),
      ),
    );
  }
}

class _ErrorApp extends StatelessWidget {
  const _ErrorApp({required this.message});

  final String message;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      theme: maxTheme(Brightness.light),
      darkTheme: maxTheme(Brightness.dark),
      home: Scaffold(
        body: Padding(
          padding: const EdgeInsets.all(Space.xl),
          child: Text('Syncmax cannot start.\n\n$message'),
        ),
      ),
    );
  }
}
