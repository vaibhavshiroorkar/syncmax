import 'dart:io';

import 'package:material_ui/material_ui.dart';

import 'src/controller.dart';
import 'src/host.dart';
import 'src/rust/api/app.dart';
import 'src/rust/frb_generated.dart';
import 'src/tray.dart';
import 'src/ui/home_page.dart';
import 'src/ui/setup_page.dart';
import 'src/ui/theme.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await RustLib.init();
  final host = Host.forPlatform();
  final AppController c;
  try {
    c = AppController(await openApp(home: await host.homeDir()), host);
    await c.load();
  } catch (e) {
    // Most often: another Syncmax (or the `syncmax` command) has the home.
    runApp(_ErrorApp(message: '$e'));
    return;
  }
  if (Platform.isWindows) await DesktopTray(c).init();
  runApp(SyncmaxUi(c: c, suggestedName: await host.deviceName()));
}

class SyncmaxUi extends StatefulWidget {
  const SyncmaxUi({super.key, required this.c, required this.suggestedName});

  final AppController c;
  final String suggestedName;

  @override
  State<SyncmaxUi> createState() => _SyncmaxUiState();
}

class _SyncmaxUiState extends State<SyncmaxUi> {
  AppLifecycleListener? _life;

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
          await widget.c.host.syncNowInBackground();
        },
      );
    }
  }

  @override
  void dispose() {
    _life?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'Syncmax',
      // Light or dark follows the system (docs/DESIGN.md, Color).
      theme: maxTheme(Brightness.light),
      darkTheme: maxTheme(Brightness.dark),
      home: ListenableBuilder(
        listenable: widget.c,
        builder: (context, _) => widget.c.isSetUp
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
